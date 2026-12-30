//! RFC 8878 section 4. Distribution descriptions run forwards. Coded
//! streams run backwards from a one-bit end marker.
use super::*;

fn bits(d: &[u8], pos: usize, n: usize) -> R<usize> {
    let mut x = 0u64;
    for (j, b) in d
        .get(pos / 8..)
        .ok_or("bit position")?
        .iter()
        .take((n + pos % 8).div_ceil(8))
        .enumerate()
    {
        x |= (*b as u64) << (8 * j)
    }
    Ok(((x >> (pos % 8)) & ((1u64 << n) - 1)) as usize)
}
pub struct Reverse<'a> {
    data: &'a [u8],
    pub left: usize,
}
impl<'a> Reverse<'a> {
    pub fn new(data: &'a [u8]) -> R<Self> {
        let b = *data.last().ok_or("empty stream")?;
        check(b != 0)?;
        Ok(Self {
            data,
            left: (data.len() - 1) * 8 + b.ilog2() as usize,
        })
    }
    pub fn read(&mut self, n: usize) -> R<usize> {
        self.left = self.left.checked_sub(n).ok_or("short bitstream")?;
        bits(self.data, self.left, n)
    }
}
#[derive(Clone, Copy, Default)]
pub struct Entry {
    pub symbol: usize,
    base: usize,
    width: usize,
}
impl Entry {
    pub fn next(self, r: &mut Reverse) -> R<usize> {
        Ok(self.base + r.read(self.width)?)
    }
}
#[derive(Default)]
pub struct Fse {
    pub log: usize,
    pub rows: Vec<Entry>,
}
impl Fse {
    pub fn constant(symbol: usize) -> Self {
        Self {
            log: 0,
            rows: vec![Entry {
                symbol,
                ..Entry::default()
            }],
        }
    }
    pub fn build(freq: &[i16], log: usize) -> R<Self> {
        let size = 1 << log;
        check(
            freq.iter()
                .map(|v| v.unsigned_abs() as usize)
                .sum::<usize>()
                == size
                && freq.iter().filter(|&&v| v != 0).count() > 1,
        )?;
        let mut rows = vec![Entry::default(); size];
        let mut end = size;
        let mut counts = Vec::new();
        for (symbol, &v) in freq.iter().enumerate() {
            if v < 0 {
                end -= 1;
                rows[end].symbol = symbol
            }
            counts.push(v.unsigned_abs() as usize)
        }
        let mut pos = 0;
        for (symbol, &v) in freq.iter().enumerate() {
            for _ in 0..v {
                rows[pos].symbol = symbol;
                loop {
                    pos = (pos + size / 2 + size / 8 + 3) & (size - 1);
                    if pos < end {
                        break;
                    }
                }
            }
        }
        check(pos == 0)?;
        for r in &mut rows {
            let next = &mut counts[r.symbol];
            check(*next > 0)?;
            r.width = log - next.ilog2() as usize;
            r.base = (*next << r.width) - size;
            *next += 1;
        }
        Ok(Self { log, rows })
    }
    pub fn parse(d: &mut &[u8], max_log: usize, max_symbol: usize) -> R<Self> {
        let log = 5 + bits(d, 0, 4)?;
        check(log <= max_log)?;
        let mut left = 1usize << log;
        let mut p = 4;
        let mut freq = Vec::new();
        while left != 0 {
            check(freq.len() <= max_symbol)?;
            let n = (left + 1).ilog2() as usize;
            let cut = (2 << n) - left - 2;
            let mut value = bits(d, p, n)?;
            p += n;
            if value >= cut {
                if bits(d, p, 1)? != 0 {
                    value += (1 << n) - cut
                }
                p += 1
            }
            let f = value as i16 - 1;
            left = left
                .checked_sub(f.unsigned_abs() as usize)
                .ok_or("probability")?;
            freq.push(f);
            if f == 0 {
                loop {
                    let zeros = bits(d, p, 2)?;
                    p += 2;
                    check(freq.len() + zeros <= max_symbol + 1)?;
                    freq.resize(freq.len() + zeros, 0);
                    if zeros < 3 {
                        break;
                    }
                }
            }
        }
        take(d, p.div_ceil(8))?;
        Self::build(&freq, log)
    }
}
fn weights(d: &mut &[u8]) -> R<Vec<usize>> {
    let head = num(d, 1)?;
    if head >= 128 {
        let count = head - 127;
        let packed = take(d, count.div_ceil(2))?;
        return Ok((0..count)
            .map(|i| ((packed[i / 2] >> (4 * (1 - i % 2))) & 15) as usize)
            .collect());
    }
    let mut encoded = take(d, head)?;
    let table = Fse::parse(&mut encoded, 6, 11)?;
    let mut r = Reverse::new(encoded)?;
    let mut state = [r.read(table.log)?, r.read(table.log)?];
    let mut w = Vec::new();
    loop {
        let i = w.len() % 2;
        let e = table.rows[state[i]];
        w.push(e.symbol);
        check(w.len() < 255)?;
        if r.left < e.width {
            w.push(table.rows[state[1 - i]].symbol);
            break;
        }
        state[i] = e.next(&mut r)?;
    }
    Ok(w)
}
#[derive(Default)]
pub struct Huffman {
    log: usize,
    table: Vec<(u8, usize)>,
}
impl Huffman {
    pub fn parse(d: &mut &[u8]) -> R<Self> {
        let mut w = weights(d)?;
        check(w.iter().all(|&n| n <= 11))?;
        let total = w.iter().map(|n| (1usize << n) >> 1).sum::<usize>();
        check(total > 0 && total < 2048)?;
        let log = total.ilog2() as usize + 1;
        let last = (1usize << log) - total;
        check(last.is_power_of_two())?;
        w.push(last.ilog2() as usize + 1);
        check(w.contains(&1))?;
        let mut table = Vec::with_capacity(1 << log);
        for weight in 1..=log {
            for (i, &n) in w.iter().enumerate() {
                if n == weight {
                    table.resize(table.len() + (1 << (n - 1)), (i as u8, log + 1 - n))
                }
            }
        }
        check(table.len() == 1 << log)?;
        Ok(Self { log, table })
    }
    pub fn decode(&self, d: &[u8], n: usize, out: &mut Vec<u8>) -> R<()> {
        check(self.log != 0)?;
        let mut r = Reverse::new(d)?;
        for _ in 0..n {
            let n = r.left.min(self.log);
            let idx = bits(d, r.left - n, n)? << (self.log - n);
            let (v, len) = self.table[idx];
            r.read(len)?;
            out.push(v)
        }
        check(r.left == 0)
    }
}
