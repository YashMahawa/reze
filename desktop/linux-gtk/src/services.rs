//! GTK settings and editor operations for the shared desktop services.
use crate::{agent_clients, app_dirs, fonts, i18n, tabs};
use gtk::{glib, prelude::*};
use reze_services::{
    agent_bridge::{self, Note, Tab},
    platform,
};
use serde_json::{json, Value};

pub(super) fn install() {
    platform::install(platform::Platform {
        schedule: |delay, task| {
            if delay.is_zero() {
                glib::idle_add_once(task);
            } else {
                glib::timeout_add_once(delay, task);
            }
        },
        data_dir: app_dirs::data(),
        config_dir: Some(app_dirs::config()),
        sessions_dir: agent_clients::sessions_dir(),
        launcher: agent_clients::launcher,
        mcp_port: || None,
        translate: |text| i18n::tr(text).to_owned(),
        request: |payload| agent_bridge::dispatch(payload, tabs::agent_tabs()),
        load: || {
            let file = fonts::settings();
            let string = |key| file.string("Agent", key).ok().map(|s| s.to_string());
            json!({
                "agentAccess": file.boolean("Agent", "LiveAccess").ok(),
                "cloudMode": string("CloudMode"),
                "cloudHostname": string("CloudHostname"),
                "cloudTokenInLink": file.boolean("Agent", "CloudTokenInLink").ok(),
                "cloudQuickUrl": string("CloudLastQuickUrl"),
            })
        },
        save: |key, value| {
            let name = match key {
                "agentAccess" => "LiveAccess",
                "cloudMode" => "CloudMode",
                "cloudHostname" => "CloudHostname",
                "cloudTokenInLink" => "CloudTokenInLink",
                "cloudQuickUrl" => "CloudLastQuickUrl",
                _ => return Err(std::io::ErrorKind::InvalidInput.into()),
            };
            fonts::update_settings(|file| match value {
                Value::Bool(on) => file.set_boolean("Agent", name, on),
                Value::String(text) => file.set_string("Agent", name, &text),
                _ => unreachable!(),
            });
            Ok(())
        },
    });
}

impl Tab for tabs::AgentTab {
    fn id(&self) -> &str {
        &self.id
    }
    fn window(&self) -> &str {
        &self.window
    }
    fn note(&self) -> Note {
        Note {
            title: self.title.clone(),
            path: self.document.file.path(),
            source: self.document.source_text(),
            format: self.document.format.agent_name(),
            dirty: self.document.is_dirty(),
            mode: self.document.mode_name(),
            active: self.active,
        }
    }
    fn replace(&self, source: &str, next: &str) -> Result<bool, String> {
        replace_source(&self.document.source_buffer(), source, next);
        self.document.refresh_reader();
        Ok(self.document.is_dirty())
    }
    fn context(&self, _: &Note, limit: usize) -> Value {
        self.document.reading_context(limit)
    }
    fn apply(
        &self,
        source: &str,
        repairs: &[&smd_document::repair::Repair],
    ) -> Result<(String, usize), String> {
        let applied = crate::repair_panel::apply(&self.document.source_buffer(), source, repairs);
        self.document.refresh_reader();
        Ok((self.document.source_text(), applied))
    }
    fn capture(&self, width: u32, jpeg: bool) -> Result<agent_bridge::Capture, String> {
        crate::view_capture::capture(self.document.body.upcast_ref(), width, jpeg)
    }
    fn activate(&self) {
        tabs::agent_activate(self);
    }
    fn save(&self) -> bool {
        self.document.save();
        true
    }
}

/// Replace only the changed middle of the buffer, as one undo step, so the
/// caret and scroll position survive an agent edit.
fn replace_source(buffer: &gtk::TextBuffer, current: &str, next: &str) {
    let old: Vec<char> = current.chars().collect();
    let new: Vec<char> = next.chars().collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let middle: String = new[prefix..new.len() - suffix].iter().collect();
    buffer.begin_user_action();
    let mut start = buffer.iter_at_offset(prefix as i32);
    let mut end = buffer.iter_at_offset((old.len() - suffix) as i32);
    buffer.delete(&mut start, &mut end);
    buffer.insert(&mut start, &middle);
    buffer.end_user_action();
}
