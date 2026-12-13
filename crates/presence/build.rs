//! Gives the .exe its icon and the name Windows shows in Task Manager.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    // The resource compiler only comes with Windows, where releases are built.
    if target == "windows" && cfg!(windows) {
        winresource::WindowsResource::new()
            .set_icon("../../assets/icon.ico")
            .set("ProductName", "T3 Code on Discord")
            .set("FileDescription", "T3 Code on Discord")
            .compile()
            .expect("embedding the icon");
    }
}
