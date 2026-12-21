//! Opening web links. Every link Reze opens goes through [`open_uri`],
//! which brings the browser forward under Hyprland (`hypr_focus`).

use gtk::gio;

#[path = "hypr_focus.rs"]
mod hypr_focus;

/// Opens `uri` with the system handler, then (for web links under Hyprland)
/// brings the browser to the front. `done` gets the launch result.
pub fn open_uri(
    window: Option<&gtk::Window>,
    uri: &str,
    done: impl FnOnce(Result<(), gtk::glib::Error>) + 'static,
) {
    let focus = hypr_focus::watch(uri);
    gtk::UriLauncher::new(uri).launch(window, gio::Cancellable::NONE, move |result| {
        if let Some(launched) = focus {
            let _ = launched.send(result.is_ok());
        }
        done(result);
    });
}
