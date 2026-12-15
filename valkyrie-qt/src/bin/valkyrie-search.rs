//! Quick Search (Super+K): type to find an app, an open window, a Settings page or a file, or
//! to work something out. Enter opens the highlighted result, Up and Down move, Escape closes.
//! Running it again while it is open closes it.

fn main() {
    if valkyrie_core::once::closed_other("search") {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Search", "Search.qml"))
}
