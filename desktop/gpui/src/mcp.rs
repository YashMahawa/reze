//! Stdio and loopback Streamable HTTP entry points. See agent_bridge for the shared live-note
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
            let server = server()?;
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

fn server() -> anyhow::Result<Server> {
    Ok(Server {
        http: reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_millis(500))
            .timeout(Duration::from_secs(22))
            .build()?,
        tool_router: Server::tool_router(),
    })
}

/// The shared desktop tunnel controller starts this process only after the
/// user enables Cloud MCP. The tunnel itself is managed by that controller.
pub fn tunnel() -> anyhow::Result<()> {
    use anyhow::{ensure, Context};
    use std::path::PathBuf;
    let args: Vec<_> = std::env::args_os().skip(3).collect();
    let option = |flag: &str| {
        args.windows(2)
            .find(|pair| pair[0] == flag)
            .map(|pair| &pair[1])
    };
    ensure!(
        args.iter().any(|s| s == "--tunnel") && option("--host").is_some_and(|s| s == "127.0.0.1"),
        "Expected a local tunnel"
    );
    let port: u16 = option("--port")
        .and_then(|s| s.to_str()?.parse().ok())
        .context("Missing port")?;
    let path = crate::theme::data_dir()
        .context("No app data directory")?
        .join("cloud-mcp/token");
    ensure!(
        option("--token-file").map(PathBuf::from).as_ref() == Some(&path),
        "Unexpected configuration directory"
    );
    ensure!(
        option("--live-sessions-dir").map(PathBuf::from)
            == Some(crate::agent_clients::sessions_dir()),
        "Unexpected sessions directory"
    );
    let host = option("--public-host").map(|s| s.to_string_lossy().into_owned());
    if let Some(name) = &host {
        ensure!(
            reze_services::cloud_mcp::valid_hostname(name),
            "Invalid hostname"
        );
    }
    let in_link = args.iter().any(|s| s == "--path-token");
    let token = fs::read_to_string(path)?.trim().to_owned();
    ensure!(
        (32..=256).contains(&token.len())
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
        "Invalid tunnel configuration"
    );
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let listener =
                tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
            let address = listener.local_addr()?;
            let router = http_router(token, in_link, host.unwrap_or_else(|| address.to_string()))?;
            eprintln!("reze-tunnel-port {}", address.port());
            axum::serve(listener, router).await?;
            Ok(())
        })
}

/// `reze agent mcp --quick-tunnel`: serve the notes open in Reze on a free
/// Cloudflare quick tunnel until stopped, with the app's own access token.
pub fn quick_tunnel() -> anyhow::Result<()> {
    use anyhow::Context;
    use reze_services::{cloud_mcp, platform};
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    platform::install(platform::Platform {
        schedule: |_, _| {},
        data_dir: crate::theme::data_dir().context("No app data directory")?,
        config_dir: crate::theme::config_dir(),
        sessions_dir: crate::agent_clients::sessions_dir(),
        launcher: crate::agent_clients::launcher_path,
        mcp_port: || None,
        translate: str::to_owned,
        load: || Value::Null,
        save: |_, _| Ok(()),
        request: |_| Err(String::new()),
    });
    let cloudflared = match cloud_mcp::cloudflared() {
        Some(path) => path,
        None => {
            eprintln!("Installing cloudflared…");
            anyhow::ensure!(crate::cloudflared::main(&["--install".to_owned()]) == 0, "cloudflared could not be installed");
            cloud_mcp::cloudflared().context("cloudflared was not found")?
        }
    };
    let token = cloud_mcp::token()?;
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?.to_string();
    let router = http_router(token.clone(), true, address.clone())?;
    let server = std::thread::spawn(move || -> anyhow::Result<()> {
        tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
            axum::serve(tokio::net::TcpListener::from_std(listener)?, router).await?;
            Ok(())
        })
    });
    let mut command = Command::new(cloudflared);
    // An existing ~/.cloudflared/config.yml must not redirect the tunnel.
    command.args(["tunnel", "--no-autoupdate", "--config", if cfg!(windows) { "NUL" } else { "/dev/null" }])
        .args(["--url", &format!("http://{address}"), "--http-host-header", &address])
        .env_remove("TUNNEL_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        extern "C" {
            fn prctl(option: i32, argument: u64, ...) -> i32;
        }
        // SAFETY: prctl is async-signal-safe; 1 is PR_SET_PDEATHSIG and 15
        // SIGTERM, so the tunnel never outlives this server.
        unsafe {
            command.pre_exec(|| {
                prctl(1, 15);
                Ok(())
            });
        }
    }
    let mut child = command.spawn()?;
    let log = std::io::BufReader::new(child.stderr.take().context("No tunnel log")?);
    let mut announced = false;
    for line in log.lines().map_while(Result::ok) {
        if announced {
            continue;
        }
        if let Some(url) = cloud_mcp::quick_tunnel_url(&line) {
            announced = true;
            println!("Reze MCP is online through a Cloudflare quick tunnel (a new name can take a few seconds to resolve).\n  MCP URL:       {url}/mcp   (send: Authorization: Bearer {token})\n  Connector URL: {url}/s/{token}/mcp   (claude.ai, ChatGPT; it contains the token)\nOpen Reze and turn on Live Agent Access (Settings › AI agents). Ctrl+C stops the link.");
        }
    }
    let status = child.wait()?;
    drop(server);
    anyhow::ensure!(announced && status.success(), "The tunnel closed ({status})");
    Ok(())
}

fn http_router(token: String, in_link: bool, host: String) -> anyhow::Result<axum::Router> {
    use axum::{
        extract::Request,
        http::StatusCode,
        middleware::{self, Next},
    };
    use rmcp::transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    };
    use subtle::ConstantTimeEq;
    let service = server()?;
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts([host])
        .enforce_origin_validation()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(16 * 1024 * 1024);
    let transport = StreamableHttpService::new(
        move || Ok(service.clone()),
        std::sync::Arc::new(LocalSessionManager::default()),
        config,
    );
    let auth = middleware::from_fn(move |mut req: Request, next: Next| {
        let path = req.uri().path();
        let supplied = if path == "/mcp" {
            req.headers()
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
        } else if in_link {
            path.strip_prefix("/s/")
                .and_then(|s| s.strip_suffix("/mcp"))
        } else {
            None
        };
        let allowed = supplied.is_some_and(|s| bool::from(s.as_bytes().ct_eq(token.as_bytes())));
        async move {
            if !allowed {
                return Err(StatusCode::UNAUTHORIZED);
            }
            req.headers_mut().remove("authorization");
            *req.uri_mut() = axum::http::Uri::from_static("/mcp");
            Ok(next.run(req).await)
        }
    });
    Ok(axum::Router::new().fallback_service(transport).layer(auth))
}

#[test]
fn tunnel_authenticates_before_serving_mcp() {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap();
        let key = "local-test-fixture".repeat(2);
        for in_link in [false, true] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let app = http_router(key.clone(), in_link, addr.to_string()).unwrap();
            let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let request = |path: &str| client.post(format!("http://{addr}{path}"))
                .header("content-type", "application/json")
                .header("accept", "application/json, text/event-stream")
                .body(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                    "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}
                }}).to_string());
            assert_eq!(request("/mcp").send().await.unwrap().status(), 401);
            assert_eq!(request("/mcp").bearer_auth("incorrect").send().await.unwrap().status(), 401);
            assert_eq!(request(&format!("/s/{key}/mcp")).send().await.unwrap().status(), if in_link {200} else {401});
            for header in ["host","origin"] {
                assert!(request("/mcp").bearer_auth(&key).header(header, "other.invalid").send().await.unwrap().status().is_client_error());
            }
            let response = request("/mcp").bearer_auth(&key).send().await.unwrap();
            assert_eq!(response.status(), 200);
            assert!(response.text().await.unwrap().contains("protocolVersion"));
            task.abort();
        }
    });
}
