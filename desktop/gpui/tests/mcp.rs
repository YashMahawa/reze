//! Exercise the same executable and stdio handshake a local client uses.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

#[test]
fn local_mcp_starts_without_a_display_or_open_session() {
    let data = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_reze"))
        .arg("--live-mcp")
        .env("XDG_DATA_HOME", data.path())
        .env("REZE_CONFIG_DIR", data.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut exchange = |request: Value| -> Value {
        writeln!(child.stdin.as_mut().unwrap(), "{request}").unwrap();
        if request.get("id").is_none() {
            return Value::Null;
        }
        let response = rx.recv_timeout(Duration::from_secs(15)).unwrap();
        let reply: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(reply["id"], request["id"]);
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    };
    let init = exchange(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}
        }}),
    );
    assert!(init["capabilities"]["tools"].is_object());
    exchange(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let list = exchange(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}));
    for name in [
        "list_tabs",
        "get_source",
        "render_tab",
        "set_source",
        "save_document",
        "activate_document",
        "get_context",
    ] {
        assert!(
            list["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == name),
            "{name}"
        );
    }
    let result = exchange(
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_tabs","arguments":{}}}),
    );
    let tabs: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(tabs, json!({"tabs":[]}));
    drop(child.stdin.take());
    let _ = child.kill();
    child.wait().unwrap();
}
