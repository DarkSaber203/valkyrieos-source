//! Fast `symphonia` audio waveform peak extractor (with disk cache) and interactive
//! `iced::widget::canvas` waveform seekbar styled after eXtern OS's glassmorphism stage.

use std::{
    collections::hash_map::DefaultHasher,
    fs::{self, File},
    hash::{Hash, Hasher},
    path::Path,
};

use iced::{
    advanced::{
        layout::{self, Layout},
        renderer,
        widget::{tree, Tree},
        Clipboard, Shell, Widget,
    },
    border::Radius,
    event, mouse, Border, Color, Element, Length, Point, Rectangle, Renderer, Shadow, Size, Theme,
};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{DecoderOptions, CODEC_TYPE_NULL},
    formats::FormatOptions,
    io::MediaSourceStream,
    meta::MetadataOptions,
    probe::Hint,
};
use valkyrie_theme::{with_alpha, Look};

pub const WAVEFORM_BARS: usize = 112;

fn cache_key(path: &Path) -> String {
    let mut h = DefaultHasher::new();
    path.to_string_lossy().hash(&mut h);
    if let Ok(meta) = fs::metadata(path) {
        meta.len().hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// Extract `bars` normalized RMS/peak amplitudes (0.08..=1.0) from a local audio file via `symphonia`.
/// Results are cached in `cache_dir` so repeat playback loads immediately.
pub fn extract_peaks(path: &Path, cache_dir: &Path, bars: usize) -> Vec<f32> {
    let key = cache_key(path);
    let cache_file = cache_dir.join(format!("{key}.json"));
    if let Ok(text) = fs::read_to_string(&cache_file) {
        if let Ok(peaks) = serde_json::from_str::<Vec<f32>>(&text) {
            if peaks.len() == bars {
                return peaks;
            }
        }
    }

    let peaks = decode_peaks(path, bars).unwrap_or_else(|| fallback_peaks(bars));
    let _ = fs::create_dir_all(cache_dir);
    if let Ok(json) = serde_json::to_string(&peaks) {
        let _ = fs::write(cache_file, json);
    }
    peaks
}

pub fn fallback_peaks(bars: usize) -> Vec<f32> {
    (0..bars)
        .map(|i| {
            let t = i as f32 / bars.max(1) as f32;
            let wave = 0.25 + 0.18 * (t * 14.0).sin().abs() + 0.12 * (t * 31.0).cos().abs();
            wave.clamp(0.10, 0.70)
        })
        .collect()
}

fn decode_peaks(path: &Path, bars: usize) -> Option<Vec<f32>> {
    if bars == 0 {
        return Some(Vec::new());
    }
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;
    let track_id = track.id;
    let total_frames = track.codec_params.n_frames.unwrap_or(0);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;

    // Collect downsampled envelope points (~1200 chunks) so unknown-length streams also bucket cleanly.
    let mut chunk_peaks: Vec<f32> = Vec::with_capacity(2048);
    let stride = if total_frames > 0 {
        ((total_frames as usize) / (bars * 6)).max(64)
    } else {
        1024
    };
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut acc_peak = 0.0f32;
    let mut acc_count = 0usize;

    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else {
            continue;
        };
        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        let buf = sample_buf
            .get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if buf.capacity() < decoded.frames() * channels {
            *buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let samples = buf.samples();
        // Stride by 4 frames for very fast scanning on long FLACs while keeping accurate peaks.
        let step = channels * 4;
        let mut idx = 0;
        while idx < samples.len() {
            let amp = samples[idx].abs();
            if amp > acc_peak {
                acc_peak = amp;
            }
            acc_count += 4;
            if acc_count >= stride {
                chunk_peaks.push(acc_peak);
                acc_peak = 0.0;
                acc_count = 0;
            }
            idx += step;
        }
    }
    if acc_count > 0 {
        chunk_peaks.push(acc_peak);
    }
    if chunk_peaks.is_empty() {
        return None;
    }

    let mut out = vec![0.08f32; bars];
    let n = chunk_peaks.len();
    for (i, slot) in out.iter_mut().enumerate() {
        let start = i * n / bars;
        let end = ((i + 1) * n / bars).max(start + 1).min(n);
        let mut peak = 0.0f32;
        for &v in &chunk_peaks[start..end] {
            if v > peak {
                peak = v;
            }
        }
        *slot = peak;
    }
    let max_peak = out.iter().copied().fold(0.001f32, f32::max);
    for v in &mut out {
        *v = ((*v / max_peak).powf(0.75)).clamp(0.08, 1.0);
    }
    Some(out)
}

#[derive(Default)]
struct WaveformState {
    dragging: bool,
    hover_fraction: Option<f32>,
}

struct WaveformWidget<'a, M> {
    peaks: &'a [f32],
    progress: f32,
    look: Look,
    on_seek: Box<dyn Fn(f32) -> M + 'a>,
}

impl<'a, M> Widget<M, Theme, Renderer> for WaveformWidget<'a, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<WaveformState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(WaveformState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(150.0))
    }

    fn layout(
        &self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fixed(150.0))
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: event::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let state = tree.state.downcast_mut::<WaveformState>();
        let bounds = layout.bounds();
        let fraction_at = |pos: Point| -> f32 {
            if bounds.width <= 1.0 {
                0.0
            } else {
                ((pos.x - bounds.x) / bounds.width).clamp(0.0, 1.0)
            }
        };
        match event {
            event::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_in(bounds) {
                    state.dragging = true;
                    let frac = (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0);
                    state.hover_fraction = Some(frac);
                    shell.publish((self.on_seek)(frac));
                    return event::Status::Captured;
                }
            }
            event::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.dragging {
                    state.dragging = false;
                    return event::Status::Captured;
                }
            }
            event::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(pos) = cursor.position() {
                    if state.dragging {
                        let frac = fraction_at(pos);
                        state.hover_fraction = Some(frac);
                        shell.publish((self.on_seek)(frac));
                        return event::Status::Captured;
                    } else if cursor.is_over(bounds) {
                        state.hover_fraction = Some(fraction_at(pos));
                    } else {
                        state.hover_fraction = None;
                    }
                }
            }
            event::Event::Mouse(mouse::Event::CursorLeft) => {
                if !state.dragging {
                    state.hover_fraction = None;
                }
            }
            _ => {}
        }
        event::Status::Ignored
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<WaveformState>();
        if state.dragging {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;

        let state = tree.state.downcast_ref::<WaveformState>();
        let bounds = layout.bounds();
        let w = bounds.width;
        let h = bounds.height;
        if w <= 2.0 || h <= 2.0 || self.peaks.is_empty() {
            return;
        }

        let n = self.peaks.len();
        let step = w / n as f32;
        let bar_w = (step * 0.58).clamp(2.5, 5.5);
        let pill_rad = Radius::from((bar_w * 0.5).min(2.5));
        let mid_y = bounds.y + h * 0.56;
        let max_up = h * 0.46;
        let max_down = h * 0.32;
        let progress = self.progress.clamp(0.0, 1.0);

        // Horizon baseline
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle::new(Point::new(bounds.x, mid_y - 0.5), Size::new(w, 1.0)),
                border: Border::default(),
                shadow: Shadow::default(),
            },
            with_alpha(self.look.text, 0.14),
        );

        let played_top = self.look.accent;
        let played_bot = with_alpha(self.look.accent, 0.46);
        let unplayed_top = with_alpha(self.look.text, 0.34);
        let unplayed_bot = with_alpha(self.look.text, 0.15);
        let hover_col = with_alpha(self.look.text, 0.58);

        for (i, &peak) in self.peaks.iter().enumerate() {
            let frac = (i as f32 + 0.5) / n as f32;
            let x = bounds.x + i as f32 * step + (step - bar_w) * 0.5;
            let p = if peak.is_finite() { peak.clamp(0.08, 1.0) } else { 0.2 };
            let up = (p * max_up).max(4.0);
            let down = (p * max_down).max(2.5);
            let played = frac <= progress;
            let in_hover = state
                .hover_fraction
                .is_some_and(|hf| (frac > progress && frac <= hf) || (frac < progress && frac >= hf));

            let top_c = if played {
                played_top
            } else if in_hover {
                hover_col
            } else {
                unplayed_top
            };
            let bot_c = if played { played_bot } else { unplayed_bot };

            // Upper rounded waveform bar
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(x, mid_y - up),
                        Size::new(bar_w, (up - 1.0).max(2.0)),
                    ),
                    border: Border { radius: pill_rad, ..Default::default() },
                    shadow: Shadow::default(),
                },
                top_c,
            );
            // Mirrored lower reflection bar
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(Point::new(x, mid_y + 1.5), Size::new(bar_w, down)),
                    border: Border { radius: pill_rad, ..Default::default() },
                    shadow: Shadow::default(),
                },
                bot_c,
            );
        }

        // Crisp glowing playhead vertical bar
        let px = bounds.x + (progress * w).clamp(2.0, w - 2.0);
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle::new(
                    Point::new(px - 1.0, bounds.y + 6.0),
                    Size::new(2.0, (h - 12.0).max(4.0)),
                ),
                border: Border { radius: Radius::from(1.0), ..Default::default() },
                shadow: Shadow::default(),
            },
            Color::from_rgba(1.0, 1.0, 1.0, 0.90),
        );
        // Playhead circular cap dot
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle::new(Point::new(px - 4.5, mid_y - 4.5), Size::new(9.0, 9.0)),
                border: Border {
                    color: self.look.accent,
                    width: 1.5,
                    radius: Radius::from(4.5),
                },
                shadow: Shadow::default(),
            },
            Color::WHITE,
        );

        // Hover preview indicator
        if let Some(hf) = state.hover_fraction {
            let hx = bounds.x + (hf * w).clamp(1.0, w - 1.0);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(hx - 0.75, bounds.y + 10.0),
                        Size::new(1.5, (h - 20.0).max(4.0)),
                    ),
                    border: Border::default(),
                    shadow: Shadow::default(),
                },
                with_alpha(self.look.accent, 0.60),
            );
        }
    }
}

impl<'a, M: 'a> From<WaveformWidget<'a, M>> for Element<'a, M> {
    fn from(w: WaveformWidget<'a, M>) -> Self {
        Element::new(w)
    }
}

pub fn waveform_view<'a, M: 'a>(
    peaks: &'a [f32],
    progress: f32,
    look: Look,
    on_seek: impl Fn(f32) -> M + 'a,
) -> Element<'a, M> {
    WaveformWidget {
        peaks,
        progress,
        look,
        on_seek: Box::new(on_seek),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::write_test_wav;

    #[test]
    fn extracts_normalized_peaks_from_wav() {
        let base = std::env::temp_dir().join(format!("valkyrie-wave-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let wav = base.join("tone.wav");
        write_test_wav(&wav, 22050, 0.4);

        let peaks = extract_peaks(&wav, &base, 64);
        assert_eq!(peaks.len(), 64);
        assert!(peaks.iter().all(|&p| (0.08..=1.0).contains(&p)));
        assert!(peaks.iter().copied().fold(0.0f32, f32::max) > 0.95);
        let _ = fs::remove_dir_all(&base);
    }
}
