//! A web link's hover preview: the page's title and description, read
//! from the start of its HTML (`og:title`, `<title>`, `og:description`,
//! `description`). With Writing › Load web previews on, each address is
//! asked for once, on a worker thread, only when its preview is shown;
//! off, or for an address that is not public HTTPS, nothing is fetched and
//! the preview shows the address alone, as GTK's always does.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{LazyLock, Mutex};

use regex::Regex;

/// How much of a page is read: the `<head>` is near the start.
const LIMIT: u64 = 256 * 1024;
/// The whole request, connection included.
const SECONDS: u64 = 5;
/// Characters kept of a title and a description.
const TITLE: usize = 160;
const DESCRIPTION: usize = 300;
/// Addresses remembered before the cache starts over.
const ENTRIES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub title: String,
    pub description: String,
}

enum Entry {
    Pending,
    Done(Option<Meta>),
}

/// Every window's previews share one cache, as the thumbnails do.
static PAGES: Mutex<Option<HashMap<String, Entry>>> = Mutex::new(None);

/// The title and description for `uri` if they are known. The first time,
/// with web previews on, this starts the fetch and redraws `cx`'s view when
/// it lands; until then (and when it fails) the answer is `None`.
pub fn meta<T: 'static>(uri: &str, cx: &mut gpui::Context<T>) -> Option<Meta> {
    if !crate::youtube::web_previews() || !fetchable(uri) {
        return None;
    }
    {
        let mut guard = PAGES.lock().ok()?;
        let pages = guard.get_or_insert_with(HashMap::new);
        if let Some(entry) = pages.get(uri) {
            return match entry {
                Entry::Done(meta) => meta.clone(),
                Entry::Pending => None,
            };
        }
        if pages.len() >= ENTRIES {
            pages.retain(|_, entry| matches!(entry, Entry::Pending));
        }
        pages.insert(uri.to_owned(), Entry::Pending);
    }
    // A blocking request on its own thread, as `youtube` and `web_images`
    // fetch, so it never holds one of GPUI's executor threads.
    let (send, receive) = futures::channel::oneshot::channel::<Option<Meta>>();
    let url = uri.to_owned();
    std::thread::spawn(move || {
        let _ = send.send(fetch(&url));
    });
    let key = uri.to_owned();
    cx.spawn(async move |this, cx| {
        let meta = receive.await.ok().flatten();
        if let Ok(mut guard) = PAGES.lock() {
            guard.get_or_insert_with(HashMap::new).insert(key, Entry::Done(meta));
        }
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
    None
}

fn fetch(url: &str) -> Option<Meta> {
    let response = crate::http::open(url, SECONDS, "text/html,application/xhtml+xml;q=0.9,*/*;q=0.1").ok()?;
    let html = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| value.to_ascii_lowercase().contains("html"));
    if !html {
        return None;
    }
    let mut bytes = Vec::new();
    let mut body = response.take(LIMIT);
    body.read_to_end(&mut bytes).ok()?;
    page_meta(&String::from_utf8_lossy(&bytes))
}

/// Only public HTTPS sites are asked: no plain HTTP (the client refuses
/// it anyway), no `localhost`, bare names, `.local` hosts or IP literals,
/// so hovering a link never pokes the local network.
pub fn fetchable(uri: &str) -> bool {
    let Some(rest) = uri.get(..8).filter(|scheme| scheme.eq_ignore_ascii_case("https://")).and_then(|_| uri.get(8..)) else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    if host.starts_with('[') {
        return false;
    }
    let host = host.split(':').next().unwrap_or("").trim_end_matches('.').to_ascii_lowercase();
    let local = ["localhost", "local", "internal", "lan", "home.arpa"]
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")));
    !host.is_empty() && host.contains('.') && !local && host.parse::<std::net::Ipv4Addr>().is_err()
}

static META_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<meta\b[^>]*>").unwrap());
static ATTRIBUTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)\b(property|name|content)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());
static TITLE_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<title\b[^>]*>(.*?)</title\s*>").unwrap());
static HEAD_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</head\s*>").unwrap());

/// A page's title and description from its HTML head: Open Graph and
/// Twitter tags first, then `<title>` and `description`.
pub fn page_meta(html: &str) -> Option<Meta> {
    // Only the head: a body's inline SVG has `<title>`s of its own.
    let head = HEAD_END.find(html).map_or(html, |end| &html[..end.start()]);
    let mut tags: HashMap<String, String> = HashMap::new();
    for tag in META_TAG.find_iter(head) {
        let (mut key, mut content) = (None, None);
        for attribute in ATTRIBUTE.captures_iter(tag.as_str()) {
            let value = attribute.get(2).or_else(|| attribute.get(3)).map_or("", |value| value.as_str());
            if attribute[1].eq_ignore_ascii_case("content") {
                content = Some(value.to_owned());
            } else {
                key = Some(value.trim().to_ascii_lowercase());
            }
        }
        if let (Some(key), Some(content)) = (key, content) {
            tags.entry(key).or_insert(content);
        }
    }
    let pick = |keys: &[&str]| keys.iter().find_map(|key| tags.get(*key).map(|value| clean(value)).filter(|value| !value.is_empty()));
    let title = pick(&["og:title", "twitter:title"])
        .or_else(|| TITLE_TAG.captures(head).map(|found| clean(&found[1])).filter(|title| !title.is_empty()))?;
    let description = pick(&["og:description", "description", "twitter:description"]).unwrap_or_default();
    Some(Meta { title: cut(&title, TITLE), description: cut(&description, DESCRIPTION) })
}

/// Entities decoded and runs of white space made one space.
fn clean(text: &str) -> String {
    decode(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest.get(1..).and_then(|after| after.find(';').filter(|end| *end <= 10).map(|end| &after[..end]));
        let decoded = entity.and_then(|name| match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => {
                let number = name.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(code)
            }
        });
        match (entity, decoded) {
            (Some(name), Some(character)) => {
                out.push(character);
                rest = &rest[name.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// At most `limit` characters, with an ellipsis when cut.
fn cut(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_hosts_are_fetched() {
        for yes in ["https://example.com", "https://docs.rs/regex/latest#x", "https://user@sub.example.org:8443/a?b", "HTTPS://Example.COM/"] {
            assert!(fetchable(yes), "{yes}");
        }
        for no in [
            "http://example.com",
            "https://localhost:3000/x",
            "https://printer.local/",
            "https://router.lan",
            "https://intranet/",
            "https://192.168.1.1/admin",
            "https://[::1]/",
            "https://",
            "mailto:a@b.c",
            "ftp://example.com",
        ] {
            assert!(!fetchable(no), "{no}");
        }
    }

    #[test]
    fn open_graph_wins_over_the_title_tag() {
        let html = r#"<html><head><title>Plain  title</title>
            <meta property="og:title" content="Rich &amp; shiny">
            <meta name='description' content='A page about &lt;things&gt; &#8212; and more.'>
            </head><body><svg><title>Icon</title></svg></body></html>"#;
        let meta = page_meta(html).unwrap();
        assert_eq!(meta.title, "Rich & shiny");
        assert_eq!(meta.description, "A page about <things> — and more.");
    }

    #[test]
    fn falls_back_to_the_title_tag_and_ignores_the_body() {
        let html = "<HEAD><Title>\n  Rust  Docs\n</Title></HEAD><body><title>Not this</title>";
        assert_eq!(page_meta(html), Some(Meta { title: "Rust Docs".into(), description: String::new() }));
        assert_eq!(page_meta("<html><body><svg><title>Icon</title></svg>"), Some(Meta { title: "Icon".into(), description: String::new() }));
        assert_eq!(page_meta("<head></head><p>no title</p>"), None);
        assert_eq!(page_meta("<head><title>   </title></head>"), None);
    }

    #[test]
    fn entities_decode_and_unknown_ones_stay() {
        assert_eq!(decode("a &amp; b &#x41;&#66; &bogus; & c &nbsp;d"), "a & b AB &bogus; & c  d");
        assert_eq!(clean(" a\n\t b "), "a b");
    }

    #[test]
    fn long_text_is_cut_on_a_character() {
        assert_eq!(cut("héllo world", 5), "héllo…");
        assert_eq!(cut("short", 10), "short");
    }
}
