# Bounded shared transfer and publication contract

The optional `fastcdc-transfer` feature uses the **same pinned upstream
FastCDC 4.0.1** already used in the native ecosystem: 16/64/256 KiB
min/target/max. No default feature or canonical DASL/BDASL/CAR encoding
changes. SHA-256 uses the existing Apeiron primitive. This is an optional
direct dependency on the already-used crate, not a new chunker or fork.

```sh
cargo test --locked --features fastcdc-transfer transfer
cargo build --locked --release --features fastcdc-transfer --bin wirefold-inventory
wirefold-inventory chunk-plan FILE
wirefold-inventory delta-pack BASE TARGET NEW_DIRECTORY
wirefold-inventory delta-apply BASE DIRECTORY MANIFEST_SHA BASE_SHA TARGET_SHA NEW_FILE
```

Delta manifests and literals are transport derivatives, not new canonical
formats. Copy/literal plans preserve order, support duplicate literal
reuse, enforce checked extents, bind independently authorized base/target,
and reconstruct the exact SHA-256 target before publication. CLI verifies
the entire manifest digest, bounds the input/output (64 MiB), and uses
no-clobber publication. Input paths must be immutable/trusted; a fetch
adapter must enforce the response budget before allocation. The library
materializes the complete target in memory, not a streaming durable store.
The caller owns ACL/ref updates, storage transactions, and cleanup of
unpublished orphan literal files.

The TLA+ model `Delta.tla` describes a bounded three-chunk abstract
preflight/read/verify/publish/abort contract. The separate Python state
explorer executed 174 reachable states, 206 edges, no Safety violation;
removing the verification guard gives a two-transition counterexample.
The model and executable oracle do not prove the Rust implementation,
cryptography, actual crash durability, or upstream FastCDC. TLC/Everystate
not installed in this executor; execute both cfg files there. Rust tests
(seed insertion, property roundtrip, bounds before fetch) are added but
not built because Rust/Cargo is absent. The lock entry is copied exactly
from the previously pinned upstream package; run Cargo locked qualification
before accepting. No new native performance receipt in this environment.

Proof boundary for Charon/Aeneas/Lean4: extract pure extent and copy-plan
laws separately from FastCDC, SHA, allocators, filesystem and remote I/O.
Do not claim extraction of external crates or proof of the full codec.
