//! Bounded fixed-page Bao transport profile. The proof wire format is upstream
//! Bao; the page naming convention is application-level, not an IETF standard.
use super::{parse_binary, Cid, Codec, Multihash};
use anyhow::{ensure, Result};
use std::io::{Cursor, Read};

/// Page size (64 KiB), aligned to Bao's 1024-byte chunks.
pub const PAGE: u64 = 65_536;
/// Maximum encoded page proof accepted from any transport.
pub const MAX_PROOF: usize = 131_072;
/// Bound arbitrary authenticated spans independently of the object length.
pub const MAX_SPAN: u64 = 16 * PAGE;
/// Includes Bao tree paths, chunk-boundary bytes and the length prefix.
pub const MAX_SPAN_PROOF: usize = MAX_SPAN as usize * 2 + 8192;

/// A publisher holding an outboard for the immutable input.
pub struct Publisher<'a> {
    data: &'a [u8],
    outboard: Vec<u8>,
    cid: Cid,
}
impl<'a> Publisher<'a> {
    /// Build a Bao outboard and the original raw BDASL CID.
    pub fn new(data: &'a [u8]) -> Self {
        let (outboard, hash) = bao::encode::outboard(data);
        let mut raw = [0u8; 36];
        raw[..4].copy_from_slice(&[1, 0x55, 0x1e, 32]);
        raw[4..].copy_from_slice(hash.as_bytes());
        let cid = parse_binary(&raw).expect("fixed raw BDASL prefix");
        Self {
            data,
            outboard,
            cid,
        }
    }
    /// Identifier of the complete object.
    pub fn cid(&self) -> Cid {
        self.cid
    }
    /// One upstream Bao slice proof for an arbitrary contiguous span (e.g.
    /// a Parquet footer or a row-group byte interval). Unlike page transport,
    /// this does not repeat path material or fetch full aligned pages.
    pub fn encode_span(&self, start: u64, len: u64) -> Result<Vec<u8>> {
        span_bounds(self.data.len() as u64, start, len)?;
        let reader = bao::encode::SliceExtractor::new_outboard(
            Cursor::new(self.data),
            Cursor::new(&self.outboard),
            start,
            len,
        );
        let mut proof = Vec::new();
        reader
            .take(MAX_SPAN_PROOF as u64 + 1)
            .read_to_end(&mut proof)?;
        ensure!(proof.len() <= MAX_SPAN_PROOF, "proof bound");
        Ok(proof)
    }

    /// Generate one page proof, with a shorter last page.
    pub fn encode_page(&self, offset: u64) -> Result<Vec<u8>> {
        let n = page_len(self.data.len() as u64, offset)?;
        let mut reader = bao::encode::SliceExtractor::new_outboard(
            Cursor::new(self.data),
            Cursor::new(&self.outboard),
            offset,
            n,
        );
        let mut proof = Vec::new();
        reader
            .by_ref()
            .take(MAX_PROOF as u64 + 1)
            .read_to_end(&mut proof)?;
        ensure!(proof.len() <= MAX_PROOF, "proof bound");
        Ok(proof)
    }
}
fn span_bounds(total: u64, start: u64, len: u64) -> Result<()> {
    ensure!(
        len > 0 && len <= MAX_SPAN && start.checked_add(len).is_some_and(|end| end <= total),
        "range bounds"
    );
    Ok(())
}

/// Verify exact bytes against an independently trusted raw BDASL CID and
/// length. Reject trailing or truncated proof data; return no partial bytes.
pub fn verify_span(cid: Cid, total: u64, start: u64, len: u64, proof: &[u8]) -> Result<Vec<u8>> {
    span_bounds(total, start, len)?;
    ensure!(
        cid.codec() == Codec::Raw
            && cid.multihash_type() == Multihash::Blake3
            && cid.as_bytes().len() == 36,
        "raw BDASL CID required"
    );
    ensure!((8..=MAX_SPAN_PROOF).contains(&proof.len()), "proof bound");
    ensure!(
        u64::from_le_bytes(proof[..8].try_into()?) == total,
        "length mismatch"
    );
    let root = blake3::Hash::from_bytes(cid.hash().try_into()?);
    let mut decoder = bao::decode::SliceDecoder::new(Cursor::new(proof), &root, start, len);
    let mut bytes = Vec::with_capacity(len as usize);
    decoder.read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == len && decoder.into_inner().position() == proof.len() as u64,
        "truncated or trailing proof"
    );
    Ok(bytes)
}

fn page_len(total: u64, offset: u64) -> Result<u64> {
    ensure!(
        offset.is_multiple_of(PAGE) && offset < total,
        "invalid page offset"
    );
    Ok((total - offset).min(PAGE))
}
/// Verify a page against the independently trusted CID and expected total
/// length. Return bytes only after the whole page is verified. No trust in
/// server-supplied proof headers, offsets, or content bytes.
pub fn verify_page(cid: Cid, total: u64, offset: u64, proof: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        cid.codec() == Codec::Raw
            && cid.multihash_type() == Multihash::Blake3
            && cid.as_bytes().len() == 36,
        "raw BDASL CID required"
    );
    let len = page_len(total, offset)?;
    ensure!((8..=MAX_PROOF).contains(&proof.len()), "proof bound");
    ensure!(
        u64::from_le_bytes(proof[..8].try_into()?) == total,
        "length mismatch"
    );
    let root = blake3::Hash::from_bytes(cid.hash().try_into()?);
    let mut decoder = bao::decode::SliceDecoder::new(Cursor::new(proof), &root, offset, len);
    let mut bytes = Vec::with_capacity(len as usize);
    decoder.read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == len && decoder.into_inner().position() == proof.len() as u64,
        "truncated or trailing proof"
    );
    Ok(bytes)
}

/// Verify and assemble an arbitrary contiguous byte range with consecutive
/// page proofs, then trim the boundary pages. Limits each call to 16 pages.
pub fn verify_range(
    cid: Cid,
    total: u64,
    start: u64,
    len: u64,
    proofs: &[&[u8]],
) -> Result<Vec<u8>> {
    let end = start
        .checked_add(len)
        .ok_or_else(|| anyhow::anyhow!("range overflow"))?;
    ensure!(len > 0 && end <= total, "range bounds");
    let first = start / PAGE;
    let last = (end - 1) / PAGE;
    let count = last - first + 1;
    ensure!(count <= 16 && proofs.len() as u64 == count, "proof count");
    let mut result = Vec::with_capacity(len as usize);
    for (index, proof) in proofs.iter().enumerate() {
        let offset = (first + index as u64) * PAGE;
        let page = verify_page(cid, total, offset, proof)?;
        let from = start.saturating_sub(offset) as usize;
        let to = (end - offset).min(page.len() as u64) as usize;
        result.extend_from_slice(&page[from..to]);
    }
    ensure!(result.len() as u64 == len, "range length");
    Ok(result)
}
