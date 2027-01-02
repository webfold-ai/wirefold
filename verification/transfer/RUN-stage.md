# Capped release checks and paired decode timings

Measured commits [Wirefold 564b9be4](https://github.com/webfold-ai/wirefold/commit/564b9be49347be5e10343d4487c6dc725589382c) and [Difffold 22814aa9](https://github.com/webfold-ai/difffold/commit/22814aa9406f1ea7fb594d48ba9e573d780e54b6).
See [all 225 paired trials](paired-stage.csv) and [earlier comparison](paired-prestage.csv).
Each trial reuses the encoded files, so use only one pack time per pair.
Reproduce on Linux with `bash verification/transfer/locked.sh` followed
by `bash verification/transfer/ci-paired.sh` and a writable /dev/shm.
The second command downloads the pinned dependencies and public corpus.

[Hosted paired run and fault tests](https://github.com/webfold-ai/wirefold/actions/runs/53201935856/job/164750964679) on Wirefold 564b9be4 and Difffold 22814aa9. AMD EPYC 9V74, upstream [Xdelta source](https://github.com/jmacd/xdelta/commit/3422850e9f60639e9bc4c70d081430967550ad1d) built in Release mode without optional LZMA or armor. [Corpus and packet pins](https://github.com/webfold-ai/wirefold/blob/564b9be49347be5e10343d4487c6dc725589382c/verification/transfer/revision-pins.txt).

The 15 real revision pairs took 225 randomized rounds in total. Every one of the 675 decodes matched its target. All 1,149 FastCDC extents matched upstream 4.0.1. Each transfer charges every manifest byte plus the actual three lowercase hex pins and line terminators, 195 bytes. Xdelta 3.3.0 uses the entire VCDIFF file. Times include process startup and tmpfs I/O and sum the 15 paired medians. Wirefold verifies all three pins, syncs and links exclusively. The bare Xdelta CLI runs with its normal header and checksum.

| Route | Wire bytes | Decode ms | Decode wins | Both wins |
| --- | ---: | ---: | ---: | ---: |
| Difffold → Wirefold | 3724629 | 238.750 | 5/15 | 5/15 |
| Direct Wirefold | 3724629 | 228.236 | 5/15 | 5/15 |
| Xdelta | 7340720 | 253.036 | — | — |

Aggregate savings were 49.26% on bytes with 8/15 smaller. Difffold used 5.65% less time than Xdelta. Direct Wirefold used 9.80% less time. Repetitions reuse the encoded inputs. The four upstream project families include two related esbuild packages. This is a tuning corpus, so general speed superiority is unproven.

The larger esbuild files account for the aggregate win. The median per-pair Xdelta time divided by Difffold time was 0.955, and 0.983 directly. Four-family max-statistic adjusted two-sided sign-flip p values were 0.75 for size, 0.50 for Difffold time and 0.625 for direct time. These are descriptive results. [The previous run](https://github.com/webfold-ai/wirefold/actions/runs/53200940153/job/164747806042) on an Intel Xeon 6975P-C before the staging change took 175.863 / 170.281 / 162.896 ms respectively. Different hardware precludes attributing the change to the patch alone.

<details><summary>Paired medians by revision, including losses</summary>

| Package and starting revision | Wire bytes | Xdelta bytes | Difffold ms | Direct ms | Xdelta ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| typescript 5.8.2 | 2017 | 619 | 18.770 | 17.948 | 17.919 |
| @esbuild/linux-x64 0.24.2 | 1186166 | 1949908 | 28.414 | 27.512 | 34.394 |
| esbuild-wasm 0.24.1 | 65796 | 177811 | 26.347 | 25.904 | 25.361 |
| esbuild-wasm 0.24.0 | 545208 | 1319345 | 29.633 | 29.157 | 34.806 |
| lodash 4.17.19 | 321 | 60 | 2.807 | 2.129 | 1.780 |
| react-dom 17.0.1 | 220 | 51 | 1.983 | 1.309 | 0.974 |
| lodash 4.17.18 | 212 | 40 | 2.677 | 1.984 | 1.674 |
| typescript 5.7.2 | 1695 | 672 | 19.248 | 18.556 | 18.404 |
| react-dom 18.0.0 | 9977 | 20778 | 2.204 | 1.537 | 1.225 |
| esbuild-wasm 0.24.2 | 1048616 | 2039352 | 33.776 | 32.967 | 41.744 |
| typescript 5.7.3 | 9954 | 9837 | 19.510 | 18.838 | 18.510 |
| lodash 4.17.20 | 813 | 707 | 2.797 | 2.156 | 1.776 |
| @esbuild/linux-x64 0.24.1 | 201797 | 541566 | 23.614 | 22.598 | 24.771 |
| @esbuild/linux-x64 0.24.0 | 631544 | 1245844 | 24.763 | 24.114 | 28.370 |
| react-dom 17.0.2 | 20293 | 34130 | 2.207 | 1.527 | 1.328 |

</details>

### Proof scope and publication

[Full Charon → Aeneas → Lean 4.31 / Mathlib](https://github.com/webfold-ai/wirefold/actions/runs/53201935856/job/164750964716) regenerated the production extent guard and passed all seven axiom gates, including replay and reconstruction given decoded commands. The process tree peaked at 6,444,351,488 bytes with no swap or OOM kills.

[All eight Kani harnesses](https://github.com/webfold-ai/wirefold/actions/runs/53201935856/job/164750964310) passed. They include the following checks.

- Canonical integer and individual command checks, plus complete acceptance and emitted bytes for the production command loop against a separate interpreter. The latter uses every stream up to six bytes, a symbolic four-byte base, output size 0–4 and command budgets 0–3. It starts after the length header.
- Pin dispatch, the exact pinned Apeiron SHA-256 known answer for abc with a symbolic pin, and padding and block order through 127 bytes. The padding proof replaces the compression function with an arbitrary-byte observer. The abc harness disables additional assertion reachability queries. The locked native tests compare every length from 0 through 4097 with sha2.
- Publication ordering and a competing writer under an atomic exclusive-link contract. Linux strace injection confirmed write, file sync and link failures leave no output, while cleanup and directory sync failures leave the complete file visible. A bad target pin during staged apply left no links.

Large applies may overlap private mode-0600 staging with target hashing after base verification. A crash can leave an unverified temporary file. Only success permits sync and exclusive publication. Assume a trusted stable directory and normal filesystem syscall semantics.

Remaining proof boundaries include arbitrary-length parser composition, Zstandard, universal SHA-256 computation including hardware backends, OS semantics and power-loss durability. The bounded and native checks do not establish those theorems.

### Locked release

136 library tests passed and one external corpus test was ignored.
11 transfer tests also passed with the default codec. The build peaked
at 1,498,800,128 bytes and comparison plus process checks at 474,034,176
bytes. Neither phase recorded an OOM kill. The publication tests used
actual filesystem calls on tmpfs. They do not simulate disk power loss.

### Executable SHA-256

```text
6f69e20947fd4598549f4a56c0719f6fc4a05ff005bf51459ce02e160e549f01  dfdiff
2d1dd2e03ab65bb2a2f0a81de1b6ffd077a185005ba41072e372477f54ccfbac  wirefold-inventory
25856cd31b722d065a4384b753c26a527d0a0e972e2062cf0cbed296c1734e9f  xdelta3
2b1f11297b4cba7349f9a85c5fa32966dfbb69e3f5e79013262ef57bb0ce1a20  upstream
```
