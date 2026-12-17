//! The welcome screen. `--startup` is how Odin opens it when you log in, which the
//! "Launch at start" switch turns off. Started any other way, it always shows.

fn main() {
    let at_login = std::env::args().any(|a| a == "--startup");
    if at_login {
        // Decides for itself whether there is anything to say.
        valkyrie_core::run::start("valkyrie-security", &["--startup"]);
    }
    if at_login && valkyrie_core::welcome::off_file().exists() {
        return;
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Welcome", "Welcome.qml"))
}
