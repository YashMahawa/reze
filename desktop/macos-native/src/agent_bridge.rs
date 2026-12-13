//! Opt-in source-v1 bridge for desktop/agent_live.py. Only JSON crosses
//! threads. The AppKit run loop owns tab lookup, edits and rendering.
use super::{windows, Delegate, Mode};
use crate::i18n::tr;
use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass};
use objc2_foundation::{NSRunLoop, NSTimer};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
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
    timer: Retained<NSTimer>,
    port: u16,
    discovery: PathBuf,
}

thread_local! {
    static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
}

fn random_bytes(count: usize) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0; count];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn revision(source: &str) -> String {
    format!("{:x}", Sha256::digest(source.as_bytes()))
}

pub fn is_running() -> bool {
    RUNNING.with(|running| running.borrow().is_some())
}

pub(super) fn restore() {
    if crate::theme::agent_access() && !is_running() {
        if let Err(error) = start() {
            eprintln!(
                "{}",
                tr("Live Agent Access could not start: {error}").replace("{error}", &error)
            );
        }
    }
}

/// Settings calls this on the main thread. Quit only stops the listener.
#[allow(dead_code)]
pub fn set_enabled(on: bool) -> Result<(), String> {
    objc2::MainThreadMarker::new().expect("AppKit main thread");
    if on && !is_running() {
        start().map_err(|error| tr("Live Agent Access could not start: {error}").replace("{error}", &error))?;
    } else if !on {
        if crate::cloud_mcp::status() != crate::cloud_mcp::Status::Off {
            crate::cloud_mcp::stop_by_user();
        }
        stop();
    }
    if let Err(error) = crate::theme::save("agentAccess", json!(on)) {
        stop();
        return Err(error.to_string());
    }
    Ok(())
}

struct Request {
    payload: Value,
    deadline: std::time::Instant,
    reply: mpsc::Sender<Result<Value, String>>,
}

fn poll(requests: mpsc::Receiver<Request>) -> Retained<NSTimer> {
    let block = block2::RcBlock::new(move |_: std::ptr::NonNull<NSTimer>| {
        if let Ok(request) = requests.try_recv() {
            if std::time::Instant::now() < request.deadline {
                let _ = request.reply.send(dispatch(&request.payload));
            }
        }
    });
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(0.06, true, &block);
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, objc2_foundation::NSDefaultRunLoopMode);
        timer
    }
}

pub(crate) fn start() -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    let directory = crate::agent_clients::sessions_dir();
    if directory.is_symlink() {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput).to_string());
    }
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&directory)
        .map_err(|error| error.to_string())?;
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let token = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, random_bytes(48)?);
    let session: String = random_bytes(16)?.iter().map(|byte| format!("{byte:02x}")).collect();
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let record = json!({
        "version": 1,
        "sessionId": session,
        "pid": std::process::id(),
        "platform": "macos",
        "displayName": "This computer",
        "app": "reze-macos",
        "protocol": "source-v1",
        "host": "127.0.0.1",
        "port": port,
        "token": token,
    });
    let discovery = directory.join(format!("{session}.json"));
    let temp = directory.join(format!("{session}.tmp"));
    let publish = || {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
            .map_err(|error| error.to_string())?;
        file.write_all(record.to_string().as_bytes())
            .map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        std::fs::rename(&temp, &discovery).map_err(|error| error.to_string())
    };
    if let Err(error) = publish() {
        let _ = std::fs::remove_file(&temp);
        return Err(error);
    }

    let (send, requests) = mpsc::sync_channel(16);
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
                let (stop, send, token) = (flag.clone(), send.clone(), token.clone());
                let _ = std::thread::Builder::new().spawn(move || {
                    let timeout = Some(Duration::from_secs(10));
                    if stream.set_read_timeout(timeout).is_ok() && stream.set_write_timeout(timeout).is_ok() {
                        let _ = handle(&stream, &stream, &token, port, &stop, send);
                    }
                });
            }
        })
    {
        let _ = std::fs::remove_file(discovery);
        return Err(error.to_string());
    }
    let timer = poll(requests);
    RUNNING.with(|running| {
        running.replace(Some(Running {
            stop,
            timer,
            port,
            discovery,
        }))
    });
    Ok(())
}

/// Stop the bridge and remove its discovery record.
pub(crate) fn stop() {
    if let Some(running) = RUNNING.with(|running| running.take()) {
        running.timer.invalidate();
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
    left.len() == right.len() && left.iter().zip(right).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

fn handle(
    mut input: impl Read,
    mut stream: impl Write,
    token: &str,
    port: u16,
    stop: &AtomicBool,
    send: mpsc::SyncSender<Request>,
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
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim().to_owned())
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
        if origin != format!("http://127.0.0.1:{port}") && origin != format!("http://localhost:{port}") {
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
        _ => return reply(&mut stream, 413, &json!({"error": "request body exceeds 2 MB"})),
    };
    let mut body = buffer.split_off(split + 4);
    let received = body.len().min(length);
    body.resize(length, 0);
    input.read_exact(&mut body[received..])?;
    let payload: Value = match serde_json::from_slice(&body) {
        Ok(value @ Value::Object(_)) => value,
        _ => return reply(&mut stream, 400, &json!({"error": "request must be a JSON object"})),
    };
    let (sender, receiver) = mpsc::channel();

    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    if stop.load(Ordering::Acquire)
        || send
            .try_send(Request {
                payload,
                deadline,
                reply: sender,
            })
            .is_err()
    {
        return Ok(());
    }
    match receiver.recv_timeout(Duration::from_secs(20)) {
        Ok(Ok(result)) => reply(&mut stream, 200, &json!({ "result": result })),
        Ok(Err(error)) => reply(&mut stream, 400, &json!({ "error": error })),
        Err(_) => reply(&mut stream, 504, &json!({"error": "desktop request timed out"})),
    }
}

// Allocate identities lazily, independently of file paths and tab positions.
fn identity(cell: &Cell<u64>) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    if cell.get() == 0 {
        cell.set(NEXT.fetch_add(1, Ordering::Relaxed));
    }
    cell.get()
}

struct Tab {
    owner: Retained<Delegate>,
    index: usize,
    id: String,
    window: String,
}

fn tabs() -> Vec<Tab> {
    let mut result = Vec::new();
    for owner in windows::all() {
        let state = owner.ivars();
        let window = format!("w{}", identity(&state.agent_window));
        let tabs = state.tabs.borrow();
        for (index, parked) in tabs.slots.iter().enumerate() {
            let key = if index == tabs.current {
                &state.agent_tab
            } else {
                &parked.agent_tab
            };
            result.push(Tab {
                owner: owner.clone(),
                index,
                id: format!("t{}", identity(key)),
                window: window.clone(),
            });
        }
    }
    result
}

struct Note {
    path: Option<PathBuf>,
    source: String,
    portable: bool,
    dirty: bool,
    mode: &'static str,
    active: bool,
}

impl Note {
    fn title(&self) -> String {
        self.path
            .as_ref()
            .and_then(|path| path.file_stem())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr("Untitled"))
    }
}

impl Tab {
    fn note(&self) -> Note {
        let state = self.owner.ivars();
        let tabs = state.tabs.borrow();
        let current = self.index == tabs.current;
        let portable = |container: &Option<crate::note::Container>| {
            matches!(container, Some(crate::note::Container::Portable { .. }))
        };
        let (path, source, portable, dirty, mode) = if current {
            (
                state.path.borrow().clone(),
                state.source.borrow().clone(),
                portable(&state.container.borrow()),
                state.dirty.get(),
                state.mode.get(),
            )
        } else {
            let slot = &tabs.slots[self.index];
            (
                slot.path.clone(),
                slot.source.clone(),
                portable(&slot.container),
                slot.dirty,
                slot.mode,
            )
        };
        let mode = match mode {
            0 => "live",
            1 => "source",
            3 => "split",
            _ => "read",
        };
        let active = current
            && state
                .window
                .get()
                .is_some_and(|window| window.isVisible() && !window.isMiniaturized());
        Note {
            path,
            source,
            portable,
            dirty,
            mode,
            active,
        }
    }

    // The same NSTextView serves all tabs and Read contains rendered text.
    // Register a source-level inverse keyed to the note, never a range that
    // AppKit could replay in a different tab. Undo registers redo in turn.
    fn replace(&self, source: &str, next: &str) -> Result<(), String> {
        if source == next {
            return Ok(());
        }
        let state = self.owner.ivars();
        let text = state.text.get().ok_or(OFF_SCREEN)?;
        let undo = text.undoManager().ok_or(OFF_SCREEN)?;
        text.breakUndoCoalescing();
        let id = self.id.clone();
        let previous = source.to_owned();
        let expected = revision(next);
        let inverse = block2::RcBlock::new(move |_: std::ptr::NonNull<objc2::runtime::AnyObject>| {
            if let Some(tab) = tabs().into_iter().find(|tab| tab.id == id) {
                let note = tab.note();
                if revision(&note.source) == expected {
                    let _ = tab.replace(&note.source, &previous);
                }
            }
        });
        unsafe { undo.registerUndoWithTarget_handler(&self.owner, &inverse) };
        if state.tabs.borrow().current == self.index {
            *state.source.borrow_mut() = next.to_owned();
            state.dirty.set(true);
            if let Some(gutter) = state.gutter.get() {
                gutter.edited(next);
            }
            if let Some(spell) = state.spell.get() {
                spell.edited(source, next);
            }
            self.owner.update_title();
            self.owner.render(true);
            self.owner.autosave_later();
        } else {
            {
                let mut tabs = state.tabs.borrow_mut();
                let slot = &mut tabs.slots[self.index];
                slot.source = next.to_owned();
                slot.dirty = true;
            }
            self.owner.refresh_tabs();
        }
        self.owner.schedule_drafts();
        Ok(())
    }
}

// The English wire values below are part of GTK's source-v1 protocol.
const OFF_SCREEN: &str = "The note is not on screen; activate its tab and try again";

fn dispatch(payload: &Value) -> Result<Value, String> {
    let action = payload["action"].as_str().unwrap_or_default();
    if action == "list_tabs" {
        let tabs: Vec<Value> = tabs()
            .into_iter()
            .map(|tab| {
                let note = tab.note();
                json!({
                    "id": tab.id,
                    "windowId": tab.window,
                    "title": note.title(),
                    "path": note.path.as_ref().map(|path| path.display().to_string()).unwrap_or_default(),
                    "format": if note.portable { "reze" } else { "markdown" },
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
    let tab = tabs()
        .into_iter()
        .find(|tab| tab.id == tab_id && window.is_none_or(|window| window == tab.window))
        .ok_or("The requested live tab is no longer open")?;
    let note = tab.note();
    let source = note.source.as_str();
    let current = revision(source);
    let base = json!({ "tabId": tab.id, "revision": current, "sourceLength": source.chars().count() });
    let path = &note.path;
    let editable = || refuse_executable(path.as_deref());
    let check_revision = || -> Result<(), String> {
        (payload["expectedRevision"].as_str() == Some(current.as_str()))
            .then_some(())
            .ok_or_else(|| "Revision conflict: the note changed; read it again before editing".to_owned())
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
            "title": note.title(),
            "isDirty": note.dirty,
        }))),
        "set_source" => {
            editable()?;
            check_revision()?;
            let next = payload["source"].as_str().ok_or("source must be text")?;
            tab.replace(source, next)?;
            Ok(json!({
                "tabId": tab.id,
                "revision": revision(next),
                "sourceLength": next.chars().count(),
                "isDirty": note.dirty || source != next,
            }))
        }
        "get_context" => {
            let limit = payload["limit"].as_u64().unwrap_or(6000).clamp(1, 12_000) as usize;
            let mut value = merge(json!({
                "title": note.title(),
                "mode": note.mode,
                "active": note.active,
                "isDirty": note.dirty,
            }));
            if let (Value::Object(target), Value::Object(extra)) = (&mut value, reading_context(&tab, &note, limit)) {
                target.extend(extra);
            }
            Ok(value)
        }
        "latex_review" => {
            let repairs = smd_document::repair::suggest_repairs(source);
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
        "latex_apply" => {
            editable()?;
            check_revision()?;
            let repairs = smd_document::repair::suggest_repairs(source);
            let mut indices: Vec<usize> = payload["repairIndices"]
                .as_array()
                .ok_or("Choose 1–40 repairIndices from latex_review")?
                .iter()
                .map(|value| value.as_u64().map(|index| index as usize))
                .collect::<Option<_>>()
                .ok_or("repairIndices must be nonnegative integers")?;
            indices.sort_unstable();
            indices.dedup();
            if indices.is_empty() || indices.len() > 40 || indices.iter().any(|&index| index >= repairs.len()) {
                return Err("A selected repair is no longer available".into());
            }
            let mut after = source.to_owned();
            let mut applied = 0;
            indices.sort_by_key(|&index| std::cmp::Reverse(repairs[index].from));
            for index in indices {
                let repair = &repairs[index];
                if after.get(repair.from..repair.to) == Some(repair.before.as_str()) {
                    after.replace_range(repair.from..repair.to, &repair.after);
                    applied += 1;
                }
            }
            tab.replace(source, &after)?;
            Ok(json!({
                "tabId": tab.id,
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
            let (data, width, height) =
                capture(&tab.owner, width, jpeg).ok_or("The window cannot render a picture right now")?;
            use base64::Engine;
            Ok(merge(json!({
                "title": note.title(),
                "mode": note.mode,
                "mime_type": if jpeg { "image/jpeg" } else { "image/png" },
                "data": base64::engine::general_purpose::STANDARD.encode(data),
                "width": width,
                "height": height,
            })))
        }
        "activate_document" | "open_document" => {
            tab.owner.switch_to(tab.index);
            if let Some(window) = tab.owner.ivars().window.get() {
                if window.isMiniaturized() {
                    window.deminiaturize(None);
                }
                window.makeKeyAndOrderFront(None);
            }
            Ok(merge(json!({ "active": true })))
        }
        "save_document" => {
            editable()?;
            check_revision()?;
            tab.owner.switch_to(tab.index);
            Ok(merge(json!({ "saving": tab.owner.save() })))
        }
        _ => Err("This operation is not available in the GTK edition yet".into()),
    }
}

/// Agents edit notes, not programs: a file with an execute bit, or one that
/// is not a note at all (a script opened as text: .sh, .py, .desktop...), is
/// never changed through the bridge, so an agent cannot plant code that the
/// next double-click or autosave turns into a program.
fn refuse_executable(path: Option<&std::path::Path>) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if path.is_some_and(|path| {
        !crate::workspace::note_path(path) && !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
    }) {
        return Err("Agents can only edit notes (.md, .markdown, .smd, .reze, .fmd, .txt)".into());
    }
    match path.and_then(|path| std::fs::metadata(path).ok()) {
        Some(meta) if meta.is_file() && meta.permissions().mode() & 0o111 != 0 => Err(
            "This file is executable; agents can only edit notes. Remove its execute permission to allow edits".into(),
        ),
        _ => Ok(()),
    }
}

/// TextKit and the reader's block anchors count UTF-16, the CLI counts code points.
fn reading_context(tab: &Tab, note: &Note, limit: usize) -> Value {
    let state = tab.owner.ivars();
    let text = &note.source;
    let direct = !matches!(tab.owner.mode(), Mode::Read | Mode::Split);
    let view = match tab.owner.mode() {
        Mode::Split => state.split.get().map(|pane| &pane.text),
        _ => state.text.get(),
    }
    .filter(|_| note.active);
    let anchors = view
        .filter(|_| !direct)
        .map(|view| crate::split::anchors(view))
        .unwrap_or_default();
    let length = text.chars().count();
    let point = |offset: usize, end: bool| -> usize {
        let units = if direct {
            offset
        } else {
            let after = anchors.partition_point(|&(at, _)| at <= offset);
            if end {
                let Some(&(_, units)) = anchors.get(after) else {
                    return length;
                };
                units
            } else {
                after.checked_sub(1).map_or(0, |i| anchors[i].1)
            }
        };
        let mut left = units;
        text.chars()
            .take_while(|c| {
                let Some(rest) = left.checked_sub(c.len_utf16()) else {
                    return false;
                };
                left = rest;
                true
            })
            .count()
    };
    let (mut start, mut end) = (0, length);
    if let Some(view) = view {
        if let (Some(layout), Some(container)) = unsafe { (view.layoutManager(), view.textContainer()) } {
            let mut rect = view.visibleRect();
            let origin = view.textContainerOrigin();
            rect.origin.x -= origin.x;
            rect.origin.y -= origin.y;
            let glyphs = layout.glyphRangeForBoundingRect_inTextContainer(rect, &container);
            let range = unsafe { layout.characterRangeForGlyphRange_actualGlyphRange(glyphs, std::ptr::null_mut()) };
            start = point(range.location, false);
            end = point(range.location.saturating_add(range.length), true).max(start);
        }
    }
    let line_of = |offset: usize| 1 + text.chars().take(offset).filter(|&c| c == '\n').count();
    let shown = (end - start).min(limit);
    let byte = text.char_indices().nth(start).map_or(text.len(), |(at, _)| at);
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
            fence = Some(trimmed.chars().take_while(|c| *c == '`' || *c == '~').collect());
            continue;
        }
        let level = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && trimmed[level..].starts_with(' ') {
            path.retain(|(depth, _)| *depth < level);
            path.push((level, trimmed[level..].trim().trim_end_matches('#').trim().to_owned()));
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
    if let Some(view) = view {
        let range = view.selectedRange();
        let shown = view.string();
        if range.length > 0 && range.location.saturating_add(range.length) <= shown.length() {
            let first = point(range.location, false);
            let last = point(range.location + range.length, true).max(first);
            value["selection"] = json!({
                "text": shown.substringWithRange(range).to_string().chars().take(20_000).collect::<String>(),
                "start": first, "end": last, "exact": direct,
                "firstLine": line_of(first), "lastLine": line_of(last.saturating_sub(1).max(first)),
            });
        }
    }
    value
}

/// Cache just the note area (both panes in Split), excluding sidebar and chrome.
fn capture(owner: &Delegate, width: u32, jpeg: bool) -> Option<(Vec<u8>, isize, isize)> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext};
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize};
    let state = owner.ivars();
    let scroll = state.scroll.get()?;
    let content = unsafe { scroll.superview() }?;
    let mut rect = scroll.frame();
    if owner.mode() == Mode::Split {
        let right = state.split.get()?.scroll.frame();
        rect.size.width = right.origin.x + right.size.width - rect.origin.x;
    }
    if rect.size.width < 1.0 || rect.size.height < 1.0 {
        return None;
    }
    let rep = content.bitmapImageRepForCachingDisplayInRect(rect)?;
    content.cacheDisplayInRect_toBitmapImageRep(rect, &rep);
    let kind = if jpeg {
        NSBitmapImageFileType::JPEG
    } else {
        NSBitmapImageFileType::PNG
    };
    let mut w = (width.min(1280) as isize).min(rep.pixelsWide());
    if rep.pixelsHigh() > 8192 {
        w = w.min(8192 * rep.pixelsWide() / rep.pixelsHigh());
    }
    while w > 0 {
        let h = (rep.pixelsHigh() * w / rep.pixelsWide()).max(1);
        let bitmap = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(), std::ptr::null_mut(), w, h, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
            )?
        };
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        let drawn = rep.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64)));
        NSGraphicsContext::restoreGraphicsState_class();
        if !drawn {
            return None;
        }
        let bytes = unsafe { bitmap.representationUsingType_properties(kind, &NSDictionary::new()) }?;
        if bytes.length() <= 1024 * 1024 || w <= 480 {
            return Some((bytes.to_vec(), w, h));
        }
        w = w * 3 / 4;
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn agents_never_edit_executable_files() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("note.md");
        std::fs::write(&note, "# Note\n").unwrap();
        std::fs::set_permissions(&note, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(super::refuse_executable(Some(&note)).is_ok());
        assert!(super::refuse_executable(None).is_ok(), "unsaved drafts are editable");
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
                send,
            )
            .unwrap();
            worker.join().unwrap();
            String::from_utf8(response).unwrap()
        };
        assert!(post("test", "", 2).contains(r#"{"result":{"tabs":[]}}"#));
        assert!(post("wrong", "", 2).starts_with("HTTP/1.1 401"));
        assert!(post("test", "Origin: https://example.org\r\n", 2).starts_with("HTTP/1.1 403"));
        assert!(post("test", "", MAX_BODY + 1).starts_with("HTTP/1.1 413"));
        assert!(post("test", &format!("X: {}\r\n", "x".repeat(MAX_HEADER - 80)), 2).starts_with("HTTP/1.1 413"));
    }
}
