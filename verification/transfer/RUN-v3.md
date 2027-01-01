# Dense transfer and Rust verification

## Scope

The opt-in v3 writer retains WFD2 if compression loses. It compares a
Zstandard-compressed WFD2 program to a frame using the base as a borrowed
raw prefix. It checks the chosen decoding against the target before
publication. WFD2 stays the default. All three external digests are
mandatory. See [the contract](README.md).

## Direct Rust proofs

Kani 0.69.0, CBMC 6.11.0, x86-64 Linux. The standalone files include
the same edges.rs and extent.rs used by the compact decoder. Splitting
the harnesses avoids retaining all translations at once. Counts
are solver checks, including reachability checks, not a count of inputs.

| Harness | Failed / checks | What was established |
|---|---:|---|
| canonical_integer | 0 / 461 | For all slices of zero to five arbitrary bytes the returned value and consumed length match a separate positional spec or the parser rejects. This covers the four-byte encoding and a suffix byte. |
| parsed_command | 0 / 197 | For all slices of zero to nine arbitrary bytes with arbitrary usize cursor, size and base length, accepted COPY and literal operations progress, consume an exact suffix and respect both ranges. |
| publication_order | 0 / 445 | All combinations of five success flags. No link before successful write and file sync. Exactly one cleanup attempt after staging, directory sync after link even on cleanup failure, and correct error classification. |
| exact_pin | 0 / 115 | All symbolic digest pairs and pins, lengths 0 to 4097. The selected provider receives the original slice and acceptance agrees with all 32 independent byte comparisons. Provider outputs are symbolic. |
| sha256_abc | 0 / 347 | Production Apeiron SHA-256 and authentic on the standard abc message accept exactly the expected 32-byte digest for every symbolic pin. |

The SHA harness uses the exact checked source from Apeiron
575dc76d9051f018f5a52f464b8bf7c812df88d8. The first CBMC invocation ran
out of memory with reachability queries enabled. Only this harness
disables ancillary assertion reachability queries. It has no assumptions
or hash stubs on the selected path. Normal assertions, safety checks and
loop unwinding checks remain enabled. The other four harnesses used the
default reachability checks. A known-answer proof does not establish
SHA-256 conformance for arbitrary messages or cover the accelerated sha2
implementation. The exact_pin harness is about dispatch and comparison.

The parser checks concern a single operation. They do not establish
unbounded byte-stream completeness, the behaviour of Zstandard, or the
equivalence of the full command loop and [the Lean replay model](PROOF.md).
The publication harness substitutes the OS operations with fallible
callbacks on the production Rust control path. It assumes a stable parent,
exclusive staging name, truthful syscall results and normal hard-link and
sync semantics. It does not prove crash recovery, the kernel, the staged
file contents or the CLI's choice of arguments. In particular it cannot
guarantee that a killed process has removed its staging name.

The Linux CLI suites separately passed the v1 and v2 transfer contract,
format override, repinned parser and replay witnesses, and dense.py.
The dense suite made 17 transfers with Python hashlib as the independent
pin source, rejected 54 invalid inputs and preserved six dangling symlinks.
The invalid cases include repinned truncated, trailing, concatenated and
wrong-mode frames. The earlier WFD2 memory measurements do not describe
the new prefix encoder or a concurrent digest worker.

Charon and Aeneas regenerated TransferKernel.lean from the production
extent guard. The byte comparison passed, SHA-256
95c37be779489f1d0bad4e574fd0c29ada7b1d4d643eb2685ce9bbe020f33d2a.
The two Z3 scripts passed again. The full gate keeps the original
Aeneas import, releases Lake before elaboration, disables asynchronous
elaboration, runs one Lean job and checks the axiom audit. The prior
scalar result is documented separately in [PROOF.md](PROOF.md).

### Full Lean result

**Incomplete.** The first monitored Lean 4.31.0 invocation failed on
missing sidecar files for Aeneas.Tactic.Solver.Grind.Attribute in a
partially populated backend cache. The new preflight rejected this cache.
Restoring the full Aeneas release, verified against proofs/PINS, supplied
the required IR and private/server data. With the Mathlib closure installed
and LEAN_PATH pointing to the complete backend, the single-job retry still
ended with SIGKILL before theorem output. Linux getrusage reported 106,560
KiB peak child RSS. The shared host's OOM counter rose during the run.
This is neither a limit nor a measurement of the memory needed to finish.
No full-import, final axiom-audit or integrated Rust-to-Lean success is
claimed for this run. The successful Kani and regeneration steps have
different coverage.

## Published revisions

The benchmark used 20 published files and 15 successive pairs, including
Linux ELF, WebAssembly, bundled JavaScript and minified JavaScript. No
synthetic edits. The [input and manifest SHA-256 list](revision-pins.txt)
gives package, old version, new version, base, target and transmitted
packet digest. [Raw samples](paired-real.csv) include execution order.
The 1,149 plan extents all matched the upstream FastCDC 4.0.1 iterator.
All 405 decodes matched the corresponding target byte for byte.

Each transfer charged the entire manifest and an actual three-line file
with the three hex pins and LF terminators (195 bytes), including the two
object pins normally held by the caller. No pin reuse. Xdelta was charged
its full VCDIFF file with default checksum and header. Filesystem metadata,
a signed envelope and transport framing are excluded for both. This is
3,724,629 vs 7,340,720 bytes, a 49.26% reduction in aggregate. Eight pairs
were smaller. The six native and Wasm esbuild deltas dominate the bytes.
The smaller JavaScript edits often lose to the fixed pin cost.

Each row below uses nine randomized-order paired decodes of the same
encoded artifacts. Times are median elapsed milliseconds, including
process startup and local tmpfs I/O. Wirefold verifies all pins, syncs and
publishes exclusively. Xdelta times cover its bare CLI with no additional
hashing or durable publication. Reading the receipt into argv, sourcing
the pins, independent byte checks and removal of each output are untimed.
The totals sum the per-revision medians.

| Package | Revisions | Wire incl. pins | VCDIFF | dfdiff ms | Direct ms | Xdelta ms |
|---|---|---:|---:|---:|---:|---:|
| @esbuild/linux-x64 | 0.24.0 → 0.24.1 | 631,544 | 1,245,844 | 111.49 | 125.47 | 108.80 |
| @esbuild/linux-x64 | 0.24.1 → 0.24.2 | 201,797 | 541,566 | 246.11 | 190.09 | 167.78 |
| @esbuild/linux-x64 | 0.24.2 → 0.25.0 | 1,186,166 | 1,949,908 | 166.17 | 150.21 | 213.94 |
| esbuild-wasm | 0.24.0 → 0.24.1 | 545,208 | 1,319,345 | 151.82 | 136.48 | 145.33 |
| esbuild-wasm | 0.24.1 → 0.24.2 | 65,796 | 177,811 | 174.52 | 152.72 | 121.40 |
| esbuild-wasm | 0.24.2 → 0.25.0 | 1,048,616 | 2,039,352 | 210.77 | 175.91 | 252.10 |
| lodash | 4.17.18 → 4.17.19 | 212 | 40 | 10.43 | 10.54 | 5.10 |
| lodash | 4.17.19 → 4.17.20 | 321 | 60 | 19.55 | 13.28 | 11.87 |
| lodash | 4.17.20 → 4.17.21 | 813 | 707 | 15.20 | 14.70 | 9.93 |
| react-dom | 17.0.1 → 17.0.2 | 220 | 51 | 8.80 | 3.19 | 3.99 |
| react-dom | 17.0.2 → 18.0.0 | 20,293 | 34,130 | 20.42 | 8.82 | 9.73 |
| react-dom | 18.0.0 → 18.1.0 | 9,977 | 20,778 | 20.36 | 20.53 | 10.20 |
| typescript | 5.7.2 → 5.7.3 | 1,695 | 672 | 249.31 | 194.39 | 230.24 |
| typescript | 5.7.3 → 5.8.2 | 9,954 | 9,837 | 95.30 | 141.86 | 147.03 |
| typescript | 5.8.2 → 5.8.3 | 2,017 | 619 | 282.09 | 171.20 | 112.52 |
| **Total** | | 3,724,629 | 7,340,720 | 1782.35 | 1509.40 | 1549.96 |

Direct Wirefold was 2.6% quicker on the sum of medians but won only
7/15 pairs. Its median paired Xdelta/apply ratio was 0.894. Difffold
won 3/15 with a median ratio of 0.682. Four direct and two wrapped cases
won on both size and time. The single encode per pair took 16.00 seconds
summed through dfdiff vs 19.23 for Xdelta. Encode times repeat in the CSV,
so do not sum them over all repetitions. The shared host experienced
severe memory pressure. Timings varied widely even on unchanged inputs.
These results do not establish a general decode speed advantage.

The exploratory three-endpoint sign-flip analysis in real_stats.py
uses the mean log ratios per upstream project, grouping both esbuild
packages together. It enumerates all 16 sign patterns for four families
under sign symmetry and adjusts by the maximum absolute standardized
contrast. Adjusted p was 0.75 for size and 0.375 for both decode paths.
Repetitions are not independent files. This is a small tuning corpus.
An earlier level-5 dictionary trial on the same files fell back to raw
on several binaries and consumed 55,087,407 bytes. It informed the switch
to a borrowed prefix and level 12. No holdout claim.

## Build and execution detail

Linux x86-64, AMD EPYC 9V74, Rust 1.101.0. The independent upstream
executables are the ones described in [RUN-v2.md](RUN-v2.md). Xdelta
3.3.0 uses its default checksum and header, without external secondary
compression. The local commands are -e -s a b d and -d -s a d out.
These results concern that build.

The timed Difffold binary used the locked release standalone feature set
from d0f65b5e. The timed native worker used the exact production
inventory CLI, transfer and reconcile sources as a two-module Rust library
with rustc opt-level 3, x86-64-v3 and 16 codegen units. It linked the
dependencies built from the Wirefold lock with a directory mirror of the
pinned Git revisions and Apeiron opt-level 0. This isolated build excluded
unrelated library modules after full-crate rustc was killed. The
first level-5 prototype built with Cargo --locked, but subsequent builds
of the final full library with one job, release debug disabled, and
reduced optimisation also received SIGKILL. The final full library
and its additional unit tests remain unqualified. The hashes
below identify the executables used for timing.

| Executable | SHA-256 |
|---|---|
| df3 | ad7eafc09c3483456aa4550824a7f429f384e177cb98f8bdbfc87d6fe6b909e0 |
| wf3 | 2ecc02e5bbc77aabe21ece4e409ab8bc6e277ec19c57aa893fc7cde16646b28c |
| fastcdc | c9563b72a91ca185f474c82f39d170376dbb1d11f57f216b20239f2660dcece7 |
| xdelta3 | e2baabd0a56cad1e506f7a9b46070eb24034a74eb42c865b16304c363d6ebb74 |

## Working memory

[Peak child RSS](memory-v3.csv) measured via wait4 with the same v3
binaries, using a disk-backed temporary directory. Run
`python3 memory.py "$DF" "$WF" v3` from this directory. The 1, 16 and
64 MiB identity, one-byte insertion and compressible replacement cases
all reproduced the external target digest. The 64 MiB prefix case peaked
at 239,320 KiB packing and 132,512 KiB applying. Peak apply over all
nine cases was 132,856 KiB. This measures process RSS, not a bound on
the OS page cache or total memory across concurrent transfers. Inputs
and outputs are bounded in memory. This is not a streaming encoder.
