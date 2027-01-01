//! One inductive parser step. The complete suffix length is an arbitrary
//! usize. No allocation proportional to the symbolic payload is required.
#[path = "../../src/transfer/edges.rs"]
mod edges;
#[path = "../../src/transfer/extent.rs"]
mod extent;

// Independently specify positional base-128 words. The last non-leading
// digit must be nonzero. Four continuations cannot terminate a word.
fn word(bytes: &[u8], pos: &mut usize) -> Option<usize> {
    let mut value = 0;
    for factor in [1, 128, 16384, 2097152] {
        let digit = usize::from(*bytes.get(*pos)?);
        *pos += 1;
        value += (digit % 128) * factor;
        if digit < 128 {
            return (factor == 1 || digit != 0).then_some(value);
        }
    }
    None
}

type Shape = (usize, usize, Option<(usize, usize)>);

fn spec(bytes: &[u8], total: usize, at: usize, size: usize, base: usize) -> Option<Shape> {
    let mut pos = 0;
    let tag = word(bytes, &mut pos)?;
    let length = tag / 2;
    let next = at.checked_add(length)?;
    if next <= at || next > size {
        return None;
    }
    if tag % 2 == 0 {
        let used = pos + length;
        return (used <= total).then_some((next, used, None));
    }
    let start = word(bytes, &mut pos)?.checked_sub(1).unwrap_or(at);
    let end = start.checked_add(length)?;
    (end <= base).then_some((next, pos, Some((start, end))))
}

#[kani::proof]
#[kani::unwind(6)]
fn header_all_lengths() {
    let bytes: [u8; 8] = kani::any();
    let (total, at, size, base): (usize, usize, usize, usize) = kani::any();
    let prefix = &bytes[..total.min(8)];
    let actual = edges::header(prefix, total, at, size, base)
        .ok()
        .map(|(next, used, body)| {
            assert!(at < next && next <= size);
            assert!(used > 0 && used <= prefix.len());
            match body {
                edges::Body::Copy(start, end) => {
                    assert!(start < end && end <= base && end - start == next - at);
                    (next, used, Some((start, end)))
                }
                edges::Body::Literal(len) => {
                    assert!(len == next - at && len <= total - used);
                    (next, used + len, None)
                }
            }
        });
    assert!(actual == spec(prefix, total, at, size, base));
    if let Some((next, consumed, _)) = actual {
        // Both ranking functions strictly decrease for any accepted step.
        assert!(total - consumed < total && size - next < size - at);
    }
}
