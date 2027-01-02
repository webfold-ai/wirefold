//! External comparison harness; uses already-built upstream negentropy 0.5.3.
//! Run against optimized rlibs (see README), not linked into the library.
use apeiron::crypto::sha256::sha256;
use negentropy::{Id, NegentropyStorageBase, NegentropyStorageVector};
use std::{collections::BTreeMap,time::Instant};
use wirefold::reconcile::{Index,Error};
fn main() {
    let mut ids:Vec<_>=(0..100_000u64).map(|n|sha256(&n.to_le_bytes())).collect();
    ids.sort_unstable();
    let mut vector=NegentropyStorageVector::new();
    for id in &ids { vector.insert(0,Id::from_byte_array(*id)).unwrap(); }
    vector.seal().unwrap();
    let mut buckets=BTreeMap::new();
    let mut index=Index::default();
    for b in 0..=255u8 {
        let list=ids.iter().copied().filter(|id|id[0]==b).collect();
        if let Some(bucket)=index.replace(b,list).unwrap(){buckets.insert(bucket.digest,bucket.bytes);}
    }
    let manifest=index.manifest();
    let digest=sha256(&manifest);
    let mut cold=Index::open(&manifest,digest).unwrap();
    assert_eq!(cold.fingerprint(0,ids.len(), |_| panic!("no read")).unwrap(),vector.fingerprint(0,ids.len()).unwrap().to_bytes());
    for trial in 0..5usize {
        let ranges:Vec<_>=(0..128usize).map(|i|{let a=(i*499+trial*79)%50_000;(a,a+50_000)}).collect();
        let t=Instant::now();
        let expected:Vec<_>=ranges.iter().map(|&(a,b)|vector.fingerprint(a,b).unwrap().to_bytes()).collect();
        let baseline=t.elapsed();
        let t=Instant::now();
        let mut reads=0;
        let mut bytes=0;
        let mut cold=Index::open(&manifest,digest).unwrap();
        let actual:Vec<_>=ranges.iter().map(|&(a,b)|cold.fingerprint(a,b,|k|{
            reads+=1;let page=buckets.get(&k).ok_or(Error::Missing)?;bytes+=page.len();Ok(page.clone())
        }).unwrap()).collect();
        let cold_time=t.elapsed();
        let t=Instant::now();
        let warm:Vec<_>=ranges.iter().map(|&(a,b)|cold.fingerprint(a,b,|_|panic!("unexpected read")).unwrap()).collect();
        let warm_time=t.elapsed();
        assert_eq!(actual,expected);
        assert_eq!(warm,expected);
        println!("{trial},{},{},{},{reads},{bytes}",baseline.as_nanos(),cold_time.as_nanos(),warm_time.as_nanos());
    }
}
