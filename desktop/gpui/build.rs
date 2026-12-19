//! Embeds the shared icon set (`desktop/icons`) as GPUI assets.
use std::fmt::Write;

use std::env;
use std::path::PathBuf;

include!("../embed_skill.rs");

fn main() {
    embed_skill(&PathBuf::from(env::var_os("OUT_DIR").unwrap()));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../icons");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("desktop/icons")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".svg"))
        .collect();
    names.sort();
    let mut out = String::from("pub static ICONS: &[(&str, &[u8])] = &[\n");
    for name in names {
        let path = dir.join(&name);
        writeln!(out, "    (\"icons/{name}\", include_bytes!({:?})),", path.canonicalize().unwrap()).unwrap();
    }
    out.push_str("];\n");
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icons.rs"), out).unwrap();
}
