//! Synthetic interoperability receipt generator, no production data or network.
use std::{collections::BTreeMap, path::PathBuf};
use wirefold::content::{self as cas, car, masl, Value};
#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or_else(|| anyhow::anyhow!("usage: content_addressing NEW_DIRECTORY"))?,
    );
    std::fs::create_dir(&dir)?;
    let bytes = b"wirefold synthetic DNS evidence".to_vec();
    let cid = cas::dasl(&bytes);
    let (root, metadata) = masl::single(
        cid,
        BTreeMap::from([(
            "content-type".into(),
            Value::Text("application/octet-stream".into()),
        )]),
    )?;
    let archive = car::encode(
        &[root],
        &[
            car::Block {
                cid: root,
                bytes: metadata.clone(),
            },
            car::Block {
                cid,
                bytes: bytes.clone(),
            },
        ],
    )
    .await?;
    let archive_cid = cas::dasl(&archive);
    std::fs::write(dir.join("raw"), &bytes)?;
    std::fs::write(dir.join("masl"), &metadata)?;
    std::fs::write(dir.join("car"), &archive)?;
    println!(
        "{}",
        serde_json::json!({"raw":cid.to_string(),"masl":root.to_string(),"car":archive_cid.to_string(),"bdasl":cas::bdasl(&bytes).to_string()})
    );
    Ok(())
}
