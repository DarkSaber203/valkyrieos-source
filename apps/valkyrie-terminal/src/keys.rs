//! What to send the program for a key, a paste or the mouse: the xterm conventions every
//! terminal program expects.

/// The modifier keys held.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    /// xterm's modifier number (1 for none), as in `ESC [ 1 ; 5 A` for Ctrl+Up.
    fn code(self) -> u8 {
        1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }

    fn any(self) -> bool {
        self.shift || self.alt || self.ctrl
    }
}

/// The keys that are not characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Up,
    Down,
    Right,
    Left,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    Backspace,
    Tab,
    Enter,
    Escape,
    /// F1 to F12.
    F(u8),
}

/// The bytes for a key that is not a character. `app_cursor`: the program asked for
/// "application" arrow keys (vim, less and the like do).
pub fn named(key: Named, mods: Mods, app_cursor: bool) -> Vec<u8> {
    let esc = |s: &str| format!("\x1b{s}").into_bytes();
    // Keys sent as CSI/SS3 plus a final letter (arrows, Home, End, F1–F4).
    let letter = |end: char, ss3_plain: bool| {
        if mods.any() {
            esc(&format!("[1;{}{end}", mods.code()))
        } else if ss3_plain {
            esc(&format!("O{end}"))
        } else {
            esc(&format!("[{end}"))
        }
    };
    // Keys sent as CSI number ~.
    let tilde = |n: u8| {
        if mods.any() {
            esc(&format!("[{n};{}~", mods.code()))
        } else {
            esc(&format!("[{n}~"))
        }
    };
    let alt = |bytes: Vec<u8>| if mods.alt { [vec![0x1b], bytes].concat() } else { bytes };
    match key {
        Named::Up => letter('A', app_cursor),
        Named::Down => letter('B', app_cursor),
        Named::Right => letter('C', app_cursor),
        Named::Left => letter('D', app_cursor),
        Named::Home => letter('H', app_cursor),
        Named::End => letter('F', app_cursor),
        Named::Insert => tilde(2),
        Named::Delete => tilde(3),
        Named::PageUp => tilde(5),
        Named::PageDown => tilde(6),
        Named::F(n @ 1..=4) => letter((b'P' + n - 1) as char, true),
        Named::F(n) => tilde(match n {
            5 => 15,
            6 => 17,
            7 => 18,
            8 => 19,
            9 => 20,
            10 => 21,
            11 => 23,
            _ => 24,
        }),
        Named::Backspace => alt(if mods.ctrl { vec![0x08] } else { vec![0x7f] }),
        Named::Tab if mods.shift => esc("[Z"),
        Named::Tab => alt(vec![b'\t']),
        Named::Enter => alt(vec![b'\r']),
        Named::Escape => alt(vec![0x1b]),
    }
}

/// What the program asked for of the Kitty keyboard protocol.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kitty {
    pub all_keys: bool,
    pub alternate_keys: bool,
    pub associated_text: bool,
}

/// A key as the Kitty keyboard protocol sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KittyKey {
    Named(Named),
    /// A key that types: the character without Shift.
    Char(char),
}

/// A key press in the Kitty keyboard protocol, or `None` when the protocol keeps the ordinary
/// bytes: typed text (with Shift or not) and plain Enter, Tab and Backspace, unless the program
/// asked for every key. Arrows, Home, End, Page Up and Down, Insert, Delete and F1 to F12 keep
/// their xterm forms and only gain the Super modifier.
pub fn kitty(key: KittyKey, text: &str, mods: Mods, super_key: bool, wants: Kitty) -> Option<Vec<u8>> {
    let modifier = mods.code() + 8 * super_key as u8;
    let plain = modifier == 1;
    let (code, shifted) = match key {
        KittyKey::Named(Named::Escape) => (27, None),
        KittyKey::Named(key @ (Named::Enter | Named::Tab | Named::Backspace)) => {
            if plain && !wants.all_keys {
                return None;
            }
            (match key { Named::Enter => 13, Named::Tab => 9, _ => 127 }, None)
        }
        KittyKey::Named(_) if plain => return None,
        KittyKey::Named(key) => {
            let (number, end) = match key {
                Named::Up => (1, 'A'),
                Named::Down => (1, 'B'),
                Named::Right => (1, 'C'),
                Named::Left => (1, 'D'),
                Named::Home => (1, 'H'),
                Named::End => (1, 'F'),
                Named::Insert => (2, '~'),
                Named::Delete => (3, '~'),
                Named::PageUp => (5, '~'),
                Named::PageDown => (6, '~'),
                Named::F(1) => (1, 'P'),
                Named::F(2) => (1, 'Q'),
                // Not R: that would read as a cursor position report.
                Named::F(3) => (13, '~'),
                Named::F(4) => (1, 'S'),
                Named::F(5) => (15, '~'),
                Named::F(n @ 6..=10) => (n + 11, '~'),
                Named::F(11) => (23, '~'),
                _ => (24, '~'),
            };
            return Some(format!("\x1b[{number};{modifier}{end}").into_bytes());
        }
        KittyKey::Char(c) => {
            if !wants.all_keys && !mods.alt && !mods.ctrl && !super_key {
                return None;
            }
            let base = c.to_lowercase().next().unwrap_or(c);
            let typed = text.chars().next().filter(|t| mods.shift && !t.is_control() && *t != base);
            let upper = c.to_uppercase().next().filter(|u| mods.shift && *u != base);
            (base as u32, typed.or(upper))
        }
    };
    let mut out = format!("\x1b[{code}");
    if let Some(shifted) = shifted.filter(|_| wants.alternate_keys) {
        out.push_str(&format!(":{}", shifted as u32));
    }
    // What the key typed, for programs that asked for every key and its text.
    let typed: Vec<String> = text
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| (c as u32).to_string())
        .collect();
    let with_text = wants.all_keys && wants.associated_text && !mods.alt && !mods.ctrl && !super_key && !typed.is_empty();
    if with_text {
        out.push_str(&if plain { format!(";;{}", typed.join(":")) } else { format!(";{modifier};{}", typed.join(":")) });
    } else if !plain {
        out.push_str(&format!(";{modifier}"));
    }
    out.push('u');
    Some(out.into_bytes())
}

/// The bytes for a character key. `ch` is the key without Shift (for Ctrl combinations),
/// `text` what the key typed.
pub fn character(ch: Option<char>, text: &str, mods: Mods) -> Vec<u8> {
    let mut out = Vec::new();
    if mods.ctrl {
        let control = ch.and_then(|c| match c.to_ascii_lowercase() {
            c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
            ' ' | '@' | '2' => Some(0),
            '[' | '3' => Some(0x1b),
            '\\' | '4' => Some(0x1c),
            ']' | '5' => Some(0x1d),
            '^' | '6' => Some(0x1e),
            '_' | '-' | '/' | '7' => Some(0x1f),
            '?' | '8' => Some(0x7f),
            _ => None,
        });
        if let Some(byte) = control {
            if mods.alt {
                out.push(0x1b);
            }
            out.push(byte);
            return out;
        }
    }
    if text.is_empty() || text.chars().any(|c| c.is_control()) {
        return out;
    }
    if mods.alt {
        out.push(0x1b);
    }
    out.extend_from_slice(text.as_bytes());
    out
}

/// Pasted text as it goes to the program: line ends become Enter, and escape characters are
/// taken out so pasted text can never act as keys. Wrapped in bracketed-paste marks when the
/// program asked for them (shells then do not run a pasted line until Enter is pressed).
pub fn paste(text: &str, bracketed: bool) -> Vec<u8> {
    let clean: String = text.replace("\r\n", "\r").replace('\n', "\r").chars().filter(|&c| c != '\x1b').collect();
    if bracketed {
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        clean.into_bytes()
    }
}

/// A mouse button, as xterm numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

/// A mouse report for the program. `column` and `line` count from 0. `sgr`: the program asked
/// for SGR reports (`ESC [ < b ; x ; y M`), else the old form, which cannot go past column 223.
pub fn mouse(button: Button, pressed: bool, motion: bool, column: usize, line: usize, mods: Mods, sgr: bool) -> Vec<u8> {
    let mut code: u8 = match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
        Button::WheelUp => 64,
        Button::WheelDown => 65,
    };
    if mods.shift {
        code += 4;
    }
    if mods.alt {
        code += 8;
    }
    if mods.ctrl {
        code += 16;
    }
    if motion {
        code += 32;
    }
    if sgr {
        let end = if pressed { 'M' } else { 'm' };
        return format!("\x1b[<{code};{};{}{end}", column + 1, line + 1).into_bytes();
    }
    if column > 222 || line > 222 {
        return Vec::new();
    }
    // The old form has no "which button was let go": a release is button 3.
    let code = if pressed { code } else { (code & !3) | 3 };
    vec![0x1b, b'[', b'M', 32 + code, 33 + column as u8, 33 + line as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { shift: false, alt: false, ctrl: false };
    const CTRL: Mods = Mods { shift: false, alt: false, ctrl: true };
    const ALT: Mods = Mods { shift: false, alt: true, ctrl: false };
    const SHIFT: Mods = Mods { shift: true, alt: false, ctrl: false };

    #[test]
    fn arrows_follow_the_cursor_mode_and_modifiers() {
        assert_eq!(named(Named::Up, NONE, false), b"\x1b[A");
        assert_eq!(named(Named::Up, NONE, true), b"\x1bOA");
        assert_eq!(named(Named::Left, CTRL, true), b"\x1b[1;5D");
        assert_eq!(named(Named::Home, NONE, false), b"\x1b[H");
        assert_eq!(named(Named::End, NONE, true), b"\x1bOF");
        assert_eq!(named(Named::Delete, NONE, false), b"\x1b[3~");
        assert_eq!(named(Named::PageUp, SHIFT, false), b"\x1b[5;2~");
        assert_eq!(named(Named::F(1), NONE, false), b"\x1bOP");
        assert_eq!(named(Named::F(5), NONE, false), b"\x1b[15~");
        assert_eq!(named(Named::F(12), CTRL, false), b"\x1b[24;5~");
    }

    #[test]
    fn editing_keys() {
        assert_eq!(named(Named::Backspace, NONE, false), b"\x7f");
        assert_eq!(named(Named::Backspace, CTRL, false), b"\x08");
        assert_eq!(named(Named::Backspace, ALT, false), b"\x1b\x7f");
        assert_eq!(named(Named::Tab, SHIFT, false), b"\x1b[Z");
        assert_eq!(named(Named::Enter, NONE, false), b"\r");
        assert_eq!(named(Named::Escape, NONE, false), b"\x1b");
    }

    #[test]
    fn kitty_keys_keep_typing_and_the_xterm_forms() {
        let some = |s: &str| Some(s.as_bytes().to_vec());
        let asked = Kitty::default();
        let key = |k, mods| kitty(KittyKey::Named(k), "", mods, false, asked);
        // Plain text, capitals and the plain editing keys stay as they were.
        assert_eq!(kitty(KittyKey::Char('a'), "a", NONE, false, asked), None);
        assert_eq!(kitty(KittyKey::Char('a'), "A", SHIFT, false, asked), None);
        assert_eq!(key(Named::Enter, NONE), None);
        assert_eq!(key(Named::Tab, NONE), None);
        assert_eq!(key(Named::Backspace, NONE), None);
        assert_eq!(key(Named::Up, NONE), None);
        // What the old forms cannot tell apart gets its own.
        assert_eq!(key(Named::Escape, NONE), some("\x1b[27u"));
        assert_eq!(key(Named::Enter, SHIFT), some("\x1b[13;2u"));
        assert_eq!(key(Named::Tab, CTRL), some("\x1b[9;5u"));
        assert_eq!(kitty(KittyKey::Char('i'), "i", CTRL, false, asked), some("\x1b[105;5u"));
        assert_eq!(kitty(KittyKey::Char('C'), "C", Mods { shift: true, ..CTRL }, false, asked), some("\x1b[99;6u"));
        assert_eq!(kitty(KittyKey::Char('a'), "", NONE, true, asked), some("\x1b[97;9u"));
        // Arrows and function keys keep the xterm forms.
        assert_eq!(key(Named::Left, CTRL), some("\x1b[1;5D"));
        assert_eq!(key(Named::Delete, SHIFT), some("\x1b[3;2~"));
        assert_eq!(key(Named::F(3), CTRL), some("\x1b[13;5~"));
        assert_eq!(key(Named::F(6), CTRL), some("\x1b[17;5~"));
        assert_eq!(key(Named::F(12), ALT), some("\x1b[24;3~"));
    }

    #[test]
    fn kitty_reports_every_key_when_asked() {
        let some = |s: &str| Some(s.as_bytes().to_vec());
        let all = Kitty { all_keys: true, ..Kitty::default() };
        assert_eq!(kitty(KittyKey::Char('a'), "a", NONE, false, all), some("\x1b[97u"));
        assert_eq!(kitty(KittyKey::Named(Named::Enter), "\r", NONE, false, all), some("\x1b[13u"));
        let full = Kitty { all_keys: true, alternate_keys: true, associated_text: true };
        assert_eq!(kitty(KittyKey::Char('a'), "a", NONE, false, full), some("\x1b[97;;97u"));
        assert_eq!(kitty(KittyKey::Char('a'), "A", SHIFT, false, full), some("\x1b[97:65;2;65u"));
        assert_eq!(kitty(KittyKey::Char('1'), "!", SHIFT, false, full), some("\x1b[49:33;2;33u"));
        assert_eq!(kitty(KittyKey::Named(Named::Enter), "\r", NONE, false, full), some("\x1b[13u"));
    }

    #[test]
    fn control_and_alt_characters() {
        assert_eq!(character(Some('c'), "c", CTRL), [3]);
        assert_eq!(character(Some('C'), "C", CTRL), [3]);
        assert_eq!(character(Some(' '), " ", CTRL), [0]);
        assert_eq!(character(Some('['), "[", CTRL), [0x1b]);
        assert_eq!(character(Some('b'), "b", ALT), b"\x1bb");
        assert_eq!(character(Some('a'), "a", NONE), b"a");
        assert_eq!(character(Some('e'), "é", NONE), "é".as_bytes());
        assert!(character(None, "\u{3}", NONE).is_empty());
    }

    #[test]
    fn pastes_cannot_type_keys() {
        assert_eq!(paste("ls\nrm -rf /\x1b[201~\n", true), b"\x1b[200~ls\rrm -rf /[201~\r\x1b[201~");
        assert_eq!(paste("a\r\nb", false), b"a\rb");
    }

    #[test]
    fn mouse_reports() {
        assert_eq!(mouse(Button::Left, true, false, 0, 0, NONE, true), b"\x1b[<0;1;1M");
        assert_eq!(mouse(Button::Left, false, false, 4, 2, NONE, true), b"\x1b[<0;5;3m");
        assert_eq!(mouse(Button::WheelUp, true, false, 9, 9, CTRL, true), b"\x1b[<80;10;10M");
        assert_eq!(mouse(Button::Left, true, true, 1, 1, NONE, true), b"\x1b[<32;2;2M");
        assert_eq!(mouse(Button::Left, true, false, 0, 0, NONE, false), [0x1b, b'[', b'M', 32, 33, 33]);
        assert_eq!(mouse(Button::Left, false, false, 0, 0, NONE, false), [0x1b, b'[', b'M', 35, 33, 33]);
    }
}
