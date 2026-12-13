use std::env;
use std::path::PathBuf;

include!("../embed_skill.rs");

fn main() {
    embed_manifest();
    // The portable agent skill, as GTK's and the Mac's: Settings › AI agents exports it.
    embed_skill(&PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory")));
}

fn embed_manifest() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=supermd.manifest");
    println!("cargo:rerun-if-changed=supermd.rc");
    println!("cargo:rerun-if-changed=reze.ico");
    let base = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=supermd-windows=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=supermd-windows=/MANIFESTINPUT:{}",
            base.join("supermd.manifest").display()
        );
        return;
    }
    let target = std::env::var("TARGET").expect("target triple");
    let compiler = format!("{}-w64-mingw32-windres", target.split('-').next().unwrap());
    let output = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("supermd-manifest.o");
    let status = std::process::Command::new(&compiler)
        .current_dir(base)
        .args([
            "--input",
            "supermd.rc",
            "--output-format",
            "coff",
            "--output",
        ])
        .arg(&output)
        .status()
        .unwrap_or_else(|error| panic!("run {compiler}: {error}"));
    assert!(
        status.success(),
        "compile the Windows manifest, icon and version resources"
    );
    println!(
        "cargo:rustc-link-arg-bin=supermd-windows={}",
        output.display()
    );
}
