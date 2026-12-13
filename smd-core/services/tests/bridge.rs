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
