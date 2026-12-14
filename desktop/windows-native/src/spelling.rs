//! Windows' own spell checker (ISpellChecker) for the editor's menu, as
//! GTK's: suggestions for the word under the pointer, adding it to the
//! user's dictionary or ignoring it. The red underlines come from RichEdit,
//! which checks with the same dictionaries in each run's language.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};

thread_local! {
    static CHECKERS: RefCell<HashMap<String, Option<ISpellChecker>>> = RefCell::new(HashMap::new());
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The checker for a note's language (`de`, `en_GB`), else its base
/// language.
fn checker(tag: &str) -> Option<ISpellChecker> {
    let tag = tag.replace('_', "-");
    CHECKERS.with(|checkers| {
        checkers
            .borrow_mut()
            .entry(tag.clone())
            .or_insert_with(|| unsafe {
                let factory: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
                let base = tag.split('-').next().unwrap_or("").to_owned();
                // A note in a language with no dictionary here goes unchecked
                // (as GTK); only the user's own locale falls back to English.
                let mut candidates = vec![tag.clone(), base];
                if tag == crate::i18n::user_locale() {
                    candidates.push("en-US".into());
                }
                candidates.into_iter().find_map(|candidate| {
                    let name = wide(&candidate);
                    factory
                        .IsSupported(PCWSTR(name.as_ptr()))
                        .is_ok_and(|supported| supported.as_bool())
                        .then(|| factory.CreateSpellChecker(PCWSTR(name.as_ptr())).ok())
                        .flatten()
                })
            })
            .clone()
    })
}

/// Whether `word` is misspelled in `tag`.
pub fn misspelled(tag: &str, word: &str) -> bool {
    let Some(checker) = checker(tag) else { return false };
    let text = wide(word);
    unsafe {
        let Ok(errors) = checker.Check(PCWSTR(text.as_ptr())) else { return false };
        let mut error = None;
        errors.Next(&mut error).is_ok() && error.is_some()
    }
}

/// Up to five replacements for `word`.
pub fn suggestions(tag: &str, word: &str) -> Vec<String> {
    let Some(checker) = checker(tag) else { return Vec::new() };
    let text = wide(word);
    let mut found = Vec::new();
    unsafe {
        let Ok(list) = checker.Suggest(PCWSTR(text.as_ptr())) else { return found };
        while found.len() < 5 {
            let mut item = [PWSTR::null()];
            let mut fetched = 0u32;
            if list.Next(&mut item, Some(&mut fetched)).is_err() || fetched == 0 || item[0].is_null() {
                break;
            }
            if let Ok(suggestion) = item[0].to_string() {
                if suggestion != word {
                    found.push(suggestion);
                }
            }
            CoTaskMemFree(Some(item[0].0 as *const _));
        }
    }
    found
}

/// Adds `word` to the user's dictionary (all apps' Windows dictionary).
pub fn add(tag: &str, word: &str) {
    if let Some(checker) = checker(tag) {
        let text = wide(word);
        unsafe { drop(checker.Add(PCWSTR(text.as_ptr()))) };
    }
}

/// Ignores `word` for the rest of this session.
pub fn ignore(tag: &str, word: &str) {
    if let Some(checker) = checker(tag) {
        let text = wide(word);
        unsafe { drop(checker.Ignore(PCWSTR(text.as_ptr()))) };
    }
}

/// The misspelled words of `text` in `tag`, as UTF-16 ranges of `text`.
pub fn errors(tag: &str, text: &str) -> Vec<std::ops::Range<usize>> {
    let Some(checker) = checker(tag) else { return Vec::new() };
    let wide = wide(text);
    let mut found = Vec::new();
    unsafe {
        let Ok(errors) = checker.Check(PCWSTR(wide.as_ptr())) else { return found };
        loop {
            let mut error = None;
            if errors.Next(&mut error).is_err() {
                break;
            }
            let Some(error) = error else { break };
            if let (Ok(start), Ok(length)) = (error.StartIndex(), error.Length()) {
                found.push(start as usize..(start + length) as usize);
            }
            if found.len() > 2000 {
                break;
            }
        }
    }
    found
}
