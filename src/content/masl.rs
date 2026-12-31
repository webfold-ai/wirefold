//! MASL single-resource and bundle lookup; no header reflection or rendering.
use super::{decode_drisl, encode_drisl, verify, Cid, Codec, Value};
use anyhow::{ensure, Result};
use std::collections::BTreeMap;
/// Construct a single-resource document retaining arbitrary metadata.
pub fn single(src: Cid, mut metadata: BTreeMap<String, Value>) -> Result<(Cid, Vec<u8>)> {
    ensure!(
        !metadata.contains_key("resources"),
        "single mode conflicts with bundle"
    );
    metadata.insert("src".into(), Value::Cid(src));
    encode_drisl(&Value::Map(metadata))
}
/// Construct a bundle from path/resource metadata objects.
pub fn bundle(
    resources: BTreeMap<String, Value>,
    mut metadata: BTreeMap<String, Value>,
) -> Result<(Cid, Vec<u8>)> {
    for (path, resource) in &resources {
        validate_path(path)?;
        resource_cid(resource)?;
    }
    metadata.remove("src");
    metadata.insert("resources".into(), Value::Map(resources));
    encode_drisl(&Value::Map(metadata))
}
fn validate_path(path: &str) -> Result<()> {
    ensure!(
        path.starts_with('/')
            && !path.contains(['?', '#', '\\'])
            && !path.chars().any(char::is_control),
        "not a MASL pathname"
    );
    Ok(())
}
fn map(v: &Value) -> Result<&BTreeMap<String, Value>> {
    if let Value::Map(m) = v {
        Ok(m)
    } else {
        anyhow::bail!("metadata must be map")
    }
}
fn resource_cid(v: &Value) -> Result<Cid> {
    if let Some(Value::Cid(cid)) = map(v)?.get("src") {
        ensure!(cid.as_bytes().len() == 36, "invalid link");
        Ok(*cid)
    } else {
        anyhow::bail!("missing src link")
    }
}
/// Resolve exact bundle pathname (query ignored) or the single src path "/".
/// The caller supplies an independently trusted metadata root.
pub fn resolve(root: Cid, bytes: &[u8], path: &str) -> Result<Option<Cid>> {
    ensure!(root.codec() == Codec::Drisl, "metadata CID codec");
    verify(root, bytes)?;
    let value = decode_drisl(bytes)?;
    let m = map(&value)?;
    let pathname = path.split(['?', '#']).next().unwrap_or("");
    validate_path(pathname)?;
    if let Some(resources) = m.get("resources") {
        let resources = map(resources)?;
        for (p, r) in resources {
            validate_path(p)?;
            resource_cid(r)?;
        }
        return resources.get(pathname).map(resource_cid).transpose();
    }
    if pathname == "/" {
        return Ok(Some(resource_cid(&value)?));
    }
    Ok(None)
}
