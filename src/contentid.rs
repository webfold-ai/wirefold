//! One content-addressing primitive for the webfold stack: a 128-bit [`ContentId`].
//!
//! ## The choice: SHA-256, truncated to 128 bits
//!
//! [`ContentId::of`] hashes with SHA-256 (FIPS 180-4, [`apeiron::crypto::sha256`]) and keeps the
//! **first 16 bytes** of the digest. SHA-256 rather than BLAKE3 because apeiron already ships it:
//! wirefold depends on apeiron and nothing else (see `docs/DESIGN.md`), and BLAKE3 would be a new
//! dependency for a content address that is not on a hot path. 128 bits rather than the full 256
//! because a content address is compared for equality, not used as a signature: 128 bits is the
//! width corpusforge already uses, it keeps the id two words on a 64-bit target, and its
//! collision bound (birthday: `n^2 / 2^129`, about 1.5e-21 at 1e9 ids and 1.5e-15 at 1e12) is
//! irrelevant at content scale. That bound is **stated, not measured**. Truncation is the
//! **prefix**, never a fold, so an existing 128-bit SHA-256 prefix round-trips through
//! [`ContentId::from_bytes`] unchanged.
//!
//! ## Stable encoding (v1, frozen)
//!
//! - **bytes**: exactly [`WIDTH`] = 16 bytes, `digest[0..16]` in digest order (byte 0 first).
//! - **hex**: exactly [`HEX_LEN`] = 32 lower-case ASCII characters, two per byte, byte 0 first.
//!
//! Both are frozen: a future hash change gets a new type or a version byte, not a new meaning for
//! these bytes. [`ContentId::from_hex`] reads either case and writes lower case only.
//!
//! The module is core-only (no allocation); it does not require wirefold's `std`.
//!
//! ## Migration row (Orca item 425)
//!
//! The owner's table, one line per consumer, each naming the call that replaces the hash it uses
//! today, with what that consumer actually stores. The consumer PRs follow; this crate does not
//! re-pin another repository.
//!
//! - **superdocuments** (FNV-1a, 64-bit, in memory only: `Block.sig` for template-cone detection,
//!   never persisted) -> `ContentId::of(bytes)`; there is no stored value to migrate.
//! - **arxiv chunks** (no content hash: chunk ids are caller-supplied index strings such as
//!   `chunk-1` / `c1-1` in SQLite) -> `ContentId::of(bytes)` if a content address is wanted;
//!   nothing to replace.
//! - **corpusforge** (SHA, 128-bit) -> `ContentId::of(bytes)`; an existing SHA-256 prefix is `ContentId::from_bytes(prefix)`
//! - **glossa** (64-bit: FNV-1a then a `PHI64` Fibonacci fold, stored as the lockfile map key and
//!   in `coord` / `source_hash` / `translated_hash`) -> `ContentId::of(bytes)`; the width grows
//!   64 -> 128, so do not zero-extend the old value, and every lockfile key changes: regenerate /
//!   re-index the lockfile instead of converting its entries.
//! - **webfold** (hand-rolled base64 twice + SHA-1) -> `ContentId::of(bytes)` for the content
//!   hash; base64 is an encoding, not a hash, and stays one.
//!
//! telos receipts are NOT migrated: they keep keccak256 (`"0x"` + 64 hex), because the receipt
//! schema pins `^0x[0-9a-f]{64}$` and the Merkle root of a cycle's receipts is anchored on Arc.
//! This crate has no keccak entry point to route them through, so they stay untouched.
//!
//! The recorded cross-implementation vectors (the same input through FNV-1a, SHA-256 and
//! [`ContentId::of`]) live in `tests/contentid.rs`.

#![forbid(unsafe_code)]

use core::fmt;

/// The number of bytes in a [`ContentId`].
pub const WIDTH: usize = 16;

/// The number of ASCII hex characters in the canonical encoding of a [`ContentId`].
pub const HEX_LEN: usize = WIDTH * 2;

// `from_u128` indexes a `u128`'s big-endian bytes by `WIDTH`, so a wider id would panic there.
const _: () = assert!(
    WIDTH <= 16,
    "from_u128 needs WIDTH <= 16 (the width of a u128)"
);

const HEX_DIGITS: [u8; 16] = *b"0123456789abcdef";

/// A 128-bit content address: the first [`WIDTH`] bytes of a SHA-256 digest.
///
/// The bytes and their hex encoding are the stable v1 encoding (see the module docs). Equality,
/// ordering and hashing are over those bytes.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentId([u8; WIDTH]);

impl ContentId {
    /// The all-zero id. It is not the hash of anything; use it only as a sentinel.
    pub const NIL: Self = Self([0; WIDTH]);

    /// Hashes `input` with SHA-256 and keeps the first [`WIDTH`] bytes.
    #[must_use]
    pub fn of(input: impl AsRef<[u8]>) -> Self {
        let digest = apeiron::crypto::sha256::sha256(input.as_ref());
        let mut bytes = [0u8; WIDTH];
        bytes.copy_from_slice(&digest[..WIDTH]);
        Self(bytes)
    }

    /// Wraps an already-computed 128-bit digest, in encoding order.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; WIDTH]) -> Self {
        Self(bytes)
    }

    /// Reads exactly [`WIDTH`] bytes; any other length is `None`.
    #[must_use]
    pub fn from_slice(bytes: &[u8]) -> Option<Self> {
        let bytes: [u8; WIDTH] = bytes.try_into().ok()?;
        Some(Self(bytes))
    }

    /// Parses the canonical hex encoding. Accepts ASCII upper or lower case and requires exactly
    /// [`HEX_LEN`] digits.
    #[must_use]
    pub fn from_hex(hex: &str) -> Option<Self> {
        let digits = hex.as_bytes();
        if digits.len() != HEX_LEN {
            return None;
        }
        let mut bytes = [0u8; WIDTH];
        let mut i = 0;
        while i < WIDTH {
            let hi = hex_value(digits[2 * i])?;
            let lo = hex_value(digits[2 * i + 1])?;
            bytes[i] = (hi << 4) | lo;
            i += 1;
        }
        Some(Self(bytes))
    }

    /// The bytes of the id, in encoding order (byte 0 first).
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; WIDTH] {
        &self.0
    }

    /// The bytes of the id, by value.
    #[must_use]
    pub const fn into_bytes(self) -> [u8; WIDTH] {
        self.0
    }

    /// The canonical hex encoding: lower case, fixed size, no allocation.
    #[must_use]
    pub const fn to_hex(self) -> [u8; HEX_LEN] {
        let mut out = [0u8; HEX_LEN];
        let mut i = 0;
        while i < WIDTH {
            out[2 * i] = HEX_DIGITS[(self.0[i] >> 4) as usize];
            out[2 * i + 1] = HEX_DIGITS[(self.0[i] & 0x0f) as usize];
            i += 1;
        }
        out
    }

    /// The id as a big-endian `u128` (byte 0 is the most significant).
    #[must_use]
    pub const fn to_u128(self) -> u128 {
        let mut value = 0u128;
        let mut i = 0;
        while i < WIDTH {
            value = (value << 8) | self.0[i] as u128;
            i += 1;
        }
        value
    }

    /// The big-endian `u128` as an id. This is a representation change, not a hash: it does not
    /// turn a legacy 64-bit hash into a content address.
    #[must_use]
    pub const fn from_u128(value: u128) -> Self {
        let big = value.to_be_bytes();
        let mut bytes = [0u8; WIDTH];
        let mut i = 0;
        while i < WIDTH {
            bytes[i] = big[big.len() - WIDTH + i];
            i += 1;
        }
        Self(bytes)
    }

    /// `true` exactly for [`ContentId::NIL`].
    #[must_use]
    pub const fn is_nil(&self) -> bool {
        let mut i = 0;
        while i < WIDTH {
            if self.0[i] != 0 {
                return false;
            }
            i += 1;
        }
        true
    }
}

/// The value of one ASCII hex digit, either case.
const fn hex_value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        b'A'..=b'F' => Some(digit - b'A' + 10),
        _ => None,
    }
}

impl From<[u8; WIDTH]> for ContentId {
    fn from(bytes: [u8; WIDTH]) -> Self {
        Self(bytes)
    }
}

impl From<ContentId> for [u8; WIDTH] {
    fn from(id: ContentId) -> Self {
        id.0
    }
}

impl AsRef<[u8]> for ContentId {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Display for ContentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hex = self.to_hex();
        let text = core::str::from_utf8(&hex).map_err(|_| fmt::Error)?;
        f.write_str(text)
    }
}

/// The error from parsing a [`ContentId`]: the input was not exactly [`HEX_LEN`] hex digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseContentIdError;

impl fmt::Display for ParseContentIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "expected {HEX_LEN} hex digits")
    }
}

impl core::error::Error for ParseContentIdError {}

impl core::str::FromStr for ContentId {
    type Err = ParseContentIdError;

    /// Parses the canonical hex encoding, the inverse of [`fmt::Display`].
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_hex(s).ok_or(ParseContentIdError)
    }
}

impl fmt::Debug for ContentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ContentId(")?;
        fmt::Display::fmt(self, f)?;
        f.write_str(")")
    }
}

#[cfg(test)]
mod tests {
    use super::{ContentId, HEX_LEN, WIDTH};

    // Known-answer vectors: the first 16 bytes of FIPS 180-4 SHA-256.
    const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb924";
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223";

    #[test]
    fn known_vectors() {
        assert_eq!(ContentId::of(b"").to_string(), EMPTY);
        assert_eq!(ContentId::of(b"abc").to_string(), ABC);
    }

    #[test]
    fn round_trip_bytes_hex() {
        for input in [b"".as_slice(), b"a", b"abc", b"wirefold", b"item 425"] {
            let id = ContentId::of(input);
            let hex = id.to_hex();
            let text = core::str::from_utf8(&hex).unwrap();
            assert_eq!(text.len(), HEX_LEN);
            assert_eq!(ContentId::from_hex(text), Some(id));
            assert_eq!(id.to_string(), text);
            assert_eq!(ContentId::from_slice(id.as_bytes()), Some(id));
            assert_eq!(id.into_bytes(), *id.as_bytes());
        }
    }

    #[test]
    fn hex_rejects_wrong_lengths_and_digits() {
        assert_eq!(ContentId::from_hex(""), None);
        assert_eq!(ContentId::from_hex(&"0".repeat(HEX_LEN - 1)), None);
        assert_eq!(ContentId::from_hex(&"0".repeat(HEX_LEN + 1)), None);
        assert_eq!(ContentId::from_hex(&"g".repeat(HEX_LEN)), None);
        assert_eq!(ContentId::from_slice(&[0u8; WIDTH - 1]), None);
        assert_eq!(ContentId::from_slice(&[0u8; WIDTH + 1]), None);
    }

    #[test]
    fn hex_reads_either_case_and_writes_lower_case() {
        let id = ContentId::of(b"abc");
        assert_eq!(
            ContentId::from_hex(&id.to_string().to_uppercase()),
            Some(id)
        );
        assert_eq!(id.to_string(), ABC);
    }

    #[test]
    fn encoding_is_byte_zero_first() {
        let id = ContentId::from_bytes([
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54,
            0x32, 0x10,
        ]);
        assert_eq!(id.to_string(), "0123456789abcdeffedcba9876543210");
        assert_eq!(id.to_u128(), 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210);
        assert_eq!(ContentId::from_u128(id.to_u128()), id);
        assert_eq!(id.to_hex().as_slice(), id.to_string().as_bytes());
    }

    #[test]
    fn nil_is_all_zero() {
        assert_eq!(ContentId::default(), ContentId::NIL);
        assert!(ContentId::NIL.is_nil());
        assert!(!ContentId::of(b"").is_nil());
    }

    #[test]
    fn from_str_is_the_inverse_of_display() {
        for input in [b"".as_slice(), b"abc", b"wirefold"] {
            let id = ContentId::of(input);
            assert_eq!(id.to_string().parse::<ContentId>(), Ok(id));
            assert_eq!(id.to_string().to_uppercase().parse::<ContentId>(), Ok(id));
        }
    }

    #[test]
    fn from_str_rejects_wrong_lengths_and_digits() {
        assert!("".parse::<ContentId>().is_err());
        assert!("0".repeat(HEX_LEN - 1).parse::<ContentId>().is_err());
        assert!("0".repeat(HEX_LEN + 1).parse::<ContentId>().is_err());
        assert!("g".repeat(HEX_LEN).parse::<ContentId>().is_err());
        let err = "g".repeat(HEX_LEN).parse::<ContentId>().unwrap_err();
        assert_eq!(err.to_string(), "expected 32 hex digits");
    }

    #[test]
    fn u128_round_trip_at_the_width_boundary() {
        // The compile-time guard is the real check; this pins the value at WIDTH = 16.
        assert_eq!(ContentId::from_u128(u128::MAX).to_u128(), u128::MAX);
        assert_eq!(ContentId::from_u128(1).to_hex()[HEX_LEN - 1], b'1');
    }
}
