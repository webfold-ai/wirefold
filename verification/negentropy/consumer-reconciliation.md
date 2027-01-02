# Persistent reconciliation: native consumers and authenticated transport

Build the existing Wirefold workspace's native binary:
`cargo build --release --bin wirefold-inventory` (no additional Cargo dependencies).
Build a new immutable index with `wirefold-inventory build NEW_DIR < canonical_sha256_lines`.
Record stdout root independently in trusted application state; don't trust a root obtained
from the same unauthenticated peer. Compare using `diff LEFT LEFT_PIN RIGHT RIGHT_PIN`.
The command yields only content-presence hints; callers retain path/tenant authorization and CAS.

The exact diff skips identical authenticated metadata and checks full SHA-256 for changed
buckets. It is not the Negentropy v1 wire protocol; stock Negentropy remains useful for
large differences, or when many separate storage GETs would cost more than a packed inventory.
The native HTTPS adapter (`tools/rasl-inventory.py`) uses pinned peer IP, TLS hostname,
bearer authorization and a caller-supplied remote root, with explicit byte and request
limits. It does not discover or sign DNS state; the caller must supply trusted namespace
authority and scoped peer credentials. Run `python tools/test-rasl-inventory.py target/release/wirefold-inventory`
for a real TLS fixture with rejected bad token, root, budget and corruption controls.

## Native measurements (2027-01-01)

Nine new process repetitions per cell, filesystem warmed by prior building; median wall time
includes process launch, two manifest reads, bucket verification and output. No Cloudflare
GETs were incurred by this native benchmark. Run
`python benchmarks/inventory-difference.py target/release/wirefold-inventory`.
Two independently pinned roots of 100,000 identities, full packed inventory baseline
6,400,000 bytes / two object reads (bytes/count baseline, not measured flat-scan latency):

| Replaced per peer | Reads | Bytes | Median ms |
|---:|---:|---:|---:|
| 0 | 2 | 36,880 | 1.783 |
| 1 | 6 | 88,528 | 2.178 |
| 10 | 42 | 524,304 | 5.779 |
| 100 | 286 | 3,568,400 | 31.514 |
| 1,000 | 514 | 6,436,880 | 65.699 |

Initial build 189.304 ms (includes input, sort, per-bucket fsync).
Preparation is not eliminated during initial export. Remote plan can reject an expensive
reconciliation before fetching changed buckets. Consumers still authenticate full source
bytes when generating a snapshot. No claim of 1000x billing savings.

Native optimized rustc compiled the production reconciliation module and CLI with existing
Apeiron artifact; 3 index tests passed. Real TLS test: two remote GETs, 18,472 bytes,
exact diff; rejected four invalid cases. No full workspace Cargo/CI run or production deployment.

`check DIR PIN` validates a previously pinned manifest without preparing the inventory
again. It doesn't re-read immutable buckets or attest that the source still exists.
The application must retain the binding of the source revision to inventory root.

`AuthenticatedDiff.tla` models trusted/authenticated admission, bounded fetches,
corrupt response rejection, exact output and no repeated fetch. TLC explored
1,884 states (1,866 distinct, depth 5), no invariant error. This is an abstract
model (hash integrity and trusted authority are assumptions), not a proof of TLS,
cryptography or the Python adapter.
A mutation removing authorization from admission violated AuthorizedOutput in TLC.
