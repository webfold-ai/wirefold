//! CARv1 strict profile (bounded, unique blocks, declared roots present).
use super::{decode_drisl, parse_binary, verify, Cid, MAX_BLOCK};
use anyhow::{ensure, Result};
use iroh_car::{CarHeader, CarReader, CarWriter};
use std::{collections::HashSet, io::Cursor};
/// An independently verified block.
#[derive(Debug, Clone)]
pub struct Block {
    /// Content identifier.
    pub cid: Cid,
    /// Exact bytes.
    pub bytes: Vec<u8>,
}
fn ipld(c: Cid) -> Result<cid::Cid> {
    parse_binary(c.as_bytes())?;
    Ok(cid::Cid::read_bytes(Cursor::new(c.as_bytes()))?)
}
fn check(roots: &[Cid], blocks: &[Block]) -> Result<()> {
    ensure!(
        !roots.is_empty() && roots.len() <= 1024 && blocks.len() <= 4096,
        "CAR counts"
    );
    let mut seen = HashSet::new();
    for b in blocks {
        ensure!(seen.insert(b.cid), "duplicate block");
        ensure!(b.bytes.len() <= MAX_BLOCK, "block bound");
        verify(b.cid, &b.bytes)?;
    }
    let mut unique = HashSet::new();
    for r in roots {
        ensure!(
            unique.insert(*r) && seen.contains(r),
            "missing or duplicate root"
        );
    }
    Ok(())
}
/// Write bounded CARv1 using upstream writer.
pub async fn encode(roots: &[Cid], blocks: &[Block]) -> Result<Vec<u8>> {
    let size = blocks
        .iter()
        .try_fold(0usize, |n, b| n.checked_add(b.bytes.len() + 40))
        .ok_or_else(|| anyhow::anyhow!("CAR bound"))?;
    ensure!(size <= MAX_BLOCK, "CAR bound");
    check(roots, blocks)?;
    let roots = roots.iter().map(|r| ipld(*r)).collect::<Result<Vec<_>>>()?;
    let mut writer = CarWriter::new(CarHeader::new_v1(roots), Vec::new());
    for b in blocks {
        writer.write(ipld(b.cid)?, &b.bytes).await?;
    }
    let bytes = writer.finish().await?;
    ensure!(bytes.len() <= MAX_BLOCK, "CAR bound");
    Ok(bytes)
}
fn frame<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let mut n = 0usize;
    for i in 0..4 {
        let (&b, tail) = input
            .split_first()
            .ok_or_else(|| anyhow::anyhow!("truncated frame"))?;
        *input = tail;
        n |= usize::from(b & 127) << (7 * i);
        if b & 128 == 0 {
            ensure!(
                (i == 0 || b != 0) && n > 0 && n <= input.len(),
                "invalid frame"
            );
            let (head, rest) = input.split_at(n);
            *input = rest;
            return Ok(head);
        }
    }
    anyhow::bail!("frame bound")
}
/// Verify the archive against independently supplied ordered roots. This does
/// not prove graph completeness beyond root presence or grant authorization.
pub async fn decode(expected_roots: &[Cid], bytes: &[u8]) -> Result<Vec<Block>> {
    ensure!(bytes.len() <= MAX_BLOCK, "CAR bound");
    let mut frames = bytes;
    let header = frame(&mut frames)?;
    decode_drisl(header)?;
    let mut count = 0;
    while !frames.is_empty() {
        let block = frame(&mut frames)?;
        ensure!(block.len() >= 36, "block CID length");
        parse_binary(&block[..36])?;
        count += 1;
        ensure!(count <= 4096, "CAR counts");
    }
    let mut reader = CarReader::new(Cursor::new(bytes)).await?;
    ensure!(reader.header().version() == 1, "CAR version");
    let roots = reader
        .header()
        .roots()
        .iter()
        .map(|r| parse_binary(&r.to_bytes()))
        .collect::<Result<Vec<_>>>()?;
    ensure!(roots == expected_roots, "CAR roots mismatch");
    let mut blocks = Vec::new();
    while let Some((cid, data)) = reader.next_block().await? {
        blocks.push(Block {
            cid: parse_binary(&cid.to_bytes())?,
            bytes: data,
        });
    }
    check(&roots, &blocks)?;
    Ok(blocks)
}
