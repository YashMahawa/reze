use reze_services::agent_bridge::{self, Note, Tab};
use serde_json::{json, Value};
struct Editor;
impl Tab for Editor {
    fn id(&self) -> &str {
        "tab"
    }
    fn window(&self) -> &str {
        "window"
    }
    fn note(&self) -> Note {
        Note {
            title: "draft".into(),
            path: None,
            source: "a📝".into(),
            format: "markdown",
            dirty: false,
            mode: "source",
            active: true,
        }
    }
    fn replace(&self, source: &str, next: &str) -> Result<bool, String> {
        assert_eq!((source, next), ("a📝", "new"));
        Ok(true)
    }
    fn context(&self, _: &Note, _: usize) -> Value {
        unreachable!()
    }
    fn capture(&self, _: u32, _: bool) -> Result<agent_bridge::Capture, String> {
        unreachable!()
    }
    fn activate(&self) {
        unreachable!()
    }
    fn save(&self) -> bool {
        unreachable!()
    }
}

#[test]
fn edits_require_the_current_revision_and_window() {
    let dispatch = |payload| agent_bridge::dispatch(&payload, vec![Editor]);
    let list = dispatch(json!({"action":"list_tabs"})).unwrap();
    assert_eq!(list["tabs"][0]["sourceLength"], 2);
    let mut edit = json!({"action":"set_source","tabId":"tab","windowId":"other","source":"new"});
    assert!(dispatch(edit.clone())
        .unwrap_err()
        .contains("no longer open"));
    edit["windowId"] = "window".into();
    assert!(dispatch(edit.clone())
        .unwrap_err()
        .contains("Revision conflict"));
    edit["expectedRevision"] = list["tabs"][0]["revision"].clone();
    let updated = dispatch(edit).unwrap();
    assert_eq!(updated["revision"], agent_bridge::revision("new"));
    assert_eq!(updated["isDirty"], true);
}

/// A tab with a file, saved as copies.
struct Saved(std::path::PathBuf);
impl Tab for Saved {
    fn id(&self) -> &str {
        "tab"
    }
    fn window(&self) -> &str {
        "window"
    }
    fn note(&self) -> Note {
        Note {
            title: "plan".into(),
            path: Some(self.0.clone()),
            source: "# Plan\n".into(),
            format: "markdown",
            dirty: false,
            mode: "source",
            active: true,
        }
    }
    fn replace(&self, _: &str, _: &str) -> Result<bool, String> {
        unreachable!()
    }
    fn context(&self, _: &Note, _: usize) -> Value {
        unreachable!()
    }
    fn capture(&self, _: u32, _: bool) -> Result<agent_bridge::Capture, String> {
        unreachable!()
    }
    fn activate(&self) {
        unreachable!()
    }
    fn save(&self) -> bool {
        true
    }
    fn save_as(&self, path: &std::path::Path) -> Result<String, String> {
        std::fs::write(path, "# Plan\n").map_err(|e| e.to_string())?;
        Ok("# Plan\n".into())
    }
}

#[test]
fn save_as_makes_a_new_file_and_never_overwrites() {
    let folder = tempfile::tempdir().unwrap();
    let note = folder.path().join("plan.md");
    std::fs::write(&note, "# Plan\n").unwrap();
    std::fs::write(folder.path().join("copy.md"), "keep").unwrap();
    let save = |extra: Value| {
        let mut payload = json!({"action": "save_document", "tabId": "tab",
            "expectedRevision": agent_bridge::revision("# Plan\n")});
        payload.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        agent_bridge::dispatch(&payload, vec![Saved(note.clone())])
    };
    let new = |extra: Value| {
        let result = save(extra).unwrap();
        assert_eq!(result["pathChanged"], true, "{result}");
        std::path::PathBuf::from(result["newPath"].as_str().unwrap())
    };
    let name = |path: std::path::PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(name(new(json!({"saveAs": true, "filename": "copy.md", "format": "md"}))), "copy-2.md");
    assert_eq!(std::fs::read(folder.path().join("copy.md")).unwrap(), b"keep");
    assert_eq!(name(new(json!({"saveAs": true}))), "plan-2.md");
    assert_eq!(name(new(json!({"filename": "other"}))), "other.md");
    assert_eq!(name(new(json!({"format": "reze"}))), "plan.reze");
    assert!(save(json!({"filename": "plan.md"})).unwrap().get("pathChanged").is_none());
    for bad in ["../up.md", ".hidden.md", "run.sh"] {
        assert!(save(json!({"filename": bad})).is_err(), "{bad}");
    }
    assert!(save(json!({"filename": "x.reze", "format": "md"})).is_err());
}
