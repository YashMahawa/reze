//! Settings › AI agents › Cloud MCP, as GTK's cloud tab: the quick link
//! with its state, Get a link / Stop, the link and its Copy, the token-in-
//! link switch, each agent's configuration, and the named tunnel and access
//! token under Advanced. It lays itself out again on every status change.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSAccessibility as _, NSButton, NSColor, NSFont, NSPasteboard, NSPasteboardTypeString, NSPopUpButton, NSProgressIndicator,
    NSProgressIndicatorStyle, NSSecureTextField, NSSwitch, NSTextField, NSView,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::agent_clients::{Client, CLIENTS};
use crate::cloud_mcp::{self, Mode, Status};
use crate::i18n::tr;

const X: f64 = 24.0;
const HIDDEN: &str = "••••••••••••••••";

/// Everything the layout moves or the status rewrites.
pub struct Widgets {
    intro: Retained<NSTextField>,
    dot: Retained<NSTextField>,
    title: Retained<NSTextField>,
    detail: Retained<NSTextField>,
    action: Retained<NSButton>,
    progress: Retained<NSProgressIndicator>,
    link: Retained<NSTextField>,
    link_copy: Retained<NSButton>,
    link_note: Retained<NSTextField>,
    auth_title: Retained<NSTextField>,
    auth_note: Retained<NSTextField>,
    in_link: Retained<NSSwitch>,
    agents_title: Retained<NSTextField>,
    guide: Retained<NSButton>,
    agents: Vec<(Client, Retained<NSTextField>, Retained<NSTextField>, Retained<NSButton>)>,
    advanced: Retained<NSTextField>,
    tunnel: Retained<NSTextField>,
    modes: Retained<crate::segments::Segments>,
    mode_note: Retained<NSTextField>,
    host: Retained<NSTextField>,
    tunnel_token: Retained<NSSecureTextField>,
    tool_title: Retained<NSTextField>,
    tool: Retained<NSTextField>,
    access_title: Retained<NSTextField>,
    access: Retained<NSTextField>,
    reveal: Retained<NSButton>,
    access_copy: Retained<NSButton>,
    renew_title: Retained<NSTextField>,
    renew_note: Retained<NSTextField>,
    replace: Retained<NSButton>,
    message: Retained<NSTextField>,
    page: Retained<NSView>,
}

pub struct Ivars {
    widgets: RefCell<Option<Widgets>>,
    /// Called with the page's new height after a layout.
    resized: RefCell<Option<Box<dyn Fn(f64)>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Cloud;

    unsafe impl NSObjectProtocol for Cloud {}

    impl Cloud {
        /// GTK's Step-by-step guide for Cloud MCP.
        #[unsafe(method(openGuide:))]
        fn open_guide(&self, _sender: Option<&AnyObject>) {
            crate::agents_page::show_guide(&reze_services::agent_setup::CLOUD_GUIDE);
        }

        #[unsafe(method(linkAction:))]
        fn link_action(&self, _sender: Option<&AnyObject>) {
            match cloud_mcp::status() {
                Status::Off | Status::Failed(_) => cloud_mcp::start(),
                _ => cloud_mcp::stop_by_user(),
            }
            self.refresh();
        }

        #[unsafe(method(copyLink:))]
        fn copy_link(&self, sender: &NSButton) {
            if let Status::Online { url } = cloud_mcp::status() {
                copy(&cloud_mcp::share_link(&url));
                crate::agents_page::flash(sender, "Copied", "Copy");
            }
        }

        #[unsafe(method(inLinkSwitched:))]
        fn in_link_switched(&self, sender: &NSSwitch) {
            cloud_mcp::set_token_in_link(sender.state() == 1);
            // The server takes the in-link token only when started with it.
            if matches!(cloud_mcp::status(), Status::Online { .. } | Status::Starting(..)) {
                cloud_mcp::start();
            }
            self.refresh();
        }

        #[unsafe(method(copyRemote:))]
        fn copy_remote(&self, sender: &NSButton) {
            let Some(client) = CLIENTS.get(sender.tag() as usize).copied() else { return };
            if client == Client::ClaudeDesktop && !cloud_mcp::token_in_link() {
                return;
            }
            if let (Status::Online { url }, Ok(token)) = (cloud_mcp::status(), cloud_mcp::token()) {
                copy(&crate::agent_clients::remote_config(client, &url, &token));
                crate::agents_page::flash(sender, "Copied", "Copy");
            }
        }

        #[unsafe(method(modeChosen:))]
        fn mode_chosen(&self, sender: &NSPopUpButton) {
            let mode = if sender.indexOfSelectedItem() == 1 { Mode::Named } else { Mode::Quick };
            if cloud_mcp::mode() != mode {
                cloud_mcp::set_mode(mode);
                cloud_mcp::stop_by_user();
            }
            self.refresh();
        }

        #[unsafe(method(hostChanged:))]
        fn host_changed(&self, sender: &NSTextField) {
            let value = sender.stringValue().to_string();
            let value = value.trim().trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase();
            cloud_mcp::set_hostname(&value);
            let bad = !value.is_empty() && !cloud_mcp::valid_hostname(&value);
            let color = if bad { NSColor::systemRedColor() } else { NSColor::labelColor() };
            sender.setTextColor(Some(&color));
            self.refresh();
        }

        #[unsafe(method(tunnelTokenEntered:))]
        fn tunnel_token_entered(&self, sender: &NSSecureTextField) {
            let text = sender.stringValue().to_string();
            if text.trim().is_empty() {
                return;
            }
            match cloud_mcp::set_tunnel_token(&text) {
                Ok(()) => {
                    sender.setStringValue(&NSString::from_str(""));
                    sender.setPlaceholderString(Some(&NSString::from_str(&tr("Tunnel token saved; paste to replace"))));
                    self.say(&tr("Saved the tunnel token."));
                }
                Err(error) => self.say(&tr("Could not save the tunnel token: {error}").replace("{error}", &error.to_string())),
            }
        }

        #[unsafe(method(revealToken:))]
        fn reveal_token(&self, sender: &NSButton) {
            let Some(widgets) = self.ivars().widgets.try_borrow().ok() else { return };
            let Some(widgets) = widgets.as_ref() else { return };
            if widgets.access.stringValue().to_string() == HIDDEN {
                widgets.access.setStringValue(&NSString::from_str(&cloud_mcp::token().unwrap_or_default()));
                sender.setTitle(&NSString::from_str(&tr("Hide")));
            } else {
                widgets.access.setStringValue(&NSString::from_str(HIDDEN));
                sender.setTitle(&NSString::from_str(&tr("Show")));
            }
            crate::settings_panel::restyle(sender);
        }

        #[unsafe(method(copyToken:))]
        fn copy_token(&self, sender: &NSButton) {
            if let Ok(token) = cloud_mcp::token() {
                copy(&token);
                crate::agents_page::flash(sender, "Copied", "Copy");
            }
        }

        #[unsafe(method(replaceToken:))]
        fn replace_token(&self, _sender: Option<&AnyObject>) {
            match cloud_mcp::new_token() {
                Ok(_) => {
                    if let Some(widgets) = self.ivars().widgets.borrow().as_ref() {
                        widgets.access.setStringValue(&NSString::from_str(HIDDEN));
                        widgets.reveal.setTitle(&NSString::from_str(&tr("Show")));
                        crate::settings_panel::restyle(&widgets.reveal);
                    }
                    self.say(&tr("Made a new token. Update your agents’ configurations."));
                    if matches!(cloud_mcp::status(), Status::Online { .. } | Status::Starting(..)) {
                        cloud_mcp::start();
                    }
                }
                Err(error) => self.say(&tr("Could not make a new token: {error}").replace("{error}", &error.to_string())),
            }
        }
    }
);

fn copy(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

fn field(mtm: MainThreadMarker, page: &NSView, value: &str, bold: bool, muted: bool) -> Retained<NSTextField> {
    crate::agents_page::label(mtm, page, value, X, 0.0, 480.0, bold, muted)
}

fn button(mtm: MainThreadMarker, page: &NSView, title: &str, target: &Cloud, action: objc2::runtime::Sel, tag: isize) -> Retained<NSButton> {
    let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(&tr(title)), Some(target), Some(action), mtm) };
    button.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    button.setTag(tag);
    page.addSubview(&button);
    button
}

/// Put `view` at (`x`, `y`), `width` wide; wrapping text takes the height it
/// needs. Returns the height used.
fn place(view: &NSView, x: f64, y: f64, width: f64, height: Option<f64>) -> f64 {
    let height = height.unwrap_or_else(|| {
        if let Some(text) = view.downcast_ref::<NSTextField>() {
            text.setPreferredMaxLayoutWidth(width);
        }
        view.fittingSize().height.max(19.0)
    });
    view.setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
    height
}

/// A button's natural width, at least 72 pt, right-aligned at `right`.
fn place_button(button: &NSButton, right: f64, y: f64) -> f64 {
    // A pill: the title plus GTK's 14 pt each side.
    let width = button.fittingSize().width.max(48.0) + 28.0;
    button.setFrame(NSRect::new(NSPoint::new(right - width, y), NSSize::new(width, 32.0)));
    right - width - 8.0
}

impl Cloud {
    fn say(&self, text: &str) {
        if let Some(widgets) = self.ivars().widgets.borrow().as_ref() {
            widgets.message.setStringValue(&NSString::from_str(text));
        }
        self.refresh();
    }

    /// Show the status, then lay the page out from the top.
    pub fn refresh(&self) {
        let Ok(widgets) = self.ivars().widgets.try_borrow() else { return };
        let Some(w) = widgets.as_ref() else { return };
        let status = cloud_mcp::status();
        let named = cloud_mcp::mode() == Mode::Named;
        let (dot, title, detail) = match &status {
            Status::Off => (
                NSColor::secondaryLabelColor(),
                tr(if named { "Named tunnel" } else { "Quick link" }),
                match cloud_mcp::expired_quick_url() {
                    Some(url) if !named => tr("Your last link ({host}) stopped working when Reze quit. Quick links change every time: get a new one and give it to your agents.")
                        .replace("{host}", url.trim_start_matches("https://")),
                    _ if named && cloud_mcp::hostname().trim().is_empty() => tr("Add the tunnel’s hostname and token below."),
                    _ if named => tr("Publishes this computer at {host}.").replace("{host}", &cloud_mcp::hostname()),
                    _ => tr("Get a public MCP link in a few seconds. No account needed."),
                },
            ),
            Status::Starting(step, _) => (NSColor::systemOrangeColor(), tr("Getting your link…"), step.clone()),
            Status::Online { url } => (
                NSColor::systemGreenColor(),
                tr("Online"),
                if named {
                    tr("Agents can reach the notes open here at {host}.").replace("{host}", url.trim_start_matches("https://").trim_end_matches("/mcp"))
                } else {
                    tr("Agents can reach the notes open here until you press Stop or quit Reze.")
                },
            ),
            Status::Failed(reason) => (NSColor::systemRedColor(), tr("Could not get a link"), reason.clone()),
        };
        w.dot.setTextColor(Some(&dot));
        w.title.setStringValue(&NSString::from_str(&title));
        w.detail.setStringValue(&NSString::from_str(&detail));
        let running = matches!(status, Status::Starting(..) | Status::Online { .. });
        let action = match (running, named, &status) {
            (true, ..) => "Stop",
            (false, _, Status::Failed(_)) => "Try again",
            (false, true, _) => "Start tunnel",
            (false, false, _) => "Get a link",
        };
        w.action.setTitle(&NSString::from_str(&tr(action)));
        // The main action is filled (GTK's suggested-action) until it stops.
        crate::settings_panel::set_primary(&w.action, !running);
        let online = matches!(status, Status::Online { .. });
        match &status {
            Status::Starting(_, Some(fraction)) => {
                w.progress.setIndeterminate(false);
                w.progress.setDoubleValue(fraction.clamp(0.0, 1.0) * 100.0);
            }
            Status::Starting(_, None) => {
                w.progress.setIndeterminate(true);
                unsafe { w.progress.startAnimation(None) };
            }
            _ => unsafe { w.progress.stopAnimation(None) },
        }
        w.progress.setHidden(!matches!(status, Status::Starting(..)));
        if let Status::Online { url } = &status {
            w.link.setStringValue(&NSString::from_str(&cloud_mcp::share_link(url)));
            w.link_note.setStringValue(&NSString::from_str(&tr(if named {
                "This address stays the same. Keep the link private: it can read and edit your open notes."
            } else if cloud_mcp::token_in_link() {
                "Paste it as a custom connector in claude.ai or ChatGPT, or copy a config below. It contains your token, so keep it private. The address changes each time you get a link and ends when Reze quits."
            } else {
                "This link alone is refused: agents must send the token, which the configs below include. The address changes each time you get a link and ends when Reze quits."
            })));
        }
        for view in [&*w.link as &NSView, &w.link_copy, &w.link_note] {
            view.setHidden(!online);
        }
        w.in_link.setState(if cloud_mcp::token_in_link() { 1 } else { 0 });
        for (client, _, _, copy) in &w.agents {
            // The connector form needs the token in the link.
            let url_only = *client == Client::ClaudeDesktop && !cloud_mcp::token_in_link();
            // Faded but legible when it can't copy yet: AppKit's disabled
            // title vanishes on a dark pill. The handler checks again.
            copy.setAccessibilityEnabled(online && !url_only);
            crate::settings_panel::restyle(copy);
            // A faded button says why it can't copy yet (audit B6).
            copy.setToolTip(Some(&NSString::from_str(&if !online {
                tr("Get a link first: the configuration holds its address")
            } else if url_only {
                tr("Turn on “Put the access token in the link” for claude.ai and Claude Desktop")
            } else {
                tr("Copy {what}").replace("{what}", &tr("the {agent} configuration").replace("{agent}", client.name()))
            })));
        }
        w.modes.set_chosen(if named { 1 } else { 0 });
        w.mode_note.setStringValue(&NSString::from_str(&if named {
            tr("Your own domain on a free Cloudflare account: a stable address. Point the tunnel’s public hostname at http://localhost:{port}.")
                .replace("{port}", &cloud_mcp::NAMED_PORT.to_string())
        } else {
            tr("Free, no account. A new trycloudflare.com address each time you turn Cloud MCP on, so agents need the new address.")
        }));
        w.host.setHidden(!named);
        w.tunnel_token.setHidden(!named);
        w.tool.setStringValue(&NSString::from_str(&cloud_mcp::cloudflared().map_or_else(
            || tr("Not installed yet. Get a link downloads Cloudflare’s official build into Reze’s folder, no sudo needed."),
            |path| path.display().to_string().replacen(&std::env::var("HOME").unwrap_or_default(), "~", 1),
        )));

        // Lay out from the top, as wide as the page is now.
        let width = (w.page.frame().size.width - 2.0 * X).max(480.0);
        let right = X + width;
        let mut y = 16.0;
        y += place(&w.intro, X, y, width, None) + 20.0;
        place(&w.dot, X, y + 1.0, 18.0, Some(22.0));
        let left = place_button(&w.action, right, y);
        let text = left - X - 26.0;
        let title = place(&w.title, X + 26.0, y, text, None);
        y += title + 2.0;
        y += place(&w.detail, X + 26.0, y, text, None).max(32.0 - title) + 12.0;
        if !w.progress.isHidden() {
            place(&w.progress, X, y, width, Some(6.0));
            y += 18.0;
        }
        if online {
            let left = place_button(&w.link_copy, right, y);
            place(&w.link, X, y + 4.0, left - X, Some(24.0));
            y += 40.0;
            y += place(&w.link_note, X, y, width, None) + 12.0;
        }
        w.in_link.setFrame(NSRect::new(NSPoint::new(right - 46.0, y), NSSize::new(42.0, 24.0)));
        y += place(&w.auth_title, X, y, width - 60.0, None) + 2.0;
        y += place(&w.auth_note, X, y, width - 60.0, None) + 28.0;

        // The heading, with GTK's Step-by-step guide at its right.
        let left = place_button(&w.guide, right, y - 4.0);
        y += place(&w.agents_title, X, y, left - X, None).max(24.0) + 12.0;
        for (_, name, hint, copy) in &w.agents {
            let left = place_button(copy, right, y + 2.0);
            let name = place(name, X, y, left - X, None);
            let hint = place(hint, X, y + name + 2.0, left - X, None);
            y += (name + 2.0 + hint).max(36.0) + 16.0;
        }
        if !w.message.stringValue().to_string().is_empty() {
            y += place(&w.message, X, y, width, None) + 12.0;
            w.message.setHidden(false);
        } else {
            w.message.setHidden(true);
        }
        y += 16.0;

        y += place(&w.advanced, X, y, width, None) + 14.0;
        y += place(&w.tunnel, X, y, width, None) + 8.0;
        let frame = w.modes.frame();
        w.modes.setFrameOrigin(NSPoint::new(X, y));
        y += frame.size.height + 10.0;
        y += place(&w.mode_note, X, y, width, None) + 10.0;
        if named {
            y += place(&w.host, X, y, width, Some(28.0)) + 8.0;
            y += place(&w.tunnel_token, X, y, width, Some(28.0)) + 12.0;
        }
        y += place(&w.tool_title, X, y, width, None) + 2.0;
        y += place(&w.tool, X, y, width, None) + 20.0;
        let left = place_button(&w.access_copy, right, y + 2.0);
        let left = place_button(&w.reveal, left, y + 2.0);
        let title = place(&w.access_title, X, y, left - X, None);
        y += title + 2.0;
        y += place(&w.access, X, y, left - X, None).max(34.0 - title) + 16.0;
        let left = place_button(&w.replace, right, y + 2.0);
        y += place(&w.renew_title, X, y, left - X, None) + 2.0;
        y += place(&w.renew_note, X, y, left - X, None) + 24.0;

        w.page.setFrameSize(NSSize::new(w.page.frame().size.width, y));
        drop(widgets);
        if let Some(resized) = self.ivars().resized.borrow().as_ref() {
            resized(y);
        }
    }
}

/// The Cloud MCP page in the flipped view `page`; `resized` hears its height.
pub fn build(mtm: MainThreadMarker, page: &NSView, resized: impl Fn(f64) + 'static) -> Retained<Cloud> {
    let this = Cloud::alloc(mtm).set_ivars(Ivars { widgets: RefCell::new(None), resized: RefCell::new(Some(Box::new(resized))) });
    let this: Retained<Cloud> = unsafe { msg_send![super(this), init] };
    let target = &*this;

    let intro = field(mtm, page, &tr("Reach the notes open here from claude.ai, ChatGPT or an agent on another computer. Press Get a link: Reze opens a free Cloudflare quick tunnel on this computer, with no account and no Reze server."), false, true);
    let dot = field(mtm, page, "●", false, false);
    dot.setFont(Some(&NSFont::systemFontOfSize(17.0)));
    let title = field(mtm, page, "", true, false);
    let detail = field(mtm, page, "", false, true);
    let action = button(mtm, page, "Get a link", target, sel!(linkAction:), 0);
    let progress = crate::progress::new(mtm, NSRect::ZERO);
    progress.setStyle(NSProgressIndicatorStyle::Bar);
    progress.setMinValue(0.0);
    progress.setMaxValue(100.0);
    progress.setAccessibilityLabel(Some(&NSString::from_str(&tr("Getting your link…"))));
    page.addSubview(&progress);
    let link = NSTextField::new(mtm);
    link.setEditable(false);
    link.setSelectable(true);
    link.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(15.0, 0.0)));
    link.setAccessibilityLabel(Some(&NSString::from_str(&tr("MCP link"))));
    page.addSubview(&link);
    let link_copy = button(mtm, page, "Copy", target, sel!(copyLink:), 0);
    let link_note = field(mtm, page, "", false, true);

    let auth_title = field(mtm, page, &tr("Put the access token in the link"), false, false);
    let auth_note = field(mtm, page, &tr("A quick link is public, so every request must carry your private token. In the link it works with claude.ai and ChatGPT; turned off, only the configs below send it, as a header."), false, true);
    let in_link = NSSwitch::initWithFrame(NSSwitch::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(42.0, 24.0)));
    in_link.setAccessibilityLabel(Some(&NSString::from_str(&tr("Put the access token in the link"))));
    unsafe {
        in_link.setTarget(Some(target));
        in_link.setAction(Some(sel!(inLinkSwitched:)));
    }
    page.addSubview(&in_link);

    let agents_title = field(mtm, page, &tr("Connect an agent"), true, false);
    let guide = button(mtm, page, reze_services::agent_setup::GUIDE_BUTTON, target, sel!(openGuide:), 0);
    let agents = CLIENTS
        .iter()
        .enumerate()
        .map(|(index, client)| {
            let hint = match client {
                Client::ClaudeDesktop => tr("Claude Desktop and claude.ai: Settings › Connectors › Add custom connector, then paste the connector URL"),
                Client::ClaudeCode => tr("Run the copied command in a terminal"),
                _ => crate::agent_clients::config_path_hint(*client),
            };
            (
                *client,
                field(mtm, page, client.name(), false, false),
                field(mtm, page, &hint, false, true),
                button(mtm, page, "Copy", target, sel!(copyRemote:), index as isize),
            )
        })
        .collect();
    let message = field(mtm, page, "", false, true);

    let advanced = field(mtm, page, &tr("Advanced: use a named tunnel"), true, false);
    let tunnel = field(mtm, page, &tr("Tunnel"), false, false);
    let popup = NSPopUpButton::new(mtm);
    for name in ["Quick tunnel", "Named tunnel"] {
        popup.addItemWithTitle(&NSString::from_str(&tr(name)));
    }
    unsafe {
        popup.setTarget(Some(target));
        popup.setAction(Some(sel!(modeChosen:)));
    }
    let modes = crate::segments::Segments::with_labels(mtm, NSPoint::new(X, 0.0), &popup, target, vec!["Quick tunnel", "Named tunnel"], "Tunnel");
    page.addSubview(&modes);
    crate::segments::adopt(&modes);
    let mode_note = field(mtm, page, "", false, true);
    let host = NSTextField::new(mtm);
    host.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    host.setPlaceholderString(Some(&NSString::from_str(&tr("Public hostname, e.g. notes.example.com"))));
    host.setStringValue(&NSString::from_str(&cloud_mcp::hostname()));
    host.setAccessibilityLabel(Some(&NSString::from_str(&tr("Public hostname"))));
    unsafe {
        host.setTarget(Some(target));
        host.setAction(Some(sel!(hostChanged:)));
    }
    page.addSubview(&host);
    let tunnel_token = NSSecureTextField::new(mtm);
    tunnel_token.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    tunnel_token.setPlaceholderString(Some(&NSString::from_str(&tr(if cloud_mcp::has_tunnel_token() {
        "Tunnel token saved; paste to replace"
    } else {
        "Tunnel token from the Cloudflare dashboard"
    }))));
    tunnel_token.setAccessibilityLabel(Some(&NSString::from_str(&tr("Tunnel token"))));
    unsafe {
        tunnel_token.setTarget(Some(target));
        tunnel_token.setAction(Some(sel!(tunnelTokenEntered:)));
    }
    page.addSubview(&tunnel_token);
    let tool_title = field(mtm, page, "cloudflared", false, false);
    let tool = field(mtm, page, "", false, true);
    let access_title = field(mtm, page, &tr("Access token"), false, false);
    let access = field(mtm, page, HIDDEN, false, true);
    access.setSelectable(true);
    let reveal = button(mtm, page, "Show", target, sel!(revealToken:), 0);
    let access_copy = button(mtm, page, "Copy", target, sel!(copyToken:), 0);
    let renew_title = field(mtm, page, &tr("New token"), false, false);
    let renew_note = field(mtm, page, &tr("Every agent that has the old token or connector URL loses access."), false, true);
    let replace = button(mtm, page, "Replace token", target, sel!(replaceToken:), 0);

    *this.ivars().widgets.borrow_mut() = Some(Widgets {
        intro,
        dot,
        title,
        detail,
        action,
        progress,
        link,
        link_copy,
        link_note,
        auth_title,
        auth_note,
        in_link,
        agents_title,
        guide,
        agents,
        advanced,
        tunnel,
        modes,
        mode_note,
        host,
        tunnel_token,
        tool_title,
        tool,
        access_title,
        access,
        reveal,
        access_copy,
        renew_title,
        renew_note,
        replace,
        message,
        page: page.retain(),
    });
    this.refresh();
    let weak = objc2::rc::Weak::from_retained(&this);
    cloud_mcp::subscribe(move |_| {
        let Some(page) = weak.load() else { return false };
        page.refresh();
        true
    });
    this
}
