//! Run bounded.sh to check these production functions.
#[path = "../../src/transfer/edges.rs"]
mod edges;
#[path = "../../src/transfer/extent.rs"]
mod extent;
use edges::*;

#[kani::proof]
#[kani::unwind(34)]
fn exact_pin() {
    let bytes = [0u8; 4097];
    let n: usize = kani::any();
    kani::assume(n <= bytes.len());
    let a: [u8; 32] = kani::any();
    let b: [u8; 32] = kani::any();
    let pin: [u8; 32] = kani::any();
    let input = &bytes[..n];
    let accepted = authentic(
        input,
        pin,
        |s| {
            assert!(s.as_ptr() == input.as_ptr() && s.len() == n && n <= 4096);
            a
        },
        |s| {
            assert!(s.as_ptr() == input.as_ptr() && s.len() == n && n > 4096);
            b
        },
    );
    let mut same = true;
    for i in 0..32 {
        same &= pin[i] == if n <= 4096 { a[i] } else { b[i] };
    }
    assert!(accepted == same);
}
