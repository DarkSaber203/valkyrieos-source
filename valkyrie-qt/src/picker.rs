//! `PickerModel`: colour picker (Super+Shift+C) behind `Picker.qml`.
//! Captures the screen with `grim -t ppm`, encodes a PNG for QML's full-screen background Image,
//! samples pixels and 15x15 magnifier patches directly from the RGB buffer, formats Hex/RGB/HSL,
//! copies via `wl-copy` and notifies.

use std::{
    fs,
    io::Write,
    path::PathBuf,
    pin::Pin,
    process::{Command, Stdio},
    sync::OnceLock,
};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use valkyrie_core::{displays, fileops, i18n::tr, once, run};

pub type Colour = (u8, u8, u8);
pub const CELLS: i32 = 15;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Hex,
    Rgb,
    Hsl,
}

impl Format {
    pub fn next(self) -> Self {
        match self {
            Self::Hex => Self::Rgb,
            Self::Rgb => Self::Hsl,
            Self::Hsl => Self::Hex,
        }
    }
}

/// Hue (degrees), saturation and lightness (percent), rounded.
pub fn to_hsl((r, g, b): Colour) -> (u32, u32, u32) {
    let (r, g, b) = (f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (high + low) / 2.0;
    let spread = high - low;
    if spread == 0.0 {
        return (0, 0, (lightness * 100.0).round() as u32);
    }
    let saturation = spread / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if high == r {
        ((g - b) / spread).rem_euclid(6.0)
    } else if high == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    } * 60.0;
    ((hue.round() as u32) % 360, (saturation * 100.0).round() as u32, (lightness * 100.0).round() as u32)
}

pub fn show(format: Format, colour: Colour) -> String {
    let (r, g, b) = colour;
    match format {
        Format::Hex => format!("#{r:02X}{g:02X}{b:02X}"),
        Format::Rgb => format!("rgb({r}, {g}, {b})"),
        Format::Hsl => {
            let (h, s, l) = to_hsl(colour);
            format!("hsl({h}, {s}%, {l}%)")
        }
    }
}

/// Whether black reads better than white on top of this colour.
pub fn is_light((r, g, b): Colour) -> bool {
    0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b) > 150.0
}

#[derive(Clone, Default)]
pub struct RgbImage {
    pub width: i32,
    pub height: i32,
    pub rgb: Vec<u8>,
}

impl RgbImage {
    pub fn pixel(&self, x: i32, y: i32) -> Option<Colour> {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return None;
        }
        let at = (y as usize * self.width as usize + x as usize) * 3;
        Some((*self.rgb.get(at)?, *self.rgb.get(at + 1)?, *self.rgb.get(at + 2)?))
    }

    pub fn pixel_under(&self, point: (f64, f64), width: f64, height: f64) -> (i32, i32) {
        let x = point.0 / width * f64::from(self.width);
        let y = point.1 / height * f64::from(self.height);
        (x.floor() as i32, y.floor() as i32)
    }
}

/// Parse binary P6 PPM output from `grim -t ppm`.
pub fn parse_ppm(bytes: &[u8]) -> Option<RgbImage> {
    let mut i = 0;
    let next_token = |i: &mut usize| -> Option<&str> {
        while *i < bytes.len() {
            if bytes[*i] == b'#' {
                while *i < bytes.len() && bytes[*i] != b'\n' {
                    *i += 1;
                }
            } else if bytes[*i].is_ascii_whitespace() {
                *i += 1;
            } else {
                break;
            }
        }
        let start = *i;
        while *i < bytes.len() && !bytes[*i].is_ascii_whitespace() && bytes[*i] != b'#' {
            *i += 1;
        }
        if *i == start {
            return None;
        }
        std::str::from_utf8(&bytes[start..*i]).ok()
    };
    if next_token(&mut i)? != "P6" {
        return None;
    }
    let width: i32 = next_token(&mut i)?.parse().ok()?;
    let height: i32 = next_token(&mut i)?.parse().ok()?;
    let maxval: u32 = next_token(&mut i)?.parse().ok()?;
    if width <= 0 || height <= 0 || maxval != 255 || i >= bytes.len() {
        return None;
    }
    // Exactly one whitespace byte separates maxval from raw RGB pixel bytes.
    i += 1;
    let needed = (width as usize).checked_mul(height as usize)?.checked_mul(3)?;
    let rgb = bytes.get(i..i + needed)?;
    Some(RgbImage { width, height, rgb: rgb.to_vec() })
}

struct Captured {
    image: RgbImage,
    png_path: PathBuf,
}

static CAPTURED: OnceLock<Captured> = OnceLock::new();

/// Capture the first screen with `grim` BEFORE starting the Qt window. Returns false on failure.
pub fn capture_screen() -> bool {
    let mut command = Command::new("grim");
    command.args(["-t", "ppm"]);
    let d = displays::read();
    let target = if !d.primary.is_empty() {
        Some(d.primary.as_str())
    } else {
        d.screens.iter().find(|s| s.on).or_else(|| d.screens.first()).map(|s| s.name.as_str())
    };
    if let Some(name) = target {
        if !name.is_empty() {
            command.args(["-o", name]);
        }
    }
    let Ok(out) = command.arg("-").stderr(Stdio::null()).output() else {
        run::notify(&tr("Colour picker"), &tr("The screen could not be captured"));
        return false;
    };
    let Some(image) = out.status.success().then(|| parse_ppm(&out.stdout)).flatten() else {
        run::notify(&tr("Colour picker"), &tr("The screen could not be captured"));
        return false;
    };
    let mut rgba = Vec::with_capacity((image.width as usize) * (image.height as usize) * 4);
    for px in image.rgb.chunks_exact(3) {
        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }
    let Some(png) = crate::png::encode(image.width as u32, image.height as u32, &rgba) else {
        return false;
    };
    let png_path = std::env::temp_dir().join(format!("valkyrie-picker-{}.png", std::process::id()));
    if fs::write(&png_path, png).is_err() {
        return false;
    }
    let _ = CAPTURED.set(Captured { image, png_path });
    true
}

fn copy_text(text: &str) -> bool {
    let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    true
}

fn q(text: &str) -> QString {
    QString::from(text)
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, source)]
        #[qproperty(QString, colour_text)]
        #[qproperty(QString, chip_colour)]
        #[qproperty(bool, dark_ink)]
        /// JSON array of 225 (15x15) #RRGGBB strings around the pointer.
        #[qproperty(QString, grid)]
        #[qproperty(bool, has_colour)]
        #[qproperty(bool, closing)]
        type PickerModel = super::PickerRust;

        #[qinvokable]
        fn hover(self: Pin<&mut PickerModel>, x: f64, y: f64, width: f64, height: f64);

        #[qinvokable]
        fn cycle_format(self: Pin<&mut PickerModel>);

        #[qinvokable]
        fn pick(self: Pin<&mut PickerModel>);

        #[qinvokable]
        fn cleanup(self: Pin<&mut PickerModel>);
    }

    impl cxx_qt::Threading for PickerModel {}
    impl cxx_qt::Initialize for PickerModel {}
}

pub struct PickerRust {
    source: QString,
    colour_text: QString,
    chip_colour: QString,
    dark_ink: bool,
    grid: QString,
    has_colour: bool,
    closing: bool,
    image: RgbImage,
    png_path: Option<PathBuf>,
    format: Format,
    current: Option<Colour>,
}

impl Default for PickerRust {
    fn default() -> Self {
        Self {
            source: QString::default(),
            colour_text: QString::default(),
            chip_colour: QString::default(),
            dark_ink: false,
            grid: QString::from("[]"),
            has_colour: false,
            closing: false,
            image: RgbImage::default(),
            png_path: None,
            format: Format::Hex,
            current: None,
        }
    }
}

impl Drop for PickerRust {
    fn drop(&mut self) {
        if let Some(path) = self.png_path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

impl cxx_qt::Initialize for qobject::PickerModel {
    fn initialize(mut self: Pin<&mut Self>) {
        if let Some(cap) = CAPTURED.get() {
            let uri = fileops::file_uri(&cap.png_path);
            {
                let state = self.as_mut().rust_mut().get_mut();
                state.image = cap.image.clone();
                state.png_path = Some(cap.png_path.clone());
            }
            self.as_mut().set_source(q(&uri));
        } else {
            self.as_mut().set_closing(true);
        }
        let thread = self.qt_thread();
        once::close_when_run_again("picker", move || {
            let _ = thread.queue(|model| model.set_closing(true));
        });
    }
}

impl qobject::PickerModel {
    fn hover(mut self: Pin<&mut Self>, x: f64, y: f64, width: f64, height: f64) {
        if width <= 0.0 || height <= 0.0 || self.image.width <= 0 || self.image.height <= 0 {
            return;
        }
        let (px, py) = self.image.pixel_under((x, y), width, height);
        let Some(centre) = self.image.pixel(px, py) else {
            return;
        };
        let mut cells = Vec::with_capacity((CELLS * CELLS) as usize);
        let half = CELLS / 2;
        for row in 0..CELLS {
            for col in 0..CELLS {
                let (r, g, b) = self.image.pixel(px + col - half, py + row - half).unwrap_or((20, 24, 34));
                cells.push(format!("#{r:02X}{g:02X}{b:02X}"));
            }
        }
        let fmt = self.format;
        self.as_mut().rust_mut().get_mut().current = Some(centre);
        self.as_mut().set_colour_text(q(&show(fmt, centre)));
        self.as_mut().set_chip_colour(q(&show(Format::Hex, centre)));
        self.as_mut().set_dark_ink(is_light(centre));
        self.as_mut().set_grid(q(&serde_json::to_string(&cells).unwrap_or_default()));
        self.as_mut().set_has_colour(true);
    }

    fn cycle_format(mut self: Pin<&mut Self>) {
        let next = self.format.next();
        self.as_mut().rust_mut().get_mut().format = next;
        if let Some(centre) = self.current {
            self.as_mut().set_colour_text(q(&show(next, centre)));
        }
    }

    fn pick(self: Pin<&mut Self>) {
        if let Some(centre) = self.current {
            let text = show(self.format, centre);
            if copy_text(&text) {
                run::notify_quietly(&tr("Colour copied"), &text);
            }
        }
        self.cleanup();
    }

    fn cleanup(mut self: Pin<&mut Self>) {
        if let Some(path) = self.as_mut().rust_mut().get_mut().png_path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_written_three_ways() {
        let aurora = (136, 192, 208);
        assert_eq!(show(Format::Hex, aurora), "#88C0D0");
        assert_eq!(show(Format::Rgb, aurora), "rgb(136, 192, 208)");
        assert_eq!(show(Format::Hsl, aurora), "hsl(193, 43%, 67%)");
        assert_eq!(show(Format::Hex, (0, 0, 0)), "#000000");
        assert_eq!(show(Format::Hsl, (255, 255, 255)), "hsl(0, 0%, 100%)");
        assert_eq!(show(Format::Hsl, (255, 0, 0)), "hsl(0, 100%, 50%)");
        assert_eq!(show(Format::Hsl, (0, 255, 0)), "hsl(120, 100%, 50%)");
        assert_eq!(show(Format::Hsl, (0, 0, 255)), "hsl(240, 100%, 50%)");
        assert_eq!(show(Format::Hsl, (128, 128, 128)), "hsl(0, 0%, 50%)");
        assert_eq!(show(Format::Hsl, (255, 0, 128)), "hsl(330, 100%, 50%)");
    }

    #[test]
    fn the_format_cycles() {
        assert_eq!(Format::Hex.next().next().next(), Format::Hex);
        assert_ne!(Format::Hex.next(), Format::Hex);
    }

    #[test]
    fn pixels_and_ppm_are_read() {
        let mut ppm = b"P6\n# grim\n2 1\n255\n".to_vec();
        ppm.extend_from_slice(&[200, 100, 50, 10, 20, 30]);
        let img = parse_ppm(&ppm).unwrap();
        assert_eq!((img.width, img.height), (2, 1));
        assert_eq!(img.pixel(0, 0), Some((200, 100, 50)));
        assert_eq!(img.pixel(1, 0), Some((10, 20, 30)));
        assert_eq!(img.pixel(2, 0), None);
        assert_eq!(img.pixel(-1, 0), None);
    }

    #[test]
    fn window_points_map_onto_picture_pixels() {
        let img = RgbImage { width: 200, height: 100, rgb: vec![0; 200 * 100 * 3] };
        assert_eq!(img.pixel_under((0.0, 0.0), 100.0, 50.0), (0, 0));
        assert_eq!(img.pixel_under((50.0, 25.0), 100.0, 50.0), (100, 50));
        assert_eq!(img.pixel_under((99.9, 49.9), 100.0, 50.0), (199, 99));
        assert!(img.pixel(200, 100).is_none());
    }

    #[test]
    fn black_or_white_ink() {
        assert!(is_light((255, 255, 255)));
        assert!(!is_light((0, 0, 0)));
        assert!(!is_light((40, 60, 120)));
        assert!(is_light((236, 239, 244)));
    }
}
