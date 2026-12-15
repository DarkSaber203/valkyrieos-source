//! Emoji and symbols (Super+.). Type to search (in English and in the desktop's language), pick
//! with the mouse or the arrow keys and Enter. The emoji goes on the clipboard and Odin pastes
//! it into the window that had the keyboard before, then the old clipboard is put back.

fn main() {
    if valkyrie_core::once::closed_other("emoji") {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Emoji", "Emoji.qml"))
}
