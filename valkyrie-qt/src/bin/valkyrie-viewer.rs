//! Look at pictures. Open one and the others in its folder are a key press away.
//!
//! Left and Right: previous and next. + and -: zoom. 0: fit the window. R: turn it.
//! E: mark it up in the picture editor. Delete: move it to the trash. Escape: close.

use std::path::PathBuf;

fn main() {
    let path = std::env::args().skip(1).map(PathBuf::from).find(|p| p.is_file());
    valkyrie_qt::viewer::set_path(path);
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Viewer", "Viewer.qml"))
}
