use apeiron::{
    crypto::sha256::sha256,
    reconcile::{add, fingerprint},
};
use std::collections::{BTreeMap, BTreeSet};
use wirefold::reconcile::{Error, Id, Index};

fn identity(n: u64) -> Id {
    sha256(&n.to_le_bytes())
}

#[test]
fn persisted_index_against_independent_oracle() {
    let expected: BTreeSet<_> = (0..16_384).map(identity).collect();
    let sorted: Vec<_> = expected.iter().copied().collect();
    let mut buckets = BTreeMap::new();
    let mut index = Index::default();
    for b in 0..=255u8 {
        let ids = sorted.iter().copied().filter(|id| id[0] == b).collect();
        if let Some(page) = index.replace(b, ids).unwrap() {
            buckets.insert(page.digest, page.bytes);
        }
    }
    let manifest = index.manifest();
    let root = sha256(&manifest);
    let mut reopened = Index::open(&manifest, root).unwrap();
    assert_eq!(reopened.len(), sorted.len());
    let full = sorted.iter().copied().fold([0; 32], add);
    assert_eq!(
        reopened
            .fingerprint(0, sorted.len(), |_| panic!("full range must not read R2"))
            .unwrap(),
        fingerprint(full, sorted.len() as u64)
    );
    for seed in 0..100u64 {
        let a = (seed as usize * 997) % sorted.len();
        let b = (a + 1234).min(sorted.len());
        let sum = sorted[a..b].iter().copied().fold([0; 32], add);
        let mut reads = 0;
        let result = reopened
            .fingerprint(a, b, |key| {
                reads += 1;
                buckets.get(&key).cloned().ok_or(Error::Missing)
            })
            .unwrap();
        assert_eq!(result, fingerprint(sum, (b - a) as u64));
        assert!(reads <= 2);
        assert_eq!(
            reopened
                .item(a, |key| buckets.get(&key).cloned().ok_or(Error::Missing))
                .unwrap(),
            sorted[a]
        );
        assert_eq!(
            reopened
                .lower_bound(sorted[a], |key| buckets
                    .get(&key)
                    .cloned()
                    .ok_or(Error::Missing))
                .unwrap(),
            a
        );
    }
    reopened.evict();
    let target = sorted[0];
    let mut reads = 0;
    let replacement = reopened
        .set(target, false, |key| {
            reads += 1;
            buckets.get(&key).cloned().ok_or(Error::Missing)
        })
        .unwrap()
        .unwrap();
    assert_eq!(reads, 1);
    buckets.insert(replacement.digest, replacement.bytes);
    let changed = reopened.manifest();
    assert_ne!(changed, manifest);
    let mut old = Index::open(&manifest, root).unwrap();
    assert_eq!(
        old.item(0, |key| buckets.get(&key).cloned().ok_or(Error::Missing))
            .unwrap(),
        target
    );
    let mut new = Index::open(&changed, sha256(&changed)).unwrap();
    assert_eq!(new.len(), sorted.len() - 1);
    assert_eq!(
        new.item(0, |key| buckets.get(&key).cloned().ok_or(Error::Missing))
            .unwrap(),
        sorted[1]
    );
    assert!(Index::open(&changed, root).is_err());
    new.evict();
    assert_eq!(
        new.item(0, |key| {
            let mut bytes = buckets[&key].clone();
            bytes[0] ^= 1;
            Ok(bytes)
        }),
        Err(Error::Integrity)
    );
    assert_eq!(
        new.fingerprint(5, 4, |_| Err(Error::Missing)),
        Err(Error::Limit)
    );
}

#[test]
fn membership_noop_and_empty() {
    let mut index = Index::default();
    let id = identity(1);
    let old = index.manifest();
    assert!(index
        .set(id, false, |_| Err(Error::Missing))
        .unwrap()
        .is_none());
    assert_eq!(old, index.manifest());
    assert!(index
        .set(id, true, |_| Err(Error::Missing))
        .unwrap()
        .is_some());
    let first = index.manifest();
    assert!(index
        .set(id, true, |_| Err(Error::Missing))
        .unwrap()
        .is_none());
    assert_eq!(first, index.manifest());
    assert!(index
        .set(id, false, |_| Err(Error::Missing))
        .unwrap()
        .is_none());
    assert_eq!(old, index.manifest());
}

#[cfg(feature = "content-addressing")]
#[test]
fn rasl_pinned_inventory() {
    use wirefold::content::{dasl, rasl};
    let bytes = Index::default().manifest();
    let trusted = dasl(&bytes);
    assert!(rasl::open_inventory(trusted, &bytes).unwrap().is_empty());
    let mut altered = bytes.clone();
    altered[10] ^= 1;
    assert!(rasl::open_inventory(trusted, &altered).is_err());
}

#[test]
fn exact_difference_skips_equal_buckets_and_rejects_corruption() {
    use apeiron::crypto::sha256::sha256;
    use std::collections::BTreeMap;
    use wirefold::reconcile::{Error, Index};
    let make = |x: u8, y: u8| {
        let mut id = [0; 32];
        id[0] = x;
        id[31] = y;
        id
    };
    let build = |items: &[[u8; 32]]| {
        let mut i = Index::default();
        let mut blobs = BTreeMap::new();
        for b in 0..=255u8 {
            if let Some(obj) = i
                .replace(b, items.iter().copied().filter(|id| id[0] == b).collect())
                .unwrap()
            {
                blobs.insert(obj.digest, obj.bytes);
            }
        }
        let m = i.manifest();
        (Index::open(&m, sha256(&m)).unwrap(), blobs)
    };
    let (mut a, aa) = build(&[make(1, 3), make(2, 4)]);
    let (mut b, bb) = build(&[make(1, 3), make(2, 5)]);
    assert_eq!(a.remote_plan(&b).len(), 1);
    assert_eq!(a.remote_plan(&b)[0].1, 32);
    let (mut ar, mut br) = (0, 0);
    let got = a
        .difference(
            &mut b,
            |id| {
                ar += 1;
                Ok(aa[&id].clone())
            },
            |id| {
                br += 1;
                Ok(bb[&id].clone())
            },
        )
        .unwrap();
    assert_eq!(got, (vec![make(2, 4)], vec![make(2, 5)]));
    assert_eq!((ar, br), (1, 1));
    a.evict();
    b.evict();
    assert_eq!(
        a.difference(&mut b, |id| Ok(aa[&id].clone()), |_| Ok(vec![0; 32])),
        Err(Error::Integrity)
    );
}
