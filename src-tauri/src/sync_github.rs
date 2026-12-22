//! Keeps the shared layout in the owner's private GitHub repository
//! `macropad-sync`, as `config.json`, through GitHub's contents API. The token
//! is the one the GitHub CLI (`gh`) already holds: the app stores no secret.

use crate::sync::SharedLayout;
use std::time::Duration;

/// Repository of the owner that holds the shared layout.
pub const REPO_NAME: &str = "macropad-sync";
/// File inside it.
pub const FILE: &str = "config.json";

const API: &str = "https://api.github.com";

/// A connection to the owner's sync repository.
pub struct GitHub {
    agent: ureq::Agent,
    token: String,
    /// `owner/macropad-sync`.
    repo: String,
}

/// The shared layout as stored, with the version GitHub needs to replace it.
#[derive(Debug, PartialEq)]
pub struct Stored {
    pub layout: SharedLayout,
    pub sha: String,
}

impl GitHub {
    /// Connects with the token of the GitHub CLI to the repository of the
    /// account it is logged in to.
    pub fn connect() -> Result<Self, String> {
        let token = crate::platform::github_cli::token()?;
        let agent = agent();
        let user: serde_json::Value = read_json(agent.get(&format!("{API}/user")), &token)?;
        let login = user["login"].as_str().ok_or("GitHub did not say who is logged in")?;
        Ok(GitHub { agent, token, repo: format!("{login}/{REPO_NAME}") })
    }

    /// The stored layout, or `None` before the first one is written.
    pub fn read(&self) -> Result<Option<Stored>, String> {
        let request = self.agent.get(&self.file_url());
        match read_json::<serde_json::Value>(request, &self.token) {
            Ok(file) => parse_contents(&file).map(Some),
            Err(error) if error.starts_with("404") => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Writes the layout over the version `sha` (none for the first one) and
    /// returns the new version.
    pub fn write(&self, layout: &SharedLayout, sha: Option<&str>) -> Result<String, String> {
        let json = serde_json::to_string_pretty(layout).map_err(|e| e.to_string())?;
        let mut body = serde_json::json!({
            "message": format!("MacroPad layout from {}", layout.machine),
            "content": base64_encode(json.as_bytes()),
        });
        if let Some(sha) = sha {
            body["sha"] = serde_json::Value::from(sha);
        }
        let request = self.agent.put(&self.file_url());
        let answer: serde_json::Value = send_json(request, &self.token, &body)?;
        answer["content"]["sha"].as_str().map(str::to_string).ok_or_else(|| "GitHub did not return the new version".to_string())
    }

    fn file_url(&self) -> String {
        format!("{API}/repos/{}/contents/{FILE}", self.repo)
    }
}

/// HTTPS checked against the operating system's trust store, like the web
/// previews, so it works behind company proxies.
fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig};
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("MacroPad")
        .http_status_as_error(false)
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

fn read_json<T: serde::de::DeserializeOwned>(request: ureq::RequestBuilder<ureq::typestate::WithoutBody>, token: &str) -> Result<T, String> {
    let response = request
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| format!("GitHub could not be reached: {e}"))?;
    answer(response)
}

fn send_json<T: serde::de::DeserializeOwned>(
    request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    token: &str,
    body: &serde_json::Value,
) -> Result<T, String> {
    let response = request
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(|e| format!("GitHub could not be reached: {e}"))?;
    answer(response)
}

/// The JSON of a successful answer, or the status and GitHub's message.
fn answer<T: serde::de::DeserializeOwned>(mut response: ureq::http::Response<ureq::Body>) -> Result<T, String> {
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(|e| format!("GitHub's answer could not be read: {e}"))?;
    if !(200..300).contains(&status) {
        let message = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v["message"].as_str().map(str::to_string));
        return Err(format!("{status} {}", message.unwrap_or_default()).trim().to_string());
    }
    serde_json::from_str(&text).map_err(|e| format!("GitHub's answer is not valid: {e}"))
}

/// The layout and its version from a contents API answer.
fn parse_contents(file: &serde_json::Value) -> Result<Stored, String> {
    let sha = file["sha"].as_str().ok_or("the stored layout has no version")?.to_string();
    let encoded = file["content"].as_str().ok_or("the stored layout has no content")?;
    let bytes = base64_decode(encoded).ok_or("the stored layout is not valid base64")?;
    let layout = serde_json::from_slice(&bytes).map_err(|e| format!("the stored layout is not valid: {e}"))?;
    Ok(Stored { layout, sha })
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let bits = (u32::from(group[0]) << 16) | (u32::from(group[1]) << 8) | u32::from(group[2]);
        for index in 0..4 {
            if index <= chunk.len() {
                text.push(char::from(ALPHABET[((bits >> (18 - 6 * index)) & 63) as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// Decodes base64, skipping the line breaks GitHub puts in it.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0u32);
    for character in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let value = ALPHABET.iter().position(|a| *a == character)? as u32;
        bits = (bits << 6) | value;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_alphabet_and_padding() {
        for (plain, encoded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy"), ("Música ✓", "TcO6c2ljYSDinJM=")] {
            assert_eq!(base64_encode(plain.as_bytes()), encoded);
            assert_eq!(base64_decode(encoded).unwrap(), plain.as_bytes());
        }
        // GitHub breaks its base64 into lines.
        assert_eq!(base64_decode("Zm9v\nYmFy\n").unwrap(), b"foobar");
        assert!(base64_decode("Zm9v!").is_none());
    }

    #[test]
    fn a_contents_answer_gives_the_layout_and_its_version() {
        let layout = crate::sync::share(&crate::config::Config::default_config(), "windows", 42);
        let json = serde_json::to_string(&layout).unwrap();
        let answer = serde_json::json!({ "sha": "abc123", "content": base64_encode(json.as_bytes()) });
        assert_eq!(parse_contents(&answer).unwrap(), Stored { layout, sha: "abc123".into() });
        assert!(parse_contents(&serde_json::json!({ "sha": "x", "content": "bm90IGpzb24=" })).is_err());
    }

    /// Reads the real repository with the logged-in GitHub CLI. Run with `--ignored`.
    #[test]
    #[ignore]
    fn reads_the_real_repository() {
        let github = GitHub::connect().expect("gh is logged in");
        println!("{:?}", github.read().map(|stored| stored.map(|s| (s.sha, s.layout.updated, s.layout.machine))));
    }
}
