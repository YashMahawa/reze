//! Web pictures are disposable cache entries. Their Markdown stays in the note.
use crate::{inert_svg_bytes, sniff_image, MAX_IMAGE};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::Write,
    net::{Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
    sync::{Condvar, LazyLock, Mutex},
    time::{Instant, SystemTime},
};

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a != 0
        && a < 224
        && !ip.is_loopback()
        && !ip.is_private()
        && !ip.is_link_local()
        && !(a == 100 && (64..128).contains(&b))
}

fn valid_host(host: &str) -> bool {
    if let Some(literal) = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let Ok(ip) = literal.parse::<Ipv6Addr>() else {
            return false;
        };
        if let Some(v4) = ip.to_ipv4() {
            return public_v4(v4);
        }
        return !ip.is_multicast() && !ip.is_unicast_link_local() && !ip.is_unique_local();
    }
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return public_v4(ip);
    }
    // Reject legacy numeric hosts (short, octal, hex) accepted by some clients.
    let numeric = |label: &str| {
        label.bytes().all(|b| b.is_ascii_digit())
            || label
                .strip_prefix("0x")
                .is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    host != "localhost"
        && !host.ends_with(".localhost")
        && host.len() <= 253
        && !host.split('.').all(numeric)
        && host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub fn web_image_url(target: &str) -> Option<String> {
    if !(target.starts_with("//")
        || target
            .get(..4)
            .is_some_and(|s| s.eq_ignore_ascii_case("http")))
    {
        return None;
    }
    if target
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    let rest = match target.strip_prefix("//") {
        Some(rest) => rest,
        None => {
            let (scheme, rest) = target.split_once("://")?;
            if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
                return None;
            }
            rest
        }
    };
    let rest = rest.split('#').next()?;
    let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    if !valid_host(&host) {
        return None;
    }
    let slash = if path.starts_with('/') { "" } else { "/" };
    Some(format!("https://{host}{slash}{path}"))
}

pub fn web_image_host(url: &str) -> &str {
    url.strip_prefix("https://")
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or_default()
}

pub fn web_image_key(url: &str) -> String {
    format!("{:x}", Sha256::digest(url.as_bytes()))
}

pub fn accept_web_image(bytes: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    if bytes.len() > MAX_IMAGE {
        return None;
    }
    match sniff_image(bytes) {
        Some("image/jpeg") => Some(("jpg", bytes.to_vec())),
        Some(mime) => Some((mime.strip_prefix("image/")?, bytes.to_vec())),
        None => {
            let start =
                String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
            let start = start.trim_start_matches('\u{feff}').trim_start();
            if start.starts_with("<svg")
                || (start.starts_with("<?xml") || start.starts_with("<!--"))
                    && start.contains("<svg")
            {
                return Some(("svg", inert_svg_bytes(bytes)?));
            }
            None
        }
    }
}

/// The desktop apps and their export engine share the same cache.
pub fn web_image_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Reze/cache");
    #[cfg(target_os = "macos")]
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Library/Caches/dev.agichaos.reze");
    #[cfg(not(any(windows, target_os = "macos")))]
    let dir = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache")))?
        .join("reze");
    Some(dir.join("web-images"))
}

pub fn cached_web_image(dir: &Path, url: &str) -> Option<PathBuf> {
    let base = dir.join(web_image_key(url));
    for ext in ["png", "jpg", "gif", "webp", "avif", "svg"] {
        let path = base.with_extension(ext);
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_IMAGE as u64)
        {
            if let Ok(file) = File::options().write(true).open(&path) {
                let _ = file.set_modified(SystemTime::now());
            }
            return Some(path);
        }
    }
    None
}

pub fn prune_web_images(dir: &Path, budget: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let path = entry.path();
            if !meta.is_file() || path.extension().is_some_and(|ext| ext == "part") {
                return None;
            }
            Some((meta.modified().ok()?, meta.len(), path))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    if total > budget {
        files.sort_unstable_by_key(|item| item.0);
        for (_, len, path) in files {
            if fs::remove_file(path).is_ok() {
                total -= len;
                if total <= budget {
                    break;
                }
            }
        }
    }
}

// None while in flight, otherwise the time the request failed.
static REQUESTS: LazyLock<Mutex<HashMap<String, Option<Instant>>>> =
    LazyLock::new(Default::default);

static FINISHED: Condvar = Condvar::new();

pub enum WebImage {
    Cached(PathBuf),
    Placeholder { failed: bool },
}

pub struct WebDownload {
    dir: PathBuf,
    url: String,
}

/// Called with a normalized URL. Only the first viewer starts a worker.
pub fn request_web_image(
    dir: PathBuf,
    url: &str,
    enabled: bool,
    start: impl FnOnce(WebDownload),
) -> WebImage {
    let pending = WebImage::Placeholder { failed: false };
    if !enabled {
        return pending;
    }
    let mut requests = REQUESTS.lock().unwrap();
    if let Some(path) = cached_web_image(&dir, url) {
        return WebImage::Cached(path);
    }
    requests.retain(|_, when| when.is_none_or(|t| t.elapsed().as_secs() < 60));
    if let Some(when) = requests.get(url) {
        return WebImage::Placeholder {
            failed: when.is_some(),
        };
    }
    requests.insert(url.to_owned(), None);
    drop(requests);
    start(WebDownload {
        dir,
        url: url.to_owned(),
    });
    pending
}

/// An export worker can join a request already started by a reader.
pub fn load_web_image(dir: &Path, url: &str, fetch: impl FnOnce(&str) -> Option<Vec<u8>>) -> Option<PathBuf> {
    match request_web_image(dir.to_owned(), url, true, |job| job.run(fetch)) {
        WebImage::Cached(path) => Some(path),
        WebImage::Placeholder { failed: true } => None,
        WebImage::Placeholder { failed: false } => {
            let requests = REQUESTS.lock().unwrap();
            let _guard = FINISHED.wait_timeout_while(requests, std::time::Duration::from_secs(20),
                |requests| matches!(requests.get(url), Some(None))).unwrap();
            cached_web_image(dir, url)
        }
    }
}

impl WebDownload {
    pub fn run(self, fetch: impl FnOnce(&str) -> Option<Vec<u8>>) {
        let saved = fetch(&self.url)
            .and_then(|bytes| accept_web_image(&bytes))
            .is_some_and(|(ext, bytes)| self.save(ext, &bytes).is_ok());
        let mut requests = REQUESTS.lock().unwrap();
        if saved {
            requests.remove(&self.url);
        } else {
            requests.insert(self.url, Some(Instant::now()));
        }
        FINISHED.notify_all();
    }

    fn save(&self, ext: &str, bytes: &[u8]) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let partial = self
            .dir
            .join(web_image_key(&self.url))
            .with_extension("part");
        if partial.symlink_metadata().is_ok_and(|meta| meta.is_file() &&
            meta.modified().is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() > 60))) {
            let _ = fs::remove_file(&partial);
        }
        let mut file = File::create_new(&partial)?;
        let result = file.write_all(bytes);
        drop(file);
        let result = result
            .and_then(|()| fs::rename(&partial, partial.with_extension(ext)));
        if result.is_err() {
            let _ = fs::remove_file(partial);
        } else {
            prune_web_images(&self.dir, 200 * 1024 * 1024);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_keys() {
        assert_eq!(web_image_url("//cdn.test").as_deref(), Some("https://cdn.test/"));
        assert_eq!(web_image_url("http://8.8.8.8/p?q=1").as_deref(), Some("https://8.8.8.8/p?q=1"));
        let url = "https://example.org/a.png";
        for target in [
            url,
            "http://example.org/a.png",
            "//Example.org:443/a.png#top",
        ] {
            assert_eq!(web_image_url(target).as_deref(), Some(url));
        }
        assert_eq!(
            web_image_key(url),
            "077c887d094368c955d80cb3562e2e0284d1355693196dfdd87e42854ac81349"
        );
        for host in [
            "user@example.org",
            "example.org:8443",
            "localhost",
            "foo.Localhost.",
            "127.0.0.1",
            "10.0.0.5",
            "192.168.1.1",
            "172.31.0.1",
            "100.64.1.2",
            "[::1]",
            "[fd00::1]",
            "169.254.1.1",
            "[fe80::1]",
            "[::ffff:127.0.0.1]",
            "0.0.0.0",
            "224.0.0.1",
            "[::]",
            "[ff02::1]",
            "127.1",
            "2130706433",
            "0x7f000001",
        ] {
            assert!(
                web_image_url(&format!("https://{host}/a")).is_none(),
                "{host}"
            );
        }
        for target in [
            "file:///a",
            "ftp://x/a",
            "data:image/png",
            "/foo",
            "https:///x",
        ] {
            assert!(web_image_url(target).is_none());
        }
    }

    #[test]
    fn only_pictures_and_inert_svg() {
        assert!(accept_web_image(b"<svg invalid").is_none());
        assert!(accept_web_image(&vec![0; MAX_IMAGE + 1]).is_none());
        assert_eq!(accept_web_image(b"\x89PNG\r\n\x1a\n").unwrap().0, "png");
        assert_eq!(accept_web_image(b"GIF89a").unwrap().0, "gif");
        assert!(accept_web_image(b"<html>oops</html>").is_none());
        let (ext, svg) = accept_web_image(br#"<svg xmlns="http://www.w3.org/2000/svg" onload="bad()"><script>bad()</script><image href="https://example.org"/><rect width="5"/></svg>"#).unwrap();
        assert_eq!(ext, "svg");
        let text = String::from_utf8(svg).unwrap();
        assert!(
            text.contains("rect")
                && !text.contains("script")
                && !text.contains("onload")
                && !text.contains("example.org")
        );
    }

    #[test]
    fn single_request_touch_and_prune() {
        let dir = std::env::temp_dir().join(format!("reze-web-{}", std::process::id()));
        let url = "https://example.org/test.gif";
        let request = |enabled, start: fn(WebDownload)| request_web_image(dir.clone(), url, enabled, start);
        let unexpected: fn(WebDownload) = |_| panic!("unexpected download");
        request(false, unexpected);
        request_web_image(dir.clone(), url, true, |job| {
            request(true, unexpected);
            job.run(|_| Some(b"GIF89a".to_vec()));
        });
        let cached = load_web_image(&dir, url, |_| panic!("export downloaded a cached picture"));
        assert_eq!(fs::read(cached.unwrap()).unwrap(), b"GIF89a");
        let old = dir.join("old.png");
        for path in [&old, &dir.join(web_image_key(url)).with_extension("gif")] {
            fs::write(path, b"GIF89a").unwrap();
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH)
                .unwrap();
        }
        let WebImage::Cached(hit) = request(true, unexpected) else {
            panic!()
        };
        prune_web_images(&dir, 6);
        assert!(hit.exists() && !old.exists());
        fs::remove_dir_all(&dir).unwrap();
        request_web_image(dir.clone(), url, true, |job| job.run(|_| None));
        assert!(matches!(
            request(true, unexpected),
            WebImage::Placeholder { failed: true }
        ));
    }
}

/// What a web image's placeholder says: the alt text (or the site) over
/// the site (or why it failed). Shared so every app words and lays it out
/// alike; `failed_text` is "Image could not be loaded", translated.
pub struct WebImageCard {
    pub title: String,
    pub detail: String,
    pub failed: bool,
}

pub fn web_image_card_text(url: &str, alt: &str, failed: bool, failed_text: &str) -> WebImageCard {
    let host = web_image_host(url).to_owned();
    let alt = alt.chars().filter(|c| !c.is_control()).collect::<String>();
    let alt = alt.trim();
    let (title, detail) = match (alt.is_empty(), failed) {
        (true, false) => (host, String::new()),
        (true, true) => (failed_text.to_owned(), host),
        (false, false) => (alt.to_owned(), host),
        (false, true) => (alt.to_owned(), format!("{failed_text} · {host}")),
    };
    WebImageCard { title, detail, failed }
}

/// A card laid out for a note whose body text is `em` px: the title at the
/// body size, the detail a step smaller (never under 15 px), a picture
/// glyph above them, all centred in a card `height` tall.
pub struct WebImageLayout {
    pub height: f64,
    pub scale: f64,
    pub title_size: f64,
    pub detail_size: f64,
    pub title: Vec<String>,
    pub detail: Vec<String>,
    /// The top of the 34 × 28 (× `scale`) glyph.
    pub glyph_top: f64,
    /// The middle of each title line, then of the detail line.
    pub title_middles: Vec<f64>,
    pub detail_middle: f64,
}

impl WebImageCard {
    pub fn layout(&self, width: f64, em: f64) -> WebImageLayout {
        let title_size = em.max(17.0);
        let detail_size = (em * 0.85).max(15.0);
        let scale = title_size / 17.0;
        let height = if self.failed { 132.0 } else { 180.0 } * scale;
        let title = wrap(&self.title, ((width - 48.0) / (title_size * 0.56)).max(4.0) as usize, 2);
        let detail = wrap(&self.detail, ((width - 48.0) / (detail_size * 0.52)).max(4.0) as usize, 1);
        let line = title_size * 1.4;
        let block = (30.0 + 12.0) * scale + line * title.len() as f64 + if detail.is_empty() { 0.0 } else { detail_size * 1.45 };
        let glyph_top = ((height - block) / 2.0).max(10.0);
        let first = glyph_top + (30.0 + 12.0) * scale + line / 2.0;
        let title_middles = (0..title.len()).map(|i| first + line * i as f64).collect::<Vec<_>>();
        let detail_middle = first + line * (title.len() as f64 - 0.5) + detail_size * 0.72;
        WebImageLayout { height, scale, title_size, detail_size, title, detail, glyph_top, title_middles, detail_middle }
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Up to `rows` lines of about `columns` characters, the last cut with "…".
fn wrap(text: &str, columns: usize, rows: usize) -> Vec<String> {
    let mut chars = text.chars().peekable();
    let mut lines = Vec::new();
    while chars.peek().is_some() && lines.len() < rows {
        let mut line: String = chars.by_ref().take(columns).collect();
        if lines.len() + 1 == rows && chars.peek().is_some() {
            line.pop();
            line.push('…');
        }
        lines.push(line);
    }
    lines
}

/// The placeholder as SVG for the Live and Read renderers: a rounded card
/// with a picture glyph, the title in the text colour and the detail muted.
pub fn web_image_card(card: &WebImageCard, width: f64, em: f64, surface: &str, text: &str, muted: &str) -> String {
    let l = card.layout(width, em);
    let (height, k) = (l.height, l.scale);
    let centre = width / 2.0;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><rect width="100%" height="{height}" rx="16" fill="{surface}"/>"#
    );
    // The picture glyph: a frame, a sun and a hill, drawn on a 34 × 28 grid.
    svg.push_str(&format!(
        r#"<g transform="translate({} {}) scale({k})"><g fill="none" stroke="{muted}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><rect x="1" y="1" width="32" height="26" rx="6"/><path d="M2 23 l9 -9 l7 6 l5 -4 l10 8"/></g><circle cx="23" cy="9" r="3" fill="{muted}"/></g>"#,
        centre - 17.0 * k,
        l.glyph_top
    ));
    for (line, middle) in l.title.iter().zip(&l.title_middles) {
        svg.push_str(&format!(
            r#"<text x="{centre}" y="{middle}" dominant-baseline="central" text-anchor="middle" font-family="Manrope, sans-serif" font-size="{}" font-weight="600" fill="{text}">{}</text>"#,
            l.title_size,
            escape(line)
        ));
    }
    for line in &l.detail {
        svg.push_str(&format!(
            r#"<text x="{centre}" y="{}" dominant-baseline="central" text-anchor="middle" font-family="Manrope, sans-serif" font-size="{}" fill="{muted}">{}</text>"#,
            l.detail_middle,
            l.detail_size,
            escape(line)
        ));
    }
    svg + "</svg>"
}
