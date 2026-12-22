//! Reze on GPUI: one desktop app for macOS, Linux and Windows,
//! drawn on the GPU, on the shared Rust document engine (`smd-core`). The
//! GTK app (`desktop/linux-gtk`) is the reference for every screen.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod a11y;
mod actions;
mod agent_clients;
mod agents;
mod agents_page;
#[cfg(target_os = "linux")]
mod app_dirs;
mod app_pages;
mod chrome;
mod clipboard;
mod connected;
mod focus_ring;
mod cloudflared;
mod crisp;
mod drag_ghost;
mod dropdown;
mod mac_color;
mod assets;
mod bidi;
mod artwork;
mod export;
mod edit_keys;
mod export_dialog;
mod folder_search;
mod font_picker;
mod fonts;
mod glass;
mod gif;
mod gtk_ini;
mod i18n;
mod keymap;
mod launcher;
mod links;
mod incremental;
#[cfg(not(target_os = "macos"))]
mod instance;
mod live;
mod material;
mod mcp;
mod media;
mod memory;
mod migrate08;
mod menu;
mod menus;
mod motion;
#[cfg(target_os = "macos")]
mod open_files_macos;
mod note_view;
mod page;
mod paste;
mod palette;
mod pattern;
mod python_page;
mod pictures;
mod positions;
mod read;
mod read_find;
mod slash_menu;
mod wikilink_menu;
mod reading;
mod repair_panel;
mod richtext;
mod scroll_anchor;
mod select;
mod settings;
mod seed_picker;
mod session_store;
mod settings_panel;
mod sidebar_icon;
mod snapshot;
mod source_chrome;
mod split_sync;
mod stand_in;
mod spell;
mod style;
mod switcher;
mod text_field;
mod theme;
mod theme_controls;
mod toast;
mod tooltip;
mod updater;
mod viewer;
mod watch;
mod zoom;
mod zoom_preview;
mod http;
mod web_images;
mod web_preview;
mod workspace;
mod youtube;

// Platform-free pieces shared with the AppKit app, by path.
#[path = "../../macos-native/src/note.rs"]
#[allow(dead_code)]
mod note;
#[path = "../../macos-native/src/session.rs"]
#[allow(dead_code)]
mod session;
#[path = "../../macos-native/src/drafts.rs"]
#[allow(dead_code)]
mod drafts;
#[path = "../../macos-native/src/recent.rs"]
#[allow(dead_code)]
mod recent;
#[path = "../../macos-native/src/find.rs"]
#[allow(dead_code)]
mod find;
#[path = "../../macos-native/src/seed.rs"]
#[allow(dead_code)]
mod seed;
#[path = "../../macos-native/src/render_cache.rs"]
#[allow(dead_code)]
mod render_cache;
#[path = "../../macos-native/src/proofread.rs"]
#[allow(dead_code)]
mod proofread;
#[path = "../../macos-native/src/python.rs"]
#[allow(dead_code)]
mod python;
#[path = "../../macos-native/src/visual.rs"]
#[allow(dead_code)]
mod visual_core;
mod visual;
#[path = "../../macos-native/src/layout.rs"]
#[allow(dead_code)]
mod layout;
#[path = "../../macos-native/src/hang.rs"]
#[allow(dead_code)]
mod hang;
#[path = "../../macos-native/src/properties.rs"]
#[allow(dead_code)]
mod properties;
#[path = "../../macos-native/src/closed_tabs.rs"]
#[allow(dead_code)]
mod closed_tabs;
// The GTK app's SVG theming and the Windows app's folder walker, as the
// AppKit app shares them.
#[path = "../../linux-gtk/src/math_break.rs"]
mod math_break;
use smd_document::svg_theme;
#[path = "../../windows-native/src/workspace.rs"]
#[allow(dead_code)]
mod workspace_tree;

use std::path::PathBuf;

use gpui::{px, size, App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions};

/// The notes and folder named on the command line, as absolute paths
/// (GTK's `gio::File`): the session, recent notes and reading places are
/// kept by path and read again from another working folder.
fn arguments(given: impl Iterator<Item = std::ffi::OsString>) -> (Vec<PathBuf>, Option<PathBuf>) {
    let mut notes = Vec::new();
    let mut folder = None;
    for argument in given {
        let path = PathBuf::from(argument);
        let path = std::path::absolute(&path).unwrap_or(path);
        if path.is_dir() {
            folder = Some(path);
        } else if path.exists() {
            notes.push(path);
        }
    }
    (notes, folder)
}

#[test]
fn command_line_paths_are_kept_absolute() {
    let (notes, folder) = arguments(["Cargo.toml", "src", "no-such-note.md"].into_iter().map(Into::into));
    assert_eq!(notes.len(), 1);
    assert!(notes[0].is_absolute() && notes[0].ends_with("Cargo.toml"));
    assert!(folder.is_some_and(|folder| folder.is_absolute() && folder.ends_with("src")));
}

/// GTK's surfaces are a hair under opaque (see `palette::window_paper`),
/// so the compositor blurs the desktop behind the window; on Windows that is
/// its own acrylic, which "Transparency effects" in Settings turns off.
fn window_background() -> gpui::WindowBackgroundAppearance {
    if cfg!(any(target_os = "linux", windows)) {
        gpui::WindowBackgroundAppearance::Blurred
    } else {
        gpui::WindowBackgroundAppearance::Opaque
    }
}

/// GTK's window, 1440 × 920, centred. On Windows a screen without room for
/// it (a 1080p laptop at 125 % has 1536 × 816 above the taskbar) opens it
/// maximized, and restoring gives a window with the desktop around it.
fn window_bounds(cx: &App) -> WindowBounds {
    let wanted = size(px(1440.0), px(920.0));
    let work = cx.primary_display().map(|display| display.visible_bounds()).filter(|_| cfg!(windows));
    match work {
        Some(work) if !fits_with_margin(wanted, work.size) => {
            let restored = size(wanted.width.min(work.size.width * 0.86), wanted.height.min(work.size.height * 0.86));
            WindowBounds::Maximized(Bounds::centered_at(work.center(), restored))
        }
        _ => WindowBounds::Windowed(Bounds::centered(None, wanted, cx)),
    }
}

fn fits_with_margin(wanted: gpui::Size<gpui::Pixels>, work: gpui::Size<gpui::Pixels>) -> bool {
    wanted.width <= work.width * 0.96 && wanted.height <= work.height * 0.96
}

#[test]
fn laptop_screens_open_maximized() {
    let fits = |width: f32, height: f32| fits_with_margin(size(px(1440.0), px(920.0)), size(px(width), px(height)));
    // The work area above a 48 px taskbar: 1080p at 100, 125 and 150 %,
    // then 1440p and 2160p at 150 %.
    assert!(fits(1920.0, 1032.0));
    assert!(!fits(1536.0, 816.0));
    assert!(!fits(1280.0, 672.0));
    assert!(!fits(1706.0, 912.0));
    assert!(fits(2560.0, 1392.0));
}

pub fn open_window(notes: Vec<PathBuf>, folder: Option<PathBuf>, restore: crate::session::Window, cx: &mut App) {
    let bounds = window_bounds(cx);
    let options = WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some("Reze".into()),
            appears_transparent: true,
            traffic_light_position: Some(gpui::point(px(20.0), px(22.0))),
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: window_background(),
        window_min_size: Some(size(px(360.0), px(420.0))),
        app_id: Some(app_pages::application_id().into()),
        low_power_frame_interval: settings::saver_interval(settings::saver_rate(&theme::load())),
        ..Default::default()
    };
    let opening = gpui_material_foundation::MaterialRoot::open_window(options, cx, move |window, cx| {
        let view = cx.new(|cx| workspace::Workspace::new(notes, folder, restore, window, cx));
        let palette = view.read(cx).palette.clone();
        material::apply(&palette, window, cx);
        memory::watch_frames(window);
        window.on_next_frame(|_, _| mac_color::use_srgb());
        view
    });
    cx.spawn(async move |_| {
        if let Err(error) = opening.await {
            log::error!("could not open a window: {error:#}");
            crate::memory::window_failed();
        }
    })
    .detach();
}

fn main() {
    // Super MD's settings folders become Reze's before anything reads them.
    #[cfg(target_os = "linux")]
    app_dirs::migrate();
    // Before any thread starts (GTK's main does the same first).
    memory::tune_allocator();
    // Commands the 0.8 packages' `reze` had, which its updater, `install.sh`
    // and agent configurations still run: they must not open a window.
    match std::env::args_os().nth(1).as_deref().and_then(|arg| arg.to_str()) {
        Some("--version" | "-V") => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("desktop-integration") => {
            let args: Vec<String> = std::env::args().skip(2).collect();
            std::process::exit(launcher::command(&args));
        }
        _ => {}
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("agent")) {
        match std::env::args_os().nth(2).as_deref().and_then(|s| s.to_str()) {
            // 0.8's GTK app registered `agent mcp --live-sessions-dir …`.
            Some("mcp") if std::env::args_os().any(|arg| arg == "--live-sessions-dir") => {
                if let Err(error) = mcp::run() {
                    eprintln!("Reze MCP: {error}");
                    std::process::exit(1);
                }
                return;
            }
            Some("mcp") if !std::env::args_os().any(|arg| arg == "--root" || arg == "--quick-tunnel") => {
                if let Err(error) = mcp::tunnel() {
                    eprintln!("Reze Cloud MCP: {error}");
                    std::process::exit(1);
                }
                return;
            }
            Some("cloudflared") => {
                let args: Vec<String> =
                    std::env::args_os().skip(3).map(|arg| arg.to_string_lossy().into_owned()).collect();
                std::process::exit(cloudflared::main(&args));
            }
            _ => {}
        }
    }
    // The 0.8 packages' other command-line tools are not part of this app:
    // say so rather than open a window on their arguments.
    if matches!(std::env::args().nth(1).as_deref(), Some("agent" | "engine" | "remove-user-install")) {
        eprintln!("This version of Reze has no command-line tools. AI agents connect with `reze --live-mcp` (Settings › AI agents).");
        std::process::exit(2);
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--live-mcp")) {
        if let Err(error) = mcp::run() { eprintln!("Reze MCP: {error}"); std::process::exit(1); }
        return;
    }
    // Still before any thread starts: it may set the Vulkan loader's
    // environment (GTK's skip_software_vulkan). Only the windowed app.
    memory::skip_software_vulkan();
    env_logger::Builder::from_env(env_logger::Env::default().filter_or("REZE_LOG", "warn")).init();
    let (notes, folder) = arguments(std::env::args_os().skip(1));
    // One Reze writes the session: a note opened from the desktop goes to the
    // copy already running (the Mac does this itself).
    #[cfg(not(target_os = "macos"))]
    let Some(launches) = instance::claim(&notes, folder.as_deref()) else {
        return;
    };
    // Before anything reads settings or the session.
    migrate08::run();
    i18n::init();
    crate::reading::apply(&crate::theme::load());
    let app = gpui_platform::application().with_assets(assets::Assets);
    #[cfg(target_os = "macos")]
    let opened = open_files_macos::listen(&app);
    app.run(move |cx: &mut App| {
        fonts::register(cx);
        // The desktop's text scaling, before the theme's type is set, and
        // again whenever it changes (GTK's `connect_gtk_xft_dpi_notify`).
        crate::theme::read_system_text_scale(cx);
        cx.on_text_scale_factor_change(|cx| {
            if !crate::theme::read_system_text_scale(cx) {
                return;
            }
            for (workspace, handle) in crate::agents::workspaces() {
                let Some(workspace) = workspace.upgrade() else { continue };
                let _ = handle.update(cx, |_, window, cx| workspace.update(cx, |this, cx| this.reread_settings(window, cx)));
            }
        })
        .detach();
        let system_dark = workspace::is_dark(cx.window_appearance());
        material::init(&palette::Palette::resolve(&crate::theme::load(), system_dark), cx);
        actions::bind(cx);
        cx.background_executor().spawn(async { launcher::integrate() }).detach();
        // Skill copies installed into agents follow this version (GTK).
        cx.background_executor().spawn(async { agent_clients::sync_installed_skills() }).detach();
        menus::set(cx);
        text_field::bind(cx);
        viewer::bind(cx);
        agents::install(cx);
        agents::restore();
        // The bridge's discovery record and any tunnel go with the app.
        cx.on_app_quit(|_| {
            // Every window's tabs, before the windows are torn down.
            crate::session_store::quit();
            // A downloaded update goes in now that every note is answered for.
            updater::install_on_quit();
            reze_services::cloud_mcp::shutdown();
            reze_services::agent_bridge::stop();
            // Running cells, pip and installs end with their helpers.
            crate::python::shutdown();
            async {}
        })
        .detach();
        // Quit asks about unsaved notes window by window, as GTK's.
        // Deferred: the shortcut arrives while its window is still being
        // dispatched to, and gpui can't update a window mid-dispatch, so
        // asking it then failed and quit without the prompt.
        cx.on_action(|_: &actions::Quit, cx| {
            updater::cancel_restart();
            cx.defer(workspace::quit)
        });
        cx.on_action(|_: &actions::NewWindow, cx| open_window(Vec::new(), None, Default::default(), cx));
        // GTK restores the session even when launched with files. Open
        // those last, so the requested note takes focus over the saved tab.
        let mut windows = if settings::startup() == "new" { Vec::new() } else { session::read() };
        let last = windows.pop().unwrap_or_default();
        for window in windows {
            open_window(Vec::new(), None, window, cx);
        }
        open_window(notes, folder, last, cx);
        #[cfg(not(target_os = "macos"))]
        instance::serve(launches, cx);
        #[cfg(target_os = "macos")]
        open_files_macos::serve(opened, cx);
        cx.activate(true);
        // Start-up leaves freed heap behind (parsing, fonts, the first
        // layout): hand it back once the first window has settled (GTK's
        // connect_activate).
        memory::trim_soon();
    });
}
