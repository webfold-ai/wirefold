# Content addressing

Opt in with `wirefold = { ..., features = ["content-addressing"] }`. The default codec and the existing 16-byte `ContentId` format are unchanged. The new `wirefold::content` module implements a bounded interoperability profile using pinned upstream `dasl` and `iroh-car` crates.

| Format | Functionality |
| --- | --- |
| DASL | Full raw SHA-256 CID construction and verification |
| BDASL | BLAKE3 CIDs and whole-object streaming integrity |
| DRISL | Canonical bounded CBOR with native CID links and typed Serde |
| MASL | Metadata roots, single resources and exact bundle pathname lookup |
| RASL | URI parsing and configured HTTPS origin candidates |
| FISL | JSON and JSONL discovery, expiry filtering and HTTPS origin selection |
| CARv1 | Bounded archive creation and import with explicitly expected roots and per-block verification |

The codec does not fetch network resources, authorize tenants, automatically publish objects, or reflect untrusted metadata as HTTP headers. A location hint is not proof of trust; validate content against a previously trusted CID. The CAR profile limits archives to 4,000,000 bytes, requires nonempty roots and rejects duplicate blocks. Root presence is not a graph closure proof. The base BDASL profile verifies entire streams. Bao range proofs are a separate, opt-in application profile described below.

```sh
cargo test --locked --features content-addressing --test content_addressing
cargo test --locked --no-default-features --features content-addressing --test content_addressing
cargo build --locked --features content-addressing --example content_addressing
```

The example emits synthetic raw, DRISL/MASL and CAR objects and their identifiers into a new directory. It does not access networks, credentials or production data.

## Bao-authenticated partial retrieval

Enable `bao-ranges` (implies `content-addressing`). The pinned upstream
`bao` crate provides outboard generation, slice extraction and verification.
`Publisher` generates independent 64 KiB page proofs of a raw BDASL object.
`verify_page` authenticates a page against the expected CID, length and
offset. `verify_range` verifies up to 16 consecutive pages and trims them to
an exact requested byte range. Invalid, misplaced, truncated and trailing
proofs fail closed; no partial result is returned on verification failure.
A publisher currently takes an in-memory input and builds its outboard once;
a disk-backed streaming publisher remains future work.

A transport may store page proofs at `bao/v1/{cid}/{offset}`. This is an
application profile, not a standardized RASL endpoint or ordinary HTTP Range.
The transport may be untrusted; clients must verify before returning bytes.
The example generates a synthetic object larger than 4 MiB, extracts a page,
and verifies a received proof using independently supplied CID/length/offset.

```sh
cargo test --locked --no-default-features --features bao-ranges --test content_addressing
cargo build --locked --no-default-features --features bao-ranges --example bao_pages
```


## Choosing a format

The [DASL project](https://dasl.ing/) separates identity, structure, metadata,
retrieval and discovery. These are complementary layers, not competing storage
engines. A native store, S3/R2 bucket, CDN or peer can serve the same bytes.

| Workload | Recommended primitive | Avoid |
| --- | --- | --- |
| Small receipts, JSONL shards, OCI manifests, fixed dataset files | [DASL CID](https://dasl.ing/cid.html) over exact bytes (SHA-256) | Hashing a reserialization instead of the authoritative bytes |
| Large models, media, archives, native replication | [BDASL](https://dasl.ing/bdasl.html) BLAKE3 CID; opt-in Bao when sparse authenticated reads justify proof overhead | Assuming browser support or that BLAKE3 alone verifies an arbitrary range |
| Deterministic dataset/release/checkpoint graph | [DRISL](https://dasl.ing/drisl.html) typed CBOR with CID links | Using it as a transactional log or replacing domain schemas |
| File bundle, web archive, dataset metadata, media types and paths | [MASL](https://dasl.ing/masl.html) metadata wrapping exact content | Treating metadata as permission to set HTTP headers or execute content |
| Fetch a known object from native or edge origins | [RASL](https://dasl.ing/rasl.html) CID plus retrieval hints | Treating a hint as authenticated DNS, authorization or freshness |
| Replica lookup for a known CID | [FISL](https://dasl.ing/fisl.html) discovery records via an authorized index | Indexing every local chunk or publicizing private replica locations |
| Offline interchange, one request for a small related batch | [CAR](https://dasl.ing/car.html), using the explicitly supported archive profile | Assuming a root proves graph completeness or that all CAR dialects interoperate |

### Placement and cost

- On native/self-hosted stores, keep the existing chunking, journal, snapshot
  and index primitives. Use CIDs at interoperability boundaries. Internal
  content addresses need not be converted into public CIDs.
- On Workers/R2, start with a whole-object verified GET for small objects,
  immutable cache entries keyed by CID (after authorization), and a single
  durable pointer update for mutable publication. A cache is not a trust
  boundary. Do not introduce a Durable Object per immutable block.
- For sparse reads of large data, compare bytes transferred, proof overhead,
  requests, CPU and latency against full verified GETs. Ordinary HTTP ranges
  and unverified R2 metadata are not cryptographic verification. A packed
  outboard can reduce object count but can also increase read amplification.
- Native and edge publication have different cost surfaces: native fsync, RSS,
  disk bytes and CPU versus R2 Class A/B, Worker CPU, DO requests and duration.
  Benchmark identical logical workloads; do not infer savings from CID choice.
- Mutable names (dataset branches, DNS zones, agent heads) require independent
  authorization, signed/transactional updates, rollback protection and expiry.
  A CID proves exact bytes, not the publisher, latest revision or confidentiality.

The ecosystem also includes [ATFISL](https://dasl.ing/atfisl.html) for
AT Protocol publication of discovery records, and [PFP](https://dasl.ing/pfp.html)
for perceptual similarity, not exact identity. These are not implemented by this
Wirefold profile. [IPFS interoperability](https://dasl.ing/ipfs.html) needs
explicit chunking and transport choices; a common CID is not a shared replication
protocol. Evaluate these only where public discovery or similarity is a real
requirement. See the upstream specs for current stability and wire details.

[MUXL](https://dasl.ing/muxl.html) is a constrained ISO-BMFF layout for
reproducible media bytes; consider it for segment distribution after testing
real decoder interoperability. [S2PA](https://dasl.ing/s2pa.html) extends
media provenance signing for decentralized identity. Consider it for signed
capture/export evidence where the identity and revocation policy are explicit.
Neither is implemented here; neither should substitute for existing codec,
media transformation or credential responsibilities.

## Dataset snapshot projection

`content::snapshot::project_json` projects an independently SHA-256-pinned dataset JSON manifest into a deterministic MASL/DRISL graph with raw DASL links. It validates manifest bytes, paths, file lengths and digest encodings without reading files. A link is a claim about content, not evidence of possession: verify file bytes on retrieval. Use BDASL for large sparse verified access, RASL for retrieval locations and CAR for portable block exchange. The projection does not replace application-native chunk identities or impose an object-storage layout.

## Exact authenticated spans

`bao_pages::Publisher::encode_span` and `verify_span` accept one contiguous unaligned range up to 1 MiB. Use an independently pinned raw BDASL CID and total length. The proof contains the required Bao tree material and boundary chunks, not an aligned 64 KiB page set. This is useful for archive footers, scientific arrays and columnar data. The current publisher still requires the whole object in memory; a persistent outboard-backed transport is separate. The `bao_pages` example supports `prove-span INPUT OFFSET LENGTH PROOF` and `verify-span CID TOTAL OFFSET LENGTH PROOF OUTPUT`. Tests reject tampering, truncation, trailing bytes and wrong total length.
