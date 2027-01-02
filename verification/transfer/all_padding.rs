// Append to the checksum-pinned Apeiron file after renaming only compress.
// All messages in the production small-object branch, including 4096.
// The observer can keep any single byte from any invocation. Since
// sha256 never branches on the chaining state, all choices must pass.
fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let first = state[0] == H0[0];
    let count = if first { 0 } else { state[0] };
    assert!(count < 65);
    if first || kani::any::<bool>() {
        let offset: u8 = kani::any();
        kani::assume(offset < 64);
        state[1] = count * 64 + u32::from(offset);
        state[2] = u32::from(block[usize::from(offset)]);
    }
    state[0] = count + 1;
}

#[kani::proof]
#[kani::unwind(67)]
fn all_small_messages() {
    let data: [u8; 4096] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= data.len());
    let result = sha256(&data[..n]);
    let blocks = (n + 9).div_ceil(64);
    assert!(result[0..4] == (blocks as u32).to_be_bytes());
    let pos = u32::from_be_bytes([result[4], result[5], result[6], result[7]]) as usize;
    assert!(pos < 64 * blocks);
    let expected = if pos < n {
        data[pos]
    } else if pos == n {
        128
    } else if pos >= blocks * 64 - 8 {
        ((n as u64 * 8) >> ((blocks * 64 - 1 - pos) * 8)) as u8
    } else {
        0
    };
    assert!(result[8..12] == u32::from(expected).to_be_bytes());
}
