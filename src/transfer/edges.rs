//! Production operations shared with the standalone verification harness.

/// Read one canonical, at most 28-bit, unsigned LEB128 value.
pub fn integer(input: &mut &[u8]) -> Result<usize, &'static str> {
    let mut n = 0;
    for shift in [0, 7, 14, 21] {
        let (&b, rest) = input.split_first().ok_or("truncated integer")?;
        *input = rest;
        n |= usize::from(b & 127) << shift;
        if b < 128 {
            if shift != 0 && b == 0 {
                return Err("noncanonical integer");
            }
            return Ok(n);
        }
    }
    Err("integer out of range")
}

/// Check all 32 bytes of an externally supplied public SHA-256 identity.
pub fn authentic(
    data: &[u8],
    expected: [u8; 32],
    small: impl FnOnce(&[u8]) -> [u8; 32],
    large: impl FnOnce(&[u8]) -> [u8; 32],
) -> bool {
    let actual = if data.len() <= 4096 {
        small(data)
    } else {
        large(data)
    };
    actual == expected
}

/// Reserve a private staging name without ever opening the destination.
/// A collision retries. Any other creation error stops the operation.
pub fn reserve<P, F, E>(
    candidate: impl Fn(u32) -> P,
    is_output: impl Fn(&P) -> bool,
    create: impl Fn(&P) -> Result<Option<F>, E>,
) -> Result<Option<(P, F)>, E> {
    for attempt in 0..100 {
        let path = candidate(attempt);
        if is_output(&path) {
            continue;
        }
        if let Some(file) = create(&path)? {
            return Ok(Some((path, file)));
        }
    }
    Ok(None)
}

/// Errors before and after the exclusive link have different recovery rules.
#[derive(Debug, PartialEq, Eq)]
pub enum PublicationError<E> {
    /// Output link did not succeed.
    Unpublished(E),
    /// Published, directory sync failed.
    Durability(E),
    /// Published and synced, staging name may remain.
    Cleanup(E),
}

/// Sequence writes, sync, exclusive installation, cleanup and directory sync.
/// The caller owns a private staging handle and a stable parent directory.
pub fn publish<F, E>(
    mut file: F,
    write: impl FnOnce(&mut F) -> Result<(), E>,
    sync: impl FnOnce(&mut F) -> Result<(), E>,
    link: impl FnOnce() -> Result<(), E>,
    remove_stage: impl FnOnce() -> Result<(), E>,
    sync_dir: impl FnOnce() -> Result<(), E>,
) -> Result<(), PublicationError<E>> {
    use self::PublicationError::{Cleanup, Durability, Unpublished};
    let staged = write(&mut file).and_then(|()| sync(&mut file));
    drop(file);
    let published = staged.and_then(|()| link());
    let cleanup = remove_stage();
    published.map_err(Unpublished)?;
    sync_dir().map_err(Durability)?;
    cleanup.map_err(Cleanup)
}

/// One parsed, range-checked operation. Literal bytes borrow the packet.
pub enum Span<'a> {
    /// Source start and exclusive end.
    Copy(usize, usize),
    /// Exact literal extent.
    Literal(&'a [u8]),
}

/// Everything needed to check the command is in at most two four-byte
/// integers. Literal bytes are opaque and need not be read by the parser.
pub(crate) enum Body {
    Copy(usize, usize),
    Literal(usize),
}

pub(crate) fn header(
    prefix: &[u8],
    available: usize,
    cursor: usize,
    limit: usize,
    base_size: usize,
) -> Result<(usize, usize, Body), &'static str> {
    use super::extent::checked_extent;
    if prefix.len() != available.min(8) {
        return Err("command prefix");
    }
    let mut rest = prefix;
    let tag = integer(&mut rest)?;
    let len = tag >> 1;
    let next = checked_extent(cursor, len, limit).ok_or("output extent")?;
    let body = if tag & 1 == 1 {
        let addr = integer(&mut rest)?;
        let start = if addr == 0 { cursor } else { addr - 1 };
        let end = checked_extent(start, len, base_size).ok_or("copy extent")?;
        Body::Copy(start, end)
    } else {
        if len > available - (prefix.len() - rest.len()) {
            return Err("literal extent");
        }
        Body::Literal(len)
    };
    Ok((next, prefix.len() - rest.len(), body))
}

/// Consume one complete tag, address or literal and advance the output position.
pub fn command<'a>(
    input: &mut &'a [u8],
    cursor: usize,
    limit: usize,
    base_size: usize,
) -> Result<(usize, Span<'a>), &'static str> {
    let data = *input;
    let prefix = &data[..data.len().min(8)];
    let (next, used, body) = header(prefix, data.len(), cursor, limit, base_size)?;
    let rest = &data[used..];
    let span = match body {
        Body::Copy(start, end) => {
            *input = rest;
            Span::Copy(start, end)
        }
        Body::Literal(len) => {
            let (bytes, tail) = rest.split_at(len);
            *input = tail;
            Span::Literal(bytes)
        }
    };
    Ok((next, span))
}

/// Parse the entire command stream, including exact end and count checks.
/// The caller parses the size header and supplies its own output budget.
pub fn program<'a>(
    base: &'a [u8],
    mut data: &'a [u8],
    size: usize,
    max_commands: usize,
    mut visit: impl FnMut(&'a [u8]) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let mut at = 0;
    for _ in 0..max_commands {
        if data.is_empty() {
            break;
        }
        let (next, span) = command(&mut data, at, size, base.len())?;
        match span {
            Span::Copy(start, end) => visit(&base[start..end])?,
            Span::Literal(bytes) => visit(bytes)?,
        }
        at = next;
    }
    if !data.is_empty() || at != size {
        return Err("incomplete or excessive program");
    }
    Ok(())
}
