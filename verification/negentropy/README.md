# Persistent Negentropy inventory

The index is timestamp-zero (content inventories, not arbitrary event streams).
The manifest is 18,440 bytes; content-addressed buckets hold sorted complete 32-byte IDs.
Open requires an independently trusted manifest SHA-256. The full-range fingerprint needs
no bucket read, a partial range needs at most two unloaded buckets, and changing an ID
rewrites its bucket only. Caller must persist bucket objects before CAS-publishing a
manifest pointer. Reused or stale pointers must not grant authority. Older revisions
continue to reference their original immutable buckets. Cache is explicit and evictable.
A trusted manifest is a commitment to an index; a malicious manifest publisher could lie
about membership sums. Do not use a reconciliation result as deletion authority.

`Inventory.tla` models atomic publication, crash, concurrent revision, and unauthorized staging.
Everystate 0.4.14 and TLC each checked 588,097 generated / 77,824 distinct states, depth 26.
This is a bounded model, not a refinement proof of the caller's durable storage implementation.
`cargo test --no-default-features --features content-addressing --test reconcile_index` checks
persistence, lookup, budget, corruption, no-ops, and a trusted RASL manifest CID.
No new crates added. Existing Apeiron dependency advances to its pending range-algebra commit.

`upstream.rs` is an external comparison with upstream Negentropy 0.5.3 (not added to this crate's
dependency graph). Link the two production libraries and upstream crate as optimized rlibs with
`rustc --edition 2021 -C opt-level=3 --extern apeiron=... --extern wirefold=... --extern negentropy=... upstream.rs`.
The receipt uses actual index source and upstream range API: 100k SHA-256 IDs, 128 ranges of 50k
items per trial, five trials. All 640 fingerprints match. CSV columns: trial, vector ns,
cold index ns, warm index ns, cold bucket reads, cold bucket bytes. Cold times include manifest
open and verification/copying of fetched buckets in memory, not network latency. Cold results
do not imply a savings on R2; use retained native/DO cache or packed storage before cloud use.
The upstream 0.5.3 storage trait's fingerprint return type is not publicly exported,
so replacing the upstream protocol engine's fingerprint method needs upstream API support.
No fork or new protocol implementation included.
