//! Notes opened from Finder or dropped on the Dock icon: macOS hands a
//! running app `file:` URLs instead of command-line arguments.

use std::path::PathBuf;

use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use futures::StreamExt;
use gpui::{App, Application};

pub fn listen(app: &Application) -> UnboundedReceiver<Vec<String>> {
    let (sender, receiver) = unbounded();
    app.on_open_urls(move |urls| {
        let _ = sender.unbounded_send(urls);
    });
    receiver
}

/// Open what arrives in the front window; a folder gets a window of its own.
pub fn serve(mut opened: UnboundedReceiver<Vec<String>>, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Some(urls) = opened.next().await {
            cx.update(|cx| open(urls.iter().filter_map(|url| path(url)).collect(), cx));
        }
    })
    .detach();
}

fn open(paths: Vec<PathBuf>, cx: &mut App) {
    let (folders, notes): (Vec<_>, Vec<_>) = paths.into_iter().filter(|path| path.exists()).partition(|path| path.is_dir());
    for folder in folders {
        crate::open_window(Vec::new(), Some(folder), Default::default(), cx);
    }
    if notes.is_empty() {
        return;
    }
    let windows = crate::agents::workspaces();
    let front = cx.active_window();
    let target = windows
        .iter()
        .find(|(_, handle)| Some(*handle) == front)
        .or_else(|| windows.last())
        .and_then(|(workspace, handle)| Some((workspace.upgrade()?, *handle)));
    match target {
        Some((workspace, handle)) => {
            let _ = handle.update(cx, |_, window, cx| {
                workspace.update(cx, |this, cx| {
                    for note in &notes {
                        this.open_path(note, window, cx);
                    }
                });
                window.activate_window();
            });
        }
        None => crate::open_window(notes, None, Default::default(), cx),
    }
    cx.activate(true);
}

/// The path of a local `file:` URL, percent escapes decoded.
fn path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(rest.len());
    let mut input = rest.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let hex = [input.next()?, input.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    let path: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(bytes);
    Some(path.into())
}

#[test]
fn file_urls_become_paths() {
    assert_eq!(path("file:///Users/a/My%20notes/%C3%A9.md"), Some("/Users/a/My notes/é.md".into()));
    assert_eq!(path("https://example.com/a.md"), None);
}
