//! Builds the small C++ shim over poppler-cpp (`src/shim.cpp`).

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/shim.cpp");
    let mut build = cc::Build::new();
    build.cpp(true).std("c++17").file("src/shim.cpp").warnings(false);
    let flags = Command::new("pkg-config").args(["--cflags", "poppler-cpp"]).output();
    match flags {
        Ok(out) if out.status.success() => {
            for flag in String::from_utf8_lossy(&out.stdout).split_whitespace() {
                if let Some(dir) = flag.strip_prefix("-I") {
                    build.include(dir);
                } else {
                    build.flag(flag);
                }
            }
        }
        _ => {
            build.include("/usr/include/poppler/cpp");
        }
    }
    build.compile("forseti_shim");
    println!("cargo:rustc-link-lib=poppler-cpp");
}
