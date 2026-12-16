# wirefold

![wirefold: parse every format into one Term](assets/social-card.png)

A Rust library that reads and writes data in one compact binary format and in text formats (JSON, YAML, TOON, POML, RDF), all through one shared value type called `Term`.

## Status

Early (version 0.1.0). Not verified as published on crates.io; use the git dependency below. The test command in this README was not run when it was written (not verified). The CI setup and the minimum Rust version (1.89) are stated in the repository but were not re-checked here. The entropy coder is experimental.

## What it does

`wirefold` has one dependency, [apeiron](https://github.com/webfold-ai/apeiron). Its parts are:

- A binary wire format that can be read without copying (`codec::web`).
- A universal value type, `Term`, that can hold data from any of the supported formats.
- A codec for columns of integers.
- Parsers and writers for JSON, YAML, TOON, POML, RDF and other text formats, built on one syntax tree (`codec::syntax`).
- Derive macros: `Collapse`, `Term`, `Validate` and `Error`.
- An optional `serde` bridge that converts any serde type to and from `Term`, every text format and MessagePack.

Features: `codec` (default), `compress` (an experimental dependency-free entropy coder; it is not faster or smaller than zstd), `syntax`, `derive`, `error`, `validate`, `serde`.

## Quick start

```toml
[dependencies]
wirefold = { git = "https://github.com/webfold-ai/wirefold", features = ["derive"] }
```

```sh
cargo test --all-features
cargo run --example usage --all-features    # runs the snippets from docs/USAGE.md
```

Not verified.

## Scope and non-goals

- In scope: serialisation, parsing and a shared value type.
- Not a replacement for serde in general. [docs/DESIGN.md](docs/DESIGN.md) says what it gives up.
- Speed and size comparisons are in [docs/BENCHMARKS.md](docs/BENCHMARKS.md) and [docs/REPORT.md](docs/REPORT.md). Those files state the method, the data and where wirefold loses. This README gives no numbers.
- Python and TypeScript bindings and generated types exist in part; [docs/BINDINGS.md](docs/BINDINGS.md) lists what is not done.

More: [docs/USAGE.md](docs/USAGE.md), [docs/COMPOSITION.md](docs/COMPOSITION.md), [CONTRIBUTING.md](CONTRIBUTING.md), [CHANGELOG.md](CHANGELOG.md).

## Publishing

Crates from this repository go to the organization's private registry, never crates.io:
`wirefold`, `wirefold_derive`, `wirefold_facet` and `segment` declare `publish = ["freighter"]`,
where `freighter` is the registry name a developer or CI Cargo config defines (the registry's
address and credential are not repository content). The release targets are in
`.caretaker/release-targets.toml`; releases are planned and applied by caretaker at the release
tag, not by a hand `cargo publish`.

## Licence

Apache-2.0. See [LICENSE](LICENSE).

## Attribution

The serialisation code was split out of an earlier Webfold project, and the rest of that project stays there. There is no ATTRIBUTION.md.

## Security contact

See [SECURITY.md](SECURITY.md). Report vulnerabilities privately; do not open a public issue.
