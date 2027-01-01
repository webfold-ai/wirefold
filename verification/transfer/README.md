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

## Commit point and limits

The CLI accepts immutable regular files and trusted stable directories on a
local filesystem with hard links and directory fsync. Each input and the
reconstructed target is capped at 64 MiB, a literal at 256 KiB, manifest
JSON at 2 MiB and decoded operations at 4,097. These are per-object limits.
The library fetch callback must cap its own response before allocating.
Pack checks reconstructed spans directly against the original target.
Apply holds the base, target and a bounded literal plus metadata.

New pack directories may exist before commit. A reader must require the
manifest and its independent pin. Pack syncs the literals and directory
entries first. Both manifest and output use a file synced before an
exclusive hard link into place. A failed pre-link operation can leave
unpublished pack objects. A crash can leave a staging file. A nonzero
exit after linking (including failed directory sync or pin delivery) can
leave a complete, visible destination. Verify independently before retry.
No guarantee covers hostile parent-directory replacement, power loss,
distributed transactions or automatic orphan collection.

## Reproduce

From this directory, set DF and WF to native dfdiff and wirefold-inventory.
Use Python 3.11+ on Linux with assertions enabled. Build upstream.rs with
rustc --edition=2021 -O --extern fastcdc=/path/to/libfastcdc.rlib -o upstream
against the pinned upstream release.

```sh
python3 contract.py "$DF" "$WF"
python3 memory.py "$DF" "$WF"
python3 paired.py "$DF" "$WF" ./upstream /path/to/xdelta3 > rerun.csv
cargo test --manifest-path kernel/Cargo.toml --locked
python3 extent_smt.py
lean Extent.lean
bash extract.sh --extract-only
bash extract.sh
everystate Delta.tla
everystate Publication.tla
# Negative controls must report a Safety violation
everystate -config Delta-mutant.cfg Delta.tla
everystate -config Publication-mutant.cfg Publication.tla
```

TLC uses the same arguments after java -cp /path/to/tla2tools.jar tlc2.TLC.
The standalone kernel includes the actual production extent source. The
extraction script uses proofs/PINS and the repository setup runner. Install
the pinned nightly first. Only primitive arithmetic and Option constructors
are reached, so Charon uses the distributed sysroot. The script regenerates
TransferKernel.lean and compares it byte-for-byte. The full mode additionally
requires the existing proofs/lean environment with Aeneas and Mathlib.
The separate Extent.lean model states the guard equivalence, bounded sum
and adjacent span laws. It does not establish refinement of extracted Rust.

See [the run record](RUN.md) and [paired observations](paired.csv).
