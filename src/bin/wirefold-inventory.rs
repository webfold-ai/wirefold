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
    read_file(fs::File::open(path)?, max)
}
fn read_file(mut f: fs::File, max: u64) -> Result<Vec<u8>> {
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > max {
        return Err("not a regular file within bound".into());
    }
    // Allocate once. Detect shrinkage or growth without doubling the buffer
    // at the exact limit to read a single overflow byte.
    let mut bytes = vec![0; usize::try_from(meta.len())?];
    f.read_exact(&mut bytes)?;
    if f.read(&mut [0])? != 0 {
        return Err("file length changed".into());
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
// The packed representation is just the canonical concatenation of existing
// content-addressed bucket bytes. The trusted manifest fixes every boundary
// and digest; the transport additionally pins the complete object's SHA-256.
const MAX_PACK: u64 = 2_000_000 * 32;

fn pack_plan(index: &Index) -> Result<(Vec<(Id, u64)>, u64)> {
    let plan = Index::default().remote_plan(index);
    let total: u64 = plan.iter().map(|(_, n)| n).sum();
    if total > MAX_PACK {
        return Err("packed inventory exceeds bound".into());
    }
    Ok((plan, total))
}

fn check_pack<'a>(index: &Index, data: &'a [u8]) -> Result<Vec<(Id, &'a [u8])>> {
    let (plan, total) = pack_plan(index)?;
    if data.len() as u64 != total {
        return Err("packed inventory extent mismatch".into());
    }
    let mut rest = data;
    let mut buckets = Vec::with_capacity(plan.len());
    for (id, n) in plan {
        let (bytes, tail) = rest.split_at(n as usize);
        if sha256(bytes) != id {
            return Err("packed bucket digest mismatch".into());
        }
        buckets.push((id, bytes));
        rest = tail;
    }
    Ok(buckets)
}

fn pack(dir: &Path, pin: &str, output: &Path) -> Result<()> {
    let index = open(dir, pin)?;
    let (plan, total) = pack_plan(&index)?;
    let mut data = Vec::with_capacity(total as usize);
    for (id, size) in plan {
        let b = read_bounded(&dir.join(hex(id)), size)?;
        if b.len() as u64 != size || sha256(&b) != id {
            return Err("packed source bucket mismatch".into());
        }
        data.extend_from_slice(&b);
    }
    write_new(output, &data)?;
    println!("{} {}", hex(sha256(&data)), total);
    Ok(())
}

fn unpack(local: &Path, lp: &str, remote: &Path, rp: &str, input: &Path, pin: &str) -> Result<()> {
    let a = open(local, lp)?;
    let b = open(remote, rp)?;
    let data = read_bounded(input, MAX_PACK)?;
    if sha256(&data) != parse(pin)? {
        return Err("packed object digest mismatch".into());
    }
    let buckets = check_pack(&b, &data)?;
    let needed = a.remote_plan(&b);
    // Verify the entire pack before writing any files; only materialize the
    // changed buckets needed by the existing exact-difference path.
    for (id, bytes) in buckets {
        if needed.iter().any(|(n, _)| *n == id) {
            write_new(&remote.join(hex(id)), bytes)?;
        }
    }
    Ok(())
}

#[cfg(feature = "fastcdc-transfer")]
fn chunk_plan(input: &Path) -> Result<()> {
    let data = read_bounded(input, wirefold::transfer::MAX_BYTES as u64)?;
    writeln!(
        io::stdout().lock(),
        "{}",
        serde_json::to_string(&wirefold::transfer::plan(&data)?)?
    )?;
    Ok(())
}

#[cfg(feature = "fastcdc-transfer")]
fn delta_pack(base: &Path, target: &Path, dir: &Path) -> Result<()> {
    let old = read_bounded(base, wirefold::transfer::MAX_BYTES as u64)?;
    let new = read_bounded(target, wirefold::transfer::MAX_BYTES as u64)?;
    match std::env::var_os("WIREFOLD_DELTA_FORMAT").as_deref() {
        Some(v) if v == "v1" => {}
        None => return compact_pack(&old, &new, dir, false),
        Some(v) if v == "v2" => return compact_pack(&old, &new, dir, false),
        Some(v) if v == "v3" => return compact_pack(&old, &new, dir, true),
        _ => return Err("WIREFOLD_DELTA_FORMAT must be v1, v2 or v3".into()),
    }
    let (plan, literals) = wirefold::transfer::delta(&old, &new)?;
    let manifest = serde_json::to_vec(&plan)?;
    wirefold::transfer::verify_pack(&old, &new, &plan, &literals)?;
    fs::create_dir(dir)?;
    for (id, data) in literals {
        write_new(&dir.join(hex(id)), data)?;
    }
    // The manifest is the only commit marker. Persist both the directory
    // entry and all its literals before making that marker visible.
    fs::File::open(parent_of(dir))?.sync_all()?;
    fs::File::open(dir)?.sync_all()?;
    publish_new(&dir.join("manifest"), &manifest)?;
    writeln!(io::stdout().lock(), "{}", hex(sha256(&manifest)))
        .map_err(|e| format!("pack published, pin delivery failed: {e}"))?;
    Ok(())
}

#[cfg(feature = "fastcdc-transfer")]
fn compact_pack(base: &[u8], target: &[u8], dir: &Path, compress: bool) -> Result<()> {
    use wirefold::transfer::compact;
    let packet = if compress {
        compact::encode_dense(base, target)?
    } else {
        compact::encode(base, target)?
    };
    let pin = packet.pin();
    fs::create_dir(dir)?;
    fs::File::open(parent_of(dir))?.sync_all()?;
    let (prefix, body) = packet.parts();
    publish_parts(&dir.join("manifest"), prefix, body)?;
    writeln!(io::stdout().lock(), "{}", hex(pin))
        .map_err(|e| format!("pack published, pin delivery failed: {e}"))?;
    Ok(())
}

#[cfg(feature = "fastcdc-transfer")]
fn delta_apply(
    base: &Path,
    dir: &Path,
    pin: &str,
    bp: &str,
    tp: &str,
    output: &Path,
) -> Result<()> {
    let old = read_bounded(base, wirefold::transfer::MAX_BYTES as u64)?;
    use wirefold::transfer::{compact, MAX_BYTES};
    let path = dir.join("manifest");
    let mut prefix = [0; 5];
    use std::io::Seek;
    let mut file = fs::File::open(&path)?;
    if !file.metadata()?.is_file() {
        return Err("not a regular manifest".into());
    }
    file.read_exact(&mut prefix)?;
    file.rewind()?;
    let max = if &prefix == compact::RAW {
        MAX_BYTES + compact::RAW.len()
    } else {
        2 * 1024 * 1024
    };
    let manifest = read_file(file, max as u64)?;
    if !manifest.starts_with(&prefix) {
        return Err("manifest changed".into());
    }
    if manifest.starts_with(b"WFD2") || manifest.starts_with(b"WFD3") {
        let pins = [parse(pin)?, parse(bp)?, parse(tp)?];
        return publish_with_staging(output, |file| {
            compact::decode_to_stage(&old, &manifest, pins, file).map_err(io::Error::other)
        });
    }
    if manifest.len() > 2 * 1024 * 1024 {
        return Err("legacy manifest bound".into());
    }
    if sha256(&manifest) != parse(pin)? {
        return Err("delta manifest pin".into());
    }
    let plan = serde_json::from_slice(&manifest)?;
    let bytes = wirefold::transfer::apply(
        &old,
        &plan,
        parse(bp)?,
        parse(tp)?,
        wirefold::transfer::MAX_BYTES,
        |id, len| read_bounded(&dir.join(hex(id)), len as u64).map_err(|e| anyhow::anyhow!("{e}")),
    )?;
    publish_new(output, &bytes)
}

#[cfg(feature = "fastcdc-transfer")]
fn parent_of(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

// Requires a trusted, stable parent on a filesystem supporting hard links.
// No code after the successful link removes or replaces the destination.
#[cfg(feature = "fastcdc-transfer")]
fn publish_new(output: &Path, bytes: &[u8]) -> Result<()> {
    publish_parts(output, &[], bytes)
}

#[cfg(feature = "fastcdc-transfer")]
fn publish_parts(output: &Path, prefix: &[u8], bytes: &[u8]) -> Result<()> {
    publish_with_staging(output, |file| {
        file.write_all(prefix)?;
        file.write_all(bytes)
    })
}

#[cfg(feature = "fastcdc-transfer")]
fn publish_with_staging(
    output: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<()> {
    let parent = parent_of(output);
    let directory = fs::File::open(parent)?;
    let mut temporary = None;
    for attempt in 0..100 {
        let path = parent.join(format!(".wirefold-delta-{}-{attempt}", std::process::id()));
        if path.file_name() == output.file_name() {
            continue;
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => {
                temporary = Some((path, file));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    use wirefold::transfer::edges::{publish, PublicationError::*};
    let (path, file) = temporary.ok_or("temporary file collision")?;
    match publish(
        file,
        write,
        |f| f.sync_all(),
        || fs::hard_link(&path, output),
        || fs::remove_file(&path),
        || directory.sync_all(),
    ) {
        Ok(()) => Ok(()),
        Err(Unpublished(e)) => Err(e.into()),
        Err(Durability(e)) => Err(format!("published, durability unknown: {e}").into()),
        Err(Cleanup(e)) => Err(format!("published, temporary cleanup failed: {e}").into()),
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    match args.as_slice() {
        #[cfg(feature = "fastcdc-transfer")]
        [_,cmd,input] if cmd=="chunk-plan" => chunk_plan(Path::new(input)),
        #[cfg(feature = "fastcdc-transfer")]
        [_,cmd,base,target,dir] if cmd=="delta-pack" => delta_pack(Path::new(base),Path::new(target),Path::new(dir)),
        #[cfg(feature = "fastcdc-transfer")]
        [_,cmd,base,dir,pin,bp,tp,out] if cmd=="delta-apply" => delta_apply(Path::new(base),Path::new(dir),pin,bp,tp,Path::new(out)),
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
        [_,cmd,dir,pin,output] if cmd=="pack" => pack(Path::new(dir),pin,Path::new(output)),
        [_,cmd,dir,pin,input] if cmd=="pack-check" => {
            let index=open(Path::new(dir),pin)?;
            let data=read_bounded(Path::new(input),MAX_PACK)?;
            check_pack(&index,&data)?;
            println!("{} {}",hex(sha256(&data)),data.len());
            Ok(())
        }
        [_,cmd,dir,pin] if cmd=="pack-size" => {
            println!("{}",pack_plan(&open(Path::new(dir),pin)?)?.1);
            Ok(())
        }
        [_,cmd,a,ap,b,bp,input,pin] if cmd=="unpack" => unpack(Path::new(a),ap,Path::new(b),bp,Path::new(input),pin),
        _=>Err("usage: wirefold-inventory build NEW_DIR < SHA256_LINES | diff LEFT LEFT_PIN RIGHT RIGHT_PIN | plan LEFT LEFT_PIN RIGHT RIGHT_PIN | check DIR PIN | pack DIR PIN OUT | pack-check DIR PIN INPUT | pack-size DIR PIN | unpack LEFT LEFT_PIN RIGHT RIGHT_PIN PACK PACK_PIN | (--features fastcdc-transfer) chunk-plan FILE | delta-pack BASE TARGET NEW_DIR | delta-apply BASE DIR MANIFEST_PIN BASE_PIN TARGET_PIN OUT".into())
    }
}
