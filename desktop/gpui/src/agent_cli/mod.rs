//! `reze agent …`, 0.8's agent commands: bounded, revision-guarded note
//! operations inside explicit workspace roots, the MCP server, the running
//! app's tabs and the setup of AI clients. Same names, flags, JSON and
//! safety checks as 0.8's `agent_cli.py`, on the shared Rust crates.

mod export;
mod integrations;
mod live;
pub(crate) mod relay;
mod relay_tools;
mod live_cli;
mod server;
mod source;
mod store;
mod tab_files;
mod animate;
mod tools;

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::io::{Read, Write};

pub use server::main as mcp;

const MAX_OUTPUT: usize = 64_000;
const USAGE: &str = "reze agent --root DIR [--root DIR]… [--live-sessions-dir D] COMMAND

  inspect PATH                      digest, headings and pictures
  read PATH [--offset N] [--limit N] [--heading H] [--view prose|source]
  search PATH QUERY [--limit N] [--context N] [--offset N] [--case-sensitive]
                    [--whole-word] [--regex] [--exclude-diagrams]
  create PATH (--content TEXT | --stdin | --content-file FILE)
  patch PATH --revision SHA (--operations-json JSON | --operations-file FILE)
  assets PATH [--offset N] [--limit N]
  attach PATH IMAGE --revision SHA [--name NAME]
  replace-asset PATH ASSET IMAGE --revision SHA
  extract PATH ASSET OUTPUT --revision SHA
  preview PATH ASSET OUTPUT.png --revision SHA      a GIF as a sheet of its frames
  animate PATH SPEC.json --revision SHA [--name NAME] [--replace] [--preview OUT.png]
  render-gif SPEC.json OUTPUT.gif [--preview OUT.png]
         SPEC: {\"frames\":[{\"svg\"|\"svg_path\", delay_ms, tween, tween_delay_ms,
         ease, hidden}], width, loop, background}
  export PATH reze|md|pdf|obsidian OUTPUT
         [--options-json JSON | --options-file FILE] [--font-dir DIR]   (PDF only)
  call TOOL [--arguments-json JSON] [--output NEW.png]

A `--` ends the options. Operation, option and content files must be inside a root.

reze agent mcp [--root DIR]… [--live-sessions-dir D] [--transport stdio|streamable-http]
         [--host H] [--port N] [--token-file FILE | --token T] [--path-token]
         [--tunnel] [--quick-tunnel] [--public-host NAME]… [--allow-host NAME]…
         [--allow-origin URL]… [--report-tunnel-port]
reze agent live --sessions-dir D COMMAND          the notes open in Reze
  list | context TAB [--limit N] | read TAB [--offset N] [--limit N] [--heading H] [--view V]
  search TAB QUERY [the search options above]
  patch TAB --revision SHA (--operations-json JSON | --operations-file FILE)
  create --content-file FILE [--title T] [--filename N] [--format md|reze] [--background]
  save TAB --revision SHA [--filename N] [--format md|reze] [--save-as]
  open NAME [--background] | activate TAB | close TAB --revision SHA [--discard-changes]
  export TAB pdf|reze|md|mdzip --revision SHA [--filename N] [--options-json JSON | --options-file FILE]
  latex-review TAB | latex-apply TAB --revision SHA --indices 0,1
  diagrams TAB [--offset N] [--limit N] [--revision SHA]
  diagram TAB ID --revision SHA [--offset N] [--limit N]
  diagram-image TAB ID OUTPUT --revision SHA [--width N]
  assets TAB [--offset N] [--limit N] | extract TAB ASSET OUTPUT --revision SHA
  attach TAB IMAGE --revision SHA [--name NAME] | replace-asset TAB ASSET IMAGE --revision SHA
  snapshot TAB OUTPUT [--width N]
reze agent integrations detect | sync-skills | uninstall [--client KEY]…
reze agent integrations install (--client KEY… | --all-detected) [--launcher PATH] [--no-skill] [--no-mcp]
reze agent install-skill [--agent NAME | --destination DIR] [--replace]
reze agent cloudflared [--install] [--progress]
reze agent runtime-status";

/// `--help` or `-h` as an option, not as the value of one or after `--`.
fn asks_for_help(words: &[String]) -> bool {
    const TAKES_TEXT: [&str; 6] = ["--content", "--operations-json", "--name", "--arguments-json", "--filename", "--title"];
    let mut before = "";
    for word in words.iter().take_while(|word| *word != "--") {
        if (word == "--help" || word == "-h") && !TAKES_TEXT.contains(&before) {
            return true;
        }
        before = word;
    }
    false
}

#[derive(Debug)]
pub struct Error {
    pub kind: &'static str,
    pub message: String,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn kind(kind: &'static str, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
    pub fn document(message: impl Into<String>) -> Self {
        Self::kind("AgentDocumentError", message)
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::kind("RevisionConflict", message)
    }
    /// A new file is never written over one that is there.
    pub fn exists(message: impl Into<String>) -> Self {
        Self::kind("FileExists", message)
    }
    pub fn usage(message: impl Into<String>) -> Self {
        Self::kind("UsageError", message)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::kind("OSError", error.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::kind("ValueError", error.to_string())
    }
}

impl From<anyhow::Error> for Error {
    fn from(error: anyhow::Error) -> Self {
        Self::kind("ValueError", format!("{error:#}"))
    }
}

/// A command's words: flags that take a value (repeatable, the last wins),
/// switches, and the rest in order.
pub struct Args {
    values: Vec<(String, String)>,
    switches: Vec<String>,
    positional: Vec<String>,
}

impl Args {
    pub fn parse(words: &[String], values: &[&str], switches: &[&str]) -> Result<Self> {
        let mut args = Args { values: Vec::new(), switches: Vec::new(), positional: Vec::new() };
        let mut words = words.iter();
        while let Some(word) = words.next() {
            if word == "--" {
                args.positional.extend(words.by_ref().cloned());
                break;
            }
            if !word.starts_with("--") {
                args.positional.push(word.clone());
                continue;
            }
            let (flag, inline) = match word.split_once('=') {
                Some((flag, value)) => (flag, Some(value.to_owned())),
                None => (word.as_str(), None),
            };
            if values.contains(&flag) {
                let value = inline.or_else(|| words.next().cloned())
                    .ok_or_else(|| Error::usage(format!("argument {flag}: expected one argument")))?;
                args.values.push((flag.to_owned(), value));
            } else if switches.contains(&flag) && inline.is_none() {
                args.switches.push(flag.to_owned());
            } else {
                return Err(Error::usage(format!("unrecognized arguments: {word}")));
            }
        }
        Ok(args)
    }

    pub fn value(&self, flag: &str) -> Option<&str> {
        self.values.iter().rev().find(|(name, _)| name == flag).map(|(_, value)| value.as_str())
    }

    pub fn all(&self, flag: &str) -> Vec<String> {
        self.values.iter().filter(|(name, _)| name == flag).map(|(_, value)| value.clone()).collect()
    }

    pub fn has(&self, switch: &str) -> bool {
        self.switches.iter().any(|name| name == switch)
    }

    pub fn required(&self, flag: &str) -> Result<&str> {
        self.value(flag).ok_or_else(|| Error::usage(format!("the following arguments are required: {flag}")))
    }

    pub fn number(&self, flag: &str, default: i64) -> Result<i64> {
        match self.value(flag) {
            None => Ok(default),
            Some(text) => text.trim().parse().map_err(|_| Error::usage(format!("argument {flag}: invalid int value"))),
        }
    }

    /// Exactly `count` words that are not flags.
    pub fn positionals(&self, count: usize, command: &str) -> Result<&[String]> {
        if self.positional.len() != count {
            return Err(Error::usage(format!("{command} takes {count} argument(s); see `reze agent --help`")));
        }
        Ok(&self.positional)
    }
}

/// Print one bounded JSON record.
fn emit(value: &Value) -> Result<()> {
    let line = value.to_string();
    if line.len() > MAX_OUTPUT {
        return Err(Error::document("Response exceeded the 64 KB output limit; request a smaller page"));
    }
    // A closed pipe (`| head`) is the reader's choice, not a failure.
    let _ = writeln!(std::io::stdout(), "{line}");
    Ok(())
}

fn failed(error: &Error) -> i32 {
    let message: String = error.message.chars().take(1000).collect();
    let line = json!({"ok": false, "error": {"type": error.kind, "message": message}});
    let _ = writeln!(std::io::stdout(), "{line}");
    2
}

/// `{"ok":true,"result":…}`, or the error; the exit code.
pub fn report(result: Result<Value>) -> i32 {
    match result.and_then(|result| emit(&json!({"ok": true, "result": result}))) {
        Ok(()) => 0,
        Err(error) => failed(&error),
    }
}

/// `reze agent …`; the exit code.
pub fn run(words: &[String]) -> i32 {
    let rest = words.get(1..).unwrap_or_default();
    let asked = asks_for_help(words);
    match words.first().map(String::as_str) {
        _ if asked => {
            println!("{USAGE}");
            0
        }
        None | Some("help") => {
            println!("{USAGE}");
            0
        }
        Some("mcp") => server::main(rest),
        Some("live") => report(live_cli::run(rest)),
        Some("integrations") => integrations::main(rest),
        Some("install-skill") => report(integrations::install_skill(rest)),
        Some("cloudflared") => crate::cloudflared::main(rest),
        Some("runtime-status") => {
            // Built in: always ready when it runs at all.
            println!("ready");
            0
        }
        Some(_) => match documents(words) {
            Ok(code) => code,
            Err(error) => failed(&error),
        },
    }
}

/// The closed-file commands, after the global `--root`s.
fn documents(words: &[String]) -> Result<i32> {
    let mut at = 0;
    while words.get(at).is_some_and(|word| word.starts_with("--")) {
        at += if words[at].contains('=') { 1 } else { 2 };
    }
    let global = Args::parse(&words[..at.min(words.len())], &["--root", "--live-sessions-dir"], &[])?;
    let command = words.get(at).ok_or_else(|| Error::usage("the following arguments are required: command"))?.clone();
    let (values, switches, count): (&[&str], &[&str], usize) = match command.as_str() {
        "inspect" => (&[], &[], 1),
        "read" => (&["--offset", "--limit", "--heading", "--view"], &[], 1),
        "search" => (&["--limit", "--context", "--offset"], &["--case-sensitive", "--whole-word", "--regex", "--exclude-diagrams"], 2),
        "create" => (&["--content", "--content-file"], &["--stdin"], 1),
        "patch" => (&["--revision", "--operations-json", "--operations-file"], &[], 1),
        "assets" => (&["--offset", "--limit"], &[], 1),
        "attach" => (&["--revision", "--name"], &[], 2),
        "replace-asset" => (&["--revision"], &[], 3),
        "extract" => (&["--revision"], &[], 3),
        "animate" => (&["--revision", "--name", "--preview"], &["--replace"], 2),
        "render-gif" => (&["--preview"], &[], 2),
        "preview" => (&["--revision"], &[], 3),
        "export" => (&["--engine", "--font-dir", "--options-json", "--options-file"], &[], 3),
        "call" => (&["--arguments-json", "--output"], &[], 1),
        other => return Err(Error::usage(format!("invalid choice: '{other}' (see `reze agent --help`)"))),
    };
    let args = Args::parse(&words[at + 1..], values, switches)?;
    let at = args.positionals(count, &command)?;
    let roots = global.all("--root");
    if roots.is_empty() {
        return Err(Error::usage("the following arguments are required: --root"));
    }
    let store = store::Store::new(&roots, false)?;
    let result = match command.as_str() {
        "inspect" => store.inspect(&at[0])?,
        "read" => {
            let heading = args.value("--heading").map(|text| text.trim().parse::<i64>().map_or_else(|_| Value::from(text), Value::from));
            let view = args.value("--view").unwrap_or("prose");
            store.read(&at[0], args.number("--offset", 0)?, args.number("--limit", source::MAX_PAGE_CHARS)?, heading.as_ref(), view)?
        }
        "search" => store.search(&at[0], &at[1], source::Search {
            limit: args.number("--limit", 10)?,
            context: args.number("--context", 100)?,
            offset: args.number("--offset", 0)?,
            case_sensitive: args.has("--case-sensitive"),
            whole_word: args.has("--whole-word"),
            regex: args.has("--regex"),
            exclude_diagrams: args.has("--exclude-diagrams"),
        })?,
        "create" => {
            let given = [args.value("--content").is_some(), args.has("--stdin"), args.value("--content-file").is_some()];
            if given.iter().filter(|&&given| given).count() != 1 {
                return Err(Error::usage("Provide exactly one of --content, --stdin or --content-file"));
            }
            let content = if args.has("--stdin") {
                let mut raw = Vec::new();
                std::io::stdin().lock().take(20_000_001).read_to_end(&mut raw)?;
                if raw.len() > 20_000_000 {
                    return Err(Error::document("stdin content exceeds the 20 MB limit"));
                }
                String::from_utf8(raw).map_err(|_| Error::document("stdin content must be UTF-8"))?
            } else if let Some(file) = args.value("--content-file") {
                text_in_root(&store, file, 20_000_000, "content file")?
            } else {
                args.value("--content").unwrap_or_default().to_owned()
            };
            store.create(&at[0], &content)?
        }
        "patch" => {
            let revision = args.required("--revision")?;
            let text = match (args.value("--operations-json"), args.value("--operations-file")) {
                (Some(text), None) => text.to_owned(),
                (None, Some(file)) => text_in_root(&store, file, 64_000, "Patch operation file")?,
                _ => return Err(Error::document("Provide exactly one of --operations-json or --operations-file")),
            };
            if text.len() > 64_000 {
                return Err(Error::document("Patch operation JSON exceeds 64 KB"));
            }
            let operations: Value = serde_json::from_str(&text).map_err(|e| Error::document(format!("Invalid patch JSON: {e}")))?;
            store.patch(&at[0], revision, &operations)?
        }
        "assets" => store.assets(&at[0], args.number("--offset", 0)?, args.number("--limit", 50)?)?,
        "attach" => store.attach(&at[0], &at[1], args.required("--revision")?, args.value("--name"))?,
        "replace-asset" => store.replace_asset(&at[0], &at[1], &at[2], args.required("--revision")?)?,
        "extract" => store.extract(&at[0], &at[1], &at[2], args.required("--revision")?)?,
        "animate" => return animate_command(store, &args, &at[0], &at[1]),
        "render-gif" => render_gif(&store, &args, &at[0], &at[1])?,
        "preview" => {
            let (_, data) = store.read_asset(&at[0], &at[1], args.required("--revision")?)?;
            let (png, mut facts) = animate::sheet(&at[1], &data)?;
            facts.insert("preview".into(), new_file(&store, &at[2], "png", &png)?.into());
            facts.into()
        }
        "export" => export_command(&store, &args, at)?,
        "call" => return call(store, &global, &args, &at[0]),
        _ => unreachable!("checked above"),
    };
    Ok(report(Ok(result)))
}

fn text_in_root(store: &store::Store, file: &str, limit: usize, what: &str) -> Result<String> {
    let data = store::read_limited(&store.resolve(file, true)?, limit, what)?;
    String::from_utf8(data).map_err(|_| Error::document(format!("{what} must be UTF-8")))
}

fn export_command(store: &store::Store, args: &Args, at: &[String]) -> Result<Value> {
    let (note, format, output) = (&at[0], at[1].as_str(), &at[2]);
    if !matches!(format, "reze" | "md" | "pdf" | "obsidian") {
        return Err(Error::usage("argument format: choose from reze, md, pdf, obsidian"));
    }
    if args.value("--engine").is_some() {
        eprintln!("reze: --engine is ignored; the engine is built in.");
    }
    let options_json = args.value("--options-json");
    let options_file = args.value("--options-file");
    let font_dir = args.value("--font-dir");
    if format != "pdf" && (options_json.is_some() || options_file.is_some() || font_dir.is_some()) {
        return Err(Error::document("PDF options and font-dir apply only to PDF export"));
    }
    if options_json.is_some() && options_file.is_some() {
        return Err(Error::document("Provide only one of --options-json or --options-file"));
    }
    let text = match options_file {
        Some(file) => Some(text_in_root(store, file, 16_000, "PDF options file")?),
        None => options_json.map(str::to_owned),
    };
    let options = text.map(|text| {
        if text.len() > 16_000 {
            return Err(Error::document("PDF options JSON exceeds 16 KB"));
        }
        serde_json::from_str::<Value>(&text).map_err(|e| Error::document(format!("Invalid PDF options JSON: {e}")))
    }).transpose()?;
    match format {
        "obsidian" => export::obsidian(store, note, output),
        "pdf" => export::pdf(store, note, output, options.as_ref(), font_dir),
        "md" => export::markdown(store, note, output),
        _ => export::portable(store, note, output),
    }
}

/// Run one MCP tool once, with the same JSON arguments and result.
/// A new file inside the roots with this ending; never over another.
fn new_file(store: &store::Store, value: &str, ending: &str, data: &[u8]) -> Result<String> {
    let path = output_path(store, value, ending)?;
    store::create_once(&path, data)?;
    Ok(path.display().to_string())
}

fn output_path(store: &store::Store, value: &str, ending: &str) -> Result<std::path::PathBuf> {
    let path = store.resolve(value, false)?;
    if store::extension(&path) != ending || path.exists() {
        return Err(Error::document(format!("Choose a new .{ending} output filename")));
    }
    Ok(path)
}

fn specification(store: &store::Store, file: &str) -> Result<serde_json::Map<String, Value>> {
    let text = text_in_root(store, file, 9_000_000, "Animation file")?;
    match serde_json::from_str(&text) {
        Ok(Value::Object(spec)) => Ok(spec),
        Ok(_) => Err(Error::document("The animation file must hold one JSON object with frames")),
        Err(error) => Err(Error::document(format!("Invalid animation JSON: {error}"))),
    }
}

fn render_gif(store: &store::Store, args: &Args, spec: &str, output: &str) -> Result<Value> {
    let read = |file: &str| text_in_root(store, file, 512 * 1024, "Frame file");
    let made = animate::render(&specification(store, spec)?, &read)?;
    let mut result = made.facts();
    result.insert("path".into(), new_file(store, output, "gif", &made.gif)?.into());
    if let Some(preview) = args.value("--preview") {
        let (png, _) = animate::sheet("a.gif", &made.gif)?;
        result.insert("preview".into(), new_file(store, preview, "png", &png)?.into());
    }
    Ok(result.into())
}

/// `animate` is the tool of the same work, with its picture written to a file.
fn animate_command(store: store::Store, args: &Args, note: &str, spec: &str) -> Result<i32> {
    let mut arguments = specification(&store, spec)?;
    arguments.insert("path".into(), note.into());
    arguments.insert("expected_revision".into(), args.required("--revision")?.into());
    arguments.insert("replace".into(), args.has("--replace").into());
    if let Some(name) = args.value("--name") {
        arguments.insert("name".into(), name.into());
    }
    // Refused before the note changes, not after.
    if let Some(output) = args.value("--preview") {
        output_path(&store, output, "png")?;
    }
    let toolbox = tools::Toolbox { store, live: None, remote: false };
    let reply = toolbox.call("document_animate", &Value::Object(arguments));
    let (mut result, mut png, mut said) = (Value::Null, None, String::new());
    for block in reply.content {
        match block {
            tools::Block::Text(text) => {
                result = serde_json::from_str(&text).unwrap_or_default();
                said = text;
            }
            tools::Block::Image(data, _) => png = STANDARD.decode(data).ok(),
        }
    }
    if reply.is_error {
        return Err(Error::document(said.split_once("document_animate: ").map_or(said.clone(), |(_, message)| message.to_owned())));
    }
    if let (Some(output), Some(png)) = (args.value("--preview"), png) {
        result["preview"] = new_file(&toolbox.store, output, "png", &png)?.into();
    }
    emit(&json!({"ok": true, "result": result}))?;
    Ok(0)
}

fn call(store: store::Store, global: &Args, args: &Args, tool: &str) -> Result<i32> {
    let arguments: Value = serde_json::from_str(args.value("--arguments-json").unwrap_or("{}"))?;
    if !arguments.is_object() {
        return Err(Error::kind("ValueError", "--arguments-json must be a JSON object"));
    }
    let live = global.value("--live-sessions-dir").map(|dir| live::Live::new(&store::expand(dir))).transpose()?;
    let toolbox = tools::Toolbox { store, live, remote: false };
    let reply = toolbox.call(tool, &arguments);
    let mut content = Vec::new();
    let mut images = Vec::new();
    for block in reply.content {
        match block {
            tools::Block::Text(text) => content.push(json!({"type": "text", "text": text})),
            tools::Block::Image(data, mime) => images.push((data, mime)),
        }
    }
    let mut value = json!({"content": content, "is_error": reply.is_error});
    if let Some(structured) = reply.structured {
        value["structured_content"] = structured;
    }
    if !images.is_empty() {
        let output = args.value("--output").ok_or_else(|| Error::kind("ValueError", "This tool returns images; provide --output with a new PNG filename"))?;
        if images.len() != 1 {
            return Err(Error::kind("ValueError", "This tool returned multiple images; retrieve them individually"));
        }
        let (data, mime) = &images[0];
        let path = toolbox.store.resolve(&store::absolute(&store::expand(output)).to_string_lossy(), false)?;
        if store::extension(&path) != "png" || mime != "image/png" {
            return Err(Error::kind("ValueError", "Choose a new .png output filename"));
        }
        let data = STANDARD.decode(data).map_err(|_| Error::kind("ValueError", "Invalid image data"))?;
        store::create_once(&path, &data)?;
        value["imageOutput"] = path.display().to_string().into();
    }
    emit(&json!({"ok": !reply.is_error, "result": value}))?;
    Ok(if reply.is_error { 2 } else { 0 })
}
