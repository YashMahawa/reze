//! Export through the shared engine bundled beside the app (Contents/MacOS),
//! as the Linux and Windows apps do: PDF, Obsidian ZIP and portable Reze.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub enum Format {
    Pdf { options: String },
    Obsidian,
    Portable,
    /// GTK's Markdown: the note as .md with its pictures in assets/ beside it.
    Markdown,
}

impl Format {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Pdf { .. } => "pdf",
            Self::Obsidian => "zip",
            Self::Portable => "reze",
            Self::Markdown => "md",
        }
    }
}

pub fn engine() -> Option<PathBuf> {
    std::env::var_os("SUPERMD_ENGINE_PATH")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok().map(|exe| exe.with_file_name("smd-engine")))
        .filter(|path| path.is_file())
}

/// Markdown: the engine packs the note (taking in its linked pictures) and
/// unpacks it into a hidden folder; the .md and its assets then move beside
/// `output`. An existing different picture of the same name is not replaced.
fn markdown(source: &Path, output: &Path) -> anyhow::Result<()> {
    let folder = output.parent().unwrap_or(Path::new("."));
    let packed = folder.join(format!(".reze-export-{}.reze", std::process::id()));
    let unpacked = folder.join(format!(".reze-export-{}", std::process::id()));
    let result = (|| {
        run(source, &packed, &Format::Portable)?;
        let engine = engine().ok_or_else(|| anyhow::anyhow!("The shared engine is missing from Reze.app."))?;
        let done = Command::new(engine).arg("unpack").arg(&packed).arg(&unpacked).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output()?;
        if !done.status.success() {
            let message = String::from_utf8_lossy(&done.stderr);
            anyhow::bail!("{}", message.lines().last().unwrap_or("The export failed."));
        }
        let note = std::fs::read_dir(&unpacked)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "md"))
            .ok_or_else(|| anyhow::anyhow!("The export failed."))?;
        let assets = unpacked.join("assets");
        if assets.is_dir() {
            let target = folder.join("assets");
            if target.symlink_metadata().is_ok_and(|meta| !meta.is_dir()) {
                anyhow::bail!("The assets path must be a folder.");
            }
            std::fs::create_dir_all(&target)?;
            for entry in std::fs::read_dir(&assets)?.filter_map(Result::ok) {
                let into = target.join(entry.file_name());
                if into.exists() {
                    if std::fs::read(&into)? != std::fs::read(entry.path())? {
                        anyhow::bail!("assets/{} already exists; choose another folder.", entry.file_name().to_string_lossy());
                    }
                    continue;
                }
                std::fs::rename(entry.path(), &into)?;
            }
        }
        std::fs::rename(&note, output)?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&packed);
    let _ = std::fs::remove_dir_all(&unpacked);
    result
}

/// Run the engine into a temporary file beside `output`, then move it into place.
pub fn run(source: &Path, output: &Path, format: &Format) -> anyhow::Result<()> {
    if matches!(format, Format::Markdown) {
        return markdown(source, output);
    }
    let engine = engine().ok_or_else(|| anyhow::anyhow!("The shared engine is missing from Reze.app."))?;
    let folder = output.parent().unwrap_or(Path::new("."));
    let staging = folder.join(format!(".reze-export-{}.{}", std::process::id(), format.extension()));
    let mut command = Command::new(engine);
    match format {
        Format::Pdf { options } => {
            command.arg("export").arg(source).arg(&staging).arg("--options").arg(options);
        }
        Format::Obsidian => {
            command.arg("obsidian").arg(&staging).arg(source);
        }
        Format::Portable => {
            command.arg("pack").arg(source).arg(&staging);
        }
        Format::Markdown => unreachable!("handled above"),
    }
    let result = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output()?;
    if !result.status.success() {
        let _ = std::fs::remove_file(&staging);
        let message = String::from_utf8_lossy(&result.stderr);
        anyhow::bail!("{}", message.lines().last().unwrap_or("The export failed."));
    }
    std::fs::rename(&staging, output)?;
    Ok(())
}

pub const SIZES: [(&str, &str); 11] = [
    ("a4", "A4"), ("a3", "A3"), ("a5", "A5"), ("a6", "A6"), ("iso-b4", "B4 (ISO)"),
    ("iso-b5", "B5 (ISO)"), ("iso-b6", "B6 (ISO)"), ("letter", "Letter"), ("legal", "Legal"),
    ("tabloid", "Tabloid"), ("executive", "Executive"),
];
