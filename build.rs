fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "MXUI-RS");
    res.set("FileDescription", "MXUI-RS (MAME frontend)");
    res.set("OriginalFilename", "mxui-rs.exe");
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    if !ver.is_empty() {
        res.set("FileVersion", &format!("{ver}.0"));
        res.set("ProductVersion", &format!("{ver}.0"));
    }
    if let Err(e) = res.compile() {
        println!("cargo:warning=icon resource not embedded ({e}); runtime window icon is still used");
    }
}
