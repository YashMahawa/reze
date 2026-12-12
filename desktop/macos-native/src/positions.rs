//! GTK's "Continue from the last reading position": where each note was
//! scrolled to, by path, kept beside the settings (the last 200 notes).

use std::cell::{Cell, RefCell};
use std::path::Path;

use serde_json::{Map, Value};

const FILE: &str = "positions.json";
const KEEP: usize = 200;

thread_local! {
    static ON: Cell<Option<bool>> = const { Cell::new(None) };
    static ALL: RefCell<Option<Map<String, Value>>> = const { RefCell::new(None) };
}

pub fn on() -> bool {
    ON.with(|cell| {
        cell.get().unwrap_or_else(|| {
            let on = crate::theme::load()["restore_position"].as_bool().unwrap_or(true);
            cell.set(Some(on));
            on
        })
    })
}

pub fn set(on: bool) {
    let _ = crate::theme::save("restore_position", Value::Bool(on));
    ON.with(|cell| cell.set(Some(on)));
}

fn with_all<T>(work: impl FnOnce(&mut Map<String, Value>) -> T) -> T {
    ALL.with(|all| {
        let mut all = all.borrow_mut();
        let map = all.get_or_insert_with(|| {
            crate::theme::config_dir()
                .and_then(|dir| std::fs::read_to_string(dir.join(FILE)).ok())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default()
        });
        work(map)
    })
}

/// How far down `path` was last read, in points.
pub fn get(path: &Path) -> Option<f64> {
    if !on() {
        return None;
    }
    with_all(|all| all.get(&path.to_string_lossy().to_string()).and_then(Value::as_f64)).filter(|y| *y > 0.0)
}

/// `path` is shown scrolled to `y`.
pub fn record(path: &Path, y: f64) {
    if !on() {
        return;
    }
    let key = path.to_string_lossy().to_string();
    let changed = with_all(|all| {
        let y = y.max(0.0).round();
        if all.get(&key).and_then(Value::as_f64) == Some(y) {
            return false;
        }
        all.insert(key, Value::from(y));
        while all.len() > KEEP {
            let Some(first) = all.keys().next().cloned() else { break };
            all.remove(&first);
        }
        true
    });
    if changed {
        if let Some(dir) = crate::theme::config_dir() {
            let text = with_all(|all| serde_json::to_string(all).unwrap_or_default());
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join(FILE), text);
        }
    }
}
