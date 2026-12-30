// Low 32 bits of XXH64 with seed 0, as required for the frame checksum.
const A: u64 = 11400714785074694791;
const B: u64 = 14029467366897019727;
const C: u64 = 1609587929392839161;
const D: u64 = 9650029242287828579;
const E: u64 = 2870177450012600261;
fn round(x: u64, v: u64) -> u64 {
    x.wrapping_add(v.wrapping_mul(B))
        .rotate_left(31)
        .wrapping_mul(A)
}
fn lane(d: &[u8]) -> u64 {
    u64::from_le_bytes(d.try_into().unwrap())
}
pub fn low32(d: &[u8]) -> u32 {
    let mut h = E;
    let mut chunks = d.chunks_exact(32);
    if d.len() >= 32 {
        let mut s = [A.wrapping_add(B), B, 0, 0u64.wrapping_sub(A)];
        for chunk in chunks.by_ref() {
            for (v, b) in s.iter_mut().zip(chunk.chunks_exact(8)) {
                *v = round(*v, lane(b))
            }
        }
        h = 0;
        for (v, n) in s.iter().zip([1, 7, 12, 18]) {
            h = h.wrapping_add(v.rotate_left(n))
        }
        for v in s {
            h = (h ^ round(0, v)).wrapping_mul(A).wrapping_add(D)
        }
    }
    h = h.wrapping_add(d.len() as u64);
    let mut words = chunks.remainder().chunks_exact(8);
    for w in words.by_ref() {
        h = (h ^ round(0, lane(w)))
            .rotate_left(27)
            .wrapping_mul(A)
            .wrapping_add(D)
    }
    let mut tail = words.remainder();
    if tail.len() >= 4 {
        h ^= (u32::from_le_bytes(tail[..4].try_into().unwrap()) as u64).wrapping_mul(A);
        h = h.rotate_left(23).wrapping_mul(B).wrapping_add(C);
        tail = &tail[4..]
    }
    for &b in tail {
        h ^= (b as u64).wrapping_mul(E);
        h = h.rotate_left(11).wrapping_mul(A)
    }
    h = (h ^ (h >> 33)).wrapping_mul(B);
    h = (h ^ (h >> 29)).wrapping_mul(C);
    (h ^ (h >> 32)) as u32
}
