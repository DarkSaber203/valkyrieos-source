//! The Store: apps from the Arch and CachyOS repositories, Flathub and (when turned on) the AUR.
//! `valkyrie-store updates` opens the updates page.

fn main() {
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Store", "Store.qml"))
}
