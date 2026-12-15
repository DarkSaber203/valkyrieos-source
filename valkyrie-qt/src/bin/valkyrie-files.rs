//! Files: valkyrie-files [FOLDER | FILE | trash: | network:]. A file opens its folder with it
//! selected.

fn main() {
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Files", "Files.qml"))
}
