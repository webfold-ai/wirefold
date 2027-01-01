# WFD2 native qualification

Tested the sources in this change with Difffold 7ce27dec on Linux x86-64,
AMD EPYC 9V74, Rust 1.101.0 and Python 3.12.16. The earlier v1 results
are preserved in [RUN.md](RUN.md). Reproduction commands are in
[README.md](README.md).

## Paired local file transfers

The [Difffold run](paired-v2.csv) and [direct Wirefold run](paired-direct.csv)
each used the same 384 cases. All 768 Wirefold and 768 Xdelta outputs
matched the target bytes. In each run all 4,622 plan extents matched
upstream FastCDC 4.0.1. Both runs agreed on chunk counts, file sizes,
modes and shuffled operation order. They are two executions of 16 seeds,
not 32 independent seeds.

| Wall result | Difffold → Wirefold | Xdelta alongside | Direct Wirefold | Xdelta alongside |
|---|---:|---:|---:|---:|
| Median pack / encode, ms | 14.17 | 25.64 | 10.28 | 23.31 |
| Median apply / decode, ms | 13.72 | 8.74 | 10.81 | 7.89 |
| Median pack + apply, ms | 30.35 | 39.53 | 21.53 | 33.06 |
| Median CPU pack + apply, ms | 26.87 | 34.22 | 18.62 | 28.48 |
| Median plan / boundary-only FastCDC, ms | 34.86 | 8.37 | 26.54 | 6.84 |

The plan column compares each wrapper to a separate upstream FastCDC
iterator, which omits the object and chunk SHA-256 hashes and JSON.
Neither pack plus apply time includes the optional plan. Each speedup
below is the median of per-pair Xdelta elapsed time divided by Wirefold
elapsed time. Values below one favour Xdelta. The ratio of the group
medians differs from this statistic.

| Edit | WFD2 bytes summed | VCDIFF bytes summed | Difffold speedup | Faster pairs | Direct speedup | Faster pairs |
|---|---:|---:|---:|---:|---:|---:|
| Same | 320 | 2,720 | 0.739× | 17/64 | 0.977× | 28/64 |
| Insert | 1,696 | 3,584 | 1.174× | 37/64 | 1.297× | 43/64 |
| Periodic | 640 | 13,136 | 1.155× | 41/64 | 1.471× | 51/64 |
| Irregular | 170,646 | 186,297 | 0.995× | 32/64 | 1.200× | 38/64 |
| Move | 3,552 | 5,616 | 1.015× | 33/64 | 1.404× | 50/64 |
| Replace | 75,497,792 | 75,501,088 | 6.754× | 64/64 | 8.779× | 64/64 |
| Excluding replacements | 176,854 | 211,353 | 0.996× | 160/320 | 1.256× | 210/320 |
| All | 75,674,646 | 75,712,441 | 1.153× | 224/384 | 1.411× | 274/384 |

The WFD2 file was smaller in 384/384 cases. A six-byte insertion in
2 MiB used 28 bytes versus 57. Total savings were just 0.050% because
random replacements dominate the byte count. Excluding them saved 16.32%.
The accounting includes every pack file or the full VCDIFF file. It
excludes filesystem metadata and trusted pins. If the caller must send
one more 32-byte binary pin than Xdelta, 272/384 files still win. Charging
all three binary pins exclusively to WFD2 leaves 48/384 smaller and 931
bytes saved in total. Hex text or a signed envelope costs more. Xdelta
decode was faster at the median in both runs. The integrity checks and
durable local publication are included for Wirefold.

### Method and scope

Each seed crossed 256 KiB and 2 MiB with random data and a repeated
4 KiB random tile. Same, midpoint six-byte insertion, XOR every 32 KiB,
full random replacement, irregular 32-byte edits within each 16 KiB
region and unaligned rotation with two insertions were shuffled. Periodic
edits exercise a dedicated mode. Irregular and move exercise secondary
matching. Mode counts per run were 192 programs and 64 each of raw,
periodic and identity. An earlier one-seed pilot informed matcher tuning,
so these synthetic cases are not an independent holdout.

Xdelta 3.3.0 uses the same jmacd/xdelta source and GCC -O3 build as
[the baseline](RUN.md), xdelta3.c Git blob
94290732ee029d949ddd00a0fd1ac448ce749577, no external secondary compressor,
default headers and checksums, -e/-d with -s. The upstream FastCDC
executable uses upstream.rs. Each timed process includes startup and
local I/O, with separate process CPU measured via child resource usage.
Fixture generation, independent pin sourcing and byte comparisons are
outside the timers. The shared host was noisy and other native checks
overlapped parts of the runs. Cross-run timing differences cannot isolate
exec overhead. No network, production corpus or cloud cost was measured.

Both joint max-statistic sign-flip tests returned 2/65,536 across four
mean log contrasts (file bytes, pack, apply, plan) using whole seed blocks.
The exploratory six-endpoint analysis in analyse.py adds total wall and
CPU. Within each run Holm-adjusted two-sided p was 0.0001831 for each
endpoint under seed-wise sign symmetry. This concerns mean log ratios.
The test does not establish that every workload wins or that system load
was independent across trials. The direct run and additional analyses
were chosen after inspecting the first run.

## Native builds, safeguards and proofs

The Git transport failed to fetch the private dependency. Cargo used a
local directory source made from the exact pinned GitHub archives for
Apeiron 575dc76d, DASL 2cac2955 and iroh-car d682fac8. Both repository
lockfiles stayed unchanged. The default optimised Wirefold test compile
was killed. The low-memory locked runner built the release inventory CLI
with default features disabled, ran 133 library tests successfully and
skipped the existing external Semgrep corpus test. All eight transfer
tests also passed alongside default features with reduced optimisation.
Difffold's release wrapper used opt-level 0 for its separate Apeiron
1c3d4a1 dependency. All 61 locked package tests passed. Clippy with
warnings denied passed on the isolated transfer harness. Full workspace
CI, optional features and signing remain separate.

The release pair passed contract.py for v1 and v2, including explicit
format overrides, empty targets, repinned corrupt programs, invalid pins,
oversized inputs, short writes, /dev/full after publication, existing
files and symlinks and six competing writers with exactly one winner.
Unix process tests cover failed spawn, status 37 and SIGTERM.
[Linux wait4 peaks](memory-v2.csv) for two 64 MiB inputs reached
133,564 KiB for raw pack and 132,592 KiB for raw apply. Identity apply
borrowed the base and reached 66,748 KiB. Small cases include a launcher
floor. These are sampled peaks, with no claim of constant memory or
crash recovery after power loss.

Three Hegel properties passed, including both source and output guards
for compact addresses. Z3 checked 32 and 64 bits and caught both wrap
mutants. Everystate 0.4.14 and TLC each explored 780 distinct Compact
states (1,020 generated) and rejected the raw target bypass mutant.
This small model abstracts the program cap, pins and publication.

The existing Charon/Aeneas extraction of checked_extent is unchanged.
Native Lean 4.31.0 checked three extent laws plus Word.total, Word.machine
and translated_total with one job and -M512 per invocation. The flag
sets the Lean allocator limit, not process RSS. The latter three audits
listed only propext and Quot.sound. The translation replaces the small
set of Aeneas arithmetic and result primitives with a finite-word model.
The prior full Aeneas/Mathlib import was killed and remains unverified.
No proof covers the complete codec, hashing, filesystem or Rust compiler.

| Executable | SHA-256 |
|---|---|
| dfdiff | 689c3fcecd0db6cce839bb981c7d0194d4320f3519d6adde2f455b68e3ac4210 |
| wirefold-inventory | dc1bd5aa355347b81977bc21a9fbef858271b486881552e7034725ca27ce0739 |
| FastCDC oracle | c9563b72a91ca185f474c82f39d170376dbb1d11f57f216b20239f2660dcece7 |
| xdelta3 | e2baabd0a56cad1e506f7a9b46070eb24034a74eb42c865b16304c363d6ebb74 |
