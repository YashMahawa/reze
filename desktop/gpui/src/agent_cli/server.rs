//! `reze agent mcp` (and `reze mcp`, `--live-mcp`): the tools over stdio, or
//! over Streamable HTTP on loopback, behind a tunnel or on an explicit host.
//! HTTP always needs the access token.

use rmcp::{
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult, PaginatedRequestParams,
        ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    ErrorData, RoleServer, ServerHandler, ServiceExt,
};
use serde_json::Value;
use std::io::BufRead;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::live::Live;
use super::store::{self, Store};
use super::tools::{self, Block, Toolbox};
use super::{Args, Error, Result};

const MAX_BODY: usize = 2 * 1024 * 1024;
const CONNECTOR_ORIGINS: [&str; 2] = ["https://claude.ai", "https://chatgpt.com"];
const LOCAL_HOSTS: [&str; 3] = ["127.0.0.1", "localhost", "::1"];

#[derive(Clone)]
struct Server {
    toolbox: Arc<Toolbox>,
}

fn listed() -> Vec<Tool> {
    tools::schemas().into_iter()
        .map(|(name, about, schema)| Tool::new(name, about, Arc::new(super::source::object(schema))))
        .collect()
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let mut config = ServerConfig::new(ServerCapabilities::builder().enable_tools().build());
        config.server_info.name = "Reze".into();
        config.server_info.version = env!("CARGO_PKG_VERSION").into();
        config.instructions = Some(tools::INSTRUCTIONS.into());
        config
    }

    async fn list_tools(&self, _: Option<PaginatedRequestParams>, _: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(listed()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, _: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let toolbox = self.toolbox.clone();
        let reply = tokio::task::spawn_blocking(move || {
            let arguments = Value::Object(request.arguments.unwrap_or_default());
            toolbox.call(&request.name, &arguments)
        })
        .await
        .map_err(|_| ErrorData::internal_error("The tool stopped unexpectedly", None))?;
        let content: Vec<ContentBlock> = reply.content.into_iter().map(|block| match block {
            Block::Text(text) => ContentBlock::text(text),
            Block::Image(data, mime) => ContentBlock::image(data, mime),
        }).collect();
        let mut result = if reply.is_error { CallToolResult::error(content) } else { CallToolResult::success(content) };
        result.structured_content = reply.structured;
        Ok(result.into())
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    // Tools run on blocking threads; PDF export needs a deep stack.
    Ok(tokio::runtime::Builder::new_current_thread().enable_all().thread_stack_size(16 * 1024 * 1024).build()?)
}

/// `https://name` hostnames a tunnel may forward.
fn public_host(value: &str) -> Result<String> {
    let host = value.trim().to_ascii_lowercase().trim_end_matches('.').to_owned();
    if !reze_services::cloud_mcp::valid_hostname(&host) {
        return Err(Error::usage("--public-host must be a public hostname such as notes.example.com"));
    }
    Ok(host)
}

/// Who may talk to the HTTP server, by Host and Origin header.
#[derive(Debug, PartialEq)]
struct Allowed {
    hosts: Vec<String>,
    origins: Vec<String>,
}

fn local_origins() -> Vec<String> {
    ["http://127.0.0.1:*", "http://localhost:*", "http://[::1]:*"].map(str::to_owned).to_vec()
}

fn tunnel_allowed(public: &[String]) -> Allowed {
    let mut hosts: Vec<String> = LOCAL_HOSTS.map(str::to_owned).to_vec();
    hosts.extend(public.iter().cloned());
    let mut origins = local_origins();
    origins.extend(CONNECTOR_ORIGINS.map(str::to_owned));
    origins.extend(public.iter().map(|host| format!("https://{host}")));
    Allowed { hosts, origins }
}

struct Options {
    stdio: bool,
    host: String,
    port: u16,
    path_token: bool,
    quick_tunnel: bool,
    report_port: bool,
    remote: bool,
    allowed: Allowed,
}

fn options(args: &Args) -> Result<Options> {
    let quick_tunnel = args.has("--quick-tunnel");
    let transport = args.value("--transport").unwrap_or("stdio");
    if !matches!(transport, "stdio" | "streamable-http") {
        return Err(Error::usage("--transport must be stdio or streamable-http"));
    }
    let mut host = args.value("--host").unwrap_or("127.0.0.1").to_owned();
    let loopback = LOCAL_HOSTS.contains(&host.as_str());
    if quick_tunnel {
        if !loopback {
            return Err(Error::usage("--quick-tunnel serves on loopback only"));
        }
        if host == "localhost" {
            host = "127.0.0.1".into();
        }
    }
    let stdio = transport == "stdio" && !quick_tunnel;
    let tunnel = args.has("--tunnel") || quick_tunnel;
    let public: Vec<String> = args.all("--public-host").iter().map(|h| public_host(h)).collect::<Result<_>>()?;
    let allow_host = args.all("--allow-host");
    let allow_origin = args.all("--allow-origin");
    let report_port = args.has("--report-tunnel-port") && tunnel && host == "127.0.0.1";
    let remote = !stdio && (tunnel || !public.is_empty() || !loopback);
    let default_port = if quick_tunnel { 0 } else { 8765 };
    let port = args.number("--port", default_port)?;
    let lowest = if quick_tunnel || report_port { 0 } else { 1 };
    let port = u16::try_from(port).ok().filter(|&port| stdio || port >= lowest)
        .ok_or_else(|| Error::usage("port must be between 1 and 65535"))?;
    let allowed = if stdio {
        Allowed { hosts: Vec::new(), origins: Vec::new() }
    } else if loopback && (tunnel || !public.is_empty()) {
        if !allow_host.is_empty() {
            return Err(Error::usage("Use --public-host for tunnel hostnames in loopback mode"));
        }
        let mut allowed = tunnel_allowed(&public);
        allowed.origins.extend(allow_origin);
        allowed
    } else if loopback {
        if !allow_host.is_empty() || !allow_origin.is_empty() {
            return Err(Error::usage("Loopback mode uses built-in localhost DNS-rebinding protection; remove allowlists"));
        }
        Allowed { hosts: LOCAL_HOSTS.map(str::to_owned).to_vec(), origins: local_origins() }
    } else {
        if allow_host.is_empty() {
            return Err(Error::usage("Non-loopback HTTP requires explicit --allow-host entries"));
        }
        Allowed { hosts: allow_host, origins: allow_origin }
    };
    Ok(Options { stdio, host, port, path_token: args.has("--path-token") || quick_tunnel, quick_tunnel, report_port, remote, allowed })
}

fn valid_token(token: &str) -> bool {
    (32..=512).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())
}

fn token_file(path: &Path) -> Result<String> {
    let meta = std::fs::symlink_metadata(path).map_err(|error| Error::usage(format!("Could not read the token file: {error}")))?;
    if meta.file_type().is_symlink() {
        return Err(Error::usage("Refusing a symlink token file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(Error::usage("Token file must not be readable by group or other users (chmod 600)"));
        }
    }
    let text = String::from_utf8(store::read_limited(path, 4096, "Token file")?).map_err(|_| Error::usage("Token file is not text"))?;
    Ok(text.trim().to_owned())
}

/// The bearer token: `--token-file`, `--token`, the environment, or for a
/// quick tunnel the app's own.
fn token(args: &Args, quick_tunnel: bool) -> Result<String> {
    // Taken out of the environment, so no program this server starts
    // (cloudflared) inherits it.
    // The name before the rename is still read.
    let mut token = std::env::var("REZE_MCP_TOKEN").or_else(|_| std::env::var("SUPERMD_MCP_TOKEN")).unwrap_or_default();
    std::env::remove_var("REZE_MCP_TOKEN");
    std::env::remove_var("SUPERMD_MCP_TOKEN");
    if let Some(path) = args.value("--token-file") {
        token = token_file(&store::expand(path))?;
    } else if let Some(given) = args.value("--token") {
        let path = store::expand(given);
        if path.exists() {
            token = token_file(&path)?;
        } else {
            eprintln!("Reze MCP server: a token on the command line is visible to other users of this computer; prefer --token-file.");
            token = given.to_owned();
        }
    }
    if token.is_empty() && quick_tunnel {
        install_platform()?;
        token = reze_services::cloud_mcp::token()?;
    }
    if !valid_token(&token) {
        return Err(Error::usage("HTTP MCP requires REZE_MCP_TOKEN or --token-file with a token of at least 32 characters"));
    }
    Ok(token)
}

/// The shared services' view of this app, for cloudflared and the token.
fn install_platform() -> Result<()> {
    use reze_services::platform;
    platform::install(platform::Platform {
        schedule: |_, _| {},
        data_dir: crate::theme::data_dir().ok_or_else(|| Error::document("No app data directory"))?,
        config_dir: crate::theme::config_dir(),
        sessions_dir: crate::agent_clients::sessions_dir(),
        launcher: crate::agent_clients::launcher_path,
        mcp_port: || None,
        translate: str::to_owned,
        load: || Value::Null,
        save: |_, _| Ok(()),
        request: |_| Err(String::new()),
    });
    Ok(())
}

fn same(left: &[u8], right: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    bool::from(left.ct_eq(right))
}

fn http_router(server: Server, token: String, path_token: bool, allowed: Allowed) -> axum::Router {
    use axum::{
        extract::Request,
        http::StatusCode,
        middleware::{self, Next},
    };
    use rmcp::transport::streamable_http_server::{session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService};
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(allowed.hosts)
        .with_allowed_origins(allowed.origins)
        .enforce_origin_validation()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(MAX_BODY);
    let transport = StreamableHttpService::new(move || Ok(server.clone()), Arc::new(LocalSessionManager::default()), config);
    let auth = middleware::from_fn(move |mut request: Request, next: Next| {
        let path = request.uri().path();
        // Clients that only take a URL put the token in it, `/s/TOKEN/mcp`.
        let secret = path_token.then(|| path.strip_prefix("/s/").and_then(|rest| rest.strip_suffix("/mcp"))).flatten();
        let supplied = secret.or_else(|| {
            request.headers().get("authorization")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.strip_prefix("Bearer "))
        });
        let allowed = supplied.is_some_and(|given| same(given.as_bytes(), token.as_bytes()));
        async move {
            if !allowed {
                return Err(StatusCode::UNAUTHORIZED);
            }
            request.headers_mut().remove("authorization");
            if request.uri().path().starts_with("/s/") {
                *request.uri_mut() = axum::http::Uri::from_static("/mcp");
            }
            if request.uri().path() != "/mcp" {
                return Err(StatusCode::NOT_FOUND);
            }
            Ok(next.run(request).await)
        }
    });
    axum::Router::new().fallback_service(transport).layer(auth)
}

fn toolbox(args: &Args, remote: bool) -> Result<Toolbox> {
    let roots = args.all("--root");
    let mut sessions = args.value("--live-sessions-dir").map(store::expand);
    if roots.is_empty() && sessions.is_none() {
        // `reze agent mcp` alone serves the notes open in Reze, as the app's
        // own "Get a link" does: nothing on disk.
        sessions = Some(crate::agent_clients::sessions_dir());
        eprintln!("Reze MCP server: serving the notes open in Reze (Live Agent Access); add --root DIR to serve a folder on disk.");
    }
    let live = sessions.map(|folder: PathBuf| Live::new(&folder)).transpose()?;
    let store = Store::new(&roots, live.is_some())?;
    Ok(Toolbox { store, live, remote })
}

/// Start cloudflared for `port`, print the links once Cloudflare assigns an
/// address, and return when the tunnel closes.
fn run_quick_tunnel(port_address: SocketAddr, token: &str) -> Result<()> {
    use reze_services::cloud_mcp;
    use std::process::{Command, Stdio};
    install_platform()?;
    let cloudflared = match cloud_mcp::cloudflared() {
        Some(path) => path,
        None => {
            eprintln!("Reze MCP server: cloudflared is missing; downloading it from Cloudflare…");
            if crate::cloudflared::main(&["--install".to_owned()]) != 0 {
                return Err(Error::document("cloudflared could not be installed"));
            }
            cloud_mcp::cloudflared().ok_or_else(|| Error::document("cloudflared was not found"))?
        }
    };
    let address = port_address.to_string();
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
        // SAFETY: prctl is async-signal-safe; the tunnel never outlives this
        // server.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
    }
    let mut child = command.spawn()?;
    let log = std::io::BufReader::new(child.stderr.take().ok_or_else(|| Error::document("No tunnel log"))?);
    let (mut url, mut announced, mut last_error) = (None, false, String::new());
    for line in log.lines().map_while(std::result::Result::ok) {
        if line.contains(" ERR ") {
            last_error = line.split(" ERR ").nth(1).unwrap_or("").chars().take(240).collect();
        }
        url = url.or_else(|| cloud_mcp::quick_tunnel_url(&line));
        if let Some(url) = url.as_ref().filter(|_| !announced && line.contains("Registered tunnel connection")) {
            // Cloudflare publishes the name a moment after the first
            // connection; asking earlier gets a cached "no such host".
            std::thread::sleep(std::time::Duration::from_millis(2500));
            announced = true;
            println!("Reze MCP is online through a Cloudflare quick tunnel.\n  MCP URL:       {url}/mcp   (send: Authorization: Bearer {token})\n  Connector URL: {url}/s/{token}/mcp   (claude.ai, ChatGPT; it contains the token)\n  Claude Code:   claude mcp add --transport http reze {url}/mcp --header 'Authorization: Bearer {token}'\nThe address changes every run and stops working when this server stops (Ctrl+C).");
        }
    }
    let status = child.wait()?;
    if !announced || !status.success() {
        return Err(Error::document(format!("The tunnel closed ({status}). {last_error}").trim_end().to_owned()));
    }
    Ok(())
}

fn serve(args: &Args) -> Result<()> {
    if args.has("--wait-for-parent") {
        // The Windows host attaches this process to its job before it may
        // serve or start the tunnel.
        let mut line = String::new();
        if !args.has("--quick-tunnel") || std::io::stdin().lock().read_line(&mut line).is_err() || line != "start\n" {
            return Err(Error::usage("--wait-for-parent expects the app"));
        }
    }
    let options = options(args)?;
    let server = Server { toolbox: Arc::new(toolbox(args, options.remote)?) };
    if options.stdio {
        return runtime()?.block_on(async {
            server.serve(rmcp::transport::stdio()).await.map_err(|e| Error::document(e.to_string()))?
                .waiting().await.map_err(|e| Error::document(e.to_string()))?;
            Ok(())
        });
    }
    let token = token(args, options.quick_tunnel)?;
    let host = match options.host.as_str() {
        "localhost" => "127.0.0.1",
        other => other,
    };
    let ip: IpAddr = host.parse().map_err(|_| Error::usage("--host must be an IP address or localhost"))?;
    // Reserve the socket before any tunnel starts, so its public address can
    // never forward to another program's listener.
    let listener = std::net::TcpListener::bind((ip, options.port))?;
    listener.set_nonblocking(true)?;
    let address = listener.local_addr()?;
    let router = http_router(server, token.clone(), options.path_token, options.allowed);
    let serving = move || -> Result<()> {
        runtime()?.block_on(async {
            axum::serve(tokio::net::TcpListener::from_std(listener)?, router).await?;
            Ok(())
        })
    };
    if options.quick_tunnel {
        let thread = std::thread::spawn(serving);
        let result = run_quick_tunnel(address, &token);
        drop(thread);
        return result;
    }
    if options.report_port {
        eprintln!("reze-tunnel-port {}", address.port());
    }
    serving()
}

/// `reze agent mcp …`; the exit code.
pub fn main(words: &[String]) -> i32 {
    let parsed = Args::parse(
        words,
        &["--root", "--transport", "--host", "--port", "--token", "--token-file", "--live-sessions-dir", "--allow-host", "--allow-origin", "--public-host"],
        &["--tunnel", "--path-token", "--quick-tunnel", "--report-tunnel-port", "--wait-for-parent"],
    );
    let result = parsed.and_then(|args| {
        args.positionals(0, "agent mcp")?;
        serve(&args)
    });
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Reze MCP server: {}", error.message);
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    fn parsed(line: &str) -> Result<Options> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        options(&Args::parse(&words, &["--transport", "--host", "--port", "--allow-host", "--allow-origin", "--public-host"],
            &["--tunnel", "--path-token", "--quick-tunnel", "--report-tunnel-port"])?)
    }

    #[test]
    fn http_is_loopback_unless_hosts_are_named() {
        let local = parsed("--transport streamable-http").unwrap();
        assert_eq!((local.host.as_str(), local.port, local.remote), ("127.0.0.1", 8765, false));
        assert!(!local.allowed.origins.iter().any(|o| o.contains("claude.ai")));
        assert!(parsed("--transport streamable-http --allow-host a.example").is_err());
        assert!(parsed("--transport streamable-http --host 0.0.0.0").is_err());
        let open = parsed("--transport streamable-http --host 0.0.0.0 --allow-host nas.lan").unwrap();
        assert!(open.remote && open.allowed.origins.is_empty());
        let tunnel = parsed("--transport streamable-http --public-host Notes.Example.com.").unwrap();
        assert!(tunnel.remote && tunnel.allowed.hosts.contains(&"notes.example.com".to_owned()));
        assert!(parsed("--quick-tunnel --host 0.0.0.0").is_err());
        let quick = parsed("--quick-tunnel").unwrap();
        assert!(!quick.stdio && quick.path_token && quick.remote && quick.port == 0);
        assert!(parsed("--transport streamable-http --port 0").is_err());
        assert!(parsed("--transport streamable-http --tunnel --report-tunnel-port --port 0").is_ok());
    }

    #[test]
    fn a_token_file_must_be_private() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("token");
        std::fs::write(&path, format!("{}\n", "k".repeat(40))).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(token_file(&path).is_err());
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            let link = folder.path().join("link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(token_file(&link).is_err());
        }
        assert_eq!(token_file(&path).unwrap(), "k".repeat(40));
    }

    #[test]
    fn every_route_needs_the_token() {
        runtime().unwrap().block_on(async {
            let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(10)).build().unwrap();
            let key = "local-test-fixture".repeat(2);
            for path_token in [false, true] {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let address = listener.local_addr().unwrap();
                let folder = tempfile::tempdir().unwrap();
                let root = folder.path().to_string_lossy().into_owned();
                let server = Server { toolbox: Arc::new(Toolbox { store: Store::new(&[root], false).unwrap(), live: None, remote: true }) };
                let app = http_router(server, key.clone(), path_token, tunnel_allowed(&[]));
                let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
                let request = |path: &str| client.post(format!("http://{address}{path}"))
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .body(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                        "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}
                    }}).to_string());
                assert_eq!(request("/mcp").send().await.unwrap().status(), 401);
                assert_eq!(request("/mcp").bearer_auth("incorrect").send().await.unwrap().status(), 401);
                assert_eq!(request(&format!("/s/{key}/mcp")).send().await.unwrap().status(), if path_token { 200 } else { 401 });
                assert_eq!(request("/other").bearer_auth(&key).send().await.unwrap().status(), 404);
                for (header, value) in [("host", "other.invalid"), ("origin", "https://other.invalid")] {
                    assert_eq!(request("/mcp").bearer_auth(&key).header(header, value).send().await.unwrap().status(), 403);
                }
                let response = request("/mcp").bearer_auth(&key).header("origin", "https://claude.ai").send().await.unwrap();
                assert_eq!(response.status(), 200);
                assert!(response.text().await.unwrap().contains("Reze"));
                task.abort();
            }
        });
    }
}
