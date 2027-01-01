//! Run bounded.sh to check these production functions.
#[path = "../../src/transfer/edges.rs"]
mod edges;
#[path = "../../src/transfer/extent.rs"]
mod extent;
use edges::*;

#[kani::proof]
#[kani::unwind(6)]
fn parsed_command() {
    let buffer: [u8; 9] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= buffer.len());
    let mut data = &buffer[..n];
    let cursor: usize = kani::any();
    let size: usize = kani::any();
    let base: usize = kani::any();
    if let Ok((next, span)) = command(&mut data, cursor, size, base) {
        assert!(cursor < next && next <= size);
        assert!(data.len() < n && data.as_ptr() == buffer[n - data.len()..].as_ptr());
        let len = next - cursor;
        match span {
            Span::Copy(start, end) => {
                assert!(buffer[0] & 1 == 1 && end <= base && start < end && end - start == len);
                assert!(n - data.len() >= 2 && n - data.len() <= 8);
            }
            Span::Literal(bytes) => {
                assert!(buffer[0] & 1 == 0 && bytes.len() == len);
                let consumed = n - data.len();
                assert!(consumed > len && consumed - len <= 4);
                assert!(bytes.as_ptr() == buffer[consumed - len..].as_ptr());
            }
        }
    }
}
