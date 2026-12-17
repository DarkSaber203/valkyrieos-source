//! The security setup: encryption, Secure Boot and the TPM, one step at a time, and the summary
//! Settings links to. `--startup` (from Welcome, at sign-in) opens it only when it is due.

fn main() {
    if std::env::args().any(|a| a == "--startup") {
        if !valkyrie_qt::security::due() {
            return;
        }
        // Let the desktop and Welcome come up first, so this ends up in front.
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Security", "Security.qml"))
}
