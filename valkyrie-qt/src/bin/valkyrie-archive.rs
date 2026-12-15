//! Open, unpack and make archives (zip, tar, 7z and more) with `bsdtar`.
//!
//!   valkyrie-archive FILE                list what is inside and offer to unpack it
//!   valkyrie-archive --extract FILE...   unpack each one next to itself, at once
//!   valkyrie-archive --compress PATH...  ask for a format and a name, then pack them

use std::path::PathBuf;

use valkyrie_core::archive::absolute;
use valkyrie_qt::archive::Request;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let mode = arguments.first().map(String::as_str);
    let rest = |skip: usize| -> Vec<PathBuf> {
        arguments.iter().skip(skip).map(|a| absolute(a)).filter(|p| p.exists()).collect()
    };
    let request = match mode {
        Some("--extract") => {
            let files: Vec<PathBuf> = rest(1).into_iter().filter(|p| p.is_file()).collect();
            if files.is_empty() {
                eprintln!("valkyrie-archive: nothing to unpack");
                return;
            }
            Request::Extract(files)
        }
        Some("--compress") => {
            let paths = rest(1);
            if paths.is_empty() {
                eprintln!("valkyrie-archive: nothing to pack");
                return;
            }
            Request::Compress(paths)
        }
        Some(_) => match rest(0).into_iter().find(|p| p.is_file()) {
            Some(archive) => Request::Open(archive),
            None => {
                eprintln!("valkyrie-archive: nothing to open");
                return;
            }
        },
        None => {
            eprintln!("usage: valkyrie-archive FILE | --extract FILE... | --compress PATH...");
            return;
        }
    };
    valkyrie_qt::archive::set_request(request);
    std::process::exit(valkyrie_qt::run("org.valkyrieos.Archive", "Archive.qml"))
}
