//! Single-file WFD2 transport for an independently authenticated base/target pair.
//! The caller must retain the three pins. Index hits are never trusted as equality.
use super::{Digest, MAX_BYTES, PROFILE};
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
    super::edges::integer(input).map_err(anyhow::Error::msg)
}

fn authentic(data: &[u8], pin: Digest) -> bool {
    super::edges::authentic(data, pin, apeiron::crypto::sha256::sha256, |b| {
        Sha256::digest(b).into()
    })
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
    super::edges::program(base, data, size, MAX_COMMANDS, |span| {
        emit(span).map_err(|_| "verification")
    })
    .map_err(anyhow::Error::msg)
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

const ZCODE: &[u8; 5] = b"WFD3\x01";
const ZDICT: &[u8; 5] = b"WFD3\x02";

fn zerr(code: usize) -> anyhow::Error {
    anyhow::anyhow!("zstd: {}", zstd::zstd_safe::get_error_name(code))
}

fn inflate(frame: &[u8], dict: &[u8], cap: usize) -> Result<Vec<u8>> {
    use zstd::zstd_safe::{find_frame_compressed_size, get_frame_content_size};
    ensure!(
        find_frame_compressed_size(frame).ok() == Some(frame.len()),
        "expected one frame"
    );
    let size = get_frame_content_size(frame)
        .ok()
        .flatten()
        .ok_or_else(|| anyhow::anyhow!("missing frame length"))?;
    ensure!(size <= cap as u64, "frame bound");
    use zstd::zstd_safe::{DCtx, DParameter};
    let mut decoder = DCtx::try_create().ok_or_else(|| anyhow::anyhow!("zstd decoder"))?;
    decoder
        .set_parameter(DParameter::WindowLogMax(26))
        .map_err(zerr)?;
    decoder.ref_prefix(dict).map_err(zerr)?;
    let mut out = Vec::with_capacity(size as usize);
    decoder.decompress(&mut out, frame).map_err(zerr)?;
    ensure!(out.len() == size as usize, "frame length");
    Ok(out)
}

/// Opt-in writer. Keep WFD2 unless a single bounded frame saves bytes.
/// The encoder verifies every chosen frame before it can be published.
pub fn encode_dense<'a>(base: &[u8], target: &'a [u8]) -> Result<Packet<'a>> {
    let mut best = encode(base, target)?;
    let (head, body) = best.parts();
    if head.len() + body.len() < 64 {
        return Ok(best);
    }
    let mut candidate = Vec::new();
    if body.starts_with(CODE) && head.is_empty() {
        let z = zstd::bulk::compress(body, 5)?;
        if z.len() + 5 < body.len() {
            ensure!(inflate(&z, &[], MAX_CODE)? == body, "program verification");
            candidate.extend_from_slice(ZCODE);
            candidate.extend_from_slice(&z);
        }
    }
    if !candidate.is_empty() {
        best = Packet::Code(candidate);
    }
    let (head, body) = best.parts();
    let budget = (head.len() + body.len()).min(MAX_CODE + 1);
    if budget > 128 {
        use zstd::zstd_safe::{CCtx, CParameter};
        // A small program already bounds the worst case. When the only
        // fallback exceeds the frame cap, spend more on prefix matching
        // to avoid shipping the entire raw file. No change to frame limits.
        let level = if budget > MAX_CODE {
            12
        } else if budget >= 256 * 1024 {
            9
        } else {
            5
        };
        let mut encoder = CCtx::try_create().ok_or_else(|| anyhow::anyhow!("zstd encoder"))?;
        encoder
            .set_parameter(CParameter::CompressionLevel(level))
            .map_err(zerr)?;
        encoder
            .set_parameter(CParameter::WindowLog(26))
            .map_err(zerr)?;
        if level == 5 && base.len() >= 1024 * 1024 {
            encoder
                .set_parameter(CParameter::HashLog(21))
                .map_err(zerr)?;
            encoder
                .set_parameter(CParameter::ChainLog(20))
                .map_err(zerr)?;
        }
        encoder.ref_prefix(base).map_err(zerr)?;
        let mut frame = Vec::with_capacity(budget - 6);
        // A full destination is a normal incompressible fallback.
        if encoder.compress2(&mut frame, target).is_ok() {
            ensure!(
                inflate(&frame, base, target.len())? == target,
                "dictionary verification"
            );
            let mut code = ZDICT.to_vec();
            code.extend_from_slice(&frame);
            best = Packet::Code(code);
        }
    }
    Ok(best)
}

fn reconstruct<'a>(base: &'a [u8], bytes: &'a [u8], limit: usize) -> Result<Cow<'a, [u8]>> {
    if let Some(raw) = bytes.strip_prefix(RAW) {
        ensure!(raw.len() <= limit, "raw bound");
        return Ok(Cow::Borrowed(raw));
    }
    ensure!(bytes.len() <= MAX_CODE, "program bound");
    if let Some(frame) = bytes.strip_prefix(ZDICT) {
        return Ok(Cow::Owned(inflate(frame, base, limit)?));
    }
    let inflated;
    let program = if let Some(frame) = bytes.strip_prefix(ZCODE) {
        inflated = inflate(frame, &[], MAX_CODE)?;
        ensure!(inflated.starts_with(CODE), "nested or invalid program");
        inflated.as_slice()
    } else {
        bytes
    };
    // Validate before allocating the output. Keep borrowed extents so that
    // a dense program never has to be parsed twice. The table is bounded
    // by MAX_COMMANDS, independently of the declared target size.
    if let Some(mut data) = program.strip_prefix(CODE) {
        let size = get(&mut data)?;
        ensure!(size <= limit, "target bound");
        let mut spans = Vec::new();
        super::edges::program(base, data, size, MAX_COMMANDS, |span| {
            spans.push(span);
            Ok(())
        })
        .map_err(anyhow::Error::msg)?;
        let mut out = Vec::with_capacity(size);
        for span in spans {
            out.extend_from_slice(span);
        }
        return Ok(Cow::Owned(out));
    }
    let mut size = 0;
    walk(base, program, limit, |span| {
        size += span.len();
        Ok(())
    })?;
    let mut out = Vec::with_capacity(size);
    walk(base, program, limit, |span| {
        out.extend_from_slice(span);
        Ok(())
    })?;
    Ok(Cow::Owned(out))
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
    decode_inner(base, bytes, pin, bp, tp, budget, None)
}

/// Reconstruct into a fresh private staging file owned by the caller.
/// A failed call may have written unverified bytes. Discard the stage on
/// any error. Only a successful return permits file sync and installation.
pub fn decode_to_stage(
    base: &[u8],
    bytes: &[u8],
    pins: [Digest; 3],
    stage: &mut std::fs::File,
) -> Result<()> {
    let [pin, bp, tp] = pins;
    decode_inner(base, bytes, pin, bp, tp, MAX_BYTES, Some(stage))?;
    Ok(())
}

fn decode_inner<'a>(
    base: &'a [u8],
    bytes: &'a [u8],
    pin: Digest,
    bp: Digest,
    tp: Digest,
    budget: usize,
    mut stage: Option<&mut std::fs::File>,
) -> Result<Cow<'a, [u8]>> {
    use std::io::Write;
    let limit = budget.min(MAX_BYTES);
    ensure!(
        base.len() <= MAX_BYTES && bytes.len() <= MAX_BYTES + RAW.len(),
        "input bound"
    );
    let check_manifest = || -> Result<()> {
        ensure!(authentic(bytes, pin), "manifest or base identity");
        Ok(())
    };
    let output = if bytes == SAME {
        check_manifest()?;
        ensure!(authentic(base, bp), "manifest or base identity");
        ensure!(
            bp == tp && base.len() <= limit,
            "identical target pin or budget"
        );
        Cow::Borrowed(base)
    } else if base.len() >= 512 * 1024 {
        std::thread::scope(|scope| -> Result<_> {
            let builder = std::thread::Builder::new();
            let Ok(worker) = builder.spawn_scoped(scope, || authentic(base, bp)) else {
                check_manifest()?;
                return checked(base, bytes, bp, tp, limit);
            };
            // Both input buffers are immutable. Overlap their checks, but
            // never hand an unauthenticated frame to the decompressor.
            let result = check_manifest().and_then(|()| reconstruct(base, bytes, limit));
            let data = match result {
                Ok(data) => data,
                Err(error) => {
                    ensure!(worker.join().unwrap_or(false), "manifest or base identity");
                    return Err(error);
                }
            };
            // Only a private stage can be written in parallel. Join the
            // base verifier before writing and both workers before commit.
            if data.len() >= 512 * 1024 && stage.is_some() {
                std::thread::scope(|inner| -> Result<()> {
                    let builder = std::thread::Builder::new();
                    let target = builder.spawn_scoped(inner, || authentic(&data, tp));
                    ensure!(worker.join().unwrap_or(false), "manifest or base identity");
                    if let Ok(target) = target {
                        if let Some(file) = stage.take() {
                            file.write_all(&data)?;
                        }
                        ensure!(target.join().unwrap_or(false), "target identity");
                    } else {
                        ensure!(authentic(&data, tp), "target identity");
                    }
                    Ok(())
                })?;
            } else {
                let verified = authentic(&data, tp);
                ensure!(worker.join().unwrap_or(false), "manifest or base identity");
                ensure!(verified, "target identity");
            }
            Ok(data)
        })?
    } else {
        check_manifest()?;
        checked(base, bytes, bp, tp, limit)?
    };
    if let Some(file) = stage {
        file.write_all(&output)?;
    }
    Ok(output)
}

fn checked<'a>(
    base: &'a [u8],
    bytes: &'a [u8],
    bp: Digest,
    tp: Digest,
    limit: usize,
) -> Result<Cow<'a, [u8]>> {
    ensure!(authentic(base, bp), "manifest or base identity");
    let data = reconstruct(base, bytes, limit)?;
    ensure!(authentic(&data, tp), "target identity");
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn command_limit_and_exact_end() {
        // Hand-assemble one-byte copy and literal commands. Independent of
        // the writer's optimization choices, including coalescing.
        let mut base = vec![0; MAX_COMMANDS + 1];
        for (i, byte) in base.iter_mut().enumerate() {
            *byte = i.wrapping_mul(17) as u8;
        }
        for count in [MAX_COMMANDS - 1, MAX_COMMANDS, MAX_COMMANDS + 1] {
            let mut code = CODE.to_vec();
            put(&mut code, count);
            let mut target = Vec::with_capacity(count);
            for (i, &byte) in base[..count].iter().enumerate() {
                if i % 2 == 0 {
                    code.extend_from_slice(&[3, 0]);
                    target.push(byte);
                } else {
                    code.extend_from_slice(&[2, !byte]);
                    target.push(!byte);
                }
            }
            let check = |wire: &[u8]| {
                decode(&base, wire, hash(wire), hash(&base), hash(&target), count)
                    .map(Cow::into_owned)
            };
            if count <= MAX_COMMANDS {
                assert_eq!(check(&code).unwrap(), target);
            } else {
                assert!(check(&code).is_err());
            }
            assert!(check(&code[..code.len() - 1]).is_err());
            code.push(0);
            assert!(check(&code).is_err());
        }
    }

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
        b[834_100] ^= 0x4d;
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

    #[test]
    fn dense_frames_and_all_pins() {
        let a = vec![0u8; 100000];
        let b = b"1234567890abcdefghijklmnopqrstuvwxyz".repeat(4000);
        let packet = encode_dense(&a, &b).unwrap();
        let (head, wire) = packet.parts();
        assert!(head.is_empty() && wire.starts_with(ZDICT));
        assert_eq!(
            decode(&a, wire, packet.pin(), hash(&a), hash(&b), b.len())
                .unwrap()
                .as_ref(),
            b
        );
        assert!(decode(&a, wire, packet.pin(), hash(&a), hash(&b), b.len() - 1).is_err());
        let mut truncated = wire.to_vec();
        truncated.pop();
        let mut forged = vec![0; 32];
        forged.extend_from_slice(&wire[5..]);
        for invalid in [
            truncated,
            [wire, &wire[5..]].concat(),
            [ZCODE.as_slice(), &wire[5..]].concat(),
            forged,
        ] {
            assert!(decode(&a, &invalid, hash(&invalid), hash(&a), hash(&b), b.len()).is_err());
        }
        for i in 0..32 {
            let mut pin = packet.pin();
            let mut bp = hash(&a);
            let mut tp = hash(&b);
            pin[i] ^= 1;
            assert!(decode(&a, wire, pin, bp, tp, b.len()).is_err());
            bp[i] ^= 1;
            assert!(decode(&a, wire, packet.pin(), bp, tp, b.len()).is_err());
            tp[i] ^= 1;
            assert!(decode(&a, wire, packet.pin(), hash(&a), tp, b.len()).is_err());
        }
        let code = program(&a, &b).unwrap();
        let encoded = [
            ZCODE.as_slice(),
            zstd::bulk::compress(&code, 1).unwrap().as_slice(),
        ]
        .concat();
        assert_eq!(
            decode(&a, &encoded, hash(&encoded), hash(&a), hash(&b), b.len())
                .unwrap()
                .as_ref(),
            b
        );
    }

    #[test]
    fn every_small_hash_length_matches_sha2() {
        let mut bytes = Vec::new();
        for i in 0..=4097u32 {
            let expected: Digest = Sha256::digest(&bytes).into();
            assert_eq!(hash(&bytes), expected);
            assert!(authentic(&bytes, expected));
            let mut wrong = expected;
            wrong[(i % 32) as usize] ^= 1;
            assert!(!authentic(&bytes, wrong));
            bytes.push(i.wrapping_mul(181).to_le_bytes()[0]);
        }
    }

    #[test]
    fn hash_dispatch_and_padding_boundaries() {
        for len in [
            0, 1, 55, 56, 63, 64, 65, 119, 120, 127, 128, 4095, 4096, 4097, 65536, 1048576,
        ] {
            let bytes = vec![0x61; len];
            let expected: Digest = Sha256::digest(&bytes).into();
            assert_eq!(apeiron::crypto::sha256::sha256(&bytes), expected);
            assert!(authentic(&bytes, expected));
            assert_eq!(hash(&bytes), expected);
        }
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
