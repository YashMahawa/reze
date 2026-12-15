//! What every desktop's Settings › AI agents shares: the two step-by-step
//! guides (GTK's wording, translated by each app's `tr`) and Add.
//!
//! Add runs the shared agent tools (`reze agent integrations install
//! --client <key>`, desktop/agent_integrations.py), which merge the Reze
//! server into the agent's JSON or TOML configuration: other entries are
//! kept, a different `super-md` entry is left alone, a second Add changes
//! nothing and the first edit leaves a `.before-super-md` backup. The apps
//! only start it off their UI thread and read its JSON answer here, so the
//! three desktops report the same outcome in the same words.

use crate::cloud_mcp::NAMED_PORT;

/// One numbered step: its text, then commands shown in a mono well.
pub struct Step {
    pub text: &'static str,
    pub commands: &'static [&'static str],
    /// Whether the commands are prose to translate (an example request)
    /// rather than a command to type.
    pub translate_commands: bool,
}

pub struct Guide {
    pub title: &'static str,
    pub steps: &'static [Step],
}

const fn step(text: &'static str) -> Step {
    Step { text, commands: &[], translate_commands: false }
}

/// Local MCP: connect an agent on this computer.
pub const LOCAL_GUIDE: Guide = Guide {
    title: "Connect an agent on this computer",
    steps: &[
        step("Turn on Live Agent Access above. Agents only see the notes open in Reze."),
        step("Press Add next to your agent, or press Copy and paste the configuration into the file shown under its name."),
        step("Restart the agent so it starts the Reze MCP server. The first start sets up the MCP runtime once."),
        step("Optional: export the skill .zip and install it, so the agent writes notes in Reze’s format."),
        Step {
            text: "Ask the agent about your notes, for example:",
            commands: &["“Summarize the note I have open in Reze.”"],
            translate_commands: true,
        },
    ],
};

/// Cloud MCP: reach Reze through a Cloudflare tunnel.
pub const CLOUD_GUIDE: Guide = Guide {
    title: "Reach Reze from the cloud",
    steps: &[
        step("Press Get a link. The first time, Reze downloads cloudflared from Cloudflare’s GitHub releases into its own folder and checks it; no sudo or account."),
        step("Wait a few seconds until it says Online."),
        step("In claude.ai or ChatGPT, add a custom connector with the connector URL. For other agents, copy their configuration below: it sends the token in a header."),
        Step {
            text: "From a terminal, the same quick tunnel runs with one command:",
            commands: &["reze agent mcp --quick-tunnel --root ~/Notes"],
            translate_commands: false,
        },
        step("For a named tunnel, open Cloudflare Zero Trust › Networks › Tunnels, create a tunnel, give it a public hostname that points to http://localhost:{port}, then enter the hostname and the tunnel token here."),
        step("Treat the link and token like a password. Replace the token to cut off every agent that has it, and press Stop when you are done."),
    ],
};

/// The button that opens a guide.
pub const GUIDE_BUTTON: &str = "Step-by-step guide";

impl Guide {
    /// The title and steps in the reader's language, placeholders filled.
    pub fn localized(&self, tr: &dyn Fn(&str) -> String) -> (String, Vec<(String, Vec<String>)>) {
        let steps = self
            .steps
            .iter()
            .map(|step| {
                let text = tr(step.text).replace("{port}", &NAMED_PORT.to_string());
                let commands = step
                    .commands
                    .iter()
                    .map(|command| if step.translate_commands { tr(command) } else { (*command).to_owned() })
                    .collect();
                (text, commands)
            })
            .collect();
        (tr(self.title), steps)
    }
}

/// The agent tools' arguments (after the launcher and `agent`) for Add.
pub fn add_args(client_key: &str) -> [&str; 4] {
    ["integrations", "install", "--client", client_key]
}

/// What Add did, read from the agent tools' JSON answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddOutcome {
    /// Written now, or it was already there ("unchanged").
    Added,
    /// The agent has a different `super-md` server; left as it is.
    KeptExisting,
    /// The tools reported an error (a short reason, never file contents).
    Failed(String),
    /// No answer, or one that is not the tools' JSON.
    NoAnswer,
}

/// Read `reze agent integrations install`'s stdout.
pub fn read_add_reply(stdout: Option<&[u8]>) -> AddOutcome {
    let Some(reply) = stdout.and_then(|out| serde_json::from_slice::<serde_json::Value>(out).ok()) else {
        return AddOutcome::NoAnswer;
    };
    let result = &reply["result"][0];
    if let Some(error) = result["error"].as_str().or_else(|| reply["error"]["message"].as_str()) {
        return AddOutcome::Failed(error.chars().take(300).collect());
    }
    if reply["ok"] != true || !result.is_object() {
        return AddOutcome::NoAnswer;
    }
    match result["mcp"].as_str() {
        Some("kept-existing") => AddOutcome::KeptExisting,
        Some("added" | "unchanged") | None => AddOutcome::Added,
        Some(_) => AddOutcome::NoAnswer,
    }
}

impl AddOutcome {
    /// What to tell the person: Ok for a success message, Err for a
    /// problem. `agent` is the product name (never translated).
    pub fn message(&self, agent: &str, tr: &dyn Fn(&str) -> String) -> Result<String, String> {
        match self {
            AddOutcome::Added => Ok(tr("Added Reze to {agent}. Restart it to connect.").replace("{agent}", agent)),
            AddOutcome::KeptExisting => {
                Err(tr("{agent} already has a different super-md server; it was left as it is.").replace("{agent}", agent))
            }
            AddOutcome::Failed(error) => {
                Err(tr("Could not add Reze to {agent}: {error}").replace("{agent}", agent).replace("{error}", error))
            }
            AddOutcome::NoAnswer => Err(tr("The agent tools did not answer.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> AddOutcome {
        read_add_reply(Some(text.as_bytes()))
    }

    #[test]
    fn add_replies_read_the_same_everywhere() {
        assert_eq!(read(r#"{"ok":true,"result":[{"client":"codex","mcp":"added"}]}"#), AddOutcome::Added);
        // A second Add is idempotent and still a success.
        assert_eq!(read(r#"{"ok":true,"result":[{"client":"codex","mcp":"unchanged"}]}"#), AddOutcome::Added);
        assert_eq!(read(r#"{"ok":true,"result":[{"client":"cursor","mcp":"kept-existing"}]}"#), AddOutcome::KeptExisting);
        assert_eq!(
            read(r#"{"ok":true,"result":[{"client":"gemini","error":"settings.json is not plain JSON (JSONDecodeError); add Reze by hand"}]}"#),
            AddOutcome::Failed("settings.json is not plain JSON (JSONDecodeError); add Reze by hand".into())
        );
        assert_eq!(read(r#"{"ok":false,"error":{"message":"bad launcher"}}"#), AddOutcome::Failed("bad launcher".into()));
        assert_eq!(read(r#"{"ok":false}"#), AddOutcome::NoAnswer);
        assert_eq!(read("Traceback (most recent call last):"), AddOutcome::NoAnswer);
        assert_eq!(read_add_reply(None), AddOutcome::NoAnswer);
        let long = format!(r#"{{"ok":true,"result":[{{"error":"{}"}}]}}"#, "x".repeat(900));
        assert!(matches!(read(&long), AddOutcome::Failed(error) if error.len() == 300));
    }

    #[test]
    fn messages_name_the_agent() {
        let tr = |text: &str| text.to_owned();
        assert_eq!(AddOutcome::Added.message("Codex", &tr), Ok("Added Reze to Codex. Restart it to connect.".into()));
        assert!(AddOutcome::KeptExisting.message("Cursor", &tr).unwrap_err().starts_with("Cursor already has"));
        assert_eq!(
            AddOutcome::Failed("no".into()).message("Gemini CLI", &tr),
            Err("Could not add Reze to Gemini CLI: no".into())
        );
        assert_eq!(add_args("claude-code"), ["integrations", "install", "--client", "claude-code"]);
    }

    #[test]
    fn guides_fill_the_port_and_keep_commands() {
        let tr = |text: &str| format!("<{text}>");
        let (title, steps) = CLOUD_GUIDE.localized(&tr);
        assert_eq!(title, "<Reach Reze from the cloud>");
        assert_eq!(steps.len(), 6);
        assert!(steps[4].0.contains(&format!("http://localhost:{NAMED_PORT}")));
        assert_eq!(steps[3].1, ["reze agent mcp --quick-tunnel --root ~/Notes"]);
        let (_, steps) = LOCAL_GUIDE.localized(&tr);
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[4].1, ["<“Summarize the note I have open in Reze.”>"]);
    }
}
