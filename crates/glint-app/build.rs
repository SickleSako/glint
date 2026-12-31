fn main() {
    let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("glint.manifest");
    println!("cargo:rerun-if-changed=glint.manifest");
    println!("cargo:rustc-link-arg-bin=glint=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bin=glint=/MANIFESTINPUT:{}",
        manifest.display()
    );
}
