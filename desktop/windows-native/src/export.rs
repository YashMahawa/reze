use anyhow::{bail, Context, Result};
use std::io::{Read, Seek};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub enum Format {
    Pdf { light_accent: Option<String>, options: Option<String> },
    Obsidian,
    /// One editable .reze file with the note's images inside.
    Portable,
    /// The Markdown with its pictures in an `assets` folder beside it.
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

pub fn run(source: PathBuf, output: PathBuf, format: Format) -> Result<()> {
    if matches!(format, Format::Markdown) {
        return markdown(source, output);
    }
    let engine =
        crate::engine_path().context("The shared engine is missing beside the Windows app.")?;
    let parent = output.parent().context("Missing output folder")?;
    let mut staging = tempfile::NamedTempFile::new_in(parent)?;
    let scratch = tempfile::tempdir_in(parent)?;
    let generated = scratch
        .path()
        .join(format!("export.{}", format.extension()));
    let mut command = Command::new(engine);
    match format {
        Format::Pdf { light_accent, options } => {
            command.arg("export").arg(source).arg(&generated);
            if let Some(options) = options {
                command.arg("--options").arg(options);
            }
            if let Some(accent) = light_accent {
                command.arg("--theme-accent").arg(accent);
            }
        }
        Format::Obsidian => {
            command.arg("obsidian").arg(&generated).arg(source);
        }
        Format::Portable => {
            command.arg("pack").arg(source).arg(&generated);
        }
        Format::Markdown => unreachable!(),
    }
    let mut log = tempfile::tempfile_in(scratch.path())?;
    let mut child = command
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.try_clone()?)
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                result?;
                bail!("The export timed out.");
            }
        }
    };
    if !status.success() {
        log.rewind()?;
        let mut bytes = Vec::new();
        log.take(8_192).read_to_end(&mut bytes)?;
        let message = String::from_utf8_lossy(&bytes);
        bail!("Export failed. {}", message.trim());
    }
    std::io::copy(&mut std::fs::File::open(generated)?, &mut staging)?;
    staging.as_file().sync_all()?;
    staging.persist_noclobber(output)?;
    Ok(())
}

/// Run the engine with `args`, failing with what it printed.
fn engine(args: &[&std::ffi::OsStr], scratch: &std::path::Path) -> Result<()> {
    let engine = crate::engine_path().context("The shared engine is missing beside the Windows app.")?;
    let mut log = tempfile::tempfile_in(scratch)?;
    let status = Command::new(engine)
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.try_clone()?)
        .status()?;
    if !status.success() {
        log.rewind()?;
        let mut bytes = Vec::new();
        log.take(8_192).read_to_end(&mut bytes)?;
        bail!("Export failed. {}", String::from_utf8_lossy(&bytes).trim());
    }
    Ok(())
}

/// GTK's Markdown export: the note's Markdown at `output`, its pictures in
/// an `assets` folder beside it (the engine packs the note, then unpacks
/// it, so pictures linked from anywhere come along).
fn markdown(source: PathBuf, output: PathBuf) -> Result<()> {
    let parent = output.parent().context("Missing output folder")?.to_path_buf();
    let scratch = tempfile::tempdir_in(&parent)?;
    let stem = output.file_stem().context("Missing file name")?.to_owned();
    let packed = scratch.path().join(&stem).with_extension("reze");
    let unpacked = scratch.path().join("out");
    engine(&["pack".as_ref(), source.as_os_str(), packed.as_os_str()], scratch.path())?;
    engine(&["unpack".as_ref(), packed.as_os_str(), unpacked.as_os_str()], scratch.path())?;
    let assets = unpacked.join("assets");
    if assets.is_dir() {
        let target = parent.join("assets");
        std::fs::create_dir_all(&target)?;
        for entry in std::fs::read_dir(&assets)? {
            let entry = entry?;
            let to = target.join(entry.file_name());
            let bytes = std::fs::read(entry.path())?;
            match std::fs::read(&to) {
                Ok(existing) if existing == bytes => {}
                Ok(_) => bail!("assets\\{} already exists and differs.", entry.file_name().to_string_lossy()),
                Err(_) => std::fs::write(&to, bytes)?,
            }
        }
    }
    let written = unpacked.join(&stem).with_extension("md");
    let mut staging = tempfile::NamedTempFile::new_in(&parent)?;
    std::io::copy(&mut std::fs::File::open(written)?, &mut staging)?;
    staging.as_file().sync_all()?;
    staging.persist(output)?;
    Ok(())
}
