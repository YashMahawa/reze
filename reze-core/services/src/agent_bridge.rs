//! Local source-v1 bridge. Only native tab operations run on the UI thread.
use crate::{platform::get, private};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use reze_document::repair::Repair;
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_HEADER: usize = 16 * 1024;

struct Running {
    stop: Arc<AtomicBool>,
    port: u16,
    discovery: PathBuf,
}

thread_local! {
    static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
}

pub fn revision(source: &str) -> String {
    format!("{:x}", Sha256::digest(source.as_bytes()))
}

pub fn is_running() -> bool {
    RUNNING.with(|running| running.borrow().is_some())
}

/// Namespace for addressing this process's tabs over the live bridge.
pub fn session_id() -> Option<String> {
    RUNNING.with(|running| {
        let running = running.borrow();
        Some(running.as_ref()?.discovery.file_stem()?.to_str()?.to_owned())
    })
}

pub fn enabled_setting() -> bool {
    (get().load)()["agentAccess"] == true
}

/// Change the listener only. The native settings switch owns persistence.
pub fn set_enabled(on: bool) -> Result<(), String> {
    if on {
        start()
    } else {
        stop();
        Ok(())
    }
}

struct Request {
    payload: Value,
    deadline: std::time::Instant,
    reply: mpsc::Sender<Result<Value, String>>,
}

fn publish(directory: &std::path::Path, port: u16) -> Result<(PathBuf, String), String> {
    private::directory(directory).map_err(|e| e.to_string())?;
    let bytes = private::random::<48>().map_err(|e| e.to_string())?;
    let token = if cfg!(windows) {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    } else {
        base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes)
    };
    let session = format!(
        "{:032x}",
        u128::from_be_bytes(private::random().map_err(|e| e.to_string())?)
    );
    let app = match std::env::consts::OS {
        "macos" => "reze-macos",
        "windows" => "reze-windows",
        _ => "reze-linux",
    };
    let record = json!({
        "version": 1,
        "sessionId": session,
        "pid": std::process::id(),
        "platform": std::env::consts::OS,
        "displayName": "This computer",
        "app": app,
        "protocol": "source-v1",
        "host": "127.0.0.1",
        "port": port,
        "token": token,
    });
    let discovery = directory.join(format!("{session}.json"));

    private::write(&discovery, &record.to_string()).map_err(|e| e.to_string())?;
    Ok((discovery, token))
}

pub(crate) fn start() -> Result<(), String> {
    if is_running() {
        return Ok(());
    }
    let platform = get();
    let directory = &platform.sessions_dir;
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let (discovery, token) = publish(directory, port)?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("reze-agent-live".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                if flag.load(Ordering::Acquire) {
                    break;
                }
                // Bound concurrent reads, including clients that never finish headers.
                if Arc::strong_count(&flag) >= 18 {
                    continue;
                }
                let (stop, token) = (flag.clone(), token.clone());
                let _ = std::thread::Builder::new().spawn(move || {
                    let timeout = Some(Duration::from_secs(10));
                    if stream.set_read_timeout(timeout).is_ok()
                        && stream.set_write_timeout(timeout).is_ok()
                    {
                        let _ = handle(&stream, &stream, &token, port, &stop, |request| {
                            let stopped = Arc::clone(&stop);
                            (platform.schedule)(
                                Duration::ZERO,
                                Box::new(move || {
                                    if !stopped.load(Ordering::Acquire)
                                        && std::time::Instant::now() < request.deadline
                                    {
                                        let _ = request
                                            .reply
                                            .send((platform.request)(&request.payload));
                                    }
                                }),
                            );
                        });
                    }
                });
            }
        })
    {
        let _ = std::fs::remove_file(discovery);
        return Err(error.to_string());
    }
    RUNNING.with(|running| {
        running.replace(Some(Running {
            stop,
            port,
            discovery,
        }))
    });
    Ok(())
}

/// Stop the bridge and remove its discovery record.
pub fn stop() {
    if let Some(running) = RUNNING.with(|running| running.take()) {
        running.stop.store(true, Ordering::SeqCst);
        // Wake the blocking accept so the thread sees the flag.
        let _ = TcpStream::connect(("127.0.0.1", running.port));
        let _ = std::fs::remove_file(&running.discovery);
    }
}

fn reply(stream: &mut impl Write, status: u16, value: &Value) -> std::io::Result<()> {
    let body = value.to_string();
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        504 => "Gateway Timeout",
        _ => "Error",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body.as_bytes())
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

fn handle(
    mut input: impl Read,
    mut stream: impl Write,
    token: &str,
    port: u16,
    stop: &AtomicBool,
    send: impl FnOnce(Request),
) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let split = loop {
        if let Some(at) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            if at + 4 > MAX_HEADER {
                return reply(&mut stream, 413, &json!({"error": "headers too large"}));
            }
            break at;
        }
        if buffer.len() >= MAX_HEADER {
            return reply(&mut stream, 413, &json!({"error": "headers too large"}));
        }
        let read = input.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
    };
    if stop.load(Ordering::SeqCst) {
        return Ok(());
    }
    let head = String::from_utf8_lossy(&buffer[..split]).to_string();
    let mut lines = head.split("\r\n");
    let request = lines.next().unwrap_or_default();
    let header = |name: &str| {
        head.split("\r\n").skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    };

    let mut parts = request.split(' ');
    if parts.next() != Some("POST") || parts.next() != Some("/v1/request") {
        return reply(&mut stream, 404, &json!({"error": "not found"}));
    }
    let host = header("Host").unwrap_or_default().to_ascii_lowercase();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return reply(&mut stream, 403, &json!({"error": "invalid host"}));
    }
    if let Some(origin) = header("Origin") {
        if origin != format!("http://127.0.0.1:{port}")
            && origin != format!("http://localhost:{port}")
        {
            return reply(&mut stream, 403, &json!({"error": "invalid origin"}));
        }
    }
    let supplied = header("Authorization").unwrap_or_default();
    if !supplied
        .strip_prefix("Bearer ")
        .is_some_and(|given| constant_time_eq(given.as_bytes(), token.as_bytes()))
    {
        return reply(&mut stream, 401, &json!({"error": "unauthorized"}));
    }
    let length: usize = match header("Content-Length").and_then(|value| value.parse().ok()) {
        Some(length) if length <= MAX_BODY => length,
        _ => {
            return reply(
                &mut stream,
                413,
                &json!({"error": "request body exceeds 2 MB"}),
            )
        }
    };
    let mut body = buffer.split_off(split + 4);
    let received = body.len().min(length);
    body.resize(length, 0);
    input.read_exact(&mut body[received..])?;
    let payload: Value = match serde_json::from_slice(&body) {
        Ok(value @ Value::Object(_)) => value,
        _ => {
            return reply(
                &mut stream,
                400,
                &json!({"error": "request must be a JSON object"}),
            )
        }
    };
    let (sender, receiver) = mpsc::channel();

    let deadline = std::time::Instant::now() + Duration::from_secs(20);

    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    send(Request {
        payload,
        deadline,
        reply: sender,
    });
    match receiver.recv_timeout(Duration::from_secs(20)) {
        Ok(Ok(result)) => reply(&mut stream, 200, &json!({ "result": result })),
        Ok(Err(error)) => reply(&mut stream, 400, &json!({ "error": error })),
        Err(_) => reply(
            &mut stream,
            504,
            &json!({"error": "desktop request timed out"}),
        ),
    }
}

pub struct Capture {
    pub data: Vec<u8>,
    pub mime_type: &'static str,
    pub width: u32,
    pub height: u32,
}

pub struct Note {
    pub title: String,
    pub path: Option<PathBuf>,
    pub source: String,
    pub format: &'static str,
    pub dirty: bool,
    pub mode: &'static str,
    pub active: bool,
}

pub const OFF_SCREEN: &str = "The note is not on screen; activate its tab and try again";

/// Implemented by a native tab handle. Handles never leave the UI thread.
pub trait Tab {
    fn id(&self) -> &str;
    fn window(&self) -> &str;
    fn note(&self) -> Note;
    fn replace(&self, source: &str, next: &str) -> Result<bool, String>;
    fn context(&self, note: &Note, limit: usize) -> Value;
    fn capture(&self, width: u32, jpeg: bool) -> Result<Capture, String>;
    fn activate(&self);
    fn save(&self) -> bool;
    /// Save As: write the note to `path`, an empty file made for it, and
    /// move the tab there. Returns the words as saved.
    fn save_as(&self, _path: &std::path::Path) -> Result<String, String> {
        Err("Save As is not available in this edition".into())
    }
    fn apply(&self, source: &str, repairs: &[&Repair]) -> Result<(String, usize), String> {
        let mut after = source.to_owned();
        let mut applied = 0;
        for repair in repairs {
            if after.get(repair.from..repair.to) == Some(repair.before.as_str()) {
                after.replace_range(repair.from..repair.to, &repair.after);
                applied += 1;
            }
        }
        self.replace(source, &after)?;
        Ok((after, applied))
    }
}

pub fn dispatch(payload: &Value, tabs: Vec<impl Tab>) -> Result<Value, String> {
    let action = payload["action"].as_str().unwrap_or_default();
    if action == "list_tabs" {
        let tabs: Vec<Value> = tabs
            .into_iter()
            .map(|tab| {
                let note = tab.note();
                json!({
                    "id": tab.id(),
                    "windowId": tab.window(),
                    "title": note.title,
                    "path": note.path.as_ref().map(|path| path.display().to_string()).unwrap_or_default(),
                    "format": note.format,
                    "isDirty": note.dirty,
                    "sourceLength": note.source.chars().count(),
                    "revision": revision(&note.source),
                    "active": note.active,
                })
            })
            .collect();
        return Ok(json!({ "tabs": tabs }));
    }
    let tab_id = payload["tabId"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 128)
        .ok_or("tabId is required")?;
    let window = payload["windowId"].as_str();
    let tab = tabs
        .into_iter()
        .find(|tab| tab.id() == tab_id && window.is_none_or(|window| window == tab.window()))
        .ok_or("The requested live tab is no longer open")?;
    let note = tab.note();
    let source = note.source.as_str();
    let current = revision(source);
    let base =
        json!({ "tabId": tab.id(), "revision": current, "sourceLength": source.chars().count() });
    let path = &note.path;
    let editable = || {
        refuse_executable(path.as_deref())?;
        if cfg!(windows) && !note.active {
            return Err(OFF_SCREEN.to_owned());
        }
        Ok(())
    };
    let check_revision = || -> Result<(), String> {
        (payload["expectedRevision"].as_str() == Some(current.as_str()))
            .then_some(())
            .ok_or_else(|| {
                "Revision conflict: the note changed; read it again before editing".to_owned()
            })
    };
    let merge = |extra: Value| {
        let mut value = base.clone();
        if let (Value::Object(target), Value::Object(extra)) = (&mut value, extra) {
            target.extend(extra);
        }
        value
    };
    match action {
        "get_source" => Ok(merge(json!({
            "source": source,
            "title": note.title,
            "isDirty": note.dirty,
        }))),
        "set_source" => {
            editable()?;
            check_revision()?;
            let next = payload["source"].as_str().ok_or("source must be text")?;
            let dirty = tab.replace(source, next)?;
            Ok(json!({
                "tabId": tab.id(),
                "revision": revision(next),
                "sourceLength": next.chars().count(),
                "isDirty": dirty,
            }))
        }
        "get_context" => {
            let limit = payload["limit"].as_u64().unwrap_or(6000).clamp(1, 12_000) as usize;
            let mut value = merge(json!({
                "title": note.title,
                "mode": note.mode,
                "active": note.active,
                "isDirty": note.dirty,
            }));
            if let (Value::Object(target), Value::Object(extra)) =
                (&mut value, tab.context(&note, limit))
            {
                target.extend(extra);
            }
            Ok(value)
        }
        "latex_review" => {
            let repairs = reze_document::repair::suggest_repairs(source);
            let mut remaining = 48_000usize;
            let mut view = Vec::new();
            for (index, repair) in repairs.iter().take(40).enumerate() {
                let clip = |text: &str| text.chars().take(2000).collect::<String>();
                let item = json!({
                    "index": index,
                    "before": clip(&repair.before),
                    "after": clip(&repair.after),
                    "reason": repair.reason,
                });
                let size = item.to_string().len();
                if size > remaining {
                    break;
                }
                remaining -= size;
                view.push(item);
            }
            let truncated = view.len() < repairs.len();
            Ok(merge(
                json!({ "repairs": view, "total": repairs.len(), "truncated": truncated }),
            ))
        }
        "latex_apply" if !cfg!(windows) => {
            editable()?;
            check_revision()?;
            let repairs = reze_document::repair::suggest_repairs(source);
            let mut indices: Vec<usize> = payload["repairIndices"]
                .as_array()
                .ok_or("Choose 1–40 repairIndices from latex_review")?
                .iter()
                .map(|value| value.as_u64().map(|index| index as usize))
                .collect::<Option<_>>()
                .ok_or("repairIndices must be nonnegative integers")?;
            indices.sort_unstable();
            indices.dedup();
            if indices.is_empty()
                || indices.len() > 40
                || indices.iter().any(|&index| index >= repairs.len())
            {
                return Err("A selected repair is no longer available".into());
            }

            indices.sort_by_key(|&index| std::cmp::Reverse(repairs[index].from));
            let chosen: Vec<_> = indices.iter().map(|&index| &repairs[index]).collect();
            let (after, applied) = tab.apply(source, &chosen)?;
            Ok(json!({
                "tabId": tab.id(),
                "revision": revision(&after),
                "changed": after != source,
                "applied": applied,
            }))
        }
        "render_tab" => {
            let width = payload["width"].as_u64().unwrap_or(1600).clamp(64, 1600) as u32;
            let jpeg = match payload["imageFormat"].as_str().unwrap_or("png") {
                "png" => false,
                "jpeg" => true,
                _ => return Err("imageFormat must be png or jpeg".into()),
            };
            if !note.active {
                return Err(OFF_SCREEN.into());
            }

            let Capture {
                data,
                width,
                height,
                mime_type,
            } = tab.capture(width, jpeg)?;
            use base64::Engine;
            Ok(merge(json!({
                "title": note.title,
                "mode": note.mode,
                "mime_type": mime_type,
                "data": base64::engine::general_purpose::STANDARD.encode(data),
                "width": width,
                "height": height,
            })))
        }
        "activate_document" | "open_document" => {
            tab.activate();
            Ok(merge(json!({ "active": true })))
        }
        "save_document" => {
            editable()?;
            check_revision()?;
            if path.is_none() {
                return Err("This note has never been saved, so it has no file yet; ask the person to save it, or create the file with document_action create and open it".into());
            }
            let file = path.as_deref().expect("checked above");
            let name = payload["filename"].as_str().filter(|name| !name.is_empty());
            let portable = payload["format"].as_str().map(|format| format != "md");
            let other_name = name.is_some_and(|name| file.file_name().is_none_or(|own| own != name));
            let other_format = portable.is_some_and(|portable| portable == (note.format == "markdown"));
            if payload["saveAs"] == true || other_name || other_format {
                let copy = claim_copy(file, name, portable)?;
                let saved = tab.save_as(&copy).inspect_err(|_| {
                    let _ = std::fs::remove_file(&copy);
                })?;
                let new = copy.display().to_string();
                return Ok(merge(json!({ "saving": true, "saved": true, "pathChanged": true,
                    "oldPath": file.display().to_string(), "newPath": new, "path": new,
                    "revision": revision(&saved) })));
            }
            if !tab.save() {
                return Err("Could not save the note; its file may have changed on disk or be read-only".into());
            }
            Ok(merge(json!({ "saving": true, "saved": true })))
        }
        _ => Err("This operation is not available in this edition yet".into()),
    }
}

/// A new empty file beside `file` for Save As: `name` (or the note's own),
/// numbered when taken, so nothing is ever overwritten. `portable` is the
/// format asked for, if one was.
fn claim_copy(file: &std::path::Path, name: Option<&str>, portable: Option<bool>) -> Result<std::path::PathBuf, String> {
    use std::path::Path;
    let folder = file.parent().ok_or("This note has no folder")?;
    let given = Path::new(name.unwrap_or(""));
    if let Some(name) = name {
        if name.starts_with('.') || name.contains(['/', '\\', ':', '\0']) {
            return Err("filename must be a plain file name".into());
        }
    }
    let extension = |path: &Path| path.extension().map(|e| e.to_string_lossy().into_owned());
    let is_portable = |ext: &str| ["reze", "smd", "fmd"].iter().any(|known| ext.eq_ignore_ascii_case(known));
    let extension = match (extension(given), portable) {
        (Some(_), _) if !note_path(given) => {
            return Err("filename must name a note (.md, .markdown, .smd, .reze, .fmd, .txt)".into())
        }
        (Some(ext), Some(portable)) if portable != is_portable(&ext) => {
            return Err("filename and format disagree".into())
        }
        (Some(ext), _) => ext,
        (None, Some(true)) => "reze".into(),
        (None, Some(false)) => "md".into(),
        (None, None) => extension(file).unwrap_or_else(|| "md".into()),
    };
    let stem = name.map_or(file, |_| given).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    for n in 1..100 {
        let copy = folder.join(if n == 1 { format!("{stem}.{extension}") } else { format!("{stem}-{n}.{extension}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&copy) {
            Ok(_) => return Ok(copy),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("Could not create the copy: {error}")),
        }
    }
    Err("Too many copies of this name already; pass another filename".into())
}

pub fn note_path(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|suffix| {
        ["md", "markdown", "reze", "smd", "fmd", "txt"]
            .iter()
            .any(|ext| suffix.eq_ignore_ascii_case(ext))
    })
}

/// Agents edit notes, not programs: a file with an execute bit, or one that
/// is not a note at all (a script opened as text: .sh, .py, .desktop...), is
/// never changed through the bridge, so an agent cannot plant code that the
/// next double-click or autosave turns into a program.
fn refuse_executable(path: Option<&std::path::Path>) -> Result<(), String> {
    if path.is_some_and(|path| !note_path(path)) {
        return Err("Agents can only edit notes (.md, .markdown, .smd, .reze, .fmd, .txt)".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(meta) = path.and_then(|path| path.metadata().ok()) {
            if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                return Err("This file is executable; agents can only edit notes. Remove its execute permission to allow edits".into());
            }
        }
    }
    Ok(())
}

pub struct Selection {
    pub text: String,
    pub start: usize,
    pub end: usize,
    pub exact: bool,
}

/// All positions have already been converted from native units to code points.
pub fn reading_context(
    text: &str,
    start: usize,
    end: usize,
    limit: usize,
    selection: Option<Selection>,
) -> Value {
    let line_of = |offset: usize| 1 + text.chars().take(offset).filter(|&c| c == '\n').count();
    let shown = (end - start).min(limit);
    let byte = text
        .char_indices()
        .nth(start)
        .map_or(text.len(), |(at, _)| at);
    let visible: String = text[byte..].chars().take(shown).collect();
    let returned_end = start + shown;
    // The headings above the top of the view, outermost first.
    let mut path: Vec<(usize, String)> = Vec::new();
    let mut fence: Option<String> = None;
    for line in text[..byte].lines() {
        let trimmed = line.trim_start();
        if let Some(open) = &fence {
            if trimmed.starts_with(open.as_str()) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(
                trimmed
                    .chars()
                    .take_while(|c| *c == '`' || *c == '~')
                    .collect(),
            );
            continue;
        }
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && trimmed[level..].starts_with(' ') {
            path.retain(|(depth, _)| *depth < level);
            path.push((
                level,
                trimmed[level..]
                    .trim()
                    .trim_end_matches('#')
                    .trim()
                    .to_owned(),
            ));
        }
    }
    let heading_path: Vec<String> = path.into_iter().map(|(_, title)| title).collect();
    let mut value = serde_json::json!({
        "reading": {
            "offset": start,
            "heading": heading_path.last().cloned().unwrap_or_default(),
            "headingPath": heading_path,
            "visibleText": visible.trim().chars().take(2000).collect::<String>(),
        },
        "visibleSource": {
            "start": start,
            "end": returned_end,
            "text": visible,
            "firstLine": line_of(start),
            "lastLine": line_of(end.saturating_sub(1).max(start)),
            "returned_chars": shown,
        },
    });

    if let Some(Selection {
        text,
        start: first,
        end: last,
        exact,
    }) = selection
    {
        value["selection"] = json!({
            "text": text.chars().take(20_000).collect::<String>(),
            "start": first, "end": last.max(first), "exact": exact,
            "firstLine": line_of(first), "lastLine": line_of(last.saturating_sub(1).max(first)),
        });
    }
    value
}

#[cfg(test)]
mod tests {
    #[test]
    fn discovery_matches_source_v1() {
        let dir = tempfile::tempdir().unwrap();
        let (path, token) = super::publish(dir.path(), 4321).unwrap();
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            record["sessionId"],
            path.file_stem().unwrap().to_str().unwrap()
        );
        assert_eq!(record["protocol"], "source-v1");
        assert_eq!(record["host"], "127.0.0.1");
        assert_eq!(record["port"], 4321);
        assert!(token.len() >= 64 && record["token"] == token);
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn agents_never_edit_executable_files() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note.md");
        std::fs::write(&note, "# Note\n").unwrap();
        std::fs::set_permissions(&note, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(super::refuse_executable(Some(&note)).is_ok());
        assert!(
            super::refuse_executable(None).is_ok(),
            "unsaved drafts are editable"
        );
        assert!(super::refuse_executable(Some(&folder.path().join("new.md"))).is_ok());
        let script = folder.path().join("build.md");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(super::refuse_executable(Some(&script)).is_err());
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o744)).unwrap();
        assert!(super::refuse_executable(Some(&script)).is_err());
        for name in ["run.sh", "tool.py", "app.desktop", "go.ps1", "Makefile"] {
            let other = folder.path().join(name);
            std::fs::write(&other, "x\n").unwrap();
            std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(super::refuse_executable(Some(&other)).is_err(), "{name}");
        }
        assert!(super::refuse_executable(Some(&folder.path().join("Plan.MD"))).is_ok());
    }
    #[test]
    fn sha256_matches_source_v1() {
        assert_eq!(
            super::revision("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn http_checks_before_dispatch() {
        use super::*;
        let post = |token: &str, extra: &str, size: usize| {
            let (send, requests) = mpsc::sync_channel::<Request>(1);
            let worker = std::thread::spawn(move || {
                if let Ok(request) = requests.recv() {
                    assert_eq!(request.payload, json!({}));
                    request.reply.send(Ok(json!({"tabs": []}))).unwrap();
                }
            });
            let input = format!("POST /v1/request HTTP/1.1\r\nHost: localhost:5050\r\nAuthorization: Bearer {token}\r\n{extra}Content-Length: {size}\r\n\r\n{{}}");
            let mut response = Vec::new();
            handle(
                input.as_bytes(),
                &mut response,
                "test",
                5050,
                &AtomicBool::new(false),
                move |request| send.send(request).unwrap(),
            )
            .unwrap();
            worker.join().unwrap();
            String::from_utf8(response).unwrap()
        };
        assert!(post("test", "", 2).contains(r#"{"result":{"tabs":[]}}"#));
        assert!(post("wrong", "", 2).starts_with("HTTP/1.1 401"));
        assert!(post("test", "Origin: https://example.org\r\n", 2).starts_with("HTTP/1.1 403"));
        assert!(post("test", "", MAX_BODY + 1).starts_with("HTTP/1.1 413"));
        assert!(post(
            "test",
            &format!("X: {}\r\n", "x".repeat(MAX_HEADER - 80)),
            2
        )
        .starts_with("HTTP/1.1 413"));
    }
}
