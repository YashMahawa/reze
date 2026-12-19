//! Local stdio entry point. See agent_bridge for the shared live-note
//! protocol. Only the desktop's own private discovery directory is used.
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router, ServerHandler, ServiceExt,
};
use serde_json::{json, Value};
use std::{fs, io::Read, time::Duration};

#[derive(Clone)]
struct Server {
    tool_router: ToolRouter<Self>,
    http: reqwest::Client,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Tab {
    session_id: String,
    tab_id: String,
    window_id: Option<String>,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Write {
    session_id: String,
    tab_id: String,
    window_id: Option<String>,
    expected_revision: String,
    source: String,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Save {
    session_id: String,
    tab_id: String,
    window_id: Option<String>,
    expected_revision: String,
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn failure(message: &str) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message.to_owned())])
}

fn success(value: Value) -> CallToolResult {
    CallToolResult::success(vec![ContentBlock::text(value.to_string())])
}

impl Server {
    async fn request(&self, id: &str, body: Value) -> Result<Value, String> {
        let unavailable =
            || "Live session unavailable. Check Live Agent Access and list tabs again.".to_owned();
        if !valid_id(id) {
            return Err(unavailable());
        }
        let path = crate::agent_clients::sessions_dir().join(format!("{id}.json"));
        let meta = fs::symlink_metadata(&path).map_err(|_| unavailable())?;
        if !meta.is_file() || meta.len() > 8192 {
            return Err(unavailable());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|file| file.take(8193).read_to_end(&mut bytes))
            .map_err(|_| unavailable())?;
        let session: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        if session["sessionId"] != id
            || session["protocol"] != "source-v1"
            || session["host"] != "127.0.0.1"
            || session["version"] != 1
        {
            return Err(unavailable());
        }
        let port = session["port"]
            .as_u64()
            .filter(|n| (1024..=65535).contains(n))
            .ok_or_else(unavailable)?;
        let token = session["token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or_else(unavailable)?;
        let mut reply = self
            .http
            .post(format!("http://127.0.0.1:{port}/v1/request"))
            .bearer_auth(token)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| unavailable())?;
        let mut data = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(|_| unavailable())? {
            if data.len() + chunk.len() > 32 * 1024 * 1024 {
                return Err("Desktop response too large.".into());
            }
            data.extend_from_slice(&chunk);
        }
        let mut reply: Value = serde_json::from_slice(&data).map_err(|_| unavailable())?;
        if let Some(result) = reply.get_mut("result") {
            Ok(result.take())
        } else {
            Err(reply["error"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(unavailable))
        }
    }

    async fn tab(&self, action: &str, tab: Tab) -> CallToolResult {
        let payload = json!({"action":action, "tabId":tab.tab_id, "windowId":tab.window_id});
        match self.request(&tab.session_id, payload).await {
            Ok(mut value) if action == "render_tab" => {
                let Some(data) = value["data"].take().as_str().map(str::to_owned) else {
                    return failure("Missing image");
                };
                CallToolResult::success(vec![
                    ContentBlock::image(data, "image/png"),
                    ContentBlock::text(value.to_string()),
                ])
            }
            Ok(value) => success(value),
            Err(message) => failure(&message),
        }
    }
}

#[tool_router]
impl Server {
    #[tool(description = "List open Reze tabs and session IDs shared through Live Agent Access.")]
    async fn list_tabs(&self) -> CallToolResult {
        let mut tabs = Vec::new();
        let dir = crate::agent_clients::sessions_dir();
        for file in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = file.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Ok(mut result) = self.request(id, json!({"action":"list_tabs"})).await {
                if let Some(rows) = result["tabs"].as_array_mut() {
                    for row in rows {
                        row["sessionId"] = json!(id);
                        tabs.push(row.take());
                    }
                }
            }
        }
        success(json!({"tabs":tabs}))
    }

    #[tool(description = "Read an open tab's Markdown source and current revision.")]
    async fn get_source(&self, Parameters(tab): Parameters<Tab>) -> CallToolResult {
        self.tab("get_source", tab).await
    }

    #[tool(description = "Inspect the current selection, outline and reading position.")]
    async fn get_context(&self, Parameters(tab): Parameters<Tab>) -> CallToolResult {
        self.tab("get_context", tab).await
    }

    #[tool(description = "Get a picture of the visible active tab.")]
    async fn render_tab(&self, Parameters(tab): Parameters<Tab>) -> CallToolResult {
        self.tab("render_tab", tab).await
    }

    #[tool(description = "Bring an open tab to the foreground.")]
    async fn activate_document(&self, Parameters(tab): Parameters<Tab>) -> CallToolResult {
        self.tab("activate_document", tab).await
    }

    #[tool(
        description = "Replace Markdown as one undoable edit. Supply the revision returned by get_source."
    )]
    async fn set_source(&self, Parameters(edit): Parameters<Write>) -> CallToolResult {
        let body = json!({"action":"set_source","tabId":edit.tab_id,"windowId":edit.window_id,
            "expectedRevision":edit.expected_revision,"source":edit.source});
        match self.request(&edit.session_id, body).await {
            Ok(value) => success(value),
            Err(message) => failure(&message),
        }
    }

    #[tool(description = "Save an open note at the expected revision.")]
    async fn save_document(&self, Parameters(save): Parameters<Save>) -> CallToolResult {
        let body = json!({"action":"save_document","tabId":save.tab_id,"windowId":save.window_id,
            "expectedRevision":save.expected_revision});
        match self.request(&save.session_id, body).await {
            Ok(value) => success(value),
            Err(message) => failure(&message),
        }
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}

pub fn run() -> anyhow::Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let server = Server {
                http: reqwest::Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .connect_timeout(Duration::from_millis(500))
                    .timeout(Duration::from_secs(22))
                    .build()?,
                tool_router: Server::tool_router(),
            };
            server
                .serve(rmcp::transport::stdio())
                .await?
                .waiting()
                .await?;
            Ok(())
        })
}

#[test]
fn discovery_names_are_plain_identifiers() {
    assert!(valid_id("0123456789abcdef0123456789abcdef"));
    assert!(!valid_id("../0123456789abcdef0123456789abc"));
    assert!(!valid_id(""));
}
