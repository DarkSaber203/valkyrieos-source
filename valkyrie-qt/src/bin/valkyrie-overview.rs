//! Every workspace and the windows on them. Click a workspace to go there, a window to bring it
//! forward, right-click a window to send it to another workspace. Running it again closes it.

fn main() {
    if valkyrie_core::once::closed_other("overview") {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Overview", "Overview.qml"))
}
