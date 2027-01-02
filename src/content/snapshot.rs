//! An opt-in projection of a bounded JSON dataset manifest into MASL/DRISL.
//! The manifest hash is supplied by the caller; file links are commitments,
//! not verification of the files (verify bytes when retrieving each link).
use super::{masl, parse_binary, verify, Cid, Codec, Multihash, Value, MAX_BLOCK};
use anyhow::{ensure, Result};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Manifest {
    version: u32,
    files: Vec<File>,
}
#[derive(Deserialize)]
struct File {
    path: String,
    sha256: String,
    size: u64,
}

/// Convert an already known SHA-256 digest into a standard raw DASL CID.
/// This does not hash or authenticate any unseen data.
pub fn raw_sha256_digest(hex: &str) -> Result<Cid> {
    ensure!(
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "SHA-256 encoding"
    );
    let mut binary = [0u8; 36];
    binary[..4].copy_from_slice(&[1, Codec::Raw as u8, 0x12, 32]);
    for (i, bytes) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        binary[i + 4] = u8::from_str_radix(std::str::from_utf8(bytes)?, 16)?;
    }
    parse_binary(&binary)
}

/// Project an independently pinned JSON snapshot (version 1) into a MASL
/// bundle. Exact source bytes are verified before parsing; the root links
/// back to the source manifest so conversion does not replace its identity.
pub fn project_json(expected: Cid, bytes: &[u8]) -> Result<(Cid, Vec<u8>)> {
    ensure!(
        expected.codec() == Codec::Raw
            && expected.multihash_type() == Multihash::Sha2256
            && bytes.len() <= MAX_BLOCK,
        "manifest profile"
    );
    verify(expected, bytes)?;
    let manifest: Manifest = serde_json::from_slice(bytes)?;
    ensure!(
        manifest.version == 1 && manifest.files.len() <= 10_000,
        "manifest profile"
    );
    let mut resources = BTreeMap::new();
    for file in manifest.files {
        ensure!(
            file.path.len() <= 1024
                && file.size <= MAX_BLOCK as u64
                && file.path.split('/').all(|p| {
                    !p.is_empty()
                        && p.len() <= 96
                        && p != "."
                        && p != ".."
                        && p.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                }),
            "file profile"
        );
        let cid = raw_sha256_digest(&file.sha256)?;
        // Preserve the snapshot profile's exact lowercase suffixes.
        let suffix = file.path.rsplit_once('.').map(|(_, ext)| ext);
        let media = if suffix == Some("parquet") {
            "application/vnd.apache.parquet"
        } else if suffix == Some("jsonl") {
            "application/x-ndjson"
        } else {
            "application/octet-stream"
        };
        let value = Value::Map(BTreeMap::from([
            ("src".into(), Value::Cid(cid)),
            ("content-type".into(), Value::Text(media.into())),
            ("size".into(), Value::Integer(file.size.into())),
        ]));
        ensure!(
            resources.insert(format!("/{}", file.path), value).is_none(),
            "duplicate file"
        );
    }
    masl::bundle(
        resources,
        BTreeMap::from([("sourceManifest".into(), Value::Cid(expected))]),
    )
}
