//! Platforms whose install step is not written yet: nothing updates itself,
//! so `target` is `None` and the rest is never reached.
use std::path::{Path, PathBuf};

use super::{Found, Staged};

pub fn target() -> Option<PathBuf> {
    None
}

pub fn check() -> Result<Found, String> {
    Ok(Found::Current)
}

pub fn download(_version: &str, _target: &Path, _progress: impl FnMut(u8)) -> Result<Staged, String> {
    Err(String::new())
}

pub fn install(_staged: &Staged, _target: &Path) -> Result<(), String> {
    Err(String::new())
}

pub fn sound(_staged: &Staged) -> bool {
    false
}

pub fn discard(_staged: &Staged) {}

pub fn relaunch() {}
