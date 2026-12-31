//! Persistent Negentropy v1 index for content identities (timestamp zero).
//! Immutable SHA-256-addressed buckets and a trusted manifest. A caller must
//! publish the manifest atomically with its authoritative revision. Fingerprints
//! are only synchronization hints, even with an authenticated peer.
use apeiron::{
    crypto::sha256::sha256,
    reconcile::{add, fingerprint, sub, Word},
};
use std::collections::BTreeMap;

/// Serialized content identity.
pub type Id = Word;
const BUCKETS: usize = 256;
const RECORD: usize = 72;
const HEADER: &[u8; 8] = b"WFNEG001";
const MAX_BUCKET: usize = 1_048_576;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Meta {
    count: u64,
    sum: Word,
    digest: Word,
}

/// Invalid format, bounds, or an unavailable/unverified bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Invalid or untrusted manifest or bucket.
    Integrity,
    /// Out of bounds or resource limit.
    Limit,
    /// Storage lookup failed.
    Missing,
}

/// Immutable bucket to publish before atomically replacing the manifest pointer.
#[derive(Debug)]
pub struct Bucket {
    /// SHA-256 of bytes.
    pub digest: Id,
    /// Sorted raw identities.
    pub bytes: Vec<u8>,
}

#[derive(Debug, Default)]
struct Page {
    ids: Vec<Id>,
    prefix: Vec<Word>,
}
impl Page {
    fn new(ids: Vec<Id>) -> Self {
        let mut prefix = Vec::with_capacity(ids.len() + 1);
        prefix.push([0; 32]);
        for &id in &ids {
            prefix.push(add(*prefix.last().unwrap(), id));
        }
        Self { ids, prefix }
    }
    fn meta(&self, digest: Word) -> Meta {
        Meta {
            count: self.ids.len() as u64,
            sum: *self.prefix.last().unwrap(),
            digest,
        }
    }
    fn decode(bytes: &[u8], bucket: usize, meta: Meta) -> Result<Self, Error> {
        if meta.count > MAX_BUCKET as u64
            || bytes.len() as u64 != meta.count * 32
            || sha256(bytes) != meta.digest
        {
            return Err(Error::Integrity);
        }
        let ids = bytes
            .chunks_exact(32)
            .map(|c| <Id>::try_from(c).unwrap())
            .collect::<Vec<_>>();
        if ids.iter().any(|id| usize::from(id[0]) != bucket) || ids.windows(2).any(|p| p[0] >= p[1])
        {
            return Err(Error::Integrity);
        }
        let page = Self::new(ids);
        if page.meta(meta.digest) != meta {
            return Err(Error::Integrity);
        }
        Ok(page)
    }
}

/// A lazy, verified index. Warm rank and fingerprint operations never re-read
/// source objects; only boundary buckets are needed for a cold range.
pub struct Index {
    meta: [Meta; BUCKETS],
    pages: BTreeMap<usize, Page>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            meta: [Meta::default(); BUCKETS],
            pages: BTreeMap::new(),
        }
    }
}
impl Index {
    /// Open a manifest whose SHA-256 was pinned by trusted application state.
    /// No bucket is loaded until a query needs it. O(256) time/space.
    pub fn open(bytes: &[u8], expected: Id) -> Result<Self, Error> {
        if bytes.len() != HEADER.len() + BUCKETS * RECORD
            || !bytes.starts_with(HEADER)
            || sha256(bytes) != expected
        {
            return Err(Error::Integrity);
        }
        let mut out = Self::default();
        for (m, row) in out.meta.iter_mut().zip(bytes[8..].chunks_exact(RECORD)) {
            *m = Meta {
                count: u64::from_le_bytes(row[..8].try_into().unwrap()),
                sum: row[8..40].try_into().unwrap(),
                digest: row[40..72].try_into().unwrap(),
            };
            if m.count > MAX_BUCKET as u64 || (m.count == 0 && *m != Meta::default()) {
                return Err(Error::Integrity);
            }
        }
        Ok(out)
    }
    /// Serialize the manifest. O(256), independent of inventory size.
    pub fn manifest(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + RECORD * BUCKETS);
        out.extend_from_slice(HEADER);
        for m in &self.meta {
            out.extend_from_slice(&m.count.to_le_bytes());
            out.extend_from_slice(&m.sum);
            out.extend_from_slice(&m.digest);
        }
        out
    }
    /// Number of unique identities, O(256).
    pub fn len(&self) -> usize {
        self.meta.iter().map(|m| m.count as usize).sum()
    }
    /// Is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn page(
        &mut self,
        bucket: usize,
        get: &mut impl FnMut(Id) -> Result<Vec<u8>, Error>,
    ) -> Result<&Page, Error> {
        if !self.pages.contains_key(&bucket) {
            let m = self.meta[bucket];
            let page = if m.count == 0 {
                Page::new(Vec::new())
            } else {
                Page::decode(&get(m.digest)?, bucket, m)?
            };
            self.pages.insert(bucket, page);
        }
        Ok(&self.pages[&bucket])
    }
    /// First index not less than id. O(256 + log(bucket size)) warm; cold
    /// loads and verifies one bucket.
    pub fn lower_bound(
        &mut self,
        id: Id,
        mut get: impl FnMut(Id) -> Result<Vec<u8>, Error>,
    ) -> Result<usize, Error> {
        let b = usize::from(id[0]);
        let base: usize = self.meta[..b].iter().map(|m| m.count as usize).sum();
        Ok(base + self.page(b, &mut get)?.ids.partition_point(|x| *x < id))
    }
    /// Return item by sorted rank. O(256) warm.
    pub fn item(
        &mut self,
        mut rank: usize,
        mut get: impl FnMut(Id) -> Result<Vec<u8>, Error>,
    ) -> Result<Id, Error> {
        for b in 0..BUCKETS {
            let n = self.meta[b].count as usize;
            if rank < n {
                return Ok(self.page(b, &mut get)?.ids[rank]);
            }
            rank -= n;
        }
        Err(Error::Limit)
    }
    fn prefix(
        &mut self,
        mut rank: usize,
        get: &mut impl FnMut(Id) -> Result<Vec<u8>, Error>,
    ) -> Result<Word, Error> {
        let mut sum = [0; 32];
        for b in 0..BUCKETS {
            let m = self.meta[b];
            if rank < m.count as usize {
                if rank != 0 {
                    sum = add(sum, self.page(b, get)?.prefix[rank]);
                }
                return Ok(sum);
            }
            rank -= m.count as usize;
            sum = add(sum, m.sum);
            if rank == 0 {
                return Ok(sum);
            }
        }
        if rank == 0 {
            Ok(sum)
        } else {
            Err(Error::Limit)
        }
    }
    /// Negentropy range fingerprint, O(256) warm, <= 2 cold bucket lookups.
    /// Full-range queries use only manifest metadata.
    pub fn fingerprint(
        &mut self,
        start: usize,
        end: usize,
        mut get: impl FnMut(Id) -> Result<Vec<u8>, Error>,
    ) -> Result<[u8; 16], Error> {
        if start > end || end > self.len() {
            return Err(Error::Limit);
        }
        let sum = sub(self.prefix(end, &mut get)?, self.prefix(start, &mut get)?);
        Ok(fingerprint(sum, (end - start) as u64))
    }
    /// Replace one bucket with a sorted unique list. Cost O(bucket size).
    /// Returns immutable bytes to persist; empty buckets have no object.
    /// Caller commits the manifest only after all bucket writes succeed.
    pub fn replace(&mut self, b: u8, ids: Vec<Id>) -> Result<Option<Bucket>, Error> {
        if ids.len() > MAX_BUCKET
            || ids.iter().any(|id| id[0] != b)
            || ids.windows(2).any(|p| p[0] >= p[1])
        {
            return Err(Error::Limit);
        }
        let page = Page::new(ids);
        let b = usize::from(b);
        if page.ids.is_empty() {
            self.meta[b] = Meta::default();
            self.pages.insert(b, page);
            return Ok(None);
        }
        let bytes: Vec<u8> = page.ids.iter().flatten().copied().collect();
        let digest = sha256(&bytes);
        self.meta[b] = page.meta(digest);
        self.pages.insert(b, page);
        Ok(Some(Bucket { digest, bytes }))
    }
    /// Apply a single membership edit; returns no object for no-op or empty
    /// bucket. Compare manifest digests to distinguish these cases. O(bucket size).
    pub fn set(
        &mut self,
        id: Id,
        present: bool,
        mut get: impl FnMut(Id) -> Result<Vec<u8>, Error>,
    ) -> Result<Option<Bucket>, Error> {
        let mut ids = self.page(usize::from(id[0]), &mut get)?.ids.clone();
        match (ids.binary_search(&id), present) {
            (Ok(i), false) => {
                ids.remove(i);
            }
            (Err(i), true) => ids.insert(i, id),
            _ => return Ok(None),
        }
        self.replace(id[0], ids)
    }
    /// Remote immutable bucket objects needed for exact reconciliation.
    /// Only use this with independently trusted roots; count/size are budgets.
    pub fn remote_plan(&self, remote: &Self) -> Vec<(Id, u64)> {
        self.meta
            .iter()
            .zip(&remote.meta)
            .filter(|(a, b)| a != b && b.count != 0)
            .map(|(_, b)| (b.digest, b.count * 32))
            .collect()
    }
    /// Compare two independently pinned manifests. Equal bucket digests need
    /// no reads; divergent buckets are fully authenticated before emitting hints.
    /// Results are (local-only, remote-only), not authority to delete or publish.
    pub fn difference(
        &mut self,
        remote: &mut Self,
        mut local_get: impl FnMut(Id) -> Result<Vec<u8>, Error>,
        mut remote_get: impl FnMut(Id) -> Result<Vec<u8>, Error>,
    ) -> Result<(Vec<Id>, Vec<Id>), Error> {
        let mut local_only = Vec::new();
        let mut remote_only = Vec::new();
        for b in 0..BUCKETS {
            if self.meta[b] == remote.meta[b] {
                continue;
            }
            let a = &self.page(b, &mut local_get)?.ids;
            let z = &remote.page(b, &mut remote_get)?.ids;
            let (mut i, mut j) = (0, 0);
            while i < a.len() && j < z.len() {
                match a[i].cmp(&z[j]) {
                    std::cmp::Ordering::Less => {
                        local_only.push(a[i]);
                        i += 1;
                    }
                    std::cmp::Ordering::Greater => {
                        remote_only.push(z[j]);
                        j += 1;
                    }
                    std::cmp::Ordering::Equal => {
                        i += 1;
                        j += 1;
                    }
                }
            }
            local_only.extend_from_slice(&a[i..]);
            remote_only.extend_from_slice(&z[j..]);
        }
        Ok((local_only, remote_only))
    }
    /// Drop verified bucket cache, keeping the manifest and aggregate sums.
    pub fn evict(&mut self) {
        self.pages.clear();
    }
}
