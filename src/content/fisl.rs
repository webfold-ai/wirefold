//! December 2026 FISL lookup response formats and expiry handling.
use super::{rasl, Cid};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use url::Url;
/// FISL address. Unknown schemes preserved, never fetched by this module.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Addr {
    /// Absolute retrieval location.
    pub url: String,
    /// Optional address expiry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
}
/// A location record; publisher and size are untrusted hints.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Location {
    /// Optional publisher DID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// One or more absolute locations.
    pub addrs: Vec<Addr>,
    /// Unverified size hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Optional record expiry ceiling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
}
/// JSON response envelope.
#[derive(Debug, Serialize, Deserialize)]
pub struct Locations {
    /// Records.
    pub locations: Vec<Location>,
}
/// Supported lookup response formats.
#[derive(Clone, Copy, Debug)]
pub enum Format {
    /// JSON
    Json,
    /// JSON lines
    Jsonl,
}
/// Create a lookup URL from an approved index origin.
pub fn lookup(index: &Url, cid: Cid, format: Format) -> Result<Url> {
    ensure!(
        rasl::https(index) && cid.as_bytes().len() == 36,
        "invalid lookup"
    );
    let mut u = index.clone();
    u.set_path(&format!(
        "/routing/locations/{cid}/{}",
        match format {
            Format::Json => "json",
            Format::Jsonl => "jsonl",
        }
    ));
    u.set_query(None);
    Ok(u)
}
const MAX_RESPONSE: usize = 1_048_576;
fn date(value: &Option<String>) -> Result<Option<OffsetDateTime>> {
    value
        .as_deref()
        .map(|x| OffsetDateTime::parse(x, &Rfc3339))
        .transpose()
        .map_err(Into::into)
}
/// Validate response shape and retain only live records and addresses.
/// This is a bounded client profile, not a claim of unbounded JSONL streaming.
pub fn decode(body: &[u8], format: Format, now: OffsetDateTime) -> Result<Vec<Location>> {
    ensure!(body.len() <= MAX_RESPONSE, "FISL response bound");
    let locations: Vec<Location> = match format {
        Format::Json => serde_json::from_slice::<Locations>(body)?.locations,
        Format::Jsonl => std::str::from_utf8(body)?
            .lines()
            .filter(|line| !line.is_empty())
            .map(serde_json::from_str)
            .collect::<std::result::Result<_, _>>()?,
    };
    ensure!(locations.len() <= 4096, "too many locations");
    let mut live = Vec::new();
    for mut l in locations {
        if date(&l.expires)?.is_some_and(|t| t <= now) {
            continue;
        }
        ensure!(!l.addrs.is_empty() && l.addrs.len() <= 64, "address count");
        if let Some(p) = &l.publisher {
            ensure!(
                p.starts_with("did:") && p.len() <= 2048 && !p.chars().any(char::is_whitespace),
                "publisher DID"
            );
        }
        let mut addrs = Vec::new();
        for a in l.addrs {
            ensure!(a.url.len() <= 8192, "URL bound");
            Url::parse(&a.url)?;
            if !date(&a.expires)?.is_some_and(|t| t <= now) {
                addrs.push(a);
            }
        }
        l.addrs = addrs;
        if !l.addrs.is_empty() {
            live.push(l);
        }
    }
    Ok(live)
}
/// Choose live HTTPS retrieval URLs against exact approved origins; caller
/// must verify returned bytes and enforce DNS/redirect policy.
pub fn candidates(records: &[Location], approved: &[Url]) -> Vec<Url> {
    records
        .iter()
        .flat_map(|l| &l.addrs)
        .filter_map(|a| Url::parse(&a.url).ok())
        .filter(|u| rasl::allowed(u, approved))
        .take(128)
        .collect()
}
