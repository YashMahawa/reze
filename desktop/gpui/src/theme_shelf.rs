//! Settings › Appearance › Custom theme: the imported themes, to choose,
//! rename and remove, and the one-file Import and Export. The library and
//! the file format are `reze_core::theme_library`, shared with Android.

use std::path::{Path, PathBuf};

use gpui::prelude::*;
use gpui::{div, px, AnyElement, ClickEvent, Context, Entity, FontWeight, SharedString, Subscription, Window};
use serde_json::{json, Value};
use reze_core::theme_library::{self, Entry};

use crate::a11y::Named;
use crate::focus_ring::KeyFocus;
use crate::i18n::{tr, trf, UiLayout};
use crate::palette::Palette;
use crate::text_field::{FieldEvent, TextField};
use crate::workspace::Workspace;

/// What the open Settings window knows of the library.
#[derive(Default)]
pub struct Shelf {
    /// Read from disk when next shown.
    entries: Option<Vec<Entry>>,
    renaming: Option<(String, Entity<TextField>, Subscription)>,
    /// The theme whose removal waits to be confirmed.
    removing: Option<String>,
}

impl Shelf {
    pub fn stale(&mut self) {
        self.entries = None;
    }
}

fn root() -> Result<PathBuf, String> {
    crate::theme::config_dir().map(|dir| dir.join("themes")).ok_or_else(|| "no settings folder".to_owned())
}

fn message(error: anyhow::Error) -> String {
    format!("{error:#}")
}

/// A theme and the library entry it is, when it is one.
pub type Imported = Result<(String, Value), String>;

/// Copy the theme file at `path` into the library.
pub fn import(path: &Path) -> Imported {
    let root = root()?;
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let entry = theme_library::install(&root, path, &name).map_err(message)?;
    let theme = theme_library::load(&root, &entry.id).map_err(message)?;
    Ok((entry.id, theme))
}

/// The theme to export and the file name to suggest.
pub fn export_target(settings: &Value) -> (Value, String) {
    let theme = crate::theme::document(settings);
    let name = theme["name"].as_str().unwrap_or("My theme").replace(['/', '\\', ':'], "-");
    let name = format!("{name}.{}", theme_library::export_extension(&theme));
    (theme, name)
}

pub fn export(theme: &Value, path: &Path) -> Result<(), String> {
    let bytes = theme_library::export(&root()?, theme).map_err(message)?;
    std::fs::write(path, bytes).map_err(|error| error.to_string())
}

/// The library's entries; first keeping a theme an earlier version left only
/// in the settings.
fn entries(settings: &Value) -> Vec<Entry> {
    let Ok(root) = root() else { return Vec::new() };
    let theme = &settings["theme"];
    if theme["variants"].is_object() && settings["themeId"].is_null() && !crate::theme_controls::presets().contains(theme) {
        if let Ok(entry) = theme_library::adopt(&root, theme) {
            if let Ok(loaded) = theme_library::load(&root, &entry.id) {
                let _ = crate::theme::save("theme", loaded);
                let _ = crate::theme::save("themeId", json!(entry.id));
            }
        }
    }
    theme_library::list(&root)
}

impl Workspace {
    /// Use `theme` (null for the built-in look), a library entry or not.
    pub fn choose_theme(&mut self, theme: Value, id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let saved = crate::theme::save("theme", theme).and_then(|_| crate::theme::save("themeId", id.map_or(Value::Null, |id| json!(id))));
        match saved {
            Ok(_) => self.settings_changed(window, cx),
            Err(error) => self.notify_text(trf("Could not save the setting. {error}", &[("error", &error.to_string())]), window, cx),
        }
    }

    pub fn imported_theme(&mut self, imported: Imported, window: &mut Window, cx: &mut Context<Self>) {
        match imported {
            Ok((id, theme)) => {
                let name = theme["name"].as_str().unwrap_or_default().to_owned();
                self.choose_theme(theme, Some(&id), window, cx);
                self.notify_text(trf("Imported {name}", &[("name", &name)]), window, cx);
            }
            Err(error) => self.notify_text(trf("Theme not imported. {error}", &[("error", &error)]), window, cx),
        }
    }

    fn apply_saved_theme(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match root().and_then(|root| theme_library::load(&root, id).map_err(message)) {
            Ok(theme) => self.choose_theme(theme, Some(id), window, cx),
            Err(error) => self.notify_text(trf("Theme not imported. {error}", &[("error", &error)]), window, cx),
        }
    }

    fn start_theme_rename(&mut self, id: String, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.palette.clone();
        let field = cx.new(|cx| TextField::new(tr("Theme name"), cx));
        field.update(cx, |field, cx| {
            field.size = f32::from(crate::theme::ui(crate::theme::BODY));
            field.set_colors(p.text, p.muted, p.primary);
            field.set_text(name, cx);
        });
        let events = cx.subscribe_in(&field, window, |this, _, event: &FieldEvent, window, cx| match event {
            FieldEvent::Submit { .. } => this.finish_theme_rename(true, window, cx),
            FieldEvent::Escape => this.finish_theme_rename(false, window, cx),
            _ => {}
        });
        let focus = gpui::Focusable::focus_handle(field.read(cx), cx);
        window.focus(&focus, cx);
        self.theme_shelf.removing = None;
        self.theme_shelf.renaming = Some((id, field, events));
        cx.notify();
    }

    fn finish_theme_rename(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, field, _)) = self.theme_shelf.renaming.take() else { return };
        let name = field.read(cx).text.clone();
        cx.notify();
        if !keep || name.trim().is_empty() {
            return;
        }
        let renamed = root().and_then(|root| {
            theme_library::rename(&root, &id, &name).map_err(message)?;
            theme_library::load(&root, &id).map_err(message)
        });
        self.theme_shelf.stale();
        match renamed {
            Ok(theme) if crate::theme::load()["themeId"] == json!(id) => self.choose_theme(theme, Some(&id), window, cx),
            Ok(_) => {}
            Err(error) => self.notify_text(trf("Could not save the setting. {error}", &[("error", &error)]), window, cx),
        }
    }

    fn remove_saved_theme(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_shelf.removing = None;
        let removed = root().and_then(|root| theme_library::remove(&root, id).map_err(message));
        self.theme_shelf.stale();
        match removed {
            Ok(()) if crate::theme::load()["themeId"] == json!(id) => self.choose_theme(Value::Null, None, window, cx),
            Ok(()) => cx.notify(),
            Err(error) => self.notify_text(trf("Could not save the setting. {error}", &[("error", &error)]), window, cx),
        }
    }
}

/// A round icon button of one row (its id is the row's).
fn row_button(
    p: &Palette,
    id: SharedString,
    icon: &'static str,
    label: String,
    on: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    let tip: SharedString = label.clone().into();
    div()
        .id(id)
        .named(gpui::Role::Button, label)
        .flex_none()
        .size(px(40.0))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(Palette::alpha(p.text, 0.08)))
        .key_focus(p.primary)
        .tooltip(move |_, cx| cx.new(|_| crate::tooltip::Tooltip(tip.clone(), 4.0)).into())
        .child(crate::chrome::icon(icon, 20.0).text_color(p.muted))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            on(this, window, cx)
        }))
}

/// "Your themes": nothing until one is imported.
pub fn list(p: &Palette, workspace: &mut Workspace, settings: &Value, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    if workspace.theme_shelf.entries.is_none() {
        workspace.theme_shelf.entries = Some(entries(settings));
    }
    let shelf = &workspace.theme_shelf;
    let entries = shelf.entries.clone().unwrap_or_default();
    if entries.is_empty() {
        return None;
    }
    // `entries` may just have adopted the current theme.
    let settings = crate::theme::load();
    let current = settings["themeId"].as_str().filter(|_| settings["theme"]["variants"].is_object());
    let count = entries.len();
    let mut rows = div().w_full().flex().flex_col().gap(px(3.0));
    for (index, entry) in entries.into_iter().enumerate() {
        let id = entry.id.clone();
        let chosen = current == Some(id.as_str());
        let row = div()
            .id(SharedString::from(format!("theme-row-{id}")))
            .w_full()
            .min_h(px(58.0))
            .ui_row()
            .items_center()
            .gap(px(12.0))
            .pl(px(18.0))
            .pr(px(10.0))
            .py(px(6.0));
        let renaming = shelf.renaming.as_ref().filter(|(known, ..)| *known == id).map(|(_, field, _)| field.clone());
        let row = if let Some(field) = renaming {
            row.child(
                div()
                    .relative()
                    .flex_1()
                    .min_w(px(0.0))
                    .h(crate::theme::ui(40.0))
                    .px(px(14.0))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(p.surface)
                    .child(field.clone())
                    .child(crate::focus_ring::entry(&field, 20.0, cx)),
            )
            .child(row_button(p, format!("theme-keep-{id}").into(), "Check", tr("Save").to_owned(), |this, window, cx| this.finish_theme_rename(true, window, cx), cx))
            .child(row_button(p, format!("theme-leave-{id}").into(), "X", tr("Cancel").to_owned(), |this, window, cx| this.finish_theme_rename(false, window, cx), cx))
        } else if shelf.removing.as_ref() == Some(&id) {
            let gone = id.clone();
            row.flex_wrap()
                .child(div().flex_1().min_w(px(160.0)).text_size(crate::theme::ui(crate::theme::BODY)).child(trf("Remove {name}?", &[("name", &entry.name)])))
                .child(crate::chrome::text_button("theme-remove-cancel", tr("Cancel"), p, crate::chrome::act(cx, |this, _, cx| {
                    this.theme_shelf.removing = None;
                    cx.notify();
                })))
                .child(crate::chrome::text_button("theme-remove-confirm", tr("Remove"), p, crate::chrome::act(cx, move |this, window, cx| this.remove_saved_theme(&gone, window, cx))))
        } else {
            let (apply, rename, remove, name) = (id.clone(), id.clone(), id.clone(), entry.name.clone());
            row.named(gpui::Role::RadioButton, entry.name.clone())
                .aria_toggled(gpui::Toggled::from(chosen))
                .cursor_pointer()
                .hover(|s| s.bg(Palette::alpha(p.text, 0.05)))
                .key_focus(p.primary)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.apply_saved_theme(&apply, window, cx)))
                .child(
                    div().flex_none().size(px(24.0)).flex().items_center().justify_center()
                        .child(crate::chrome::icon(if chosen { "Check" } else { "Palette" }, 20.0).text_color(if chosen { p.primary } else { p.muted })),
                )
                .child(
                    div().flex_1().min_w(px(0.0)).truncate()
                        .text_size(crate::theme::ui(crate::theme::BODY))
                        .when(chosen, |d| d.font_weight(FontWeight(700.0)))
                        .child(entry.name.clone()),
                )
                .child(row_button(p, format!("theme-rename-{id}").into(), "Rename", trf("Rename {name}", &[("name", &entry.name)]), move |this, window, cx| this.start_theme_rename(rename.clone(), &name, window, cx), cx))
                .child(row_button(p, format!("theme-remove-{id}").into(), "X", trf("Remove {name}", &[("name", &entry.name)]), move |this, _, cx| {
                    this.theme_shelf.renaming = None;
                    this.theme_shelf.removing = Some(remove.clone());
                    cx.notify();
                }, cx))
        };
        rows = rows.child(crate::export_dialog::carded(div().child(row), index, count, 18.0, p).bg(p.surface_mid()));
    }
    Some(
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(div().px(px(6.0)).text_size(crate::theme::ui(crate::theme::LABEL)).text_color(p.muted).child(tr("Your themes")))
            .child(rows)
            .into_any_element(),
    )
}
