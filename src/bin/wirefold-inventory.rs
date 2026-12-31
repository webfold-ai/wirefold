//! Native filesystem adapter. The externally pinned root is the authority.
use apeiron::crypto::sha256::sha256;
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    path::Path,
    time::Instant,
};
use wirefold::reconcile::{Error, Id, Index};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn hex(id: Id) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
fn parse(s: &str) -> Result<Id> {
    if s.len() != 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("invalid lowercase SHA-256".into());
    }
    let mut id = [0; 32];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)?;
    }
    Ok(id)
}
fn read_bounded(path: &Path, max: u64) -> Result<Vec<u8>> {
    let f = fs::File::open(path)?;
    if !f.metadata()?.is_file() {
        return Err("not regular file".into());
    }
    let mut bytes = Vec::new();
    f.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err("object exceeds bound".into());
    }
    Ok(bytes)
}
fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}
fn build(dir: &Path) -> Result<()> {
    let mut ids = Vec::new();
    let mut input = io::stdin().lock();
    loop {
        let mut line = Vec::with_capacity(65);
        let n = input.by_ref().take(66).read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        ids.push(parse(std::str::from_utf8(&line)?)?);
        if ids.len() > 2_000_000 {
            return Err("inventory bound".into());
        }
    }
    ids.sort_unstable();
    ids.dedup();
    fs::create_dir(dir)?;
    let mut index = Index::default();
    let mut remaining = ids.as_slice();
    while let Some(first) = remaining.first() {
        let b = first[0];
        let n = remaining.partition_point(|id| id[0] == b);
        if let Some(obj) = index
            .replace(b, remaining[..n].to_vec())
            .map_err(|e| format!("{e:?}"))?
        {
            write_new(&dir.join(hex(obj.digest)), &obj.bytes)?;
        }
        remaining = &remaining[n..];
    }
    let manifest = index.manifest();
    write_new(&dir.join("manifest.pending"), &manifest)?;
    fs::rename(dir.join("manifest.pending"), dir.join("manifest"))?;
    fs::File::open(dir)?.sync_all()?;
    println!("{}", hex(sha256(&manifest)));
    Ok(())
}
fn open(dir: &Path, pin: &str) -> Result<Index> {
    Index::open(&read_bounded(&dir.join("manifest"), 18440)?, parse(pin)?)
        .map_err(|e| format!("{e:?}").into())
}
fn diff(a: &Path, ap: &str, b: &Path, bp: &str) -> Result<()> {
    let start = Instant::now();
    let mut x = open(a, ap)?;
    let mut y = open(b, bp)?;
    let mut reads = 0;
    let mut bytes = 0;
    let mut remote_reads = 0;
    let mut remote_bytes = 0;
    let (local, remote) = x
        .difference(
            &mut y,
            |id| {
                let v = read_bounded(&a.join(hex(id)), 32 * 1048576).map_err(|_| Error::Missing)?;
                reads += 1;
                bytes += v.len();
                Ok(v)
            },
            |id| {
                let v = read_bounded(&b.join(hex(id)), 32 * 1048576).map_err(|_| Error::Missing)?;
                remote_reads += 1;
                remote_bytes += v.len();
                Ok(v)
            },
        )
        .map_err(|e| format!("{e:?}"))?;
    eprintln!(
        "manifest_reads=2 manifest_bytes=36880 bucket_reads={} bucket_bytes={} elapsed_us={}",
        reads + remote_reads,
        bytes + remote_bytes,
        start.elapsed().as_micros()
    );
    for id in local {
        println!("local-only {}", hex(id));
    }
    for id in remote {
        println!("remote-only {}", hex(id));
    }
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    match args.as_slice() {
        [_,cmd,dir] if cmd=="build" => build(Path::new(dir)),
        [_,cmd,a,ap,b,bp] if cmd=="diff" => diff(Path::new(a),ap,Path::new(b),bp),
        [_,cmd,dir,pin] if cmd=="check" => {
            open(Path::new(dir),pin)?;
            println!("{pin}");
            Ok(())
        }
        [_,cmd,a,ap,b,bp] if cmd=="plan" => {
            let x=open(Path::new(a),ap)?; let y=open(Path::new(b),bp)?;
            for (id,size) in x.remote_plan(&y) { println!("{} {}",hex(id),size); }
            Ok(())
        }
        _=>Err("usage: wirefold-inventory build NEW_DIR < SHA256_LINES | diff LEFT LEFT_PIN RIGHT RIGHT_PIN | plan LEFT LEFT_PIN RIGHT RIGHT_PIN | check DIR PIN".into())
    }
}
