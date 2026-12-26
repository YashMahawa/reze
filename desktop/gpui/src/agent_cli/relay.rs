//! Personal relay for open tabs and the currently shared workspace.
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::{
    io::{ErrorKind, Read},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tungstenite::{client::IntoClientRequest, Message};

pub enum Action {
    Join(PathBuf),
    Invite,
    Devices,
    Remove(String),
    Forget,
}
fn path() -> Result<PathBuf> {
    Ok(crate::theme::config_dir()
        .ok_or_else(|| anyhow::anyhow!("No config"))?
        .join("personal-relay/device.json"))
}
pub fn config() -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path().ok()?).ok()?).ok()
}
fn origin(raw: &str) -> Result<String> {
    let url = reqwest::Url::parse(raw.trim())?;
    ensure!(
        url.scheme() == "https"
            && url.origin().ascii_serialization() == raw.trim().trim_end_matches('/'),
        "Invalid address"
    );
    Ok(url.origin().ascii_serialization())
}
fn read(input: impl Read) -> Result<Value> {
    let mut bytes = Vec::new();
    input.take(8193).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8192, "Too large");
    Ok(serde_json::from_slice(&bytes)?)
}
fn hex(value: &Value, len: usize) -> bool {
    value
        .as_str()
        .is_some_and(|s| s.len() == len && s.bytes().all(|c| c.is_ascii_hexdigit()))
}
pub fn manage(action: Action) -> Result<Value> {
    if matches!(action, Action::Forget) {
        std::fs::remove_file(path()?)?;
        return Ok(json!({"forgotten":true}));
    }
    let saved = config();
    let current = saved.as_ref().unwrap_or(&Value::Null);
    let group = current["groupId"].as_str().unwrap_or_default();
    let mut setup = None;
    let (host, endpoint, body) = match action {
        Action::Join(file) => {
            let v = read(std::fs::File::open(file)?)?;
            if v["format"] == "reze-owner-setup" && v["version"] == 2 && hex(&v["code"], 64) {
                setup = v["code"].as_str().map(str::to_owned);
                (
                    origin(v["serverOrigin"].as_str().unwrap_or_default())?,
                    "create".to_owned(),
                    json!({"platform":"desktop"}),
                )
            } else {
                ensure!(
                    v["format"] == "reze-agent-pairing"
                        && v["version"] == 2
                        && hex(&v["invite"], 64)
                        && hex(&v["groupId"], 32),
                    "Invalid invitation"
                );
                (
                    origin(v["serverOrigin"].as_str().unwrap_or_default())?,
                    format!("{}/join", v["groupId"].as_str().unwrap()),
                    json!({"invite":v["invite"],"platform":"desktop"}),
                )
            }
        }
        other => {
            let host = origin(current["serverOrigin"].as_str().unwrap_or_default())?;
            let (op, body) = match other {
                Action::Invite => ("invite", json!({})),
                Action::Remove(id) => ("remove", json!({"deviceId":id})),
                _ => ("devices", json!({})),
            };
            (host, format!("{group}/{op}"), body)
        }
    };
    let enroll = endpoint == "create" || endpoint.ends_with("/join");
    ensure!(enroll == saved.is_none(), "Unexpected registration");
    let mut req = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(format!("{host}/v2/{endpoint}"))
        .header("Content-Type", "application/json")
        .body(body.to_string());
    if let Some(code) = setup {
        req = req.bearer_auth(code);
    } else if !enroll {
        req = req.bearer_auth(current["deviceKey"].as_str().unwrap_or_default());
    }
    let res = req.send()?;
    ensure!(res.status().is_success(), "Rejected");
    let mut value = read(res)?;
    if enroll {
        ensure!(
            hex(&value["groupId"], 32)
                && hex(&value["connectorKey"], 64)
                && hex(&value["deviceKey"], 64)
                && value["deviceId"].as_str().is_some_and(
                    |s| s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                ),
            "Invalid registration"
        );
        value["serverOrigin"] = host.into();
        value["sharing"] = false.into();
        let file = path()?;
        reze_services::private::directory(file.parent().unwrap())?;
        reze_services::private::write(&file, &value.to_string())?;
        return Ok(json!({"joined":true}));
    }
    if endpoint.ends_with("/invite") {
        ensure!(hex(&value["invite"], 64), "Invalid invitation");
        return Ok(
            json!({"format":"reze-agent-pairing","version":2,"serverOrigin":host,"groupId":group,"invite":value["invite"]}),
        );
    }
    if body["deviceId"] == current["deviceId"] && value["revoked"] == true {
        std::fs::remove_file(path()?)?;
    }
    Ok(value)
}
pub fn share(enabled: bool) -> Result<()> {
    let mut saved = config().ok_or_else(|| anyhow::anyhow!("Not paired"))?;
    saved["sharing"] = enabled.into();
    reze_services::private::write(&path()?, &saved.to_string())?;
    Ok(())
}
pub static ENABLED: AtomicBool = AtomicBool::new(false);
static ONLINE: AtomicBool = AtomicBool::new(false);
pub static INCOMPATIBLE: AtomicBool = AtomicBool::new(false);
pub fn sharing() -> bool {
    ENABLED.load(Ordering::Acquire) && config().is_some_and(|c| c["sharing"] == true)
}
pub fn online() -> bool {
    ONLINE.load(Ordering::Relaxed)
}
pub fn start() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(|| loop {
            if ENABLED.load(Ordering::Acquire) {
                if let Some(c) = config().filter(|v| v["sharing"] == true) {
                    let _ = session(&c);
                }
            }
            ONLINE.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(5));
        });
    });
}
fn session(c: &Value) -> Result<()> {
    let host = origin(c["serverOrigin"].as_str().unwrap_or_default())?;
    let url = reqwest::Url::parse(&host)?;
    ensure!(
        hex(&c["groupId"], 32) && hex(&c["deviceKey"], 64) && c["deviceId"].is_string(),
        "Invalid device"
    );
    let stream = std::net::TcpStream::connect((
        url.host_str().unwrap(),
        url.port_or_known_default().unwrap(),
    ))?;
    stream.set_read_timeout(Some(Duration::from_secs(12)))?;
    stream.set_write_timeout(Some(Duration::from_secs(12)))?;
    let mut req = format!(
        "wss://{}/device?groupId={}&deviceId={}",
        &host[8..],
        c["groupId"].as_str().unwrap(),
        c["deviceId"].as_str().unwrap()
    )
    .into_client_request()?;
    req.headers_mut().insert(
        "Authorization",
        format!("Bearer {}", c["deviceKey"].as_str().unwrap()).parse()?,
    );
    req.headers_mut().insert("X-Reze-Tools", "3".parse()?);
    let limits = tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(150000))
        .max_frame_size(Some(150000));
    let (mut ws, _) = tungstenite::client_tls_with_config(req, stream, Some(limits), None)?;
    if let tungstenite::stream::MaybeTlsStream::Rustls(s) = ws.get_mut() {
        s.sock.set_read_timeout(Some(Duration::from_secs(2)))?;
    }
    let mut download = None;
    let mut ping = std::time::Instant::now();
    let mut heard = ping;
    let valid = || ENABLED.load(Ordering::Acquire) && config().as_ref() == Some(c);
    while valid() && heard.elapsed().as_secs() < 90 {
        if ping.elapsed().as_secs() > 35 {
            ws.send(Message::Ping(Default::default()))?;
            ping = std::time::Instant::now();
        }
        let msg = match ws.read() {
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                continue
            }
            other => other?,
        };
        heard = std::time::Instant::now();
        let Message::Text(raw) = msg else { continue };
        let v: Value = serde_json::from_str(&raw)?;
        if v["type"] == "registered"
            && v["deviceId"] == c["deviceId"]
            && v["groupId"] == c["groupId"]
        {
            INCOMPATIBLE.store(v["protocol"] != 3, Ordering::Relaxed);
            ensure!(v["protocol"] == 3, "Update the relay Worker");
            ONLINE.store(true, Ordering::Relaxed);
            continue;
        }
        ensure!(online() && valid() && v["type"] == "request", "Bad frame");
        let mut reply = json!({"type":"reply","requestId":v["requestId"]});
        if let Ok(mut result) = dispatch(&v, &mut download) {
            super::tools::redact_host_paths(&mut result, 0);
            if result.get("tabId").is_some() && v["tabId"].is_string() {
                result["tabId"] = v["tabId"].clone();
            }
            reply["result"] = result;
        } else {
            reply["error"] = "Request rejected".into()
        }
        let mut raw = reply.to_string();
        if raw.len() > 5 * 1024 * 1024 {
            raw = json!({"type":"reply","requestId":v["requestId"],"error":"Reply too large"})
                .to_string();
        }
        ensure!(valid(), "Response refused");
        ws.send(Message::Text(raw.into()))?;
    }
    Ok(())
}
fn dispatch(
    v: &Value,
    download: &mut Option<super::relay_tools::Download>,
) -> super::Result<Value> {
    let live = super::live::Live::new(&crate::agent_clients::sessions_dir())?;
    let id = v["tabId"].as_str().unwrap_or_default();
    let offset = v["offset"].as_i64().unwrap_or(0);
    match v["action"].as_str().unwrap_or_default() {
        "list_notes" | "search_notes" | "open_note" | "create_note" => {
            super::relay_tools::workspace(v)
        }
        "list_figures" | "get_figure" => super::relay_tools::figure(&live, id, v),
        "export" => {
            let job = super::relay_tools::Download::new(live.note(id)?, v)?;
            let status = job.status();
            *download = Some(job);
            Ok(status)
        }
        "job_status" | "export_chunk" => download
            .as_ref()
            .ok_or_else(|| super::Error::usage("No export"))?
            .read(v),
        "list_tabs" => Ok(live.list_tabs()),
        "read_tab" => live.read(
            id,
            offset,
            v["limit"].as_i64().unwrap_or(8000),
            v.get("heading"),
            v["view"].as_str().unwrap_or("prose"),
        ),
        "search_tab" => live.search(
            id,
            v["query"].as_str().unwrap_or_default(),
            super::source::Search {
                offset,
                limit: v["limit"].as_i64().unwrap_or(20),
                context: v["context"].as_i64().unwrap_or(80),
                whole_word: v["wholeWord"] == true,
                case_sensitive: v["caseSensitive"] == true,
                regex: v["regex"] == true,
                exclude_diagrams: v["excludeDiagrams"] == true,
            },
        ),
        "patch_tab" => live.patch(
            id,
            v["expectedRevision"].as_str().unwrap_or_default(),
            &v["operations"],
        ),
        "get_context" => live.tab_call(id, "get_context", Default::default()),
        "render_tab" => {
            super::relay_tools::check_capture(&live.note(id)?)?;
            live.tab_call(
                id,
                "render_tab",
                super::live::params(json!({"width":v["width"],"imageFormat":v["imageFormat"]})),
            )
        }
        _ => Err(super::Error::usage("Unsupported request")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accept_only_https_origins_and_bounded_files() {
        assert_eq!(
            origin("https://example.org/").unwrap(),
            "https://example.org"
        );
        for bad in [
            "http://example.org",
            "https://name@example.org",
            "https://example.org/path",
            "https://example.org?query",
            "https://example.org#secret",
        ] {
            assert!(origin(bad).is_err());
        }
        assert!(read(format!("{{}}{}", " ".repeat(8191)).as_bytes()).is_err());
    }
}
