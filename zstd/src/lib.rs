//! RFC 8878 Zstandard, one dictionary-free frame with a caller-supplied output bound.
//! No native libraries, I/O, unsafe code or allocation based on the window descriptor.
#![forbid(unsafe_code)]
mod checksum;
mod entropy;
use entropy::{Fse, Huffman, Reverse};
type R<T> = Result<T, &'static str>;
fn check(ok: bool) -> R<()> {
    if ok {
        Ok(())
    } else {
        Err("invalid or unsupported Zstandard frame")
    }
}
fn take<'a>(d: &mut &'a [u8], n: usize) -> R<&'a [u8]> {
    let (part, tail) = d.split_at_checked(n).ok_or("short Zstandard frame")?;
    *d = tail;
    Ok(part)
}
fn little(d: &mut &[u8], n: usize) -> R<u64> {
    let mut b = [0; 8];
    b[..n].copy_from_slice(take(d, n)?);
    Ok(u64::from_le_bytes(b))
}
fn num(d: &mut &[u8], n: usize) -> R<usize> {
    little(d, n)?.try_into().map_err(|_| "value too large")
}
struct Decoder {
    huff: Huffman,
    tables: [Fse; 3],
    repeat: [usize; 3],
    window: usize,
}
const LL: &[i16] = &[
    4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1, 1, 1,
    -1, -1, -1, -1,
];
const ML: &[i16] = &[
    1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1,
];
const OF: &[i16] = &[
    1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1,
];
fn length(r: &mut Reverse, code: usize, literal: bool) -> R<usize> {
    let (threshold, offset) = if literal { (16, 0) } else { (32, 3) };
    if code < threshold {
        return Ok(code + offset);
    }
    let k = code - threshold;
    let (base, n) = if k < 9 {
        (
            [16, 18, 20, 22, 24, 28, 32, 40, 48][k] + threshold - 16 + offset,
            [1, 1, 1, 1, 2, 2, 3, 3, 4][k],
        )
    } else if !literal && k <= 10 {
        if k == 9 {
            (83, 4)
        } else {
            (99, 5)
        }
    } else {
        let n = if literal { k - 3 } else { k - 4 };
        ((1usize << n) + offset, n)
    };
    Ok(base + r.read(n)?)
}
impl Decoder {
    fn literals(&mut self, d: &mut &[u8], max: usize) -> R<Vec<u8>> {
        let h = num(d, 1)?;
        let form = (h >> 2) & 3;
        let kind = h & 3;
        if kind < 2 {
            let size = match form {
                1 => (h >> 4) + (num(d, 1)? << 4),
                3 => (h >> 4) + (num(d, 2)? << 4),
                _ => h >> 3,
            };
            check(size <= max)?;
            return if kind == 0 {
                Ok(take(d, size)?.to_vec())
            } else {
                Ok(vec![num(d, 1)? as u8; size])
            };
        }
        let n = [10, 10, 14, 18][form];
        let header = (h >> 4) as u64 | (little(d, (2 * n - 4) / 8)? << 4);
        let size = (header & ((1 << n) - 1)) as usize;
        check(size <= max)?;
        let mut payload = take(d, (header >> n) as usize)?;
        if kind == 2 {
            self.huff = Huffman::parse(&mut payload)?
        }
        let mut out = Vec::with_capacity(size);
        if form == 0 {
            self.huff.decode(payload, size, &mut out)?
        } else {
            let lengths = [
                num(&mut payload, 2)?,
                num(&mut payload, 2)?,
                num(&mut payload, 2)?,
            ];
            let step = size.div_ceil(4);
            check(step * 3 <= size)?;
            for len in lengths {
                self.huff.decode(take(&mut payload, len)?, step, &mut out)?
            }
            self.huff.decode(payload, size - step * 3, &mut out)?
        }
        Ok(out)
    }
    fn distance(&mut self, value: usize, literal: usize) -> R<usize> {
        let [a, b, c] = self.repeat;
        let n = if value > 3 {
            value - 3
        } else {
            match value + usize::from(literal == 0) {
                1 => return Ok(a),
                2 => {
                    self.repeat = [b, a, c];
                    return Ok(b);
                }
                3 => c,
                _ => a.checked_sub(1).ok_or("repeat offset")?,
            }
        };
        self.repeat = [n, a, b];
        Ok(n)
    }
    fn compressed(&mut self, mut d: &[u8], out: &mut Vec<u8>, cap: usize) -> R<()> {
        let buf = self.literals(&mut d, cap - out.len())?;
        let mut literals = buf.as_slice();
        let count = match num(&mut d, 1)? {
            0 => {
                check(d.is_empty())?;
                out.extend(buf);
                return Ok(());
            }
            255 => num(&mut d, 2)? + 0x7f00,
            x if x >= 128 => ((x - 128) << 8) + num(&mut d, 1)?,
            x => x,
        };
        let flags = num(&mut d, 1)?;
        check(flags & 3 == 0 && count > 0 && count <= (cap - out.len()) / 3)?;
        for (i, table) in self.tables.iter_mut().enumerate() {
            let max = [35, 31, 52][i];
            *table = match (flags >> (6 - 2 * i)) & 3 {
                0 => Fse::build([LL, OF, ML][i], [6, 5, 6][i])?,
                1 => {
                    let code = num(&mut d, 1)?;
                    check(code <= max)?;
                    Fse::constant(code)
                }
                2 => Fse::parse(&mut d, [9, 8, 9][i], max)?,
                _ => {
                    check(!table.rows.is_empty())?;
                    continue;
                }
            }
        }
        let mut r = Reverse::new(d)?;
        let mut s = [0; 3];
        for (x, t) in s.iter_mut().zip(&self.tables) {
            *x = r.read(t.log)?
        }
        for i in 0..count {
            let [l, o, m] = std::array::from_fn(|j| self.tables[j].rows[s[j]]);
            let raw = (1usize << o.symbol) + r.read(o.symbol)?;
            let n = length(&mut r, m.symbol, false)?;
            let k = length(&mut r, l.symbol, true)?;
            let dist = self.distance(raw, k)?;
            check(k + n <= cap - out.len() && dist > 0 && dist <= self.window)?;
            out.extend_from_slice(take(&mut literals, k)?);
            check(dist <= out.len())?;
            let base = out.len() - dist;
            let mut left = n;
            while left > 0 {
                let len = left.min(out.len() - base);
                out.extend_from_within(base..base + len);
                left -= len
            }
            if i + 1 < count {
                s[0] = l.next(&mut r)?;
                s[2] = m.next(&mut r)?;
                s[1] = o.next(&mut r)?
            }
        }
        check(r.left == 0 && literals.len() <= cap - out.len())?;
        out.extend_from_slice(literals);
        Ok(())
    }
}
/// Decode exactly one standard frame. Reject dictionaries, trailing data,
/// bad content checksums and outputs exceeding the supplied byte limit.
pub fn decode(mut data: &[u8], limit: usize) -> R<Vec<u8>> {
    let d = &mut data;
    check(num(d, 4)? == 0xfd2fb528)?;
    let flags = num(d, 1)?;
    check(flags & 8 == 0)?;
    let single = flags & 32 != 0;
    let mut window = 0;
    if !single {
        let desc = num(d, 1)?;
        let base = 1u64 << (10 + (desc >> 3));
        window = usize::try_from(base + base / 8 * (desc & 7) as u64).unwrap_or(usize::MAX)
    }
    check(num(d, [0, 1, 2, 4][flags & 3])? == 0)?;
    let n = [usize::from(single), 2, 4, 8][flags >> 6];
    let declared = num(d, n)? + if n == 2 { 256 } else { 0 };
    check(declared <= limit)?;
    if single {
        window = declared
    }
    let mut state = Decoder {
        huff: Huffman::default(),
        tables: Default::default(),
        repeat: [1, 4, 8],
        window,
    };
    let max = if n > 0 { declared } else { limit };
    let block = window.min(131072);
    let mut out = Vec::new();
    loop {
        let h = num(d, 3)?;
        let len = h >> 3;
        check(len <= block)?;
        let cap = max.min(out.len().saturating_add(block));
        match (h >> 1) & 3 {
            0 => {
                check(len <= cap - out.len())?;
                out.extend_from_slice(take(d, len)?)
            }
            1 => {
                check(len <= cap - out.len())?;
                out.resize(out.len() + len, num(d, 1)? as u8)
            }
            2 => state.compressed(take(d, len)?, &mut out, cap)?,
            _ => return Err("reserved block"),
        }
        if h & 1 != 0 {
            break;
        }
    }
    check(n == 0 || out.len() == declared)?;
    if flags & 4 != 0 {
        check(num(d, 4)? == checksum::low32(&out) as usize)?
    }
    check(d.is_empty())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_frames() {
        let r = include_bytes!("../ramp.zst");
        assert_eq!(
            decode(r, 1000).unwrap(),
            (0..1000).map(|i| (i % 73) as u8).collect::<Vec<_>>()
        );
        let w = include_bytes!("../weights.zst");
        assert_eq!(
            decode(w, 9000).unwrap(),
            (0..9000)
                .map(|i| ((i * i / 17) % 11) as u8)
                .collect::<Vec<_>>()
        );
        let mut bad = *w;
        *bad.last_mut().unwrap() ^= 1;
        assert!(decode(&bad, 9000).is_err())
    }
    #[test]
    fn hostile_frames() {
        for (d, n) in [
            (include_bytes!("../ramp.zst").as_slice(), 1000),
            (include_bytes!("../weights.zst").as_slice(), 9000),
        ] {
            for i in 0..d.len() {
                assert!(decode(&d[..i], n).is_err());
                let mut bad = d.to_vec();
                bad[i] ^= 255;
                if let Ok(v) = decode(&bad, n) {
                    assert!(v.len() <= n)
                }
            }
            assert!(decode(d, n - 1).is_err());
            let mut extra = d.to_vec();
            extra.push(0);
            assert!(decode(&extra, n).is_err())
        }
    }
}
