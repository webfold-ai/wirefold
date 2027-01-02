//! Local codec adapter for consumers on earlier Wirefold tags. No network access.
use anyhow::{ensure, Result};
use std::io::{self, Read, Write};
use wirefold::content::{parse_cid, projection, MAX_BLOCK};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    ensure!(
        matches!(args.len(), 5 | 6),
        "pack/open SCOPE SOURCE RECIPE COUNT [ROOT]"
    );
    let ctx = projection::Context::new(&args[1], &args[2], &args[3], args[4].parse()?)?;
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_BLOCK as u64 + 1)
        .read_to_end(&mut input)?;
    ensure!(input.len() <= MAX_BLOCK, "checkpoint limit");
    let mut stdout = io::stdout().lock();
    match (args[0].as_str(), args.len()) {
        ("pack", 5) => {
            let value: serde_json::Value = serde_json::from_slice(&input)?;
            let (cid, bytes) = projection::seal(ctx, &value)?;
            writeln!(stdout, "{cid}")?;
            stdout.write_all(&bytes)?;
        }
        ("open", 6) => {
            let state: serde_json::Value = projection::open(parse_cid(&args[5])?, &input, ctx)?;
            let bytes = serde_json::to_vec(&state)?;
            ensure!(bytes.len() <= MAX_BLOCK, "expanded checkpoint limit");
            stdout.write_all(&bytes)?;
        }
        _ => anyhow::bail!("expected pack or open with root"),
    }
    Ok(())
}
