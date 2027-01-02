//! URI parsing and explicit-origin HTTPS candidate filtering, no I/O.
use super::{parse_cid, Cid};
use anyhow::{ensure, Result};
use url::Url;
/// A parsed RASL identifier and untrusted candidate hints.
#[derive(Debug)]
pub struct Rasl {
    /// Trusted content identifier only if provided by trusted application context.
    pub cid: Cid,
    /// Untrusted hint origins, not authorization.
    pub hints: Vec<Url>,
}
/// Parse RASL with bounded hints. Invalid hints are ignored.
pub fn parse(s: &str) -> Result<Rasl> {
    ensure!(s.len() <= 8192, "RASL length");
    let u = Url::parse(s)?;
    ensure!(
        u.scheme() == "rasl"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none(),
        "RASL authority"
    );
    let cid = parse_cid(u.host_str().ok_or_else(|| anyhow::anyhow!("missing CID"))?)?;
    let mut hints = Vec::new();
    for (key, value) in u.query_pairs() {
        if key != "hint"
            || hints.len() >= 32
            || value.contains(['/', '\\', '@', '?', '#'])
            || value.chars().any(char::is_whitespace)
        {
            continue;
        }
        if let Ok(hint) = Url::parse(&format!("https://{value}/")) {
            if https(&hint) && !hints.contains(&hint) {
                hints.push(hint);
            }
        }
    }
    Ok(Rasl { cid, hints })
}
/// HTTPS only and no credentials. The caller MUST additionally pin resolution
/// and enforce private-address/redirect protections before network I/O.
pub(crate) fn https(u: &Url) -> bool {
    u.scheme() == "https"
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none()
        && u.fragment().is_none()
}
/// Check candidate against exact operator-approved origins.
pub fn allowed(u: &Url, approved: &[Url]) -> bool {
    https(u)
        && approved
            .iter()
            .any(|a| https(a) && a.origin() == u.origin())
}
/// Build retrieval candidates from admitted hints and configured mirrors.
pub fn candidates(r: &Rasl, approved: &[Url]) -> Vec<Url> {
    let mut out = Vec::new();
    for hint in r
        .hints
        .iter()
        .chain(approved)
        .filter(|u| allowed(u, approved))
        .take(64)
    {
        let mut u = hint.clone();
        u.set_path(&format!("/.well-known/rasl/{}", r.cid));
        u.set_query(None);
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

/// Open a range inventory only when the caller has independently obtained
/// the manifest RASL/CID from authenticated namespace authority (e.g. signed
/// zone state). Candidate hints do not supply that authority. A caller must
/// separately authorize the peer/scope and verify the returned content.
pub fn open_inventory(trusted: Cid, bytes: &[u8]) -> Result<crate::reconcile::Index> {
    use super::{Codec, Multihash};
    ensure!(
        trusted.codec() == Codec::Raw && trusted.multihash_type() == Multihash::Sha2256,
        "inventory manifest must use raw SHA-256 CID"
    );
    super::verify(trusted, bytes)?;
    let digest: [u8; 32] = trusted.as_bytes()[4..].try_into()?;
    crate::reconcile::Index::open(bytes, digest).map_err(|_| anyhow::anyhow!("invalid inventory"))
}
