//! The shared document logic for the Android app (`SharedCore.kt`): links,
//! search, headings, find, colours, grammar and counts. Offsets are UTF-16
//! and lists of paths or titles are joined with NUL, which no name holds.

use anyhow::Result;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jdouble, jdoubleArray, jint, jintArray, jlong, jstring};
use jni::JNIEnv;
use reze_document::{find, note_language, note_links, note_search, outline, proofread, relink, seed_color};
use serde_json::json;

use crate::{jni_guard, jni_string};

/// A Java string as text. A half of a surrogate pair becomes one U+FFFD, so
/// offsets always fit the string they came from.
fn text(env: &JNIEnv, value: &JString) -> Result<String> {
    if value.is_null() {
        anyhow::bail!("No text");
    }
    let raw = env.get_raw();
    // SAFETY: `value` is a live, non-null String of this call and the buffer
    // is as long as the region asked for.
    unsafe {
        let table = **raw;
        let (Some(length), Some(region)) = (table.GetStringLength, table.GetStringRegion) else { anyhow::bail!("No string access") };
        let length = length(raw, value.as_raw());
        let mut units = vec![0u16; length.max(0) as usize];
        region(raw, value.as_raw(), 0, length, units.as_mut_ptr());
        Ok(String::from_utf16_lossy(&units))
    }
}

fn list(joined: &str) -> impl Iterator<Item = &str> {
    joined.split('\0').filter(|item| !item.is_empty())
}

fn ints(env: &JNIEnv, values: &[jint]) -> jintArray {
    env.new_int_array(values.len() as i32)
        .and_then(|array| env.set_int_array_region(&array, 0, values).map(|_| array))
        .map_or(std::ptr::null_mut(), |array| array.into_raw())
}

/// Byte offsets of one text, asked for in order, as UTF-16 ones.
struct Units<'a> {
    text: &'a str,
    byte: usize,
    unit: usize,
}

impl<'a> Units<'a> {
    fn new(text: &'a str) -> Self {
        Units { text, byte: 0, unit: 0 }
    }
    fn at(&mut self, byte: usize) -> usize {
        if byte < self.byte {
            (self.byte, self.unit) = (0, 0);
        }
        self.unit += self.text[self.byte..byte].chars().map(char::len_utf16).sum::<usize>();
        self.byte = byte;
        self.unit
    }
}

fn search_json(markdown: &str, query: &str, case: bool, drawings: bool, limit: usize) -> String {
    let (found, more) = note_search::Query::new(query, case, drawings).matches(markdown, limit);
    let matches: Vec<_> = found
        .iter()
        .map(|hit| {
            let (snippet, at) = note_search::snippet(markdown, hit);
            json!([hit.line, hit.column, hit.units.start, hit.units.end, snippet, at.start, at.end])
        })
        .collect();
    json!({ "more": more, "matches": matches }).to_string()
}

fn headings_json(markdown: &str, limit: usize) -> String {
    let mut units = Units::new(markdown);
    let headings: Vec<_> = outline::headings(markdown, limit)
        .into_iter()
        .map(|heading| json!([heading.title, heading.level, units.at(heading.offset)]))
        .collect();
    json!(headings).to_string()
}

fn grammar_json(note: &str, device: &str) -> String {
    let mut languages = note_language::declared(note);
    if languages.is_empty() {
        languages.push(device.to_owned());
    }
    if !note_language::includes_english(&languages) {
        return "[]".into();
    }
    let mut units = Units::new(note);
    let slips: Vec<_> =
        proofread::slips(note).into_iter().map(|slip| json!([units.at(slip.range.start), units.at(slip.range.end), slip.fix])).collect();
    json!(slips).to_string()
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_search(
    env: JNIEnv, _class: JClass, markdown: JString, query: JString, case: jboolean, drawings: jboolean, limit: jint,
) -> jstring {
    let found = jni_guard("null".into(), || {
        Ok(search_json(&text(&env, &markdown)?, &text(&env, &query)?, case != 0, drawings != 0, limit.max(0) as usize))
    });
    jni_string(env, &found)
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_headings(env: JNIEnv, _class: JClass, markdown: JString, limit: jint) -> jstring {
    let found = jni_guard("[]".into(), || Ok(headings_json(&text(&env, &markdown)?, limit.max(0) as usize)));
    jni_string(env, &found)
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_anchorOffset(env: JNIEnv, _class: JClass, markdown: JString, fragment: JString) -> jint {
    jni_guard(-1, || {
        let markdown = text(&env, &markdown)?;
        Ok(outline::anchor_offset(&markdown, &text(&env, &fragment)?).map_or(-1, |at| Units::new(&markdown).at(at) as jint))
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_headingNamed(env: JNIEnv, _class: JClass, titles: JString, fragment: JString) -> jint {
    jni_guard(-1, || {
        let titles = text(&env, &titles)?;
        Ok(outline::heading_named(titles.split('\0'), &text(&env, &fragment)?).map_or(-1, |at| at as jint))
    })
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_pastedPattern(env: JNIEnv, _class: JClass, term: JString) -> jstring {
    match jni_guard(None, || Ok(find::pasted(&text(&env, &term)?))) {
        Some(pattern) => jni_string(env, &pattern),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_grammar(env: JNIEnv, _class: JClass, note: JString, device: JString) -> jstring {
    let slips = jni_guard("[]".into(), || Ok(grammar_json(&text(&env, &note)?, &text(&env, &device)?)));
    jni_string(env, &slips)
}

/// `[words, characters]`.
#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_counts(env: JNIEnv, _class: JClass, note: JString) -> jintArray {
    let (words, characters) = jni_guard((0, 0), || Ok(outline::counts(&text(&env, &note)?)));
    ints(&env, &[words as jint, characters as jint])
}

/// Which of `paths` each of the `wanted` ones is, those found and in order.
#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_notesAt(env: JNIEnv, _class: JClass, paths: JString, wanted: JString) -> jintArray {
    let found = jni_guard(Vec::new(), || {
        let paths = text(&env, &paths)?;
        let index = note_links::Index::new(list(&paths));
        let mut found = Vec::new();
        for path in list(&text(&env, &wanted)?) {
            if let Some(at) = index.at(path, true).map(|at| index.place(at) as jint).filter(|at| !found.contains(at)) {
                found.push(at);
            }
        }
        Ok(found)
    });
    ints(&env, &found)
}

/// Which of `paths` a `[[query]]` in `folder` (null: nowhere) may mean, best first.
#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_notesNamed(
    env: JNIEnv, _class: JClass, paths: JString, query: JString, folder: JString,
) -> jintArray {
    let found = jni_guard(Vec::new(), || {
        let paths = text(&env, &paths)?;
        let index = note_links::Index::new(list(&paths));
        let folder = if folder.is_null() { None } else { Some(text(&env, &folder)?) };
        Ok(index.named(&text(&env, &query)?, folder.as_deref()).into_iter().map(|at| index.place(at) as jint).collect())
    });
    ints(&env, &found)
}

/// A move's links over many notes: the files before it, and the paths moved.
/// `relink` reads it, from any thread, until `relinkerFree`.
struct Moving {
    // Borrows the strings below, so it is declared, and dropped, first.
    relinker: relink::Relinker<'static>,
    _paths: Box<str>,
    _from: Box<str>,
    _to: Box<str>,
}

impl Moving {
    fn new(paths: String, from: String, to: String) -> Self {
        let (paths, from, to) = (paths.into_boxed_str(), from.into_boxed_str(), to.into_boxed_str());
        // SAFETY: the boxed text never moves or changes, and outlives the
        // relinker, which is dropped before it.
        let lasting = |text: &str| unsafe { &*(text as *const str) };
        let relinker = relink::Relinker::new(relink::Moved { from: lasting(&from), to: lasting(&to) }, list(lasting(&paths)));
        Moving { relinker, _paths: paths, _from: from, _to: to }
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_relinker(env: JNIEnv, _class: JClass, paths: JString, from: JString, to: JString) -> jlong {
    jni_guard(0, || {
        let moving = Moving::new(text(&env, &paths)?, text(&env, &from)?, text(&env, &to)?);
        Ok(Box::into_raw(Box::new(moving)) as jlong)
    })
}

/// The note that was at `note` with its links following the move, or null
/// when none changes.
#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_relink(env: JNIEnv, _class: JClass, relinker: jlong, source: JString, note: JString) -> jstring {
    // SAFETY: `SharedCore.kt` passes only what `relinker` returned and has
    // not freed.
    let Some(moving) = (unsafe { (relinker as *const Moving).as_ref() }) else { return std::ptr::null_mut() };
    match jni_guard(None, || Ok(moving.relinker.relink(&text(&env, &source)?, &text(&env, &note)?))) {
        Some(source) => jni_string(env, &source),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_relinkerFree(_env: JNIEnv, _class: JClass, relinker: jlong) {
    if relinker != 0 {
        // SAFETY: as above; the caller frees it once.
        drop(unsafe { Box::from_raw(relinker as *mut Moving) });
    }
}

/// `[hue, chroma, tone]` of a colour.
#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_hct(env: JNIEnv, _class: JClass, argb: jint) -> jdoubleArray {
    let hct = jni_guard([0.0; 3], || {
        let hct = seed_color::Hct::of(argb as u32 & 0xff_ffff);
        Ok([hct.hue, hct.chroma, hct.tone])
    });
    env.new_double_array(3)
        .and_then(|array| env.set_double_array_region(&array, 0, &hct).map(|_| array))
        .map_or(std::ptr::null_mut(), |array| array.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_solve(_env: JNIEnv, _class: JClass, hue: jdouble, chroma: jdouble, tone: jdouble) -> jint {
    opaque(jni_guard(0, || Ok(seed_color::solve(hue, chroma, tone))))
}

/// Every Material role of a seed's scheme, in `seed_color`'s order.
#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_seedRoles(
    env: JNIEnv, _class: JClass, hue: jdouble, chroma: jdouble, tone: jdouble, dark: jboolean,
) -> jintArray {
    let roles = jni_guard(Vec::new(), || Ok(seed_color::roles(seed_color::Hct { hue, chroma, tone }, dark != 0)));
    ints(&env, &roles.into_iter().map(opaque).collect::<Vec<_>>())
}

#[no_mangle]
pub extern "system" fn Java_dev_agichaos_reze_SharedCore_seedPrimaryTone(_env: JNIEnv, _class: JClass, tone: jdouble, dark: jboolean) -> jdouble {
    jni_guard(tone, || Ok(seed_color::primary_tone(tone, dark != 0)))
}

fn opaque(rgb: u32) -> jint {
    (rgb | 0xff00_0000) as jint
}
