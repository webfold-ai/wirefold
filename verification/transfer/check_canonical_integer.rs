//! Run bounded.sh to check these production functions.
#[path = "../../src/transfer/edges.rs"]
mod edges;
#[path = "../../src/transfer/extent.rs"]
mod extent;
use edges::*;

#[kani::proof]
#[kani::unwind(6)]
fn canonical_integer() {
    let bytes: [u8; 5] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= bytes.len());
    let mut input = &bytes[..n];
    let result = integer(&mut input);
    // Independent positional specification, including a sentinel after byte 4.
    let [a, b, c, d, _] = bytes.map(usize::from);
    let expected = if n >= 1 && a < 128 {
        Some((a, 1))
    } else if n >= 2 && a >= 128 && b < 128 && b != 0 {
        Some((a - 128 + b * 128, 2))
    } else if n >= 3 && a >= 128 && b >= 128 && c < 128 && c != 0 {
        Some((a - 128 + (b - 128) * 128 + c * 16384, 3))
    } else if n >= 4 && a >= 128 && b >= 128 && c >= 128 && d < 128 && d != 0 {
        Some((
            a - 128 + (b - 128) * 128 + (c - 128) * 16384 + d * 2097152,
            4,
        ))
    } else {
        None
    };
    match expected {
        None => assert!(result.is_err()),
        Some((value, used)) => {
            assert!(result == Ok(value));
            assert!(input.len() == n - used && input.as_ptr() == bytes[used..].as_ptr());
            assert!(value < 1 << 28);
        }
    }
}
