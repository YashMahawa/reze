//! Settings › AI agents asks one question, "Where is your AI?": on this
//! computer (pick the app, press Add) or somewhere else (get a link, copy
//! it: the paired relay's, or a Cloudflare tunnel's). Everything else waits
//! behind two rows: Your devices (pairing, own server) and Advanced (the
//! skill .zip, guides, configs to copy, tunnel, token). Commands run off the
//! UI thread.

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

/// The part of the page a message belongs to, so it shows where the person
/// just pressed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Main,
    Devices,
    Advanced,
}

pub struct AgentsPage {
    pub palette: Palette,
    tab: TabKind,
    tabs_group: crate::connected::State,
    launcher: Option<String>,
    skilled: HashSet<&'static str>,
    added: HashSet<&'static str>,
    adding: HashSet<&'static str>,
    copied: Option<(SharedString, Instant)>,
    guide: Option<TabKind>,
    message: Option<(Place, SharedString)>,
    status: Status,
    token_shown: bool,
    devices_open: bool,
    advanced: bool,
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

/// The paired relay's private link, and whether this computer shares there.
fn relay_link() -> Option<(String, bool)> {
    let c = relay::config()?;
    let part = |key: &str| c[key].as_str().unwrap_or_default().to_owned();
    let link = format!("{}/mcp/{}/{}", part("serverOrigin"), part("groupId"), part("connectorKey"));
    Some((link, c["sharing"] == true && reze_services::agent_bridge::is_running()))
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
                page.message = (!value.is_empty() && !cloud_mcp::valid_hostname(&value)).then(|| (Place::Advanced, tr("Use a hostname like notes.example.com.").into()));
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
            // Called from this page's own click (Get a link), there is no app to
            // borrow: the click reads the status itself. Dropping the listener
            // then would leave the page at the first step, its link unseen.
            .unwrap_or_else(|| weak.upgrade().is_some())
        });
        let mut page = Self {
            relay_busy: false, devices: vec![], invitation: None, removing: None,
            palette,
            // A link in use is what the person came back for.
            tab: if cloud_mcp::status() != Status::Off || relay_link().is_some_and(|(_, sharing)| sharing) { TabKind::Cloud } else { TabKind::Local },
            tabs_group: Default::default(),
            launcher: crate::agent_clients::launcher_found(),
            skilled: HashSet::new(),
            added: HashSet::new(),
            adding: HashSet::new(),
            copied: None,
            guide: None,
            message: None,
            status: cloud_mcp::status(),
            token_shown: false,
            devices_open: false,
            // A named tunnel can't start before its address is filled in there.
            advanced: cloud_mcp::mode() == Mode::Named && cloud_mcp::hostname().trim().is_empty(),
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
            let (added, skilled): (Vec<_>, Vec<_>) = cx.background_executor().spawn(async move {
                let keys = |has: fn(Client) -> bool| CLIENTS.into_iter().filter(|&client| has(client)).map(|client| client.key()).collect();
                (keys(crate::agent_clients::installed), keys(crate::agent_clients::skill_added))
            }).await;
            let _ = this.update(cx, |page, cx| {
                page.added.extend(added);
                page.skilled.extend(skilled);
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
                        page.skilled.insert(client.key());
                        page.message = Some((Place::Main, message.into()));
                        // Adding an app is asking for it to reach the notes.
                        if !reze_services::agent_bridge::is_running() {
                            page.switch_live(cx);
                        }
                    }
                    Err(error) => page.message = Some((Place::Main, error.into())),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn add_skill(&mut self, client: Client, cx: &mut Context<Self>) {
        match crate::agent_clients::add_skill(client) {
            Ok(()) => {
                self.skilled.insert(client.key());
                self.message = None;
            }
            Err(error) => self.message = Some((Place::Main, error.into())),
        }
        cx.notify();
    }

    fn export_skill(&mut self, place: Place, cx: &mut Context<Self>) {
        let folder = crate::settings::downloads_dir().filter(|dir| dir.is_dir()).or_else(crate::settings::home_dir).unwrap_or_else(|| ".".into());
        let chosen = cx.prompt_for_new_path(&folder, Some("reze-skill.zip"));
        cx.spawn(async move |this, cx| {
            let mut path = match chosen.await {
                Ok(Ok(Some(path))) => path,
                // No file dialog (a Linux desktop without a portal): save it
                // beside the other downloads, over nothing.
                Ok(Err(_)) => (1..)
                    .map(|n| folder.join(if n == 1 { "reze-skill.zip".to_owned() } else { format!("reze-skill-{n}.zip") }))
                    .find(|path| !path.exists())
                    .unwrap_or_default(),
                _ => return,
            };
            if path.extension().is_none_or(|ext| !ext.eq_ignore_ascii_case("zip")) {
                path.set_extension("zip");
            }
            let result = crate::agent_clients::export_skill(&path);
            let _ = this.update(cx, |page, cx| {
                page.message = Some((place, match result {
                    Ok(()) => trf("Exported the skill to {file}", &[("file", &short(&path.display().to_string()))]).into(),
                    Err(error) => error.into(),
                }));
                cx.notify();
            });
        })
        .detach();
    }

    fn switch_live(&mut self, cx: &mut Context<Self>) {
        let on = !reze_services::agent_bridge::is_running();
        if let Err(error) = crate::agents::access_switched(on) {
            self.message = Some((Place::Main, error.into()));
        }
        cx.notify();
    }

    /// Enter or leaving the field saves what was typed, as GTK's.
    fn save_tunnel_token(&mut self, cx: &mut Context<Self>) {
        let text = self.tunnel_token.read(cx).text.clone();
        if text.trim().is_empty() {
            return;
        }
        self.message = Some((Place::Advanced, match cloud_mcp::set_tunnel_token(&text) {
            Ok(()) => {
                self.tunnel_token.update(cx, |field, cx| {
                    field.show_text("", cx);
                    field.set_placeholder(token_placeholder(), cx);
                });
                tr("Saved the tunnel token.").into()
            }
            Err(error) => trf("Could not save the tunnel token: {error}", &[("error", &error.to_string())]).into(),
        }));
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
            .h(px(40.0))
            .px(px(18.0))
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
        self.copy_button(id, text, enabled, false, cx)
    }

    fn copy_button(&self, id: &str, text: impl Fn() -> Option<String> + 'static, enabled: bool, primary: bool, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let id = SharedString::from(id.to_owned());
        let done = self.copied.as_ref().is_some_and(|(copied, at)| *copied == id && at.elapsed() < Duration::from_millis(1500));
        let key = id.clone();
        self.pill(id, tr(if done { "Copied" } else { "Copy" }), enabled, primary, move |page, _, cx| page.copy(key.clone(), text(), cx), cx)
    }

    fn toggle(&self, id: &'static str, on: bool, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let p = &self.palette;
        let label = tr(if id == "relay-sharing" { "Share tabs and workspace folder" } else if id == "live-access" { "Let AI read and edit your open notes" } else { "Put the access token in the link" });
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
            .child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(self.palette.muted).child(detail.into()))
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
                        .child(div().flex_1().min_w(px(0.0)).px(px(10.0)).py(px(6.0)).rounded(px(8.0)).bg(Palette::alpha(p.text, 0.06)).font_family(crate::fonts::MONO).font_features(gpui::FontFeatures::disable_ligatures()).text_size(crate::theme::ui(crate::theme::LABEL)).child(command))
                        .child(self.copy_pill(&id, move || Some(text.clone()), true, cx)),
                );
            }
            body = body.child(
                div()
                    .ui_row()
                    .gap(px(12.0))
                    .child(div().size(px(24.0)).flex_none().rounded_full().bg(p.primary_container).text_color(p.on_primary_container).ui_row().items_center().justify_center().text_size(crate::theme::ui(crate::theme::LABEL)).font_weight(FontWeight(700.0)).child((index + 1).to_string()))
                    .child(column),
            );
        }
        div().flex().flex_col().gap(px(10.0)).items_start().child(button).child(div().w_full().p(px(16.0)).rounded(px(18.0)).bg(p.surface_high).border_1().border_color(Palette::alpha(p.text, 0.12)).child(body)).into_any_element()
    }

    // ---- The page ---------------------------------------------------------------

    fn note(&self, text: impl Into<SharedString>) -> gpui::Div {
        div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(self.palette.muted).child(text.into())
    }

    fn heading(&self, text: &'static str) -> gpui::Div {
        div().pt(px(8.0)).text_size(crate::theme::ui(crate::theme::TITLE)).font_weight(FontWeight(700.0)).child(tr(text))
    }

    /// What just happened, in the part of the page where it was asked for.
    fn said(&self, place: Place) -> Option<gpui::Div> {
        let p = &self.palette;
        let (_, message) = self.message.as_ref().filter(|(at, _)| *at == place)?;
        Some(div().px(px(16.0)).py(px(12.0)).rounded(px(14.0)).bg(p.secondary_container).text_color(p.on_secondary_container).child(message.clone()))
    }

    /// Anyone holding a link reaches the notes, so this always shows by it.
    fn disclosure(&self) -> gpui::Div {
        self.row()
            .child(crate::chrome::icon("Lock", 20.0).flex_none().text_color(self.palette.muted))
            .child(div().flex_1().min_w(px(0.0)).text_size(crate::theme::ui(crate::theme::LABEL)).child(tr("Anyone with the AI link can search, open, create, edit and export notes in this folder and access open tabs.")))
    }

    /// The two answers to "Where is your AI?".
    fn choices(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.palette.clone();
        let chosen = usize::from(self.tab == TabKind::Cloud);
        let mut choices = div()
            .ui_row()
            .relative()
            .gap(px(crate::connected::GAP))
            .child(crate::connected::ground(&self.tabs_group, vec![0, 1], chosen, p.secondary_container, p.primary));
        for (index, (kind, label)) in [(TabKind::Local, tr("On this computer")), (TabKind::Cloud, tr("Somewhere else"))].into_iter().enumerate() {
            let on = kind == self.tab;
            choices = choices.child(
                div()
                    .id(if kind == TabKind::Local { "agents-local" } else { "agents-cloud" })
                    .named(gpui::Role::Tab, label)
                    .aria_selected(on)
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(42.0))
                    .px(px(16.0))
                    .py(px(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_center()
                    .relative()
                    .map(|d| if on { d.rounded_full() } else { crate::connected::shaped(d, index, 2) })
                    .cursor_pointer()
                    .text_color(if on { p.on_primary } else { p.on_secondary_container })
                    .when(!on, |d| d.hover(|s| s.bg(Palette::alpha(p.text, 0.07))))
                    .child(crate::connected::place(&self.tabs_group, index))
                    .child(div().font_weight(FontWeight(700.0)).child(label))
                    .key_focus(p.primary)
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                        page.tab = kind;
                        cx.notify();
                    })),
            );
        }
        let apps = if chosen == 0 { SharedString::from("Claude Code, Codex, Cursor…") } else { tr("claude.ai, ChatGPT or your phone").into() };
        div().flex().flex_col().gap(px(6.0)).child(choices).child(div().text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(apps))
    }

    /// A row that opens the part of the page behind it.
    fn disclose(&self, id: &'static str, title: &'static str, detail: &'static str, open: bool, on: impl Fn(&mut Self) + 'static, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let p = &self.palette;
        self.row()
            .id(id)
            .named(gpui::Role::Button, title)
            .aria_expanded(open)
            .px(px(18.0))
            .py(px(12.0))
            .rounded(px(18.0))
            .bg(p.surface_mid())
            .cursor_pointer()
            .hover(|s| s.bg(p.surface_high))
            .key_focus(p.primary)
            .child(self.text_block(title, detail))
            .child(crate::motion::chevron(id, !open, p.muted))
            .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                crate::motion::turned(id);
                on(page);
                cx.notify();
            }))
    }

    fn local(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let running = reze_services::agent_bridge::is_running();
        let have = self.launcher.is_some();
        let mut apps = self.card().child(div().child(tr("Add connects your app and installs the Reze skill. Then restart the app.")));
        for client in CLIENTS {
            let added = self.added.contains(client.key());
            let busy = self.adding.contains(client.key());
            apps = apps.child(
                self.row()
                    .child(div().flex_1().min_w(px(0.0)).font_weight(FontWeight(600.0)).child(client.name()))
                    .child(if added && !self.skilled.contains(client.key()) {
                        self.pill(SharedString::from(format!("skill-{}", client.key())), tr("Add skill"), true, true, move |page, _, cx| page.add_skill(client, cx), cx)
                    } else {
                        self.pill(SharedString::from(format!("add-{}", client.key())), tr(if added { "Added" } else { "Add" }), have && !added && !busy, false, move |page, _, cx| page.add(client, cx), cx)
                    }),
            );
        }
        let access = self.card().child(
            self.row()
                .child(div().flex_1().min_w(px(0.0)).font_weight(FontWeight(600.0)).child(tr("Let AI read and edit your open notes")))
                .child(self.toggle("live-access", running, |page, _, cx| page.switch_live(cx), cx)),
        );
        div().flex().flex_col().gap(px(12.0)).child(apps).children(self.said(Place::Main)).child(access)
    }

    /// Get a link, then Copy: the paired relay's own link when there is one,
    /// else a tunnel's. A tunnel left running always shows, so it can be
    /// stopped.
    fn cloud(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut page = div().flex().flex_col().gap(px(12.0));
        let paired = relay_link();
        if let Some((link, sharing)) = &paired {
            page = page.child(self.relay_card(link.clone(), *sharing, cx));
        }
        if paired.is_none() || self.status != Status::Off {
            page = page.child(self.tunnel_card(cx));
        }
        let skill = self.card().child(
            self.row()
                .child(div().flex_1().min_w(px(0.0)).child(tr("For claude.ai, upload the skill in its settings.")))
                .child(self.pill("cloud-skill", tr("Export skill .zip…"), true, false, |page, _, cx| page.export_skill(Place::Main, cx), cx)),
        );
        page = page.child(skill);
        page.children(self.said(Place::Main))
    }

    fn set_sharing(&mut self, on: bool, cx: &mut Context<Self>) {
        if on && !reze_services::agent_bridge::is_running() {
            self.switch_live(cx);
        }
        if relay::share(on && reze_services::agent_bridge::is_running()).is_err() {
            self.message = Some((Place::Devices, "Could not save sharing preference.".into()));
        }
        cx.notify();
    }

    fn relay_state(sharing: bool) -> &'static str {
        if sharing && relay::INCOMPATIBLE.load(std::sync::atomic::Ordering::Relaxed) {
            tr("Update your relay Worker and reconnect.")
        } else {
            tr(if relay::online() { "Online" } else { "Offline" })
        }
    }

    /// The link itself stays off the screen: it is a password.
    fn relay_card(&self, link: String, sharing: bool, cx: &mut Context<Self>) -> gpui::Div {
        let host = link.split("/mcp/").next().unwrap_or_default().trim_start_matches("https://").to_owned();
        let title = div().flex_1().min_w(px(0.0)).font_weight(FontWeight(600.0));
        let mut card = self.card().child(
            self.row()
                .when(sharing, |row| row.child(self.dot(if relay::online() { "on" } else { "busy" })))
                .child(title.child(if sharing { Self::relay_state(true) } else { tr("Get a link, then paste it into your AI.") }))
                .child(self.pill("relay-link", tr(if sharing { "Stop" } else { "Get a link" }), true, !sharing, move |page, _, cx| page.set_sharing(!sharing, cx), cx)),
        );
        if sharing {
            card = card.child(self.link_row("relay-url", format!("{host}/…"), link, cx)).child(self.note(tr("Paste it in your AI’s settings as a custom connector.")));
        }
        card.child(self.disclosure())
    }

    fn link_row(&self, id: &str, shown: String, link: String, cx: &mut Context<Self>) -> gpui::Div {
        self.row()
            .child(div().flex_1().min_w(px(0.0)).px(px(14.0)).py(px(9.0)).rounded(px(12.0)).border_1().border_color(self.palette.outline).truncate().child(shown))
            .child(self.copy_button(id, move || Some(link.clone()), true, true, cx))
    }

    fn tunnel_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.palette.clone();
        let named = cloud_mcp::mode() == Mode::Named;
        let status = self.status.clone();
        let (state, title, detail) = match &status {
            Status::Off if named && cloud_mcp::hostname().trim().is_empty() => ("off", tr("Named tunnel"), tr("Add the tunnel’s hostname and token below.").to_owned()),
            Status::Off if named => ("off", tr("Named tunnel"), trf("Publishes this computer at {host}.", &[("host", &cloud_mcp::hostname())])),
            Status::Off if cloud_mcp::expired_quick_url().is_some() => ("off", tr("Your last link stopped working. Get a new one and give it to your AI."), String::new()),
            Status::Off => ("off", tr("Get a link, then paste it into your AI."), String::new()),
            // The bar shows how far it is; the steps' names are for no one here.
            Status::Starting(..) => ("busy", tr("Getting your link…"), String::new()),
            Status::Online { .. } => ("on", tr("Online"), String::new()),
            Status::Failed(reason) => ("error", tr("Could not get a link"), crate::i18n::tr_dynamic(reason)),
        };
        let running = matches!(status, Status::Starting(..) | Status::Online { .. });
        let action = match (running, named, &status) {
            (true, ..) => tr("Stop"),
            (false, _, Status::Failed(_)) => tr("Try again"),
            (false, true, _) => tr("Start tunnel"),
            (false, false, _) => tr("Get a link"),
        };
        let words = if detail.is_empty() { div().flex_1().min_w(px(0.0)).font_weight(FontWeight(600.0)).child(title) } else { self.text_block(title, detail) };
        let mut card = self.card().child(
            self.row()
                .when(state != "off", |row| row.child(self.dot(state)))
                .child(words)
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
            card = card.child(div().w_full().h(px(4.0)).rounded_full().bg(Palette::alpha(p.primary, 0.18)).child(div().h_full().w(gpui::relative(width)).rounded_full().bg(p.primary)));
        }
        if let Status::Online { url } = &status {
            let link = cloud_mcp::share_link(url);
            card = card.child(self.link_row("cloud-link", link.clone(), link, cx)).child(self.note(tr(if cloud_mcp::token_in_link() {
                "Paste it in your AI’s settings as a custom connector."
            } else {
                "Turn on “Put the access token in the link” for claude.ai and Claude Desktop"
            })));
            if !named {
                card = card.child(self.note(tr("This link changes each time and stops when Reze closes.")));
            }
        }
        card.child(self.disclosure())
    }

    // ---- Advanced ---------------------------------------------------------------

    fn advanced_view(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let skill = self.card().child(
            self.row()
                .child(self.text_block(tr("Reze skill"), tr("Teaches agents to write Reze notes, diagrams and slides, with its example images. Upload the .zip in Claude (Settings › Capabilities › Skills) or unzip it into ~/.codex/skills.")))
                .child(self.pill("export-skill", tr("Export skill .zip…"), true, true, |page, _, cx| page.export_skill(Place::Advanced, cx), cx)),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(skill)
            .children(self.said(Place::Advanced))
            .child(self.heading("On this computer"))
            .child(self.manual_local(cx))
            .child(self.heading("Somewhere else"))
            .child(self.manual_cloud(cx))
            .child(self.tunnel_view(cx))
    }

    fn manual_local(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let p = self.palette.clone();
        let command = match &self.launcher {
            Some(path) => format!("{path} --live-mcp\n{}", tr("MCP runtime ready.")),
            None => tr("Not found.").to_owned(),
        };
        let have = self.launcher.is_some();
        let mut agents = self.card();
        for client in CLIENTS {
            agents = agents.child(
                self.row()
                    .child(self.text_block(client.name(), crate::agent_clients::config_path_hint(client)))
                    .child(self.copy_pill(&format!("copy-local-{}", client.key()), move || crate::agent_clients::config_text(client), have, cx)),
            );
        }
        // Monospaced and unjoined: "--live-mcp" must not read as a dash.
        agents = agents.child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().font_weight(FontWeight(600.0)).child(tr("MCP command")))
                .child(div().font_family(crate::fonts::MONO).font_features(gpui::FontFeatures::disable_ligatures()).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(command)),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.guide(&LOCAL_GUIDE, TabKind::Local, cx))
            .child(agents)
            .child(self.note(trf("MCP clients find this session in {folder}.", &[("folder", &short(&crate::agent_clients::sessions_dir().display().to_string()))])))
    }

    fn manual_cloud(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let online = matches!(self.status, Status::Online { .. });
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
        let token = self.card().child(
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
        let mut page = div().flex().flex_col().gap(px(12.0)).child(self.guide(&CLOUD_GUIDE, TabKind::Cloud, cx));
        // Paired, the main screen offers the relay's link; the tunnel's is here.
        if self.status == Status::Off && relay_link().is_some() {
            page = page.child(div().font_weight(FontWeight(600.0)).child(tr("Temporary link"))).child(self.tunnel_card(cx));
        }
        page.child(token).child(agents)
    }

    fn tunnel_view(&mut self, cx: &mut Context<Self>) -> gpui::Div {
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
                        page.message = Some((Place::Advanced, match cloud_mcp::new_token() {
                            Ok(_) => {
                                if matches!(cloud_mcp::status(), Status::Online { .. } | Status::Starting(..)) {
                                    cloud_mcp::start();
                                }
                                tr("Made a new token. Update your agents’ configurations.").into()
                            }
                            Err(error) => trf("Could not make a new token: {error}", &[("error", &error.to_string())]).into(),
                        }));
                        cx.notify();
                    }, cx)),
            );
        div().flex().flex_col().gap(px(12.0)).child(tunnel).child(access)
    }
}

impl Render for AgentsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.token_blur.is_none() {
            let focus = gpui::Focusable::focus_handle(self.tunnel_token.read(cx), cx);
            self.token_blur = Some(cx.on_blur(&focus, window, |page, _, cx| page.save_tunnel_token(cx)));
        }
        let body = if self.tab == TabKind::Local { self.local(cx) } else { self.cloud(cx) };
        let devices = self.disclose("agents-devices", tr("Your devices"), tr("Add or remove devices, or use your own server."), self.devices_open, |page| page.devices_open = !page.devices_open, cx);
        let advanced = self.disclose("agents-advanced", tr("Advanced"), tr("Access token, manual setup, guides and the skill."), self.advanced, |page| page.advanced = !page.advanced, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.heading("Where is your AI?"))
            .child(self.choices(cx))
            .child(body)
            .child(devices.mt(px(12.0)))
            .when(self.devices_open, |d| d.child(self.personal(cx)).children(self.said(Place::Devices)))
            .child(advanced)
            .when(self.advanced, |d| d.child(self.advanced_view(cx)))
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
                        tr("Use this code once, within five minutes. Keep it private.")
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
                    Err(_) => "Could not connect. Check the server or use a fresh setup or pairing file.",
                };
                page.message = Some((Place::Devices, message.into()));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn personal(&self, cx: &mut Context<Self>) -> gpui::Div {
        let ready = !self.relay_busy;
        let Some(c) = relay::config() else {
            return self
                .card()
                .child(div().child(tr("First device: open the setup file from your server within 15 minutes.")))
                .child(div().child(tr("Another device: press Add device on the first one, then open its file here.")))
                .child(self.row().child(self.pill("relay-join", tr("Open setup or pairing file"), ready, true, |_, _, cx| {
                    let paths = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
                    cx.spawn(async move |this, cx| {
                        let Ok(Ok(Some(mut files))) = paths.await else { return };
                        if let Some(file) = files.pop() {
                            let _ = this.update(cx, |page, cx| page.relay_action(RelayAction::Join(file), cx));
                        }
                    })
                    .detach();
                }, cx)));
        };
        let id = c["deviceId"].as_str().unwrap_or_default();
        let owner = c["owner"] == true;
        let sharing = c["sharing"] == true && reze_services::agent_bridge::is_running();
        let mut card = self
            .card()
            .child(
                self.row()
                    .child(self.text_block(tr("Share tabs and workspace folder"), c["serverOrigin"].as_str().unwrap_or_default().to_string()))
                    .child(self.toggle("relay-sharing", sharing, move |page, _, cx| page.set_sharing(!sharing, cx), cx)),
            )
            .child(self.disclosure())
            .child(self.text_block(format!("{} · {}", tr("This computer"), id.chars().take(8).collect::<String>()), Self::relay_state(sharing)))
            .child(
                self.row()
                    .when(owner, |row| row.child(self.pill("relay-invite", tr("Add device"), ready, true, |page, _, cx| page.relay_action(RelayAction::Invite, cx), cx)))
                    .child(self.pill("relay-list", tr("Refresh devices"), ready, false, |page, _, cx| page.relay_action(RelayAction::Devices, cx), cx)),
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
                tr("Save pairing file"),
                true,
                false,
                move |_, _, cx| {
                    let data = data.clone();
                    let path = cx.prompt_for_new_path(std::path::Path::new("."), Some("Reze-pairing.json"));
                    cx.spawn(async move |this, cx| {
                        let Ok(Ok(Some(file))) = path.await else { return };
                        let ok = reze_services::private::write(&file, &data).is_ok();
                        let _ = this.update(cx, |page, cx| {
                            page.message = Some((Place::Devices, if ok { "Pairing file saved." } else { "Could not save pairing file." }.into()));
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
                    if target == id { tr("This computer") } else if d["platform"]=="android" { "Android" } else { tr("Computer") },
                    target.chars().take(8).collect::<String>()
                ),
                tr(if d["connected"] == true { "Online" } else { "Offline" }),
            ));
            if owner || target == id {
                let target = target.to_owned();
                let confirm = self.removing.as_ref() == Some(&target);
                let all = owner && target == id;
                let label = match (all, confirm) {
                    (_, true) => tr("Press again to confirm"),
                    (true, false) => tr("Remove all devices"),
                    _ => tr("Remove"),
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
        card.child(self.row().child(self.pill(
            "forget-relay",
            tr(if confirmed { "Press again to confirm" } else { "Forget on this computer" }),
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
        )))
    }
}
