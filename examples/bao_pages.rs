//! Synthetic interoperability CLI; not a network publisher.
use anyhow::{ensure, Result};
use std::path::PathBuf;
use wirefold::content::{
    bao_pages::{verify_page, verify_span, Publisher, MAX_SPAN_PROOF, PAGE},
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
        Some("prove-span") if args.len() == 6 => {
            let p = PathBuf::from(&args[2]);
            ensure!(
                std::fs::metadata(&p)?.len() <= 64 * 1024 * 1024,
                "input bound"
            );
            let data = std::fs::read(p)?;
            let start = args[3].parse()?;
            let len = args[4].parse()?;
            let publisher = Publisher::new(&data);
            let proof = publisher.encode_span(start, len)?;
            std::fs::write(&args[5], &proof)?;
            println!(
                "{}",
                serde_json::json!({"cid":publisher.cid().to_string(),
                "total":data.len(),"offset":start,"length":len,"proof_bytes":proof.len()})
            );
        }
        Some("verify-span") if args.len() == 8 => {
            let p = PathBuf::from(&args[6]);
            ensure!(
                std::fs::metadata(&p)?.len() <= MAX_SPAN_PROOF as u64,
                "proof bound"
            );
            let data = verify_span(
                parse_cid(&args[2])?,
                args[3].parse()?,
                args[4].parse()?,
                args[5].parse()?,
                &std::fs::read(p)?,
            )?;
            std::fs::write(&args[7], data)?;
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
                "usage: bao_pages fixture NEW_DIR [OFFSET] | verify CID TOTAL OFFSET PROOF OUTPUT | prove-span INPUT OFFSET LENGTH PROOF | verify-span CID TOTAL OFFSET LENGTH PROOF OUTPUT"
            )
        }
    }
    Ok(())
}
