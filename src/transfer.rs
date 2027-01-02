//! Bounded FastCDC transfer plans and authenticated copy/literal deltas.
//! A plan is a transport hint; the independently pinned complete object wins.
pub mod compact;
#[doc(hidden)]
pub mod edges;
mod extent;
use apeiron::crypto::sha256::sha256;
use extent::checked_extent;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum input or output in this in-memory adapter.
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
/// The pinned FastCDC v2020 profile (min/target/max bytes).
pub const PROFILE: (usize, usize, usize) = (16384, 65536, 262144);
const MAX_OPS: usize = MAX_BYTES / 16384 + 1;
/// SHA-256 content identity.
pub type Digest = [u8; 32];

/// One ordered chunk extent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chunk {
    /// Offset in the original object.
    pub offset: usize,
    /// Exact byte length.
    pub length: usize,
    /// SHA-256 of the chunk.
    pub digest: Digest,
}

/// Ordered range plan rooted in the entire object's SHA-256.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Complete object hash.
    pub root: Digest,
    /// Complete object byte length.
    pub size: usize,
    /// Ordered non-overlapping extents.
    pub chunks: Vec<Chunk>,
}

/// Copy from an authenticated base or fetch an authenticated literal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Op {
    /// Copy a byte range in the base.
    Copy(Chunk),
    /// Literal length and hash (target offset is implicit in operation order).
    Literal {
        /// Exact byte length.
        length: usize,
        /// SHA-256 of literal bytes.
        digest: Digest,
    },
}

impl Op {
    fn length(&self) -> usize {
        match self {
            Self::Copy(c) => c.length,
            Self::Literal { length, .. } => *length,
        }
    }
}

/// Single-reference transport delta, not an alternative canonical object ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delta {
    /// Adapter version, currently 1.
    pub version: u8,
    /// Independent base SHA-256.
    pub base: Digest,
    /// Independent target SHA-256.
    pub target: Digest,
    /// Exact reconstructed target size.
    pub size: usize,
    /// Ordered copy/literal operations.
    #[serde(deserialize_with = "bounded_ops")]
    pub ops: Vec<Op>,
}

// Refuse excessive operations during parsing, before building an oversized Vec.
fn bounded_ops<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Op>, D::Error> {
    struct Ops;
    impl<'de> serde::de::Visitor<'de> for Ops {
        type Value = Vec<Op>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("bounded delta operations")
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<Vec<Op>, A::Error> {
            let mut ops = Vec::new();
            while let Some(op) = a.next_element()? {
                if ops.len() == MAX_OPS {
                    return Err(serde::de::Error::custom("operation bound"));
                }
                ops.push(op);
            }
            Ok(ops)
        }
    }
    d.deserialize_seq(Ops)
}

/// Build a bounded plan using the existing pinned upstream FastCDC library.
pub fn plan(data: &[u8]) -> anyhow::Result<Plan> {
    anyhow::ensure!(data.len() <= MAX_BYTES, "input bound");
    let (min, avg, max) = PROFILE;
    let chunks: Vec<_> = if data.is_empty() {
        Vec::new()
    } else {
        fastcdc::v2020::FastCDC::new(data, min, avg, max)
            .map(|c| Chunk {
                offset: c.offset,
                length: c.length,
                digest: sha256(&data[c.offset..c.offset + c.length]),
            })
            .collect()
    };
    let mut at = 0usize;
    for c in &chunks {
        anyhow::ensure!(
            c.offset == at && c.length > 0 && c.length <= max,
            "coverage"
        );
        at = checked_extent(at, c.length, data.len()).ok_or_else(|| anyhow::anyhow!("overflow"))?;
    }
    anyhow::ensure!(at == data.len() && chunks.len() <= MAX_OPS, "coverage");
    Ok(Plan {
        root: sha256(data),
        size: data.len(),
        chunks,
    })
}

/// Build a delta plus unique literal byte slices. No data copied during planning.
pub fn delta<'a>(
    base: &[u8],
    target: &'a [u8],
) -> anyhow::Result<(Delta, BTreeMap<Digest, &'a [u8]>)> {
    let old = plan(base)?;
    let new = plan(target)?;
    let mut known = BTreeMap::new();
    for c in old.chunks {
        known.entry((c.digest, c.length)).or_insert(c);
    }
    let mut ops = Vec::with_capacity(new.chunks.len());
    let mut literals = BTreeMap::new();
    for c in new.chunks {
        if let Some(old) = known.get(&(c.digest, c.length)) {
            ops.push(Op::Copy(old.clone()));
        } else {
            literals
                .entry(c.digest)
                .or_insert(&target[c.offset..c.offset + c.length]);
            ops.push(Op::Literal {
                length: c.length,
                digest: c.digest,
            });
        }
    }
    Ok((
        Delta {
            version: 1,
            base: old.root,
            target: new.root,
            size: new.size,
            ops,
        },
        literals,
    ))
}

fn preflight(
    base: &[u8],
    descriptor: &Delta,
    base_pin: Digest,
    target_pin: Digest,
    budget: usize,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        descriptor.version == 1 && descriptor.base == base_pin && descriptor.target == target_pin,
        "pins/version"
    );
    anyhow::ensure!(
        base.len() <= MAX_BYTES && sha256(base) == base_pin,
        "base identity"
    );
    anyhow::ensure!(
        descriptor.size <= budget.min(MAX_BYTES) && descriptor.ops.len() <= MAX_OPS,
        "output bound"
    );
    let mut total = 0usize;
    for op in &descriptor.ops {
        let len = op.length();
        anyhow::ensure!(len > 0 && len <= PROFILE.2, "chunk length");
        total = checked_extent(total, len, descriptor.size)
            .ok_or_else(|| anyhow::anyhow!("output extent"))?;
        if let Op::Copy(c) = op {
            anyhow::ensure!(
                checked_extent(c.offset, c.length, base.len()).is_some(),
                "copy extent"
            );
        }
    }
    anyhow::ensure!(total == descriptor.size, "output extent");
    Ok(())
}

/// Check every reconstructed span against the original target without
/// allocating a third object in the pack process.
pub fn verify_pack(
    base: &[u8],
    target: &[u8],
    descriptor: &Delta,
    literals: &BTreeMap<Digest, &[u8]>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        target.len() <= MAX_BYTES && target.len() == descriptor.size,
        "target length"
    );
    preflight(
        base,
        descriptor,
        descriptor.base,
        sha256(target),
        target.len(),
    )?;
    let mut at = 0;
    for op in &descriptor.ops {
        let (digest, bytes) = match op {
            Op::Copy(c) => (c.digest, &base[c.offset..c.offset + c.length]),
            Op::Literal { digest, .. } => (
                *digest,
                *literals
                    .get(digest)
                    .ok_or_else(|| anyhow::anyhow!("missing literal"))?,
            ),
        };
        let end = at + op.length();
        anyhow::ensure!(
            bytes == &target[at..end] && sha256(bytes) == digest,
            "delta verification"
        );
        at = end;
    }
    Ok(())
}

/// Apply only an externally authorized base/target pair. Verify all extents
/// before the first literal fetch, then verify every chunk and final target.
/// The caller must bound the transport response before allocation. No output
/// is returned on failure; publication remains the caller's atomic operation.
pub fn apply(
    base: &[u8],
    descriptor: &Delta,
    base_pin: Digest,
    target_pin: Digest,
    budget: usize,
    mut fetch: impl FnMut(Digest, usize) -> anyhow::Result<Vec<u8>>,
) -> anyhow::Result<Vec<u8>> {
    preflight(base, descriptor, base_pin, target_pin, budget)?;
    let mut result = Vec::with_capacity(descriptor.size);
    // Cache already verified literal locations in result, not a second copy of payloads.
    let mut cached: BTreeMap<Digest, (usize, usize)> = BTreeMap::new();
    for op in &descriptor.ops {
        match op {
            Op::Copy(c) => {
                let bytes = &base[c.offset..c.offset + c.length];
                anyhow::ensure!(sha256(bytes) == c.digest, "copy identity");
                result.extend_from_slice(bytes);
            }
            Op::Literal { length, digest } => {
                if let Some(&(offset, known)) = cached.get(digest) {
                    anyhow::ensure!(known == *length, "literal extent");
                    result.extend_from_within(offset..offset + known);
                } else {
                    let bytes = fetch(*digest, *length)?;
                    anyhow::ensure!(
                        bytes.len() == *length && sha256(&bytes) == *digest,
                        "literal identity"
                    );
                    cached.insert(*digest, (result.len(), *length));
                    result.extend_from_slice(&bytes);
                }
            }
        }
    }
    anyhow::ensure!(sha256(&result) == target_pin, "target identity");
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn exact_roundtrip(base in proptest::collection::vec(any::<u8>(), 0..20000),
                           target in proptest::collection::vec(any::<u8>(), 0..20000)) {
            let (d, literals) = delta(&base, &target).unwrap();
            let restored = apply(&base, &d, sha256(&base), sha256(&target), target.len(),
                |id, _| Ok(literals[&id].to_vec())).unwrap();
            prop_assert_eq!(restored, target);
        }
    }

    #[test]
    fn insertion_and_rejection_before_fetch() {
        let base: Vec<_> = (0u64..32768)
            .flat_map(|n| sha256(&n.to_le_bytes()))
            .collect();
        let mut target = base.clone();
        target.splice(100000..100000, b"inserted".iter().copied());
        let (mut d, literals) = delta(&base, &target).unwrap();
        assert!(d.ops.iter().any(|op| matches!(op, Op::Copy(_))));
        assert_eq!(
            apply(
                &base,
                &d,
                sha256(&base),
                sha256(&target),
                target.len(),
                |id, _| Ok(literals[&id].to_vec())
            )
            .unwrap(),
            target
        );
        assert!(apply(
            &base,
            &d,
            sha256(&base),
            sha256(&target),
            target.len() - 1,
            |_, _| panic!("preflight must precede fetch")
        )
        .is_err());
        d.ops.push(Op::Copy(Chunk {
            offset: usize::MAX,
            length: 1,
            digest: [0; 32],
        }));
        assert!(apply(
            &base,
            &d,
            sha256(&base),
            sha256(&target),
            target.len(),
            |_, _| panic!("preflight must precede fetch")
        )
        .is_err());
    }

    #[test]
    fn late_copy_overflow_precedes_literal_io() {
        let (mut d, _) = delta(b"x", b"yz").unwrap();
        d.ops.push(Op::Copy(Chunk {
            offset: usize::MAX,
            length: 1,
            digest: sha256(b"x"),
        }));
        d.size += 1;
        assert!(apply(b"x", &d, d.base, d.target, 3, |_, _| panic!("fetch"))
            .unwrap_err()
            .to_string()
            .contains("copy extent"));
    }

    #[test]
    fn repeated_literal_is_fetched_once_and_verified() {
        let target = vec![0; PROFILE.2 * 4];
        let (d, lit) = delta(&[], &target).unwrap();
        assert!(lit.len() < d.ops.len());
        verify_pack(&[], &target, &d, &lit).unwrap();
        assert!(verify_pack(&[], &target, &d, &BTreeMap::new()).is_err());
        let mut calls = 0;
        let out = apply(&[], &d, d.base, d.target, target.len(), |id, _| {
            calls += 1;
            Ok(lit[&id].to_vec())
        })
        .unwrap();
        assert_eq!(out, target);
        assert_eq!(calls, lit.len());
        assert!(apply(
            &[],
            &d,
            d.base,
            d.target,
            target.len(),
            |_, _| anyhow::bail!("transport failure")
        )
        .is_err());
    }

    #[test]
    fn oversized_sequence_rejected_during_decode() {
        let (mut d, _) = delta(b"a", b"a").unwrap();
        d.ops.resize(MAX_OPS + 1, d.ops[0].clone());
        let data = serde_json::to_vec(&d).unwrap();
        assert!(serde_json::from_slice::<Delta>(&data)
            .unwrap_err()
            .to_string()
            .contains("operation bound"));
    }
}
