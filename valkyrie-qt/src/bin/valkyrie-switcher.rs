//! The Alt+Tab window list. Odin chooses; this only shows what Odin wrote to `odin-switcher`
//! and the pictures it drew to `odin-thumbs/`, and goes away when the file does.

fn main() {
    if valkyrie_qt::switcher::read_choice().is_none() {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Switcher", "Switcher.qml"))
}
