//! Where each desktop icon sits: a grid filled down each column, remembered between logins.

use std::{collections::HashMap, fs, path::PathBuf};

use crate::config;

/// Column and row.
pub type Cell = (i32, i32);

/// The Trash is not a file, so its key cannot be mistaken for one.
pub const TRASH: &str = "/trash";

fn file() -> PathBuf {
    config::directory().join("desktop-layout")
}

pub fn parse(text: &str) -> HashMap<String, Cell> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let column = parts.next()?.parse().ok()?;
            let row = parts.next()?.parse().ok()?;
            Some((parts.next()?.to_string(), (column, row)))
        })
        .collect()
}

pub fn serialize(places: &HashMap<String, Cell>) -> String {
    let mut lines: Vec<String> = places
        .iter()
        // A name with a line break in it cannot be written down; it just goes wherever is free.
        .filter(|(name, _)| !name.contains('\n'))
        .map(|(name, (column, row))| format!("{column} {row} {name}\n"))
        .collect();
    lines.sort();
    lines.concat()
}

pub fn load() -> HashMap<String, Cell> {
    parse(&fs::read_to_string(file()).unwrap_or_default())
}

pub fn save(places: &HashMap<String, Cell>) {
    let result = fs::create_dir_all(config::directory()).and_then(|()| fs::write(file(), serialize(places)));
    if let Err(e) = result {
        eprintln!("could not save the desktop layout: {e}");
    }
}

/// Keep an icon's place when it is renamed.
pub fn renamed(from: &str, to: &str) {
    let mut places = load();
    if let Some(cell) = places.remove(from) {
        places.insert(to.to_string(), cell);
        save(&places);
    }
}

/// A cell for every name, in the order given: its own if that is on screen and not taken,
/// otherwise the first free one. Icons that no longer fit overlap in the last cell rather than
/// vanish.
pub fn arrange(names: &[String], saved: &HashMap<String, Cell>, columns: i32, rows: i32) -> Vec<Cell> {
    let (columns, rows) = (columns.max(1), rows.max(1));
    let mut taken: Vec<Cell> = Vec::new();
    let mut cells: Vec<Option<Cell>> = names
        .iter()
        .map(|name| {
            let cell = *saved.get(name)?;
            let fits = (0..columns).contains(&cell.0) && (0..rows).contains(&cell.1);
            (fits && !taken.contains(&cell)).then(|| {
                taken.push(cell);
                cell
            })
        })
        .collect();
    for cell in cells.iter_mut().filter(|c| c.is_none()) {
        let free = (0..columns)
            .flat_map(|c| (0..rows).map(move |r| (c, r)))
            .find(|c| !taken.contains(c))
            .unwrap_or((columns - 1, rows - 1));
        taken.push(free);
        *cell = Some(free);
    }
    cells.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_places_are_kept_and_the_rest_fill_gaps() {
        let names: Vec<String> = ["a", "b", "c d", "e"].map(String::from).to_vec();
        let saved = parse("2 1 c d\n0 0 b\n9 9 e\njunk\n");
        assert_eq!(arrange(&names, &saved, 4, 3), [(0, 1), (0, 0), (2, 1), (0, 2)]);
        assert_eq!(parse(&serialize(&saved)), saved);
        // Two names claiming one cell: the second moves.
        let clash = parse("0 0 a\n0 0 b\n");
        assert_eq!(arrange(&names[..2], &clash, 2, 2), [(0, 0), (0, 1)]);
        // A full screen never loses an icon.
        assert_eq!(arrange(&names, &HashMap::new(), 1, 2), [(0, 0), (0, 1), (0, 1), (0, 1)]);
    }
}
