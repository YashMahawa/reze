//! Settings › AI agents, as GTK's page and the Mac's: Local MCP (Live Agent
//! Access, each agent's configuration with Copy and Add, the skill) and
//! Cloud MCP (a quick or named Cloudflare tunnel), through the shared
//! reze-services. Every control is drawn by the sheet, as GTK's widgets.
use super::{position, wide, Dialog, Group, Row, SWITCH_WIDTH};
use crate::agent_clients::{self, Client, CLIENTS};
use crate::i18n::tr;
use reze_services::agent_bridge;
use reze_services::agent_setup::{CLOUD_GUIDE, GUIDE_BUTTON, LOCAL_GUIDE};
use reze_services::cloud_mcp::{self, Mode, Status};
use std::cell::{Cell, RefCell};
use std::ptr::null;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub(super) const LOCAL: i32 = 1900;
pub(super) const CLOUD: i32 = 1901;
pub(super) const ACCESS: i32 = 1902;
pub(super) const SKILL: i32 = 1903;
/// One per agent, in `CLIENTS` order.
pub(super) const COPY: i32 = 1910;
pub(super) const ADD: i32 = 1920;
pub(super) const ACTION: i32 = 1930;
pub(super) const LINK_COPY: i32 = 1931;
pub(super) const TOKEN_LINK: i32 = 1932;
pub(super) const PROGRESS: i32 = 1933;
pub(super) const REMOTE: i32 = 1940;
/// Quick tunnel, then Named tunnel: one segmented pair.
pub(super) const QUICK: i32 = 1950;
pub(super) const NAMED: i32 = 1951;
pub(super) const HOST: i32 = 1952;
pub(super) const TUNNEL_TOKEN: i32 = 1953;
pub(super) const TOKEN_SHOW: i32 = 1954;
pub(super) const TOKEN_COPY: i32 = 1955;
pub(super) const TOKEN_NEW: i32 = 1956;
/// GTK's Step-by-step guide: Local MCP's, then Cloud MCP's.
pub(super) const GUIDE_LOCAL: i32 = 1957;
pub(super) const GUIDE_CLOUD: i32 = 1958;
const FIRST: i32 = 1900;
const LAST: i32 = 1960;
/// An Add finished (lparam: a boxed `(usize, Result<String, String>)`).
pub(super) const EVENT: u32 = WM_APP + 42;
/// Puts "Copy" back on a button that said "Copied".
pub(super) const COPIED_TIMER: usize = 0xA6E1;

pub(super) struct Page {
    /// 0: Local MCP, 1: Cloud MCP.
    tab: Cell<u8>,
    token_shown: Cell<bool>,
    copied: RefCell<Vec<i32>>,
}

impl Default for Page {
    fn default() -> Self {
        // The real-machine probe photographs Cloud MCP's named-tunnel
        // fields (host and token), as macOS's REZE_PROBE_CLOUD.
        let probe = std::env::var_os("REZE_PROBE_CLOUD").is_some();
        if probe {
            cloud_mcp::set_mode(Mode::Named);
        }
        Self { tab: Cell::new(u8::from(probe)), token_shown: Cell::new(false), copied: RefCell::new(Vec::new()) }
    }
}

pub(super) fn owns(id: i32) -> bool {
    (FIRST..LAST).contains(&id)
}

pub(super) fn is_switch(id: i32) -> bool {
    matches!(id, ACCESS | TOKEN_LINK)
}

pub(super) fn is_edit(id: i32) -> bool {
    matches!(id, HOST | TUNNEL_TOKEN)
}

/// Whether a pill shows as chosen: the open tab and the tunnel type.
pub(super) fn selected(state: &Dialog, id: i32) -> Option<bool> {
    match id {
        LOCAL | CLOUD => Some((id - LOCAL) as u8 == state.agents.tab.get()),
        QUICK | NAMED => Some((id == NAMED) == (cloud_mcp::mode() == Mode::Named)),
        // Get a link is the page's one filled action; Stop is tonal.
        ACTION => Some(!running(&cloud_mcp::status())),
        _ => None,
    }
}

fn running(status: &Status) -> bool {
    matches!(status, Status::Starting(..) | Status::Online { .. })
}

/// Make the page's controls. `add` creates one owner-drawn or edit control.
pub(super) unsafe fn install(hwnd: HWND, add: &dyn Fn(i32, *const u16, &str, u32) -> HWND) {
    let button = |id, title: &str| add(id, windows_sys::w!("BUTTON"), title, BS_OWNERDRAW as u32);
    let toggle = |id, title: &str, on: bool| {
        let control = button(id, title);
        SetWindowLongPtrW(control, GWLP_USERDATA, isize::from(on));
    };
    button(LOCAL, "Local MCP");
    button(CLOUD, "Cloud MCP");
    toggle(ACCESS, "Live Agent Access", agent_bridge::is_running());
    button(SKILL, "Export skill .zip…");
    for index in 0..CLIENTS.len() as i32 {
        button(COPY + index, "Copy");
        button(ADD + index, "Add");
        button(REMOTE + index, "Copy");
    }
    button(ACTION, "Get a link");
    button(LINK_COPY, "Copy");
    toggle(TOKEN_LINK, "Put the access token in the link", cloud_mcp::token_in_link());
    let progress = button(PROGRESS, "Getting your link…");
    // A bar to read, not a button to tab to.
    SetWindowLongPtrW(progress, GWL_STYLE, GetWindowLongPtrW(progress, GWL_STYLE) & !(WS_TABSTOP as isize));
    button(QUICK, "Quick tunnel");
    button(NAMED, "Named tunnel");
    let host = add(HOST, crate::text_field::class_name(), &cloud_mcp::hostname(), ES_AUTOHSCROLL as u32);
    SendMessageW(host, 0x1501, 0, wide(tr("Public hostname, e.g. notes.example.com")).as_ptr() as isize);
    let token = add(TUNNEL_TOKEN, crate::text_field::class_name(), "", (ES_AUTOHSCROLL | ES_PASSWORD) as u32);
    token_cue(token);
    button(TOKEN_SHOW, "Show");
    button(TOKEN_COPY, "Copy");
    button(TOKEN_NEW, "Replace token");
    button(GUIDE_LOCAL, GUIDE_BUTTON);
    button(GUIDE_CLOUD, GUIDE_BUTTON);
    // The real-machine probe photographs the guide over its page.
    if std::env::var_os("REZE_PROBE_GUIDE").is_some() {
        let guide = if std::env::var_os("REZE_PROBE_CLOUD").is_some() { GUIDE_CLOUD } else { GUIDE_LOCAL };
        PostMessageW(hwnd, WM_COMMAND, guide as usize, 0);
    }
    // The page follows the link while Settings is open.
    let dialog = hwnd as isize;
    cloud_mcp::subscribe(move |_| {
        let hwnd = dialog as HWND;
        if IsWindow(hwnd) == 0 {
            return false;
        }
        if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog).as_ref() {
            refresh(hwnd, state);
        }
        true
    });
}

unsafe fn token_cue(control: HWND) {
    let cue = if cloud_mcp::has_tunnel_token() {
        tr("Tunnel token saved; paste to replace")
    } else {
        tr("Tunnel token from the Cloudflare dashboard")
    };
    SendMessageW(control, 0x1501, 0, wide(cue).as_ptr() as isize);
}

/// The page as GTK lays it out, for the open tab and the link's state.
pub(super) fn model(state: &Dialog) -> (String, Vec<Group>) {
    // GTK's full-width connected group.
    let tabs = Row::new("", "").line(&[(LOCAL, 0, 44), (CLOUD, 0, 44)]);
    if state.agents.tab.get() == 0 {
        let command = Row::new(
            "MCP command",
            &agent_clients::launcher_path().map_or_else(
                || tr("The shared Reze agent CLI is missing beside this app.").to_owned(),
                |path| path.display().to_string(),
            ),
        );
        let clients: Vec<Row> = CLIENTS
            .iter()
            .enumerate()
            .map(|(index, client)| {
                let mut row = Row::new("", "");
                row.label = client.name().to_owned();
                row.help = agent_clients::config_path_hint(*client);
                row.rights(&[(ADD + index as i32, 96), (COPY + index as i32, 96)])
            })
            .collect();
        return (
            tr("Let AI agents read and edit the notes open in Reze through its MCP server: on this computer, or from the web through your own Cloudflare tunnel.").to_owned(),
            vec![
                Group {
                    heading: "",
                    rows: vec![
                        tabs,
                        Row::new("Live Agent Access", "Share open tabs with MCP clients configured for Reze")
                            .right(ACCESS, SWITCH_WIDTH),
                        command,
                    ],
                },
                Group {
                    heading: "Connect an agent",
                    rows: std::iter::once(Row::new(LOCAL_GUIDE.title, "").right(GUIDE_LOCAL, 190)).chain(clients).collect(),
                },
                Group {
                    heading: "",
                    rows: vec![Row::new(
                        "Reze skill",
                        "Teaches agents to write Reze notes, diagrams and slides, with its example images. Upload the .zip in Claude (Settings › Capabilities › Skills) or unzip it into ~/.codex/skills.",
                    )
                    .right(SKILL, 200)],
                },
            ],
        );
    }

    let snapshot = cloud_mcp::snapshot_for_settings();
    let named = snapshot.mode == Mode::Named;
    let status = &snapshot.status;
    let (title, detail) = match status {
        Status::Off => (
            tr(if named { "Named tunnel" } else { "Quick link" }).to_owned(),
            match &snapshot.expired_quick_url {
                Some(url) if !named => tr("Your last link ({host}) stopped working when Reze quit. Quick links change every time: get a new one and give it to your agents.")
                    .replace("{host}", url.trim_start_matches("https://")),
                _ if named && snapshot.hostname.trim().is_empty() => tr("Add the tunnel’s hostname and token below.").to_owned(),
                _ if named => tr("Publishes this computer at {host}.").replace("{host}", &snapshot.hostname),
                _ => tr("Get a public MCP link in a few seconds. No account needed.").to_owned(),
            },
        ),
        Status::Starting(step, _) => (tr("Getting your link…").to_owned(), step.clone()),
        Status::Online { url } => (
            tr("Online").to_owned(),
            if named {
                tr("Agents can reach the notes open here at {host}.")
                    .replace("{host}", url.trim_start_matches("https://").trim_end_matches("/mcp"))
            } else {
                tr("Agents can reach the notes open here until you press Stop or quit Reze.").to_owned()
            },
        ),
        Status::Failed(reason) => (tr("Could not get a link").to_owned(), reason.clone()),
    };
    let mut hero = Row::new("", "");
    hero.label = title;
    hero.help = detail;
    let mut hero = hero.right(ACTION, 150);
    if matches!(status, Status::Starting(..)) {
        hero = hero.line(&[(PROGRESS, 0, 6)]);
    }
    let mut first = vec![tabs, hero];
    if let Status::Online { url } = status {
        let mut link = Row::new("", "");
        link.label = cloud_mcp::share_link(url);
        link.help = tr(if named {
            "This address stays the same. Keep the link private: it can read and edit your open notes."
        } else if snapshot.token_in_link {
            "Paste it as a custom connector in claude.ai or ChatGPT, or copy a config below. It contains your token, so keep it private. The address changes each time you get a link and ends when Reze quits."
        } else {
            "This link alone is refused: agents must send the token, which the configs below include. The address changes each time you get a link and ends when Reze quits."
        })
        .to_owned();
        first.push(link.right(LINK_COPY, 110));
    }
    first.push(
        Row::new(
            "Put the access token in the link",
            "A quick link is public, so every request must carry your private token. In the link it works with claude.ai and ChatGPT; turned off, only the configs below send it, as a header.",
        )
        .right(TOKEN_LINK, SWITCH_WIDTH),
    );
    let remote: Vec<Row> = CLIENTS
        .iter()
        .enumerate()
        .map(|(index, client)| {
            let mut row = Row::new("", "");
            row.label = client.name().to_owned();
            row.help = match client {
                Client::ClaudeDesktop => tr("Claude Desktop and claude.ai: Settings › Connectors › Add custom connector, then paste the connector URL").to_owned(),
                _ => agent_clients::config_path_hint(*client),
            };
            row.right(REMOTE + index as i32, 96)
        })
        .collect();
    let mut tunnel = Row::new("Tunnel", "");
    tunnel.help = if named {
        tr("Your own domain on a free Cloudflare account: a stable address. Point the tunnel’s public hostname at http://localhost:{port}.")
            .replace("{port}", &cloud_mcp::NAMED_PORT.to_string())
    } else {
        tr("Free, no account. A new trycloudflare.com address each time you turn Cloud MCP on, so agents need the new address.").to_owned()
    };
    let mut tunnel = tunnel.line(&[(QUICK, 0, 40), (NAMED, 0, 40)]);
    if named {
        tunnel = tunnel.line(&[(HOST, 0, 40)]).line(&[(TUNNEL_TOKEN, 0, 40)]);
    }
    let mut tool = Row::new("", "");
    tool.label = "cloudflared".to_owned();
    tool.help = cloud_mcp::cloudflared().map_or_else(
        || tr("Not installed yet. Get a link downloads Cloudflare’s official build into Reze’s folder, no sudo needed.").to_owned(),
        |path| path.display().to_string(),
    );
    let mut token = Row::new("Access token", "");
    token.help = if state.agents.token_shown.get() {
        cloud_mcp::token().unwrap_or_default()
    } else {
        "••••••••••••••••".to_owned()
    };
    (
        tr("Reach the notes open here from claude.ai, ChatGPT or an agent on another computer. Press Get a link: Reze opens a free Cloudflare quick tunnel on this computer, with no account and no Reze server.").to_owned(),
        vec![
            Group { heading: "", rows: first },
            Group {
                heading: "Connect an agent",
                rows: std::iter::once(Row::new(CLOUD_GUIDE.title, "").right(GUIDE_CLOUD, 190)).chain(remote).collect(),
            },
            Group {
                heading: "Advanced: use a named tunnel",
                rows: vec![
                    tunnel,
                    tool,
                    token.rights(&[(TOKEN_SHOW, 96), (TOKEN_COPY, 96)]),
                    Row::new("New token", "Every agent that has the old token or connector URL loses access.").right(TOKEN_NEW, 170),
                ],
            },
        ],
    )
}

/// Captions and availability for the link's state, then the layout.
pub(super) unsafe fn refresh(hwnd: HWND, state: &Dialog) {
    let status = cloud_mcp::status();
    let named = cloud_mcp::mode() == Mode::Named;
    let action = match (running(&status), named, &status) {
        (true, ..) => "Stop",
        (false, _, Status::Failed(_)) => "Try again",
        (false, true, _) => "Start tunnel",
        (false, false, _) => "Get a link",
    };
    caption(hwnd, ACTION, tr(action));
    let online = matches!(status, Status::Online { .. });
    let token_in_link = cloud_mcp::token_in_link();
    for (index, client) in CLIENTS.iter().enumerate() {
        // The connector form needs the token in the link.
        let usable = online && !(*client == Client::ClaudeDesktop && !token_in_link);
        EnableWindow(GetDlgItem(hwnd, REMOTE + index as i32), i32::from(usable));
        let local = agent_clients::launcher_path().is_some();
        EnableWindow(GetDlgItem(hwnd, COPY + index as i32), i32::from(local));
        // Add needs the agent CLI too (as GTK's); after an Add it stays as set.
        if !local {
            EnableWindow(GetDlgItem(hwnd, ADD + index as i32), 0);
        }
    }
    caption(hwnd, TOKEN_SHOW, tr(if state.agents.token_shown.get() { "Hide" } else { "Show" }));
    for (id, on) in [(ACCESS, agent_bridge::is_running()), (TOKEN_LINK, token_in_link)] {
        let control = GetDlgItem(hwnd, id);
        SetWindowLongPtrW(control, GWLP_USERDATA, isize::from(on));
    }
    for id in FIRST..LAST {
        InvalidateRect(GetDlgItem(hwnd, id), null(), 0);
    }
    position(hwnd);
}

unsafe fn caption(hwnd: HWND, id: i32, text: &str) {
    SetWindowTextW(GetDlgItem(hwnd, id), wide(text).as_ptr());
}

unsafe fn text_of(hwnd: HWND, id: i32) -> String {
    let control = GetDlgItem(hwnd, id);
    let mut buffer = vec![0u16; GetWindowTextLengthW(control).max(0) as usize + 1];
    let length = GetWindowTextW(control, buffer.as_mut_ptr(), buffer.len() as i32);
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

/// Put `text` on the clipboard and say so on the button, as GTK's Copy.
unsafe fn copy(hwnd: HWND, state: &Dialog, id: i32, text: Option<String>) {
    let Some(text) = text.filter(|text| !text.is_empty()) else { return };
    if !crate::clipboard::write_text(hwnd, &text) {
        crate::notice::tell(hwnd, tr("Could not open the clipboard."));
        return;
    }
    caption(hwnd, id, tr("Copied"));
    InvalidateRect(GetDlgItem(hwnd, id), null(), 0);
    state.agents.copied.borrow_mut().push(id);
    SetTimer(hwnd, COPIED_TIMER, 1600, None);
}

/// `COPIED_TIMER`: the buttons say Copy again.
pub(super) unsafe fn copied_done(hwnd: HWND, state: &Dialog) {
    KillTimer(hwnd, COPIED_TIMER);
    for id in state.agents.copied.borrow_mut().drain(..) {
        caption(hwnd, id, tr("Copy"));
        InvalidateRect(GetDlgItem(hwnd, id), null(), 0);
    }
}

/// A click (or a field losing focus) on the page.
pub(super) unsafe fn command(hwnd: HWND, state: &Dialog, id: i32, code: u32) {
    if is_edit(id) {
        if code == EN_KILLFOCUS {
            field_done(hwnd, id);
        }
        return;
    }
    if code != BN_CLICKED && code != BN_DOUBLECLICKED {
        return;
    }
    let client = |base: i32| CLIENTS.get((id - base) as usize).copied();
    match id {
        GUIDE_LOCAL | GUIDE_CLOUD => {
            let style = state.style.get();
            crate::guide::show(
                hwnd,
                if id == GUIDE_CLOUD { &CLOUD_GUIDE } else { &LOCAL_GUIDE },
                crate::repair::Style {
                    background: style.background,
                    surface: style.card,
                    text: style.text,
                    accent: style.accent,
                    on_accent: style.on_accent,
                    font: style.font,
                },
            );
        }
        LOCAL | CLOUD => {
            state.agents.tab.set((id - LOCAL) as u8);
            state.scroll.set(0);
            refresh(hwnd, state);
        }
        ACCESS => {
            let on = !agent_bridge::is_running();
            if let Err(error) = crate::platform::services::access_switched(on) {
                crate::notice::tell(hwnd, &error);
            }
            refresh(hwnd, state);
        }
        SKILL => {
            if let Some(path) = crate::platform::file_dialog(hwnd, true, "Reze skill\0*.zip\0\0", "zip") {
                let message = match agent_clients::export_skill(&path) {
                    Ok(()) => format!("Exported {}", path.file_name().unwrap_or_default().to_string_lossy()),
                    Err(error) => error,
                };
                crate::notice::tell(hwnd, &message);
            }
        }
        _ if (COPY..COPY + CLIENTS.len() as i32).contains(&id) => {
            if let Some(client) = client(COPY) {
                copy(hwnd, state, id, agent_clients::config_text(client));
            }
        }
        _ if (ADD..ADD + CLIENTS.len() as i32).contains(&id) => {
            let Some(client) = client(ADD) else { return };
            let index = (id - ADD) as usize;
            EnableWindow(GetDlgItem(hwnd, id), 0);
            let dialog = hwnd as isize;
            // The agent tools start Python: never on the window thread.
            std::thread::spawn(move || {
                let result = Box::into_raw(Box::new((index, agent_clients::add(client))));
                if PostMessageW(dialog as HWND, EVENT, 0, result as isize) == 0 {
                    drop(Box::from_raw(result));
                }
            });
        }
        ACTION => {
            if running(&cloud_mcp::status()) {
                cloud_mcp::stop_by_user();
            } else {
                cloud_mcp::start();
            }
            refresh(hwnd, state);
        }
        LINK_COPY => {
            if let Status::Online { url } = cloud_mcp::status() {
                copy(hwnd, state, id, Some(cloud_mcp::share_link(&url)));
            }
        }
        TOKEN_LINK => {
            cloud_mcp::set_token_in_link(!cloud_mcp::token_in_link());
            // The server accepts the in-link token only when started with it.
            if running(&cloud_mcp::status()) {
                cloud_mcp::start();
            }
            refresh(hwnd, state);
        }
        _ if (REMOTE..REMOTE + CLIENTS.len() as i32).contains(&id) => {
            let Some(client) = client(REMOTE) else { return };
            if let (Status::Online { url }, Ok(token)) = (cloud_mcp::status(), cloud_mcp::token()) {
                copy(hwnd, state, id, Some(agent_clients::remote_config(client, &url, &token)));
            }
        }
        QUICK | NAMED => {
            let mode = if id == NAMED { Mode::Named } else { Mode::Quick };
            if cloud_mcp::mode() != mode {
                cloud_mcp::set_mode(mode);
                cloud_mcp::stop_by_user();
            }
            refresh(hwnd, state);
        }
        TOKEN_SHOW => {
            state.agents.token_shown.set(!state.agents.token_shown.get());
            refresh(hwnd, state);
        }
        TOKEN_COPY => copy(hwnd, state, id, cloud_mcp::token().ok()),
        TOKEN_NEW => match cloud_mcp::new_token() {
            Ok(_) => {
                state.agents.token_shown.set(false);
                crate::notice::tell(hwnd, tr("Made a new token. Update your agents’ configurations."));
                if running(&cloud_mcp::status()) {
                    cloud_mcp::start();
                }
                refresh(hwnd, state);
            }
            Err(error) => crate::notice::tell(hwnd, &tr("Could not make a new token: {error}").replace("{error}", &error.to_string())),
        },
        _ => {}
    }
}

/// Enter in a field, or leaving it: keep what was typed.
pub(super) unsafe fn field_done(hwnd: HWND, id: i32) {
    match id {
        HOST => {
            let text = text_of(hwnd, HOST);
            let value = text.trim().trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase();
            if value != cloud_mcp::hostname() && (value.is_empty() || cloud_mcp::valid_hostname(&value)) {
                cloud_mcp::set_hostname(&value);
            }
        }
        TUNNEL_TOKEN => {
            let text = text_of(hwnd, TUNNEL_TOKEN);
            if text.trim().is_empty() {
                return;
            }
            match cloud_mcp::set_tunnel_token(&text) {
                Ok(()) => {
                    caption(hwnd, TUNNEL_TOKEN, "");
                    token_cue(GetDlgItem(hwnd, TUNNEL_TOKEN));
                    crate::notice::tell(hwnd, tr("Saved the tunnel token."));
                }
                Err(error) => crate::notice::tell(hwnd, &tr("Could not save the tunnel token: {error}").replace("{error}", &error.to_string())),
            }
        }
        _ => {}
    }
}

/// `EVENT`: an Add finished.
pub(super) unsafe fn added(hwnd: HWND, state: &Dialog, event: (usize, Result<String, String>)) {
    let (index, result) = event;
    let id = ADD + index as i32;
    EnableWindow(GetDlgItem(hwnd, id), 1);
    match result {
        Ok(_) => caption(hwnd, id, tr("Added")),
        Err(error) => {
            caption(hwnd, id, tr("Add"));
            crate::notice::tell(hwnd, &error);
        }
    }
    InvalidateRect(GetDlgItem(hwnd, id), null(), 0);
    let _ = state;
}

/// The progress bar under "Getting your link…": GTK's thin accent bar.
pub(super) unsafe fn progress_fraction() -> f32 {
    match cloud_mcp::status() {
        Status::Starting(_, Some(fraction)) => fraction.clamp(0.0, 1.0) as f32,
        _ => 0.3,
    }
}
