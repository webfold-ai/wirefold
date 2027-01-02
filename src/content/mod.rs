//! Bounded interoperability primitives. No network, storage, credential or
//! authorization policy is embedded in Wirefold.
pub use ::dasl::cid::{Cid, Codec, Multihash};
pub use ::dasl::drisl::Value;
use anyhow::{ensure, Result};
use sha2::Digest;
use std::io::Read;
/// CAR distribution target (decimal 4 MB).
pub const MAX_BLOCK: usize = 4_000_000;
/// Bao authenticated range proofs for BDASL raw objects.
#[cfg(feature = "bao-ranges")]
pub mod bao_pages;
/// CAR archive representation and integrity checks.
pub mod car;
/// Dynamic discovery response and lookup URL handling.
pub mod fisl;
/// Metadata document processing.
pub mod masl;
/// RASL URI and vetted HTTPS candidate construction.
pub mod rasl;
/// Verified JSON dataset snapshot manifest to MASL projection.
pub mod snapshot;
/// Strict canonical CID string. Rejects shortened or sentinel hashes before
/// calling the pinned upstream parser.
pub fn parse_cid(s: &str) -> Result<Cid> {
    ensure!(
        s.len() == 59
            && s.starts_with('b')
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b)),
        "CID encoding"
    );
    let cid: Cid = s.parse()?;
    ensure!(
        cid.as_bytes().len() == 36 && cid.to_string() == s,
        "CID profile"
    );
    Ok(cid)
}
/// Strict binary CID; both SHA-256 and BLAKE3.
pub fn parse_binary(bytes: &[u8]) -> Result<Cid> {
    ensure!(bytes.len() == 36 && bytes[3] == 32, "CID length");
    Ok(Cid::from_bytes_raw(bytes)?)
}
/// Compute a DASL CID for raw data.
pub fn dasl(bytes: &[u8]) -> Cid {
    Cid::digest_sha2(Codec::Raw, bytes)
}
/// Compute a BDASL CID for raw data.
pub fn bdasl(bytes: &[u8]) -> Cid {
    Cid::digest_blake3(Codec::Raw, bytes)
}
/// Verify complete raw/structured bytes against a previously trusted CID.
pub fn verify(cid: Cid, bytes: &[u8]) -> Result<()> {
    ensure!(cid.as_bytes().len() == 36, "CID length");
    let found = match cid.multihash_type() {
        Multihash::Sha2256 => Cid::digest_sha2(cid.codec(), bytes),
        Multihash::Blake3 => Cid::digest_blake3(cid.codec(), bytes),
        _ => anyhow::bail!("unknown hash"),
    };
    ensure!(found == cid, "CID mismatch");
    if cid.codec() == Codec::Drisl {
        decode_drisl(bytes)?;
    }
    Ok(())
}
/// Whole-object verification with bounded memory and explicit length ceiling.
/// No bytes are certified until EOF; this is NOT Bao range verification.
pub fn verify_raw_reader(cid: Cid, mut reader: impl Read, max_bytes: u64) -> Result<u64> {
    ensure!(
        cid.codec() == Codec::Raw && cid.as_bytes().len() == 36,
        "raw CID required"
    );
    let mut sha = sha2::Sha256::new();
    let mut blake = blake3::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total
            .checked_add(n as u64)
            .ok_or_else(|| anyhow::anyhow!("length overflow"))?;
        ensure!(total <= max_bytes, "object exceeds byte budget");
        match cid.multihash_type() {
            Multihash::Sha2256 => sha.update(&buf[..n]),
            Multihash::Blake3 => {
                blake.update(&buf[..n]);
            }
            _ => anyhow::bail!("unknown hash"),
        }
    }
    let hash = match cid.multihash_type() {
        Multihash::Sha2256 => <[u8; 32]>::from(sha.finalize()),
        Multihash::Blake3 => *blake.finalize().as_bytes(),
        _ => anyhow::bail!("unknown hash"),
    };
    ensure!(cid.hash() == hash, "CID mismatch");
    Ok(total)
}
/// Encode deterministic DRISL with the pinned upstream implementation.
pub fn encode_drisl<T: serde::Serialize + ?Sized>(value: &T) -> Result<(Cid, Vec<u8>)> {
    let bytes = ::dasl::drisl::to_vec(value)?;
    decode_drisl(&bytes)?;
    Ok((Cid::digest_sha2(Codec::Drisl, &bytes), bytes))
}
/// Decode an authenticated, bounded canonical DRISL document into an existing
/// serde type; native tag-42 links remain CIDs rather than JSON strings.
pub fn decode_typed<T: serde::de::DeserializeOwned>(root: Cid, bytes: &[u8]) -> Result<T> {
    ensure!(root.codec() == Codec::Drisl, "DRISL codec required");
    verify(root, bytes)?;
    Ok(::dasl::drisl::from_slice(bytes)?)
}
/// Decode only bounded canonical DRISL. Structural preflight prevents oversized
/// containers, deep nesting and short tag-42 CID payloads reaching upstream.
pub fn decode_drisl(bytes: &[u8]) -> Result<Value> {
    ensure!(bytes.len() <= MAX_BLOCK, "DRISL size");
    let mut input = bytes;
    scan(&mut input, 0)?;
    ensure!(input.is_empty(), "trailing bytes");
    let value: Value = ::dasl::drisl::from_slice(bytes)?;
    ensure!(
        ::dasl::drisl::to_vec(&value)? == bytes,
        "noncanonical DRISL"
    );
    Ok(value)
}
fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    ensure!(n <= input.len(), "truncated CBOR");
    let (head, tail) = input.split_at(n);
    *input = tail;
    Ok(head)
}
fn arg(input: &mut &[u8], a: u8) -> Result<u64> {
    match a {
        0..=23 => Ok(u64::from(a)),
        24..=27 => {
            let n = 1usize << (a - 24);
            Ok(take(input, n)?
                .iter()
                .fold(0u64, |v, b| (v << 8) | u64::from(*b)))
        }
        _ => anyhow::bail!("indefinite or reserved CBOR"),
    }
}
fn scan(input: &mut &[u8], depth: usize) -> Result<()> {
    ensure!(depth < 64, "DRISL nesting");
    let b = take(input, 1)?[0];
    let major = b >> 5;
    let a = b & 31;
    let n = arg(input, a)?;
    match major {
        0 | 1 | 7 => {}
        2 | 3 => {
            take(input, usize::try_from(n)?)?;
        }
        4 | 5 => {
            let count = n
                .checked_mul(if major == 5 { 2 } else { 1 })
                .ok_or_else(|| anyhow::anyhow!("container overflow"))?;
            ensure!(
                count <= input.len() as u64 && count <= 100_000,
                "container bound"
            );
            for _ in 0..count {
                scan(input, depth + 1)?;
            }
        }
        6 => {
            ensure!(n == 42, "unsupported tag");
            let b = take(input, 1)?[0];
            ensure!(b >> 5 == 2, "CID must be bytes");
            let len = arg(input, b & 31)?;
            ensure!(len == 37, "CID tag length");
            let cid = take(input, 37)?;
            ensure!(cid[0] == 0, "CID prefix");
            parse_binary(&cid[1..])?;
        }
        _ => unreachable!(),
    }
    Ok(())
}

/// Canonical derived state with source and transform identities.
pub mod projection;
