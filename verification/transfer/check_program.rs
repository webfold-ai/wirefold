//! Exhaustive short-program refinement against an independent byte interpreter.
//! At size <= 4 and base length 4, no accepted integer needs a second byte.
#[path = "../../src/transfer/edges.rs"]
mod edges;
#[path = "../../src/transfer/extent.rs"]
mod extent;

fn spec(base: [u8; 4], bytes: &[u8], size: usize, budget: usize) -> Option<[u8; 4]> {
    let mut out = [0; 4];
    let (mut ip, mut at, mut count) = (0, 0, 0);
    while ip < bytes.len() {
        if count == budget {
            return None;
        }
        let tag = bytes[ip] as usize;
        let len = tag / 2;
        if len == 0 || len > size - at {
            return None;
        }
        ip += 1;
        if tag % 2 == 0 {
            for i in 0..len {
                out[at + i] = *bytes.get(ip + i)?;
            }
            ip += len;
        } else {
            let address = *bytes.get(ip)? as usize;
            ip += 1;
            let src = if address == 0 { at } else { address - 1 };
            for i in 0..len {
                out[at + i] = *base.get(src + i)?;
            }
        }
        count += 1;
        at += len;
    }
    (at == size).then_some(out)
}

#[kani::proof]
#[kani::unwind(7)]
fn full_program() {
    let base: [u8; 4] = kani::any();
    let input: [u8; 6] = kani::any();
    let (n, size, budget): (usize, usize, usize) = kani::any();
    kani::assume(n <= input.len() && size <= 4 && budget <= 3);
    let data = &input[..n];
    let mut out = [0; 4];
    let mut at = 0;
    let mut calls = 0;
    let parsed = edges::program(&base, data, size, budget, |span| {
        assert!(!span.is_empty() && at + span.len() <= size);
        for &b in span {
            out[at] = b;
            at += 1;
        }
        calls += 1;
        Ok(())
    });
    assert!(calls <= budget);
    assert!(parsed.is_err() || at == size);
    assert!(parsed.ok().map(|_| out) == spec(base, data, size, budget));
}
