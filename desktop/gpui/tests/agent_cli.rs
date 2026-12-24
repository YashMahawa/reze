//! `reze agent …` through the built program, in folders of its own: the
//! person's notes, agent settings and installs are never touched.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Home {
    folder: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("notes")).unwrap();
        Self { folder }
    }
    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_reze"));
        let home = self.folder.path();
        command.env("HOME", home).env("USERPROFILE", home)
            .env("XDG_DATA_HOME", home.join("data")).env("XDG_CONFIG_HOME", home.join("config"))
            .env("APPDATA", home.join("roaming")).env("LOCALAPPDATA", home.join("local"))
            .env("REZE_CONFIG_DIR", home.join("reze-config"));
        for key in ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "GEMINI_CLI_HOME", "CURSOR_HOME", "APPIMAGE", "SUPERMD_MCP_TOKEN", "REZE_MCP_TOKEN"] {
            command.env_remove(key);
        }
        command
    }
    /// The exit code and the printed JSON.
    fn run(&self, words: &[&str]) -> (i32, Value) {
        let output = self.command().args(words).output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let value = serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("{words:?}: {error}: {text}{}", String::from_utf8_lossy(&output.stderr)));
        (output.status.code().unwrap(), value)
    }
    /// A command on the notes folder.
    fn agent(&self, words: &[&str]) -> (i32, Value) {
        let root = self.path("notes");
        let mut all = vec!["agent", "--root", root.to_str().unwrap()];
        all.extend(words);
        self.run(&all)
    }
    fn ok(&self, words: &[&str]) -> Value {
        let (code, mut value) = self.agent(words);
        assert_eq!((code, &value["ok"]), (0, &json!(true)), "{words:?}: {value}");
        value["result"].take()
    }
    fn refused(&self, words: &[&str], kind: &str) {
        let (code, value) = self.agent(words);
        assert_eq!((code, &value["ok"], &value["error"]["type"]), (2, &json!(false), &json!(kind)), "{words:?}: {value}");
    }
}

const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0,
    0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1,
    0xff, 0x89, 0x99, 0x3d, 0x1d, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn notes_are_read_and_patched_by_revision() {
    let home = Home::new();
    let text = "---\ntitle: Waves\n---\n# Waves\n\nLight é is a wave.\n\n## Speed\n\nSee [[Other]].\n";
    let created = home.ok(&["create", "a.md", "--content", text]);
    assert_eq!(created["characters"], text.chars().count());
    home.refused(&["create", "a.md", "--content", "again"], "FileExists");

    let seen = home.ok(&["inspect", "a.md"]);
    assert_eq!(seen["heading_count"], 2);
    assert_eq!(seen["properties"]["title"], "Waves");
    let revision = seen["revision"].as_str().unwrap().to_owned();
    let page = home.ok(&["read", "a.md", "--heading", "speed"]);
    assert!(page["text"].as_str().unwrap().starts_with("## Speed"), "{page}");
    assert_eq!(home.ok(&["read", "a.md", "--limit", "3", "--offset", "4"])["returned_chars"], 3);
    let found = home.ok(&["search", "a.md", "wave", "--whole-word"]);
    assert_eq!((found["totalMatches"].clone(), found["matches"][0]["line"].clone()), (json!(1), json!(6)));
    home.refused(&["search", "a.md", "(a+)+", "--regex"], "AgentDocumentError");

    let edit = json!([{"type": "replace", "old": "is a wave", "new": "behaves as a wave"},
        {"type": "lines", "start_line": 4, "end_line": 4, "text": "# Light waves"}]).to_string();
    let patched = home.ok(&["patch", "a.md", "--revision", &revision, "--operations-json", &edit]);
    assert_eq!(patched["applied"], 2);
    let now = std::fs::read_to_string(home.path("notes/a.md")).unwrap();
    assert!(now.contains("# Light waves\n\nLight é behaves as a wave."), "{now}");
    home.refused(&["patch", "a.md", "--revision", &revision, "--operations-json", &edit], "RevisionConflict");
    home.refused(&["patch", "a.md", "--revision", "abc", "--operations-json", &edit], "AgentDocumentError");
}

#[test]
fn nothing_outside_the_roots_is_reached() {
    let home = Home::new();
    std::fs::write(home.path("secret.md"), "secret").unwrap();
    std::fs::write(home.path("notes/.hidden.md"), "secret").unwrap();
    std::fs::write(home.path("notes/run.sh"), "echo").unwrap();
    for path in ["../secret.md", home.path("secret.md").to_str().unwrap(), ".hidden.md", "nothing/a.md"] {
        home.refused(&["read", path], "AgentDocumentError");
    }
    home.refused(&["create", "../new.md", "--content", "x"], "AgentDocumentError");
    home.refused(&["create", "new.sh", "--content", "x"], "AgentDocumentError");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(home.path("secret.md"), home.path("notes/link.md")).unwrap();
        std::os::unix::fs::symlink(home.folder.path(), home.path("notes/up")).unwrap();
        home.refused(&["read", "link.md"], "AgentDocumentError");
        home.refused(&["read", "up/secret.md"], "AgentDocumentError");
    }
    let (code, value) = home.run(&["agent", "inspect", "a.md"]);
    assert_eq!((code, &value["error"]["type"]), (2, &json!("UsageError")));
    home.refused(&["inspect", "a.md", "--bogus"], "UsageError");
}

#[test]
fn pictures_and_exports() {
    let home = Home::new();
    std::fs::write(home.path("notes/dot.png"), PNG).unwrap();
    home.ok(&["create", "a.reze", "--content", "# Picture\n\nText.\n"]);
    let revision = home.ok(&["inspect", "a.reze"])["revision"].as_str().unwrap().to_owned();
    let attached = home.ok(&["attach", "a.reze", "dot.png", "--revision", &revision]);
    assert_eq!(attached["link"], "assets/dot.png");
    let revision = attached["revision"].as_str().unwrap().to_owned();
    assert_eq!(home.ok(&["assets", "a.reze"])["total"], 1);
    let edit = json!([{"type": "replace", "old": "Text.", "new": attached["markdown"]}]).to_string();
    let revision = home.ok(&["patch", "a.reze", "--revision", &revision, "--operations-json", &edit])["revision"].as_str().unwrap().to_owned();
    home.ok(&["extract", "a.reze", "assets/dot.png", "out.png", "--revision", &revision]);
    assert_eq!(std::fs::read(home.path("notes/out.png")).unwrap(), PNG);
    home.refused(&["extract", "a.reze", "assets/dot.png", "out.png", "--revision", &revision], "FileExists");
    let same = home.ok(&["replace-asset", "a.reze", "assets/dot.png", "dot.png", "--revision", &revision]);
    assert_eq!(same["changed"], false);

    let pdf = home.ok(&["export", "a.reze", "pdf", "a.pdf", "--options-json", r#"{"pageSize":"a5"}"#]);
    assert_eq!(pdf["options"]["pageSize"], "a5");
    assert!(std::fs::read(home.path("notes/a.pdf")).unwrap().starts_with(b"%PDF-"));
    home.refused(&["export", "a.reze", "pdf", "a.pdf"], "FileExists");
    // Disk exports name their output as the other disk tools do: in the root.
    assert_eq!(pdf["path"], "a.pdf");
    assert_eq!(home.ok(&["export", "a.reze", "md", "a.md"])["path"], "a.md");
    home.refused(&["export", "a.reze", "pdf", "b.pdf", "--options-json", r#"{"margin":1}"#], "AgentDocumentError");
    home.refused(&["export", "a.reze", "pdf", "../b.pdf"], "AgentDocumentError");
    assert_eq!(home.ok(&["export", "a.reze", "obsidian", "a.zip"])["assets"], 1);
    home.ok(&["create", "plain.md", "--content", "![dot](dot.png)\n"]);
    assert_eq!(home.ok(&["export", "plain.md", "reze", "plain.reze"])["assets"], 1);
    home.ok(&["create", "far.md", "--content", "![x](../secret.png)\n![y](https://example.com/y.png)\n"]);
    std::fs::write(home.path("secret.png"), PNG).unwrap();
    home.refused(&["export", "far.md", "pdf", "far.pdf"], "AgentDocumentError");
}

#[test]
fn call_runs_the_mcp_tools() {
    let home = Home::new();
    home.ok(&["create", "a.md", "--content", "# A\n\n[[B]]\n"]);
    home.ok(&["create", "B.md", "--content", "b\n"]);
    let links = home.ok(&["call", "document_action", "--arguments-json", r#"{"action":"links","path":"a.md"}"#]);
    assert_eq!(links["structured_content"]["links"][0]["resolved"], "B.md", "{links}");
    let (code, value) = home.agent(&["call", "document_read", "--arguments-json", r#"{"path":"../x.md"}"#]);
    assert_eq!((code, &value["ok"], &value["result"]["is_error"]), (2, &json!(false), &json!(true)), "{value}");
}

/// A stand-in for the app's live bridge, sharing one tab of a note.
fn bridge(sessions: &Path, note: &Path) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let token = "t".repeat(48);
    let record = sessions.join("0123456789abcdef0123456789abcdef.json");
    std::fs::create_dir_all(sessions).unwrap();
    std::fs::write(&record, json!({"version":1,"sessionId":"s1","protocol":"source-v1","host":"127.0.0.1","port":port,"token":token}).to_string()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(sessions, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::set_permissions(&record, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let note = note.display().to_string();
    std::thread::spawn(move || {
        let mut source = "# Live\n\nDraft.\n".to_owned();
        for mut stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut length, mut line) = (0, String::new());
            while reader.read_line(&mut line).unwrap() > 0 && line != "\r\n" {
                if let Some(value) = line.strip_prefix("Content-Length: ") {
                    length = value.trim().parse().unwrap();
                }
                line.clear();
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let request: Value = serde_json::from_slice(&body).unwrap();
            let revision = |text: &str| format!("{:064x}", text.len());
            let result = match request["action"].as_str().unwrap() {
                "list_tabs" => json!({"tabs":[{"id":"7","windowId":"w","title":"Live","path":note,"format":"smd","active":true,"revision":revision(&source)}]}),
                "get_source" => json!({"tabId":"7","source":source,"revision":revision(&source),"isDirty":false}),
                "set_source" => {
                    source = request["source"].as_str().unwrap().to_owned();
                    json!({"tabId":"7","revision":revision(&source),"isDirty":true})
                }
                _ => Value::Null,
            };
            let reply = if result.is_null() {
                json!({"error":"This operation is not available in this edition yet"})
            } else {
                json!({"result":result})
            }.to_string();
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
        }
    });
}

#[test]
fn live_tabs_over_the_bridge() {
    let home = Home::new();
    let sessions = home.path("sessions");
    bridge(&sessions, &home.path("notes/live.md"));
    let live = |words: &[&str]| {
        let mut all = vec!["agent", "live", "--sessions-dir", sessions.to_str().unwrap()];
        all.extend(words);
        home.run(&all)
    };
    let (_, listed) = live(&["list"]);
    let tab = listed["result"]["tabs"][0]["id"].as_str().unwrap_or_else(|| panic!("{listed}")).to_owned();
    assert_eq!((tab.as_str(), &listed["result"]["tabs"][0]["format"]), ("s1:w:7", &json!("reze")));
    let (_, read) = live(&["read", &tab]);
    let revision = read["result"]["revision"].as_str().unwrap().to_owned();
    let edit = json!([{"type":"replace","old":"Draft.","new":"Finished."}]).to_string();
    let (code, patched) = live(&["patch", &tab, "--revision", &revision, "--operations-json", &edit]);
    assert_eq!((code, &patched["result"]["changed"]), (0, &json!(true)), "{patched}");
    let (code, stale) = live(&["patch", &tab, "--revision", &revision, "--operations-json", &edit]);
    assert_eq!((code, &stale["error"]["type"]), (2, &json!("RevisionConflict")), "{stale}");
    let (_, diagrams) = live(&["diagrams", &tab]);
    assert_eq!(diagrams["result"]["total"], 0, "{diagrams}");
    let (_, job) = live(&["job", "s1:9"]);
    assert!(job["error"]["message"].as_str().unwrap().contains("Unknown job id"), "{job}");
    // Exports and pictures of a tab use its words and the note's folder.
    std::fs::write(home.path("notes/live.md"), "# Live\n\nDraft.\n").unwrap();
    std::fs::write(home.path("dot.png"), PNG).unwrap();
    let now = format!("{:064x}", "# Live\n\nFinished.\n".len());
    let (_, exported) = live(&["export", &tab, "md", "--revision", &now]);
    assert_eq!(exported["result"]["filename"], "live-2.md", "{exported}");
    assert_eq!(std::fs::read_to_string(home.path("notes/live-2.md")).unwrap(), "# Live\n\nFinished.\n");
    let (_, attached) = live(&["attach", &tab, home.path("dot.png").to_str().unwrap(), "--revision", &now]);
    assert_eq!(attached["result"]["link"], "assets/dot.png", "{attached}");
    assert!(home.path("notes/assets/dot.png").is_file());
    let (_, assets) = live(&["assets", &tab]);
    assert_eq!(assets["result"]["total"], 0, "{assets}");
    let show = json!([{"type":"replace","old":"Finished.","new":"![dot](assets/dot.png)"}]).to_string();
    let (_, shown) = live(&["patch", &tab, "--revision", &now, "--operations-json", &show]);
    let now = shown["result"]["revision"].as_str().unwrap_or_else(|| panic!("{shown}")).to_owned();
    let out = home.path("out.png");
    let extract = ["extract", &tab, "assets/dot.png", out.to_str().unwrap(), "--revision", &now];
    assert_eq!(live(&extract).0, 0);
    let (code, again) = live(&extract);
    assert_eq!((code, &again["error"]["type"]), (2, &json!("FileExists")), "{again}");

    // With roots, a tab outside them is neither listed nor reachable.
    std::fs::create_dir(home.path("elsewhere")).unwrap();
    let elsewhere = home.path("elsewhere");
    let call = |tool: &str, arguments: Value| {
        home.run(&["agent", "--root", elsewhere.to_str().unwrap(), "--live-sessions-dir", sessions.to_str().unwrap(),
            "call", tool, "--arguments-json", &arguments.to_string()]).1
    };
    assert_eq!(call("list_sessions", json!({}))["result"]["structured_content"]["count"], 0);
    let denied = call("document_read", json!({"path": format!("tab:{tab}")}));
    assert_eq!(denied["ok"], false, "{denied}");
}

#[test]
fn integrations_and_skill_stay_in_their_home() {
    let home = Home::new();
    let launcher = env!("CARGO_BIN_EXE_reze");
    std::fs::create_dir_all(home.path(".cursor")).unwrap();
    std::fs::create_dir_all(home.path(".codex")).unwrap();
    std::fs::write(home.path(".cursor/mcp.json"), r#"{"mcpServers":{"other":{"command":"o"}}}"#).unwrap();
    std::fs::write(home.path(".codex/config.toml"), "# mine\nmodel = \"x\"\n").unwrap();
    let (code, value) = home.run(&["agent", "integrations", "install", "--client", "cursor", "--client", "codex", "--launcher", launcher]);
    assert_eq!(code, 0, "{value}");
    for row in value["result"].as_array().unwrap() {
        assert_eq!((&row["mcp"], &row["error"]), (&json!("added"), &Value::Null), "{row}");
    }
    let cursor: Value = serde_json::from_str(&std::fs::read_to_string(home.path(".cursor/mcp.json")).unwrap()).unwrap();
    assert_eq!(cursor["mcpServers"]["other"]["command"], "o");
    assert_eq!(cursor["mcpServers"]["reze"]["args"][1], "mcp");
    let codex = std::fs::read_to_string(home.path(".codex/config.toml")).unwrap();
    assert!(codex.contains("# mine") && codex.contains("[mcp_servers.reze]"), "{codex}");
    assert!(home.path(".codex/skills/reze/SKILL.md").is_file());
    std::fs::write(home.path(".codex/skills/reze/references/local-preferences.md"), "mine").unwrap();

    let (code, value) = home.run(&["agent", "integrations", "uninstall"]);
    assert_eq!(code, 0, "{value}");
    assert!(!home.path(".codex/skills/reze").exists());
    assert_eq!(std::fs::read_to_string(home.path(".codex/skills/reze-local-preferences.md")).unwrap(), "mine");
    assert_eq!(std::fs::read_to_string(home.path(".codex/config.toml")).unwrap().trim(), "# mine\nmodel = \"x\"");
    assert!(!std::fs::read_to_string(home.path(".cursor/mcp.json")).unwrap().contains("\"reze\""));

    let (_, refused) = home.run(&["agent", "integrations", "install", "--client", "cursor", "--launcher", "/bin/sh"]);
    assert_eq!(refused["ok"], false, "{refused}");

    let (code, installed) = home.run(&["agent", "install-skill", "--agent", "claude"]);
    assert_eq!((code, &installed["result"]["agent"]), (0, &json!("claude")), "{installed}");
    assert_eq!(home.run(&["agent", "install-skill", "--agent", "claude"]).0, 2);
    let (_, again) = home.run(&["agent", "install-skill", "--agent", "claude", "--replace"]);
    assert!(again["result"]["backup"].is_string(), "{again}");
    let status = home.command().args(["agent", "runtime-status"]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&status.stdout).trim(), "ready");
}

#[cfg(target_os = "linux")]
#[test]
fn a_user_install_is_moved_aside() {
    let home = Home::new();
    std::fs::create_dir_all(home.path(".local/bin")).unwrap();
    std::fs::write(home.path(".local/bin/reze"), "wrapper").unwrap();
    let say = || String::from_utf8_lossy(&home.command().arg("remove-user-install").output().unwrap().stdout).into_owned();
    assert!(say().starts_with("Moved the user install of Reze to "));
    assert!(!home.path(".local/bin/reze").exists());
    let backup = std::fs::read_dir(home.path("data/reze")).unwrap().flatten().next().unwrap().path();
    assert_eq!(std::fs::read_to_string(backup.join(".local/bin/reze")).unwrap(), "wrapper");
    assert!(say().starts_with("There is no user install"));
}

#[test]
fn a_markdown_note_shows_its_linked_pictures_and_diagrams() {
    let home = Home::new();
    std::fs::write(home.path("notes/dot.png"), PNG).unwrap();
    std::fs::write(home.path("outside.png"), "x").unwrap();
    let svg = "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"10\"><rect width=\"20\" height=\"10\"/></svg>\n```\n";
    std::fs::write(home.path("notes/a.md"), format!("![d](dot.png) ![o](../outside.png) ![m](none.png)\n\n{svg}")).unwrap();
    let inspected = home.ok(&["inspect", "a.md"]);
    assert_eq!((&inspected["asset_count"], &inspected["assets"][0]["name"]), (&json!(1), &json!("dot.png")), "{inspected}");
    let revision = inspected["revision"].as_str().unwrap().to_owned();
    assert_eq!(home.ok(&["assets", "a.md"])["total"], 1);
    home.ok(&["extract", "a.md", "dot.png", "out.png", "--revision", &revision]);
    let replaced = home.ok(&["replace-asset", "a.md", "dot.png", "out.png", "--revision", &revision]);
    assert_eq!(replaced["changed"], false, "{replaced}");
    let call = |tool: &str, arguments: Value| home.agent(&["call", tool, "--arguments-json", &arguments.to_string()]).1;
    let listed = call("document_action", json!({"action":"list_diagrams","path":"a.md"}));
    let id = listed["result"]["structured_content"]["diagrams"].as_array().unwrap().iter()
        .find(|d| d["kind"] == "svg").unwrap_or_else(|| panic!("{listed}"))["id"].as_str().unwrap().to_owned();
    let got = call("document_action", json!({"action":"get_diagram","path":"a.md","diagram_id":id,"expected_revision":revision}));
    assert!(got["result"]["structured_content"]["text"].as_str().unwrap().contains("<rect"), "{got}");
    let view = json!({"path":"a.md","diagram_id":id,"expected_revision":revision}).to_string();
    let drawn = home.ok(&["call", "document_view", "--arguments-json", &view, "--output", home.path("notes/drawn.png").to_str().unwrap()]);
    assert_eq!(drawn["is_error"], false, "{drawn}");
    assert!(std::fs::read(home.path("notes/drawn.png")).unwrap().starts_with(&PNG[..8]));
}

#[test]
fn awkward_input_is_refused_plainly_and_changes_nothing() {
    let home = Home::new();
    let message = |words: &[&str]| {
        let (code, value) = home.agent(words);
        assert_eq!((code, &value["ok"]), (2, &json!(false)), "{words:?}: {value}");
        value["error"]["message"].as_str().unwrap().to_owned()
    };
    std::fs::write(home.path("notes/a.md"), "one\r\ntwo\r\nthree 😀").unwrap();
    let revision = home.ok(&["inspect", "a.md"])["revision"].as_str().unwrap().to_owned();
    assert!(message(&["inspect", "missing.md"]).starts_with("File not found"));
    assert!(message(&["create", "no/such.md", "--content", "x"]).starts_with("The folder"));
    assert!(message(&["inspect", "../up.md"]).contains("outside"));
    home.refused(&["patch", "a.md", "--revision", &revision, "--operations-json", "[{"], "AgentDocumentError");
    home.refused(&["read", "a.md", "--offset", "-1"], "AgentDocumentError");
    home.refused(&["read", "a.md", "--offset", "999"], "AgentDocumentError");
    // A read-only note is left alone.
    let note = home.path("notes/a.md");
    let mut locked = std::fs::metadata(&note).unwrap().permissions();
    locked.set_readonly(true);
    std::fs::set_permissions(&note, locked.clone()).unwrap();
    let edit = json!([{"type":"lines","start_line":2,"end_line":2,"text":"TWO"}]).to_string();
    assert!(message(&["patch", "a.md", "--revision", &revision, "--operations-json", &edit]).contains("read-only"));
    #[allow(clippy::permissions_set_readonly_false)]
    locked.set_readonly(false);
    std::fs::set_permissions(&note, locked).unwrap();
    // CRLF stays CRLF, and a missing final newline stays missing.
    home.ok(&["patch", "a.md", "--revision", &revision, "--operations-json", &edit]);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "one\r\nTWO\r\nthree 😀");
    #[cfg(unix)]
    {
        assert!(Command::new("mkfifo").arg(home.path("notes/pipe.md")).status().unwrap().success());
        assert!(message(&["inspect", "pipe.md"]).contains("not a regular file"));
    }
    assert_eq!(home.ok(&["export", "a.md", "md", "copy.md"])["format"], "markdown");
    let help = home.command().args(["agent", "--help"]).output().unwrap();
    assert!(String::from_utf8_lossy(&help.stdout).contains("diagram-image"));
}

#[test]
fn agents_make_animations_and_look_at_them() {
    let home = Home::new();
    std::fs::write(home.path("notes/a.md"), "# A\n").unwrap();
    std::fs::write(home.path("notes/b.md"), "# B\n").unwrap();
    home.ok(&["export", "b.md", "reze", "b.reze"]);
    let frame = |x: u32, fill: &str| format!("<svg xmlns='http://www.w3.org/2000/svg' width='120' height='60'><rect x='{x}' y='20' width='20' height='20' fill='{fill}'/></svg>");
    std::fs::write(home.path("notes/end.svg"), frame(90, "#2255aa")).unwrap();
    let spec = |fill: &str| json!({"frames": [{"svg": frame(10, fill), "tween": 6, "delay_ms": 600}, {"svg_path": "end.svg", "delay_ms": 600}]});
    std::fs::write(home.path("notes/move.json"), spec("#cc3344").to_string()).unwrap();
    for note in ["a.md", "b.reze"] {
        let revision = || home.ok(&["inspect", note])["revision"].as_str().unwrap().to_owned();
        let sheet = home.path(&format!("notes/{note}.sheet.png"));
        let made = home.ok(&["animate", note, "move.json", "--revision", &revision(), "--name", "move", "--preview", sheet.to_str().unwrap()]);
        assert_eq!((&made["width"], &made["frames"]), (&json!(240), &json!(8)), "{made}");
        assert!(made["markdown"].as_str().unwrap().contains("assets/move.gif") && sheet.is_file(), "{made}");
        let listed = home.ok(&["assets", note]);
        let seen = note.ends_with(".reze") || std::fs::read_to_string(home.path(&format!("notes/{note}"))).unwrap().contains("move.gif");
        assert_eq!(listed["assets"].as_array().unwrap().len(), usize::from(seen), "{listed}");
    }
    // A Markdown note lists what it links to; then it is looked at and replaced.
    std::fs::write(home.path("notes/a.md"), "# A\n\n![move](assets/move.gif)\n").unwrap();
    std::fs::write(home.path("notes/other.json"), spec("#118833").to_string()).unwrap();
    for note in ["a.md", "b.reze"] {
        let revision = || home.ok(&["inspect", note])["revision"].as_str().unwrap().to_owned();
        let call = json!({"path": note, "action": "preview", "asset_name": "assets/move.gif", "expected_revision": revision()}).to_string();
        let out = home.path(&format!("notes/{note}.look.png"));
        let looked = home.ok(&["call", "document_assets", "--arguments-json", &call, "--output", out.to_str().unwrap()]);
        assert_eq!(looked["is_error"], false, "{looked}");
        let made = home.ok(&["render-gif", "other.json", &format!("{note}.other.gif")]);
        assert_eq!(made["frames"], 8, "{made}");
        let replaced = home.ok(&["replace-asset", note, "assets/move.gif", &format!("{note}.other.gif"), "--revision", &revision()]);
        assert_eq!(replaced["changed"], true, "{replaced}");
        let extracted = home.path(&format!("notes/{note}.out.gif"));
        home.ok(&["extract", note, "assets/move.gif", extracted.to_str().unwrap(), "--revision", &revision()]);
        assert_eq!(std::fs::read(extracted).unwrap(), std::fs::read(home.path(&format!("notes/{note}.other.gif"))).unwrap());
    }
    home.ok(&["export", "a.md", "pdf", "a.pdf"]);
}

#[test]
fn integrations_rename_their_old_entry() {
    let home = Home::new();
    let launcher = env!("CARGO_BIN_EXE_reze");
    std::fs::create_dir_all(home.path(".cursor")).unwrap();
    std::fs::create_dir_all(home.path(".codex")).unwrap();
    std::fs::write(home.path(".cursor/mcp.json"), r#"{"mcpServers":{"super-md":{"command":"/old","args":["agent","mcp"]}}}"#).unwrap();
    std::fs::write(home.path(".codex/config.toml"), "model = \"x\"\n\n# >>> super-md (managed by Super MD; `super-md agent integrations uninstall` removes it)\n[mcp_servers.super-md]\ncommand = \"/old\"\nargs = [\"agent\", \"mcp\"]\n# <<< super-md\n").unwrap();
    let install = ["agent", "integrations", "install", "--client", "cursor", "--client", "codex", "--no-skill", "--launcher", launcher];
    let read = |name: &str| std::fs::read_to_string(home.path(name)).unwrap();
    let (code, value) = home.run(&install);
    assert_eq!(code, 0, "{value}");
    for file in [".cursor/mcp.json", ".codex/config.toml"] {
        let text = read(file);
        // The sessions folder keeps its old path; only the server is renamed.
        let old = ["\"super-md\"", "mcp_servers.super-md", "> super-md"];
        assert!(text.contains("reze") && !old.iter().any(|name| text.contains(name)), "{text}");
        assert_eq!(text.matches("\"agent\"").count(), 1, "replaced, not duplicated: {text}");
    }
    let (_, again) = home.run(&install);
    assert!(again["result"].as_array().unwrap().iter().all(|row| row["mcp"] == "unchanged"), "{again}");
    assert_eq!(home.run(&["agent", "integrations", "uninstall"]).0, 0);
    assert!(!read(".cursor/mcp.json").contains("command"));
    assert_eq!(read(".codex/config.toml").trim(), "model = \"x\"");
}
