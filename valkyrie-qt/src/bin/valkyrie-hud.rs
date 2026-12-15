//! The performance overlay (Super+H): processor, graphics and memory, plus quick switches.
//! Running it again closes it.

fn main() {
    if valkyrie_core::once::closed_other("hud") {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Hud", "Hud.qml"))
}
