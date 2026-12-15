//! Pure-Rust local audio playback engine using `symphonia` (FLAC, MP3, OGG, WAV, AAC/M4A)
//! and `cpal` (PipeWire/ALSA audio output), with graceful silent-clock fallback on headless VMs.

use std::{
    collections::VecDeque,
    fs::File,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Sender},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{DecoderOptions, CODEC_TYPE_NULL},
    errors::Error as SymphoniaError,
    formats::{FormatOptions, SeekMode, SeekTo},
    io::MediaSourceStream,
    meta::MetadataOptions,
    probe::Hint,
    units::Time,
};

const RING_CAPACITY: usize = 48_000 * 2 * 2; // ~2 seconds stereo @ 48 kHz

enum Command {
    Play(PathBuf),
    Seek(f64),
    Stop,
    Quit,
}

struct Ring {
    samples: VecDeque<f32>,
    eof: bool,
}

struct Shared {
    ring: Mutex<Ring>,
    space_cv: Condvar,
    playing: AtomicBool,
    finished: AtomicBool,
    /// Current playback position stored as f64 bits (seconds).
    position_bits: AtomicU64,
    /// Track duration stored as f64 bits (seconds).
    duration_bits: AtomicU64,
    /// Output volume stored as f64 bits (0.0..=1.5).
    volume_bits: AtomicU64,
    /// Sample rate of the active output device (or virtual 48000 Hz when headless).
    out_rate: AtomicU64,
    has_audio_device: AtomicBool,
    stop: AtomicBool,
}

impl Shared {
    fn new() -> Self {
        Self {
            ring: Mutex::new(Ring {
                samples: VecDeque::with_capacity(RING_CAPACITY),
                eof: true,
            }),
            space_cv: Condvar::new(),
            playing: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            position_bits: AtomicU64::new(0.0f64.to_bits()),
            duration_bits: AtomicU64::new(0.0f64.to_bits()),
            volume_bits: AtomicU64::new(0.85f64.to_bits()),
            out_rate: AtomicU64::new(48_000),
            has_audio_device: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }
    }

    fn set_position(&self, secs: f64) {
        self.position_bits.store(secs.max(0.0).to_bits(), Ordering::Relaxed);
    }

    fn position(&self) -> f64 {
        f64::from_bits(self.position_bits.load(Ordering::Relaxed))
    }

    fn set_duration(&self, secs: f64) {
        self.duration_bits.store(secs.max(0.0).to_bits(), Ordering::Relaxed);
    }

    fn duration(&self) -> f64 {
        f64::from_bits(self.duration_bits.load(Ordering::Relaxed))
    }

    fn set_volume(&self, v: f64) {
        if !v.is_finite() {
            return;
        }
        self.volume_bits.store(v.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }

    fn volume(&self) -> f64 {
        f64::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    fn clear_ring(&self) {
        if let Ok(mut g) = self.ring.lock() {
            g.samples.clear();
            g.eof = false;
            self.space_cv.notify_all();
        }
    }
}

pub struct AudioEngine {
    tx: Sender<Command>,
    shared: Arc<Shared>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let shared = Arc::new(Shared::new());
        let (tx, rx) = mpsc::channel();

        // Spawn audio output thread (owns the cpal stream, which is !Send on Linux).
        let shared_out = shared.clone();
        std::thread::spawn(move || run_output_loop(shared_out));

        // Spawn symphonia decoder thread.
        let shared_dec = shared.clone();
        std::thread::spawn(move || run_decoder_loop(rx, shared_dec));

        Self { tx, shared }
    }

    pub fn play_file(&self, path: PathBuf) {
        self.shared.clear_ring();
        self.shared.finished.store(false, Ordering::SeqCst);
        self.shared.playing.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Command::Play(path));
    }

    pub fn set_playing(&self, play: bool) {
        self.shared.playing.store(play, Ordering::SeqCst);
    }

    pub fn toggle_pause(&self) -> bool {
        let was = self.shared.playing.load(Ordering::SeqCst);
        self.shared.playing.store(!was, Ordering::SeqCst);
        !was
    }

    pub fn stop(&self) {
        self.shared.playing.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Command::Stop);
    }

    pub fn seek(&self, secs: f64) {
        let dur = self.shared.duration();
        let clamped = if dur > 0.0 { secs.clamp(0.0, dur) } else { secs.max(0.0) };
        self.shared.set_position(clamped);
        self.shared.finished.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Command::Seek(clamped));
    }

    pub fn set_volume(&self, vol: f64) {
        self.shared.set_volume(vol);
    }

    pub fn position(&self) -> f64 {
        self.shared.position()
    }

    pub fn duration(&self) -> f64 {
        self.shared.duration()
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::SeqCst)
    }

    pub fn take_finished(&self) -> bool {
        self.shared.finished.swap(false, Ordering::SeqCst)
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Command::Quit);
        self.shared.space_cv.notify_all();
    }
}

fn build_cpal_stream(shared: Arc<Shared>) -> Option<cpal::Stream> {
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    let config = device.default_output_config().ok()?;
    let out_channels = config.channels() as usize;
    let out_rate = config.sample_rate().0;
    shared.out_rate.store(u64::from(out_rate), Ordering::Relaxed);
    shared.has_audio_device.store(true, Ordering::Relaxed);

    let err_fn = |err| eprintln!("audio output error: {err}");
    let stream_cfg: cpal::StreamConfig = config.clone().into();

    let fill_stereo = move |out: &mut [f32]| {
        if !shared.playing.load(Ordering::Relaxed) {
            out.fill(0.0);
            return;
        }
        let vol = shared.volume() as f32;
        let frames = out.len() / out_channels.max(1);
        let mut drained = 0usize;
        if let Ok(mut ring) = shared.ring.lock() {
            for f in 0..frames {
                if ring.samples.len() >= 2 {
                    let l = ring.samples.pop_front().unwrap_or(0.0) * vol;
                    let r = ring.samples.pop_front().unwrap_or(0.0) * vol;
                    for ch in 0..out_channels {
                        out[f * out_channels + ch] = if ch == 0 { l } else { r };
                    }
                    drained += 1;
                } else {
                    for ch in 0..out_channels {
                        out[f * out_channels + ch] = 0.0;
                    }
                }
            }
            if ring.eof && ring.samples.is_empty() && shared.playing.load(Ordering::Relaxed) {
                shared.playing.store(false, Ordering::SeqCst);
                shared.finished.store(true, Ordering::SeqCst);
            }
            if ring.samples.len() < RING_CAPACITY / 2 {
                shared.space_cv.notify_one();
            }
        }
        if drained > 0 {
            let dt = drained as f64 / f64::from(out_rate.max(1));
            shared.set_position(shared.position() + dt);
        }
    };

    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &stream_cfg,
            move |data: &mut [f32], _| fill_stereo(data),
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => {
            let mut scratch = Vec::new();
            device.build_output_stream(
                &stream_cfg,
                move |data: &mut [i16], _| {
                    scratch.resize(data.len(), 0.0);
                    fill_stereo(&mut scratch);
                    for (dst, &src) in data.iter_mut().zip(scratch.iter()) {
                        *dst = (src.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                    }
                },
                err_fn,
                None,
            )
        }
        cpal::SampleFormat::U16 => {
            let mut scratch = Vec::new();
            device.build_output_stream(
                &stream_cfg,
                move |data: &mut [u16], _| {
                    scratch.resize(data.len(), 0.0);
                    fill_stereo(&mut scratch);
                    for (dst, &src) in data.iter_mut().zip(scratch.iter()) {
                        *dst = (((src.clamp(-1.0, 1.0) + 1.0) * 0.5) * u16::MAX as f32) as u16;
                    }
                },
                err_fn,
                None,
            )
        }
        _ => return None,
    }
    .ok()?;

    stream.play().ok()?;
    Some(stream)
}

fn run_output_loop(shared: Arc<Shared>) {
    let _stream = build_cpal_stream(shared.clone());
    if _stream.is_some() {
        // Keep the output stream alive until AudioEngine is dropped.
        while !shared.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    } else {
        // Virtual silent clock fallback (for headless VMs with no audio hardware).
        let mut last = Instant::now();
        while !shared.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(40));
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f64();
            last = now;
            if shared.playing.load(Ordering::Relaxed) {
                let dur = shared.duration();
                let next = shared.position() + dt;
                // Drain ring so decoder doesn't block in headless mode.
                if let Ok(mut r) = shared.ring.lock() {
                    let drop_samples = ((dt * 48_000.0) as usize * 2).min(r.samples.len());
                    r.samples.drain(..drop_samples);
                    shared.space_cv.notify_one();
                }
                if dur > 0.0 && next >= dur {
                    shared.set_position(dur);
                    shared.playing.store(false, Ordering::SeqCst);
                    shared.finished.store(true, Ordering::SeqCst);
                } else {
                    shared.set_position(next);
                }
            }
        }
    }
}

struct ActiveDecoder {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    src_channels: usize,
    sample_buf: Option<SampleBuffer<f32>>,
}

fn open_decoder(path: &Path) -> Option<(ActiveDecoder, f64)> {
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;
    let track_id = track.id;
    let src_rate = track.codec_params.sample_rate.unwrap_or(44_100);
    let src_channels = track.codec_params.channels.map_or(2, |c| c.count());
    let duration = track
        .codec_params
        .n_frames
        .map(|n| n as f64 / f64::from(src_rate.max(1)))
        .unwrap_or(0.0);
    let decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;
    Some((
        ActiveDecoder {
            format,
            decoder,
            track_id,
            src_channels,
            sample_buf: None,
        },
        duration,
    ))
}

/// Resample interleaved `src` (arbitrary channel count) to stereo at `dst_rate`.
fn convert_to_stereo(src: &[f32], src_channels: usize, src_rate: u32, dst_rate: u32, out: &mut Vec<f32>) {
    out.clear();
    if src_channels == 0 || src.is_empty() {
        return;
    }
    let src_frames = src.len() / src_channels;
    if src_frames == 0 {
        return;
    }
    let frame_lr = |idx: usize| -> (f32, f32) {
        let base = idx * src_channels;
        if src_channels == 1 {
            let s = src[base];
            (s, s)
        } else {
            (src[base], src[base + 1])
        }
    };
    if src_rate == dst_rate {
        out.reserve(src_frames * 2);
        for i in 0..src_frames {
            let (l, r) = frame_lr(i);
            out.push(l);
            out.push(r);
        }
        return;
    }
    let src_rate = src_rate.clamp(8_000, 384_000);
    let dst_rate = dst_rate.clamp(8_000, 384_000);
    let ratio = f64::from(src_rate) / f64::from(dst_rate);
    let dst_frames = (((src_frames as f64) / ratio).round().max(1.0) as usize).min(262_144);
    out.reserve(dst_frames * 2);
    for i in 0..dst_frames {
        let pos = i as f64 * ratio;
        let idx0 = (pos.floor() as usize).min(src_frames - 1);
        let idx1 = (idx0 + 1).min(src_frames - 1);
        let frac = (pos - idx0 as f64) as f32;
        let (l0, r0) = frame_lr(idx0);
        let (l1, r1) = frame_lr(idx1);
        out.push(l0 + (l1 - l0) * frac);
        out.push(r0 + (r1 - r0) * frac);
    }
}

fn run_decoder_loop(rx: mpsc::Receiver<Command>, shared: Arc<Shared>) {
    let mut active: Option<ActiveDecoder> = None;
    let mut stereo_scratch = Vec::with_capacity(16_384);

    loop {
        // Handle pending commands without blocking while actively decoding.
        let cmd = if active.is_some() {
            rx.try_recv().ok()
        } else {
            rx.recv().ok()
        };

        if let Some(cmd) = cmd {
            match cmd {
                Command::Quit => return,
                Command::Stop => {
                    active = None;
                    shared.clear_ring();
                    if let Ok(mut r) = shared.ring.lock() {
                        r.eof = true;
                    }
                    shared.set_position(0.0);
                    continue;
                }
                Command::Play(path) => {
                    shared.clear_ring();
                    shared.set_position(0.0);
                    match open_decoder(&path) {
                        Some((dec, dur)) => {
                            shared.set_duration(dur);
                            active = Some(dec);
                        }
                        None => {
                            active = None;
                            shared.playing.store(false, Ordering::SeqCst);
                        }
                    }
                    continue;
                }
                Command::Seek(target_secs) => {
                    if let Some(dec) = active.as_mut() {
                        let time = Time::from(target_secs.max(0.0));
                        let _ = dec.format.seek(
                            SeekMode::Coarse,
                            SeekTo::Time { time, track_id: Some(dec.track_id) },
                        );
                        dec.decoder.reset();
                        shared.clear_ring();
                        shared.set_position(target_secs);
                    }
                    continue;
                }
            }
        }

        let Some(dec) = active.as_mut() else {
            continue;
        };

        // Wait if ring buffer is sufficiently full.
        if let Ok(guard) = shared.ring.lock() {
            if guard.samples.len() >= RING_CAPACITY {
                let _ = shared.space_cv.wait_timeout(guard, Duration::from_millis(30));
                continue;
            }
        }

        match dec.format.next_packet() {
            Ok(packet) => {
                if packet.track_id() != dec.track_id {
                    continue;
                }
                match dec.decoder.decode(&packet) {
                    Ok(decoded) => {
                        let spec = *decoded.spec();
                        let buf = dec
                            .sample_buf
                            .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
                        if buf.capacity() < decoded.frames() * spec.channels.count() {
                            *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                        }
                        buf.copy_interleaved_ref(decoded);
                        let dst_rate = shared.out_rate.load(Ordering::Relaxed) as u32;
                        convert_to_stereo(
                            buf.samples(),
                            spec.channels.count().max(dec.src_channels),
                            spec.rate.max(1),
                            dst_rate.max(1),
                            &mut stereo_scratch,
                        );
                        if let Ok(mut ring) = shared.ring.lock() {
                            ring.samples.extend(stereo_scratch.iter().copied());
                        }
                    }
                    Err(SymphoniaError::DecodeError(_)) => continue,
                    Err(_) => {
                        active = None;
                        if let Ok(mut ring) = shared.ring.lock() {
                            ring.eof = true;
                        }
                    }
                }
            }
            Err(SymphoniaError::IoError(_)) | Err(SymphoniaError::ResetRequired) => {
                active = None;
                if let Ok(mut ring) = shared.ring.lock() {
                    ring.eof = true;
                }
            }
            Err(_) => {
                active = None;
                if let Ok(mut ring) = shared.ring.lock() {
                    ring.eof = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_mono_to_stereo_at_target_rate() {
        let mono = vec![0.5f32; 441];
        let mut stereo = Vec::new();
        convert_to_stereo(&mono, 1, 44_100, 48_000, &mut stereo);
        assert_eq!(stereo.len(), 480 * 2);
        assert!((stereo[0] - 0.5).abs() < 0.01);
        assert!((stereo[1] - 0.5).abs() < 0.01);
    }
}
