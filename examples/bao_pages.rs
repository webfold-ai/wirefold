//! Synthetic interoperability CLI; not a network publisher.
use anyhow::{ensure, Result};
use std::path::PathBuf;
use wirefold::content::{
    bao_pages::{verify_page, Publisher, PAGE},
    parse_cid,
};
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("fixture") if args.len() == 3 || args.len() == 4 => {
            let dir = PathBuf::from(&args[2]);
            std::fs::create_dir(&dir)?;
            // Larger than the existing bounded full-object RASL endpoint.
            let data: Vec<u8> = (0..(PAGE * 80 + 17))
                .map(|i| ((i * 17 + i / 1024) % 251) as u8)
                .collect();
            let publisher = Publisher::new(&data);
            let offset = args
                .get(3)
                .map(|v| v.parse())
                .transpose()?
                .unwrap_or(PAGE * 42);
            std::fs::write(dir.join("proof"), publisher.encode_page(offset)?)?;
            std::fs::write(
                dir.join("expected"),
                &data[offset as usize..((offset + PAGE).min(data.len() as u64)) as usize],
            )?;
            println!(
                "{}",
                serde_json::json!({"cid":publisher.cid().to_string(),"total":data.len(),"offset":offset})
            );
        }
        Some("verify") if args.len() == 7 => {
            let p = PathBuf::from(&args[5]);
            ensure!(std::fs::metadata(&p)?.len() <= 131072, "proof bound");
            let data = verify_page(
                parse_cid(&args[2])?,
                args[3].parse()?,
                args[4].parse()?,
                &std::fs::read(&p)?,
            )?;
            std::fs::write(&args[6], data)?;
        }
        _ => {
            anyhow::bail!(
                "usage: bao_pages fixture NEW_DIR [OFFSET] | verify CID TOTAL OFFSET PROOF OUTPUT"
            )
        }
    }
    Ok(())
}
