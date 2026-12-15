//! Screenshot editor: crop a picture, draw on it, point at things with arrows, write on it, hide
//! private parts, then copy or save it. Open it with `valkyrie-snip PICTURE`; Super+Shift+A takes
//! a screenshot of an area and opens it here.
//!
//! Keys: P pen, H highlighter, A arrow, R box, T text, X hide, C crop. Ctrl+Z undoes, Ctrl+Shift+Z
//! redoes, Ctrl+C copies the picture, Ctrl+S saves it.

use std::{
    io::Write,
    path::{Path, PathBuf},
    pin::Pin,
    process::{Command, Stdio},
};

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use serde::Serialize;
use valkyrie_core::{dirs, fileops, i18n::tr};

pub type Point = (f64, f64);
pub type Rgb = (f64, f64, f64);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Pen,
    Highlighter,
    Arrow,
    Box,
    Text,
    Hide,
    Crop,
}

pub const COLOURS: [Rgb; 6] = [
    (0.93, 0.27, 0.31),
    (0.98, 0.74, 0.18),
    (0.31, 0.78, 0.42),
    (0.36, 0.60, 1.00),
    (1.00, 1.00, 1.00),
    (0.05, 0.06, 0.09),
];

/// One thing drawn on the picture. Points are in the picture's own pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Pen { points: Vec<Point>, colour: Rgb, width: f64 },
    Highlight { points: Vec<Point>, colour: Rgb, width: f64 },
    Arrow { from: Point, to: Point, colour: Rgb, width: f64 },
    Box { from: Point, to: Point, colour: Rgb, width: f64 },
    Text { at: Point, text: String, colour: Rgb, size: f64 },
    Hide { from: Point, to: Point },
    Crop { from: Point, to: Point },
}

/// The edits made so far, with what was undone kept so it can be brought back.
#[derive(Default)]
pub struct Edits {
    pub marks: Vec<Mark>,
    pub undone: Vec<Mark>,
    /// Goes up with every change, so "has anything changed since saving" is a comparison.
    pub version: u64,
}

impl Edits {
    pub fn add(&mut self, mark: Mark) {
        self.marks.push(mark);
        self.undone.clear();
        self.version += 1;
    }

    pub fn undo(&mut self) -> bool {
        let Some(mark) = self.marks.pop() else { return false };
        self.undone.push(mark);
        self.version += 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(mark) = self.undone.pop() else { return false };
        self.marks.push(mark);
        self.version += 1;
        true
    }
}

// ---- Geometry

/// x, y, width, height of the box with these two corners.
pub fn bounds(a: Point, b: Point) -> (f64, f64, f64, f64) {
    (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
}

/// The two short lines that make the head of an arrow ending at `to`.
pub fn arrow_head(from: Point, to: Point, width: f64) -> [Point; 2] {
    let angle = (to.1 - from.1).atan2(to.0 - from.0);
    let length = (width * 4.5).max(16.0);
    let spread = 0.45;
    let barb = |turn: f64| (to.0 - length * (angle + turn).cos(), to.1 - length * (angle + turn).sin());
    [barb(spread), barb(-spread)]
}

/// The part of the picture to keep: the last crop, kept inside the picture, or all of it.
pub fn crop_rect(marks: &[Mark], size: (i32, i32)) -> (i32, i32, i32, i32) {
    let whole = (0, 0, size.0.max(1), size.1.max(1));
    let Some((from, to)) =
        marks.iter().rev().find_map(|m| if let Mark::Crop { from, to } = m { Some((*from, *to)) } else { None })
    else {
        return whole;
    };
    let (x, y, w, h) = bounds(from, to);
    let (left, top) = (
        x.floor().clamp(0.0, f64::from((size.0 - 1).max(0))),
        y.floor().clamp(0.0, f64::from((size.1 - 1).max(0))),
    );
    let right = (x + w).ceil().clamp(left + 1.0, f64::from(size.0.max(1)));
    let bottom = (y + h).ceil().clamp(top + 1.0, f64::from(size.1.max(1)));
    (left as i32, top as i32, (right - left) as i32, (bottom - top) as i32)
}

/// How a picture is fitted into the window: shrunk if it is too big, never stretched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
}

impl Fit {
    pub fn new(image: (f64, f64), area: (f64, f64)) -> Self {
        let scale = (area.0 / image.0.max(1.0)).min(area.1 / image.1.max(1.0)).min(1.0).max(0.01);
        Self {
            scale,
            x: ((area.0 - image.0 * scale) / 2.0).floor(),
            y: ((area.1 - image.1 * scale) / 2.0).floor(),
        }
    }

    pub fn to_image(self, p: Point) -> Point {
        ((p.0 - self.x) / self.scale, (p.1 - self.y) / self.scale)
    }
}

/// Pen width in the picture's pixels for a step of 1 to 10, so a mark looks the same on a small
/// picture and a large one.
pub fn line_width(image: (i32, i32), step: f64) -> f64 {
    (f64::from(image.0.max(image.1)) / 250.0).max(2.0) * step / 3.0
}

pub fn text_size(image: (i32, i32), step: f64) -> f64 {
    (f64::from(image.0.max(image.1)) / 60.0).max(14.0) * step / 3.0
}

/// "Name edited.png" beside the original, or "Name edited 2.png" and so on if that is taken.
pub fn output_path(source: &Path) -> PathBuf {
    let folder = source.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Picture".into());
    let mut path = folder.join(format!("{stem} edited.png"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem} edited {n}.png"));
        n += 1;
    }
    path
}

fn contrast((r, g, b): Rgb) -> Rgb {
    if 0.299 * r + 0.587 * g + 0.114 * b > 0.6 {
        (0.05, 0.06, 0.09)
    } else {
        (1.0, 1.0, 1.0)
    }
}

fn rgb_hex((r, g, b): Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", (r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8)
}

fn copy_png(bytes: &[u8]) -> bool {
    let Ok(mut child) = Command::new("wl-copy")
        .args(["--type", "image/png"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(bytes);
    }
    child.wait().is_ok_and(|s| s.success())
}

fn friendly_path(path: &Path) -> String {
    let home = dirs::home();
    path.strip_prefix(&home)
        .map_or_else(|_| path.display().to_string(), |r| format!("~/{}", r.display()))
}

fn file_url(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map(|d| d.join(path)).unwrap_or_else(|_| path.to_path_buf())
    };
    let mut out = String::from("file://");
    for byte in abs.to_string_lossy().as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(*byte as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---- QML Bridge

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
        #[qproperty(QString, image_url)]
        #[qproperty(QString, source_path)]
        #[qproperty(bool, has_source)]
        #[qproperty(QString, tool)]
        #[qproperty(i32, colour_index)]
        #[qproperty(f64, step)]
        #[qproperty(bool, can_undo)]
        #[qproperty(bool, can_redo)]
        #[qproperty(bool, dirty)]
        #[qproperty(QString, status_text)]
        #[qproperty(QString, marks_json)]
        #[qproperty(QString, crop_json)]
        #[qproperty(QString, colours_json)]
        #[qproperty(i32, paint_seq)]
        type SnipModel = super::SnipRust;

        #[qinvokable]
        fn set_image_size(self: Pin<&mut SnipModel>, width: i32, height: i32);

        #[qinvokable]
        fn choose_tool(self: Pin<&mut SnipModel>, name: &QString);

        #[qinvokable]
        fn choose_colour(self: Pin<&mut SnipModel>, index: i32);

        #[qinvokable]
        fn choose_step(self: Pin<&mut SnipModel>, value: f64);

        #[qinvokable]
        fn begin_mark(self: Pin<&mut SnipModel>, x: f64, y: f64);

        #[qinvokable]
        fn update_mark(self: Pin<&mut SnipModel>, x: f64, y: f64);

        #[qinvokable]
        fn finish_mark(self: Pin<&mut SnipModel>);

        #[qinvokable]
        fn add_text(self: Pin<&mut SnipModel>, x: f64, y: f64, text: &QString);

        #[qinvokable]
        fn undo(self: Pin<&mut SnipModel>);

        #[qinvokable]
        fn redo(self: Pin<&mut SnipModel>);

        #[qinvokable]
        fn next_save_path(self: &SnipModel) -> QString;

        #[qinvokable]
        fn temp_copy_path(self: &SnipModel) -> QString;

        #[qinvokable]
        fn finish_save(self: Pin<&mut SnipModel>, path: &QString, ok: bool);

        #[qinvokable]
        fn finish_copy(self: Pin<&mut SnipModel>, path: &QString, ok: bool);

        #[qinvokable]
        fn has_edits(&self) -> bool;

        #[qinvokable]
        fn confirm_saved(self: Pin<&mut SnipModel>);

        #[qinvokable]
        fn delete_source(self: Pin<&mut SnipModel>) -> bool;
    }

    impl cxx_qt::Initialize for SnipModel {}
}

#[derive(Serialize)]
struct WireMark {
    kind: &'static str,
    points: Vec<[f64; 2]>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    from: [f64; 2],
    to: [f64; 2],
    barb_a: [f64; 2],
    barb_b: [f64; 2],
    colour: String,
    outline: String,
    width: f64,
    text: String,
}

#[derive(Serialize)]
struct CropBox {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    active: bool,
}

pub struct SnipRust {
    image_url: QString,
    source_path: QString,
    has_source: bool,
    tool: QString,
    colour_index: i32,
    step: f64,
    can_undo: bool,
    can_redo: bool,
    dirty: bool,
    status_text: QString,
    marks_json: QString,
    crop_json: QString,
    colours_json: QString,
    paint_seq: i32,

    source: PathBuf,
    image_size: (i32, i32),
    edits: Edits,
    draft: Option<Mark>,
    active_tool: Tool,
    saved: u64,
}

impl Default for SnipRust {
    fn default() -> Self {
        let arg = std::env::args().nth(1).unwrap_or_default();
        let source = PathBuf::from(&arg);
        let has_source = !arg.is_empty() && source.is_file();
        let url = if has_source { file_url(&source) } else { String::new() };
        let status = if arg.is_empty() {
            tr("usage: valkyrie-snip PICTURE")
        } else if !has_source {
            format!("{} {arg}", tr("This picture could not be opened:"))
        } else {
            friendly_path(&source)
        };
        let colours: Vec<String> = COLOURS.iter().copied().map(rgb_hex).collect();
        let colours_json = serde_json::to_string(&colours).unwrap_or_else(|_| "[]".into());
        Self {
            image_url: QString::from(&url),
            source_path: QString::from(&arg),
            has_source,
            tool: QString::from("arrow"),
            colour_index: 0,
            step: 3.0,
            can_undo: false,
            can_redo: false,
            dirty: false,
            status_text: QString::from(&status),
            marks_json: QString::from("[]"),
            crop_json: QString::from(r#"{"x":0,"y":0,"w":1,"h":1,"active":false}"#),
            colours_json: QString::from(&colours_json),
            paint_seq: 0,

            source,
            image_size: (1, 1),
            edits: Edits::default(),
            draft: None,
            active_tool: Tool::Arrow,
            saved: 0,
        }
    }
}

fn to_wire(mark: &Mark) -> WireMark {
    let mut wm = WireMark {
        kind: "",
        points: Vec::new(),
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        from: [0.0, 0.0],
        to: [0.0, 0.0],
        barb_a: [0.0, 0.0],
        barb_b: [0.0, 0.0],
        colour: String::new(),
        outline: String::new(),
        width: 2.0,
        text: String::new(),
    };
    match mark {
        Mark::Pen { points, colour, width } => {
            wm.kind = "pen";
            wm.points = points.iter().map(|p| [p.0, p.1]).collect();
            wm.colour = rgb_hex(*colour);
            wm.width = *width;
        }
        Mark::Highlight { points, colour, width } => {
            wm.kind = "highlight";
            wm.points = points.iter().map(|p| [p.0, p.1]).collect();
            wm.colour = rgb_hex(*colour);
            wm.width = *width;
        }
        Mark::Arrow { from, to, colour, width } => {
            let [a, b] = arrow_head(*from, *to, *width);
            wm.kind = "arrow";
            wm.from = [from.0, from.1];
            wm.to = [to.0, to.1];
            wm.barb_a = [a.0, a.1];
            wm.barb_b = [b.0, b.1];
            wm.colour = rgb_hex(*colour);
            wm.width = *width;
        }
        Mark::Box { from, to, colour, width } => {
            let (x, y, w, h) = bounds(*from, *to);
            wm.kind = "box";
            wm.x = x;
            wm.y = y;
            wm.w = w;
            wm.h = h;
            wm.colour = rgb_hex(*colour);
            wm.width = *width;
        }
        Mark::Text { at, text, colour, size } => {
            wm.kind = "text";
            wm.x = at.0;
            wm.y = at.1;
            wm.text = text.clone();
            wm.colour = rgb_hex(*colour);
            wm.outline = rgb_hex(contrast(*colour));
            wm.width = *size;
        }
        Mark::Hide { from, to } => {
            let (x, y, w, h) = bounds(*from, *to);
            wm.kind = "hide";
            wm.x = x;
            wm.y = y;
            wm.w = w;
            wm.h = h;
        }
        Mark::Crop { from, to } => {
            let (x, y, w, h) = bounds(*from, *to);
            wm.kind = "crop";
            wm.x = x;
            wm.y = y;
            wm.w = w;
            wm.h = h;
        }
    }
    wm
}

impl cxx_qt::Initialize for qobject::SnipModel {
    fn initialize(self: Pin<&mut Self>) {
        self.sync_view();
    }
}

impl qobject::SnipModel {
    fn current_colour(&self) -> Rgb {
        let idx = (*self.colour_index()).clamp(0, (COLOURS.len() - 1) as i32) as usize;
        COLOURS[idx]
    }

    fn sync_view(mut self: Pin<&mut Self>) {
        let (marks_json, crop_json, can_undo, can_redo, dirty) = {
            let this = self.as_ref();
            let r = this.rust();
            let mut all = r.edits.marks.clone();
            let drafting_crop = matches!(r.draft, Some(Mark::Crop { .. }));
            if let Some(d) = &r.draft {
                all.push(d.clone());
            }
            let wire: Vec<WireMark> = all.iter().map(to_wire).collect();
            let (cx, cy, cw, ch) = crop_rect(&all, r.image_size);
            let active = (cx, cy, cw, ch) != (0, 0, r.image_size.0.max(1), r.image_size.1.max(1)) || drafting_crop;
            let crop = CropBox { x: cx, y: cy, w: cw, h: ch, active };
            (
                serde_json::to_string(&wire).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&crop).unwrap_or_else(|_| "{}".into()),
                !r.edits.marks.is_empty(),
                !r.edits.undone.is_empty(),
                r.edits.version != r.saved,
            )
        };
        self.as_mut().set_marks_json(QString::from(&marks_json));
        self.as_mut().set_crop_json(QString::from(&crop_json));
        self.as_mut().set_can_undo(can_undo);
        self.as_mut().set_can_redo(can_redo);
        self.as_mut().set_dirty(dirty);
        let next_seq = *self.paint_seq() + 1;
        self.set_paint_seq(next_seq);
    }

    pub fn set_image_size(mut self: Pin<&mut Self>, width: i32, height: i32) {
        self.as_mut().rust_mut().image_size = (width.max(1), height.max(1));
        self.sync_view();
    }

    pub fn choose_tool(mut self: Pin<&mut Self>, name: &QString) {
        let s = name.to_string();
        let tool = match s.as_str() {
            "pen" => Tool::Pen,
            "highlighter" => Tool::Highlighter,
            "box" => Tool::Box,
            "text" => Tool::Text,
            "hide" => Tool::Hide,
            "crop" => Tool::Crop,
            _ => Tool::Arrow,
        };
        self.as_mut().rust_mut().active_tool = tool;
        self.set_tool(QString::from(match tool {
            Tool::Pen => "pen",
            Tool::Highlighter => "highlighter",
            Tool::Arrow => "arrow",
            Tool::Box => "box",
            Tool::Text => "text",
            Tool::Hide => "hide",
            Tool::Crop => "crop",
        }));
    }

    pub fn choose_colour(self: Pin<&mut Self>, index: i32) {
        self.set_colour_index(index.clamp(0, (COLOURS.len() - 1) as i32));
    }

    pub fn choose_step(self: Pin<&mut Self>, value: f64) {
        self.set_step(value.clamp(1.0, 10.0));
    }

    pub fn begin_mark(mut self: Pin<&mut Self>, x: f64, y: f64) {
        let start = (x, y);
        let colour = self.current_colour();
        let (size, tool, step) = {
            let this = self.as_ref();
            let r = this.rust();
            (r.image_size, r.active_tool, *this.step())
        };
        let width = line_width(size, step);
        let mark = match tool {
            Tool::Pen => Mark::Pen { points: vec![start], colour, width },
            Tool::Highlighter => Mark::Highlight { points: vec![start], colour, width },
            Tool::Arrow => Mark::Arrow { from: start, to: start, colour, width },
            Tool::Box => Mark::Box { from: start, to: start, colour, width },
            Tool::Hide => Mark::Hide { from: start, to: start },
            Tool::Crop => Mark::Crop { from: start, to: start },
            Tool::Text => return,
        };
        self.as_mut().rust_mut().draft = Some(mark);
        self.sync_view();
    }

    pub fn update_mark(mut self: Pin<&mut Self>, x: f64, y: f64) {
        let point = (x, y);
        if let Some(mark) = self.as_mut().rust_mut().draft.as_mut() {
            match mark {
                Mark::Pen { points, .. } | Mark::Highlight { points, .. } => points.push(point),
                Mark::Arrow { to, .. } | Mark::Box { to, .. } | Mark::Hide { to, .. } | Mark::Crop { to, .. } => {
                    *to = point;
                }
                Mark::Text { .. } => {}
            }
        }
        self.sync_view();
    }

    pub fn finish_mark(mut self: Pin<&mut Self>) {
        let Some(mark) = self.as_mut().rust_mut().draft.take() else { return };
        let worth_keeping = match &mark {
            Mark::Pen { .. } | Mark::Highlight { .. } | Mark::Text { .. } => true,
            Mark::Arrow { from, to, .. } => (from.0 - to.0).hypot(from.1 - to.1) >= 4.0,
            Mark::Box { from, to, .. } | Mark::Hide { from, to } | Mark::Crop { from, to } => {
                let (_, _, w, h) = bounds(*from, *to);
                w >= 4.0 && h >= 4.0
            }
        };
        if worth_keeping {
            self.as_mut().rust_mut().edits.add(mark);
        }
        self.sync_view();
    }

    pub fn add_text(mut self: Pin<&mut Self>, x: f64, y: f64, text: &QString) {
        let body = text.to_string();
        if body.trim().is_empty() {
            return;
        }
        let colour = self.current_colour();
        let size = text_size(self.as_ref().rust().image_size, *self.step());
        self.as_mut().rust_mut().edits.add(Mark::Text { at: (x, y), text: body, colour, size });
        self.sync_view();
    }

    pub fn undo(mut self: Pin<&mut Self>) {
        if self.as_mut().rust_mut().edits.undo() {
            self.sync_view();
        }
    }

    pub fn redo(mut self: Pin<&mut Self>) {
        if self.as_mut().rust_mut().edits.redo() {
            self.sync_view();
        }
    }

    pub fn next_save_path(&self) -> QString {
        QString::from(output_path(&self.rust().source).to_string_lossy().as_ref())
    }

    pub fn temp_copy_path(&self) -> QString {
        let p = std::env::temp_dir().join(format!("valkyrie-snip-copy-{}.png", std::process::id()));
        QString::from(p.to_string_lossy().as_ref())
    }

    pub fn finish_save(mut self: Pin<&mut Self>, path: &QString, ok: bool) {
        let p = PathBuf::from(path.to_string());
        if ok {
            let ver = self.as_ref().rust().edits.version;
            self.as_mut().rust_mut().saved = ver;
            self.as_mut().set_dirty(false);
            let shown = friendly_path(&p);
            self.set_status_text(QString::from(&format!("{} {shown}", tr("Saved as"))));
        } else {
            self.set_status_text(QString::from(&format!("{} {}", tr("Could not save:"), p.display())));
        }
    }

    pub fn has_edits(&self) -> bool {
        !self.rust().edits.marks.is_empty()
    }

    pub fn confirm_saved(mut self: Pin<&mut Self>) {
        let shown = friendly_path(&self.as_ref().rust().source);
        self.as_mut().set_dirty(false);
        self.set_status_text(QString::from(&format!("{} {shown}", tr("Saved as"))));
    }

    pub fn delete_source(mut self: Pin<&mut Self>) -> bool {
        let path = self.as_ref().rust().source.clone();
        if !path.exists() {
            self.as_mut().set_dirty(false);
            return true;
        }
        match fileops::trash(&[path]) {
            Ok(()) => {
                self.as_mut().set_dirty(false);
                true
            }
            Err(e) => {
                self.set_status_text(QString::from(&format!("{} {e}", tr("Could not delete:"))));
                false
            }
        }
    }

    pub fn finish_copy(mut self: Pin<&mut Self>, path: &QString, ok: bool) {
        let p = PathBuf::from(path.to_string());
        let bytes = if ok { std::fs::read(&p).ok() } else { None };
        let _ = std::fs::remove_file(&p);
        if let Some(png) = bytes {
            if copy_png(&png) {
                let ver = self.as_ref().rust().edits.version;
                self.as_mut().rust_mut().saved = ver;
                self.as_mut().set_dirty(false);
                self.set_status_text(QString::from(&tr("Copied to the clipboard")));
                return;
            }
        }
        self.set_status_text(QString::from(&tr("Could not copy the picture")));
    }
}

// ---- Software RGBA rasterizer (used by unit tests to verify crop, pixelation & mark rendering)

#[cfg(test)]
struct RgbaImage {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

#[cfg(test)]
impl RgbaImage {
    fn white(width: i32, height: i32) -> Self {
        Self { width, height, pixels: vec![255; (width * height * 4) as usize] }
    }

    fn colour_at(&self, x: i32, y: i32) -> (u8, u8, u8) {
        let i = ((y * self.width + x) * 4) as usize;
        (self.pixels[i], self.pixels[i + 1], self.pixels[i + 2])
    }

    fn blend_pixel(&mut self, x: i32, y: i32, (r, g, b): Rgb, a: f64) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let i = ((y * self.width + x) * 4) as usize;
        let inv = 1.0 - a;
        self.pixels[i] = (r * 255.0 * a + f64::from(self.pixels[i]) * inv).round().clamp(0.0, 255.0) as u8;
        self.pixels[i + 1] = (g * 255.0 * a + f64::from(self.pixels[i + 1]) * inv).round().clamp(0.0, 255.0) as u8;
        self.pixels[i + 2] = (b * 255.0 * a + f64::from(self.pixels[i + 2]) * inv).round().clamp(0.0, 255.0) as u8;
        self.pixels[i + 3] = 255;
    }

    fn draw_disc(&mut self, cx: f64, cy: f64, radius: f64, colour: Rgb, a: f64) {
        let r = radius.max(0.5);
        let x0 = (cx - r).floor() as i32;
        let x1 = (cx + r).ceil() as i32;
        let y0 = (cy - r).floor() as i32;
        let y1 = (cy + r).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                if (f64::from(x) - cx).hypot(f64::from(y) - cy) <= r {
                    self.blend_pixel(x, y, colour, a);
                }
            }
        }
    }

    fn draw_segment(&mut self, from: Point, to: Point, width: f64, colour: Rgb, a: f64) {
        let dist = (to.0 - from.0).hypot(to.1 - from.1);
        let steps = (dist * 2.0).ceil().max(1.0) as i32;
        let radius = (width / 2.0).max(0.5);
        if a < 0.99 {
            // Avoid double-blending overlapping steps on semi-transparent highlighter strokes.
            let mut hit = vec![false; (self.width * self.height) as usize];
            for s in 0..=steps {
                let t = f64::from(s) / f64::from(steps);
                let cx = from.0 + (to.0 - from.0) * t;
                let cy = from.1 + (to.1 - from.1) * t;
                let x0 = (cx - radius).floor() as i32;
                let x1 = (cx + radius).ceil() as i32;
                let y0 = (cy - radius).floor() as i32;
                let y1 = (cy + radius).ceil() as i32;
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        if x >= 0 && y >= 0 && x < self.width && y < self.height {
                            let idx = (y * self.width + x) as usize;
                            if !hit[idx] && (f64::from(x) - cx).hypot(f64::from(y) - cy) <= radius {
                                hit[idx] = true;
                                self.blend_pixel(x, y, colour, a);
                            }
                        }
                    }
                }
            }
            return;
        }
        for s in 0..=steps {
            let t = f64::from(s) / f64::from(steps);
            self.draw_disc(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t, radius, colour, a);
        }
    }

    fn pixelate(&mut self, base: &RgbaImage, (x, y, w, h): (f64, f64, f64, f64), block: f64) {
        let x0 = (x.floor() as i32).clamp(0, self.width);
        let y0 = (y.floor() as i32).clamp(0, self.height);
        let x1 = ((x + w).ceil() as i32).clamp(x0, self.width);
        let y1 = ((y + h).ceil() as i32).clamp(y0, self.height);
        let step = (block.round() as i32).max(2);
        let mut by = y0;
        while by < y1 {
            let by_end = (by + step).min(y1);
            let mut bx = x0;
            while bx < x1 {
                let bx_end = (bx + step).min(x1);
                let (mut sr, mut sg, mut sb, mut n) = (0u64, 0u64, 0u64, 0u64);
                for py in by..by_end {
                    for px in bx..bx_end {
                        let (r, g, b) = base.colour_at(px, py);
                        sr += u64::from(r);
                        sg += u64::from(g);
                        sb += u64::from(b);
                        n += 1;
                    }
                }
                if n > 0 {
                    let avg = (
                        (sr / n) as f64 / 255.0,
                        (sg / n) as f64 / 255.0,
                        (sb / n) as f64 / 255.0,
                    );
                    for py in by..by_end {
                        for px in bx..bx_end {
                            self.blend_pixel(px, py, avg, 1.0);
                        }
                    }
                }
                bx = bx_end;
            }
            by = by_end;
        }
    }

    fn export(base: &RgbaImage, marks: &[Mark]) -> RgbaImage {
        let mut img = RgbaImage { width: base.width, height: base.height, pixels: base.pixels.clone() };
        let block = (f64::from(base.width.max(base.height)) / 100.0).max(6.0);
        for mark in marks {
            match mark {
                Mark::Pen { points, colour, width } => {
                    if points.len() == 1 {
                        img.draw_disc(points[0].0, points[0].1, width / 2.0, *colour, 1.0);
                    }
                    for pair in points.windows(2) {
                        img.draw_segment(pair[0], pair[1], *width, *colour, 1.0);
                    }
                }
                Mark::Highlight { points, colour, width } => {
                    for pair in points.windows(2) {
                        img.draw_segment(pair[0], pair[1], width * 4.0, *colour, 0.4);
                    }
                }
                Mark::Arrow { from, to, colour, width } => {
                    img.draw_segment(*from, *to, *width, *colour, 1.0);
                    let [a, b] = arrow_head(*from, *to, *width);
                    img.draw_segment(a, *to, *width, *colour, 1.0);
                    img.draw_segment(b, *to, *width, *colour, 1.0);
                }
                Mark::Box { from, to, colour, width } => {
                    let (x, y, w, h) = bounds(*from, *to);
                    img.draw_segment((x, y), (x + w, y), *width, *colour, 1.0);
                    img.draw_segment((x + w, y), (x + w, y + h), *width, *colour, 1.0);
                    img.draw_segment((x + w, y + h), (x, y + h), *width, *colour, 1.0);
                    img.draw_segment((x, y + h), (x, y), *width, *colour, 1.0);
                }
                Mark::Text { at, colour, size, .. } => {
                    img.draw_disc(at.0, at.1 + *size, 2.0, *colour, 1.0);
                }
                Mark::Hide { from, to } => img.pixelate(base, bounds(*from, *to), block),
                Mark::Crop { .. } => {}
            }
        }
        let (cx, cy, cw, ch) = crop_rect(marks, (img.width, img.height));
        let mut cropped = vec![0u8; (cw * ch * 4) as usize];
        for row in 0..ch {
            let src = (((cy + row) * img.width + cx) * 4) as usize;
            let dst = (row * cw * 4) as usize;
            let len = (cw * 4) as usize;
            cropped[dst..dst + len].copy_from_slice(&img.pixels[src..src + len]);
        }
        RgbaImage { width: cw, height: ch, pixels: cropped }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_are_the_same_whichever_corner_comes_first() {
        assert_eq!(bounds((10.0, 40.0), (30.0, 5.0)), (10.0, 5.0, 20.0, 35.0));
        assert_eq!(bounds((3.0, 3.0), (3.0, 3.0)), (3.0, 3.0, 0.0, 0.0));
    }

    #[test]
    fn the_arrow_head_sits_on_the_tip() {
        let [a, b] = arrow_head((0.0, 0.0), (100.0, 0.0), 2.0);
        assert!(a.0 < 100.0 && b.0 < 100.0);
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 + b.1).abs() < 1e-9 && a.1 != 0.0);
        let [c, d] = arrow_head((0.0, 100.0), (0.0, 0.0), 2.0);
        assert!(c.1 > 0.0 && d.1 > 0.0);
        let [e, _] = arrow_head((5.0, 5.0), (5.0, 5.0), 2.0);
        assert!(e.0.is_finite() && e.1.is_finite());
    }

    #[test]
    fn the_last_crop_wins_and_stays_inside_the_picture() {
        let crop = |a, b| Mark::Crop { from: a, to: b };
        assert_eq!(crop_rect(&[], (100, 50)), (0, 0, 100, 50));
        let one = [crop((10.0, 10.0), (60.0, 40.0))];
        assert_eq!(crop_rect(&one, (100, 50)), (10, 10, 50, 30));
        let two = [crop((10.0, 10.0), (60.0, 40.0)), crop((70.0, 30.0), (20.0, 5.0))];
        assert_eq!(crop_rect(&two, (100, 50)), (20, 5, 50, 25));
        assert_eq!(crop_rect(&[crop((-20.0, -20.0), (500.0, 500.0))], (100, 50)), (0, 0, 100, 50));
        assert_eq!(crop_rect(&[crop((99.5, 49.5), (99.5, 49.5))], (100, 50)), (99, 49, 1, 1));
    }

    #[test]
    fn the_picture_is_fitted_and_clicks_map_back() {
        let fit = Fit::new((1000.0, 500.0), (500.0, 500.0));
        assert_eq!(fit.scale, 0.5);
        assert_eq!((fit.x, fit.y), (0.0, 125.0));
        assert_eq!(fit.to_image((250.0, 250.0)), (500.0, 250.0));
        assert_eq!(Fit::new((100.0, 50.0), (800.0, 600.0)).scale, 1.0);
        assert_eq!(Fit::new((100.0, 50.0), (800.0, 600.0)).x, 350.0);
    }

    #[test]
    fn marks_look_the_same_size_on_big_and_small_pictures() {
        assert!(line_width((3840, 2160), 3.0) > line_width((800, 600), 3.0));
        assert!(line_width((800, 600), 9.0) > line_width((800, 600), 1.0));
        assert!(line_width((10, 10), 1.0) > 0.0);
        assert!(text_size((3840, 2160), 3.0) > text_size((800, 600), 3.0));
    }

    #[test]
    fn edits_can_be_undone_and_redone() {
        let mut edits = Edits::default();
        let mark = |x| Mark::Hide { from: (x, 0.0), to: (x + 10.0, 10.0) };
        assert!(!edits.undo() && !edits.redo());
        edits.add(mark(1.0));
        edits.add(mark(2.0));
        assert!(edits.undo());
        assert_eq!(edits.marks, vec![mark(1.0)]);
        assert!(edits.redo());
        assert_eq!(edits.marks.len(), 2);
        edits.undo();
        edits.add(mark(3.0));
        assert!(!edits.redo());
        assert_eq!(edits.marks, vec![mark(1.0), mark(3.0)]);
        assert_eq!(edits.version, 6);
    }

    #[test]
    fn saved_names_do_not_overwrite() {
        let folder = std::env::temp_dir().join(format!("snip-qt-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let original = folder.join("Screenshot 1.png");
        assert_eq!(output_path(&original), folder.join("Screenshot 1 edited.png"));
        std::fs::write(folder.join("Screenshot 1 edited.png"), b"").unwrap();
        assert_eq!(output_path(&original), folder.join("Screenshot 1 edited 2.png"));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_finished_picture_is_cropped_and_drawn_on() {
        let base = RgbaImage::white(100, 50);
        let marks = vec![
            Mark::Crop { from: (10.0, 10.0), to: (60.0, 40.0) },
            Mark::Pen { points: vec![(10.0, 25.0), (60.0, 25.0)], colour: (1.0, 0.0, 0.0), width: 6.0 },
        ];
        let picture = RgbaImage::export(&base, &marks);
        assert_eq!((picture.width, picture.height), (50, 30));
        assert_eq!(picture.colour_at(25, 15), (255, 0, 0));
        assert_eq!(picture.colour_at(25, 2), (255, 255, 255));
        let whole = RgbaImage::export(&base, &[]);
        assert_eq!((whole.width, whole.height), (100, 50));
    }

    #[test]
    fn hiding_makes_blocks_of_one_colour() {
        let mut base = RgbaImage::white(100, 40);
        for y in 0..40 {
            for x in 0..100 {
                let v = if x % 2 == 0 { 0.0 } else { 1.0 };
                base.blend_pixel(x, y, (v, v, v), 1.0);
            }
        }
        let plain = RgbaImage::export(&base, &[]);
        assert_ne!(plain.colour_at(21, 20), plain.colour_at(22, 20));
        let hidden = RgbaImage::export(&base, &[Mark::Hide { from: (20.0, 10.0), to: (80.0, 30.0) }]);
        assert_eq!(hidden.colour_at(41, 20), hidden.colour_at(42, 20));
        assert_eq!(hidden.colour_at(5, 20), plain.colour_at(5, 20));
        assert_eq!(hidden.colour_at(90, 5), plain.colour_at(90, 5));
    }

    #[test]
    fn every_kind_of_mark_can_be_drawn() {
        let base = RgbaImage::white(200, 120);
        let colour = (0.0, 0.0, 1.0);
        let marks = vec![
            Mark::Highlight { points: vec![(10.0, 10.0), (90.0, 10.0)], colour, width: 3.0 },
            Mark::Arrow { from: (10.0, 100.0), to: (100.0, 60.0), colour, width: 3.0 },
            Mark::Box { from: (120.0, 20.0), to: (180.0, 70.0), colour, width: 3.0 },
            Mark::Text { at: (20.0, 30.0), text: "one\ntwo".into(), colour, size: 16.0 },
            Mark::Pen { points: vec![(150.0, 100.0)], colour, width: 6.0 },
        ];
        let picture = RgbaImage::export(&base, &marks);
        assert_eq!(picture.colour_at(120, 45), (0, 0, 255));
        assert_eq!(picture.colour_at(150, 100), (0, 0, 255));
        let tint = picture.colour_at(50, 10);
        assert!(tint.0 < 255 && tint.2 == 255 && tint.0 > 0, "{tint:?}");
    }
}
