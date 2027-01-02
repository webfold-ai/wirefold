// Appended to a pinned copy with only the compression function renamed.
// Record an arbitrary byte in every block handed to compression. The real
// sha256 loops, block padding and big-endian digest serialization still run.
fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let calls = if state[0] == H0[0] { 0 } else { state[0] as usize };
    assert!(calls < 3);
    let position: usize = kani::any();
    kani::assume(position < 64);
    state[1 + calls] = (position as u32) << 8 | u32::from(block[position]);
    state[0] = (calls + 1) as u32;
}

#[kani::proof]
#[kani::unwind(10)]
fn padding_and_serialization() {
    let bytes: [u8; 127] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= bytes.len());
    let digest = sha256(&bytes[..n]);
    let blocks = (n + 9).div_ceil(64);
    assert!(digest[0..3] == [0; 3] && digest[3] as usize == blocks);
    for b in 0..blocks {
        let start = 4 * (b + 1);
        assert!(digest[start] == 0 && digest[start + 1] == 0);
        let pos = b * 64 + digest[start + 2] as usize;
        assert!(pos < (b + 1) * 64);
        let expected = if pos < n {
            bytes[pos]
        } else if pos == n {
            0x80
        } else if pos >= 64 * blocks - 8 {
            ((n as u64 * 8) >> (8 * (64 * blocks - 1 - pos))) as u8
        } else {
            0
        };
        assert!(digest[start + 3] == expected);
    }
}
