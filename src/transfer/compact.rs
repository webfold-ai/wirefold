//! Single-file WFD2 transport for an independently authenticated base/target pair.
//! The caller must retain the three pins. Index hits are never trusted as equality.
use super::{extent::checked_extent, Digest, MAX_BYTES, PROFILE};
use anyhow::{ensure, Result};
use sha2::{Digest as _, Sha256};
use std::borrow::Cow;

/// Prefix of a complete raw object in the manifest.
pub const RAW: &[u8; 5] = b"WFD2\0";
const CODE: &[u8; 5] = b"WFD2\x01";
const REPEAT: &[u8; 5] = b"WFD2\x02";
const SAME: &[u8; 5] = b"WFD2\x03";
const MAX_CODE: usize = 2 << 20;
const MAX_COMMANDS: usize = 65536;
const MIN_MATCH: usize = 16;

/// One raw slice (no duplicate payload allocation) or an encoded program.
pub enum Packet<'a> {
    /// Full target, preceded on the wire by RAW.
    Raw(&'a [u8]),
    /// Encoded transfer including its magic and mode.
    Code(Vec<u8>),
}

impl Packet<'_> {
    /// Write both slices in sequence, then sync and publish.
    pub fn parts(&self) -> (&[u8], &[u8]) {
        match self {
            Self::Raw(data) => (RAW, data),
            Self::Code(data) => (&[], data),
        }
    }

    /// Manifest pin over exactly the bytes to be written.
    pub fn pin(&self) -> Digest {
        let (head, body) = self.parts();
        if head.is_empty() {
            hash(body)
        } else {
            Sha256::new()
                .chain_update(head)
                .chain_update(body)
                .finalize()
                .into()
        }
    }
}

// Keep Apeiron as the small-object path. The existing content-addressing
// dependency has a hardware-accelerated backend for large buffers.
fn hash(data: &[u8]) -> Digest {
    if data.len() <= 4096 {
        apeiron::crypto::sha256::sha256(data)
    } else {
        Sha256::digest(data).into()
    }
}

fn put(buf: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        buf.push((n as u8) | 128);
        n >>= 7;
    }
    buf.push(n as u8);
}

fn get(input: &mut &[u8]) -> Result<usize> {
    let mut n = 0;
    for shift in [0, 7, 14, 21] {
        let (&b, rest) = input
            .split_first()
            .ok_or_else(|| anyhow::anyhow!("truncated integer"))?;
        *input = rest;
        n |= usize::from(b & 127) << shift;
        if b < 128 {
            ensure!(shift == 0 || b != 0, "noncanonical integer");
            return Ok(n);
        }
    }
    anyhow::bail!("integer out of range")
}

fn common(a: &[u8], b: &[u8]) -> usize {
    let mut n = 0;
    let len = a.len().min(b.len());
    while n + 256 <= len && a[n..n + 256] == b[n..n + 256] {
        n += 256;
    }
    while n < len && a[n] == b[n] {
        n += 1;
    }
    n
}

fn suffix(a: &[u8], b: &[u8]) -> usize {
    let mut n = 0;
    let len = a.len().min(b.len());
    while n + 256 <= len && a[a.len() - n - 256..a.len() - n] == b[b.len() - n - 256..b.len() - n] {
        n += 256;
    }
    while n < len && a[a.len() - 1 - n] == b[b.len() - 1 - n] {
        n += 1;
    }
    n
}

fn copy(code: &mut Vec<u8>, pos: usize, len: usize, dest: usize) {
    if len != 0 {
        put(code, (len << 1) | 1);
        // Zero denotes the corresponding base position.
        put(code, if pos == dest { 0 } else { pos + 1 });
    }
}

fn literal(code: &mut Vec<u8>, data: &[u8]) -> bool {
    if data.is_empty() {
        return true;
    }
    if code.len() + data.len() + 4 > MAX_CODE {
        return false;
    }
    put(code, data.len() << 1);
    code.extend_from_slice(data);
    true
}

// Detect recurring edits without assuming a stride, start position or mask.
// Verify every unchanged span and require the pattern to run to EOF.
fn repeated(a: &[u8], b: &[u8], first: usize) -> Option<Vec<u8>> {
    if a.len() != b.len() || first >= a.len() {
        return None;
    }
    let mask = a[first] ^ b[first];
    let next = first + 1;
    let stride = 1 + common(&a[next..], &b[next..]);
    if first + 2 * stride >= a.len() || (a.len() - first).div_ceil(stride) > MAX_COMMANDS {
        return None;
    }
    let mut pos = first;
    while pos < a.len() {
        let end = (pos + stride).min(a.len());
        if a[pos] ^ b[pos] != mask || a[pos + 1..end] != b[pos + 1..end] {
            return None;
        }
        pos = end;
    }
    let mut code = REPEAT.to_vec();
    put(&mut code, first);
    put(&mut code, stride);
    code.push(mask);
    Some(code)
}

// Sample every 64th byte of the base. A single bounded slot per hash
// avoids unbounded chains on repeated inputs. Probe at byte granularity
// near edits and periodically after a long miss, extending both directions.
fn slot(data: &[u8], mask: usize) -> usize {
    let word = u64::from_le_bytes(data[..8].try_into().unwrap());
    ((word.wrapping_mul(0x9e3779b97f4a7c15) >> 32) as usize) & mask
}

fn secondary(base: &[u8], target: &[u8], code: &mut Vec<u8>, origin: usize) -> bool {
    let slots = (base.len() / 16).next_power_of_two().clamp(256, 1 << 18);
    let mut index = vec![u32::MAX; slots];
    for at in (0..=base.len() - MIN_MATCH).step_by(64) {
        let entry = &mut index[slot(&base[at..], slots - 1)];
        if *entry == u32::MAX {
            *entry = at as u32;
        }
    }
    let (min, avg, max) = PROFILE;
    let mut pending = 0;
    let mut commands = 0;
    for chunk in fastcdc::v2020::FastCDC::new(target, min, avg, max) {
        let end = chunk.offset + chunk.length;
        // An exact match may have consumed several following chunks.
        let mut pos = chunk.offset.max(pending);
        let mut misses = 0;
        while pos + MIN_MATCH <= end {
            let aligned = origin + pos;
            let mut src = if aligned + MIN_MATCH <= base.len()
                && base[aligned..aligned + MIN_MATCH] == target[pos..pos + MIN_MATCH]
            {
                aligned
            } else {
                index[slot(&target[pos..], slots - 1)] as usize
            };
            if src >= base.len() || base[src..src + MIN_MATCH] != target[pos..pos + MIN_MATCH] {
                misses += 1;
                pos += if misses % 1024 == 0 { 3073 } else { 1 };
                continue;
            }
            // Backtracking consumes previously unmatched bytes at most once.
            let back = suffix(&base[..src], &target[pending..pos]);
            let forward = common(&base[src..], &target[pos..]);
            src -= back;
            if !literal(code, &target[pending..pos - back]) {
                return false;
            }
            copy(code, src, back + forward, origin + pos - back);
            commands += 2;
            if commands > MAX_COMMANDS - 4 || code.len() > MAX_CODE {
                return false;
            }
            pos += forward;
            pending = pos;
            misses = 0;
        }
    }
    literal(code, &target[pending..])
}

fn program(base: &[u8], target: &[u8]) -> Option<Vec<u8>> {
    let first = common(base, target);
    if first == base.len() && first == target.len() {
        return Some(SAME.to_vec());
    }
    let last = suffix(&base[first..], &target[first..]);
    let changed = &target[first..target.len() - last];
    if changed.len() >= MIN_MATCH {
        if let Some(code) = repeated(base, target, first) {
            return Some(code);
        }
    }
    let mut code = Vec::from(CODE.as_slice());
    put(&mut code, target.len());
    copy(&mut code, 0, first, 0);
    let fits = if changed.len() >= 64 && base.len() >= MIN_MATCH {
        secondary(base, changed, &mut code, first)
    } else {
        literal(&mut code, changed)
    };
    if !fits {
        return None;
    }
    copy(&mut code, base.len() - last, last, target.len() - last);
    (code.len() <= MAX_CODE).then_some(code)
}

// The same interpreter checks pack output against the input and constructs
// apply output. Bound every span before borrowing or growing the destination.
fn walk(
    base: &[u8],
    bytes: &[u8],
    budget: usize,
    mut emit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    ensure!(bytes.len() <= MAX_CODE, "program bound");
    if bytes == SAME {
        ensure!(base.len() <= budget, "target bound");
        return emit(base);
    }
    if let Some(mut data) = bytes.strip_prefix(REPEAT) {
        let start = get(&mut data)?;
        let stride = get(&mut data)?;
        ensure!(
            base.len() <= budget
                && start < base.len()
                && stride > 0
                && stride <= base.len()
                && (base.len() - start).div_ceil(stride) <= MAX_COMMANDS
                && data.len() == 1
                && data[0] != 0,
            "invalid periodic edit"
        );
        emit(&base[..start])?;
        for pos in (start..base.len()).step_by(stride) {
            emit(&[base[pos] ^ data[0]])?;
            emit(&base[pos + 1..(pos + stride).min(base.len())])?;
        }
        return Ok(());
    }
    let mut data = bytes
        .strip_prefix(CODE)
        .ok_or_else(|| anyhow::anyhow!("unknown format"))?;
    let size = get(&mut data)?;
    ensure!(size <= budget, "target bound");
    let mut at = 0;
    for _ in 0..MAX_COMMANDS {
        if data.is_empty() {
            break;
        }
        let op = get(&mut data)?;
        let len = op >> 1;
        at = checked_extent(at, len, size).ok_or_else(|| anyhow::anyhow!("output extent"))?;
        if op & 1 == 1 {
            let addr = get(&mut data)?;
            let pos = if addr == 0 { at - len } else { addr - 1 };
            let end = checked_extent(pos, len, base.len())
                .ok_or_else(|| anyhow::anyhow!("copy extent"))?;
            emit(&base[pos..end])?;
        } else {
            ensure!(len <= data.len(), "literal extent");
            emit(&data[..len])?;
            data = &data[len..];
        }
    }
    ensure!(
        data.is_empty() && at == size,
        "incomplete or excessive program"
    );
    Ok(())
}

/// Encode, then verify independently against target bytes before publication.
pub fn encode<'a>(base: &[u8], target: &'a [u8]) -> Result<Packet<'a>> {
    ensure!(
        base.len() <= MAX_BYTES && target.len() <= MAX_BYTES,
        "input bound"
    );
    if let Some(code) = program(base, target).filter(|c| c.len() < RAW.len() + target.len()) {
        let mut rest = target;
        walk(base, &code, target.len(), |span| {
            rest = rest
                .strip_prefix(span)
                .ok_or_else(|| anyhow::anyhow!("verification"))?;
            Ok(())
        })?;
        ensure!(rest.is_empty(), "short reconstruction");
        return Ok(Packet::Code(code));
    }
    Ok(Packet::Raw(target))
}

/// Authenticate the complete program before decoding. The three independently
/// authorised pins are mandatory even for raw packets and identical inputs.
pub fn decode<'a>(
    base: &'a [u8],
    bytes: &'a [u8],
    pin: Digest,
    bp: Digest,
    tp: Digest,
    budget: usize,
) -> Result<Cow<'a, [u8]>> {
    let limit = budget.min(MAX_BYTES);
    ensure!(
        base.len() <= MAX_BYTES && bytes.len() <= MAX_BYTES + RAW.len(),
        "input bound"
    );
    ensure!(
        hash(bytes) == pin && hash(base) == bp,
        "manifest or base identity"
    );
    if bytes == SAME {
        ensure!(
            bp == tp && base.len() <= limit,
            "identical target pin or budget"
        );
        return Ok(Cow::Borrowed(base));
    }
    let output = if let Some(raw) = bytes.strip_prefix(RAW) {
        ensure!(raw.len() <= limit, "raw bound");
        Cow::Borrowed(raw)
    } else {
        // Authenticate and validate every command before allocating the target.
        let mut size = 0;
        walk(base, bytes, limit, |span| {
            size += span.len();
            Ok(())
        })?;
        let mut out = Vec::with_capacity(size);
        walk(base, bytes, limit, |span| {
            out.extend_from_slice(span);
            Ok(())
        })?;
        Cow::Owned(out)
    };
    ensure!(hash(&output) == tp, "target identity");
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn roundtrip(a: &[u8], b: &[u8]) -> Vec<u8> {
        let packet = encode(a, b).unwrap();
        let (header, body) = packet.parts();
        let wire = [header, body].concat();
        assert!(wire.len() <= b.len() + RAW.len());
        let (pin, bp, tp) = (packet.pin(), hash(a), hash(b));
        assert_eq!(pin, apeiron::crypto::sha256::sha256(&wire));
        assert_eq!(decode(a, &wire, pin, bp, tp, b.len()).unwrap().as_ref(), b);
        if !b.is_empty() {
            assert!(decode(a, &wire, pin, bp, tp, b.len() - 1).is_err());
        }
        wire
    }

    #[test]
    fn shifted_interior_and_irregular_edits() {
        let a: Vec<_> = (0..32768u32).flat_map(|x| hash(&x.to_le_bytes())).collect();
        let mut b = a.clone();
        b.splice(70_023..70_030, b"unaligned insertion".iter().copied());
        b[98_000..98_013].fill(0);
        b[834_100] ^= 77;
        let code = roundtrip(&a, &b);
        assert!(
            code.starts_with(CODE) && code.len() < 4096,
            "{}",
            code.len()
        );
        let mut moved = a.clone();
        moved.rotate_left(497_301);
        assert!(roundtrip(&a, &moved).len() < 64);
        assert_eq!(roundtrip(&a, &a), SAME);
        let mut periodic = a.clone();
        for v in periodic[31..].iter_mut().step_by(1739) {
            *v ^= 0xa5;
        }
        assert!(roundtrip(&a, &periodic).starts_with(REPEAT));
        assert!(roundtrip(&a, &vec![0; 2048]).starts_with(RAW));
    }

    #[test]
    fn reject_repinned_invalid_ops() {
        let a = b"base";
        for tail in [
            &[0, 0][..],
            &[1, 3, 5],
            &[1, 2],
            &[128, 0],
            &[255, 255, 255, 255],
            &[1, 4, 1, 2],
        ] {
            let bad = [&CODE[..], tail].concat();
            assert!(walk(a, &bad, MAX_BYTES, |_| Ok(())).is_err());
        }
        for tail in [&[0, 0, 1][..], &[4, 1, 1], &[1, 1, 0], &[0, 1, 1, 0]] {
            let bad = [&REPEAT[..], tail].concat();
            assert!(walk(a, &bad, MAX_BYTES, |_| Ok(())).is_err());
        }
        let bad = [&RAW[..], b"nope"].concat();
        assert!(decode(a, &bad, hash(&bad), hash(a), hash(b"good"), 4).is_err());
    }

    proptest! {
        #[test]
        fn exact_and_bounded(a in proptest::collection::vec(any::<u8>(),0..1024),
                             b in proptest::collection::vec(any::<u8>(),0..1024)) {
            roundtrip(&a,&b);
            let mut edited=a.clone();
            edited.splice(a.len()/3..a.len()/2,b);
            roundtrip(&a,&edited);
        }
    }
}
