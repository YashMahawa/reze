//! Embeds the shared icon set (`desktop/icons`) as GPUI assets.
use std::fmt::Write;

use std::env;
use std::path::PathBuf;

include!("../embed_skill.rs");

fn main() {
    embed_skill(&PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    windows_resources();
    // The shared set, then this app's own drawings over it: standard-weight
    // Material Symbols, which the other desktops don't take.
    let mut names = std::collections::BTreeMap::new();
    for dir in ["../icons", "icons"] {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
        println!("cargo:rerun-if-changed={}", dir.display());
        for entry in std::fs::read_dir(&dir).expect("icons").flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".svg") {
                names.insert(name, entry.path());
            }
        }
    }
    let mut out = String::from("pub static ICONS: &[(&str, &[u8])] = &[\n");
    for (name, path) in names {
        writeln!(out, "    (\"icons/{name}\", include_bytes!({:?})),", path.canonicalize().unwrap()).unwrap();
    }
    out.push_str("];\n");
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icons.rs"), out).unwrap();
}

/// The .exe's icon (resource 1, which GPUI also gives its windows) and version
/// details. The manifest is GPUI's own.
fn windows_resources() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../windows-native/reze.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.split('-').next().unwrap().replace('.', ",");
    let icon = icon.to_string_lossy().replace('\\', "/");
    let script = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Reze"
      VALUE "FileDescription", "Reze"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "reze"
      VALUE "OriginalFilename", "Reze.exe"
      VALUE "ProductName", "Reze"
      VALUE "ProductVersion", "{version}"
      VALUE "LegalCopyright", "MIT licence"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("reze.rc");
    std::fs::write(&file, script).unwrap();
    embed_resource::compile(&file, embed_resource::NONE).manifest_required().unwrap();
}
