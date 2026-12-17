//! The picture on the lock screen, drawn in pure Rust with tiny-skia and cosmic-text.

use std::ffi::CStr;

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Weight};
use image::{imageops::FilterType, RgbaImage};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform,
};
use valkyrie_core::{
    avatar,
    config::Settings,
    run,
    theme::{self, Theme},
};

/// Cubic-bezier control-point distance for a 90-degree circular arc: 4 * (sqrt(2) - 1) / 3.
const KAPPA: f32 = 0.552_284_8;
/// Pango sizes were points at 96 DPI; convert to pixels so the layout matches.
const PT_TO_PX: f32 = 96.0 / 72.0;

pub struct View<'a> {
    pub user: &'a str,
    pub length: usize,
    pub message: &'a str,
    pub failed: bool,
    pub caps_lock: bool,
    pub fingerprint: bool,
    pub media: &'a str,
    /// How far the card is pushed sideways, for the shake after a wrong password.
    pub shift: f64,
}

pub struct Painter {
    /// 40 to 100: how see-through the card is, as on the desktop's windows.
    opacity: u32,
    /// High contrast: no blur, a solid card and a thick outline.
    contrast: bool,
    clock_24h: bool,
    theme: &'static Theme,
    accent: &'static str,
    wallpaper: Option<RgbaImage>,
    avatar: Option<Pixmap>,
    background: Option<Pixmap>,
    font_system: FontSystem,
    swash_cache: SwashCache,
    font_family: Option<String>,
}

fn color(hex: &str, alpha: f32) -> Color {
    let [r, g, b] = theme::rgb(hex);
    Color::from_rgba(f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, alpha.clamp(0.0, 1.0))
        .unwrap_or(Color::BLACK)
}

fn paint_rgba(hex: &str, alpha: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color(hex, alpha));
    paint.anti_alias = true;
    paint
}

fn paint_raw(r: f32, g: f32, b: f32, alpha: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba(r, g, b, alpha).unwrap_or(Color::BLACK));
    paint.anti_alias = true;
    paint
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<Path> {
    let r = radius.clamp(0.0, (w / 2.0).min(h / 2.0));
    let k = r * KAPPA;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn fill_path(pixmap: &mut Pixmap, path: &Path, paint: &Paint) {
    pixmap.fill_path(path, paint, FillRule::Winding, Transform::identity(), None);
}

fn stroke_path(pixmap: &mut Pixmap, path: &Path, paint: &Paint, width: f32) {
    let stroke = Stroke { width, ..Stroke::default() };
    pixmap.stroke_path(path, paint, &stroke, Transform::identity(), None);
}

fn format_local_time(format: &CStr) -> Option<String> {
    let tm = run::local_time()?;
    let mut buf = [0u8; 128];
    // SAFETY: buf is valid writable memory of length buf.len(); format is NUL-terminated;
    // tm is a valid libc::tm from localtime_r.
    let len = unsafe { libc::strftime(buf.as_mut_ptr().cast(), buf.len(), format.as_ptr(), &tm) };
    if len == 0 {
        return None;
    }
    String::from_utf8(buf[..len].to_vec()).ok()
}

/// Prefer Inter if installed, else Noto Sans, else the system sans-serif fallback.
fn pick_font_family(font_system: &FontSystem) -> Option<String> {
    for preferred in ["Inter", "Noto Sans"] {
        let found = font_system
            .db()
            .faces()
            .any(|face| face.families.iter().any(|(name, _)| name.eq_ignore_ascii_case(preferred)));
        if found {
            return Some(preferred.to_string());
        }
    }
    None
}

/// Average each sample with its neighbours `r` either side, the ends repeating.
fn blur_row(line: &[u8], out: &mut [u8], r: usize) {
    let n = line.len();
    if n == 0 {
        return;
    }
    let window = (2 * r + 1) as u32;
    let get = |i: isize| u32::from(line[i.clamp(0, n as isize - 1) as usize]);
    let mut sum: u32 = (-(r as isize)..=r as isize).map(get).sum();
    for (i, slot) in out.iter_mut().enumerate().take(n) {
        *slot = (sum / window) as u8;
        sum += get(i as isize + r as isize + 1);
        sum -= get(i as isize - r as isize);
    }
}

/// Blur a picture three times over, which looks close to a Gaussian blur.
fn box_blur(pixmap: &mut Pixmap, r: usize) {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let stride = width * 4;
    let data = pixmap.data_mut();
    let (mut line, mut out) = (vec![0u8; width.max(height)], vec![0u8; width.max(height)]);
    for _ in 0..3 {
        for channel in 0..4 {
            for y in 0..height {
                for x in 0..width {
                    line[x] = data[y * stride + x * 4 + channel];
                }
                blur_row(&line[..width], &mut out[..width], r);
                for x in 0..width {
                    data[y * stride + x * 4 + channel] = out[x];
                }
            }
            for x in 0..width {
                for y in 0..height {
                    line[y] = data[y * stride + x * 4 + channel];
                }
                blur_row(&line[..height], &mut out[..height], r);
                for y in 0..height {
                    data[y * stride + x * 4 + channel] = out[y];
                }
            }
        }
    }
}

/// Blend one premultiplied RGBA source pixel over a premultiplied RGBA destination pixel.
#[inline]
fn blend_over(dst: &mut [u8], sr: u8, sg: u8, sb: u8, sa: u8) {
    if sa == 0 {
        return;
    }
    if sa == 255 {
        dst[0] = sr;
        dst[1] = sg;
        dst[2] = sb;
        dst[3] = 255;
        return;
    }
    let inv = 255 - u32::from(sa);
    dst[0] = (u32::from(sr) + (u32::from(dst[0]) * inv + 127) / 255).min(255) as u8;
    dst[1] = (u32::from(sg) + (u32::from(dst[1]) * inv + 127) / 255).min(255) as u8;
    dst[2] = (u32::from(sb) + (u32::from(dst[2]) * inv + 127) / 255).min(255) as u8;
    dst[3] = (u32::from(sa) + (u32::from(dst[3]) * inv + 127) / 255).min(255) as u8;
}

/// Cover-crop an image into a smooth anti-aliased circular `diameter x diameter` premultiplied Pixmap.
fn circular_avatar(picture: &RgbaImage, diameter: u32) -> Option<Pixmap> {
    if picture.width() == 0 || picture.height() == 0 || diameter == 0 {
        return None;
    }
    let scale = (diameter as f64 / picture.width() as f64).max(diameter as f64 / picture.height() as f64);
    let scaled_w = ((picture.width() as f64) * scale).ceil().max(diameter as f64) as u32;
    let scaled_h = ((picture.height() as f64) * scale).ceil().max(diameter as f64) as u32;
    let scaled = image::imageops::resize(picture, scaled_w, scaled_h, FilterType::Lanczos3);
    let off_x = (scaled_w - diameter) / 2;
    let off_y = (scaled_h - diameter) / 2;

    let mut pixmap = Pixmap::new(diameter, diameter)?;
    let dst = pixmap.data_mut();
    let radius = diameter as f32 / 2.0;
    for y in 0..diameter {
        let dy = y as f32 + 0.5 - radius;
        for x in 0..diameter {
            let dx = x as f32 + 0.5 - radius;
            let dist = dx.hypot(dy);
            let cov = (radius - dist).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let [r, g, b, a] = scaled.get_pixel(off_x + x, off_y + y).0;
            let eff_a = (f32::from(a) * cov).round().clamp(0.0, 255.0) as u8;
            if eff_a == 0 {
                continue;
            }
            let idx = ((y * diameter + x) * 4) as usize;
            dst[idx] = ((u32::from(r) * u32::from(eff_a) + 127) / 255) as u8;
            dst[idx + 1] = ((u32::from(g) * u32::from(eff_a) + 127) / 255) as u8;
            dst[idx + 2] = ((u32::from(b) * u32::from(eff_a) + 127) / 255) as u8;
            dst[idx + 3] = eff_a;
        }
    }
    Some(pixmap)
}

/// Decode an image file by sniffing its header bytes (works even when the file has no extension,
/// such as `/var/lib/AccountsService/icons/USER` or `~/.face`).
fn load_image(path: &std::path::Path) -> Option<RgbaImage> {
    image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()
        .map(|img| img.into_rgba8())
}

impl Painter {
    pub fn new(user: &str) -> Painter {
        let settings = Settings::load();
        // The picture of the desktop that was showing when the screen locked.
        let path = valkyrie_core::wallpaper::still_picture(&settings, valkyrie_core::odin::workspaces().0);
        let wallpaper = load_image(&path).or_else(|| {
            load_image(std::path::Path::new(valkyrie_core::config::DEFAULT_WALLPAPER))
        });
        let avatar_img = avatar::path_for(user)
            .as_deref()
            .and_then(load_image)
            .and_then(|img| circular_avatar(&img, 56));
        Self::from_parts(settings, wallpaper, avatar_img)
    }

    fn from_parts(settings: Settings, wallpaper: Option<RgbaImage>, avatar: Option<Pixmap>) -> Painter {
        let font_system = FontSystem::new();
        let font_family = pick_font_family(&font_system);
        Painter {
            opacity: settings.window_opacity,
            contrast: settings.theme == "contrast",
            clock_24h: settings.clock_24h,
            theme: theme::theme(&settings.theme),
            accent: theme::accent(&settings.accent),
            wallpaper,
            avatar,
            background: None,
            font_system,
            swash_cache: SwashCache::new(),
            font_family,
        }
    }

    /// A single line of text centred on `middle`, with its top at `top`.
    fn draw_text(
        &mut self,
        pixmap: &mut Pixmap,
        words: &str,
        size_pt: f32,
        weight: Weight,
        hex: &str,
        middle: f32,
        top: f32,
    ) {
        if words.is_empty() {
            return;
        }
        let font_size = size_pt * PT_TO_PX;
        let line_height = (font_size * 1.25).ceil();
        let mut buffer = Buffer::new(&mut self.font_system, Metrics::new(font_size, line_height));
        buffer.set_size(&mut self.font_system, None, None);
        let family = match self.font_family.as_deref() {
            Some(name) => Family::Name(name),
            None => Family::SansSerif,
        };
        let attrs = Attrs::new().family(family).weight(weight);
        buffer.set_text(&mut self.font_system, words, attrs, Shaping::Advanced);
        buffer.shape_until_scroll(&mut self.font_system, false);

        let Some(run) = buffer.layout_runs().next() else { return };
        let origin_x = (middle - run.line_w / 2.0).round();
        let origin_y = top.round();
        let [cr, cg, cb] = theme::rgb(hex);
        let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
        let data = pixmap.data_mut();

        for glyph in run.glyphs {
            let physical = glyph.physical((origin_x, origin_y), 1.0);
            let Some(img) = self.swash_cache.get_image(&mut self.font_system, physical.cache_key) else {
                continue;
            };
            let gw = img.placement.width as i32;
            let gh = img.placement.height as i32;
            if gw <= 0 || gh <= 0 {
                continue;
            }
            let base_x = physical.x + img.placement.left;
            let base_y = physical.y + run.line_y.round() as i32 - img.placement.top;

            match img.content {
                SwashContent::Mask => {
                    for sy in 0..gh {
                        let dy = base_y + sy;
                        if dy < 0 || dy >= ph {
                            continue;
                        }
                        let row_off = (dy as usize) * (pw as usize) * 4;
                        let src_row = (sy as usize) * (gw as usize);
                        for sx in 0..gw {
                            let dx = base_x + sx;
                            if dx < 0 || dx >= pw {
                                continue;
                            }
                            let a = img.data[src_row + sx as usize];
                            if a == 0 {
                                continue;
                            }
                            let sr = ((u32::from(cr) * u32::from(a) + 127) / 255) as u8;
                            let sg = ((u32::from(cg) * u32::from(a) + 127) / 255) as u8;
                            let sb = ((u32::from(cb) * u32::from(a) + 127) / 255) as u8;
                            blend_over(&mut data[row_off + (dx as usize) * 4..], sr, sg, sb, a);
                        }
                    }
                }
                SwashContent::Color => {
                    for sy in 0..gh {
                        let dy = base_y + sy;
                        if dy < 0 || dy >= ph {
                            continue;
                        }
                        let row_off = (dy as usize) * (pw as usize) * 4;
                        let src_row = (sy as usize) * (gw as usize) * 4;
                        for sx in 0..gw {
                            let dx = base_x + sx;
                            if dx < 0 || dx >= pw {
                                continue;
                            }
                            let p = &img.data[src_row + (sx as usize) * 4..];
                            let a = p[3];
                            if a == 0 {
                                continue;
                            }
                            let sr = ((u32::from(p[0]) * u32::from(a) + 127) / 255) as u8;
                            let sg = ((u32::from(p[1]) * u32::from(a) + 127) / 255) as u8;
                            let sb = ((u32::from(p[2]) * u32::from(a) + 127) / 255) as u8;
                            blend_over(&mut data[row_off + (dx as usize) * 4..], sr, sg, sb, a);
                        }
                    }
                }
                SwashContent::SubpixelMask => {
                    for sy in 0..gh {
                        let dy = base_y + sy;
                        if dy < 0 || dy >= ph {
                            continue;
                        }
                        let row_off = (dy as usize) * (pw as usize) * 4;
                        let src_row = (sy as usize) * (gw as usize) * 4;
                        for sx in 0..gw {
                            let dx = base_x + sx;
                            if dx < 0 || dx >= pw {
                                continue;
                            }
                            let p = &img.data[src_row + (sx as usize) * 4..];
                            let a = ((u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) / 3) as u8;
                            if a == 0 {
                                continue;
                            }
                            let sr = ((u32::from(cr) * u32::from(a) + 127) / 255) as u8;
                            let sg = ((u32::from(cg) * u32::from(a) + 127) / 255) as u8;
                            let sb = ((u32::from(cb) * u32::from(a) + 127) / 255) as u8;
                            blend_over(&mut data[row_off + (dx as usize) * 4..], sr, sg, sb, a);
                        }
                    }
                }
            }
        }
    }

    /// The wallpaper covering a surface of this size, cropping whatever hangs over.
    fn cover(&self, width: u32, height: u32) -> Option<Pixmap> {
        let mut pixmap = Pixmap::new(width, height)?;
        pixmap.fill(color("#0D0F14", 1.0));
        if let Some(picture) = &self.wallpaper {
            if picture.width() > 0 && picture.height() > 0 {
                let scale = (width as f64 / picture.width() as f64).max(height as f64 / picture.height() as f64);
                let scaled_w = ((picture.width() as f64) * scale).ceil().max(width as f64) as u32;
                let scaled_h = ((picture.height() as f64) * scale).ceil().max(height as f64) as u32;
                let scaled = image::imageops::resize(picture, scaled_w, scaled_h, FilterType::Triangle);
                let off_x = (scaled_w - width) / 2;
                let off_y = (scaled_h - height) / 2;
                let dst = pixmap.data_mut();
                for y in 0..height {
                    for x in 0..width {
                        let [r, g, b, a] = scaled.get_pixel(off_x + x, off_y + y).0;
                        let idx = ((y * width + x) * 4) as usize;
                        if a == 255 {
                            dst[idx] = r;
                            dst[idx + 1] = g;
                            dst[idx + 2] = b;
                            dst[idx + 3] = 255;
                        } else {
                            let sr = ((u32::from(r) * u32::from(a) + 127) / 255) as u8;
                            let sg = ((u32::from(g) * u32::from(a) + 127) / 255) as u8;
                            let sb = ((u32::from(b) * u32::from(a) + 127) / 255) as u8;
                            blend_over(&mut dst[idx..], sr, sg, sb, a);
                        }
                    }
                }
            }
        }
        Some(pixmap)
    }

    /// The wallpaper, blurred and dimmed, worked out once for each screen size. High contrast
    /// keeps it sharp and dark so that nothing busy sits behind the text.
    fn background(&mut self, width: u32, height: u32) -> Option<Pixmap> {
        if let Some(done) = &self.background {
            if done.width() == width && done.height() == height {
                return Some(done.clone());
            }
        }
        let mut pixmap = Pixmap::new(width, height)?;
        if self.contrast {
            pixmap.fill(Color::BLACK);
        } else {
            // Blurred small, where it is cheap, then stretched back up.
            let factor = 4;
            let mut small = self.cover((width / factor).max(1), (height / factor).max(1))?;
            box_blur(&mut small, 6);
            let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
            let transform = Transform::from_scale(
                width as f32 / small.width() as f32,
                height as f32 / small.height() as f32,
            );
            pixmap.draw_pixmap(0, 0, small.as_ref(), &paint, transform, None);
            if let Some(rect) = Rect::from_xywh(0.0, 0.0, width as f32, height as f32) {
                pixmap.fill_rect(rect, &paint_raw(0.05, 0.06, 0.08, 0.35), Transform::identity(), None);
            }
        }
        self.background = Some(pixmap.clone());
        Some(pixmap)
    }

    /// How much of the wallpaper shows through the card.
    fn card_alpha(&self) -> f32 {
        if self.contrast {
            1.0
        } else {
            0.35 + 0.55 * (self.opacity.clamp(40, 100) as f32 - 40.0) / 60.0
        }
    }

    /// Draw the lock screen and return premultiplied BGRA bytes (`wl_shm::Format::Argb8888`).
    pub fn paint(&mut self, width: u32, height: u32, view: &View) -> Option<Vec<u8>> {
        if width == 0 || height == 0 {
            return None;
        }
        let mut pixmap = self.background(width, height)?;

        let middle = width as f32 / 2.0;
        let card_top = height as f32 / 2.0 - 70.0;

        let clock_fmt = if self.clock_24h { c"%H:%M" } else { c"%-I:%M %p" };
        let clock = format_local_time(clock_fmt).unwrap_or_default();
        let date = format_local_time(c"%A, %B %-d").unwrap_or_default();

        let clock_color = if self.contrast { "#FFFFFF" } else { self.theme.text };
        self.draw_text(&mut pixmap, &clock, 60.0, Weight::LIGHT, clock_color, middle, card_top - 190.0);
        self.draw_text(&mut pixmap, &date, 15.0, Weight::NORMAL, clock_color, middle, card_top - 78.0);

        // Everything from here on is the card, which may be shaking.
        let middle = middle + view.shift as f32;
        // Taller when the playing track is shown, so its two lines are not pressed against the edge.
        let (card_width, card_height) = (380.0_f32, if view.media.is_empty() { 250.0_f32 } else { 280.0 });
        let left = middle - card_width / 2.0;

        if !self.contrast {
            // A soft shadow: a few fainter and larger outlines.
            let shadow = paint_raw(0.0, 0.0, 0.0, 0.07);
            for step in (1..=4).rev() {
                let grow = step as f32 * 6.0;
                if let Some(path) = rounded_rect(
                    left - grow,
                    card_top - grow + 8.0,
                    card_width + 2.0 * grow,
                    card_height + 2.0 * grow,
                    22.0 + grow,
                ) {
                    fill_path(&mut pixmap, &path, &shadow);
                }
            }
        }
        if let Some(card) = rounded_rect(left, card_top, card_width, card_height, 22.0) {
            fill_path(&mut pixmap, &card, &paint_rgba(self.theme.panel, self.card_alpha()));
            if self.contrast {
                stroke_path(&mut pixmap, &card, &paint_rgba("#FFFFFF", 1.0), 3.0);
            } else {
                // A thin light edge, as on glass.
                stroke_path(&mut pixmap, &card, &paint_raw(1.0, 1.0, 1.0, 0.20), 1.0);
            }
        }

        // The user: profile picture if set, otherwise a circle with their first letter, then the name.
        let accent = if self.contrast { theme::CONTRAST_ACCENT } else { self.accent };
        if let Some(photo) = &self.avatar {
            let paint = PixmapPaint::default();
            pixmap.draw_pixmap(
                (middle - 28.0).round() as i32,
                (card_top + 22.0).round() as i32,
                photo.as_ref(),
                &paint,
                Transform::identity(),
                None,
            );
            if let Some(ring) = PathBuilder::from_circle(middle, card_top + 50.0, 28.0) {
                stroke_path(&mut pixmap, &ring, &paint_rgba(accent, 1.0), if self.contrast { 2.5 } else { 1.5 });
            }
        } else {
            if let Some(avatar) = PathBuilder::from_circle(middle, card_top + 50.0, 28.0) {
                fill_path(&mut pixmap, &avatar, &paint_rgba(accent, if self.contrast { 1.0 } else { 0.25 }));
                stroke_path(&mut pixmap, &avatar, &paint_rgba(accent, 1.0), 1.5);
            }
            let initial = view.user.chars().next().map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect());
            let initial_color = if self.contrast { "#000000" } else { self.theme.text };
            self.draw_text(&mut pixmap, &initial, 22.0, Weight::MEDIUM, initial_color, middle, card_top + 32.0);
        }

        self.draw_text(&mut pixmap, view.user, 14.0, Weight::BOLD, self.theme.text, middle, card_top + 90.0);
        let hint = if view.fingerprint {
            "Touch the fingerprint sensor or type your password"
        } else {
            "Type your password and press Enter"
        };
        self.draw_text(&mut pixmap, hint, 10.0, Weight::NORMAL, self.theme.dim, middle, card_top + 118.0);

        if let Some(input) = rounded_rect(middle - 160.0, card_top + 150.0, 320.0, 44.0, 12.0) {
            fill_path(
                &mut pixmap,
                &input,
                &paint_rgba(self.theme.raised, if self.contrast { 1.0 } else { 0.6 }),
            );
            let border = if view.failed { "#BF616A" } else { accent };
            stroke_path(&mut pixmap, &input, &paint_rgba(border, 1.0), if self.contrast { 3.0 } else { 1.5 });
        }

        // One dot per character, up to what fits.
        let dots = view.length.min(22);
        let dot_paint = paint_rgba(self.theme.text, 1.0);
        for index in 0..dots {
            let x = middle - (dots as f32 - 1.0) * 6.5 + index as f32 * 13.0;
            if let Some(dot) = PathBuilder::from_circle(x, card_top + 172.0, 4.0) {
                fill_path(&mut pixmap, &dot, &dot_paint);
            }
        }

        let note = if view.message.is_empty() && view.caps_lock { "Caps Lock is on" } else { view.message };
        let note_color = if view.failed { "#E5A0A6" } else { self.theme.dim };
        self.draw_text(&mut pixmap, note, 10.0, Weight::NORMAL, note_color, middle, card_top + 212.0);
        if !view.media.is_empty() {
            self.draw_text(&mut pixmap, view.media, 9.0, Weight::MEDIUM, accent, middle, card_top + 234.0);
            self.draw_text(&mut pixmap, "Use media keys to control playback", 8.0, Weight::NORMAL, self.theme.dim, middle, card_top + 252.0);
        }

        // Wayland Argb8888 is premultiplied BGRA in little-endian memory; tiny-skia is premultiplied RGBA.
        let mut bytes = pixmap.take();
        for pixel in bytes.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_line_stays_flat() {
        let line = [90u8; 10];
        let mut out = [0u8; 10];
        blur_row(&line, &mut out, 3);
        assert_eq!(out, line);
    }

    #[test]
    fn a_spike_spreads_and_nothing_is_lost_in_the_middle() {
        let mut line = [0u8; 21];
        line[10] = 70;
        let mut out = [0u8; 21];
        blur_row(&line, &mut out, 3);
        // Seven samples share the spike.
        assert_eq!(out[10], 10);
        assert_eq!(out[7], 10);
        assert_eq!(out[13], 10);
        assert_eq!(out[6], 0);
        assert_eq!(out.iter().map(|v| u32::from(*v)).sum::<u32>(), 70);
    }

    #[test]
    fn a_short_line_is_fine() {
        let mut out = [0u8; 2];
        blur_row(&[10, 20], &mut out, 6);
        assert!(out[0] >= 10 && out[1] <= 20);
        blur_row(&[], &mut [], 6);
    }

    #[test]
    fn paint_draws_non_empty_frame_in_normal_and_contrast_modes() {
        let wallpaper = RgbaImage::from_fn(64, 48, |x, y| {
            image::Rgba([(x * 4) as u8, (y * 5) as u8, 140, 255])
        });
        let view = View {
            user: "valkyrie",
            length: 6,
            message: "Wrong password. Try again.",
            failed: true,
            caps_lock: true,
            fingerprint: false,
            media: "Artist — Track",
            shift: 4.0,
        };
        let avatar_src = RgbaImage::from_fn(80, 60, |_, _| image::Rgba([136, 192, 208, 255]));
        // Verify magic-byte decoding works for extensionless files like AccountsService icons.
        let extless = std::env::temp_dir().join(format!("valkyrie-lock-avatar-{}", std::process::id()));
        avatar_src.save_with_format(&extless, image::ImageFormat::Png).unwrap();
        let decoded = load_image(&extless).expect("extensionless PNG should decode");
        let _ = std::fs::remove_file(&extless);
        let avatar_pix = circular_avatar(&decoded, 56).expect("circular avatar");
        // Corner outside circle is transparent; centre is opaque.
        assert_eq!(avatar_pix.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(avatar_pix.pixel(28, 28).unwrap().alpha(), 255);
        for (theme_id, av) in [("dark", None), ("dark", Some(avatar_pix.clone())), ("contrast", Some(avatar_pix))] {
            let mut settings = Settings::default();
            settings.theme = theme_id.into();
            let mut painter = Painter::from_parts(settings, Some(wallpaper.clone()), av);
            let buf = painter.paint(1280, 800, &view).expect("frame should render");
            assert_eq!(buf.len(), 1280 * 800 * 4);
            // Every pixel should be opaque and the card/text should produce visible contrast.
            assert!(buf.chunks_exact(4).all(|p| p[3] == 255));
            let first = &buf[0..4];
            assert!(buf.chunks_exact(4).any(|p| p != first));
        }
    }
}
