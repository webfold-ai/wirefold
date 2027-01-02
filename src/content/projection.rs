//! Content-addressed derived state, bound to authorization scope, input and code.
//! A CID binds bytes. The caller still authorizes the scope and supplies a
//! trusted checkpoint root and source cursor independently of the replica.
use super::{decode_typed, encode_drisl, snapshot::raw_sha256_digest, Cid};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};

/// Pins for one derived state. Source is the digest of the committed prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    /// SHA-256 of the domain-separated workspace/session identity.
    pub scope: Cid,
    /// SHA-256 of the exact source prefix.
    pub source: Cid,
    /// SHA-256 of transformation identity and configuration.
    pub recipe: Cid,
    /// Consumed source records.
    pub cursor: u64,
}
impl Context {
    /// Construct typed raw links from lowercase SHA-256 manifest values.
    pub fn new(scope: &str, source: &str, recipe: &str, cursor: u64) -> Result<Self> {
        Ok(Self {
            scope: raw_sha256_digest(scope)?,
            source: raw_sha256_digest(source)?,
            recipe: raw_sha256_digest(recipe)?,
            cursor,
        })
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint<T> {
    version: u8,
    context: Context,
    state: T,
}
/// Serialize once for immutable storage or publication.
pub fn seal<T: Serialize>(context: Context, state: &T) -> Result<(Cid, Vec<u8>)> {
    encode_drisl(&Checkpoint {
        version: 1,
        context,
        state,
    })
}
/// Verify the root, canonical encoding and all expected pins before use.
pub fn open<T: serde::de::DeserializeOwned>(
    root: Cid,
    bytes: &[u8],
    expected: Context,
) -> Result<T> {
    let checkpoint: Checkpoint<T> = decode_typed(root, bytes)?;
    ensure!(
        checkpoint.version == 1 && checkpoint.context == expected,
        "stale or foreign projection"
    );
    Ok(checkpoint.state)
}

/// Restore from FISL discovery using independent, authorized pins.
/// The transport must enforce the endpoint policy of fisl::retrieve.
pub fn restore<T: serde::de::DeserializeOwned>(
    root: Cid,
    expected: Context,
    body: &[u8],
    format: super::fisl::Format,
    approved: &[url::Url],
    clock: impl Fn() -> time::OffsetDateTime,
    fetch: impl FnMut(&url::Url, usize) -> Result<Option<Vec<u8>>>,
) -> Result<T> {
    ensure!(
        root.codec() == super::Codec::Drisl,
        "expected DRISL checkpoint"
    );
    let bytes = super::fisl::retrieve(root, body, format, approved, clock, fetch)?;
    open(root, &bytes, expected)
}
