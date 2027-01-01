# FastCDC transfer qualification

The measured pair started at Wirefold 6cb54c75 and Difffold c1e4010a.
Difffold b7d42bda uses the same argv contract. No service, network transfer,
cloud storage or production deployment was benchmarked.

## Native scope

Linux x86-64 on a shared AMD EPYC 9V74 host, Rust 1.101.0. Difffold's
targeted locked build passed the two library tests, dispatch and Unix
process integration test with development debug info off, incremental off,
512 codegen units and one job. Earlier normal debug and release Apeiron
compilations were killed. The measurements use that locked development
dfdiff, which execs a release wirefold-inventory on Unix.

The full Wirefold locked build could not fetch the private Apeiron Git
revision. The isolated release harness included the exact transfer,
reconcile and inventory CLI modules, plus Apeiron 575dc76d sources
crypto/sha256.rs, reconcile.rs and reconcile_word.rs with crypto enabled,
FastCDC 4.0.1, anyhow, serde derive, serde_json and proptest.
Five Rust tests passed. After the timing run, the two inventory decoders
were changed to as_chunks for Rust 1.101 Clippy. The isolated release
tests, Clippy with warnings denied, inventory build/check/diff/pack/pack-check
and contract.py all passed on that revision. Neither complete workspace
was qualified.

The Linux contract run covered empty, identical and mixed objects, invalid
pins, corrupt base, literal truncation/growth/substitution/removal, manifest
truncation, repinned malformed versions, offsets, lengths, digests, order,
unknown fields and wrong final target. It rejected a 64 MiB + 1 file.
Short writes to both commit paths left no final file. An existing file
and symlink survived. One of six simultaneous writers succeeded and the
other five failed. A forced stdout failure on /dev/full reported a published
pack and left the complete manifest. These are syscall-level observations,
not a power-loss experiment.

## Memory

Linux wait4 ru_maxrss, KiB, one process per measurement, same sparse
all-zero file for base and target. The small case includes a launcher RSS
floor. The prior binary is the same isolated build at 6cb54c75.

| MiB per input | Prior pack | New pack | Prior apply | New apply |
|---:|---:|---:|---:|---:|
| 1 | 11008 | 11008 | 11168 | 11168 |
| 16 | 50652 | 34252 | 34272 | 34132 |
| 64 | 198112 | 132444 | 132448 | 132420 |

Peak pack RSS fell 33.1% at 64 MiB. Apply still holds two objects.
This fixture measures a copy-heavy case and does not establish a universal
RSS ceiling. Memory used by a caller-supplied transport is outside the bound.

## Paired comparison

[Raw rows](paired.csv) cover 2 sizes × 2 base distributions × 4 edit
types × 5 seeds. CLI order and case order were shuffled. Repeat uses a
random 4 KiB tile. Insert adds six bytes at the midpoint, sparse flips one
bit every 32 KiB, replace uses random bytes. Both decoders reproduced
all 80 targets byte for byte. All 998 target chunk extents matched the
direct upstream FastCDC v2020 iterator using the same profile. This is a
wrapper parity check, not an independent chunking algorithm.

CSV time columns are process wall microseconds including file I/O and
startup. The cdc column only emits boundaries. Plan adds chunk and object
hashes plus JSON. Wire bytes include the JSON manifest and all unique literal
files, excluding filesystem metadata. Xdelta bytes are the VCDIFF file.
The Xdelta 3.3.0 CLI was rebuilt from jmacd/xdelta main, xdelta3.c Git blob
94290732ee029d949ddd00a0fd1ac448ce749577, GCC -O3 with HAVE_CONFIG_H=1,
XD3_MAIN=1, LP64 sizes and no external secondary compressor. Wirefold
performs verification and syncs that the bare Xdelta CLI does not.

| 2 MiB random base, medians | Wire bytes | Xdelta bytes | Pack ms | Encode ms | Apply ms | Decode ms |
|---|---:|---:|---:|---:|---:|---:|
| Same | 4804 | 44 | 192.12 | 12.38 | 97.48 | 10.78 |
| Insert | 138952 | 57 | 172.43 | 93.28 | 72.90 | 15.71 |
| Sparse | 2074806 | 614 | 240.23 | 42.41 | 71.96 | 17.68 |
| Replace | 2101755 | 2097220 | 194.51 | 926.01 | 96.01 | 10.06 |

Xdelta was smaller on all 80 pairs. Sparse edits invalidate entire CDC
chunks. For a full replacement, packing often took less time than Xdelta
encoding but transferred more than the raw object. The next comparison
should include raw fallback and secondary matching inside changed chunks.

Across all pairs the median per-pair ratios were 2.25 for pack/encode,
4.50 for apply/decode and 4.32 for plan/cdc. The exploratory joint
max-absolute-sum test uses four log ratios including bytes, averaged
within each seed across the full factorial design. Flip the sign of each
seed block jointly across metrics. Two of 32 sign patterns reached the
observed statistic (p = 0.0625). This is the minimum two-sided value at
five blocks. Timing is noisy under shared load, repeated cells are
dependent and the sign-symmetry assumption is unverified. No significance
or production speed claim follows.

## Verification boundary

* Two Hegel 0.54.10 properties passed on the included production guard.
  Z3 5.5.0 found no discrepancy with widened addition at 32 or 64 bits
  and found counterexamples for both wrapping mutants.
* Everystate 0.4.14 and TLC 1.7.4 independently found 174 distinct Delta
  states (333 generated) and 80 Publication states (184 generated).
  Both rejected premature publication and removal of the no-clobber guard.
  Publication abstracts two writers, a prior destination, pre-link failure
  and post-link acknowledgement failure. Neither model proves filesystem
  durability or Rust refinement.
* Pinned Charon 0.1.254 b104e24 and Aeneas nightly-2026.09.09-505b6ca
  extracted the actual guard. An initial automatic Miri sysroot build
  was killed. The explicit distributed sysroot run completed and produced
  byte-identical generated Lean. Only primitive integer operations and
  Option constructors are in scope. No Miri test pass is claimed.
* Native Lean 4.31.0 checked all three separate Extent.lean theorems.
  Each axiom audit listed propext, Classical.choice and Quot.sound.
  The generated file initially lacked Mathlib. After installing the pinned
  Mathlib and Batteries cache, the single-thread Lean check of
  TransferKernel.lean was killed (exit 137) before producing an olean.
  No generated-code check or refinement proof passed. The model excludes
  FastCDC, hashes, allocation, I/O or the end-to-end codec.

SHA-256 for the extraction-only run follows. LLBC can contain local paths.
After extraction, rustfmt wrapped a single assertion under cfg(test) in
kernel/lib.rs. The production guard and generated file are unchanged.

| Stage | SHA-256 |
|---|---|
| Production extent.rs | 12108a94ac191704b06b4d20895854e049f0637585877460adf39201b06f22ec |
| Extraction root at run time | 8df4148c3455bf6526f59d1b201cd201df07d45f07832beeec07f87c9aead9d5 |
| Formatted root | bfffe13abed9e724a49bf611482cb8f5703bf6f54abc0a10dfcc565370f47b3a |
| Charon LLBC | 9e94a3af7421c5f5b30eab0758b7a3af673f82cf359baf29748db97d0990da0d |
| Aeneas TransferKernel.lean | 95c37be779489f1d0bad4e574fd0c29ada7b1d4d643eb2685ce9bbe020f33d2a |
| Lean model | 8b5d2d144fa553510c90388e31394d4ba2b255ca6d31fb4555d6aa69bc865d20 |
