//! Cross-implementation vectors for `wirefold::contentid` (Orca item 425).
//!
//! Each row hashes the same bytes through the implementations the migration replaces and through
//! the new primitive, and records all of the values. The mapping is FNV-1a 64 -> `ContentId`
//! (128), and SHA-256 -> `ContentId` is the prefix, so corpusforge's existing 128-bit SHA value is
//! preserved rather than re-hashed.

#[path = "../proofs/runner/src/sha256.rs"]
mod sha256;

use wirefold::contentid::ContentId;

/// FNV-1a, 64-bit: the hash superdocuments uses today, and glossa's first step before its
/// `PHI64` fold. arxiv chunks have no content hash, so their row is only the input bytes.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// Recorded rows: input bytes, FNV-1a 64, full SHA-256 hex, `ContentId` hex.
///
/// The last two columns are related by construction: `ContentId` is the first 32 hex digits of
/// SHA-256. The FNV column is the legacy value for the same bytes, recorded so the width and
/// algorithm change is visible rather than implied.
const MAPPING: &[(&[u8], u64, &str, &str)] = &[
    (
        b"",
        0xcbf2_9ce4_8422_2325,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "e3b0c44298fc1c149afbf4c8996fb924",
    ),
    (
        b"abc",
        0xe71f_a219_0541_574b,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "ba7816bf8f01cfea414140de5dae2223",
    ),
    (
        b"hello world",
        0x779a_65e7_023c_d2e7,
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9",
        "b94d27b9934d3e08a52e52d7da7dabfa",
    ),
    (
        b"superdocuments",
        0xf11d_3c8e_2e65_ead2,
        "7cd3ad0735fda3826a25ffe9251d0c15c917912720db88216f1abbacad1cb39b",
        "7cd3ad0735fda3826a25ffe9251d0c15",
    ),
    (
        b"arxiv chunk 0001",
        0xa117_bdff_b676_6223,
        "72f2c867f034a61b9851e66aa2c59bc1eefee2212b5f0620751eaad687f7473a",
        "72f2c867f034a61b9851e66aa2c59bc1",
    ),
    (
        b"glossa",
        0x0179_9d57_feb6_8768,
        "a19f5afd22174fa5e381b583c622bdbb98091676a20b9983e3e47b4d64f27378",
        "a19f5afd22174fa5e381b583c622bdbb",
    ),
];

#[test]
fn recorded_mapping_matches_fnv_sha_and_contentid() {
    for &(bytes, fnv, sha, id) in MAPPING {
        assert_eq!(fnv1a(bytes), fnv, "FNV-1a changed for {bytes:?}");
        assert_eq!(
            sha256::sha256_hex(bytes),
            sha,
            "SHA-256 changed for {bytes:?}"
        );
        assert_eq!(
            ContentId::of(bytes).to_string(),
            id,
            "ContentId changed for {bytes:?}"
        );
        // corpusforge's 128-bit SHA consumer keeps its value: it is the prefix.
        assert_eq!(ContentId::from_hex(&sha[..32]), Some(ContentId::of(bytes)));
    }
}

#[test]
fn prefix_matches_existing_sha_around_block_boundaries() {
    for len in [0usize, 1, 55, 56, 57, 63, 64, 65, 119, 120, 127, 128, 129] {
        let data: Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
        let full = sha256::sha256_hex(&data);
        assert_eq!(ContentId::of(&data).to_string(), full[..32], "len {len}");
    }
}

#[test]
fn recorded_ids_parse_back_through_from_str() {
    for &(bytes, _, _, id) in MAPPING {
        let parsed: ContentId = id.parse().expect("recorded id is canonical hex");
        assert_eq!(
            parsed,
            ContentId::of(bytes),
            "FromStr changed for {bytes:?}"
        );
        assert_eq!(parsed.to_string(), id);
    }
}
