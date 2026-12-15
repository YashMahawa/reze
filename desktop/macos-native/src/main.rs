//! Reze for macOS: a native AppKit window (through objc2) on the shared Rust
//! document engine. Text is drawn by TextKit (NSTextView), so selection,
//! find, spelling, dictation and accessibility come from the system.

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
use reze_services::{agent_bridge, cloud_mcp};
#[cfg(any(target_os = "macos", all(test, unix)))]
#[allow(dead_code)] // Settings page entry points.
mod agent_clients;
#[cfg(target_os = "macos")]
mod context;
#[cfg(target_os = "macos")]
mod dialog;
#[cfg(target_os = "macos")]
mod export_sheet;
#[cfg(target_os = "macos")]
mod repair_sheet;
#[cfg(target_os = "macos")]
mod shortcuts;
#[cfg(target_os = "macos")]
mod pdf_sheet;
#[cfg(target_os = "macos")]
mod popmenu;
#[cfg(target_os = "macos")]
mod progress;
#[cfg(target_os = "macos")]
mod scroller;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod chrome_layout;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod properties;
#[cfg(target_os = "macos")]
mod props_card;
#[cfg(target_os = "macos")]
mod chrome;
#[cfg(target_os = "macos")]
mod cells;
#[cfg(target_os = "macos")]
mod python_settings;
#[cfg(target_os = "macos")]
mod figures;
// Platform-free parts, also built (and tested) on other systems.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod layout;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod export;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod drafts;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod images;
mod note;
// Read's formulas, figures and pictures, drawn off the main thread.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod render_cache;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod read_patch;
// Handler timings for the performance probe.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod perf;
#[cfg(target_os = "macos")]
mod pictures;
// Python cells: the interpreter, the runner and packages (platform-free).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod python;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod recent;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod tabs;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod search;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod find;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod hang;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod reading;
#[cfg(target_os = "macos")]
mod find_bar;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod seed;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod session;
#[cfg(target_os = "macos")]
mod settings;
#[cfg(target_os = "macos")]
mod settings_panel;
#[cfg(target_os = "macos")]
mod segments;
#[cfg(target_os = "macos")]
mod pairs;
#[cfg(target_os = "macos")]
mod slash;
#[cfg(any(target_os = "macos", test))]
mod caret_query;
#[cfg(target_os = "macos")]
mod quick_switcher;
#[cfg(target_os = "macos")]
mod closed_tabs;
#[cfg(target_os = "macos")]
mod positions;
#[cfg(target_os = "macos")]
mod wide;
#[cfg(any(target_os = "macos", all(test, unix)))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod i18n;
#[cfg(target_os = "macos")]
mod gutter;
#[cfg(target_os = "macos")]
mod agents_page;
#[cfg(target_os = "macos")]
mod agents_cloud;
#[cfg(target_os = "macos")]
mod source_status;
#[cfg(any(target_os = "macos", test))]
mod folding;
#[cfg(target_os = "macos")]
mod fonts;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod stepnav;
#[cfg(target_os = "macos")]
mod steps;
#[cfg(target_os = "macos")]
mod settings_writing;
#[cfg(target_os = "macos")]
mod sidebar;
#[cfg(target_os = "macos")]
mod spell;
#[cfg(target_os = "macos")]
mod search_panel;
#[cfg(target_os = "macos")]
mod split;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod live_edit;
// Live's widget bookkeeping (platform-free).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod live_plan;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod proofread;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod page_focus;
#[cfg(target_os = "macos")]
mod page_access;
#[cfg(target_os = "macos")]
mod drawn_access;
#[cfg(target_os = "macos")]
mod live_widgets;
#[cfg(target_os = "macos")]
mod swatches;
#[cfg(target_os = "macos")]
mod youtube;
#[cfg(target_os = "macos")]
mod web_images;
// The Windows app's folder walker, shared.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[path = "../../windows-native/src/workspace.rs"]
mod workspace;
#[cfg(target_os = "macos")]
mod style;
// The GTK app's SVG theming, shared by path as the Windows app does.
#[path = "../../linux-gtk/src/svg_theme.rs"]
#[allow(dead_code)]
mod svg_theme;
// The GTK app's task checkbox geometry, so a box looks the same on both.
#[path = "../../linux-gtk/src/task_box.rs"]
mod task_box;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod theme;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod visual;

#[cfg(target_os = "macos")]
fn main() {
    i18n::init();
    fonts::register_all();
    app::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Reze for macOS runs only on macOS.");
}
