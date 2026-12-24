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
#[cfg(test)]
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

/// Notes longer than this (in bytes) are checked around the view only, as
/// GTK checks notes over 150,000 characters (`check_window`).
pub const WHOLE_NOTE_LIMIT: usize = 150_000;

/// Notes longer than this are not proofread at all (GTK, AppKit).
const PROOFREAD_LIMIT: usize = 2_000_000;

/// The byte range a check covers (GTK's `check_window`): all of a short
/// note, and all of a long one the editor hasn't laid out yet; of a long
/// one on screen, `around` (the lines in view and a screen above and
/// below) widened to whole lines.
pub fn check_window(text: &str, around: Option<Range<usize>>) -> Range<usize> {
    let Some(around) = around.filter(|_| text.len() > WHOLE_NOTE_LIMIT) else { return 0..text.len() };
    let start = text.floor_char_boundary(around.start.min(around.end).min(text.len()));
    let end = text.floor_char_boundary(around.end.max(around.start).min(text.len()));
    let start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[end..].find('\n').map_or(text.len(), |at| end + at);
    start..end
}

/// Whether the lines on screen (`shown`) reach past the part last checked,
/// so a long note scrolled far enough is checked again (GTK re-checks on
/// every scroll; this waits until the margin runs out).
pub fn needs_check(checked: &Range<usize>, shown: &Range<usize>) -> bool {
    !(checked.start <= shown.start && shown.end <= checked.end)
}

/// What the latest check was asked for: the note's revision, the settings,
/// the dictionary choice (`dictionaries_generation`) and the bytes covered.
pub type Asked = (u64, (bool, bool), u64, Range<usize>);

/// Whether that check still stands for what is on screen.
pub fn up_to_date(asked: &Asked, revision: u64, settings: (bool, bool), dictionaries: u64, shown: Option<&Range<usize>>) -> bool {
    let (was_revision, was_settings, was_dictionaries, checked) = asked;
    *was_revision == revision && *was_settings == settings && *was_dictionaries == dictionaries && shown.is_none_or(|shown| !needs_check(checked, shown))
}

/// Bumped when Settings › Language changes the dictionaries, so open notes
/// are checked again (GTK's `settings_changed`).
static DICTIONARIES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn dictionaries_generation() -> u64 {
    DICTIONARIES.load(std::sync::atomic::Ordering::Relaxed)
}

/// One finished check: the marks found in the note as it was at `revision`.
#[derive(Debug)]
pub struct Checked {
    pub revision: u64,
    pub spelling: Vec<Range<usize>>,
    pub grammar: Vec<Range<usize>>,
}

impl Checked {
    /// The marks, unless the note changed since the check started: their
    /// offsets would no longer fit it, so they are dropped and the check
    /// already scheduled for the new text paints instead.
    pub fn current(self, revision: u64) -> Option<(Vec<Range<usize>>, Vec<Range<usize>>)> {
        (self.revision == revision).then_some((self.spelling, self.grammar))
    }
}

/// Check `window` of `text` on the spell thread. The answer arrives on the
/// receiver; dropping it (a newer check replaced this one) skips the work
/// if it hasn't started.
pub fn check_in_background(text: String, window: Range<usize>, revision: u64, settings: (bool, bool)) -> futures::channel::oneshot::Receiver<Checked> {
    let (reply, answer) = futures::channel::oneshot::channel();
    send(Request::Check { text, window, revision, settings, reply });
    answer
}

/// Work for the spell thread. The dictionaries are per thread (Enchant's
/// broker, `spellbook`'s cache), so one long-lived thread owns them all:
/// one copy in memory, and words learned there are known to the checks.
enum Request {
    Check { text: String, window: Range<usize>, revision: u64, settings: (bool, bool), reply: futures::channel::oneshot::Sender<Checked> },
    Suggest { word: String, declared: Vec<String>, reply: std::sync::mpsc::Sender<Vec<String>> },
    Learn { word: String, declared: Vec<String> },
}

/// Hand `request` to the spell thread, started on first use; on this
/// thread when it can't start.
fn send(request: Request) {
    use std::sync::{mpsc, OnceLock};
    static WORKER: OnceLock<Option<mpsc::Sender<Request>>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (sender, inbox) = mpsc::channel::<Request>();
        std::thread::Builder::new()
            .name("reze-spell".into())
            .spawn(move || {
                while let Ok(request) = inbox.recv() {
                    serve(request);
                }
            })
            .ok()
            .map(|_| sender)
    });
    match worker {
        Some(sender) => {
            if let Err(std::sync::mpsc::SendError(request)) = sender.send(request) {
                serve(request);
            }
        }
        None => serve(request),
    }
}

fn serve(request: Request) {
    match request {
        Request::Check { text, window, revision, settings, reply } => {
            if reply.is_canceled() {
                return;
            }
            let (spelling, grammar) = proofread_in(&text, window, settings);
            let _ = reply.send(Checked { revision, spelling, grammar });
        }
        Request::Suggest { word, declared, reply } => {
            let _ = reply.send(suggest_with(&word, declared));
        }
        Request::Learn { word, declared } => learn_with(&word, declared),
    }
}

/// The note's `lang:` languages, else the chosen or system ones.
fn languages_or_default(declared: Vec<String>) -> Vec<String> {
    if declared.is_empty() { backend::default_languages() } else { declared }
}

/// Byte ranges of misspelled words and of grammar slips in `window` of
/// `text` (with `settings` as (spelling, grammar)). Code, maths, links and
/// front matter are found over the whole note, so a window starting inside
/// a code fence still skips it.
pub fn proofread_in(text: &str, window: Range<usize>, settings: (bool, bool)) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (spell, grammar) = settings;
    if !(spell || grammar) || text.len() > PROOFREAD_LIMIT {
        return (Vec::new(), Vec::new());
    }
    let window = text.floor_char_boundary(window.start.min(text.len()))..text.floor_char_boundary(window.end.min(text.len()));
    if window.start >= window.end {
        return (Vec::new(), Vec::new());
    }
    let languages = languages_or_default(reze_document::note_language::declared(text));
    let english = crate::proofread::is_english(&languages);
    let skip = crate::proofread::protected(text);
    let grammar = if grammar && english { grammar_in(text, &skip, window.clone()) } else { Vec::new() };
    let mut spelling = Vec::new();
    if spell {
        let dictionaries: Vec<(Script, backend::Dictionary)> =
            languages.iter().filter_map(|tag| backend::Dictionary::open(tag).map(|dictionary| (language_script(tag), dictionary))).collect();
        if !dictionaries.is_empty() {
            let mut skip_index = 0;
            for range in words_in(text, window.clone()) {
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

/// The words in `window` of `text`, as byte ranges of the whole text.
fn words_in(text: &str, window: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
    static WORD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let word = WORD.get_or_init(|| regex::Regex::new(r"[\p{L}][\p{L}\p{M}'’]*").unwrap());
    let offset = window.start;
    word.find_iter(&text[window]).map(move |found| found.start() + offset..found.end() + offset)
}

/// English grammar in `window` (the shared `proofread::grammar`, GTK's
/// rules: a repeated word, a/an by sound) as byte ranges, with `skip` the
/// whole note's protected zones. A pair never spans lines, so a window of
/// whole lines finds what the whole-note check finds there.
fn grammar_in(text: &str, skip: &[Range<usize>], window: Range<usize>) -> Vec<Range<usize>> {
    let mut skip_index = 0;
    let mut previous: Option<(&str, usize)> = None;
    let mut out = Vec::new();
    for range in words_in(text, window) {
        while skip_index < skip.len() && skip[skip_index].end <= range.start {
            skip_index += 1;
        }
        if skip.get(skip_index).is_some_and(|zone| zone.start <= range.start) {
            previous = None;
            continue;
        }
        let token = text[range.clone()].trim_end_matches(['\'', '’']);
        let token_end = range.start + token.len();
        if let Some((last, last_end)) = previous {
            let gap = &text[last_end..range.start];
            if gap.chars().all(|c| c == ' ' || c == '\t') {
                if last.eq_ignore_ascii_case(token) && token.chars().count() > 1 {
                    out.push(range.start..token_end);
                }
                if last.eq_ignore_ascii_case("a") || last.eq_ignore_ascii_case("an") {
                    // By sound: "an hour", "a useful", "a one-off".
                    let lower = token.to_ascii_lowercase();
                    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| lower.starts_with(prefix));
                    let vowel_sound = if lower.starts_with(['a', 'e', 'i', 'o', 'u']) {
                        !starts(&["one", "once", "uni", "use", "usu", "uti", "eu", "ewe", "ubiq", "uran", "uro"])
                    } else {
                        starts(&["hour", "honest", "honor", "honour", "heir"])
                    };
                    let wrong = if last.eq_ignore_ascii_case("a") { vowel_sound } else { !vowel_sound };
                    if wrong && token.chars().count() > 1 {
                        out.push(last_end - last.len()..last_end);
                    }
                }
            }
        }
        previous = Some((token, token_end));
    }
    out.sort_by_key(|range| range.start);
    out
}

/// Suggestions for `word` from the note's dictionaries (eight at most),
/// asked of the spell thread so its dictionaries serve (the menu waits
/// for a check in progress, at most half a second).
pub fn suggestions(word: &str, text: &str) -> Vec<String> {
    let (reply, answer) = std::sync::mpsc::channel();
    send(Request::Suggest { word: word.to_owned(), declared: reze_document::note_language::declared(text), reply });
    answer.recv_timeout(std::time::Duration::from_millis(500)).unwrap_or_default()
}

fn suggest_with(word: &str, declared: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in &languages_or_default(declared) {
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

/// Add `word` to the personal dictionary, on the spell thread, ahead of
/// any check asked for after it.
pub fn learn(word: &str, text: &str) {
    send(Request::Learn { word: word.to_owned(), declared: reze_document::note_language::declared(text) });
}

fn learn_with(word: &str, declared: Vec<String>) {
    if let Some(dictionary) = languages_or_default(declared).iter().find_map(|tag| backend::Dictionary::open(tag)) {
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
    DICTIONARIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
    fn a_new_dictionary_choice_checks_again() {
        let asked: Asked = (3, (true, false), 1, 0..100);
        assert!(up_to_date(&asked, 3, (true, false), 1, Some(&(10..20))));
        assert!(!up_to_date(&asked, 3, (true, false), 2, Some(&(10..20))));
        assert!(!up_to_date(&asked, 4, (true, false), 1, None));
        assert!(!up_to_date(&asked, 3, (true, false), 1, Some(&(90..120))));
    }

    #[test]
    fn words_are_judged_by_script() {
        assert_eq!(script_of('a'), Script::Latin);
        assert_eq!(script_of('я'), Script::Cyrillic);
        assert_eq!(script_of('漢'), Script::Unchecked);
        assert_eq!(language_script("ru_RU"), Script::Cyrillic);
        assert_eq!(language_script("hi"), Script::Devanagari);
    }

    fn long_note(lines: usize) -> String {
        (0..lines).map(|n| format!("Line {n} has the the words.\n")).collect()
    }

    #[test]
    fn short_notes_are_checked_whole_and_long_ones_by_lines_around_the_view() {
        let short = "One line.\nTwo lines.";
        assert_eq!(check_window(short, Some(3..5)), 0..short.len());
        let long = long_note(8_000);
        assert!(long.len() > WHOLE_NOTE_LIMIT);
        // Not laid out yet: all of it.
        assert_eq!(check_window(&long, None), 0..long.len());
        let window = check_window(&long, Some(100_003..120_005));
        assert!(window.start <= 100_003 && window.end >= 120_005);
        assert!(window.start == 0 || long.as_bytes()[window.start - 1] == b'\n');
        assert!(window.end == long.len() || long.as_bytes()[window.end] == b'\n');
        // Backwards or past the end: still whole lines inside the note.
        let reversed = check_window(&long, Some(120_005..100_003));
        assert_eq!(reversed, window);
        assert_eq!(check_window(&long, Some(long.len() - 2..long.len() + 50)).end, long.len());
    }

    #[test]
    fn windows_end_on_char_boundaries() {
        let long: String = (0..30_000).map(|_| "é ü ✓\n").collect();
        assert!(long.len() > WHOLE_NOTE_LIMIT);
        let window = check_window(&long, Some(100_001..150_001));
        assert!(long.is_char_boundary(window.start) && long.is_char_boundary(window.end));
    }

    #[test]
    fn scrolling_past_the_margin_checks_again() {
        assert!(!needs_check(&(100..900), &(300..600)));
        assert!(!needs_check(&(100..900), &(100..900)));
        assert!(needs_check(&(100..900), &(50..600)));
        assert!(needs_check(&(100..900), &(300..901)));
    }

    #[test]
    fn results_for_an_older_revision_are_dropped() {
        let checked = || Checked { revision: 7, spelling: vec![0..3], grammar: vec![4..6] };
        assert!(checked().current(8).is_none());
        assert_eq!(checked().current(7), Some((vec![0..3], vec![4..6])));
    }

    #[test]
    fn grammar_in_a_window_matches_the_whole_note_check() {
        let note = "---\nlang: en\n---\nThe the cat ate a apple.\n```\nan code the the\n```\nIt took a hour, an useful one. naïve naïve\n";
        let skip = crate::proofread::protected(note);
        let whole = grammar_in(note, &skip, 0..note.len());
        assert_eq!(whole, utf16_to_bytes(note, crate::proofread::grammar(note)));
        assert_eq!(whole.iter().map(|range| &note[range.clone()]).collect::<Vec<_>>(), ["the", "a", "a", "an", "naïve"]);
        // A window starting inside the code fence still skips the code.
        let inside = note.find("an code").unwrap();
        let tail = grammar_in(note, &skip, inside..note.len());
        assert_eq!(tail.iter().map(|range| &note[range.clone()]).collect::<Vec<_>>(), ["a", "an", "naïve"]);
        assert!(tail.iter().all(|range| range.start >= inside));
    }

    #[test]
    fn proofreading_covers_only_its_window() {
        let note = "---\nlang: en\n---\nthe the one\nthe the two\n";
        let second = note.find("the the two").unwrap();
        let (spelling, grammar) = proofread_in(note, second..note.len(), (false, true));
        assert!(spelling.is_empty());
        assert_eq!(grammar, vec![second + 4..second + 7]);
        assert_eq!(proofread_in(note, 0..note.len(), (false, false)), (Vec::new(), Vec::new()));
        // A window past the end or inside a character is clamped, not a panic.
        let accented = "---\nlang: en\n---\né é";
        assert!(proofread_in(accented, 17..99, (false, true)).1.is_empty());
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
