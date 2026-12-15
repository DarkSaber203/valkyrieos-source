fn main() {
    let quick = std::env::args().skip(1).any(|a| a == "--quick");
    if quick && valkyrie_core::once::closed_other("quicknote") {
        return;
    }
    let id = if quick { "org.valkyrieos.QuickNote" } else { "org.valkyrieos.Notes" };
    std::process::exit(valkyrie_qt::run(id, "Notes.qml"));
}
