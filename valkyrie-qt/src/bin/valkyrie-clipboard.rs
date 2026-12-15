//! What was copied lately, from the history `cliphist` keeps. Choose one to copy it again.
//! Running it again while it is open closes it.

fn main() {
    if valkyrie_core::once::closed_other("clipboard") {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Clipboard", "Clipboard.qml"))
}
