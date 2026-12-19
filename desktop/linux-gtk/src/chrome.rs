use gtk::{gdk, gio, glib, pango, prelude::*};
use crate::i18n::tr;
use reze_services::unsaved;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub(super) fn window(
    app: &gtk::Application,
    title: &str,
    width: i32,
    height: i32,
) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(title)
        .default_width(width)
        .default_height(height)
        .build();
    // Reze draws its own header (`header`), but the window stays
    // decorated by GTK with an empty title bar: GTK then draws no title
    // bar of its own and asks for none from the desktop, yet keeps its
    // client-side frame, whose invisible edges and corners resize a
    // floating window on any desktop (and fall away when it is tiled or
    // maximized). `decorated(false)` lost those edges.
    let titlebar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    titlebar.set_visible(false);
    window.set_titlebar(Some(&titlebar));
    crate::memory::watch_frames(window.upcast_ref());
    window.add_css_class("supermd-window");
    window
}

pub(super) struct Header {
    pub handle: gtk::WindowHandle,
    pub start: gtk::Box,
    pub end: gtk::Box,
}

pub(super) const ICON_PATH: &str = "/dev/supermd/icons";

fn register_icons() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        gio::resources_register_include!("supermd-icons.gresource")
            .expect("could not register the bundled Reze icons");
    });
}

pub(super) fn load_icons(display: &gdk::Display) {
    register_icons();
    // The bundle holds each icon three times (see icons.gresource.xml).
    // GTK before 4.16 never marks icons at the root of a resource path as
    // symbolic, so they draw in their own black instead of the text colour
    // (the AppImage carries GTK 4.14: black icons in dark mode). Themed
    // copies are tinted, but GTK only looks for them in the folders that the
    // hicolor index.theme it finds lists, and that index differs between
    // machines: the full one lists scalable/actions, while some setups have
    // one that lists only the */apps folders. So the icons sit under both,
    // and the root copy stays as the last fallback.
    gtk::IconTheme::for_display(display).add_resource_path(ICON_PATH);
}

pub(super) fn action_button(icon: &str, label: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    crate::glass::tip(&button, label);
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    button
}

pub(super) fn labeled_action(icon: &str, label: &str) -> gtk::Button {
    let button = action_button(icon, label);
    let contents = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let image = gtk::Image::from_icon_name(icon);
    image.set_pixel_size(22);
    contents.append(&image);
    contents.append(&gtk::Label::new(Some(label)));
    button.set_child(Some(&contents));
    button.add_css_class("labeled-action");
    button
}

fn update_maximize(button: &gtk::Button, window: &gtk::Window) {
    let (icon, label) = if window.is_maximized() {
        ("smd-restore-symbolic", tr("Restore window"))
    } else {
        ("smd-maximize-symbolic", tr("Maximize"))
    };
    button.set_icon_name(icon);
    crate::glass::tip(button, label);
    button.update_property(&[gtk::accessible::Property::Label(label)]);
}

pub(super) fn header(title: &str) -> Header {
    let caption = gtk::Label::builder()
        .label(title)
        .ellipsize(pango::EllipsizeMode::Middle)
        .build();
    caption.add_css_class("window-caption");
    let start = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let end = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let minimize = action_button("smd-minimize-symbolic", tr("Minimize"));
    let maximize = action_button("smd-maximize-symbolic", tr("Maximize"));
    let close = action_button("smd-close-symbolic", tr("Close window"));
    minimize.connect_clicked(|button| {
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            window.minimize();
        }
    });
    maximize.connect_clicked(|button| {
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            if window.is_maximized() {
                window.unmaximize();
            } else {
                window.maximize();
            }
        }
    });
    close.connect_clicked(|button| {
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            window.close();
        }
    });
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    controls.add_css_class("window-controls");
    for button in [&minimize, &close] {
        button.add_css_class("header-action");
    }
    maximize.add_css_class("header-action");
    controls.append(&minimize);
    controls.append(&maximize);
    controls.append(&close);
    // The desktop's own choice of caption buttons (GNOME shows only
    // Close), and none that do nothing on a tiling desktop.
    let show = {
        let (minimize, maximize) = (minimize.downgrade(), maximize.downgrade());
        move |settings: &gtk::Settings| {
            let layout = settings.gtk_decoration_layout().map(|layout| layout.to_string());
            let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
            let (min, max) = caption_buttons(layout.as_deref(), &desktop);
            if let Some(button) = minimize.upgrade() {
                button.set_visible(min);
            }
            if let Some(button) = maximize.upgrade() {
                button.set_visible(max);
            }
        }
    };
    if let Some(settings) = gtk::Settings::default() {
        show(&settings);
        settings.connect_gtk_decoration_layout_notify(move |settings| show(settings));
    }
    let previous = RefCell::new(None::<(glib::WeakRef<gtk::Window>, glib::SignalHandlerId)>);
    maximize.connect_root_notify(move |button| {
        if let Some((window, handler)) = previous.take() {
            if let Some(window) = window.upgrade() {
                window.disconnect(handler);
            }
        }
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            update_maximize(button, &window);
            let target = button.downgrade();
            let handler = window.connect_maximized_notify(move |window| {
                if let Some(button) = target.upgrade() {
                    update_maximize(&button, window);
                }
            });
            previous.replace(Some((window.downgrade(), handler)));
        }
    });
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.append(&end);
    actions.append(&controls);
    let row = gtk::CenterBox::new();
    row.add_css_class("window-header");
    row.set_start_widget(Some(&start));
    row.set_center_widget(Some(&caption));
    row.set_end_widget(Some(&actions));
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&row));
    Header { handle, start, end }
}

/// Dragging `widget` moves the window, as the header it covers would; a
/// click (no movement) still reaches its other gestures.
fn move_window_on_drag(widget: &impl IsA<gtk::Widget>) {
    let drag = gtk::GestureDrag::new();
    drag.connect_drag_update(|gesture, dx, dy| {
        if dx.hypot(dy) < 8.0 {
            return;
        }
        let Some(widget) = gesture.widget() else { return };
        let (Some(native), Some((x, y))) = (widget.native(), gesture.start_point()) else { return };
        let Some(toplevel) = native.surface().and_downcast::<gdk::Toplevel>() else { return };
        let Some(point) = widget.compute_point(&native, &gtk::graphene::Point::new(x as f32, y as f32)) else { return };
        let (shift_x, shift_y) = native.surface_transform();
        gesture.set_state(gtk::EventSequenceState::Claimed);
        if let Some(device) = gesture.device() {
            toplevel.begin_move(
                &device,
                gesture.current_button() as i32,
                point.x() as f64 + shift_x,
                point.y() as f64 + shift_y,
                gesture.current_event_time(),
            );
        }
        gesture.reset();
    });
    widget.as_ref().add_controller(drag);
}

/// Whether to show Minimize and Maximize: as the desktop's decoration
/// layout lists them (all when it says nothing), never on a tiling desktop
/// where they do nothing. Close always shows.
fn caption_buttons(layout: Option<&str>, desktop: &str) -> (bool, bool) {
    const TILING: [&str; 6] = ["sway", "hyprland", "i3", "river", "niri", "dwl"];
    let desktop = desktop.to_ascii_lowercase();
    if desktop.split(':').any(|name| TILING.contains(&name)) {
        return (false, false);
    }
    match layout.filter(|layout| !layout.trim().is_empty()) {
        None => (true, true),
        Some(layout) => {
            let has = |name: &str| layout.split([':', ',']).any(|item| item.trim() == name);
            (has("minimize"), has("maximize"))
        }
    }
}

#[cfg(test)]
mod caption_tests {
    use super::caption_buttons;

    #[test]
    fn caption_buttons_follow_the_desktop() {
        assert_eq!(caption_buttons(Some("appmenu:close"), "GNOME"), (false, false));
        assert_eq!(caption_buttons(Some("icon:minimize,maximize,close"), "KDE"), (true, true));
        assert_eq!(caption_buttons(Some(":minimize,close"), "XFCE"), (true, false));
        assert_eq!(caption_buttons(None, "KDE"), (true, true));
        assert_eq!(caption_buttons(Some("icon:minimize,maximize,close"), "sway"), (false, false));
        assert_eq!(caption_buttons(None, "Hyprland"), (false, false));
        assert_eq!(caption_buttons(None, "niri:GNOME"), (false, false));
    }
}

#[cfg(test)]
mod icon_tests {
    use gtk::prelude::*;

    /// Every icon name in the bundle, from its aliases.
    fn names() -> Vec<String> {
        let manifest = include_str!("icons.gresource.xml");
        let mut names: Vec<String> = manifest
            .split("alias=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .map(|alias| alias.split('.').next().unwrap().to_owned())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    const APPS_ONLY: &str = "[Icon Theme]\nName=Hicolor\nHidden=true\n\
        Directories=16x16/apps,256x256/apps,512x512/apps,scalable/apps\n\n\
        [16x16/apps]\nSize=16\nContext=Applications\nType=Threshold\n\n\
        [256x256/apps]\nSize=256\nContext=Applications\nType=Threshold\n\n\
        [512x512/apps]\nSize=512\nContext=Applications\nType=Threshold\n\n\
        [scalable/apps]\nSize=128\nMinSize=1\nMaxSize=512\nContext=Applications\nType=Scalable\n";

    const ACTIONS_ONLY: &str = "[Icon Theme]\nName=Hicolor\nHidden=true\n\
        Directories=16x16/actions,scalable/actions\n\n\
        [16x16/actions]\nSize=16\nContext=Actions\nType=Threshold\n\n\
        [scalable/actions]\nSize=128\nMinSize=1\nMaxSize=512\nContext=Actions\nType=Scalable\n";

    /// Notes each step on the real stderr (not captured by the test
    /// harness), so a crash inside GTK still shows where it happened.
    fn step(what: &str) {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "icon_tests: {what}");
    }

    /// Run in its own process by `bundled_icons_are_found_and_tinted`, with
    /// the environment of one setup: loads the icons the way the app does
    /// and checks that every one is found and drawn symbolic (tinted).
    #[gtk::test]
    #[ignore = "run in a child process by bundled_icons_are_found_and_tinted"]
    fn icon_lookup_child() {
        let setup = std::env::var("REZE_ICON_SETUP").unwrap_or_default();
        let display = gtk::gdk::Display::default().expect("a display");
        super::load_icons(&display);
        let theme = gtk::IconTheme::for_display(&display);
        step(&format!("{setup}: theme {:?}", theme.theme_name()));
        let names = names();
        assert!(names.len() > 40, "only {} icon names", names.len());
        for name in names {
            step(&format!("{setup}: {name}"));
            let icon = theme.lookup_icon(
                &name,
                &[],
                24,
                1,
                gtk::TextDirection::Ltr,
                gtk::IconLookupFlags::empty(),
            );
            let uri = icon.file().map(|file| file.uri().to_string()).unwrap_or_default();
            assert!(
                uri.starts_with("resource:///dev/supermd/icons/") && uri.contains(&name),
                "{setup}: {name} resolved to {uri:?}"
            );
            assert!(icon.is_symbolic(), "{setup}: {name} ({uri}) is not drawn as symbolic");
        }
        step(&format!("{setup}: all found and tinted"));
    }

    /// Needs the SVG loader for gdk-pixbuf (librsvg2-common), as every
    /// desktop has: without it GTK 4.18 finds no SVG icon at all.
    ///
    /// Looks every bundled icon up in a fresh process per setup: with the
    /// installed themes as they are, and with a hicolor index.theme in
    /// ~/.local/share/icons/hicolor that shadows the system one (GTK reads
    /// the first it finds) under an icon theme that does not exist, as on a
    /// desktop whose icon theme lacks our icons.
    #[test]
    fn bundled_icons_are_found_and_tinted() {
        let setups = [
            ("installed themes", None),
            ("apps-only hicolor index", Some(APPS_ONLY)),
            ("actions hicolor index", Some(ACTIONS_ONLY)),
        ];
        let mut failures = Vec::new();
        for (setup, index) in setups {
            let dir = tempfile::tempdir().unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args(["--exact", "chrome::icon_tests::icon_lookup_child"])
                .args(["--ignored", "--nocapture", "--test-threads=1"])
                .env("REZE_ICON_SETUP", setup);
            if let Some(index) = index {
                let hicolor = dir.path().join("data/icons/hicolor");
                std::fs::create_dir_all(&hicolor).unwrap();
                std::fs::write(hicolor.join("index.theme"), index).unwrap();
                let gtk = dir.path().join("config/gtk-4.0");
                std::fs::create_dir_all(&gtk).unwrap();
                std::fs::write(
                    gtk.join("settings.ini"),
                    "[Settings]\ngtk-icon-theme-name=NoSuchTheme\n",
                )
                .unwrap();
                child
                    .env("XDG_DATA_HOME", dir.path().join("data"))
                    .env("XDG_CONFIG_HOME", dir.path().join("config"));
            }
            let out = child.output().unwrap();
            let log = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let passed = out.status.success() && log.contains("all found and tinted");
            eprintln!("{setup}: {}", if passed { "ok" } else { "FAILED" });
            if !passed {
                let tail: Vec<&str> = log.lines().rev().take(12).collect();
                let tail: Vec<&str> = tail.into_iter().rev().collect();
                failures.push(format!("{setup} ({}):\n{}", out.status, tail.join("\n")));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    }
}

/// Run `changed` with `widget`'s width whenever it is resized (deferred to
/// idle, so it may change visibility freely). The widget's child is wrapped
/// in an overlay holding an untargetable tracker.
pub(super) fn on_width(widget: &impl IsA<gtk::Widget>, changed: impl Fn(i32) + 'static) {
    let widget = widget.as_ref();
    let tracker = gtk::DrawingArea::new();
    tracker.set_can_target(false);
    let changed = std::rc::Rc::new(changed);
    let last = std::rc::Rc::new(std::cell::Cell::new(-1));
    tracker.connect_resize(move |_, width, _| {
        if last.replace(width) == width {
            return;
        }
        let changed = changed.clone();
        glib::idle_add_local_once(move || changed(width));
    });
    let overlay = gtk::Overlay::new();
    if let Some(handle) = widget.downcast_ref::<gtk::WindowHandle>() {
        let child = handle.child();
        handle.set_child(gtk::Widget::NONE);
        overlay.set_child(child.as_ref());
        handle.set_child(Some(&overlay));
    } else if let Some(column) = widget.downcast_ref::<gtk::Box>() {
        // A vertical box: track its width from a zero-height row.
        tracker.set_content_height(0);
        column.append(&tracker);
        return;
    } else {
        return;
    }
    overlay.add_overlay(&tracker);
}

/// Show or hide the text of a `labeled_action` button (Qt drops it when
/// the window is narrow, leaving the round icon button).
pub(super) fn show_label(button: &gtk::Button, shown: bool) {
    if let Some(content) = button.child() {
        content.set_halign(gtk::Align::Center);
        if let Some(label) = content.last_child().and_downcast::<gtk::Label>() {
            label.set_visible(shown);
        }
    }
    if shown {
        button.add_css_class("labeled-action");
    } else {
        button.remove_css_class("labeled-action");
    }
}

pub(super) fn cap_width(view: &gtk::TextView, scroll: &gtk::ScrolledWindow) -> gtk::Overlay {
    let pane = gtk::Overlay::new();
    pane.set_child(Some(scroll));
    let size_tracker = gtk::DrawingArea::new();
    size_tracker.set_can_target(false);
    let weak = view.downgrade();
    size_tracker.connect_resize(move |_, width, _| {
        if let Some(view) = weak.upgrade().filter(|view| !view.has_css_class("source-code")) {
            let percent = crate::fonts::ReadingFont::get().map_or(90.0, |font| font.width());
            set_reading_margins(&view, width, percent);
        }
    });
    pane.add_overlay(&size_tracker);
    pane
}

pub(super) fn set_reading_margins(view: &gtk::TextView, width: i32, percent: f64) {
    if width <= 0 {
        return;
    }
    // As the Qt reader: the page is `percent` of the pane less a 16 px gutter
    // each side and the scrollbar, never narrower than 240 px.
    let target = (f64::from(width - 48) * percent / 100.0).max(240.0).round() as i32;
    let margin = ((width - target) / 2).max(8);
    if view.left_margin() != margin {
        view.set_left_margin(margin);
        view.set_right_margin(margin);
    }
    if let Some(reader) = view.downcast_ref::<crate::decorations::ReaderView>() {
        reader.resize_tables(width - 2 * margin);
    }
}

pub(super) fn modal_open(root: &gtk::Overlay) -> bool {
    let mut child = root.first_child();
    while let Some(widget) = child {
        if widget.has_css_class("modal-layer") {
            return true;
        }
        child = widget.next_sibling();
    }
    false
}

pub(super) type Close = Rc<dyn Fn()>;

pub(super) enum DialogSize {
    Centered(i32),
    /// Full window with no heading row; the contents bring their own.
    Bare,
    /// A centred pop-up sheet (width, max height) whose contents bring their
    /// own heading, like the Qt Settings pop-up.
    Sheet(i32, i32),
}

pub(super) fn dialog(
    root: &gtk::Overlay,
    title: &str,
    contents: &impl IsA<gtk::Widget>,
    size: DialogSize,
    after_close: impl FnOnce() + 'static,
) -> Close {
    let stage = gtk::Overlay::new();
    stage.add_css_class("modal-layer");
    let panel = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .accessible_role(gtk::AccessibleRole::Dialog)
        .build();
    panel.update_property(&[gtk::accessible::Property::Label(title), gtk::accessible::Property::Modal(true)]);
    panel.add_css_class("modal-panel");
    let full = matches!(size, DialogSize::Bare);
    let bare = matches!(size, DialogSize::Bare | DialogSize::Sheet(..));
    // The scrim: the page blurred and darkened once on opening, with the
    // panel's own frosted surface drawn under the panel.
    let page = root.child().filter(|_| !full);
    let shade: gtk::Widget = match &page {
        Some(page) => {
            panel.add_css_class("frosted");
            let radius = if matches!(size, DialogSize::Sheet(..)) { 32.0 } else { 27.0 };
            crate::glass::Backdrop::new(page, &panel, radius).upcast()
        }
        None => gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(),
    };
    shade.add_css_class("modal-scrim");
    stage.set_child(Some(&shade));
    move_window_on_drag(&shade);
    if full {
        panel.add_css_class("full-viewer");
    } else {
        panel.set_halign(gtk::Align::Center);
        panel.set_valign(gtk::Align::Center);
    }
    panel.set_overflow(gtk::Overflow::Hidden);
    let line = gtk::CenterBox::new();
    line.add_css_class("modal-heading");
    let title = gtk::Label::builder()
        .label(title)
        .ellipsize(pango::EllipsizeMode::End)
        .build();
    line.set_center_widget(Some(&title));
    let close_button = action_button("smd-close-symbolic", tr("Close"));
    close_button.add_css_class("icon-button");
    line.set_end_widget(Some(&close_button));
    if !bare {
        panel.append(&line);
    }
    panel.append(contents);
    stage.add_overlay(&panel);
    if let DialogSize::Centered(width) = size {
        panel.set_width_request(width.min((root.width() - 42).max(260)));
    }
    if let DialogSize::Sheet(width, height) = size {
        panel.add_css_class("sheet");
        panel.set_width_request(width.min((root.width() - 42).max(320)));
        panel.set_height_request(height.min((root.height() - 120).max(320)));
    }
    let prior_focus = root
        .root()
        .and_downcast::<gtk::Window>()
        .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
        .map(|focus| focus.downgrade());
    let after_close = RefCell::new(Some(after_close));
    let weak_root = root.downgrade();
    let weak_stage = stage.downgrade();
    let close: Close = Rc::new(move || {
        let (Some(root), Some(stage)) = (weak_root.upgrade(), weak_stage.upgrade()) else {
            return;
        };
        if stage.parent().is_none() {
            return;
        }
        root.remove_overlay(&stage);
        if let Some(body) = root.child() {
            body.set_sensitive(true);
        }
        if let Some(focus) = prior_focus.as_ref().and_then(glib::WeakRef::upgrade) {
            focus.grab_focus();
        }
        if let Some(after_close) = after_close.take() {
            after_close();
        }
    });
    let close_from_button = close.clone();
    close_button.connect_clicked(move |_| close_from_button());
    if !full {
        // Tap outside the panel and go, as Qt's pop-ups: the scrim closes it.
        let outside = gtk::GestureClick::new();
        let close_from_scrim = close.clone();
        outside.connect_released(move |gesture, _, _, _| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            close_from_scrim();
        });
        shade.add_controller(outside);
    }
    let key = gtk::EventControllerKey::new();
    key.set_propagation_phase(gtk::PropagationPhase::Capture);
    let close_from_key = close.clone();
    key.connect_key_pressed(move |_, key, _, _| {
        // Esc while a shortcut is being recorded only cancels the recording.
        if key == gdk::Key::Escape && !crate::shortcuts::recording() {
            close_from_key();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    stage.add_controller(key);
    if let Some(body) = root.child() {
        body.set_sensitive(false);
    }
    root.add_overlay(&stage);
    if !bare {
        close_button.grab_focus();
    }
    let weak = panel.downgrade();
    crate::motion::spring(
        &panel,
        0.0,
        1.0,
        move |value| {
            if let Some(panel) = weak.upgrade() {
                if !full {
                    panel.set_margin_top((14.0 + 34.0 * (1.0 - value)).max(0.0).round() as i32);
                }
                panel.set_opacity((0.45 + value * 0.55).clamp(0.0, 1.0));
            }
        },
        || {},
    );
    close
}

pub(super) fn prompt(
    root: &gtk::Overlay,
    title: &str,
    detail: &str,
    destructive: Option<(&str, impl FnOnce() + 'static)>,
) {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 20);
    body.add_css_class("prompt-content");
    let text = gtk::Label::builder()
        .label(detail)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .build();
    body.append(&text);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    body.append(&actions);
    let cancel = gtk::Button::with_label(if destructive.is_some() {
        tr("Keep editing")
    } else {
        tr("Close")
    });
    cancel.add_css_class("pill");
    actions.append(&cancel);
    let action = destructive.map(|(label, callback)| {
        let button = gtk::Button::with_label(label);
        button.add_css_class("pill");
        button.add_css_class("danger");
        actions.append(&button);
        (button, callback)
    });
    let close = dialog(root, title, &body, DialogSize::Centered(490), || {});
    let abort = close.clone();
    cancel.connect_clicked(move |_| abort());
    cancel.grab_focus();
    if let Some((button, callback)) = action {
        let callback = RefCell::new(Some(callback));
        button.connect_clicked(move |_| {
            close();
            if let Some(callback) = callback.take() {
                callback();
            }
        });
    }
}

/// The unsaved-changes prompt (reze_services::unsaved): Don't save |
/// Cancel | Save, Save the accent default for Enter, Escape cancels.
pub(super) fn save_prompt(root: &gtk::Overlay, name: &str, choose: impl FnOnce(unsaved::Choice) + 'static) {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 20);
    body.add_css_class("prompt-content");
    let text = gtk::Label::builder()
        .label(tr(unsaved::BODY))
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .build();
    body.append(&text);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    body.append(&actions);
    let title = unsaved::title(tr(unsaved::TITLE), name);
    let choose = Rc::new(RefCell::new(Some(choose)));
    let buttons: Vec<(gtk::Button, unsaved::Choice)> = unsaved::BUTTONS
        .iter()
        .map(|&choice| {
            let button = gtk::Button::with_label(tr(choice.label()));
            button.add_css_class("pill");
            if choice == unsaved::DEFAULT {
                button.add_css_class("suggested-action");
            }
            actions.append(&button);
            (button, choice)
        })
        .collect();
    let close = dialog(root, &title, &body, DialogSize::Centered(490), || {});
    for &(ref button, choice) in &buttons {
        let (close, choose) = (close.clone(), choose.clone());
        button.connect_clicked(move |_| {
            close();
            if let Some(choose) = choose.borrow_mut().take() {
                choose(choice);
            }
        });
        if choice == unsaved::DEFAULT {
            button.grab_focus();
        }
    }
}

/// A short confirmation ("Copied") in the toast style; a new one replaces
/// the previous instead of stacking up.
pub(super) fn brief_toast(root: &gtk::Overlay, text: &str) {
    thread_local! {
        static LAST: RefCell<Option<Close>> = const { RefCell::new(None) };
    }
    if let Some(close) = LAST.with(|last| last.borrow_mut().take()) {
        close();
    }
    let close = toast(root, text, None::<(&str, fn())>);
    LAST.with(|last| *last.borrow_mut() = Some(close.clone()));
    glib::timeout_add_local_once(Duration::from_millis(1500), move || close());
}

pub(super) fn toast(
    root: &gtk::Overlay,
    text: &str,
    action: Option<(&str, impl Fn() + 'static)>,
) -> Close {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("status-toast");
    row.set_halign(gtk::Align::Center);
    row.set_valign(gtk::Align::End);
    let label = gtk::Label::builder()
        .label(text)
        .max_width_chars(58)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .build();
    row.append(&label);
    let timed = action.is_none();
    if let Some((label, callback)) = action {
        let button = gtk::Button::with_label(label);
        button.add_css_class("pill");
        button.connect_clicked(move |_| callback());
        row.append(&button);
    }
    let weak_root = root.downgrade();
    let weak_row = row.downgrade();
    let close: Close = Rc::new(move || {
        if let (Some(root), Some(row)) = (weak_root.upgrade(), weak_row.upgrade()) {
            if row.parent().is_some() {
                root.remove_overlay(&row);
            }
        }
    });
    if timed {
        let button = action_button("smd-close-symbolic", tr("Dismiss"));
        button.add_css_class("icon-button");
        let dismiss = close.clone();
        button.connect_clicked(move |_| dismiss());
        row.append(&button);
        let dismiss = close.clone();
        glib::timeout_add_local_once(Duration::from_secs(5), move || dismiss());
    }
    root.add_overlay(&row);
    // Screen readers hear the message without focus moving to it.
    row.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
    let weak = row.downgrade();
    crate::motion::spring(
        &row,
        0.0,
        1.0,
        move |value| {
            if let Some(row) = weak.upgrade() {
                row.set_opacity(value.clamp(0.0, 1.0));
            }
        },
        || {},
    );
    close
}

/// A Material menu of note actions under `anchor`, as the Qt
/// `NoteContextMenu`: icon, label and shortcut per row.
/// `footer`, when given, closes the list (e.g. the note's counts).
pub(super) fn action_menu(
    anchor: &gtk::Button,
    items: &[(&str, &str, &str, &str)],
    footer: Option<&gtk::Widget>,
) -> gtk::Popover {
    let popover = gtk::Popover::builder()
        .has_arrow(false)
        .autohide(true)
        .position(gtk::PositionType::Bottom)
        .css_classes(["smd-menu"])
        .build();
    popover.set_parent(anchor);
    crate::glass::quiet_parent_tip(&popover);
    popover.set_offset(0, 6);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    list.set_width_request(250);
    for &(icon, label, shortcut, action) in items {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let image = gtk::Image::from_icon_name(icon);
        image.set_pixel_size(20);
        row.append(&image);
        row.append(
            &gtk::Label::builder()
                .label(label)
                .xalign(0.0)
                .hexpand(true)
                .build(),
        );
        if !shortcut.is_empty() {
            row.append(
                &gtk::Label::builder()
                    .label(shortcut)
                    .css_classes(["menu-shortcut"])
                    .build(),
            );
        }
        let button = gtk::Button::builder()
            .child(&row)
            .action_name(action)
            .css_classes(["menu-row"])
            .build();
        button.update_property(&[gtk::accessible::Property::Label(label)]);
        let owner = popover.downgrade();
        button.connect_clicked(move |_| {
            if let Some(popover) = owner.upgrade() {
                popover.popdown();
            }
        });
        list.append(&button);
    }
    if let Some(footer) = footer {
        list.append(footer);
    }
    popover.set_child(Some(&list));
    crate::glass::frost(&popover, 23.0, "surface-low");
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
    popover
}

/// A scrollbar that fades out after a moment without scrolling or hover and
/// returns on the next scroll, like the Qt reader's scroll indicators.
/// Returns a function that shows it again (e.g. when the pointer nears it).
pub(crate) fn autohide(bar: &gtk::Scrollbar) -> std::rc::Rc<dyn Fn()> {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    bar.add_css_class("autohide");
    bar.add_css_class("idle");
    let timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let hovered = Rc::new(Cell::new(false));
    let wake = {
        let bar = bar.downgrade();
        let timer = timer.clone();
        let hovered = hovered.clone();
        Rc::new(move || {
            let Some(bar) = bar.upgrade() else { return };
            bar.remove_css_class("idle");
            if let Some(source) = timer.borrow_mut().take() {
                source.remove();
            }
            let weak = bar.downgrade();
            let slot = timer.clone();
            let hovered = hovered.clone();
            *timer.borrow_mut() = Some(glib::timeout_add_local_once(
                std::time::Duration::from_millis(1400),
                move || {
                    slot.borrow_mut().take();
                    if let Some(bar) = weak.upgrade() {
                        if !hovered.get() {
                            bar.add_css_class("idle");
                        }
                    }
                },
            ));
        })
    };
    let on_change = wake.clone();
    bar.adjustment().connect_value_changed(move |_| on_change());
    let motion = gtk::EventControllerMotion::new();
    let (enter_hover, enter_wake) = (hovered.clone(), wake.clone());
    motion.connect_enter(move |_, _, _| {
        enter_hover.set(true);
        enter_wake();
    });
    let leave_wake = wake.clone();
    motion.connect_leave(move |_| {
        hovered.set(false);
        leave_wake();
    });
    bar.add_controller(motion);
    wake
}

/// The narrowest and widest the side panel may be dragged.
const SIDEBAR_MIN: i32 = 220;
const SIDEBAR_MAX: i32 = 560;

/// The side panel at its saved width, with a drag handle on its right
/// edge to widen it (long headings in Contents, deep folders). The width
/// is kept in the settings file when the drag ends.
pub(super) fn resizable_sidebar(panel: &gtk::Box) -> gtk::Box {
    let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let saved = crate::fonts::settings().integer("Window", "SidebarWidth").ok();
    if let Some(width) = saved {
        panel.set_size_request(width.clamp(SIDEBAR_MIN, SIDEBAR_MAX), -1);
    }
    panel.set_hexpand(false);
    frame.append(panel);
    let handle = gtk::Box::new(gtk::Orientation::Vertical, 0);
    handle.add_css_class("sidebar-resize");
    handle.set_cursor_from_name(Some("col-resize"));
    crate::glass::tip(&handle, tr("Drag to resize the side panel"));
    handle.set_accessible_role(gtk::AccessibleRole::Separator);
    handle.update_property(&[gtk::accessible::Property::Label(tr("Drag to resize the side panel"))]);
    let drag = gtk::GestureDrag::new();
    let start = std::rc::Rc::new(std::cell::Cell::new(0));
    let (target, origin) = (panel.downgrade(), start.clone());
    drag.connect_drag_begin(move |_, _, _| {
        if let Some(panel) = target.upgrade() {
            origin.set(panel.width());
        }
    });
    let (target, origin) = (panel.downgrade(), start.clone());
    drag.connect_drag_update(move |_, dx, _| {
        if let Some(panel) = target.upgrade() {
            let width = (f64::from(origin.get()) + dx).round() as i32;
            panel.set_size_request(width.clamp(SIDEBAR_MIN, SIDEBAR_MAX), -1);
        }
    });
    let target = panel.downgrade();
    drag.connect_drag_end(move |_, _, _| {
        if let Some(panel) = target.upgrade() {
            let width = panel.width_request().clamp(SIDEBAR_MIN, SIDEBAR_MAX);
            crate::fonts::update_settings(|file| file.set_integer("Window", "SidebarWidth", width));
        }
    });
    handle.add_controller(drag);
    frame.append(&handle);
    frame
}
