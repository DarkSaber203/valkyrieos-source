//! Colour picker (Super+Shift+C): the screen is frozen, a magnifier follows the pointer, and a
//! click copies the colour under it. Tab changes between #RRGGBB, rgb() and hsl(). Escape or a
//! right click cancels.

fn main() {
    if valkyrie_core::once::closed_other("picker") {
        return;
    }
    if !valkyrie_qt::picker::capture_screen() {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Picker", "Picker.qml"))
}
