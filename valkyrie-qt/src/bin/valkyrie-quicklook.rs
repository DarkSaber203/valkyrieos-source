//! Quick Look: fast preview of the files picked in Files. Space or Escape closes it, Enter
//! opens the file for real, Left and Right move between several files.

use std::path::PathBuf;

fn main() {
    // Space again closes it.
    if valkyrie_core::once::closed_other("quicklook") {
        return;
    }
    let files: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).filter(|p| p.exists()).collect();
    if files.is_empty() {
        return;
    }
    valkyrie_qt::quicklook::set_files(files);
    std::process::exit(valkyrie_qt::run("org.valkyrieos.QuickLook", "QuickLook.qml"))
}
