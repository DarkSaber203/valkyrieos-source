//! Clean, zero-bindgen `libmpv.so.2` wrapper shared by the local video apps.
//!
//! Uses `vo=libmpv` with `hwdec=auto-copy` (VA-API/NVDEC hardware decoding on real GPUs with
//! automatic software fallback in VMs) and `MPV_RENDER_API_TYPE_SW` on a dedicated render thread,
//! producing ready-to-display RGBA frames for `iced::widget::image::Handle::from_rgba`.

use std::{
    ffi::{c_char, c_double, c_int, c_void, CStr, CString},
    path::{Path, PathBuf},
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Sender},
        Arc, Condvar, Mutex,
    },
    time::Duration,
};

const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;

const MPV_RENDER_UPDATE_FRAME: u64 = 1;

#[repr(C)]
struct MpvHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct MpvRenderContext {
    _private: [u8; 0],
}

#[repr(C)]
struct MpvRenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[link(name = "mpv")]
extern "C" {
    fn mpv_create() -> *mut MpvHandle;
    fn mpv_initialize(ctx: *mut MpvHandle) -> c_int;
    fn mpv_terminate_destroy(ctx: *mut MpvHandle);
    fn mpv_set_option_string(ctx: *mut MpvHandle, name: *const c_char, data: *const c_char) -> c_int;
    fn mpv_set_property_string(ctx: *mut MpvHandle, name: *const c_char, data: *const c_char) -> c_int;
    fn mpv_set_property(ctx: *mut MpvHandle, name: *const c_char, format: c_int, data: *mut c_void) -> c_int;
    fn mpv_get_property(ctx: *mut MpvHandle, name: *const c_char, format: c_int, data: *mut c_void) -> c_int;
    fn mpv_get_property_string(ctx: *mut MpvHandle, name: *const c_char) -> *mut c_char;
    fn mpv_command(ctx: *mut MpvHandle, args: *const *const c_char) -> c_int;
    fn mpv_wait_event(ctx: *mut MpvHandle, timeout: c_double) -> *const MpvEvent;
    fn mpv_free(data: *mut c_void);

    fn mpv_render_context_create(
        res: *mut *mut MpvRenderContext,
        mpv: *mut MpvHandle,
        params: *mut MpvRenderParam,
    ) -> c_int;
    fn mpv_render_context_set_update_callback(
        ctx: *mut MpvRenderContext,
        cb: Option<unsafe extern "C" fn(*mut c_void)>,
        cb_ctx: *mut c_void,
    );
    fn mpv_render_context_update(ctx: *mut MpvRenderContext) -> u64;
    fn mpv_render_context_render(ctx: *mut MpvRenderContext, params: *mut MpvRenderParam) -> c_int;
    fn mpv_render_context_free(ctx: *mut MpvRenderContext);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub time: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaTrack {
    pub id: i64,
    pub kind: String, // "audio" | "sub" | "video"
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Debug)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub seq: u64,
}

#[derive(Clone, Debug, Default)]
pub struct PlaybackInfo {
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub speed: f64,
    pub eof: bool,
    pub media_title: String,
    pub chapters: Vec<Chapter>,
    pub audio_tracks: Vec<MediaTrack>,
    pub sub_tracks: Vec<MediaTrack>,
}

enum Cmd {
    Load(PathBuf),
    SetPaused(bool),
    TogglePause,
    SeekAbs(f64),
    SeekRel(f64),
    SetVolume(f64),
    SetSpeed(f64),
    SetAudioTrack(Option<i64>),
    SetSubTrack(Option<i64>),
    Resize(u32, u32),
    Stop,
    Quit,
}

struct Wakeup {
    dirty: Mutex<bool>,
    cv: Condvar,
}

impl Wakeup {
    fn new() -> Self {
        Self { dirty: Mutex::new(false), cv: Condvar::new() }
    }

    fn signal(&self) {
        if let Ok(mut d) = self.dirty.lock() {
            *d = true;
            self.cv.notify_one();
        }
    }

    fn wait_timeout(&self, dur: Duration) -> bool {
        if let Ok(mut d) = self.dirty.lock() {
            if !*d {
                let (guard, _) = self.cv.wait_timeout(d, dur).unwrap_or_else(|e| e.into_inner());
                d = guard;
            }
            let was = *d;
            *d = false;
            was
        } else {
            false
        }
    }
}

unsafe extern "C" fn render_update_cb(ctx: *mut c_void) {
    if !ctx.is_null() {
        let wake = &*(ctx as *const Wakeup);
        wake.signal();
    }
}

struct SharedState {
    frame: Mutex<Option<VideoFrame>>,
    info: Mutex<PlaybackInfo>,
    target_size: Mutex<(u32, u32)>,
    frame_seq: AtomicU64,
    eof_event: AtomicBool,
}

pub struct MpvPlayer {
    tx: Sender<Cmd>,
    shared: Arc<SharedState>,
    control_thread: Option<std::thread::JoinHandle<()>>,
}

/// Wrapper so raw mpv pointers can be moved onto the dedicated mpv worker/render threads.
struct SendPtr<T>(*mut T);
unsafe impl<T> Send for SendPtr<T> {}
impl<T> SendPtr<T> {
    fn into_raw(self) -> *mut T {
        self.0
    }
}

fn set_opt(mpv: *mut MpvHandle, name: &str, val: &str) {
    if let (Ok(n), Ok(v)) = (CString::new(name), CString::new(val)) {
        unsafe {
            mpv_set_option_string(mpv, n.as_ptr(), v.as_ptr());
        }
    }
}

fn set_prop_str(mpv: *mut MpvHandle, name: &str, val: &str) {
    if let (Ok(n), Ok(v)) = (CString::new(name), CString::new(val)) {
        unsafe {
            mpv_set_property_string(mpv, n.as_ptr(), v.as_ptr());
        }
    }
}

fn set_prop_double(mpv: *mut MpvHandle, name: &str, mut val: f64) {
    if let Ok(n) = CString::new(name) {
        unsafe {
            mpv_set_property(mpv, n.as_ptr(), MPV_FORMAT_DOUBLE, (&mut val as *mut f64).cast());
        }
    }
}

fn set_prop_flag(mpv: *mut MpvHandle, name: &str, val: bool) {
    if let Ok(n) = CString::new(name) {
        let mut flag: c_int = if val { 1 } else { 0 };
        unsafe {
            mpv_set_property(mpv, n.as_ptr(), MPV_FORMAT_FLAG, (&mut flag as *mut c_int).cast());
        }
    }
}

fn get_prop_double(mpv: *mut MpvHandle, name: &str) -> Option<f64> {
    let n = CString::new(name).ok()?;
    let mut out: f64 = 0.0;
    let err = unsafe { mpv_get_property(mpv, n.as_ptr(), MPV_FORMAT_DOUBLE, (&mut out as *mut f64).cast()) };
    (err >= 0 && out.is_finite()).then_some(out)
}

fn get_prop_i64(mpv: *mut MpvHandle, name: &str) -> Option<i64> {
    let n = CString::new(name).ok()?;
    let mut out: i64 = 0;
    let err = unsafe { mpv_get_property(mpv, n.as_ptr(), MPV_FORMAT_INT64, (&mut out as *mut i64).cast()) };
    (err >= 0).then_some(out)
}

fn get_prop_flag(mpv: *mut MpvHandle, name: &str) -> Option<bool> {
    let n = CString::new(name).ok()?;
    let mut out: c_int = 0;
    let err = unsafe { mpv_get_property(mpv, n.as_ptr(), MPV_FORMAT_FLAG, (&mut out as *mut c_int).cast()) };
    (err >= 0).then_some(out != 0)
}

fn get_prop_str(mpv: *mut MpvHandle, name: &str) -> Option<String> {
    let n = CString::new(name).ok()?;
    let raw = unsafe { mpv_get_property_string(mpv, n.as_ptr()) };
    if raw.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    unsafe { mpv_free(raw.cast()) };
    Some(s)
}

fn run_cmd(mpv: *mut MpvHandle, args: &[&str]) {
    let mut cstrings = Vec::with_capacity(args.len());
    for a in args {
        let Ok(c) = CString::new(*a) else {
            return;
        };
        cstrings.push(c);
    }
    let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|c| c.as_ptr()).collect();
    ptrs.push(ptr::null());
    unsafe {
        mpv_command(mpv, ptrs.as_ptr());
    }
}

fn read_chapters(mpv: *mut MpvHandle) -> Vec<Chapter> {
    let count = get_prop_i64(mpv, "chapter-list/count").unwrap_or(0).clamp(0, 200);
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        let time = get_prop_double(mpv, &format!("chapter-list/{i}/time")).unwrap_or(0.0);
        let title = get_prop_str(mpv, &format!("chapter-list/{i}/title"))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Chapter {}", i + 1));
        out.push(Chapter { title, time });
    }
    out
}

fn read_tracks(mpv: *mut MpvHandle) -> (Vec<MediaTrack>, Vec<MediaTrack>) {
    let count = get_prop_i64(mpv, "track-list/count").unwrap_or(0).clamp(0, 128);
    let mut audio = Vec::new();
    let mut subs = Vec::new();
    for i in 0..count {
        let Some(kind) = get_prop_str(mpv, &format!("track-list/{i}/type")) else {
            continue;
        };
        if kind != "audio" && kind != "sub" {
            continue;
        }
        let id = get_prop_i64(mpv, &format!("track-list/{i}/id")).unwrap_or(i + 1);
        let title = get_prop_str(mpv, &format!("track-list/{i}/title")).unwrap_or_default();
        let lang = get_prop_str(mpv, &format!("track-list/{i}/lang")).unwrap_or_default();
        let codec = get_prop_str(mpv, &format!("track-list/{i}/codec")).unwrap_or_default();
        let selected = get_prop_flag(mpv, &format!("track-list/{i}/selected")).unwrap_or(false);
        let mut parts = Vec::new();
        if !title.trim().is_empty() {
            parts.push(title.trim().to_string());
        }
        if !lang.trim().is_empty() {
            parts.push(lang.trim().to_uppercase());
        }
        if !codec.trim().is_empty() {
            parts.push(codec.trim().to_string());
        }
        let label = if parts.is_empty() {
            format!("Track {id}")
        } else {
            parts.join(" · ")
        };
        let track = MediaTrack { id, kind: kind.clone(), label, selected };
        if kind == "audio" {
            audio.push(track);
        } else {
            subs.push(track);
        }
    }
    (audio, subs)
}

impl MpvPlayer {
    pub fn new() -> Result<Self, String> {
        // libmpv requires C numeric locale before mpv_create().
        unsafe {
            libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
        }
        let mpv = unsafe { mpv_create() };
        if mpv.is_null() {
            return Err("mpv_create failed".into());
        }
        set_opt(mpv, "vo", "libmpv");
        set_opt(mpv, "hwdec", "auto-copy");
        set_opt(mpv, "sws-fast", "yes");
        set_opt(mpv, "keep-open", "yes");
        set_opt(mpv, "osd-level", "0");
        set_opt(mpv, "audio-client-name", "Valkyrie Media");
        set_opt(mpv, "volume", "85");
        set_opt(mpv, "volume-max", "150");
        set_opt(mpv, "ytdl", "no"); // strictly local media

        if unsafe { mpv_initialize(mpv) } < 0 {
            unsafe { mpv_terminate_destroy(mpv) };
            return Err("mpv_initialize failed".into());
        }

        let mut render_ctx: *mut MpvRenderContext = ptr::null_mut();
        let api_sw = c"sw";
        let mut params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_API_TYPE,
                data: api_sw.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        if unsafe { mpv_render_context_create(&mut render_ctx, mpv, params.as_mut_ptr()) } < 0
            || render_ctx.is_null()
        {
            unsafe { mpv_terminate_destroy(mpv) };
            return Err("mpv_render_context_create (sw) failed".into());
        }

        let wake = Arc::new(Wakeup::new());
        let wake_ptr = Arc::as_ptr(&wake) as *mut c_void;
        unsafe {
            mpv_render_context_set_update_callback(render_ctx, Some(render_update_cb), wake_ptr);
        }

        let shared = Arc::new(SharedState {
            frame: Mutex::new(None),
            info: Mutex::new(PlaybackInfo {
                volume: 85.0,
                speed: 1.0,
                ..Default::default()
            }),
            target_size: Mutex::new((960, 540)),
            frame_seq: AtomicU64::new(0),
            eof_event: AtomicBool::new(false),
        });

        let (tx, rx) = mpsc::channel::<Cmd>();
        let stop_render = Arc::new(AtomicBool::new(false));

        // Dedicated render thread (only calls mpv_render_context_* APIs, never normal mpv_* APIs).
        let rctx_send = SendPtr(render_ctx);
        let shared_r = shared.clone();
        let wake_r = wake.clone();
        let stop_r = stop_render.clone();
        let render_thread = std::thread::spawn(move || {
            let rctx = rctx_send.into_raw();
            let mut buf: Vec<u8> = Vec::new();
            let fmt = c"rgb0";
            while !stop_r.load(Ordering::Acquire) {
                let _ = wake_r.wait_timeout(Duration::from_millis(33));
                if stop_r.load(Ordering::Acquire) {
                    break;
                }
                let flags = unsafe { mpv_render_context_update(rctx) };
                if (flags & MPV_RENDER_UPDATE_FRAME) == 0 {
                    continue;
                }
                let (w, h) = shared_r.target_size.lock().map(|g| *g).unwrap_or((960, 540));
                let w = w.clamp(64, 1920) & !1;
                let h = h.clamp(64, 1080) & !1;
                let stride = (w as usize) * 4;
                let needed = stride * (h as usize);
                if buf.len() != needed {
                    buf.resize(needed, 0);
                }
                let mut size_arr: [c_int; 2] = [w as c_int, h as c_int];
                let mut stride_val: usize = stride;
                let mut rparams = [
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_SW_SIZE,
                        data: size_arr.as_mut_ptr().cast(),
                    },
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_SW_FORMAT,
                        data: fmt.as_ptr() as *mut c_void,
                    },
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_SW_STRIDE,
                        data: (&mut stride_val as *mut usize).cast(),
                    },
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_SW_POINTER,
                        data: buf.as_mut_ptr().cast(),
                    },
                    MpvRenderParam {
                        kind: MPV_RENDER_PARAM_INVALID,
                        data: ptr::null_mut(),
                    },
                ];
                let rc = unsafe { mpv_render_context_render(rctx, rparams.as_mut_ptr()) };
                if rc >= 0 {
                    // Convert rgb0 -> opaque RGBA in-place.
                    for px in buf.chunks_exact_mut(4) {
                        px[3] = 255;
                    }
                    let seq = shared_r.frame_seq.fetch_add(1, Ordering::Relaxed) + 1;
                    if let Ok(mut slot) = shared_r.frame.lock() {
                        *slot = Some(VideoFrame {
                            width: w,
                            height: h,
                            rgba: buf.clone(),
                            seq,
                        });
                    }
                }
            }
        });

        // Control & event loop thread (owns mpv_handle and joins render thread before teardown).
        let mpv_send = SendPtr(mpv);
        let rctx_teardown = SendPtr(render_ctx);
        let shared_c = shared.clone();
        let wake_c = wake;
        let control_thread = std::thread::spawn(move || {
            let mpv = mpv_send.into_raw();
            let rctx = rctx_teardown.into_raw();
            let mut last_eof = false;
            let mut tick_count: u32 = 0;

            loop {
                let mut quit = false;
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        Cmd::Load(path) => {
                            last_eof = false;
                            shared_c.eof_event.store(false, Ordering::SeqCst);
                            let s = path.to_string_lossy();
                            run_cmd(mpv, &["loadfile", &s, "replace"]);
                            set_prop_flag(mpv, "pause", false);
                        }
                        Cmd::SetPaused(p) => set_prop_flag(mpv, "pause", p),
                        Cmd::TogglePause => {
                            let cur = get_prop_flag(mpv, "pause").unwrap_or(false);
                            set_prop_flag(mpv, "pause", !cur);
                        }
                        Cmd::SeekAbs(secs) => {
                            let target = format!("{:.3}", secs.max(0.0));
                            run_cmd(mpv, &["seek", &target, "absolute"]);
                        }
                        Cmd::SeekRel(delta) => {
                            let d = format!("{delta:.3}");
                            run_cmd(mpv, &["seek", &d, "relative"]);
                        }
                        Cmd::SetVolume(vol) => set_prop_double(mpv, "volume", vol.clamp(0.0, 150.0)),
                        Cmd::SetSpeed(spd) => set_prop_double(mpv, "speed", spd.clamp(0.25, 4.0)),
                        Cmd::SetAudioTrack(Some(id)) => set_prop_str(mpv, "aid", &id.to_string()),
                        Cmd::SetAudioTrack(None) => set_prop_str(mpv, "aid", "no"),
                        Cmd::SetSubTrack(Some(id)) => set_prop_str(mpv, "sid", &id.to_string()),
                        Cmd::SetSubTrack(None) => set_prop_str(mpv, "sid", "no"),
                        Cmd::Resize(w, h) => {
                            if let Ok(mut sz) = shared_c.target_size.lock() {
                                *sz = (w, h);
                            }
                            wake_c.signal();
                        }
                        Cmd::Stop => {
                            run_cmd(mpv, &["stop"]);
                        }
                        Cmd::Quit => {
                            quit = true;
                            break;
                        }
                    }
                }
                if quit {
                    break;
                }

                // Drain mpv events briefly (25 ms wait keeps control latency low).
                let ev = unsafe { mpv_wait_event(mpv, 0.025) };
                if !ev.is_null() {
                    let event_id = unsafe { (*ev).event_id };
                    if event_id == 1 {
                        // MPV_EVENT_SHUTDOWN
                        break;
                    }
                }

                tick_count = tick_count.wrapping_add(1);
                let paused = get_prop_flag(mpv, "pause").unwrap_or(true);
                let idle = get_prop_flag(mpv, "core-idle").unwrap_or(true);
                let eof = get_prop_flag(mpv, "eof-reached").unwrap_or(false);
                if eof && !last_eof {
                    shared_c.eof_event.store(true, Ordering::SeqCst);
                }
                last_eof = eof;
                let pos = get_prop_double(mpv, "time-pos").unwrap_or(0.0);
                let dur = get_prop_double(mpv, "duration").unwrap_or(0.0);
                let vol = get_prop_double(mpv, "volume").unwrap_or(85.0);
                let spd = get_prop_double(mpv, "speed").unwrap_or(1.0);
                let title = get_prop_str(mpv, "media-title").unwrap_or_default();

                // Refresh chapters & track lists roughly every ~0.5s.
                let refresh_meta = tick_count % 15 == 1;
                let (chapters, audio_tracks, sub_tracks) = if refresh_meta {
                    let ch = read_chapters(mpv);
                    let (a, s) = read_tracks(mpv);
                    (Some(ch), Some(a), Some(s))
                } else {
                    (None, None, None)
                };

                if let Ok(mut info) = shared_c.info.lock() {
                    info.playing = !paused && !idle && !eof;
                    info.position = pos;
                    info.duration = dur;
                    info.volume = vol;
                    info.speed = spd;
                    info.eof = eof;
                    info.media_title = title;
                    if let Some(ch) = chapters {
                        info.chapters = ch;
                    }
                    if let Some(a) = audio_tracks {
                        info.audio_tracks = a;
                    }
                    if let Some(s) = sub_tracks {
                        info.sub_tracks = s;
                    }
                }
            }

            // Tear down render context strictly before destroying mpv_handle.
            stop_render.store(true, Ordering::Release);
            wake_c.signal();
            let _ = render_thread.join();
            unsafe {
                mpv_render_context_set_update_callback(rctx, None, ptr::null_mut());
                mpv_render_context_free(rctx);
                mpv_terminate_destroy(mpv);
            }
        });

        Ok(Self { tx, shared, control_thread: Some(control_thread) })
    }

    pub fn load(&self, path: &Path) {
        let _ = self.tx.send(Cmd::Load(path.to_path_buf()));
    }

    pub fn set_paused(&self, paused: bool) {
        let _ = self.tx.send(Cmd::SetPaused(paused));
    }

    pub fn toggle_pause(&self) {
        let _ = self.tx.send(Cmd::TogglePause);
    }

    pub fn seek_abs(&self, secs: f64) {
        let _ = self.tx.send(Cmd::SeekAbs(secs));
    }

    pub fn seek_rel(&self, delta: f64) {
        let _ = self.tx.send(Cmd::SeekRel(delta));
    }

    pub fn set_volume(&self, vol: f64) {
        let _ = self.tx.send(Cmd::SetVolume(vol));
    }

    pub fn set_speed(&self, spd: f64) {
        let _ = self.tx.send(Cmd::SetSpeed(spd));
    }

    pub fn set_audio_track(&self, id: Option<i64>) {
        let _ = self.tx.send(Cmd::SetAudioTrack(id));
    }

    pub fn set_sub_track(&self, id: Option<i64>) {
        let _ = self.tx.send(Cmd::SetSubTrack(id));
    }

    pub fn resize_target(&self, w: u32, h: u32) {
        let _ = self.tx.send(Cmd::Resize(w, h));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }

    pub fn info(&self) -> PlaybackInfo {
        self.shared.info.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn latest_frame_if_newer(&self, last_seq: u64) -> Option<VideoFrame> {
        let guard = self.shared.frame.lock().ok()?;
        let f = guard.as_ref()?;
        (f.seq > last_seq).then(|| f.clone())
    }

    pub fn take_eof(&self) -> bool {
        self.shared.eof_event.swap(false, Ordering::SeqCst)
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
        if let Some(handle) = self.control_thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_and_controls_libmpv_cleanly() {
        let player = MpvPlayer::new().expect("libmpv should initialize");
        player.set_volume(60.0);
        player.set_speed(1.5);
        std::thread::sleep(Duration::from_millis(80));
        let info = player.info();
        assert!((info.volume - 60.0).abs() < 1.0);
        assert!((info.speed - 1.5).abs() < 0.05);
    }

    #[test]
    fn renders_real_video_frame_via_libmpv() {
        let path = std::env::temp_dir().join(format!("valkyrie-video-test-{}.y4m", std::process::id()));
        // Build a 64x64 15-frame YUV4MPEG2 clip filled with Nordic frost cyan (Y=180, U=165, V=95).
        let mut data = b"YUV4MPEG2 W64 H64 F15:1 Ip A1:1 C420jpeg\n".to_vec();
        let y_plane = vec![180u8; 64 * 64];
        let u_plane = vec![165u8; 32 * 32];
        let v_plane = vec![95u8; 32 * 32];
        for _ in 0..15 {
            data.extend_from_slice(b"FRAME\n");
            data.extend_from_slice(&y_plane);
            data.extend_from_slice(&u_plane);
            data.extend_from_slice(&v_plane);
        }
        std::fs::write(&path, &data).expect("write synthetic y4m");

        let player = MpvPlayer::new().expect("libmpv should initialize");
        player.resize_target(128, 128);
        player.load(&path);

        let mut got = None;
        for _ in 0..60 {
            if let Some(frame) = player.latest_frame_if_newer(0) {
                got = Some(frame);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = std::fs::remove_file(&path);

        let frame = got.expect("libmpv render thread should produce an RGBA video frame");
        assert_eq!(frame.width, 128);
        assert_eq!(frame.height, 128);
        assert_eq!(frame.rgba.len(), (128 * 128 * 4) as usize);
        // Check center pixel is bright frost cyan and opaque.
        let center = ((64 * 128 + 64) * 4) as usize;
        let [r, g, b, a] = [frame.rgba[center], frame.rgba[center + 1], frame.rgba[center + 2], frame.rgba[center + 3]];
        assert_eq!(a, 255);
        assert!(b > r && g > 120, "expected frost cyan pixel, got rgba=({r},{g},{b},{a})");
    }
}
