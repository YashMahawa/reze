//! Settings › AI agents, as GTK's `agent_setup.rs`: connect Claude, Codex,
//! Antigravity, Gemini CLI and Cursor to the notes open in Reze, locally
//! (Live Agent Access and the `reze` MCP server) or from the cloud (the same
//! server behind a Cloudflare tunnel), with one-click Add, configs to copy,
//! step-by-step guides and the skill .zip. Commands run off the UI thread.

use crate::agent_cli::relay::{self, Action as RelayAction};
use crate::a11y::Named;
use crate::i18n::UiLayout;
use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, ClickEvent, Context, FontWeight, IntoElement, SharedString, Window};
use reze_services::agent_setup::{self, Guide, CLOUD_GUIDE, GUIDE_BUTTON, LOCAL_GUIDE};
use reze_services::cloud_mcp::{self, Mode, Status};

use crate::agent_clients::{Client, CLIENTS};
use crate::i18n::{tr, trf};
use crate::focus_ring::KeyFocus;
use crate::palette::Palette;
use crate::text_field::{FieldEvent, TextField};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabKind {
    Local,
    Cloud,
}

pub struct AgentsPage {
    pub palette: Palette,
    tab: TabKind,
    tabs_group: crate::connected::State,
    launcher: Option<String>,
    added: HashSet<&'static str>,
    adding: HashSet<&'static str>,
    copied: Option<(SharedString, Instant)>,
    guide: Option<TabKind>,
    message: Option<SharedString>,
    status: Status,
    token_shown: bool,
    advanced: bool,
    relay_host: gpui::Entity<TextField>,
    relay_busy: bool,
    devices: Vec<serde_json::Value>,
    invitation: Option<(String, Instant)>,
    removing: Option<String>,
    host: gpui::Entity<TextField>,
    _host_events: gpui::Subscription,
    tunnel_token: gpui::Entity<TextField>,
    tunnel_token_shown: bool,
    _token_events: gpui::Subscription,
    /// Set on the first draw, which has the window a blur needs.
    token_blur: Option<gpui::Subscription>,
}

fn token_placeholder() -> &'static str {
    tr(if cloud_mcp::has_tunnel_token() { "Tunnel token saved; paste to replace" } else { "Tunnel token from the Cloudflare dashboard" })
}

fn short(path: &str) -> String {
    let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    match path.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

impl AgentsPage {
    pub fn new(palette: Palette, cx: &mut Context<Self>) -> Self {
        let host = cx.new(|cx| TextField::new(tr("Public hostname, e.g. notes.example.com"), cx));
        host.update(cx, |field, cx| {
            field.set_colors(palette.text, palette.muted, palette.primary);
            field.show_text(&cloud_mcp::hostname(), cx);
        });
        let events = cx.subscribe(&host, |page: &mut Self, _, event: &FieldEvent, cx| {
            if let FieldEvent::Changed(text) = event {
                let value = text.trim().trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase();
                cloud_mcp::set_hostname(&value);
                page.message = (!value.is_empty() && !cloud_mcp::valid_hostname(&value)).then(|| tr("Use a hostname like notes.example.com.").into());
                cx.notify();
            }
        });
        let tunnel_token = cx.new(|cx| TextField::new(token_placeholder(), cx));
        tunnel_token.update(cx, |field, cx| {
            field.set_colors(palette.text, palette.muted, palette.primary);
            field.set_masked(true, cx);
        });
        let token_events = cx.subscribe(&tunnel_token, |page: &mut Self, _, event: &FieldEvent, cx| {
            if let FieldEvent::Submit { .. } = event {
                page.save_tunnel_token(cx);
            }
        });
        // Follow the tunnel's progress while the page lives.
        let weak = cx.entity().downgrade();
        cloud_mcp::subscribe(move |status| {
            let status = status.clone();
            crate::agents::with_app(|cx| {
                weak.update(cx, |page, cx| {
                    page.status = status;
                    cx.notify();
                })
                .is_ok()
            })
            .unwrap_or(false)
        });
        let mut page = Self {
            relay_host: cx.new(|cx| { let mut field = TextField::new("https://your-worker.workers.dev", cx); field.set_colors(palette.text, palette.muted, palette.primary); field }),
            relay_busy: false, devices: vec![], invitation: None, removing: None,
            palette,
            tab: TabKind::Local,
            tabs_group: Default::default(),
            launcher: crate::agent_clients::launcher_found(),
            added: HashSet::new(),
            adding: HashSet::new(),
            copied: None,
            guide: None,
            message: None,
            status: cloud_mcp::status(),
            token_shown: false,
            advanced: cloud_mcp::mode() == Mode::Named,
            host,
            _host_events: events,
            tunnel_token,
            tunnel_token_shown: false,
            _token_events: token_events,
            token_blur: None,
        };
        page.probe(cx);
        page
    }

    fn probe(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let added: Vec<_> = cx.background_executor().spawn(async move {
                CLIENTS.into_iter().filter(|&client| crate::agent_clients::installed(client)).map(|client| client.key()).collect()
            }).await;
            let _ = this.update(cx, |page, cx| {
                page.added.extend(added);
                cx.notify();
            });
        }).detach();
    }

    fn copy(&mut self, id: SharedString, text: Option<String>, cx: &mut Context<Self>) {
        let Some(text) = text else { return };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.copied = Some((id, Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    fn add(&mut self, client: Client, cx: &mut Context<Self>) {
        if !self.adding.insert(client.key()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let outcome = cx.background_executor().spawn(async move { crate::agent_clients::add(client) }).await;
            let _ = this.update(cx, |page, cx| {
                page.adding.remove(client.key());
                match outcome {
                    Ok(message) => {
                        page.added.insert(client.key());
                        page.message = Some(message.into());
                    }
                    Err(error) => page.message = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn export_skill(&mut self, cx: &mut Context<Self>) {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into());
        let chosen = cx.prompt_for_new_path(&home, Some("reze-skill.zip"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = chosen.await else { return };
            if path.extension().is_none_or(|ext| !ext.eq_ignore_ascii_case("zip")) {
                path.set_extension("zip");
            }
            let result = crate::agent_clients::export_skill(&path);
            let _ = this.update(cx, |page, cx| {
                page.message = Some(match result {
                    Ok(()) => trf("Exported the skill to {file}", &[("file", &short(&path.display().to_string()))]).into(),
                    Err(error) => error.into(),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn switch_live(&mut self, cx: &mut Context<Self>) {
        let on = !reze_services::agent_bridge::is_running();
        if let Err(error) = crate::agents::access_switched(on) {
            self.message = Some(error.into());
        }
        cx.notify();
    }

    /// Enter or leaving the field saves what was typed, as GTK's.
    fn save_tunnel_token(&mut self, cx: &mut Context<Self>) {
        let text = self.tunnel_token.read(cx).text.clone();
        if text.trim().is_empty() {
            return;
        }
        self.message = Some(match cloud_mcp::set_tunnel_token(&text) {
            Ok(()) => {
                self.tunnel_token.update(cx, |field, cx| {
                    field.show_text("", cx);
                    field.set_placeholder(token_placeholder(), cx);
                });
                tr("Saved the tunnel token.").into()
            }
            Err(error) => trf("Could not save the tunnel token: {error}", &[("error", &error.to_string())]).into(),
        });
        cx.notify();
    }

    // ---- Pieces ---------------------------------------------------------------

    fn pill(&self, id: impl Into<SharedString>, label: impl Into<SharedString>, enabled: bool, primary: bool, on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let p = &self.palette;
        let (fill, ink) = if primary { (p.primary, p.on_primary) } else { (p.secondary_container, p.on_secondary_container) };
        let label: SharedString = label.into();
        div()
            .id(id.into())
            .named(gpui::Role::Button, label.clone())
            .h(px(36.0))
            .px(px(16.0))
            .ui_row()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(fill)
            .text_color(ink)
            .text_size(crate::theme::ui(crate::theme::LABEL))
            .font_weight(FontWeight(600.0))
            .when(!enabled, |d| d.opacity(0.45))
            .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.9)).key_focus(p.primary).on_click(cx.listener(move |page, _: &ClickEvent, window, cx| on(page, window, cx))))
            .child(label)
    }

    fn copy_pill(&self, id: &str, text: impl Fn() -> Option<String> + 'static, enabled: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let id = SharedString::from(id.to_owned());
        let done = self.copied.as_ref().is_some_and(|(copied, at)| *copied == id && at.elapsed() < Duration::from_millis(1500));
        let key = id.clone();
        self.pill(id, tr(if done { "Copied" } else { "Copy" }), enabled, false, move |page, _, cx| page.copy(key.clone(), text(), cx), cx)
    }

    fn toggle(&self, id: &'static str, on: bool, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let p = &self.palette;
        let label = tr(if id == "relay-sharing" { "Share open tabs" } else if id == "live-access" { "Live Agent Access" } else { "Put the access token in the link" });
        div()
            .id(id)
            .named(gpui::Role::Switch, label)
            .aria_toggled(gpui::Toggled::from(on))
            .w(px(52.0))
            .h(px(32.0))
            .flex_none()
            .rounded_full()
            .px(px(if on { 4.0 } else { 6.0 }))
            .ui_row()
            .items_center()
            .cursor_pointer()
            .when(on, |d| d.bg(p.primary).justify_end())
            // Off: an outlined track and a smaller handle, as the other switches.
            .when(!on, |d| d.border_2().border_color(p.muted).justify_start())
            .child(div().size(px(if on { 24.0 } else { 16.0 })).rounded_full().bg(if on { p.on_primary } else { p.muted }))
            .key_focus(p.primary)
            .on_click(cx.listener(move |page, _: &ClickEvent, window, cx| act(page, window, cx)))
    }

    fn dot(&self, state: &str) -> gpui::Div {
        let color = match state {
            "on" => gpui::hsla(0.36, 0.6, 0.48, 1.0),
            "busy" => gpui::hsla(0.12, 0.85, 0.55, 1.0),
            "error" => gpui::hsla(0.0, 0.7, 0.58, 1.0),
            _ => Palette::alpha(self.palette.text, 0.3),
        };
        div().size(px(10.0)).flex_none().rounded_full().bg(color)
    }

    fn text_block(&self, title: impl Into<SharedString>, detail: impl Into<SharedString>) -> gpui::Div {
        div()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(div().font_weight(FontWeight(600.0)).child(title.into()))
            .child(div().text_size(crate::theme::ui(crate::theme::CAPTION)).text_color(self.palette.muted).child(detail.into()))
    }

    fn card(&self) -> gpui::Div {
        div().w_full().flex().flex_col().gap(px(14.0)).p(px(18.0)).rounded(px(18.0)).bg(self.palette.surface_mid())
    }

    fn row(&self) -> gpui::Div {
        div().w_full().ui_row().items_center().gap(px(12.0))
    }

    fn guide(&self, guide: &'static Guide, kind: TabKind, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = self.palette.clone();
        let open = self.guide == Some(kind);
        let button = self.pill(if kind == TabKind::Local { "guide-local" } else { "guide-cloud" }, tr(GUIDE_BUTTON), true, false, move |page, _, cx| {
            page.guide = if page.guide == Some(kind) { None } else { Some(kind) };
            cx.notify();
        }, cx);
        if !open {
            return div().ui_row().child(button).into_any_element();
        }
        let (title, steps) = guide.localized(&|text| crate::i18n::tr_dynamic(text));
        let mut body = div().flex().flex_col().gap(px(12.0)).child(div().font_weight(FontWeight(700.0)).child(title));
        for (index, (text, commands)) in steps.into_iter().enumerate() {
            let mut column = div().flex_1().flex().flex_col().gap(px(6.0)).child(text);
            for (at, command) in commands.into_iter().enumerate() {
                // GPUI text can't be selected, so each command copies.
                let id = format!("guide-{}-{index}-{at}", if kind == TabKind::Local { "local" } else { "cloud" });
                let text = command.clone();
                column = column.child(
                    self.row()
                        .child(div().flex_1().min_w(px(0.0)).px(px(10.0)).py(px(6.0)).rounded(px(8.0)).bg(Palette::alpha(p.text, 0.06)).font_family(crate::fonts::MONO).font_features(gpui::FontFeatures::disable_ligatures()).text_size(crate::theme::ui(crate::theme::CAPTION)).child(command))
                        .child(self.copy_pill(&id, move || Some(text.clone()), true, cx)),
                );
            }
            body = body.child(
                div()
                    .ui_row()
                    .gap(px(12.0))
                    .child(div().size(px(24.0)).flex_none().rounded_full().bg(p.primary_container).text_color(p.on_primary_container).ui_row().items_center().justify_center().text_size(crate::theme::ui(crate::theme::CAPTION)).font_weight(FontWeight(700.0)).child((index + 1).to_string()))
                    .child(column),
            );
        }
        div().flex().flex_col().gap(px(10.0)).items_start().child(button).child(div().w_full().p(px(16.0)).rounded(px(18.0)).bg(p.surface_high).border_1().border_color(Palette::alpha(p.text, 0.12)).child(body)).into_any_element()
    }

    // ---- Tabs -----------------------------------------------------------------

    fn local(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = self.palette.clone();
        let running = reze_services::agent_bridge::is_running();
        let command_detail = match &self.launcher {
            Some(path) => format!("{path} --live-mcp\n{}", tr("MCP runtime ready.")),
            None => tr("Not found.").to_owned(),
        };
        let status = self
            .card()
            .child(self.row().child(self.dot(if running { "on" } else { "off" })).child(self.text_block(tr("Live Agent Access"), tr("Share open tabs with MCP clients configured for Reze"))).child(self.toggle("live-access", running, |page, _, cx| page.switch_live(cx), cx)))
            // Monospaced and unjoined: "--live-mcp" must not read as a dash.
            .child(self.row().child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().font_weight(FontWeight(600.0)).child(tr("MCP command")))
                    .child(div().font_family(crate::fonts::MONO).font_features(gpui::FontFeatures::disable_ligatures()).text_size(crate::theme::ui(crate::theme::CAPTION)).text_color(p.muted).child(command_detail)),
            ));
        let have = self.launcher.is_some();
        let mut agents = self.card();
        for client in CLIENTS {
            let added = self.added.contains(client.key());
            let busy = self.adding.contains(client.key());
            let label = if added { tr("Added") } else { tr("Add") };
            agents = agents.child(
                self.row()
                    .child(self.text_block(client.name(), crate::agent_clients::config_path_hint(client)))
                    .child(self.pill(SharedString::from(format!("add-{}", client.key())), label, have && !added && !busy, false, move |page, _, cx| page.add(client, cx), cx))
                    .child(self.copy_pill(&format!("copy-local-{}", client.key()), move || crate::agent_clients::config_text(client), have, cx)),
            );
        }
        let skill = self.card().child(
            self.row()
                .child(self.text_block(tr("Reze skill"), tr("Teaches agents to write Reze notes, diagrams and slides, with its example images. Upload the .zip in Claude (Settings › Capabilities › Skills) or unzip it into ~/.codex/skills.")))
                .child(self.pill("export-skill", tr("Export skill .zip…"), true, false, |page, _, cx| page.export_skill(cx), cx)),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(status)
            .child(self.row().child(div().flex_1().font_weight(FontWeight(600.0)).child(tr("Connect an agent"))))
            .child(self.guide(&LOCAL_GUIDE, TabKind::Local, cx))
            .child(agents)
            .child(skill)
            .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(trf("MCP clients find this session in {folder}.", &[("folder", &short(&crate::agent_clients::sessions_dir().display().to_string()))])))
            .into_any_element()
    }

    fn cloud(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = self.palette.clone();
        let named = cloud_mcp::mode() == Mode::Named;
        let status = self.status.clone();
        let (state, title, detail) = match &status {
            Status::Off => (
                "off",
                tr(if named { "Named tunnel" } else { "Quick link" }).to_owned(),
                match cloud_mcp::expired_quick_url() {
                    Some(url) if !named => trf("Your last link ({host}) stopped working when Reze quit. Quick links change every time: get a new one and give it to your agents.", &[("host", url.trim_start_matches("https://"))]),
                    _ if named && cloud_mcp::hostname().trim().is_empty() => tr("Add the tunnel’s hostname and token below.").to_owned(),
                    _ if named => trf("Publishes this computer at {host}.", &[("host", &cloud_mcp::hostname())]),
                    _ => tr("Get a public MCP link in a few seconds. No account needed.").to_owned(),
                },
            ),
            Status::Starting(step, _) => ("busy", tr("Getting your link…").to_owned(), step.clone()),
            Status::Online { url } => (
                "on",
                tr("Online").to_owned(),
                if named {
                    trf("Agents can reach the notes open here at {host}.", &[("host", url.trim_start_matches("https://").trim_end_matches("/mcp"))])
                } else {
                    tr("Agents can reach the notes open here until you press Stop or quit Reze.").to_owned()
                },
            ),
            Status::Failed(reason) => ("error", tr("Could not get a link").to_owned(), crate::i18n::tr_dynamic(reason)),
        };
        let running = matches!(status, Status::Starting(..) | Status::Online { .. });
        let action = match (running, named, &status) {
            (true, ..) => tr("Stop"),
            (false, _, Status::Failed(_)) => tr("Try again"),
            (false, true, _) => tr("Start tunnel"),
            (false, false, _) => tr("Get a link"),
        };
        let mut hero = self.card().child(
            self.row()
                .child(self.dot(state))
                .child(self.text_block(title, detail))
                .child(self.pill("cloud-action", action, true, !running, |page, _, cx| {
                    match cloud_mcp::status() {
                        Status::Off | Status::Failed(_) => cloud_mcp::start(),
                        _ => cloud_mcp::stop_by_user(),
                    }
                    page.status = cloud_mcp::status();
                    cx.notify();
                }, cx)),
        );
        if let Status::Starting(_, fraction) = &status {
            let width = fraction.map_or(0.35, |f| f.clamp(0.02, 1.0)) as f32;
            hero = hero.child(div().w_full().h(px(4.0)).rounded_full().bg(Palette::alpha(p.primary, 0.18)).child(div().h_full().w(gpui::relative(width)).rounded_full().bg(p.primary)));
        }
        if let Status::Online { url } = &status {
            let link = cloud_mcp::share_link(url);
            let note = if named {
                tr("This address stays the same. Keep the link private: it can read and edit your open notes.")
            } else if cloud_mcp::token_in_link() {
                tr("Paste it as a custom connector in claude.ai or ChatGPT, or copy a config below. It contains your token, so keep it private. The address changes each time you get a link and ends when Reze quits.")
            } else {
                tr("This link alone is refused: agents must send the token, which the configs below include. The address changes each time you get a link and ends when Reze quits.")
            };
            let shown = link.clone();
            hero = hero
                .child(self.row().child(div().flex_1().min_w(px(0.0)).px(px(12.0)).py(px(8.0)).rounded(px(10.0)).border_1().border_color(p.outline).truncate().child(shown)).child(self.copy_pill("cloud-link", move || Some(link.clone()), true, cx)))
                .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(note));
        }
        hero = hero.child(
            self.row()
                .child(self.text_block(tr("Put the access token in the link"), tr("A quick link is public, so every request must carry your private token. In the link it works with claude.ai and ChatGPT; turned off, only the configs below send it, as a header.")))
                .child(self.toggle("token-in-link", cloud_mcp::token_in_link(), |page, _, cx| {
                    cloud_mcp::set_token_in_link(!cloud_mcp::token_in_link());
                    // The server accepts the in-link token only when started with it.
                    if matches!(cloud_mcp::status(), Status::Online { .. } | Status::Starting(..)) {
                        cloud_mcp::start();
                    }
                    page.status = cloud_mcp::status();
                    cx.notify();
                }, cx)),
        );
        let online = matches!(status, Status::Online { .. });
        let mut agents = self.card();
        for client in CLIENTS {
            let detail = match client {
                Client::ClaudeDesktop => tr("Claude Desktop and claude.ai: Settings › Connectors › Add custom connector, then paste the connector URL").to_owned(),
                Client::ClaudeCode => tr("Run the copied command in a terminal").to_owned(),
                _ => crate::agent_clients::config_path_hint(client),
            };
            // The connector form needs the token in the link.
            let usable = online && !(client == Client::ClaudeDesktop && !cloud_mcp::token_in_link());
            let mut copy = self.copy_pill(
                &format!("copy-cloud-{}", client.key()),
                move || match (cloud_mcp::status(), cloud_mcp::token()) {
                    (Status::Online { url }, Ok(token)) => Some(crate::agent_clients::remote_config(client, &url, &token)),
                    _ => None,
                },
                usable,
                cx,
            );
            // Say why it is greyed, as GTK's tooltip does.
            if client == Client::ClaudeDesktop && !cloud_mcp::token_in_link() {
                copy = copy.tooltip(|_, cx| cx.new(|_| crate::tooltip::Tooltip(tr("Turn on “Put the access token in the link” for claude.ai and Claude Desktop").into(), 4.0)).into());
            }
            agents = agents.child(self.row().child(self.text_block(client.name(), detail)).child(copy));
        }
        let advanced = self.pill("cloud-advanced", tr("Advanced: use a named tunnel"), true, false, |page, _, cx| {
            page.advanced = !page.advanced;
            cx.notify();
        }, cx);
        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().text_color(p.muted).child(tr("Connect Claude, Codex, Cursor or ChatGPT. Paste the private link into the remote server field.")))
            .child(self.personal(cx))
            .child(hero)
            .child(self.row().child(div().flex_1().font_weight(FontWeight(600.0)).child(tr("Connect an agent"))))
            .child(self.guide(&CLOUD_GUIDE, TabKind::Cloud, cx))
            .child(agents)
            .child(div().ui_row().child(advanced));
        if self.advanced {
            page = page.child(self.advanced_view(cx));
        }
        page.into_any_element()
    }

    fn advanced_view(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = self.palette.clone();
        let mode = cloud_mcp::mode();
        let mut modes = div().ui_row().gap(px(4.0));
        for (choice, label) in [(Mode::Quick, tr("Quick tunnel")), (Mode::Named, tr("Named tunnel"))] {
            let on = choice == mode;
            modes = modes.child(
                div()
                    .id(if choice == Mode::Quick { "mode-quick" } else { "mode-named" })
                    .named(gpui::Role::RadioButton, label)
                    .aria_toggled(gpui::Toggled::from(on))
                    .flex_1()
                    .h(px(40.0))
                    .ui_row()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.primary).text_color(p.on_primary).font_weight(FontWeight(600.0)))
                    .when(!on, |d| d.bg(Palette::alpha(p.text, 0.06)))
                    .child(label)
                    .key_focus(p.primary)
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                        if cloud_mcp::mode() != choice {
                            cloud_mcp::set_mode(choice);
                            cloud_mcp::stop_by_user();
                            page.status = cloud_mcp::status();
                        }
                        cx.notify();
                    })),
            );
        }
        let describe = match mode {
            Mode::Quick => tr("Free, no account. A new trycloudflare.com address each time you turn Cloud MCP on, so agents need the new address.").to_owned(),
            Mode::Named => trf("Your own domain on a free Cloudflare account: a stable address. Point the tunnel’s public hostname at http://localhost:{port}.", &[("port", &cloud_mcp::NAMED_PORT.to_string())]),
        };
        let mut tunnel = self.card().child(div().child(tr("Tunnel"))).child(modes).child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(describe));
        if mode == Mode::Named {
            let peek = self.pill("tunnel-token-peek", tr(if self.tunnel_token_shown { "Hide" } else { "Show" }), true, false, |page, _, cx| {
                page.tunnel_token_shown = !page.tunnel_token_shown;
                let masked = !page.tunnel_token_shown;
                page.tunnel_token.update(cx, |field, cx| field.set_masked(masked, cx));
                cx.notify();
            }, cx);
            tunnel = tunnel
                .child(div().h(px(42.0)).px(px(14.0)).ui_row().items_center().rounded(px(12.0)).border_1().border_color(p.outline).relative().child(self.host.clone()).child(crate::focus_ring::field(&self.host, 12.0, cx)))
                .child(
                    self.row()
                        .child(div().flex_1().min_w(px(0.0)).h(px(42.0)).px(px(14.0)).ui_row().items_center().rounded(px(12.0)).border_1().border_color(p.outline).relative().child(self.tunnel_token.clone()).child(crate::focus_ring::field(&self.tunnel_token, 12.0, cx)))
                        .child(peek),
                );
        }
        let tool = cloud_mcp::cloudflared().map_or_else(
            || tr("Not installed yet. Get a link downloads Cloudflare’s official build into Reze’s folder, no sudo needed.").to_owned(),
            |path| short(&path.display().to_string()),
        );
        tunnel = tunnel.child(self.row().child(self.text_block("cloudflared", tool)));
        let token = if self.token_shown { cloud_mcp::token().unwrap_or_default() } else { "••••••••••••••••".to_owned() };
        let access = self
            .card()
            .child(
                self.row()
                    .child(self.text_block(tr("Access token"), token))
                    .child(self.pill("token-show", tr(if self.token_shown { "Hide" } else { "Show" }), true, false, |page, _, cx| {
                        page.token_shown = !page.token_shown;
                        cx.notify();
                    }, cx))
                    .child(self.copy_pill("token-copy", || cloud_mcp::token().ok(), true, cx)),
            )
            .child(
                self.row()
                    .child(self.text_block(tr("New token"), tr("Every agent that has the old token or connector URL loses access.")))
                    .child(self.pill("token-replace", tr("Replace token"), true, false, |page, _, cx| {
                        page.token_shown = false;
                        page.message = Some(match cloud_mcp::new_token() {
                            Ok(_) => {
                                if matches!(cloud_mcp::status(), Status::Online { .. } | Status::Starting(..)) {
                                    cloud_mcp::start();
                                }
                                tr("Made a new token. Update your agents’ configurations.").into()
                            }
                            Err(error) => trf("Could not make a new token: {error}", &[("error", &error.to_string())]).into(),
                        });
                        cx.notify();
                    }, cx)),
            );
        div().flex().flex_col().gap(px(12.0)).child(tunnel).child(access).into_any_element()
    }
}

impl Render for AgentsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.token_blur.is_none() {
            let focus = gpui::Focusable::focus_handle(self.tunnel_token.read(cx), cx);
            self.token_blur = Some(cx.on_blur(&focus, window, |page, _, cx| page.save_tunnel_token(cx)));
        }
        let p = self.palette.clone();
        let chosen = usize::from(self.tab == TabKind::Cloud);
        let mut tabs = div()
            .ui_row()
            .gap(px(crate::connected::GAP))
            .child(crate::connected::ground(&self.tabs_group, vec![0, 1], chosen, p.secondary_container, p.primary));
        for (index, (kind, label)) in [(TabKind::Local, tr("Local MCP")), (TabKind::Cloud, tr("Cloud MCP"))].into_iter().enumerate() {
            let on = kind == self.tab;
            tabs = tabs.child(
                div()
                    .id(if kind == TabKind::Local { "agents-local" } else { "agents-cloud" })
                    .named(gpui::Role::Tab, label)
                    .aria_selected(on)
                    .flex_1()
                    .h(px(42.0))
                    .ui_row()
                    .items_center()
                    .justify_center()
                    .relative()
                    .map(|d| if on { d.rounded_full() } else { crate::connected::shaped(d, index, 2) })
                    .cursor_pointer()
                    .font_weight(FontWeight(600.0))
                    .when(on, |d| d.text_color(p.on_primary))
                    .when(!on, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.07))))
                    .child(crate::connected::place(&self.tabs_group, index))
                    .child(label)
                    .key_focus(p.primary)
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                        page.tab = kind;
                        page.guide = None;
                        cx.notify();
                    })),
            );
        }
        let body = if self.tab == TabKind::Local { self.local(cx) } else { self.cloud(cx) };
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().text_color(p.muted).child(tr("Let your AI client read and edit open tabs on this computer or across your devices.")))
            .children(self.message.clone().map(|message| div().px(px(14.0)).py(px(10.0)).rounded(px(14.0)).bg(p.secondary_container).text_color(p.on_secondary_container).child(message)))
            .child(tabs)
            .child(body)
    }
}

#[allow(dead_code)]
fn unused(_: &agent_setup::AddOutcome) {}

impl AgentsPage {
    fn relay_action(&mut self, action: RelayAction, cx: &mut Context<Self>) {
        if self.relay_busy {
            return;
        }
        self.relay_busy = true;
        self.removing = None;
        self.invitation = None;
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { relay::manage(action) }).await;
            let _ = this.update(cx, |page, cx| {
                page.relay_busy = false;
                let message = match result {
                    Ok(v) if v["joined"] == true => "Paired. Check the server before turning on sharing.",
                    Ok(v) if v["version"] == 2 => {
                        page.invitation = Some((v.to_string(), Instant::now()));
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(Duration::from_secs(300)).await;
                            let _ = this.update(cx, |_, cx| cx.notify());
                        })
                        .detach();
                        "Scan in Reze or save the file. Use once within five minutes."
                    }
                    Ok(v) if v["forgotten"] == true => {
                        page.devices.clear();
                        "Forgot this connection. Remove the device on the owner too."
                    }
                    Ok(v) if v["revoked"] == true => {
                        page.devices.clear();
                        "Access removed."
                    }
                    Ok(v) => {
                        page.devices = v["devices"].as_array().cloned().unwrap_or_default();
                        "Devices refreshed."
                    }
                    Err(_) => "Could not connect. Check the address or ask for a new pairing file.",
                };
                page.message = Some(message.into());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn personal(&self, cx: &mut Context<Self>) -> gpui::Div {
        let ready = !self.relay_busy;
        let mut card = self.card().child(self.text_block(
            "Your devices",
            "Use your own Reze server to share open tabs. Anyone with the AI link can read and edit them.",
        ));
        let Some(c) = relay::config() else {
            let field = &self.relay_host;
            return card
                .child(
                    div()
                        .h(px(42.))
                        .px(px(14.))
                        .ui_row()
                        .items_center()
                        .rounded(px(12.))
                        .border_1()
                        .border_color(self.palette.outline)
                        .relative()
                        .child(field.clone())
                        .child(crate::focus_ring::field(field, 12., cx)),
                )
                .child(
                    self.row()
                        .child(self.pill(
                            "relay-create",
                            "Set up sharing",
                            ready,
                            true,
                            |page, _, cx| {
                                let raw = page.relay_host.read(cx).text.clone();
                                page.relay_action(RelayAction::Create(raw), cx);
                            },
                            cx,
                        ))
                        .child(self.pill(
                            "relay-join",
                            "Open pairing file",
                            ready,
                            false,
                            |_, _, cx| {
                                let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: false,
                                    prompt: None,
                                });
                                cx.spawn(async move |this, cx| {
                                    let Ok(Ok(Some(mut files))) = paths.await else { return };
                                    if let Some(file) = files.pop() {
                                        let _ = this.update(cx, |page, cx| page.relay_action(RelayAction::Join(file), cx));
                                    }
                                })
                                .detach();
                            },
                            cx,
                        )),
                );
        };
        let link = format!(
            "{}/mcp/{}/{}",
            c["serverOrigin"].as_str().unwrap_or_default(),
            c["groupId"].as_str().unwrap_or_default(),
            c["connectorKey"].as_str().unwrap_or_default()
        );
        let id = c["deviceId"].as_str().unwrap_or_default();
        let owner = c["owner"] == true;
        let sharing = c["sharing"] == true && reze_services::agent_bridge::is_running();
        card = card.child(
            self.row()
                .child(self.text_block("Share open tabs", c["serverOrigin"].as_str().unwrap_or_default().to_string()))
                .child(self.toggle(
                    "relay-sharing",
                    sharing,
                    move |page, _, cx| {
                        if !sharing && !reze_services::agent_bridge::is_running() {
                            page.switch_live(cx);
                        }
                        if relay::share(!sharing && reze_services::agent_bridge::is_running()).is_err() {
                            page.message = Some("Could not save sharing preference.".into());
                        }
                        cx.notify();
                    },
                    cx,
                )),
        );
        card = card
            .child(
                self.row()
                    .child(self.text_block(
                        format!("This computer · {}", id.chars().take(8).collect::<String>()),
                        if relay::online() { "Connected" } else { "Offline" },
                    ))
                    .child(self.pill(
                        "relay-url",
                        "Copy AI link",
                        true,
                        true,
                        move |page, _, cx| page.copy("relay-url".into(), Some(link.clone()), cx),
                        cx,
                    )),
            )
            .child(
                self.row()
                    .child(self.pill(
                        "relay-list",
                        "Refresh devices",
                        ready,
                        false,
                        |page, _, cx| page.relay_action(RelayAction::Devices, cx),
                        cx,
                    ))
                    .when(owner, |row| {
                        row.child(self.pill(
                            "relay-invite",
                            "Add device",
                            ready,
                            false,
                            |page, _, cx| page.relay_action(RelayAction::Invite, cx),
                            cx,
                        ))
                    }),
            );
        if let Some((raw, _)) = self.invitation.as_ref().filter(|(_, at)| at.elapsed().as_secs() < 300) {
            if let Ok(code) = qrcode::QrCode::new(raw.as_bytes()) {
                let n = code.width();
                let pixels = image::GrayImage::from_fn((n as u32 + 8) * 4, (n as u32 + 8) * 4, |x, y| {
                    let (i, j) = (x as usize / 4, y as usize / 4);
                    image::Luma([
                        if i >= 4 && j >= 4 && i < n + 4 && j < n + 4 && code[(i - 4, j - 4)] == qrcode::Color::Dark {
                            0
                        } else {
                            255
                        },
                    ])
                });
                let mut buf = std::io::Cursor::new(Vec::new());
                if pixels.write_to(&mut buf, image::ImageFormat::Png).is_ok() {
                    card = card.child(
                        gpui::img(std::sync::Arc::new(gpui::Image::from_bytes(
                            gpui::ImageFormat::Png,
                            buf.into_inner(),
                        )))
                        .size(px(240.)),
                    );
                }
            }
            let data = raw.clone();
            card = card.child(self.pill(
                "save-invite",
                "Save pairing file",
                true,
                false,
                move |_, _, cx| {
                    let data = data.clone();
                    let path = cx.prompt_for_new_path(std::path::Path::new("."), Some("Reze-pairing.json"));
                    cx.spawn(async move |this, cx| {
                        let Ok(Ok(Some(file))) = path.await else { return };
                        let ok = reze_services::private::write(&file, &data).is_ok();
                        let _ = this.update(cx, |page, cx| {
                            page.message = Some(
                                if ok {
                                    "Pairing file saved."
                                } else {
                                    "Could not save pairing file."
                                }
                                .into(),
                            );
                            cx.notify();
                        });
                    })
                    .detach();
                },
                cx,
            ));
        }
        for d in &self.devices {
            let Some(target) = d["deviceId"].as_str() else { continue };
            let mut row = self.row().child(self.text_block(
                format!(
                    "{} · {}",
                    d["platform"].as_str().unwrap_or("Device"),
                    target.chars().take(8).collect::<String>()
                ),
                if d["connected"] == true { "Online" } else { "Offline" },
            ));
            if owner || target == id {
                let target = target.to_owned();
                let confirm = self.removing.as_ref() == Some(&target);
                let all = owner && target == id;
                let label = match (all, confirm) {
                    (true, true) => "Confirm remove all",
                    (true, false) => "Remove all devices",
                    (false, true) => "Confirm removal",
                    _ => "Remove",
                };
                row = row.child(self.pill(
                    format!("remove-{target}"),
                    label,
                    ready,
                    false,
                    move |page, _, cx| {
                        if confirm {
                            page.relay_action(RelayAction::Remove(target.clone()), cx)
                        } else {
                            page.removing = Some(target.clone());
                            cx.notify();
                        }
                    },
                    cx,
                ));
            }
            card = card.child(row);
        }
        let confirmed = self.removing.as_deref() == Some("forget");
        card.child(self.pill(
            "forget-relay",
            if confirmed {
                "Confirm forget · server access stays active"
            } else {
                "Forget on this computer"
            },
            ready,
            false,
            move |page, _, cx| {
                if confirmed {
                    page.relay_action(RelayAction::Forget, cx)
                } else {
                    page.removing = Some("forget".into());
                    cx.notify();
                }
            },
            cx,
        ))
    }
}
