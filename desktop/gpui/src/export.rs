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
    write_atomically(&path, options.to_string().as_bytes()).map_err(std::io::Error::other)
}

fn picture(source: &Source, target: &str, remote: bool) -> Option<Vec<u8>> {
    if target.starts_with("data:") {
        return smd_portable::image_bytes(target).ok().map(|(_, bytes)| bytes);
    }
    if let Some(url) = smd_portable::web_image_url(target) {
        if !crate::web_images::enabled() { return None; }
        let folder = smd_portable::web_image_dir()?;
        let cached = if remote {
            smd_portable::load_web_image(&folder, &url, crate::web_images::fetch)
        } else {
            smd_portable::cached_web_image(&folder, &url)
        }?;
        return std::fs::read(cached).ok();
    }
    if let Some(data) = source.held.get(target) {
        return smd_core::portable::image_bytes(data).ok().map(|(_, bytes)| bytes);
    }
    let data = smd_core::portable::local_image(source.folder.as_deref()?, target).ok()?;
    smd_portable::image_bytes(&data).ok().map(|(_, bytes)| bytes)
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

/// Cancellation wins until publication begins. A late press cannot turn a
/// successfully written file into a cancellation notice.
#[derive(Clone, Default)]
pub struct ExportJob(std::sync::Arc<std::sync::atomic::AtomicU8>);

impl ExportJob {
    pub fn cancel(&self) {
        use std::sync::atomic::Ordering::SeqCst;
        let _ = self.0.compare_exchange(0, 1, SeqCst, SeqCst);
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst) == 1
    }

    fn publish(&self, target: &Path, bytes: &[u8]) -> anyhow::Result<()> {
        use std::sync::atomic::Ordering::SeqCst;
        anyhow::ensure!(self.0.compare_exchange(0, 2, SeqCst, SeqCst).is_ok(), "PDF export canceled.");
        write_atomically(target, bytes)
    }
}

// The portable document budget, applied as each decoded PDF image
// arrives so a long note cannot accumulate an unbounded asset map.
fn image_budget(count: usize, total: usize) -> anyhow::Result<()> {
    anyhow::ensure!(count <= 512 && total <= 75_000_000,
        "{}", crate::i18n::tr("The export contains too many images or exceeds the image size budget."));
    Ok(())
}

#[test]
fn pdf_asset_budget_matches_portable_limits() {
    assert!(image_budget(512, 75_000_000).is_ok());
    assert!(image_budget(513, 10).is_err());
    assert!(image_budget(5, 75_000_001).is_err());
}

fn pdf(source: &Source, options: &serde_json::Value, target: &Path, job: &ExportJob) -> anyhow::Result<()> {
    let mut assets = HashMap::new();
    let mut total = 0;
    for name in smd_core::image_sources(&source.text) {
        anyhow::ensure!(!job.cancelled(), "PDF export canceled.");
        if assets.contains_key(&name) { continue; }
        if let Some(bytes) = picture(source, &name, true) {
            total += bytes.len();
            image_budget(assets.len() + 1, total)?;
            assets.insert(name, bytes);
        } else if crate::web_images::enabled() && smd_portable::web_image_url(&name).is_some() {
            anyhow::bail!("{}", crate::i18n::tr("Could not download the image {target}.").replace("{target}", &name));
        }
    }
    let mut parsed: smd_core::PdfOptions = serde_json::from_value(options.clone()).unwrap_or_default();
    if parsed.validate().is_err() {
        parsed = smd_core::PdfOptions::default();
    }
    anyhow::ensure!(!job.cancelled(), "PDF export canceled.");
    let bytes = smd_core::export(&source.text, &parsed, &assets)?;
    job.publish(target, &bytes)
}

fn packed(source: &Source, cached: bool) -> anyhow::Result<smd_core::portable::PortableDocument> {
    smd_core::portable::pack_into(&source.text, source.held.clone(), |name| {
        if cached && smd_portable::web_image_url(name).is_some() {
            let Some(bytes) = picture(source, name, false) else { return Ok(None) };
            if let Some((extension, bytes)) = smd_portable::accept_web_image(&bytes) {
                return Ok(Some(smd_portable::asset_data(&format!("assets/web.{extension}"), &bytes)?));
            }
        }
        Ok(source.folder.as_deref().and_then(|folder| smd_core::portable::local_image(folder, name).ok()))
    })
}

pub fn run(format: Format, source: &Source, options: &serde_json::Value, target: &Path, job: &ExportJob) -> anyhow::Result<()> {
    check_target(target)?;
    anyhow::ensure!(source.text.len() <= 20_000_000, "{}", crate::i18n::tr("The export supports up to 20 MB of note text."));
    match format {
        Format::Pdf => pdf(source, options, target, job),
        Format::Portable => write_atomically(target, &packed(source, true)?.encode_compressed()?),
        Format::Markdown => {
            // The note with its pictures in assets/ beside it; a different
            // picture already there under the same name is not replaced.
            let packed = packed(source, false)?;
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
                let bytes = picture(source, name, false)?;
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
        run(Format::Markdown, &source, &serde_json::json!({}), &out.join("Cat.md"), &ExportJob::default()).unwrap();
        let written = std::fs::read_to_string(out.join("Cat.md")).unwrap();
        assert!(written.contains("](assets/"), "{written}");
        assert!(out.join("assets").read_dir().unwrap().count() == 1);
        run(Format::Portable, &source, &serde_json::json!({}), &out.join("Cat.reze"), &ExportJob::default()).unwrap();
        assert!(std::fs::metadata(out.join("Cat.reze")).unwrap().len() > 0);
        run(Format::Zip, &source, &serde_json::json!({}), &out.join("Cat.zip"), &ExportJob::default()).unwrap();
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

#[test]
fn cancellation_cannot_overwrite_or_misreport_an_export() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("saved.pdf");
    let first = ExportJob::default();
    first.publish(&output, b"original").unwrap();
    first.cancel();
    assert!(!first.cancelled());
    let second = ExportJob::default();
    second.cancel();
    assert!(second.publish(&output, b"cancelled").is_err());
    assert_eq!(std::fs::read(output).unwrap(), b"original");
}
