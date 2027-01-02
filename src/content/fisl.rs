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
fn date(value: Option<&str>) -> Result<Option<OffsetDateTime>> {
    value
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
        if date(l.expires.as_deref())?.is_some_and(|t| t <= now) {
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
            if date(a.expires.as_deref())?.is_none_or(|t| t > now) {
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

/// Fetch a bounded DRISL block or raw object from exact, operator-approved
/// endpoints. Discovery cannot change the CID or confer access. The transport
/// receives a byte ceiling and must pin DNS, omit redirects and isolate auth.
/// Only unavailability (None) allows trying a different location.
pub fn retrieve(
    cid: Cid,
    body: &[u8],
    format: Format,
    approved: &[Url],
    clock: impl Fn() -> OffsetDateTime,
    mut fetch: impl FnMut(&Url, usize) -> Result<Option<Vec<u8>>>,
) -> Result<Vec<u8>> {
    try_live(body, format, approved, clock, |url| {
        let Some(bytes) = fetch(url, super::MAX_BLOCK)? else {
            return Ok(None);
        };
        ensure!(bytes.len() <= super::MAX_BLOCK, "object limit");
        super::verify(cid, &bytes)?;
        Ok(Some(bytes))
    })
}

fn try_live(
    body: &[u8],
    format: Format,
    approved: &[Url],
    clock: impl Fn() -> OffsetDateTime,
    attempt: impl FnMut(&Url) -> Result<Option<Vec<u8>>>,
) -> Result<Vec<u8>> {
    let live = decode(body, format, clock())?;
    try_records(&live, approved, clock, attempt)
}

fn try_records(
    live: &[Location],
    approved: &[Url],
    clock: impl Fn() -> OffsetDateTime,
    mut attempt: impl FnMut(&Url) -> Result<Option<Vec<u8>>>,
) -> Result<Vec<u8>> {
    ensure!(
        !approved.is_empty() && approved.len() <= 128,
        "endpoint budget"
    );
    let mut seen = std::collections::HashSet::new();
    let mut attempts = 0;
    for location in live {
        let ceiling = date(location.expires.as_deref())?;
        for addr in &location.addrs {
            let url = Url::parse(&addr.url)?;
            if !rasl::https(&url) || !approved.contains(&url) {
                continue;
            }
            let now = clock();
            if ceiling.is_some_and(|x| x <= now)
                || date(addr.expires.as_deref())?.is_some_and(|x| x <= now)
                || !seen.insert(url.clone())
            {
                continue;
            }
            attempts += 1;
            ensure!(attempts <= 8, "replica retry limit");
            if let Some(bytes) = attempt(&url)? {
                return Ok(bytes);
            }
        }
    }
    anyhow::bail!("no live authorized replica")
}

/// A span pin supplied by a trusted manifest, independent of location hints.
#[cfg(feature = "bao-ranges")]
#[derive(Clone, Copy)]
pub struct Span {
    /// Whole raw BDASL root.
    pub cid: Cid,
    /// Authenticated object length.
    pub total: u64,
    /// First byte.
    pub start: u64,
    /// Number of requested bytes.
    pub len: u64,
}
/// Retrieve one unaligned authenticated span. Never release an unverified prefix.
#[cfg(feature = "bao-ranges")]
pub fn retrieve_span(
    span: Span,
    body: &[u8],
    format: Format,
    approved: &[Url],
    clock: impl Fn() -> OffsetDateTime,
    fetch: impl FnMut(&Url, Span, usize) -> Result<Option<Vec<u8>>>,
) -> Result<Vec<u8>> {
    let live = decode(body, format, clock())?;
    read_span(span, &live, approved, clock, fetch)
}

/// Bind one immutable object for repeated AgentVFS reads. Parse discovery
/// once and recheck location expiry on every read. Refresh by rebinding.
#[cfg(feature = "bao-ranges")]
pub fn span_reader(
    cid: Cid,
    total: u64,
    body: &[u8],
    format: Format,
    approved: Vec<Url>,
    clock: impl Fn() -> OffsetDateTime + Send + Sync + 'static,
    fetch: impl Fn(&Url, Span, usize) -> Result<Option<Vec<u8>>> + Send + Sync + 'static,
) -> Result<impl Fn(u64, u64) -> Result<Vec<u8>> + Send + Sync + 'static> {
    let live = decode(body, format, clock())?;
    ensure!(
        cid.codec() == super::Codec::Raw
            && cid.multihash_type() == super::Multihash::Blake3
            && !approved.is_empty()
            && approved.len() <= 128,
        "invalid binding"
    );
    Ok(move |start, len| {
        read_span(
            Span {
                cid,
                total,
                start,
                len,
            },
            &live,
            &approved,
            &clock,
            &fetch,
        )
    })
}
#[cfg(feature = "bao-ranges")]
fn read_span(
    span: Span,
    live: &[Location],
    approved: &[Url],
    clock: impl Fn() -> OffsetDateTime,
    mut fetch: impl FnMut(&Url, Span, usize) -> Result<Option<Vec<u8>>>,
) -> Result<Vec<u8>> {
    use super::{bao_pages, Codec, Multihash};
    ensure!(
        span.cid.codec() == Codec::Raw
            && span.cid.multihash_type() == Multihash::Blake3
            && (1..=bao_pages::MAX_SPAN).contains(&span.len)
            && span
                .start
                .checked_add(span.len)
                .is_some_and(|end| end <= span.total),
        "invalid span"
    );
    try_records(live, approved, clock, |url| {
        let Some(proof) = fetch(url, span, bao_pages::MAX_SPAN_PROOF)? else {
            return Ok(None);
        };
        ensure!(proof.len() <= bao_pages::MAX_SPAN_PROOF, "proof limit");
        Ok(Some(bao_pages::verify_span(
            span.cid, span.total, span.start, span.len, &proof,
        )?))
    })
}
