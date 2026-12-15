//! Terminal colours: the 16 ValkyrieOS colours (the same as Konsole's `Valkyrie.colorscheme`,
//! written out here so Týr needs nothing from the shell package), the 256-colour cube, and
//! what a cell's colours are once bold, dim and reverse are taken into account.

use alacritty_terminal::{
    term::{cell::Flags, color::Colors},
    vte::ansi::{Color as Ansi, NamedColor, Rgb},
};
use iced::Color;

/// A set of 16 colours with a foreground and background.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scheme {
    pub ansi: [Rgb; 16],
    pub foreground: Rgb,
    pub background: Rgb,
}

const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    Rgb { r, g, b }
}

/// Dark (the default): Valkyrie.colorscheme.
pub const DARK: Scheme = Scheme {
    ansi: [
        rgb(59, 66, 82),
        rgb(191, 97, 106),
        rgb(163, 190, 140),
        rgb(235, 203, 139),
        rgb(129, 161, 193),
        rgb(180, 142, 173),
        rgb(136, 192, 208),
        rgb(229, 233, 240),
        rgb(76, 86, 106),
        rgb(208, 112, 121),
        rgb(178, 205, 155),
        rgb(240, 212, 155),
        rgb(146, 177, 209),
        rgb(196, 158, 189),
        rgb(143, 188, 187),
        rgb(236, 239, 244),
    ],
    foreground: rgb(236, 239, 244),
    background: rgb(13, 15, 20),
};

/// For the light themes: the same hues, deep enough to read on a pale background; "white"
/// becomes a grey so text a program writes in white still shows.
pub const LIGHT: Scheme = Scheme {
    ansi: [
        rgb(46, 52, 64),
        rgb(176, 64, 76),
        rgb(78, 122, 52),
        rgb(158, 112, 18),
        rgb(52, 96, 150),
        rgb(136, 84, 132),
        rgb(32, 120, 140),
        rgb(110, 118, 135),
        rgb(76, 86, 106),
        rgb(196, 78, 90),
        rgb(92, 140, 64),
        rgb(176, 128, 26),
        rgb(66, 112, 170),
        rgb(156, 98, 150),
        rgb(40, 138, 158),
        rgb(59, 66, 82),
    ],
    foreground: rgb(36, 41, 51),
    background: rgb(236, 239, 244),
};

/// High contrast: plain, bright colours on black.
pub const CONTRAST: Scheme = Scheme {
    ansi: [
        rgb(0, 0, 0),
        rgb(255, 92, 92),
        rgb(92, 255, 92),
        rgb(255, 255, 92),
        rgb(110, 160, 255),
        rgb(255, 110, 255),
        rgb(92, 255, 255),
        rgb(230, 230, 230),
        rgb(128, 128, 128),
        rgb(255, 140, 140),
        rgb(150, 255, 150),
        rgb(255, 255, 160),
        rgb(160, 200, 255),
        rgb(255, 160, 255),
        rgb(160, 255, 255),
        rgb(255, 255, 255),
    ],
    foreground: rgb(255, 255, 255),
    background: rgb(0, 0, 0),
};

/// Colour `index` of the 256 (16–231 the cube, 232–255 the greys).
pub fn indexed(scheme: &Scheme, index: u8) -> Rgb {
    match index {
        0..=15 => scheme.ansi[index as usize],
        16..=231 => {
            let i = index - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
        }
        232..=255 => {
            let v = 8 + (index - 232) * 10;
            rgb(v, v, v)
        }
    }
}

/// The colour a program asked about with OSC 4/10/11 (always the dark scheme: the answer only
/// tells a program whether the background is dark or light, and Týr's is mostly glass).
pub fn answer(index: usize) -> Rgb {
    match index {
        0..=255 => indexed(&DARK, index as u8),
        257 => DARK.background,
        _ => DARK.foreground,
    }
}

fn dim(c: Rgb) -> Rgb {
    let f = |v: u8| ((v as f32) * 0.66) as u8;
    rgb(f(c.r), f(c.g), f(c.b))
}

/// What a colour in a cell is, `None` for the default background (left as glass).
pub fn resolve(scheme: &Scheme, colors: &Colors, color: Ansi) -> Option<Rgb> {
    match color {
        Ansi::Spec(c) => Some(c),
        Ansi::Indexed(i) => Some(colors[i as usize].unwrap_or_else(|| indexed(scheme, i))),
        Ansi::Named(named) => {
            let i = named as usize;
            if i < 16 {
                return Some(colors[i].unwrap_or(scheme.ansi[i]));
            }
            match named {
                NamedColor::Background => None,
                NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => {
                    Some(colors[NamedColor::Foreground].unwrap_or(scheme.foreground))
                }
                NamedColor::DimForeground => Some(dim(scheme.foreground)),
                _ => {
                    // Dim black … dim white.
                    let base = i.saturating_sub(NamedColor::DimBlack as usize).min(7);
                    Some(dim(scheme.ansi[base]))
                }
            }
        }
    }
}

/// A cell's text colour and background, with dim, hidden and reverse applied. A background of
/// `None` is the window's own.
pub fn cell_colors(scheme: &Scheme, colors: &Colors, fg: Ansi, bg: Ansi, flags: Flags) -> (Rgb, Option<Rgb>) {
    let mut front = resolve(scheme, colors, fg).unwrap_or(scheme.foreground);
    let mut back = resolve(scheme, colors, bg);
    if flags.contains(Flags::DIM) {
        front = dim(front);
    }
    if flags.contains(Flags::INVERSE) {
        let was_front = front;
        front = back.unwrap_or(scheme.background);
        back = Some(was_front);
    }
    if flags.contains(Flags::HIDDEN) {
        front = back.unwrap_or(scheme.background);
    }
    (front, back)
}

pub fn to_iced(c: Rgb, alpha: f32) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_256_colours_follow_xterm() {
        assert_eq!(indexed(&DARK, 1), DARK.ansi[1]);
        assert_eq!(indexed(&DARK, 16), rgb(0, 0, 0));
        assert_eq!(indexed(&DARK, 196), rgb(255, 0, 0));
        assert_eq!(indexed(&DARK, 21), rgb(0, 0, 255));
        assert_eq!(indexed(&DARK, 231), rgb(255, 255, 255));
        assert_eq!(indexed(&DARK, 232), rgb(8, 8, 8));
        assert_eq!(indexed(&DARK, 255), rgb(238, 238, 238));
    }

    #[test]
    fn reverse_swaps_and_the_default_background_stays_glass() {
        let colors = Colors::default();
        let plain = cell_colors(&DARK, &colors, Ansi::Named(NamedColor::Foreground), Ansi::Named(NamedColor::Background), Flags::empty());
        assert_eq!(plain, (DARK.foreground, None));
        let reversed =
            cell_colors(&DARK, &colors, Ansi::Named(NamedColor::Foreground), Ansi::Named(NamedColor::Background), Flags::INVERSE);
        assert_eq!(reversed, (DARK.background, Some(DARK.foreground)));
        let truecolor = cell_colors(&DARK, &colors, Ansi::Spec(rgb(1, 2, 3)), Ansi::Indexed(4), Flags::empty());
        assert_eq!(truecolor, (rgb(1, 2, 3), Some(DARK.ansi[4])));
    }
}
