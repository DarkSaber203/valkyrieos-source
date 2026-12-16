//! What a picture says about itself: its size (as shown, after the camera's turn), and from
//! EXIF the time it was taken, camera, lens, exposure, aperture, ISO and focal length.

use std::{fs::File, io::BufReader, path::Path};

use exif::{Exif, In, Tag, Value};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    /// As shown: a portrait photo stored on its side reports its upright size.
    pub width: u32,
    pub height: u32,
    /// When it was taken, in local time read as seconds since 1970.
    pub taken: Option<i64>,
    pub camera: String,
    pub lens: String,
    /// "1/250 s".
    pub exposure: String,
    /// "f/2.8".
    pub aperture: String,
    /// "ISO 200".
    pub iso: String,
    /// "35 mm".
    pub focal: String,
}

pub fn read(path: &Path) -> Meta {
    read_with(path, false)
}

pub fn read_private(path: &Path) -> Meta {
    read_with(path, true)
}

fn read_with(path: &Path, private: bool) -> Meta {
    let exif = File::open(path).ok().and_then(|f| exif::Reader::new().read_from_container(&mut BufReader::new(f)).ok());
    let mut meta = exif.as_ref().map(from_exif).unwrap_or_default();
    let turned = exif.as_ref().map(orientation).is_some_and(|o| (5..=8).contains(&o));
    let stored = image::ImageReader::open(path)
        .ok()
        .and_then(|r| r.with_guessed_format().ok())
        .and_then(|r| r.into_dimensions().ok())
        .or_else(|| {
            if private { crate::pictures::decode_private(path).ok().map(|image| (image.width(), image.height())) }
            else { crate::pictures::dimensions(path) }
        });
    if let Some((w, h)) = stored {
        (meta.width, meta.height) = if turned { (h, w) } else { (w, h) };
    }
    meta
}

/// The EXIF orientation, 1 (as stored) to 8.
pub fn orientation(exif: &Exif) -> u32 {
    exif.get_field(Tag::Orientation, In::PRIMARY).and_then(|f| f.value.get_uint(0)).filter(|o| (1..=8).contains(o)).unwrap_or(1)
}

pub fn from_exif(exif: &Exif) -> Meta {
    let field = |tag| exif.get_field(tag, In::PRIMARY).map(|f| &f.value);
    let text = |tag| field(tag).map(ascii).unwrap_or_default();
    // Cameras write fractions; some programs write other kinds of number.
    let rational = |tag| match field(tag)? {
        Value::Rational(r) => r.first().filter(|r| r.denom != 0).map(|r| r.to_f64()),
        Value::SRational(r) => r.first().filter(|r| r.denom != 0).map(|r| r.to_f64()),
        Value::Float(f) => f.first().map(|f| f64::from(*f)),
        Value::Double(d) => d.first().copied(),
        other => other.get_uint(0).map(f64::from),
    };

    let make = text(Tag::Make);
    let model = text(Tag::Model);
    // Most models already start with the maker's name ("Canon EOS R6").
    let maker = make.to_lowercase().split_whitespace().next().unwrap_or("").to_string();
    let camera = if model.to_lowercase().starts_with(&maker) {
        model
    } else {
        format!("{make} {model}").trim().to_string()
    };
    let taken = [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime]
        .into_iter()
        .find_map(|tag| parse_date(&text(tag)))
        .and_then(|(y, mo, d, h, mi, s)| local_seconds(y, mo, d, h, mi, s));
    let exposure = rational(Tag::ExposureTime)
        .filter(|t| *t > 0.0)
        .map(|t| if t < 1.0 { format!("1/{} s", (1.0 / t).round()) } else { format!("{} s", trim(t)) })
        .unwrap_or_default();
    let aperture = rational(Tag::FNumber).filter(|f| *f > 0.0).map(|f| format!("f/{}", trim(f))).unwrap_or_default();
    let iso = field(Tag::PhotographicSensitivity).and_then(|v| v.get_uint(0)).map(|i| format!("ISO {i}")).unwrap_or_default();
    let focal = rational(Tag::FocalLength).filter(|f| *f > 0.0).map(|f| format!("{} mm", trim(f))).unwrap_or_default();
    Meta { width: 0, height: 0, taken, camera, lens: text(Tag::LensModel), exposure, aperture, iso, focal }
}

/// 2.8 → "2.8", 35.0 → "35".
fn trim(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map(str::to_string).unwrap_or(text)
}

fn ascii(value: &Value) -> String {
    match value {
        Value::Ascii(parts) => parts
            .iter()
            .map(|p| String::from_utf8_lossy(p).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// "2025:03:14 18:02:59" (EXIF's way) into its parts. Cameras with no clock set write zeroes.
pub fn parse_date(text: &str) -> Option<(i32, u32, u32, u32, u32, u32)> {
    let text = text.trim();
    let (date, time) = text.split_once(' ').unwrap_or((text, "00:00:00"));
    let date: Vec<u32> = date.split([':', '-']).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let time: Vec<u32> = time.trim().split(':').take(3).map(|p| p.get(..2).unwrap_or(p).parse().ok()).collect::<Option<_>>()?;
    let [y, mo, d] = date[..] else { return None };
    let (h, mi, s) = (*time.first()?, *time.get(1).unwrap_or(&0), *time.get(2).unwrap_or(&0));
    let valid = (1900..=2200).contains(&y) && (1..=12).contains(&mo) && (1..=31).contains(&d) && h < 24 && mi < 60 && s < 61;
    valid.then_some((y as i32, mo, d, h, mi, s))
}

fn local_seconds(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Option<i64> {
    // SAFETY: mktime reads and normalises only the tm it is given; all zeroes is a valid tm.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = year - 1900;
        tm.tm_mon = month as i32 - 1;
        tm.tm_mday = day as i32;
        tm.tm_hour = hour as i32;
        tm.tm_min = minute as i32;
        tm.tm_sec = second as i32;
        tm.tm_isdst = -1;
        let time = libc::mktime(&mut tm);
        (time != -1).then_some(time)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use exif::{experimental::Writer, Field, Rational};

    /// A TIFF-style EXIF block, as a camera writes one into a JPEG.
    pub fn camera_exif(orientation: u16) -> Vec<u8> {
        let fields = [
            Field { tag: Tag::Make, ifd_num: In::PRIMARY, value: Value::Ascii(vec![b"Canon".to_vec()]) },
            Field { tag: Tag::Model, ifd_num: In::PRIMARY, value: Value::Ascii(vec![b"Canon EOS R6".to_vec()]) },
            Field { tag: Tag::Orientation, ifd_num: In::PRIMARY, value: Value::Short(vec![orientation]) },
            Field {
                tag: Tag::DateTimeOriginal,
                ifd_num: In::PRIMARY,
                value: Value::Ascii(vec![b"2025:03:14 18:02:59".to_vec()]),
            },
            Field { tag: Tag::ExposureTime, ifd_num: In::PRIMARY, value: Value::Rational(vec![Rational { num: 1, denom: 250 }]) },
            Field { tag: Tag::FNumber, ifd_num: In::PRIMARY, value: Value::Rational(vec![Rational { num: 28, denom: 10 }]) },
            Field { tag: Tag::PhotographicSensitivity, ifd_num: In::PRIMARY, value: Value::Short(vec![200]) },
            Field { tag: Tag::FocalLength, ifd_num: In::PRIMARY, value: Value::Rational(vec![Rational { num: 35, denom: 1 }]) },
            Field { tag: Tag::LensModel, ifd_num: In::PRIMARY, value: Value::Ascii(vec![b"RF35mm F1.8".to_vec()]) },
        ];
        let mut writer = Writer::new();
        for f in &fields {
            writer.push_field(f);
        }
        let mut out = std::io::Cursor::new(Vec::new());
        writer.write(&mut out, false).unwrap();
        out.into_inner()
    }

    /// A small JPEG (`width` × `height` as stored) carrying `camera_exif`.
    pub fn camera_jpeg(width: u32, height: u32, orientation: u16) -> Vec<u8> {
        let mut picture = image::RgbImage::new(width, height);
        // The top quarter red, the rest blue, to tell which way up it ended.
        for (_, y, px) in picture.enumerate_pixels_mut() {
            *px = if y < height / 4 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) };
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95).encode_image(&picture).unwrap();
        let tiff = camera_exif(orientation);
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let length = (app1.len() + 2) as u16;
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn camera_details_are_read_and_put_in_words() {
        let exif = exif::Reader::new().read_raw(camera_exif(6)).unwrap();
        let meta = from_exif(&exif);
        assert_eq!(meta.camera, "Canon EOS R6");
        assert_eq!(
            (meta.exposure.as_str(), meta.aperture.as_str(), meta.iso.as_str(), meta.focal.as_str(), meta.lens.as_str()),
            ("1/250 s", "f/2.8", "ISO 200", "35 mm", "RF35mm F1.8")
        );
        assert_eq!(orientation(&exif), 6);
        let taken = meta.taken.unwrap();
        assert_eq!(crate::library::month_of(taken), (2025, 3));
    }

    #[test]
    fn a_sideways_jpeg_reports_its_upright_size() {
        let path = std::env::temp_dir().join(format!("baldr-meta-{}.jpg", std::process::id()));
        std::fs::write(&path, camera_jpeg(40, 20, 6)).unwrap();
        let meta = read(&path);
        assert_eq!((meta.width, meta.height), (20, 40));
        assert_eq!(meta.camera, "Canon EOS R6");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn dates_from_cameras_with_and_without_a_clock() {
        assert_eq!(parse_date("2025:03:14 18:02:59"), Some((2025, 3, 14, 18, 2, 59)));
        assert_eq!(parse_date("2025-03-14 18:02:59.123"), Some((2025, 3, 14, 18, 2, 59)));
        assert_eq!(parse_date("0000:00:00 00:00:00"), None);
        assert_eq!(parse_date("    "), None);
    }
}
