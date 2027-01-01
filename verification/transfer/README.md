# Bounded shared transfer and publication contract

The optional fastcdc-transfer feature uses upstream FastCDC v2020
4.0.1 with a 16/64/256 KiB min/target/max profile. The three CLI argument
lists are unchanged. Build only the transfer features on small machines.

```sh
bash verification/transfer/locked.sh
wirefold-inventory chunk-plan FILE
wirefold-inventory delta-pack BASE TARGET NEW_DIRECTORY
wirefold-inventory delta-apply BASE DIRECTORY MANIFEST_SHA BASE_SHA TARGET_SHA NEW_FILE
```

The locked runner accepts Cargo options, e.g. --config /path/to/vendor.toml
for an authorised local mirror of the exact revisions in Cargo.lock.
It builds the optimised binary and runs the library suite, then reruns the
transfer tests alongside the default codec at reduced optimisation. The single-job,
no-debug build changes compiler memory use without editing workspace profiles.

## Compatibility

Upgrade readers first. The updated CLI writes WFD2 by default. Set
WIREFOLD_DELTA_FORMAT=v1 to write legacy packs for older readers. Apply
recognises both formats regardless of the writer setting. Difffold #47
can override the setting per pack. The existing Rust delta and apply
functions retain their v1 representation. The new compact module provides
WFD2. No canonical DASL, BDASL or CAR format changes.

All formats require three trusted external SHA-256 pins for the exact
manifest bytes, base and target. Pack prints the manifest pin. The caller
must authenticate the association with both object pins through a separate
trusted channel. Never accept all three from an untrusted sender. WFD2
authenticates inline data with the full manifest digest. It has no chunk
fetches or per-operation digests. Compact transfers use Apeiron for short
contiguous inputs and the existing sha2 dependency for large or segmented
buffers. Chunk plans and v1 retain their Apeiron identities.

## WFD2 byte layout

A single file named manifest begins with ASCII WFD2 and one mode byte.
All integers use shortest-form unsigned LEB128, at most four bytes.

| Mode | Remaining bytes |
|---|---|
| 0 | Raw target through EOF |
| 1 | Target length then a sequence of operations to EOF |
| 2 | Start, stride and one nonzero byte to XOR into the base at each selected position through EOF |
| 3 | Nothing. Base and target must have identical pins |

Mode 1 uses a tag of twice the positive operation length. An even tag
precedes that many literal bytes. An odd tag adds one to the doubled
length and precedes a base address. Address zero means the current output
offset. Other addresses encode the source offset plus one. Validate the
entire program before allocating output, including exact final length,
source and destination extents, count and budget. All modes check the
base and manifest before reconstruction and the final identity before
publication.

The encoder trims equal ends and detects exactly recurring edits. In
the remaining region FastCDC partitions the search. The matcher checks
aligned bytes and samples the base every 64 bytes into at most 262,144
slots. It verifies at least 16 bytes before extending matches in both
directions, including across chunk boundaries. A slot collision or skipped
probe can reduce compression. Every encoded program is replayed against
the target before committing. When the candidate exceeds a limit or
cannot beat raw, mode 0 writes the original target without a second
payload allocation. Total file size is at most target length plus five.

## Commit point and limits

The CLI assumes immutable regular files, trusted stable directories,
hard links and directory fsync. Inputs and reconstructed output are
limited to 64 MiB each. WFD2 programs are capped at 2 MiB and 65,536
operations or periodic edits. The raw path accepts at most 64 MiB plus
its header. Pack holds both inputs, a bounded index and candidate program.
Apply borrows identity or raw bytes and allocates the validated target for
other modes. These are in-memory limits. V1 retains its 256 KiB literal,
2 MiB JSON and 4,097 operation limits. Bound callback reads separately.

A pack directory may exist before commit. Readers require the manifest
and its independent pin. V1 syncs literals first. Both formats sync the
file before linking exclusively and sync the parent directory afterwards.
A pre-link failure can leave unpublished objects. A crash can leave a
staging file. A nonzero exit after linking, including failed directory
sync or pin delivery, can leave a complete visible destination. Verify
before retry. Hostile directory replacement, power loss, distributed
transactions and automatic orphan collection are outside this contract.

## Reproduce

From this directory, set DF and WF to the native executables and FASTCDC
to the release libfastcdc rlib. Use Python 3.11+ on Linux with assertions
enabled. The paired runner records process wall and CPU times in µs.

```sh
rustc --edition=2021 -O upstream.rs --extern fastcdc="$FASTCDC" -o upstream
python3 contract.py "$DF" "$WF"
python3 memory.py "$DF" "$WF"
python3 paired.py "$DF" "$WF" ./upstream /path/to/xdelta3 > rerun.csv
python3 paired.py - "$WF" ./upstream /path/to/xdelta3 > direct.csv
python3 analyse.py rerun.csv direct.csv
cargo test --manifest-path kernel/Cargo.toml --locked
python3 extent_smt.py
python3 compact_smt.py
bash word.sh
bash extract.sh --extract-only
bash extract.sh --word
bash extract.sh --scalars
bash extract.sh
everystate Delta.tla
everystate Publication.tla
everystate Compact.tla
# Each negative control must report a Safety violation
everystate -config Delta-mutant.cfg Delta.tla
everystate -config Publication-mutant.cfg Publication.tla
everystate -config Compact-mutant.cfg Compact.tla
```

TLC takes the same arguments after java -cp /path/to/tla2tools.jar tlc2.TLC.
The Hegel kernel includes the production extent guard. Extraction uses
proofs/PINS, the pinned nightly and distributed sysroot, then compares
the generated Lean byte for byte. The --word route additionally checks
the finite-word translation with Lean 4.31.0 and Init only. The standalone
word.sh pins both source hashes. It preserves the generated branch order,
substitutes checked Fin arithmetic and uses definitional equality to relate
the translated body to Word.run. Its outer Option represents arithmetic
failure. The proof rules that out for every word size. The translation
and mapping of Aeneas primitives to Fin remain trusted. The full command
also requires the proofs/lean environment with Aeneas and Mathlib.

See [the generated guard and replay proofs](PROOF.md) for the stronger
--scalars route, its dependency boundary and its negative control.

See the [WFD2 run record](RUN-v2.md) and [raw pairs](paired-v2.csv).
[The earlier v1 run](RUN.md) used the paired.py at revision 353009ee.
