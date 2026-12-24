//! The running app's tabs over its authenticated loopback bridge
//! (`reze_services::agent_bridge`, protocol `source-v1`), under one
//! `session:window:tab` namespace (0.8's `agent_live.py`).

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use super::source::{self, object};
use super::{Error, Result};

pub const UNAVAILABLE_REASON: &str = "Live Agent Access is disabled or Reze is not running. Ask the user to open Reze and enable Live Agent Access in Settings → AI agents.";
const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_RESPONSE: u64 = 12 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(12);

fn failed(message: impl Into<String>) -> Error {
    Error::kind("LiveBridgeError", message)
}

/// The bridge's names say `smd` for the portable format; agents see `reze`.
fn wire_format(value: &str) -> &str {
    if value == "reze" { "smd" } else { value }
}

fn agent_format(mut value: Value) -> Value {
    if value["format"] == "smd" {
        value["format"] = "reze".into();
    }
    value
}

#[derive(Clone)]
struct Session {
    port: u16,
    token: String,
}

impl Session {
    /// One protected discovery record, never printing its token.
    fn read(path: &Path) -> Option<(String, Session)> {
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o077 != 0 {
                return None;
            }
        }
        let record: Value = serde_json::from_slice(&super::store::read_limited(path, 64 * 1024, "record").ok()?).ok()?;
        let port = u16::try_from(record["port"].as_u64()?).ok().filter(|port| *port > 0)?;
        let token = record["token"].as_str().filter(|t| t.len() >= 40 && t.bytes().all(|b| b.is_ascii_graphic()))?;
        if record["version"] != 1 || record["host"] != "127.0.0.1" {
            return None;
        }
        Some((record["sessionId"].as_str()?.to_owned(), Session { port, token: token.to_owned() }))
    }

    fn call(&self, action: &str, params: Map<String, Value>) -> Result<Value> {
        let mut payload = params;
        payload.insert("action".into(), action.into());
        let body = serde_json::to_vec(&payload)?;
        if body.len() > MAX_BODY {
            return Err(failed("Live tab request exceeds the 2 MB limit"));
        }
        let unavailable = |_| failed("Live desktop is unavailable or did not respond in time");
        let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), TIMEOUT).map_err(unavailable)?;
        stream.set_read_timeout(Some(TIMEOUT)).map_err(unavailable)?;
        stream.set_write_timeout(Some(TIMEOUT)).map_err(unavailable)?;
        let head = format!(
            "POST /v1/request HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.port, self.token, body.len()
        );
        stream.write_all(head.as_bytes()).map_err(unavailable)?;
        stream.write_all(&body).map_err(unavailable)?;
        let response = read_response(&mut stream).map_err(unavailable)?;
        if response.len() as u64 > MAX_RESPONSE {
            return Err(failed("Live tab response exceeds the 12 MB limit"));
        }
        let invalid = || failed("Live desktop returned an invalid response");
        let split = response.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(invalid)?;
        let status: u16 = std::str::from_utf8(&response[..split]).ok()
            .and_then(|head| head.split(' ').nth(1))
            .and_then(|code| code.parse().ok())
            .ok_or_else(invalid)?;
        if status == 401 {
            return Err(failed("Live desktop authorization failed"));
        }
        let mut value: Value = serde_json::from_slice(&response[split + 4..]).map_err(|_| invalid())?;
        if let Some(error) = value["error"].as_str() {
            let message: String = error.chars().take(1000).collect();
            let lower = message.to_lowercase();
            return Err(if ["revision", "stale", "changed since"].iter().any(|word| lower.contains(word)) {
                Error::conflict("Live tab changed since it was read; inspect the current tab and retry")
            } else {
                failed(message)
            });
        }
        if status != 200 {
            return Err(failed(format!("Live desktop request failed (HTTP {status})")));
        }
        match value["result"].take() {
            result @ Value::Object(_) => Ok(result),
            _ => Err(failed("Live desktop returned an invalid result")),
        }
    }
}

/// The reply up to the length it declares, without waiting for the close:
/// Windows may report the app's close as a reset. At most `MAX_RESPONSE` + 1.
fn read_response(stream: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let (mut response, mut buffer, mut end) = (Vec::new(), [0u8; 16 * 1024], None);
    while response.len() as u64 <= MAX_RESPONSE && end.is_none_or(|end| response.len() < end) {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        response.extend_from_slice(&buffer[..read]);
        if end.is_none() {
            end = declared_end(&response);
        }
    }
    Ok(response)
}

/// Where a response with these headers ends, once they have all arrived.
fn declared_end(response: &[u8]) -> Option<usize> {
    let split = response.windows(4).position(|w| w == b"\r\n\r\n")?;
    let length: usize = std::str::from_utf8(&response[..split]).ok()?.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok())?
    })?;
    Some(split.saturating_add(4).saturating_add(length))
}

/// A rendered or embedded picture from the app.
pub struct Picture {
    pub data: Vec<u8>,
    /// Everything else the app said about it.
    pub meta: Value,
}

pub struct TabNote {
    pub source: String,
    pub revision: String,
    pub path: PathBuf,
    pub dirty: bool,
}

/// Exports finish within the call that asks for them, so there are no jobs.
pub fn no_job(job: &str) -> Error {
    let shown: String = job.chars().take(80).collect();
    Error::usage(format!("Unknown job id {shown:?}: exports finish immediately and return their result, so there is no job to poll"))
}

#[derive(Clone)]
struct Tab {
    session: Session,
    local: String,
    window: String,
}

#[derive(Default)]
struct Found {
    sessions: Vec<(String, Session)>,
    tabs: HashMap<String, Tab>,
}

pub struct Live {
    directory: PathBuf,
    found: Mutex<Found>,
}

/// Build the parameters of a bridge call.
pub fn params(value: Value) -> Map<String, Value> {
    object(value)
}

impl Live {
    pub fn new(directory: &Path) -> Result<Self> {
        let bad = |message: &str| Error::kind("ValueError", message);
        if fs::symlink_metadata(directory).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(bad("Live discovery directory must not be a symlink"));
        }
        if !directory.exists() {
            // An agent configured before the app first shared its tabs: wait
            // for sessions in the private folder the app will use.
            #[allow(unused_mut)]
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.recursive(true).create(directory)?;
        }
        if !directory.is_dir() {
            return Err(bad("Live discovery path must be a directory"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if fs::metadata(directory)?.permissions().mode() & 0o077 != 0 {
                return Err(bad("Live discovery directory must be private (mode 700)"));
            }
        }
        Ok(Self { directory: directory.to_path_buf(), found: Mutex::default() })
    }

    /// Ask every session for its tabs; closed or stale ones are left out.
    fn refresh(&self) -> Vec<Value> {
        let mut files: Vec<PathBuf> = fs::read_dir(&self.directory).into_iter().flatten().flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        let mut found = Found::default();
        let mut rows = Vec::new();
        for (id, session) in files.iter().take(64).filter_map(|path| Session::read(path)) {
            let Ok(response) = session.call("list_tabs", Map::new()) else { continue };
            let Some(tabs) = response["tabs"].as_array() else { continue };
            for tab in tabs.iter().take(200) {
                let Some(local) = tab["id"].as_str().filter(|id| !id.is_empty()) else { continue };
                let window: String = tab["windowId"].as_str().unwrap_or("window").chars().take(128).collect();
                let qualified = format!("{id}:{window}:{local}");
                let mut row = Map::new();
                for key in ["title", "path", "format", "isDirty", "sourceLength", "revision", "active"] {
                    if let Some(value) = tab.get(key) {
                        row.insert(key.into(), value.clone());
                    }
                }
                row.insert("id".into(), qualified.clone().into());
                row.insert("windowId".into(), window.clone().into());
                row.insert("sessionId".into(), id.clone().into());
                rows.push(agent_format(row.into()));
                found.tabs.insert(qualified, Tab { session: session.clone(), local: local.to_owned(), window });
            }
            found.sessions.push((id, session));
        }
        *self.found.lock().unwrap_or_else(|e| e.into_inner()) = found;
        rows
    }

    pub fn list_tabs(&self) -> Value {
        let tabs = self.refresh();
        let count = self.found.lock().unwrap_or_else(|e| e.into_inner()).sessions.len();
        let mut result = json!({"tabs": tabs, "available": count > 0, "sessionCount": count});
        if count == 0 {
            result["reason"] = UNAVAILABLE_REASON.into();
        }
        result
    }

    pub fn list_devices(&self) -> Value {
        self.refresh();
        let count = self.found.lock().unwrap_or_else(|e| e.into_inner()).sessions.len();
        let system = match std::env::consts::OS {
            "macos" => "darwin",
            other => other,
        };
        let mut device = json!({"id": "local", "name": "This computer", "platform": system,
            "available": count > 0, "sessionCount": count});
        if count == 0 {
            device["reason"] = UNAVAILABLE_REASON.into();
        }
        let mut result = json!({"devices": [device], "count": usize::from(count > 0), "available": count > 0});
        if count == 0 {
            result["reason"] = UNAVAILABLE_REASON.into();
        }
        result
    }

    fn route(&self, id: &str) -> Result<Tab> {
        let id = id.strip_prefix("tab:").unwrap_or(id);
        let get = || self.found.lock().unwrap_or_else(|e| e.into_inner()).tabs.get(id).cloned();
        get().or_else(|| {
            self.refresh();
            get()
        })
        .ok_or_else(|| failed("Live tab is no longer open; call list_sessions again"))
    }

    /// Forward one operation on a tab to the app that holds it.
    pub fn tab_call(&self, id: &str, action: &str, mut extra: Map<String, Value>) -> Result<Value> {
        let tab = self.route(id)?;
        extra.insert("tabId".into(), tab.local.into());
        extra.insert("windowId".into(), tab.window.into());
        Ok(agent_format(tab.session.call(action, extra)?))
    }

    /// A result naming a tab, with the target agents address it by.
    fn targeted(session: &str, mut result: Value) -> Value {
        let tab = result["tabId"].as_str().or(result["id"].as_str()).map(str::to_owned);
        let window = result["windowId"].as_str().map(str::to_owned);
        if let (Some(tab), Some(window)) = (tab, window) {
            result["target"] = format!("tab:{session}:{window}:{tab}").into();
        }
        result
    }

    /// create, save, open, activate and close, with the bridge's names.
    pub fn document(&self, tab: Option<&str>, action: &str, mut payload: Map<String, Value>) -> Result<Value> {
        if let Some(Value::String(format)) = payload.get_mut("format") {
            *format = wire_format(format).to_owned();
        }
        if let Some(tab) = tab {
            let result = self.tab_call(tab, action, payload)?;
            let session = tab.strip_prefix("tab:").unwrap_or(tab).split(':').next().unwrap_or("");
            return Ok(Self::targeted(session, result));
        }
        self.refresh();
        let session = self.found.lock().unwrap_or_else(|e| e.into_inner()).sessions.first().cloned();
        let (id, session) = session.ok_or_else(|| failed("No live desktop session is available"))?;
        payload.insert("tabId".into(), "".into());
        Ok(Self::targeted(&id, agent_format(session.call(action, payload)?)))
    }

    /// The tab's note: its source, its file (empty when never saved) and
    /// whether it has unsaved edits.
    pub fn note(&self, id: &str) -> Result<TabNote> {
        let id = id.strip_prefix("tab:").unwrap_or(id);
        let row = self.refresh().into_iter().find(|row| row["id"] == id)
            .ok_or_else(|| failed("Live tab is no longer open; call list_sessions again"))?;
        let (source, snapshot) = self.source(id)?;
        let revision = snapshot["revision"].as_str().unwrap_or("").to_owned();
        Ok(TabNote { source, revision, path: row["path"].as_str().unwrap_or("").into(),
            dirty: snapshot["isDirty"].as_bool().unwrap_or(true) })
    }

    /// The tab's whole raw source.
    pub fn source(&self, id: &str) -> Result<(String, Value)> {
        let mut snapshot = self.tab_call(id, "get_source", Map::new())?;
        match snapshot["source"].take() {
            Value::String(source) => Ok((source, snapshot)),
            _ => Err(failed("Live desktop returned an invalid tab snapshot")),
        }
    }

    fn page(&self, id: &str) -> Result<(String, Value, Map<String, Value>)> {
        let tab = self.route(id)?;
        let (source, snapshot) = self.source(id)?;
        let base = object(json!({"tabId": snapshot["tabId"].as_str().unwrap_or(&tab.local),
            "revision": snapshot["revision"], "sourceLength": source.chars().count()}));
        Ok((source, snapshot, base))
    }

    pub fn read(&self, id: &str, offset: i64, limit: i64, heading: Option<&Value>, view: &str) -> Result<Value> {
        let (text, _, mut base) = self.page(id)?;
        base.extend(source::read(&text, offset, limit, heading, view)?);
        Ok(base.into())
    }

    pub fn search(&self, id: &str, query: &str, options: source::Search) -> Result<Value> {
        let (text, _, mut base) = self.page(id)?;
        base.insert("query".into(), query.into());
        base.extend(source::search(&text, query, options)?);
        Ok(base.into())
    }

    pub fn outline(&self, id: &str, offset: i64, limit: i64) -> Result<Value> {
        let (text, _, mut base) = self.page(id)?;
        base.extend(source::outline(&text, offset, limit)?);
        Ok(base.into())
    }

    pub fn patch(&self, id: &str, revision: &str, operations: &Value) -> Result<Value> {
        let (text, snapshot, mut base) = self.page(id)?;
        if base["revision"] != revision {
            return Err(Error::conflict("Live tab changed since it was read; inspect the current tab and retry"));
        }
        let (edited, results) = source::apply(&text, operations)?;
        base.insert("baseRevision".into(), revision.into());
        if edited == text {
            base.extend(object(json!({"changed": false, "applied": 0, "operations": results,
                "isDirty": snapshot["isDirty"].as_bool().unwrap_or(false)})));
            return Ok(base.into());
        }
        let written = self.tab_call(id, "set_source", params(json!({"expectedRevision": revision, "source": edited})))?;
        base.extend(object(json!({"baseSourceLength": text.chars().count(), "revision": written["revision"],
            "sourceLength": edited.chars().count(), "changed": true, "applied": results.len(),
            "operations": results, "isDirty": written["isDirty"].as_bool().unwrap_or(true)})));
        Ok(base.into())
    }

    pub fn picture(&self, id: &str, action: &str, extra: Map<String, Value>) -> Result<Picture> {
        let mut meta = self.tab_call(id, action, extra)?;
        let data = meta.as_object_mut().and_then(|o| o.remove("data"));
        let data = data.as_ref().and_then(Value::as_str)
            .filter(|data| data.len() <= 8 * 1024 * 1024 * 4 / 3 + 16)
            .and_then(|data| STANDARD.decode(data).ok())
            .ok_or_else(|| failed("Live viewport image is invalid or oversized"))?;
        Ok(Picture { data, meta })
    }
}
