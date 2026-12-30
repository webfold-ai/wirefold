# Content addressing

Opt in with `wirefold = { ..., features = ["content-addressing"] }`. The default codec and the existing 16-byte `ContentId` format are unchanged. The new `wirefold::content` module implements a bounded interoperability profile using pinned upstream `dasl` and `iroh-car` crates.

| Format | Functionality |
| --- | --- |
| DASL | Full raw SHA-256 CID construction and verification |
| BDASL | BLAKE3 CIDs and whole-object streaming integrity |
| DRISL | Canonical bounded CBOR with native CID links and typed Serde |
| MASL | Metadata roots, single resources and exact bundle pathname lookup |
| RASL | URI parsing and configured HTTPS origin candidates |
| FISL | JSON and JSONL discovery, expiry filtering and HTTPS origin selection |
| CARv1 | Bounded archive creation and import with explicitly expected roots and per-block verification |

The codec does not fetch network resources, authorize tenants, automatically publish objects, or reflect untrusted metadata as HTTP headers. A location hint is not proof of trust; validate content against a previously trusted CID. The CAR profile limits archives to 4,000,000 bytes, requires nonempty roots and rejects duplicate blocks. Root presence is not a graph closure proof. BDASL verifies entire streams, not Bao range proofs.

```sh
cargo test --locked --features content-addressing --test content_addressing
cargo test --locked --no-default-features --features content-addressing --test content_addressing
cargo build --locked --features content-addressing --example content_addressing
```

The example emits synthetic raw, DRISL/MASL and CAR objects and their identifiers into a new directory. It does not access networks, credentials or production data.
