//! Compatibility re-export of the shared libmpv wrapper used by Freyja and Baldr.

pub use valkyrie_theme::mpv::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
    fn renders_a_real_video_frame_through_the_shared_player() {
        let path = std::env::temp_dir().join(format!("valkyrie-video-test-{}.y4m", std::process::id()));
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
        std::fs::write(&path, data).expect("write synthetic y4m");

        let player = MpvPlayer::new().expect("libmpv should initialize");
        player.resize_target(128, 128);
        player.load(&path);
        let mut frame = None;
        for _ in 0..60 {
            if let Some(next) = player.latest_frame_if_newer(0) {
                frame = Some(next);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = std::fs::remove_file(path);
        let frame = frame.expect("the shared libmpv renderer should produce a frame");
        assert_eq!((frame.width, frame.height), (128, 128));
        assert_eq!(frame.rgba.len(), (128 * 128 * 4) as usize);
        let center = ((64 * 128 + 64) * 4) as usize;
        let [r, g, b, a] = [frame.rgba[center], frame.rgba[center + 1], frame.rgba[center + 2], frame.rgba[center + 3]];
        assert_eq!(a, 255);
        assert!(b > r && g > 120, "expected frost cyan pixel, got rgba=({r},{g},{b},{a})");
    }
}
