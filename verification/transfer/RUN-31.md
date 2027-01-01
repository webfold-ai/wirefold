# Native comparison with 31 orders per pair

[Guarded run on AMD EPYC 7763](https://github.com/webfold-ai/wirefold/actions/runs/53205839747/job/164763346456)
at Wirefold 5c2cb8e072349204014b3cd379d3a3a5200dbca7 with
Difffold 2f187e10344db12c311278835e8538c62233813c. Reproduce with
`bash verification/transfer/locked.sh` and
`bash verification/transfer/ci-paired.sh`. See [raw samples](paired-31.csv)
and [input pins](revision-pins.txt). These are WFD3 results. WFD2 is still the default.

The 15 real revision pairs took 465 randomized rounds in total. Every one of the 1395 decodes matched its target. All 1,149 FastCDC extents matched upstream 4.0.1. Each transfer charges every manifest byte plus the actual three lowercase hex pins and line terminators, 195 bytes. Xdelta 3.3.0 uses the entire VCDIFF file. Times include process startup and tmpfs I/O and sum the 15 paired medians. Wirefold verifies all three pins, syncs and links exclusively. The bare Xdelta CLI runs with its normal header and checksum.

| Route | Wire bytes | Decode ms | Decode wins | Both wins |
| --- | ---: | ---: | ---: | ---: |
| Difffold → Wirefold | 3724629 | 261.070 | 5/15 | 5/15 |
| Direct Wirefold | 3724629 | 250.632 | 9/15 | 6/15 |
| Xdelta | 7340720 | 282.241 | — | — |

Aggregate savings were 49.26% on bytes with 8/15 smaller. Difffold used 7.50% less time than Xdelta. Direct Wirefold used 11.20% less time. Repetitions reuse the encoded inputs. The four upstream project families include two related esbuild packages. This is a tuning corpus, so general speed superiority is unproven.

| Package and starting revision | Wire bytes | Xdelta bytes | Difffold ms | Direct ms | Xdelta ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| typescript 5.8.2 | 2017 | 619 | 21.303 | 20.655 | 20.704 |
| @esbuild/linux-x64 0.24.2 | 1186166 | 1949908 | 30.888 | 30.223 | 38.012 |
| esbuild-wasm 0.24.1 | 65796 | 177811 | 28.458 | 27.775 | 28.137 |
| esbuild-wasm 0.24.0 | 545208 | 1319345 | 32.300 | 31.722 | 37.729 |
| lodash 4.17.19 | 321 | 60 | 2.912 | 2.225 | 1.878 |
| react-dom 17.0.1 | 220 | 51 | 1.984 | 1.303 | 1.012 |
| lodash 4.17.18 | 212 | 40 | 2.924 | 2.244 | 1.908 |
| typescript 5.7.2 | 1695 | 672 | 21.336 | 20.621 | 20.857 |
| react-dom 18.0.0 | 9977 | 20778 | 2.208 | 1.522 | 1.237 |
| esbuild-wasm 0.24.2 | 1048616 | 2039352 | 36.266 | 35.527 | 45.632 |
| typescript 5.7.3 | 9954 | 9837 | 21.681 | 20.935 | 21.261 |
| lodash 4.17.20 | 813 | 707 | 2.949 | 2.256 | 1.919 |
| @esbuild/linux-x64 0.24.1 | 201797 | 541566 | 25.603 | 24.838 | 27.768 |
| @esbuild/linux-x64 0.24.0 | 631544 | 1245844 | 28.090 | 27.278 | 32.841 |
| react-dom 17.0.2 | 20293 | 34130 | 2.168 | 1.508 | 1.346 |

The larger ELF and Wasm files accounted for most savings. The median
Xdelta-to-Difffold time ratio across pairs was 0.978 and the direct ratio
was 1.011. Two-sided sign flips of project family means with a maximum
statistic across three outcomes gave adjusted p values of 0.75 for size,
0.50 for Difffold time and 0.875 for direct time. Four families provide
little power. Each pair used one encode. Those times summed to 2,259.995 ms
via Difffold and 2,242.153 ms via Xdelta.

The 64 MiB RSS tests used Linux wait4, separate from the timed workload.
Pack peaked at 134,992 KiB for WFD2 and 241,036 KiB for WFD3. Maximum apply
was 134,012 KiB in both cases. The build phase peaked at 1,496,825,856 bytes
and the paired phase including Hegel at 1,193,676,800 bytes in cgroup v2.
Neither recorded an OOM kill.

## Executable SHA-256

```text
6f69e20947fd4598549f4a56c0719f6fc4a05ff005bf51459ce02e160e549f01  dfdiff
89107b6fffd9508df220c0d3774b501a0e8d003aa5ccd6c7fa51733355497a6c  wirefold-inventory
ad48ecb881b5ca1c49a21b5268008bcce9f2e7c04bcf54e9947914f9c626c9f9  xdelta3
2b1f11297b4cba7349f9a85c5fa32966dfbb69e3f5e79013262ef57bb0ce1a20  upstream
```
