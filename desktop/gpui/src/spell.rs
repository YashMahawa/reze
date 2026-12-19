//! Offline spell and grammar checking in the editor (Source, Live and
//! Split's source side), off by default as in GTK and the AppKit app:
//! misspellings get a red wavy underline, grammar slips (a repeated word,
//! a/an) a blue one, and right-click offers suggestions and Add to
//! dictionary. Code, maths, links and front matter are never checked
//! (`proofread::protected`). The words are judged by the system's own
//! dictionaries: Enchant on Linux (loaded at run time, so the app starts
//! without it), NSSpellChecker on macOS.

use std::ops::Range;

/// Settings › Writing: (spelling, grammar). The keys are GTK's on Linux.
pub fn settings() -> (bool, bool) {
    (crate::settings::flag(SPELL_KEY, false), crate::settings::flag(GRAMMAR_KEY, false))
}

/// The settings keys: GTK's on Linux (through its ini), the AppKit app's on macOS.
pub const SPELL_KEY: &str = if cfg!(target_os = "macos") { "spellcheck" } else { "spellCheck" };
pub const GRAMMAR_KEY: &str = if cfg!(target_os = "macos") { "grammarcheck" } else { "grammarCheck" };

/// UTF-16 ranges (as the shared grammar check gives them) as byte ranges.
fn utf16_to_bytes(text: &str, ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut map = Vec::with_capacity(text.len() + 1);
    for (byte, c) in text.char_indices() {
        for _ in 0..c.len_utf16() {
            map.push(byte);
        }
    }
    map.push(text.len());
    ranges.into_iter().filter_map(|range| Some(*map.get(range.start)?..*map.get(range.end)?)).collect()
}

/// Byte ranges of misspelled words and of grammar slips in `text`.
pub fn proofread(text: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (spell, grammar) = settings();
    if !(spell || grammar) || text.len() > 2_000_000 {
        return (Vec::new(), Vec::new());
    }
    let mut languages = crate::proofread::note_languages(text);
    if languages.is_empty() {
        languages = backend::default_languages();
    }
    let english = crate::proofread::is_english(&languages);
    let grammar = if grammar && english { utf16_to_bytes(text, crate::proofread::grammar(text)) } else { Vec::new() };
    let mut spelling = Vec::new();
    if spell {
        let dictionaries: Vec<(Script, backend::Dictionary)> =
            languages.iter().filter_map(|tag| backend::Dictionary::open(tag).map(|dictionary| (language_script(tag), dictionary))).collect();
        if !dictionaries.is_empty() {
            let skip = crate::proofread::protected(text);
            let mut skip_index = 0;
            static WORD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
            let word = WORD.get_or_init(|| regex::Regex::new(r"[\p{L}][\p{L}\p{M}'’]*").unwrap());
            for found in word.find_iter(text) {
                let range = found.range();
                while skip_index < skip.len() && skip[skip_index].end <= range.start {
                    skip_index += 1;
                }
                if skip.get(skip_index).is_some_and(|zone| zone.start <= range.start) {
                    continue;
                }
                let token = text[range.clone()].trim_end_matches(['\'', '’']);
                if !crate::proofread::checkable(token) {
                    continue;
                }
                // Judged only by dictionaries for its script; Chinese,
                // Japanese, Thai and the like are skipped.
                let script = token.chars().next().map_or(Script::Unchecked, script_of);
                let mut judges = dictionaries.iter().filter(|(covers, _)| script != Script::Unchecked && *covers == script).peekable();
                if judges.peek().is_some() && !judges.any(|(_, dictionary)| dictionary.check(token)) {
                    spelling.push(range.start..range.start + token.len());
                }
                if spelling.len() >= 20_000 {
                    break;
                }
            }
        }
    }
    (spelling, grammar)
}

/// Suggestions for `word` from the note's dictionaries (eight at most).
pub fn suggestions(word: &str, text: &str) -> Vec<String> {
    let mut languages = crate::proofread::note_languages(text);
    if languages.is_empty() {
        languages = backend::default_languages();
    }
    let mut out: Vec<String> = Vec::new();
    for tag in &languages {
        if let Some(dictionary) = backend::Dictionary::open(tag) {
            for guess in dictionary.suggest(word) {
                if out.len() < 8 && !out.contains(&guess) {
                    out.push(guess);
                }
            }
        }
    }
    out
}

/// Add `word` to the personal dictionary.
pub fn learn(word: &str, text: &str) {
    let mut languages = crate::proofread::note_languages(text);
    if languages.is_empty() {
        languages = backend::default_languages();
    }
    if let Some(dictionary) = languages.iter().find_map(|tag| backend::Dictionary::open(tag)) {
        dictionary.add(word);
    }
}

/// The dictionaries this computer has, for Settings › Language.
pub fn installed() -> Vec<String> {
    backend::installed()
}

/// The dictionaries chosen (empty: the system's language).
pub fn chosen() -> Vec<String> {
    let saved = crate::theme::load()[backend::CHOSEN_KEY].as_str().map(str::to_owned).unwrap_or_default();
    saved.split(';').map(str::trim).filter(|tag| !tag.is_empty()).map(str::to_owned).collect()
}

/// The dictionaries in use: the chosen ones, else the system's language.
pub fn effective() -> Vec<String> {
    let chosen = chosen();
    if chosen.is_empty() { backend::default_languages() } else { chosen }
}

/// Keep the chosen dictionaries (macOS takes one; empty lets it tell).
pub fn set_chosen(tags: &[String]) {
    let value = if cfg!(target_os = "macos") { tags.first().cloned().unwrap_or_default() } else { tags.join(";") };
    let _ = crate::theme::save(backend::CHOSEN_KEY, serde_json::Value::String(value));
}

/// GTK's name for a dictionary: "English (US)" for `en_US`.
pub fn dictionary_name(tag: &str) -> String {
    let tag = tag.replace('-', "_");
    let (language, region) = tag.split_once('_').unwrap_or((tag.as_str(), ""));
    let name = match language {
        "en" => "English",
        "es" => "Español",
        "fr" => "Français",
        "de" => "Deutsch",
        "pt" => "Português",
        "it" => "Italiano",
        "nl" => "Nederlands",
        "pl" => "Polski",
        "ru" => "Русский",
        "uk" => "Українська",
        "tr" => "Türkçe",
        "id" => "Bahasa Indonesia",
        "vi" => "Tiếng Việt",
        "ar" => "العربية",
        "he" => "עברית",
        "fa" => "فارسی",
        "ur" => "اردو",
        "hi" => "हिन्दी",
        "mr" => "मराठी",
        "bn" => "বাংলা",
        "ta" => "தமிழ்",
        "te" => "తెలుగు",
        "ko" => "한국어",
        "el" => "Ελληνικά",
        "sv" => "Svenska",
        "da" => "Dansk",
        "nb" => "Norsk bokmål",
        "fi" => "Suomi",
        "cs" => "Čeština",
        "hu" => "Magyar",
        "ro" => "Română",
        other => other,
    };
    if region.is_empty() { name.to_owned() } else { format!("{name} ({region})") }
}

/// Whether any dictionary can be used at all (for Settings' note).
pub fn available() -> bool {
    backend::default_languages().iter().any(|tag| backend::Dictionary::open(tag).is_some())
}

/// Writing systems, to check a word only against dictionaries for its script.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Script {
    Latin,
    Greek,
    Cyrillic,
    Armenian,
    Hebrew,
    Arabic,
    Devanagari,
    Bengali,
    Gurmukhi,
    Gujarati,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
    Georgian,
    Hangul,
    Unchecked,
}

fn script_of(c: char) -> Script {
    match c as u32 {
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => Script::Latin,
        0x370..=0x3FF | 0x1F00..=0x1FFF => Script::Greek,
        0x400..=0x52F => Script::Cyrillic,
        0x530..=0x58F => Script::Armenian,
        0x590..=0x5FF | 0xFB1D..=0xFB4F => Script::Hebrew,
        0x600..=0x6FF | 0x750..=0x77F | 0x8A0..=0x8FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => Script::Arabic,
        0x900..=0x97F => Script::Devanagari,
        0x980..=0x9FF => Script::Bengali,
        0xA00..=0xA7F => Script::Gurmukhi,
        0xA80..=0xAFF => Script::Gujarati,
        0xB80..=0xBFF => Script::Tamil,
        0xC00..=0xC7F => Script::Telugu,
        0xC80..=0xCFF => Script::Kannada,
        0xD00..=0xD7F => Script::Malayalam,
        0x10A0..=0x10FF => Script::Georgian,
        0x1100..=0x11FF | 0xAC00..=0xD7AF => Script::Hangul,
        _ => Script::Unchecked,
    }
}

fn language_script(tag: &str) -> Script {
    match tag.split(['_', '-']).next().unwrap_or("") {
        "el" => Script::Greek,
        "ru" | "uk" | "be" | "bg" | "mk" | "sr" | "kk" | "ky" | "mn" | "tg" => Script::Cyrillic,
        "hy" => Script::Armenian,
        "he" | "yi" => Script::Hebrew,
        "ar" | "fa" | "ur" | "ps" | "ug" => Script::Arabic,
        "hi" | "mr" | "ne" | "sa" => Script::Devanagari,
        "bn" | "as" => Script::Bengali,
        "pa" => Script::Gurmukhi,
        "gu" => Script::Gujarati,
        "ta" => Script::Tamil,
        "te" => Script::Telugu,
        "kn" => Script::Kannada,
        "ml" => Script::Malayalam,
        "ka" => Script::Georgian,
        "ko" => Script::Hangul,
        "zh" | "ja" | "th" | "lo" | "km" | "my" => Script::Unchecked,
        _ => Script::Latin,
    }
}

mod backend;

#[cfg(all(unix, not(target_os = "macos")))]
mod native {
    //! Enchant 2, as GTK uses it, opened with dlopen so a system without it
    //! still runs (spelling then simply finds no dictionary).
    use std::cell::RefCell;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::rc::Rc;

    type Init = unsafe extern "C" fn() -> *mut c_void;
    type Request = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;
    type Exists = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
    type Check = unsafe extern "C" fn(*mut c_void, *const c_char, isize) -> c_int;
    type Suggest = unsafe extern "C" fn(*mut c_void, *const c_char, isize, *mut usize) -> *mut *mut c_char;
    type Free = unsafe extern "C" fn(*mut c_void, *mut *mut c_char);
    type Add = unsafe extern "C" fn(*mut c_void, *const c_char, isize);
    type Describe = unsafe extern "C" fn(*const c_char, *const c_char, *const c_char, *const c_char, *mut c_void);
    type List = unsafe extern "C" fn(*mut c_void, Describe, *mut c_void);

    struct Enchant {
        broker: *mut c_void,
        request: Request,
        exists: Exists,
        check: Check,
        suggest: Suggest,
        free: Free,
        add: Add,
        list: Option<List>,
    }

    fn enchant() -> Option<&'static Enchant> {
        thread_local! {
            static LIBRARY: Option<&'static Enchant> = load();
        }
        LIBRARY.with(|library| *library)
    }

    fn load() -> Option<&'static Enchant> {
        // SAFETY: dlopen/dlsym with NUL-terminated names; the symbols are
        // Enchant 2's C API with the signatures above, and the library stays
        // loaded for the process.
        unsafe {
            let handle = ["libenchant-2.so.2", "libenchant-2.so"].iter().find_map(|name| {
                let name = CString::new(*name).ok()?;
                let handle = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                (!handle.is_null()).then_some(handle)
            })?;
            let symbol = |name: &str| {
                let name = CString::new(name).ok()?;
                let found = libc::dlsym(handle, name.as_ptr());
                (!found.is_null()).then_some(found)
            };
            let init: Init = std::mem::transmute(symbol("enchant_broker_init")?);
            let broker = init();
            if broker.is_null() {
                return None;
            }
            Some(Box::leak(Box::new(Enchant {
                broker,
                request: std::mem::transmute::<*mut c_void, Request>(symbol("enchant_broker_request_dict")?),
                exists: std::mem::transmute::<*mut c_void, Exists>(symbol("enchant_broker_dict_exists")?),
                check: std::mem::transmute::<*mut c_void, Check>(symbol("enchant_dict_check")?),
                suggest: std::mem::transmute::<*mut c_void, Suggest>(symbol("enchant_dict_suggest")?),
                free: std::mem::transmute::<*mut c_void, Free>(symbol("enchant_dict_free_string_list")?),
                add: std::mem::transmute::<*mut c_void, Add>(symbol("enchant_dict_add")?),
                list: symbol("enchant_broker_list_dicts").map(|found| std::mem::transmute::<*mut c_void, List>(found)),
            })))
        }
    }

    #[derive(Clone)]
    pub struct Dictionary(Rc<*mut c_void>);

    thread_local! {
        static OPEN: RefCell<Vec<(String, Option<Dictionary>)>> = const { RefCell::new(Vec::new()) };
    }

    impl Dictionary {
        /// The dictionary for "de-DE", "de_DE" or "de": the exact tag, then
        /// the language alone, then its usual region (GTK's order).
        pub fn open(language: &str) -> Option<Self> {
            if let Some(found) = OPEN.with(|open| open.borrow().iter().find(|(tag, _)| tag == language).map(|(_, dict)| dict.clone())) {
                return found;
            }
            let library = enchant();
            let dictionary = library.and_then(|library| {
                let exact = language.replace('-', "_");
                let primary = exact.split('_').next().unwrap_or("").to_ascii_lowercase();
                let mut candidates = vec![exact.clone(), primary.clone(), format!("{primary}_{}", primary.to_ascii_uppercase())];
                if primary == "en" {
                    candidates.extend(["en_US".to_owned(), "en_GB".to_owned()]);
                }
                candidates.into_iter().find_map(|tag| {
                    let tag = CString::new(tag).ok()?;
                    // SAFETY: a live broker and a NUL-terminated tag.
                    unsafe {
                        ((library.exists)(library.broker, tag.as_ptr()) != 0)
                            .then(|| (library.request)(library.broker, tag.as_ptr()))
                            .filter(|dict| !dict.is_null())
                            .map(|dict| Dictionary(Rc::new(dict)))
                    }
                })
            });
            OPEN.with(|open| open.borrow_mut().push((language.to_owned(), dictionary.clone())));
            dictionary
        }

        pub fn check(&self, word: &str) -> bool {
            let Some(library) = enchant() else { return true };
            // SAFETY: a live dictionary; length-delimited UTF-8.
            unsafe { (library.check)(*self.0, word.as_ptr().cast(), word.len() as isize) == 0 }
        }

        pub fn suggest(&self, word: &str) -> Vec<String> {
            let Some(library) = enchant() else { return Vec::new() };
            let mut count = 0usize;
            // SAFETY: as above; the list is freed with its dictionary's call.
            unsafe {
                let list = (library.suggest)(*self.0, word.as_ptr().cast(), word.len() as isize, &mut count);
                if list.is_null() {
                    return Vec::new();
                }
                let words = (0..count.min(8)).filter_map(|index| CStr::from_ptr(*list.add(index)).to_str().ok().map(str::to_owned)).collect();
                (library.free)(*self.0, list);
                words
            }
        }

        pub fn add(&self, word: &str) {
            if let Some(library) = enchant() {
                // SAFETY: as above.
                unsafe { (library.add)(*self.0, word.as_ptr().cast(), word.len() as isize) }
            }
        }
    }

    unsafe extern "C" fn collect(tag: *const c_char, _: *const c_char, _: *const c_char, _: *const c_char, data: *mut c_void) {
        // SAFETY: Enchant passes a NUL-terminated tag and our Vec as `data`.
        unsafe {
            if let (false, Ok(tag)) = (tag.is_null(), CStr::from_ptr(tag).to_str()) {
                (*data.cast::<Vec<String>>()).push(tag.to_owned());
            }
        }
    }

    /// Installed dictionaries as plain tags (`en_US`, `de_DE`, `hi`), GTK's list.
    pub fn installed() -> Vec<String> {
        let Some(library) = enchant() else { return Vec::new() };
        let Some(list) = library.list else { return Vec::new() };
        let mut tags: Vec<String> = Vec::new();
        // SAFETY: the callback runs only during this call; `tags` outlives it.
        unsafe { list(library.broker, collect, (&mut tags as *mut Vec<String>).cast()) };
        static PLAIN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let plain = PLAIN.get_or_init(|| regex::Regex::new(r"^[a-z]{2,3}(_[A-Z]{2})?$").unwrap());
        tags.retain(|tag| plain.is_match(tag));
        tags.sort();
        tags.dedup();
        let regional: Vec<String> = tags.iter().filter(|tag| tag.contains('_')).cloned().collect();
        tags.retain(|tag| tag.contains('_') || !regional.iter().any(|other| other.starts_with(&format!("{tag}_"))));
        tags
    }

    pub const CHOSEN_KEY: &str = "spellLanguages";

    /// The desktop's language (LANG), else English, as GTK falls back.
    pub fn default_languages() -> Vec<String> {
        let saved = crate::theme::load()["spellLanguages"].as_str().map(str::to_owned).unwrap_or_default();
        let chosen: Vec<String> = saved.split(';').map(str::trim).filter(|tag| !tag.is_empty()).map(str::to_owned).collect();
        if !chosen.is_empty() {
            return chosen;
        }
        let system = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|key| std::env::var(key).ok())
            .map(|value| value.split(['.', '@']).next().unwrap_or("").to_owned())
            .find(|value| !value.is_empty() && value != "C" && value != "POSIX");
        let mut list = Vec::new();
        list.extend(system.filter(|tag| super::backend::Dictionary::open(tag).is_some()));
        if list.is_empty() {
            list.push("en_US".to_owned());
        }
        list
    }
}

#[cfg(target_os = "macos")]
mod native {
    //! The Mac's own dictionaries, through NSSpellChecker.
    use objc2::rc::Retained;
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSRange, NSString};

    #[derive(Clone)]
    pub struct Dictionary(Option<Retained<NSString>>);

    impl Dictionary {
        /// The macOS language for `language` ("en", "de_DE"), when the Mac
        /// has one; "" lets macOS tell the language itself.
        pub fn open(language: &str) -> Option<Self> {
            if language.is_empty() {
                return Some(Self(None));
            }
            let checker = NSSpellChecker::sharedSpellChecker();
            let available: Vec<String> = checker.availableLanguages().iter().map(|code| code.to_string()).collect();
            let wanted = language.replace('-', "_");
            let primary = wanted.split('_').next().unwrap_or("").to_owned();
            let found = available
                .iter()
                .find(|code| code.replace('-', "_") == wanted)
                .or_else(|| available.iter().find(|code| code.as_str() == primary))
                .or_else(|| available.iter().find(|code| code.starts_with(&format!("{primary}_"))))?;
            Some(Self(Some(NSString::from_str(found))))
        }

        pub fn check(&self, word: &str) -> bool {
            let checker = NSSpellChecker::sharedSpellChecker();
            let string = NSString::from_str(word);
            // SAFETY: a valid string, start 0, no word count wanted.
            let found = unsafe {
                checker.checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                    &string,
                    0,
                    self.0.as_deref(),
                    false,
                    0,
                    std::ptr::null_mut(),
                )
            };
            found.location == objc2_foundation::NSNotFound as usize || found.length == 0
        }

        pub fn suggest(&self, word: &str) -> Vec<String> {
            let checker = NSSpellChecker::sharedSpellChecker();
            let string = NSString::from_str(word);
            let range = NSRange::new(0, string.length());
            checker
                .guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &string, self.0.as_deref(), 0)
                .map(|list| list.iter().take(8).map(|guess| guess.to_string()).collect())
                .unwrap_or_default()
        }

        pub fn add(&self, word: &str) {
            NSSpellChecker::sharedSpellChecker().learnWord(&NSString::from_str(word));
        }
    }

    /// The languages macOS can check.
    pub fn installed() -> Vec<String> {
        NSSpellChecker::sharedSpellChecker().availableLanguages().iter().map(|code| code.to_string()).collect()
    }

    pub const CHOSEN_KEY: &str = "spelllanguage";

    /// Settings' choice, else "" so macOS tells the language itself.
    pub fn default_languages() -> Vec<String> {
        let saved = crate::theme::load()["spelllanguage"].as_str().map(str::to_owned).unwrap_or_default();
        vec![saved]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_judged_by_script() {
        assert_eq!(script_of('a'), Script::Latin);
        assert_eq!(script_of('я'), Script::Cyrillic);
        assert_eq!(script_of('漢'), Script::Unchecked);
        assert_eq!(language_script("ru_RU"), Script::Cyrillic);
        assert_eq!(language_script("hi"), Script::Devanagari);
    }
}

#[cfg(windows)]
mod native {
    pub const CHOSEN_KEY: &str = "spellLanguages";
    pub fn installed() -> Vec<String> { Vec::new() }
    pub fn default_languages() -> Vec<String> {
        let chosen = super::chosen();
        if chosen.is_empty() { vec![crate::i18n::current().to_owned()] } else { chosen }
    }
    pub enum Dictionary {}
    impl Dictionary {
        pub fn open(_: &str) -> Option<Self> { None }
        pub fn check(&self, _: &str) -> bool { match *self {} }
        pub fn suggest(&self, _: &str) -> Vec<String> { match *self {} }
        pub fn add(&self, _: &str) { match *self {} }
    }
}
