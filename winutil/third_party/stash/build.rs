fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=src/lib.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // The name is written down once, in lib.rs.
        let lib = std::fs::read_to_string("src/lib.rs").expect("src/lib.rs");
        let name = lib.split("const NAME: &str = \"").nth(1).and_then(|rest| rest.split('"').next()).expect("NAME in src/lib.rs");
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon.ico").set_icon_with_id("assets/tray.ico", "2").set_icon_with_id("assets/tray-light.ico", "3");
        resource.set("ProductName", name).set("FileDescription", name).set("OriginalFilename", &format!("{name}.exe"));
        resource.compile().expect("the Windows icon and version details should compile");
    }
}
