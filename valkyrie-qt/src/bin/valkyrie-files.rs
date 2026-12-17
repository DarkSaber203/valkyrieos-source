//! Files: valkyrie-files [FOLDER | FILE | trash: | network:]. A file opens its folder with it
//! selected. `--vaults` opens the encrypted-vault manager.

fn main() {
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Files", "Files.qml"))
}
