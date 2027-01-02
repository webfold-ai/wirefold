#![cfg(feature = "content-addressing")]
use time::OffsetDateTime;
use url::Url;
use wirefold::content::{fisl::*, projection::*};
const HINTS:&[u8]=br#"{"addrs":[{"url":"https://a.test/x","expires":"2020-01-01T00:00:00Z"},{"url":"https://a.test/unapproved"},{"url":"https://b.test/x"},{"url":"https://b.test/x"},{"url":"https://c.test/x"}]}"#;
fn now() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1800000000).unwrap()
}
fn hosts() -> Vec<Url> {
    ["a", "b", "c"]
        .map(|x| Url::parse(&format!("https://{x}.test/x")).unwrap())
        .to_vec()
}
#[test]
fn pinned_restore() {
    let h = |n: char| n.to_string().repeat(64);
    let ctx = Context::new(&h('a'), &h('b'), &h('c'), 2).unwrap();
    let (root, bytes) = seal(ctx, &vec![1u64, 2]).unwrap();
    let mut seen = vec![];
    let state: Vec<u64> = restore(root, ctx, HINTS, Format::Jsonl, &hosts(), now, |url, _| {
        seen.push(url.clone());
        Ok((seen.len() == 2).then(|| bytes.clone()))
    })
    .unwrap();
    assert_eq!(seen, hosts()[1..]);
    assert_eq!(state, [1, 2]);
    for bad in [
        Context {
            scope: ctx.recipe,
            ..ctx
        },
        Context {
            recipe: ctx.source,
            ..ctx
        },
        Context {
            source: ctx.scope,
            ..ctx
        },
        Context { cursor: 3, ..ctx },
    ] {
        assert!(open::<Vec<u64>>(root, &bytes, bad).is_err());
    }
    let mut count = 0;
    assert!(
        restore::<Vec<u64>>(root, ctx, HINTS, Format::Jsonl, &hosts(), now, |_, _| {
            count += 1;
            Ok(Some(vec![0]))
        })
        .is_err()
    );
    assert_eq!(count, 1);
}
#[cfg(feature = "bao-ranges")]
#[test]
fn unaligned() {
    let data = (0..1_000_000).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    let p = wirefold::content::bao_pages::Publisher::new(&data);
    let s = Span {
        cid: p.cid(),
        total: data.len() as u64,
        start: 7109,
        len: 4096,
    };
    let proof = p.encode_span(s.start, s.len).unwrap();
    let get = |span, bytes: Vec<u8>| {
        retrieve_span(span, HINTS, Format::Jsonl, &hosts(), now, |_, _, _| {
            Ok(Some(bytes.clone()))
        })
    };
    assert_eq!(get(s, proof.clone()).unwrap(), data[7109..11205]);
    assert!(get(
        Span {
            total: s.total + 1,
            ..s
        },
        proof.clone()
    )
    .is_err());
    assert!(get(
        Span {
            start: u64::MAX,
            ..s
        },
        proof.clone()
    )
    .is_err());
    let mut bad = proof.clone();
    bad[111] ^= 1;
    assert!(get(s, bad).is_err());
    assert!(get(s, proof[..proof.len() - 1].to_vec()).is_err());
    println!("{} proof bytes", proof.len());
}
