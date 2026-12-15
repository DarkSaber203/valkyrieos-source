//! Where the taskbar's buttons are, so the panels they open can appear right above them.
//!
//! The taskbar writes one line per button to `$XDG_RUNTIME_DIR/valkyrie-taskbar`:
//! `name left right above`, in logical pixels: from the left of the screen to the button's left
//! edge, from the button's right edge to the right of the screen, and from the bottom of the
//! screen to the top of the taskbar.

use std::path::PathBuf;

/// The space between a panel and the taskbar under it.
pub const GAP: i32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub left: i32,
    pub right: i32,
    pub above: i32,
}

fn path() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|dir| PathBuf::from(dir).join("valkyrie-taskbar"))
}

pub fn describe(spots: &[(&str, Spot)]) -> String {
    spots.iter().map(|(name, s)| format!("{name} {} {} {}\n", s.left, s.right, s.above)).collect()
}

pub fn find(text: &str, name: &str) -> Option<Spot> {
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        if words.next()? != name {
            return None;
        }
        let mut number = || words.next()?.parse::<i32>().ok().filter(|n| (0..100_000).contains(n));
        Some(Spot { left: number()?, right: number()?, above: number()? })
    })
}

/// Write the buttons' places if they have changed since `last`.
pub fn publish(spots: &[(&str, Spot)], last: &mut String) {
    let text = describe(spots);
    if text == *last {
        return;
    }
    let Some(path) = path() else { return };
    let temporary = path.with_extension("tmp");
    if std::fs::write(&temporary, &text).and_then(|()| std::fs::rename(&temporary, &path)).is_ok() {
        *last = text;
    }
}

/// Where the taskbar's button `name` is, if the taskbar is running and has said so.
pub fn spot(name: &str) -> Option<Spot> {
    find(&std::fs::read_to_string(path()?).ok()?, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_go_through_the_file_unchanged() {
        let launcher = Spot { left: 14, right: 1850, above: 72 };
        let clock = Spot { left: 1780, right: 60, above: 72 };
        let text = describe(&[("launcher", launcher), ("clock", clock)]);
        assert_eq!(find(&text, "launcher"), Some(launcher));
        assert_eq!(find(&text, "clock"), Some(clock));
        assert_eq!(find(&text, "power"), None);
    }

    #[test]
    fn broken_lines_are_ignored() {
        assert_eq!(find("clock 10 x 72\n", "clock"), None);
        assert_eq!(find("clock 10 20\n", "clock"), None);
        assert_eq!(find("clock -5 20 72\n", "clock"), None);
        assert_eq!(find("clocks 1 2 3\nclock 4 5 6\n", "clock"), Some(Spot { left: 4, right: 5, above: 6 }));
    }
}
