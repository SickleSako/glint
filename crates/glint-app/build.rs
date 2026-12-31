use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn find_rc() -> PathBuf {
    if let Some(rc) = env::var_os("RC") {
        let p = PathBuf::from(rc);
        if p.is_file() {
            return p;
        }
    }
    if Command::new("rc.exe")
        .arg("/?")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
    {
        return PathBuf::from("rc.exe");
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.is_file())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return latest;
        }
    }
    panic!("Windows SDK resource compiler (rc.exe) not found");
}

fn main() {
    let dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    let manifest = dir.join("glint.manifest");
    println!("cargo:rerun-if-changed=glint.manifest");
    println!("cargo:rustc-link-arg-bin=glint=/MANIFEST:EMBED");
    println!(
        "cargo:rustc-link-arg-bin=glint=/MANIFESTINPUT:{}",
        manifest.display()
    );

    let rc_file = dir.join("glint.rc");
    let res_file = out_dir.join("glint.res");
    println!("cargo:rerun-if-changed=glint.rc");
    println!("cargo:rerun-if-changed=assets/glint.ico");

    let status = Command::new(find_rc())
        .args(["/nologo", "/fo"])
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .expect("Failed to execute rc.exe");
    assert!(status.success(), "rc.exe failed with status {status}");
    println!("cargo:rustc-link-arg-bin=glint={}", res_file.display());
}
