//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let stash = root.join("winutil/third_party/stash");
    let out = root.join("target/stash-build");
    println!("cargo:rerun-if-changed={}", stash.display());
    // Separate locked workspace, executable and allocator.
    let status = std::process::Command::new(std::env::var_os("CARGO").unwrap())
        .current_dir(root)
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .env_remove("CARGO_MAKEFLAGS")
        .env_remove("MAKEFLAGS")
        .args(["build", "--locked", "--release", "--bin", "stash", "--manifest-path"])
        .arg(stash.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&out)
        .status()
        .expect("build Smooth Stash");
    assert!(status.success(), "Stash build failed");
    println!("cargo:rustc-env=SMOOTH_STASH_EXE={}", out.join("release/stash.exe").display());
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/smooth.ico")
        .set_manifest_file("res/smooth.manifest")
        .set("ProductName", "Smooth")
        .set("FileDescription", "Smooth")
        .set("CompanyName", "Smooth contributors")
        .set("OriginalFilename", "smooth.exe")
        .set("InternalName", "smooth")
        .set("LegalCopyright", "Smooth contributors, GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
