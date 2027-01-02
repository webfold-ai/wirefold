// Appended to the unmodified, checksum-pinned file for access to private
// compress(). The oracle shares the pinned K table. It uses a sliding
// schedule and parallel state update instead of the implementation's
// expanded schedule and eight mutable scalar registers.
fn specification(initial: [u32; 8], block: [u8; 64]) -> [u32; 8] {
    let mut ring = [0u32; 16];
    let mut state = initial;
    for t in 0..64 {
        let idx = t % 16;
        let w = if t < 16 {
            let p = t * 4;
            u32::from_be_bytes([block[p], block[p + 1], block[p + 2], block[p + 3]])
        } else {
            let x = ring[(idx + 1) % 16];
            let y = ring[(idx + 14) % 16];
            let lo = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let hi = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            ring[idx].wrapping_add(lo).wrapping_add(ring[(idx + 9) % 16]).wrapping_add(hi)
        };
        ring[idx] = w;
        let [a, b, c, d, e, f, g, h] = state;
        let upper = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let lower = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let select = (e & f) ^ (!e & g);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let first = h.wrapping_add(upper).wrapping_add(select).wrapping_add(K[t]).wrapping_add(w);
        let second = lower.wrapping_add(majority);
        state = [first.wrapping_add(second), a, b, c, d.wrapping_add(first), e, f, g];
    }
    for i in 0..8 {
        state[i] = initial[i].wrapping_add(state[i]);
    }
    state
}

#[kani::proof]
#[kani::unwind(66)]
fn all_compression_inputs() {
    let state: [u32; 8] = kani::any();
    let block: [u8; 64] = kani::any();
    let mut result = state;
    compress(&mut result, &block);
    assert!(result == specification(state, block));
}
