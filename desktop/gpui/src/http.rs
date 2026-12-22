//! Blocking HTTPS for background workers only. Share the connection pool
//! and enforce each caller's limit even when the body is chunked.
use reqwest::blocking::Client;
use std::{io::Read, sync::LazyLock, time::Duration};

static CLIENT: LazyLock<Result<Client, reqwest::Error>> = LazyLock::new(|| {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent(concat!("Reze/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(4))
        .build()
});

fn bounded(body: impl Read, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    body.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

pub fn get(url: &str, limit: u64, seconds: u64, accept: &str) -> Option<Vec<u8>> {
    let response = CLIENT
        .as_ref()
        .ok()?
        .get(url)
        .header(reqwest::header::ACCEPT, accept)
        .timeout(Duration::from_secs(seconds))
        .send()
        .ok()?;
    if !response.status().is_success() || response.content_length().is_some_and(|len| len > limit) {
        return None;
    }
    bounded(response, limit)
}

/// The shared HTTPS-only client, for a caller that sets its own headers.
pub fn client() -> Option<&'static Client> {
    CLIENT.as_ref().ok()
}

/// Why `open` got no body: no answer at all, or the server's HTTP status.
pub enum Failure {
    Offline(String),
    Status(u16),
}

/// A large download read in pieces by a caller that reports progress: the
/// response (readable as the body, `content_length` for the size) once the
/// server answered with success. `seconds` covers the whole transfer.
pub fn open(url: &str, seconds: u64, accept: &str) -> Result<reqwest::blocking::Response, Failure> {
    let client = CLIENT.as_ref().map_err(|error| Failure::Offline(error.to_string()))?;
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, accept)
        .timeout(Duration::from_secs(seconds))
        .send()
        .map_err(|error| Failure::Offline(error.to_string()))?;
    if !response.status().is_success() {
        return Err(Failure::Status(response.status().as_u16()));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforce_limit_while_streaming() {
        assert_eq!(bounded(&b"abc"[..], 3).unwrap(), b"abc");
        let mut input = &b"abcdef"[..];
        assert!(bounded(&mut input, 3).is_none());
        assert_eq!(input, b"ef");
    }

    #[test]
    fn reject_plaintext_before_connecting() {
        let error = CLIENT
            .as_ref()
            .unwrap()
            .get("http://example.invalid")
            .send()
            .unwrap_err();
        assert!(error.is_builder());
    }
}
