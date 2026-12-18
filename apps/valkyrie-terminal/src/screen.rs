//! Drawing a terminal screen on an iced canvas, and turning the mouse over it into cells.
//!
//! Every piece of text is put at its own column (`column × cell width`), so a fallback font for
//! an odd character can never push the rest of the line sideways. Plain ASCII goes in runs of
//! the same style (few pieces of text per line); anything else is drawn cell by cell. Box and
//! block characters (U+2500–U+259F) are drawn as rectangles, so the frames of htop, btop and
//! fastfetch join up without gaps whatever the font.

use std::time::{Duration, Instant};

use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line, Point as GridPoint, Side},
    term::{cell::Flags, TermMode},
    vte::ansi::CursorShape,
};
use iced::{
    advanced::graphics::text::{cosmic_text as ct, font_system, to_attributes},
    font,
    mouse::{self, Cursor},
    widget::canvas::{self, Frame, Geometry, Path, Stroke},
    Color, Font, Pixels, Point, Rectangle, Renderer, Size, Theme,
};

use crate::{
    keys,
    palette::{self, Scheme},
    session::{Cells, Id, Session},
    Message,
};

/// Space between the edge of a pane and its first cell.
pub const PAD: f32 = 6.0;

const FAMILY: &str = "JetBrainsMono Nerd Font";

/// The font and the size of a cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub size: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub font: Font,
}

impl Metrics {
    /// Measures the terminal font at `size` pixels: JetBrains Mono (the Nerd Font build, with the
    /// prompt's symbols) when it is installed, else the system's monospace font.
    pub fn new(size: f32, system_font: bool, line_spacing: u8) -> Self {
        let mut system = font_system().write().expect("font system");
        let raw = system.raw();
        let installed = raw.db().faces().any(|face| face.families.iter().any(|(name, _)| name == FAMILY));
        let font = if installed && !system_font { Font::with_name(FAMILY) } else { Font::MONOSPACE };
        let sample = "M".repeat(40);
        let mut buffer = ct::Buffer::new(raw, ct::Metrics::new(size, size * 1.3));
        buffer.set_size(raw, None, None);
        buffer.set_text(raw, &sample, to_attributes(font), ct::Shaping::Basic);
        buffer.shape_until_scroll(raw, false);
        let advance = buffer.layout_runs().next().map_or(size * 0.6, |run| run.line_w / 40.0);
        Self { size, cell_width: advance.max(1.0), cell_height: (size * line_spacing as f32 / 100.0).round(), font }
    }

    /// How many cells fit in `area`.
    pub fn cells_for(&self, area: Size) -> Cells {
        let columns = ((area.width - 2.0 * PAD) / self.cell_width).floor().max(2.0) as u16;
        let lines = ((area.height - 2.0 * PAD) / self.cell_height).floor().max(1.0) as u16;
        Cells { columns, lines, cell_width: self.cell_width, cell_height: self.cell_height }
    }
}

/// A cell on screen: `line` counts from the top of what is shown (0 is the top line even when
/// scrolled back).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub line: usize,
    pub column: usize,
    pub side: Side,
}

impl Spot {
    /// The same place in the terminal's own numbering (scrolled-back lines are negative).
    pub fn point(self, display_offset: usize) -> GridPoint {
        GridPoint::new(Line(self.line as i32 - display_offset as i32), Column(self.column))
    }
}

/// What the mouse did over a screen.
#[derive(Debug, Clone, Copy)]
pub enum Mouse {
    Press { at: Spot, button: keys::Button, clicks: u8 },
    Drag(Spot),
    Release { at: Spot, button: keys::Button },
    /// Lines to scroll: positive is up, into the scrollback.
    Wheel { at: Spot, lines: i32 },
}

/// Pointer state kept by the canvas between events.
#[derive(Debug, Default)]
pub struct Pointer {
    held: Option<keys::Button>,
    last_click: Option<(Instant, usize, usize)>,
    clicks: u8,
    last_spot: Option<Spot>,
    /// Touchpad scrolling not yet a whole line.
    wheel: f32,
}

pub struct Screen<'a> {
    pub session: &'a Session,
    pub cache: &'a canvas::Cache,
    pub metrics: Metrics,
    pub scheme: Scheme,
    pub cursor: Color,
    pub selection: Color,
    pub focused: bool,
    pub cursor_style: u8,
    pub show_scrollbar: bool,
}

impl Screen<'_> {
    fn id(&self) -> Id {
        self.session.id
    }

    fn spot(&self, position: Point, bounds: Rectangle) -> Spot {
        let cells = self.session.cells();
        let x = (position.x - bounds.x - PAD).max(0.0) / self.metrics.cell_width;
        let y = (position.y - bounds.y - PAD).max(0.0) / self.metrics.cell_height;
        let column = (x.floor() as usize).min(cells.columns.saturating_sub(1) as usize);
        let line = (y.floor() as usize).min(cells.lines.saturating_sub(1) as usize);
        let side = if x.fract() < 0.5 { Side::Left } else { Side::Right };
        Spot { line, column, side }
    }

    /// Paints the whole screen, `size` big.
    fn paint(&self, frame: &mut Frame, size: Size) {
        let m = self.metrics;
        let term = self.session.term.lock();
        let content = term.renderable_content();
        let offset = content.display_offset;
        let colors = content.colors;
        let selection = content.selection;
        let lines = term.screen_lines();
        let history = term.grid().history_size();
        let cursor = content.cursor;

        let cell_rect = |line: usize, column: usize, width: usize| {
            Rectangle::new(
                Point::new(PAD + column as f32 * m.cell_width, PAD + line as f32 * m.cell_height),
                Size::new(m.cell_width * width as f32, m.cell_height),
            )
        };

        // Collected first, drawn after: backgrounds, then text, then lines over the text.
        let mut backgrounds: Vec<(Rectangle, Color)> = Vec::new();
        let mut texts: Vec<Piece> = Vec::new();
        let mut boxes: Vec<(char, Rectangle, Color)> = Vec::new();
        let mut decorations: Vec<(Rectangle, Color)> = Vec::new();
        let mut under_cursor: Option<(char, bool, usize)> = None;
        let mut run: Option<Piece> = None;

        for indexed in content.display_iter {
            let point = indexed.point;
            let cell = indexed.cell;
            let line = (point.line.0 + offset as i32) as usize;
            let column = point.column.0;
            let flags = cell.flags;
            let width = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
            let (fg, bg) = palette::cell_colors(&self.scheme, colors, cell.fg, cell.bg, flags);
            let selected = selection.is_some_and(|s| s.contains(point));

            if point == cursor.point {
                under_cursor = Some((cell.c, flags.contains(Flags::BOLD), width));
            }
            if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let back = if selected { Some(self.selection) } else { bg.map(|c| palette::to_iced(c, 1.0)) };
            if let Some(back) = back {
                let rect = cell_rect(line, column, width);
                match backgrounds.last_mut() {
                    Some((last, color))
                        if *color == back && last.y == rect.y && (last.x + last.width - rect.x).abs() < 0.5 =>
                    {
                        last.width += rect.width;
                    }
                    _ => backgrounds.push((rect, back)),
                }
            }

            let color = palette::to_iced(fg, 1.0);
            let c = cell.c;
            if flags.intersects(Flags::ALL_UNDERLINES) || cell.hyperlink().is_some() {
                let r = cell_rect(line, column, width);
                decorations.push((Rectangle::new(Point::new(r.x, r.y + r.height - 2.0), Size::new(r.width, 1.0)), color));
            }
            if flags.contains(Flags::STRIKEOUT) {
                let r = cell_rect(line, column, width);
                decorations.push((Rectangle::new(Point::new(r.x, r.y + (r.height / 2.0).round()), Size::new(r.width, 1.0)), color));
            }
            if c == ' ' || c == '\0' {
                // A space ends nothing: it can sit inside a run, which keeps runs long.
                if let Some(piece) = run.as_mut().filter(|p| p.line == line && p.end == column) {
                    piece.text.push(' ');
                    piece.end += 1;
                }
                continue;
            }
            if ('\u{2500}'..='\u{259f}').contains(&c) && boxes::has(c) {
                flush(&mut run, &mut texts);
                boxes.push((c, cell_rect(line, column, 1), color));
                continue;
            }
            let bold = flags.contains(Flags::BOLD);
            let italic = flags.contains(Flags::ITALIC);
            let plain = c.is_ascii_graphic();
            let continues = run.as_ref().is_some_and(|p| {
                plain && p.plain && p.line == line && p.end == column && p.color == color && p.bold == bold && p.italic == italic
            });
            if continues {
                let piece = run.as_mut().unwrap();
                piece.text.push(c);
                piece.end += 1;
                continue;
            }
            flush(&mut run, &mut texts);
            let mut text = String::from(c);
            if let Some(extra) = cell.zerowidth() {
                text.extend(extra);
            }
            let piece = Piece { text, line, start: column, end: column + width, color, bold, italic, plain };
            if plain {
                run = Some(piece);
            } else {
                texts.push(piece);
            }
        }
        flush(&mut run, &mut texts);

        for (rect, color) in backgrounds {
            frame.fill_rectangle(rect.position(), rect.size(), color);
        }
        for piece in &texts {
            self.text(frame, piece, piece.color);
        }
        for (c, rect, color) in boxes {
            boxes::draw(frame, c, rect, color);
        }
        for (rect, color) in decorations {
            frame.fill_rectangle(rect.position(), rect.size(), color);
        }

        // The cursor, when it is on the part shown.
        let cursor_line = cursor.point.line.0 + offset as i32;
        if cursor.shape != CursorShape::Hidden && (0..lines as i32).contains(&cursor_line) {
            let (c, bold, width) = under_cursor.unwrap_or((' ', false, 1));
            let rect = cell_rect(cursor_line as usize, cursor.point.column.0, width);
            let preferred = match self.cursor_style {
                1 => CursorShape::Block, 2 => CursorShape::Beam,
                3 => CursorShape::Underline, 4 => CursorShape::HollowBlock,
                _ => cursor.shape,
            };
            let shape = if self.focused { preferred } else { CursorShape::HollowBlock };
            match shape {
                CursorShape::Block => {
                    frame.fill_rectangle(rect.position(), rect.size(), self.cursor);
                    if c != ' ' {
                        let piece = Piece {
                            text: c.to_string(),
                            line: cursor_line as usize,
                            start: cursor.point.column.0,
                            end: cursor.point.column.0 + width,
                            color: palette::to_iced(self.scheme.background, 1.0),
                            bold,
                            italic: false,
                            plain: c.is_ascii(),
                        };
                        self.text(frame, &piece, piece.color);
                    }
                }
                CursorShape::Beam => {
                    frame.fill_rectangle(rect.position(), Size::new(2.0, rect.height), self.cursor);
                }
                CursorShape::Underline => {
                    frame.fill_rectangle(Point::new(rect.x, rect.y + rect.height - 2.0), Size::new(rect.width, 2.0), self.cursor);
                }
                _ => {
                    let inner = Rectangle::new(Point::new(rect.x + 0.5, rect.y + 0.5), Size::new(rect.width - 1.0, rect.height - 1.0));
                    frame.stroke(&Path::rectangle(inner.position(), inner.size()), Stroke::default().with_color(self.cursor).with_width(1.0));
                }
            }
        }

        // Where the view is in the scrollback, while scrolled back.
        if self.show_scrollbar && offset > 0 && history > 0 {
            let height = lines as f32 * m.cell_height;
            let total = (history + lines) as f32;
            let thumb = (lines as f32 / total * height).max(24.0);
            let top = (history - offset) as f32 / history as f32 * (height - thumb);
            let x = size.width - 5.0;
            frame.fill(&Path::rounded_rectangle(Point::new(x, PAD + top), Size::new(3.0, thumb), 1.5.into()), self.cursor);
        }
    }

    fn text(&self, frame: &mut Frame, piece: &Piece, color: Color) {
        let m = self.metrics;
        let font = Font {
            weight: if piece.bold { font::Weight::Bold } else { font::Weight::Normal },
            style: if piece.italic { font::Style::Italic } else { font::Style::Normal },
            ..m.font
        };
        frame.fill_text(canvas::Text {
            content: piece.text.clone(),
            position: Point::new(PAD + piece.start as f32 * m.cell_width, PAD + piece.line as f32 * m.cell_height),
            color,
            size: Pixels(m.size),
            line_height: iced::widget::text::LineHeight::Absolute(Pixels(m.cell_height)),
            font,
            horizontal_alignment: iced::alignment::Horizontal::Left,
            vertical_alignment: iced::alignment::Vertical::Top,
            shaping: if piece.plain { iced::widget::text::Shaping::Basic } else { iced::widget::text::Shaping::Advanced },
        });
    }
}

/// A piece of text on one line.
struct Piece {
    text: String,
    line: usize,
    start: usize,
    end: usize,
    color: Color,
    bold: bool,
    italic: bool,
    /// Only ASCII: drawn with basic shaping.
    plain: bool,
}

fn flush(run: &mut Option<Piece>, texts: &mut Vec<Piece>) {
    if let Some(mut piece) = run.take() {
        let kept = piece.text.trim_end().len();
        piece.text.truncate(kept);
        if !piece.text.is_empty() {
            texts.push(piece);
        }
    }
}

fn button_of(button: mouse::Button) -> Option<keys::Button> {
    match button {
        mouse::Button::Left => Some(keys::Button::Left),
        mouse::Button::Middle => Some(keys::Button::Middle),
        mouse::Button::Right => Some(keys::Button::Right),
        _ => None,
    }
}

impl canvas::Program<Message> for Screen<'_> {
    type State = Pointer;

    fn update(
        &self,
        state: &mut Pointer,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> (canvas::event::Status, Option<Message>) {
        use canvas::event::Status;
        let canvas::Event::Mouse(event) = event else { return (Status::Ignored, None) };
        let id = self.id();
        match event {
            mouse::Event::ButtonPressed(button) => {
                let (Some(position), Some(button)) = (cursor.position_in(bounds), button_of(button)) else {
                    return (Status::Ignored, None);
                };
                let at = self.spot(position + iced::Vector::new(bounds.x, bounds.y), bounds);
                let now = Instant::now();
                let again = state.last_click.is_some_and(|(when, line, column)| {
                    now.duration_since(when) < Duration::from_millis(400) && line == at.line && column == at.column
                });
                state.clicks = if again && button == keys::Button::Left { (state.clicks % 3) + 1 } else { 1 };
                state.last_click = Some((now, at.line, at.column));
                state.held = Some(button);
                state.last_spot = Some(at);
                (Status::Captured, Some(Message::Mouse(id, Mouse::Press { at, button, clicks: state.clicks })))
            }
            mouse::Event::CursorMoved { position } if state.held.is_some() => {
                let at = self.spot(position, bounds);
                if state.last_spot == Some(at) {
                    return (Status::Captured, None);
                }
                state.last_spot = Some(at);
                (Status::Captured, Some(Message::Mouse(id, Mouse::Drag(at))))
            }
            mouse::Event::ButtonReleased(button) => {
                let Some(button) = button_of(button).filter(|b| Some(*b) == state.held) else {
                    return (Status::Ignored, None);
                };
                state.held = None;
                let at = cursor.position().map_or(state.last_spot.unwrap_or(Spot { line: 0, column: 0, side: Side::Left }), |p| {
                    self.spot(p, bounds)
                });
                (Status::Captured, Some(Message::Mouse(id, Mouse::Release { at, button })))
            }
            mouse::Event::WheelScrolled { delta } => {
                let Some(position) = cursor.position_over(bounds) else { return (Status::Ignored, None) };
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => {
                        state.wheel = 0.0;
                        (y * 3.0).round() as i32
                    }
                    mouse::ScrollDelta::Pixels { y, .. } => {
                        state.wheel += y / self.metrics.cell_height;
                        let whole = state.wheel.trunc();
                        state.wheel -= whole;
                        whole as i32
                    }
                };
                if lines == 0 {
                    return (Status::Captured, None);
                }
                let at = self.spot(position, bounds);
                (Status::Captured, Some(Message::Mouse(id, Mouse::Wheel { at, lines })))
            }
            _ => (Status::Ignored, None),
        }
    }

    fn draw(&self, _state: &Pointer, renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: Cursor) -> Vec<Geometry> {
        // The pane's size decides the terminal's: a window resize or a split reaches the program here.
        if self.session.resize(self.metrics.cells_for(bounds.size())) {
            self.cache.clear();
        }
        // iced 0.13's software renderer clips cached shapes to the frame's size counted from the
        // window's corner, not from the canvas: a pane away from the top left lost its cursor and
        // selection (text was fine). A frame reaching from the window's corner to the pane's far
        // corner keeps them; the GPU renderer offsets the clip itself and is unaffected.
        let reach = Size::new(bounds.x + bounds.width, bounds.y + bounds.height);
        vec![self.cache.draw(renderer, reach, |frame| self.paint(frame, bounds.size()))]
    }

    fn mouse_interaction(&self, _state: &Pointer, bounds: Rectangle, cursor: Cursor) -> mouse::Interaction {
        if cursor.is_over(bounds) && !self.session.term.lock().mode().intersects(TermMode::MOUSE_MODE) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }
}

/// Box drawing (U+2500–U+257F) and blocks (U+2580–U+259F) as shapes.
mod boxes {
    use super::*;

    /// How thick a line goes each way: 0 none, 1 light, 2 heavy, 3 double.
    #[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
    pub struct Arms {
        pub up: u8,
        pub right: u8,
        pub down: u8,
        pub left: u8,
    }

    const fn arms(up: u8, right: u8, down: u8, left: u8) -> Arms {
        Arms { up, right, down, left }
    }

    /// The lines of a box-drawing character.
    pub fn arms_of(c: char) -> Option<Arms> {
        let n = c as u32;
        // Groups of variants whose last member is all heavy (corners, tees, crosses).
        let group = |start: u32, count: u32, up: bool, right: bool, down: bool, left: bool| {
            let w = if n == start { 1 } else if n == start + count - 1 { 2 } else { 1 };
            arms(up as u8 * w, right as u8 * w, down as u8 * w, left as u8 * w)
        };
        Some(match n {
            0x2500 | 0x2504 | 0x2508 | 0x254c => arms(0, 1, 0, 1),
            0x2501 | 0x2505 | 0x2509 | 0x254d => arms(0, 2, 0, 2),
            0x2502 | 0x2506 | 0x250a | 0x254e => arms(1, 0, 1, 0),
            0x2503 | 0x2507 | 0x250b | 0x254f => arms(2, 0, 2, 0),
            0x250c..=0x250f => group(0x250c, 4, false, true, true, false),
            0x2510..=0x2513 => group(0x2510, 4, false, false, true, true),
            0x2514..=0x2517 => group(0x2514, 4, true, true, false, false),
            0x2518..=0x251b => group(0x2518, 4, true, false, false, true),
            0x251c..=0x2523 => group(0x251c, 8, true, true, true, false),
            0x2524..=0x252b => group(0x2524, 8, true, false, true, true),
            0x252c..=0x2533 => group(0x252c, 8, false, true, true, true),
            0x2534..=0x253b => group(0x2534, 8, true, true, false, true),
            0x253c..=0x254b => group(0x253c, 16, true, true, true, true),
            0x2550 => arms(0, 3, 0, 3),
            0x2551 => arms(3, 0, 3, 0),
            0x2552..=0x2554 => arms(0, 3, 3, 0),
            0x2555..=0x2557 => arms(0, 0, 3, 3),
            0x2558..=0x255a => arms(3, 3, 0, 0),
            0x255b..=0x255d => arms(3, 0, 0, 3),
            0x255e..=0x2560 => arms(3, 3, 3, 0),
            0x2561..=0x2563 => arms(3, 0, 3, 3),
            0x2564..=0x2566 => arms(0, 3, 3, 3),
            0x2567..=0x2569 => arms(3, 3, 0, 3),
            0x256a..=0x256c => arms(3, 3, 3, 3),
            // Rounded corners: drawn square, which joins cleanly.
            0x256d => arms(0, 1, 1, 0),
            0x256e => arms(0, 0, 1, 1),
            0x256f => arms(1, 0, 0, 1),
            0x2570 => arms(1, 1, 0, 0),
            0x2574 => arms(0, 0, 0, 1),
            0x2575 => arms(1, 0, 0, 0),
            0x2576 => arms(0, 1, 0, 0),
            0x2577 => arms(0, 0, 1, 0),
            0x2578 => arms(0, 0, 0, 2),
            0x2579 => arms(2, 0, 0, 0),
            0x257a => arms(0, 2, 0, 0),
            0x257b => arms(0, 0, 2, 0),
            0x257c => arms(0, 2, 0, 1),
            0x257d => arms(1, 0, 2, 0),
            0x257e => arms(0, 1, 0, 2),
            0x257f => arms(2, 0, 1, 0),
            _ => return None,
        })
    }

    /// Whether `c` is drawn as shapes (the diagonals U+2571–U+2573 are left to the font).
    pub fn has(c: char) -> bool {
        arms_of(c).is_some() || ('\u{2580}'..='\u{259f}').contains(&c)
    }

    pub fn draw(frame: &mut Frame, c: char, cell: Rectangle, color: Color) {
        if let Some(a) = arms_of(c) {
            lines(frame, a, cell, color);
        } else {
            block(frame, c, cell, color);
        }
    }

    fn lines(frame: &mut Frame, a: Arms, cell: Rectangle, color: Color) {
        let light = (cell.width / 8.0).round().max(1.0);
        let thickness = |w: u8| if w == 2 { light * 2.0 } else { light };
        let cx = (cell.x + cell.width / 2.0).round();
        let cy = (cell.y + cell.height / 2.0).round();
        let gap = (light * 1.5).max(2.0);
        let mut bar = |x0: f32, y0: f32, x1: f32, y1: f32| {
            frame.fill_rectangle(Point::new(x0, y0), Size::new((x1 - x0).max(0.0), (y1 - y0).max(0.0)), color);
        };
        // Horizontal arms reach past the centre by half the thickest vertical arm, so corners close.
        let vertical = thickness(a.up.max(a.down)) / 2.0;
        let horizontal = thickness(a.left.max(a.right)) / 2.0;
        for (weight, from, to) in [(a.left, cell.x, cx + vertical), (a.right, cx - vertical, cell.x + cell.width)] {
            match weight {
                0 => {}
                3 => {
                    bar(from, cy - gap - light / 2.0, to, cy - gap + light / 2.0);
                    bar(from, cy + gap - light / 2.0, to, cy + gap + light / 2.0);
                }
                w => {
                    let t = thickness(w);
                    bar(from, cy - t / 2.0, to, cy + t / 2.0);
                }
            }
        }
        for (weight, from, to) in [(a.up, cell.y, cy + horizontal), (a.down, cy - horizontal, cell.y + cell.height)] {
            match weight {
                0 => {}
                3 => {
                    bar(cx - gap - light / 2.0, from, cx - gap + light / 2.0, to);
                    bar(cx + gap - light / 2.0, from, cx + gap + light / 2.0, to);
                }
                w => {
                    let t = thickness(w);
                    bar(cx - t / 2.0, from, cx + t / 2.0, to);
                }
            }
        }
    }

    fn block(frame: &mut Frame, c: char, cell: Rectangle, color: Color) {
        let (x, y, w, h) = (cell.x, cell.y, cell.width, cell.height);
        let mut fill = |x0: f32, y0: f32, x1: f32, y1: f32, alpha: f32| {
            let color = Color { a: color.a * alpha, ..color };
            frame.fill_rectangle(Point::new(x + x0 * w, y + y0 * h), Size::new((x1 - x0) * w, (y1 - y0) * h), color);
        };
        let n = c as u32;
        match n {
            0x2580 => fill(0.0, 0.0, 1.0, 0.5, 1.0),
            0x2581..=0x2588 => fill(0.0, 1.0 - (n - 0x2580) as f32 / 8.0, 1.0, 1.0, 1.0),
            0x2589..=0x258f => fill(0.0, 0.0, (8 - (n - 0x2588)) as f32 / 8.0, 1.0, 1.0),
            0x2590 => fill(0.5, 0.0, 1.0, 1.0, 1.0),
            0x2591 => fill(0.0, 0.0, 1.0, 1.0, 0.25),
            0x2592 => fill(0.0, 0.0, 1.0, 1.0, 0.5),
            0x2593 => fill(0.0, 0.0, 1.0, 1.0, 0.75),
            0x2594 => fill(0.0, 0.0, 1.0, 0.125, 1.0),
            0x2595 => fill(0.875, 0.0, 1.0, 1.0, 1.0),
            _ => {
                // Quadrants: upper left, upper right, lower left, lower right.
                let [ul, ur, ll, lr] = match n {
                    0x2596 => [false, false, true, false],
                    0x2597 => [false, false, false, true],
                    0x2598 => [true, false, false, false],
                    0x2599 => [true, false, true, true],
                    0x259a => [true, false, false, true],
                    0x259b => [true, true, true, false],
                    0x259c => [true, true, false, true],
                    0x259d => [false, true, false, false],
                    0x259e => [false, true, true, false],
                    _ => [false, true, true, true],
                };
                for (on, x0, y0) in [(ul, 0.0, 0.0), (ur, 0.5, 0.0), (ll, 0.0, 0.5), (lr, 0.5, 0.5)] {
                    if on {
                        fill(x0, y0, x0 + 0.5, y0 + 0.5, 1.0);
                    }
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn frames_join_up() {
            assert_eq!(arms_of('─'), Some(arms(0, 1, 0, 1)));
            assert_eq!(arms_of('┌'), Some(arms(0, 1, 1, 0)));
            assert_eq!(arms_of('┏'), Some(arms(0, 2, 2, 0)));
            assert_eq!(arms_of('┼'), Some(arms(1, 1, 1, 1)));
            assert_eq!(arms_of('╋'), Some(arms(2, 2, 2, 2)));
            assert_eq!(arms_of('╭'), Some(arms(0, 1, 1, 0)));
            assert_eq!(arms_of('╬'), Some(arms(3, 3, 3, 3)));
            assert!(has('█') && has('▒') && has('▟'));
            assert!(!has('╱') && !has('a'));
        }
    }
}
