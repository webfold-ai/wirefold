# Transfer proof record

Run from verification/transfer on Linux x86-64. Use the repository
proofs/PINS versions, including Lean 4.31.0, and make the pinned
nightly available to Charon. The repository proof runner verifies the
Aeneas release archive on first setup. The narrow check is specific to
the pinned Linux x86-64 release and its compiled modules.

```sh
bash extract.sh --scalars
python3 extent_smt.py
python3 compact_smt.py
```

## What passed

A fresh Charon 0.1.254 extraction of the production checked_extent
function and Aeneas Lean generation reproduced TransferKernel.lean
byte for byte. The native Lean check used one job and -M512. The
combined extraction, check and negative control exited 0. The maximum
child RSS reported by Linux getrusage was 420,900 KiB (411 MiB).
This is a measured peak, not a process memory limit. Installation of
the toolchain and backend is outside the measurement.

| Result | Proved property |
|---|---|
| Guard.total | The branch order is correct for lawful effects with checked add and subtract satisfying the stated laws. |
| generated_total | Those laws hold for the pinned unsigned operations. For every triple of machine words the generated function returns ok with an Option matching checkedExtent. |
| generated_iff | The exact returned Option is characterised in both directions. |
| rejected | Rejection occurs exactly at zero length or when the mathematical sum exceeds the limit. |
| accepted | Success returns the exact sum with a positive span and no overflow. |
| copy_exact | Both source and output bounds hold and subtracting the length recovers the pre-copy cursor. |
| replay_exact | Induction on arbitrary successful COPY and literal traces proves agreement with a reference renderer, exact remaining length and at least one byte per command. |
| verified_reconstruction | Pack and apply traces with the same base, declared size and decoded commands produce identical bytes of the declared length. |

The run checked three existing extent laws and the eight results above.
The seven refinement and replay audits each reported only propext,
Classical.choice and Quot.sound. Reversing the remaining-length comparison
in the generated function failed definitional equality. The audit script
also rejected a missing theorem and a log containing sorryAx.

Z3 5.5.0 checked the extent model for 32 and 64 bits. The WFD2 integer
model checked round trips, uniqueness and the 28-bit bound for each of
the four prefix lengths, plus copy tag width and the raw ceiling on both
word sizes. All 18 discrepancy queries were unsatisfiable. All seven
negative controls produced witnesses for wrapping, overlong encodings or
failure to fall back to raw. These are explicit bit-vector models.

Difffold #47 has a separate native regression test in
tests/binary_refinement.rs. One mixed packet ended at both exact limits.
Six independently repinned rejections reached their intended diagnostic
and left no output or staging files. The release executable hashes match
[the WFD2 run](RUN-v2.md).

## Dependency and trust boundary

The narrow route retains the generated function body verbatim. It imports
the pinned Aeneas coinductive ITree module and checks the SHA-256 of all
three compiled coinductive modules. It compiles the reachable declarations
for RustEffect, Result, Usize, checked arithmetic, comparisons and their
instances directly from four hash-pinned backend files. The only unsigned
literal in the generated body is zero. A local notation elaborates it to
UScalar.ofNatCore with a proof of the same bound. The script supplies the
Nat notation and skips the generated linter settings. The guard proof
checks definitional equality against the generated declaration. No Fin
translation or replacement result type is used by this route.

The independently retained full command, bash extract.sh, loads the
umbrella Aeneas and Mathlib environment and now checks the same refinement
and replay proofs in one Lean invocation. The [hosted full run](https://github.com/webfold-ai/wirefold/actions/runs/53202753821/job/164753520250)
checked the umbrella environment and all seven axiom gates. The measured
cgroup peak was 6,445,080,576 bytes with zero OOM kills. This supersedes
the earlier interrupted import. The scoped result still depends on
source selection and pinned compiled modules.

Replay is a model of decoded mode-1 commands. Only the extent guard was
extracted from Rust. The theorem assumes successful traces. It does not
prove parser completeness, encoder termination, FastCDC, raw or periodic
byte reconstruction, cryptographic authentication, filesystem durability
or refinement of the entire Rust interpreter. The native tests and
bounded publication models cover separate claims.

## Rust checks outside the extraction

Run `bash bounded.sh` and `bash hash.sh /path/to/pinned/apeiron` with
the same memory guard. Each Kani invocation must report success.

- `check_header.rs` checks the production command header against a
  positional specification for arbitrary suffix length, output position,
  limit and base length on the host word size. Only eight bytes are
  relevant because each of the two integers consumes at most four.
  The accepted step decreases both remaining lengths and agrees on
  the source interval or literal length. `check_program.rs` separately
  checks the actual loop and visitor over streams up to six bytes.
- `compression.rs` is appended to the exact Apeiron SHA-256 source after
  verifying its digest. It checks one block and initial chaining state
  against a 16-word circular schedule. The constant table is shared.
  Padding is tested separately with an observer through 127 bytes.
  The compression and known-answer harnesses disable extra assertion
  reachability queries. This leaves multi-block composition and accelerated
  sha2 backends outside the result.
- `check_publication_order.rs` calls the Rust reservation and publication
  functions. Reservation uses attempt numbers as distinct names. Each
  create-new call may collide, fail or return a handle. The publication
  check assumes exclusive linking. `publication.py` uses the real CLI and
  Linux syscalls for injected errors, pre-existing symlinks, exhaustion
  and a destination matching the first staging name. These checks assume
  a trusted, stable, case-sensitive directory, with no hostile renames
  or aliasing. They do not model recovery from power loss.

## Composition and crash checks

The full runner separately checks `Composition.lean` with Lean's standard
library. For any step satisfying the byte specification, the loop succeeds
exactly when there is a complete trace within budget and yields exactly
the trace bytes. The length theorem and block-fold theorem quantify over
arbitrary lengths. These are conditional composition theorems. Kani checks
the actual Rust header. The slice and visitor correspondence to the Lean
step remains a manual boundary. The native decoder also checks 65,535,
65,536 and 65,537 operations with valid, truncated and extended inputs.

`all_padding.rs` observes an arbitrary byte of an arbitrary compression
call in the checksum-pinned source for lengths 0 through 4096. Like the
short observer it substitutes the compression function. Kani checks the
real compression operation separately. The block-fold theorem assumes
pointwise equivalence. This does not verify hardware acceleration.

`Recovery.tla` models possible loss of an unsynced directory entry after
a crash, assuming successful file and directory sync and atomic exclusive
installation. The mutant acknowledges before directory sync. Linux
process death at each fsync and interrupted write tests are independent
of the model. A SIGKILL test does not simulate device power loss.

## Reproduction identifiers

| Input | SHA-256 |
|---|---|
| Production extent.rs | 12108a94ac191704b06b4d20895854e049f0637585877460adf39201b06f22ec |
| Hegel and extraction root | 60ca16b3a181ace849542e3ac073103ae5ee798a7818388a843c76c5c86a85cb |
| Charon LLBC in this run, includes local paths | 429b95291f4e9ded01196fed8cd55d796782cfd9cf49dec506826acc5c4ec925 |
| Generated Lean | 95c37be779489f1d0bad4e574fd0c29ada7b1d4d643eb2685ce9bbe020f33d2a |
| Aeneas archive | d5ba53b1370d30866bcd86de5e34abfbadf09e76b3689a7f70f458cd0c133591 |
