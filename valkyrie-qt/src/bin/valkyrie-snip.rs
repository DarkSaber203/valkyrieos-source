fn main() {
    if std::env::args().nth(1).is_none() {
        eprintln!("usage: valkyrie-snip PICTURE");
        std::process::exit(1);
    }
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Snip", "Snip.qml"));
}
