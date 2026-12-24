fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=wbuild.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico");
    res.set("ProductName", "LaserLab");
    res.set("FileDescription", "LaserLab");
    res.set("CompanyName", "LaserLab");
    res.set("LegalCopyright", "MIT licensed");
    res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
    res.set("FileVersion", env!("CARGO_PKG_VERSION"));
    res.set("OriginalFilename", "LaserLab.exe");
    if let Err(err) = res.compile() {
        panic!("could not compile Windows resources: {err}");
    }
}
