//! Builds blumi's icon and version into blumi.exe with the Windows SDK's own
//! resource compiler (rc.exe), found beside the newest SDK.

use std::path::PathBuf;

fn rc_exe() -> Option<PathBuf> {
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x64",
    };
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&kits).ok()?.flatten().map(|e| e.path()).filter(|p| p.join(arch).join("rc.exe").exists() || p.join("x64").join("rc.exe").exists()).collect();
    versions.sort();
    let v = versions.pop()?;
    [v.join(arch).join("rc.exe"), v.join("x64").join("rc.exe")].into_iter().find(|p| p.exists())
}

fn main() {
    println!("cargo:rerun-if-changed=assets/blumi.rc");
    println!("cargo:rerun-if-changed=assets/blumi.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=rc.exe not found: blumi.exe will have no icon");
        return;
    };
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let (a, b, c) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let out = dir.join("blumi.res");
    std::fs::write(dir.join("blumi-version.h"), format!("#define BLUMI_V1 {a}\n#define BLUMI_V2 {b}\n#define BLUMI_V3 {c}\n#define BLUMI_VS \"{version}\"\n")).expect("version header");
    let status = std::process::Command::new(rc)
        .arg("/nologo")
        .arg("/i")
        .arg(&dir)
        .arg("/fo")
        .arg(&out)
        .arg("assets/blumi.rc")
        .status()
        .expect("rc.exe");
    assert!(status.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
