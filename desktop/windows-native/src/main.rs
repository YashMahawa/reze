#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod access;
mod perf_log;
#[cfg(any(windows, test))]
mod accents;
#[cfg(any(windows, test))]
mod animation;
#[cfg(windows)]
mod callout;
#[cfg(windows)]
mod chrome;
#[cfg(windows)]
mod clipboard;
#[cfg(any(windows, test))]
mod dib;
#[cfg(any(windows, test))]
mod editor;
#[cfg(windows)]
mod export;
#[cfg(any(windows, test))]
mod find;
#[cfg(any(windows, test))]
mod folding;
#[cfg(windows)]
mod fonts;
#[cfg(any(windows, test))]
mod formulas;
mod i18n;
#[cfg(windows)]
mod pdf_options;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod live;
#[cfg(any(windows, test))]
mod live_blocks;
#[cfg(windows)]
mod live_art;
#[cfg(windows)]
mod live_embeds;
#[cfg(any(windows, test))]
mod live_inline;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod picker;
#[cfg(windows)]
mod notice;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod presenter;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod shortcuts;
#[cfg(any(windows, test))]
mod projection;
#[cfg(any(windows, test))]
mod python;
#[cfg(windows)]
mod read_layout;
#[cfg(windows)]
mod read_surface;
#[cfg(windows)]
mod reader;
#[cfg(windows)]
mod repair;
#[cfg(windows)]
mod guide;
#[cfg(any(windows, test))]
mod split_sync;
#[cfg(any(windows, test))]
mod source_position;
#[cfg(any(windows, test))]
mod system;
#[cfg(any(windows, test))]
mod task_box;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod share;
#[cfg(any(windows, test))]
mod window_drafts;
#[cfg(any(windows, test))]
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "../../linux-gtk/src/seed.rs"]
mod seed;
#[cfg(windows)]
mod agent_clients;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod sidebar;
#[cfg(any(windows, test))]
mod storage;
#[cfg(windows)]
#[path = "../../linux-gtk/src/svg_theme.rs"]
mod svg_theme;
pub(crate) use smd_document::syntax;
#[cfg(windows)]
mod spelling;
#[cfg(windows)]
mod link_tip;
#[cfg(any(windows, test))]
mod text_field;
#[cfg(windows)]
mod tips;
#[cfg(windows)]
mod uia;
#[cfg_attr(not(windows), allow(dead_code))]
mod update;
#[cfg(any(windows, test))]
mod workspace;

#[cfg(windows)]
pub(crate) fn engine_path() -> Option<std::path::PathBuf> {
    std::env::var_os("SUPERMD_ENGINE_PATH")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .map(|path| path.with_file_name("smd-engine.exe"))
        })
        .filter(|path| path.is_file())
}

fn main() {
    #[cfg(windows)]
    {
        // A panic in a window callback ends the process; say why first,
        // and keep it in %LOCALAPPDATA%\Reze\crash.log.
        std::panic::set_hook(Box::new(|info| {
            let text = format!("{info}\n{}", std::backtrace::Backtrace::force_capture());
            if let Some(dir) = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Reze")) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("crash.log"), &text);
            }
            let message: Vec<u16> = format!("Reze stopped because of a bug:\n\n{info}").encode_utf16().chain([0]).collect();
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    windows_sys::w!("Reze"),
                    windows_sys::Win32::UI::WindowsAndMessaging::MB_OK | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                );
            }
        }));
    }
    #[cfg(windows)]
    platform::run();
    #[cfg(not(windows))]
    eprintln!("This Reze preview runs on Windows.");
}
