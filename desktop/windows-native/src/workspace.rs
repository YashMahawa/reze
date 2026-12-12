use std::fs;
use std::path::{Path, PathBuf};

pub struct Entry {
    pub path: PathBuf,
    pub children: Vec<Entry>,
}

pub fn note_path(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ["md", "markdown", "fmd", "reze", "smd"]
            .iter()
            .any(|suffix| ext.eq_ignore_ascii_case(suffix))
    })
}

/// Keep the first 60 distinct stems in alphabetical order, independent of
/// the order in which the filesystem returns entries.
pub fn note_names(folder: &Path) -> Vec<String> {
    use std::collections::BTreeSet;

    fn walk(folder: &Path, depth: u8, names: &mut BTreeSet<(String, String)>) {
        let Ok(entries) = fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() && depth < 3 {
                walk(&path, depth + 1, names);
            } else if kind.is_file() && path.extension().is_some_and(|ext| {
                ["md", "smd", "reze"].iter().any(|suffix| ext.eq_ignore_ascii_case(suffix))
            }) {
                if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                    names.insert((stem.to_lowercase(), stem.to_owned()));
                    if names.len() > 60 {
                        names.pop_last();
                    }
                }
            }
        }
    }

    let mut names = BTreeSet::new();
    walk(folder, 0, &mut names);
    names.into_iter().map(|(_, name)| name).collect()
}

impl Entry {
    pub fn scan(root: PathBuf, cancelled: impl Fn() -> bool) -> Self {
        let mut budget = 20_000;
        let children = walk(&root, &mut budget, 0, &cancelled);
        Self {
            path: root,
            children,
        }
    }
}

fn walk(
    root: &Path,
    budget: &mut usize,
    depth: usize,
    cancelled: &impl Fn() -> bool,
) -> Vec<Entry> {
    if depth > 64 || *budget == 0 || cancelled() {
        return Vec::new();
    }
    let Ok(dir) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut folders = Vec::new();
    let mut notes = Vec::new();
    for entry in dir.flatten() {
        if *budget == 0 || cancelled() {
            break;
        }
        *budget -= 1;
        let name = entry.file_name();
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            let name = name.to_string_lossy();
            if name.starts_with('.')
                || matches!(name.as_ref(), "target" | "node_modules" | "__pycache__")
            {
                continue;
            }
            // Windows junctions can report themselves as directory entries.
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if entry
                    .metadata()
                    .is_ok_and(|md| md.file_attributes() & 0x400 != 0)
                {
                    continue;
                }
            }
            let children = walk(&path, budget, depth + 1, cancelled);
            if !children.is_empty() {
                folders.push(Entry { path, children });
            }
        } else if kind.is_file() && note_path(&path) {
            notes.push(Entry {
                path,
                children: Vec::new(),
            });
        }
    }
    folders.sort_by(|a, b| a.path.cmp(&b.path));
    notes.sort_by(|a, b| a.path.cmp(&b.path));
    folders.extend(notes);
    folders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_menu_sorts_stems_across_three_subfolders_and_limits_results() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("one/two/three/four")).unwrap();
        for file in [
            "Z.md", "a.SMD", "one/Z.reze", "one/two/three/b.reze",
            "one/two/three/four/deep.md", ".hidden.md", "other.markdown",
        ] {
            fs::write(root.join(file), "").unwrap();
        }
        assert_eq!(note_names(root), ["a", "b", "Z"]);
        for i in 0..61 {
            fs::write(root.join(format!("{i:02}.md")), "").unwrap();
        }
        let names = note_names(root);
        assert_eq!(names.len(), 60);
        assert_eq!(names[59], "59");
    }

    #[test]
    fn hides_asset_only_directories_and_keeps_ancestors_of_notes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::create_dir(root.join("assets")).unwrap();
        fs::write(root.join("a/b/Study.SMD"), "").unwrap();
        fs::write(root.join("assets/image.svg"), "").unwrap();
        let workspace = Entry::scan(root.to_owned(), || false);
        assert_eq!(workspace.children.len(), 1);
        assert_eq!(
            workspace.children[0].children[0].children[0].path,
            root.join("a/b/Study.SMD")
        );
    }
}
