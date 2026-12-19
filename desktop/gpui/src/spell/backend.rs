//! Prefer UTF-8 Hunspell files. Native dictionaries are still needed for
//! Apple system languages and distributions that only install Aspell.
use super::native;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    sync::LazyLock,
};

pub use native::CHOSEN_KEY;

type Files = BTreeMap<String, PathBuf>;
static FILES: LazyLock<Files> = LazyLock::new(|| {
    let mut files = Files::new();
    if let Some(dir) = crate::theme::data_dir() {
        discover(&dir.join("dictionaries"), &mut files);
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for sub in [".local/share/hunspell", ".hunspell", "Library/Spelling"] {
            discover(&home.join(sub), &mut files);
        }
    }
    #[cfg(unix)]
    for dir in [
        "/usr/share/hunspell",
        "/usr/local/share/hunspell",
        "/usr/share/myspell/dicts",
        "/Library/Spelling",
    ] {
        discover(Path::new(dir), &mut files);
    }
    files
});

fn discover(dir: &Path, files: &mut Files) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "aff") || !path.with_extension("dic").is_file()
        {
            continue;
        }
        let Some(tag) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if tag.is_empty()
            || !tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            continue;
        }
        files.entry(tag.replace('-', "_")).or_insert(path);
    }
}

pub fn installed() -> Vec<String> {
    let mut tags = native::installed();
    tags.extend(FILES.keys().cloned());
    tags.sort();
    tags.dedup();
    tags
}

pub fn default_languages() -> Vec<String> {
    native::default_languages()
}

pub enum Dictionary {
    Rust(Rc<RefCell<spellbook::Dictionary>>, String),
    Native(native::Dictionary),
}

type Cache = BTreeMap<String, Rc<RefCell<spellbook::Dictionary>>>;
thread_local! { static CACHE: RefCell<Cache> = const { RefCell::new(Cache::new()) }; }

fn personal(tag: &str) -> Option<PathBuf> {
    Some(
        crate::theme::data_dir()?
            .join("words")
            .join(format!("{tag}.txt")),
    )
}

fn load(path: &Path, words: Option<&Path>) -> Option<spellbook::Dictionary> {
    let aff = fs::read_to_string(path).ok()?;
    let dic = fs::read_to_string(path.with_extension("dic")).ok()?;
    let mut dict = spellbook::Dictionary::new(&aff, &dic).ok()?;
    if let Some(text) = words.and_then(|p| fs::read_to_string(p).ok()) {
        for word in text.lines() {
            let _ = dict.add(word);
        }
    }
    Some(dict)
}

impl Dictionary {
    pub fn open(language: &str) -> Option<Self> {
        let exact = language.replace('-', "_");
        let primary = exact.split('_').next()?;
        let matched = FILES
            .get_key_value(&exact)
            .or_else(|| FILES.get_key_value(primary))
            .or_else(|| {
                (exact == "en")
                    .then(|| FILES.get_key_value("en_US"))
                    .flatten()
            })
            .or_else(|| {
                (primary == exact)
                    .then(|| {
                        FILES
                            .iter()
                            .find(|(tag, _)| tag.split('_').next() == Some(primary))
                    })
                    .flatten()
            });
        if let Some((tag, path)) = matched {
            let found = CACHE.with(|cache| {
                let mut cache = cache.borrow_mut();
                if let Some(dict) = cache.get(tag) {
                    return Some(dict.clone());
                }
                let dict = Rc::new(RefCell::new(load(path, personal(tag).as_deref())?));
                cache.insert(tag.clone(), dict.clone());
                Some(dict)
            });
            if let Some(dict) = found {
                return Some(Self::Rust(dict, tag.clone()));
            }
        }
        native::Dictionary::open(language).map(Self::Native)
    }

    pub fn check(&self, word: &str) -> bool {
        match self {
            Self::Rust(d, _) => d.borrow().check(word),
            Self::Native(d) => d.check(word),
        }
    }
    pub fn suggest(&self, word: &str) -> Vec<String> {
        match self {
            Self::Native(d) => d.suggest(word),
            Self::Rust(d, _) => {
                let mut out = Vec::new();
                d.borrow().suggest(word, &mut out);
                out
            }
        }
    }
    pub fn add(&self, word: &str) {
        match self {
            Self::Native(d) => d.add(word),
            Self::Rust(d, tag) => {
                if word.contains(['\n', '\r', '/'])
                    || d.borrow().check(word)
                    || d.borrow_mut().add(word).is_err()
                {
                    return;
                }
                if let Some(path) = personal(tag) {
                    if let Some(parent) = path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    if let Ok(mut file) =
                        fs::OpenOptions::new().append(true).create(true).open(path)
                    {
                        let _ = writeln!(file, "{word}");
                    }
                }
            }
        }
    }
}

#[test]
fn only_paired_dictionaries_and_learned_words() {
    let dir = tempfile::tempdir().unwrap();
    let aff = dir.path().join("en-GB.aff");
    fs::write(&aff, "SET UTF-8\n").unwrap();
    fs::write(dir.path().join("fr.aff"), "SET UTF-8\n").unwrap();
    fs::write(aff.with_extension("dic"), "2\ncolour\nbook\n").unwrap();
    let words = dir.path().join("words.txt");
    fs::write(&words, "Reze\n").unwrap();
    let mut files = Files::new();
    discover(dir.path(), &mut files);
    assert_eq!(files.len(), 1);
    let dictionary = load(&files["en_GB"], Some(&words)).unwrap();
    assert!(dictionary.check("colour") && dictionary.check("Reze"));
    assert!(!dictionary.check("boook"));
}
