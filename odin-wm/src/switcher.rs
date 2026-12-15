//! Alt+Tab. Odin keeps the choice, because it sees the keys, and writes what to draw to
//! `$XDG_RUNTIME_DIR/odin-switcher` for `valkyrie-switcher`, which only shows it:
//!
//! ```text
//! selected<TAB>ID
//! window<TAB>ID<TAB>WORKSPACE<TAB>APP_ID<TAB>TITLE        (0 for minimized; most recent first)
//! ```
//!
//! Pictures of the windows are written next to it by `thumbs.rs`. The file is removed when the
//! choice is made, which is also how the switcher knows to go away.

/// One window in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u32,
    /// From 1; 0 for a minimized window.
    pub workspace: usize,
    pub app_id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Switcher {
    pub rows: Vec<Row>,
    pub index: usize,
}

impl Switcher {
    /// Start on the window after the front one (or the last, going backwards). With fewer than two
    /// windows there is nothing to choose between.
    pub fn begin(rows: Vec<Row>, backwards: bool) -> Option<Switcher> {
        if rows.len() < 2 {
            return None;
        }
        let index = if backwards { rows.len() - 1 } else { 1 };
        Some(Switcher { rows, index })
    }

    pub fn step(&mut self, forwards: bool) {
        let n = self.rows.len();
        self.index = if forwards { (self.index + 1) % n } else { (self.index + n - 1) % n };
    }

    pub fn selected(&self) -> u32 {
        self.rows[self.index].id
    }

    pub fn text(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n'], " ");
        let mut text = format!("selected\t{}\n", self.selected());
        for row in &self.rows {
            text.push_str(&format!(
                "window\t{}\t{}\t{}\t{}\n",
                row.id,
                row.workspace,
                clean(&row.app_id),
                clean(&row.title)
            ));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(n: u32) -> Vec<Row> {
        (1..=n).map(|id| Row { id, workspace: 1, app_id: format!("app{id}"), title: format!("Window {id}") }).collect()
    }

    #[test]
    fn one_window_has_nothing_to_switch_to() {
        assert_eq!(Switcher::begin(rows(0), false), None);
        assert_eq!(Switcher::begin(rows(1), false), None);
    }

    #[test]
    fn a_quick_tap_picks_the_previous_window() {
        let s = Switcher::begin(rows(3), false).unwrap();
        assert_eq!(s.selected(), 2);
    }

    #[test]
    fn shift_starts_from_the_oldest() {
        let s = Switcher::begin(rows(4), true).unwrap();
        assert_eq!(s.selected(), 4);
    }

    #[test]
    fn stepping_wraps_both_ways() {
        let mut s = Switcher::begin(rows(3), false).unwrap();
        s.step(true);
        assert_eq!(s.selected(), 3);
        s.step(true);
        assert_eq!(s.selected(), 1);
        s.step(false);
        assert_eq!(s.selected(), 3);
        s.step(false);
        s.step(false);
        assert_eq!(s.selected(), 1);
    }

    #[test]
    fn the_file_lists_every_window_and_the_choice() {
        let mut list = rows(2);
        list[1].title = "tab\there\nand a line".into();
        let s = Switcher::begin(list, false).unwrap();
        let text = s.text();
        assert!(text.starts_with("selected\t2\n"));
        assert_eq!(text.lines().count(), 3);
        assert!(text.contains("window\t2\t1\tapp2\ttab here and a line\n"));
    }
}
