//! Gives the .exe its icon and the name Windows shows in Task Manager, and
//! packs the Linux build that reads T3 Code inside WSL.

use std::{env, fs, path::Path};

fn main() {
    let windows = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|t| t == "windows");

    // Releases set this. Other builds work too, only not with T3 in WSL.
    println!("cargo:rerun-if-env-changed=T3_DISCORD_WSL_READER");
    let reader = match env::var("T3_DISCORD_WSL_READER") {
        Ok(path) if windows => {
            println!("cargo:rerun-if-changed={path}");
            fs::read(&path).unwrap_or_else(|e| panic!("T3_DISCORD_WSL_READER {path}: {e}"))
        }
        _ => Vec::new(),
    };
    let out = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    fs::write(Path::new(&out).join("reader"), reader).expect("writing to OUT_DIR");

    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    // The resource compiler only comes with Windows, where releases are built.
    if windows && cfg!(windows) {
        winresource::WindowsResource::new()
            .set_icon("../../assets/icon.ico")
            .set("ProductName", "T3 Code on Discord")
            .set("FileDescription", "T3 Code on Discord")
            .compile()
            .expect("embedding the icon");
    }
}
