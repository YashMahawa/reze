//! Export through the shared engine, in-process (what the other apps run
//! as `smd-engine`): PDF with GTK's options, a portable Reze note, Markdown
//! with its pictures in `assets/` beside it, and an Obsidian-ready ZIP.
//! Every picture the note shows goes with it: held in a portable note, or
//! a file beside the note.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Portable,
    Markdown,
    Zip,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Pdf, Format::Portable, Format::Markdown, Format::Zip];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Portable => "reze",
            Self::Markdown => "md",
            Self::Zip => "zip",
        }
    }
}

/// GTK's page sizes, by engine key.
pub const PAPER: [(&str, &str); 11] = [
    ("a3", "A3"),
    ("a4", "A4"),
    ("a5", "A5"),
    ("a6", "A6"),
    ("iso-b4", "B4 (ISO)"),
    ("iso-b5", "B5 (ISO)"),
    ("iso-b6", "B6 (ISO)"),
    ("letter", "Letter"),
    ("legal", "Legal"),
    ("tabloid", "Tabloid"),
    ("executive", "Executive"),
];

/// The note to export: its words, the pictures a portable note holds, and
/// the folder its linked pictures are found in.
pub struct Source {
    pub text: String,
    pub held: BTreeMap<String, String>,
    pub folder: Option<PathBuf>,
    pub stem: String,
}

/// GTK's PDF options file, shared by the apps on this computer.
pub fn options_path() -> Option<PathBuf> {
    crate::theme::config_dir().map(|dir| dir.join("native-gtk-pdf.json"))
}

pub fn saved_options() -> serde_json::Value {
    options_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}))
}

pub fn save_options(options: &serde_json::Value) -> std::io::Result<()> {
    let path = options_path().ok_or_else(|| std::io::Error::other("no settings folder"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, options.to_string())?;
    std::fs::rename(&partial, &path)
}

fn picture(source: &Source, target: &str) -> Option<Vec<u8>> {
    if let Some(data) = source.held.get(target) {
        return smd_core::portable::image_bytes(data).ok().map(|(_, bytes)| bytes);
    }
    let path = crate::layout::picture_path(target, source.folder.as_deref())?;
    std::fs::read(path).ok()
}

fn check_target(target: &Path) -> anyhow::Result<()> {
    if target.symlink_metadata().is_ok_and(|meta| meta.is_symlink()) {
        anyhow::bail!("{}", crate::i18n::tr("Choose a destination that is not a symbolic link."));
    }
    Ok(())
}

fn write_atomically(target: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    use std::io::Write;
    check_target(target)?;
    let folder = target.parent().ok_or_else(|| anyhow::anyhow!("No export folder"))?;
    let mut output = tempfile::NamedTempFile::new_in(folder)?;
    output.write_all(bytes)?;
    output.as_file().sync_all()?;
    output.persist(target)?;
    Ok(())
}

pub fn pdf(source: &Source, options: &serde_json::Value, target: &Path) -> anyhow::Result<()> {
    let mut assets = HashMap::new();
    for name in smd_core::image_sources(&source.text) {
        if let Some(bytes) = picture(source, &name) {
            assets.insert(name, bytes);
        }
    }
    let mut parsed: smd_core::PdfOptions = serde_json::from_value(options.clone()).unwrap_or_default();
    if parsed.validate().is_err() {
        parsed = smd_core::PdfOptions::default();
    }
    let bytes = smd_core::export(&source.text, &parsed, &assets)?;
    write_atomically(target, &bytes)
}

fn packed(source: &Source) -> anyhow::Result<smd_core::portable::PortableDocument> {
    smd_core::portable::pack_into(&source.text, source.held.clone(), |name| {
        Ok(source.folder.as_deref().and_then(|folder| smd_core::portable::local_image(folder, name).ok()))
    })
}

pub fn run(format: Format, source: &Source, options: &serde_json::Value, target: &Path) -> anyhow::Result<()> {
    check_target(target)?;
    anyhow::ensure!(source.text.len() <= 20_000_000, "{}", crate::i18n::tr("The export supports up to 20 MB of note text."));
    match format {
        Format::Pdf => pdf(source, options, target),
        Format::Portable => write_atomically(target, &packed(source)?.encode_compressed()?),
        Format::Markdown => {
            // The note with its pictures in assets/ beside it; a different
            // picture already there under the same name is not replaced.
            let packed = packed(source)?;
            let folder = target.parent().unwrap_or(Path::new("."));
            // write_assets checks path types and returns only files created
            // by this call. Never remove an existing shared picture on failure.
            let created = smd_core::portable::write_assets(folder, &packed.assets)?;
            let result = write_atomically(target, packed.markdown.as_bytes());
            if result.is_err() {
                for file in created { let _ = std::fs::remove_file(file); }
            }
            result
        }
        Format::Zip => {
            let mut vault = smd_core::obsidian::Vault::default();
            let resolve = |name: &str| -> Option<(String, Vec<u8>)> {
                let bytes = picture(source, name)?;
                let mime = smd_core::portable::sniff_image(&bytes).or_else(|| smd_core::portable::asset_mime(name))?;
                Some((mime.to_owned(), bytes))
            };
            vault.add_note(&source.stem, &source.text, &resolve)?;
            write_atomically(target, &vault.zip()?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_export_takes_pictures_into_assets() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("cat.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4"/></svg>"#).unwrap();
        let source = Source { text: "# Cat\n\n![a cat](cat.svg)\n".into(), held: BTreeMap::new(), folder: Some(dir.path().into()), stem: "Cat".into() };
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        run(Format::Markdown, &source, &serde_json::json!({}), &out.join("Cat.md")).unwrap();
        let written = std::fs::read_to_string(out.join("Cat.md")).unwrap();
        assert!(written.contains("](assets/"), "{written}");
        assert!(out.join("assets").read_dir().unwrap().count() == 1);
        run(Format::Portable, &source, &serde_json::json!({}), &out.join("Cat.reze")).unwrap();
        assert!(std::fs::metadata(out.join("Cat.reze")).unwrap().len() > 0);
        run(Format::Zip, &source, &serde_json::json!({}), &out.join("Cat.zip")).unwrap();
        assert!(std::fs::read(out.join("Cat.zip")).unwrap().starts_with(b"PK"));
    }
}

#[cfg(unix)]
#[test]
fn export_never_follows_a_partial_symlink_or_replaces_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let victim = dir.path().join("other.md");
    let target = dir.path().join("note.md");
    std::fs::write(&victim, "untouched").unwrap();
    std::os::unix::fs::symlink(&victim, dir.path().join("note.md.partial")).unwrap();
    write_atomically(&target, b"new").unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");
    let link = dir.path().join("link.md");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(write_atomically(&link, b"lost").is_err());
    assert!(link.is_symlink());
}
