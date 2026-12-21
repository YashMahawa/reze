//! Hyprland only, as GTK's `tab_placement.rs`: a torn-off tab's window
//! goes to the workspace under the pointer, not to the source window's.
//! Wayland gives clients no global positions, so the compositor is asked.

#![cfg_attr(not(unix), allow(dead_code))]

use std::path::PathBuf;

use serde_json::Value;

pub(super) struct Placement {
    socket: PathBuf,
    workspace: String,
}

/// Where the pointer is now; `None` off Hyprland. Blocks on the socket.
pub(super) fn at_pointer() -> Option<Placement> {
    let hyprland = std::env::var("XDG_CURRENT_DESKTOP").ok()?.split(':').any(|desktop| desktop.eq_ignore_ascii_case("Hyprland"));
    if !hyprland || std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return None;
    }
    let signature = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if !valid_name(&signature) || matches!(signature.as_str(), "." | "..") {
        return None;
    }
    let socket = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("hypr").join(signature).join(".socket.sock");
    let cursor = json_request(&socket, "j/cursorpos")?;
    let monitors = json_request(&socket, "j/monitors")?;
    let workspace = workspace_at(&monitors, cursor["x"].as_f64()?, cursor["y"].as_f64()?)?;
    Some(Placement { socket, workspace })
}

impl Placement {
    /// Move this process's window titled `title` once it is mapped.
    pub(super) fn place_when_mapped(&self, title: &str) {
        let pid = u64::from(std::process::id());
        for _ in 0..25 {
            let Some(data) = json_request(&self.socket, "j/clients") else { return };
            let Some(clients) = data.as_array() else { return };
            if let Some(client) = clients.iter().find(|client| client["pid"].as_u64() == Some(pid) && client["title"].as_str() == Some(title)) {
                if workspace_selector(&client["workspace"]).as_deref() == Some(self.workspace.as_str()) {
                    return;
                }
                let Some(address) = client["address"].as_str().filter(|address| address.strip_prefix("0x").is_some_and(|hex| !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))) else { return };
                let workspace = &self.workspace;
                let command = format!("/dispatch hl.dsp.window.move({{window=\"address:{address}\",workspace=\"{workspace}\",follow=false}})");
                if !request(&self.socket, &command).is_some_and(|reply| reply.trim() == "ok") {
                    request(&self.socket, &format!("/dispatch movetoworkspacesilent {workspace},address:{address}"));
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
    }
}

#[cfg(unix)]
fn request(socket: &std::path::Path, command: &str) -> Option<String> {
    use std::io::{Read, Write};
    let mut stream = std::os::unix::net::UnixStream::connect(socket).ok()?;
    let timeout = Some(std::time::Duration::from_millis(150));
    stream.set_read_timeout(timeout).ok()?;
    stream.set_write_timeout(timeout).ok()?;
    stream.write_all(command.as_bytes()).ok()?;
    let mut response = String::new();
    stream.take(4 * 1024 * 1024).read_to_string(&mut response).ok()?;
    Some(response)
}

#[cfg(not(unix))]
fn request(_: &std::path::Path, _: &str) -> Option<String> {
    None
}

fn json_request(socket: &std::path::Path, command: &str) -> Option<Value> {
    serde_json::from_str(&request(socket, command)?).ok()
}

fn workspace_at(monitors: &Value, x: f64, y: f64) -> Option<String> {
    monitors.as_array()?.iter().find_map(|monitor| {
        let scale = monitor["scale"].as_f64()?;
        let (mut width, mut height) = (monitor["width"].as_f64()?, monitor["height"].as_f64()?);
        if monitor["transform"].as_u64()? % 2 == 1 {
            std::mem::swap(&mut width, &mut height);
        }
        let (left, top) = (monitor["x"].as_f64()?, monitor["y"].as_f64()?);
        if scale <= 0.0 || !(left..left + width / scale).contains(&x) || !(top..top + height / scale).contains(&y) {
            return None;
        }
        workspace_selector(&monitor["specialWorkspace"]).or_else(|| workspace_selector(&monitor["activeWorkspace"]))
    })
}

fn workspace_selector(value: &Value) -> Option<String> {
    let name = value["name"].as_str().unwrap_or("");
    if let Some(special) = name.strip_prefix("special:") {
        return valid_name(special).then(|| name.to_owned());
    }
    if let Some(id) = value["id"].as_i64().filter(|id| *id > 0) {
        return Some(id.to_string());
    }
    valid_name(name).then(|| format!("name:{name}"))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_the_workspace_under_the_pointer_on_scaled_and_rotated_outputs() {
        let monitors = serde_json::json!([
            { "x": 0, "y": 0, "width": 1920, "height": 1080, "transform": 0, "scale": 1,
              "activeWorkspace": {"id": 1, "name": "1"}, "specialWorkspace": {"name": ""} },
            { "x": 1920, "y": -100, "width": 2400, "height": 1200, "transform": 1, "scale": 2,
              "activeWorkspace": {"id": 3, "name": "3"}, "specialWorkspace": {"name": "special:notes"} }
        ]);
        assert_eq!(workspace_at(&monitors, 1919.0, 30.0).as_deref(), Some("1"));
        assert_eq!(workspace_at(&monitors, 2200.0, -50.0).as_deref(), Some("special:notes"));
        assert_eq!(workspace_at(&monitors, 2550.0, 10.0), None);
        assert_eq!(workspace_selector(&serde_json::json!({"name": "special:bad\"name"})), None);
    }
}
