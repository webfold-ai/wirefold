#![cfg(feature = "content-addressing")]
use std::{collections::BTreeMap, io::Cursor};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use url::Url;
use wirefold::content::{self as cas, car, fisl, masl, rasl, Cid, Codec, Multihash, Value};
#[test]
fn cid_vectors_and_legacy() {
    let sha = cas::dasl(b"foo");
    assert_eq!(
        sha.to_string(),
        "bafkreibme22gw2h7y2h7tg2fhqotaqjucnbc24deqo72b6mkl2egezxhvy"
    );
    let b3 = cas::bdasl(b"");
    assert_eq!(b3.multihash_type(), Multihash::Blake3);
    assert_eq!(
        b3.hash(),
        &[
            0xaf, 0x13, 0x49, 0xb9, 0xf5, 0xf9, 0xa1, 0xa6, 0xa0, 0x40, 0x4d, 0xea, 0x36, 0xdc,
            0xc9, 0x49, 0x9b, 0xcb, 0x25, 0xc9, 0xad, 0xc1, 0x12, 0xb7, 0xcc, 0x9a, 0x93, 0xca,
            0xe4, 0x1f, 0x32, 0x62
        ]
    );
    assert_eq!(cas::parse_cid(&b3.to_string()).unwrap(), b3);
    assert_eq!(cas::parse_binary(sha.as_bytes()).unwrap(), sha);
    assert!(cas::parse_cid(&sha.to_string().to_uppercase()).is_err());
    assert!(cas::parse_cid(&Cid::empty_sha2_256(Codec::Raw).to_string()).is_err());
    for n in 0..36 {
        assert!(cas::parse_binary(&sha.as_bytes()[..n]).is_err());
    }
    assert_eq!(
        wirefold::contentid::ContentId::of(b"foo").as_bytes(),
        &sha.hash()[..16]
    );
    assert!(cas::verify(sha, b"bar").is_err());
}
#[test]
fn whole_stream_bdasl() {
    let mut bytes = vec![0x41; 5_000_123];
    let cid = cas::bdasl(&bytes);
    assert_eq!(
        cas::verify_raw_reader(cid, Cursor::new(&bytes), bytes.len() as u64).unwrap(),
        bytes.len() as u64
    );
    assert!(cas::verify_raw_reader(cid, Cursor::new(&bytes), 4_000_000).is_err());
    bytes[4_999_999] ^= 1;
    assert!(cas::verify_raw_reader(cid, Cursor::new(&bytes), 6_000_000).is_err());
}
#[test]
fn drisl_masl_and_hostile_links() {
    let payload = cas::dasl(b"hello");
    let (root, doc) = masl::single(
        payload,
        BTreeMap::from([("content-type".into(), Value::Text("text/plain".into()))]),
    )
    .unwrap();
    assert_eq!(
        masl::resolve(root, &doc, "/?ignored=1").unwrap(),
        Some(payload)
    );
    assert_eq!(masl::resolve(root, &doc, "/other").unwrap(), None);
    let (_, other) = masl::single(cas::dasl(b"other"), BTreeMap::new()).unwrap();
    assert!(masl::resolve(root, &other, "/").is_err());
    let resource = Value::Map(BTreeMap::from([("src".into(), Value::Cid(payload))]));
    let (root, bundle) =
        masl::bundle(BTreeMap::from([("/x".into(), resource)]), BTreeMap::new()).unwrap();
    assert_eq!(masl::resolve(root, &bundle, "/x?z").unwrap(), Some(payload));
    assert_eq!(masl::resolve(root, &bundle, "/").unwrap(), None);
    for b in [
        vec![0xd8, 42, 0x44, 0, 1, 0x55, 0x12],
        vec![0x18, 0x01],
        vec![0x9f, 0xff],
        vec![0x81; 100],
        vec![0x01, 0x02],
    ] {
        assert!(cas::decode_drisl(&b).is_err(), "{b:?}");
    }
}
#[test]
fn discovery_and_rasl() {
    let cid = cas::dasl(b"foo");
    let r = rasl::parse(&format!(
        "rasl://{cid}/ignored?hint=good.example&hint=evil.example&hint=bad.example%2Fpath"
    ))
    .unwrap();
    let approved = [Url::parse("https://good.example").unwrap()];
    let candidates = rasl::candidates(&r, &approved);
    assert_eq!(candidates.len(), 1);
    assert_eq!(
        candidates[0].as_str(),
        format!("https://good.example/.well-known/rasl/{cid}")
    );
    assert!(rasl::parse(&format!("rasl://x@{cid}")).is_err());
    let now = OffsetDateTime::parse("2026-12-31T00:00:00Z", &Rfc3339).unwrap();
    let json=br#"{"locations":[{"publisher":"did:example:abc","addrs":[{"url":"https://good.example/a","expires":"2027-01-01T00:00:00Z"},{"url":"https://good.example/expired","expires":"2026-01-01T00:00:00Z"},{"url":"radiroh://abc"},{"url":"https://evil.example/a"}],"size":99999999999},{"addrs":[{"url":"https://good.example/a"}],"expires":"2026-01-01T00:00:00Z"}]}"#;
    let live = fisl::decode(json, fisl::Format::Json, now).unwrap();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].addrs.len(), 3);
    let line = serde_json::to_string(&live[0]).unwrap() + "\n";
    assert_eq!(
        fisl::decode(line.as_bytes(), fisl::Format::Jsonl, now)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(fisl::candidates(&live, &approved).len(), 1);
    assert_eq!(
        fisl::lookup(&approved[0], cid, fisl::Format::Jsonl)
            .unwrap()
            .path(),
        format!("/routing/locations/{cid}/jsonl")
    );
    assert!(fisl::decode(
        b"{\"locations\":[{\"addrs\":[]} ]}",
        fisl::Format::Json,
        now
    )
    .is_err());
}
#[tokio::test]
async fn car_roundtrip_and_tampering() {
    let bytes = b"dns fixture".to_vec();
    let cid = cas::dasl(&bytes);
    let (root, manifest) = masl::single(cid, BTreeMap::new()).unwrap();
    let blocks = [
        car::Block {
            cid: root,
            bytes: manifest,
        },
        car::Block { cid, bytes },
    ];
    assert!(car::encode(&[], &blocks).await.is_err());
    let encoded = car::encode(&[root], &blocks).await.unwrap();
    let decoded = car::decode(&[root], &encoded).await.unwrap();
    assert_eq!(decoded[1].bytes, blocks[1].bytes);
    assert!(car::decode(&[cid], &encoded).await.is_err());
    assert!(car::decode(&[root], &encoded[..encoded.len() - 1])
        .await
        .is_err());
    let mut bad = encoded;
    *bad.last_mut().unwrap() ^= 1;
    assert!(car::decode(&[root], &bad).await.is_err());
    assert!(car::encode(&[root], &blocks[1..]).await.is_err());
}

#[test]
fn typed_serde_native_link() {
    #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
    struct Record {
        source: Cid,
        count: u64,
    }
    let original = Record {
        source: cas::dasl(b"foo"),
        count: 123,
    };
    let (cid, bytes) = cas::encode_drisl(&original).unwrap();
    let restored: Record = cas::decode_typed(cid, &bytes).unwrap();
    assert_eq!(restored, original);
    assert!(cas::decode_typed::<Record>(cas::dasl(&bytes), &bytes).is_err());
}

#[cfg(feature = "bao-ranges")]
#[test]
fn bao_pages_authenticate_partial_ranges() {
    use wirefold::content::bao_pages::{verify_page, Publisher, PAGE};
    let data: Vec<u8> = (0..(PAGE * 3 + 19))
        .map(|i| ((i * 17 + i / 1024) % 251) as u8)
        .collect();
    let publisher = Publisher::new(&data);
    let cid = publisher.cid();
    assert_eq!(cid, cas::bdasl(&data));
    let n = data.len() as u64;
    for offset in [0, PAGE, PAGE * 2, PAGE * 3] {
        let proof = publisher.encode_page(offset).unwrap();
        let expected = &data[offset as usize..((offset + PAGE).min(n) as usize)];
        assert_eq!(verify_page(cid, n, offset, &proof).unwrap(), expected);
        assert!(verify_page(cid, n + 1, offset, &proof).is_err());
        assert!(verify_page(cas::bdasl(b"wrong"), n, offset, &proof).is_err());
        assert!(verify_page(cid, n, offset, &proof[..proof.len() - 1]).is_err());
        let mut bad = proof.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert!(verify_page(cid, n, offset, &bad).is_err());
        let mut trailing = proof.clone();
        trailing.push(0);
        assert!(verify_page(cid, n, offset, &trailing).is_err());
    }
    assert!(publisher.encode_page(1).is_err());
    assert!(publisher.encode_page(PAGE * 4).is_err());
    assert!(verify_page(cid, n, PAGE, &publisher.encode_page(0).unwrap()).is_err());
}

#[cfg(feature = "bao-ranges")]
#[test]
fn bao_multi_page_range() {
    use wirefold::content::bao_pages::{verify_range, Publisher, PAGE};
    let data: Vec<u8> = (0..PAGE * 3)
        .map(|i| ((i + i / 1024) % 251) as u8)
        .collect();
    let p = Publisher::new(&data);
    let a = p.encode_page(0).unwrap();
    let b = p.encode_page(PAGE).unwrap();
    let n = data.len() as u64;
    let start = PAGE - 100;
    let len = 200;
    assert_eq!(
        verify_range(p.cid(), n, start, len, &[&a, &b]).unwrap(),
        &data[start as usize..(start + len) as usize]
    );
    assert!(verify_range(p.cid(), n, start, len, &[&b, &a]).is_err());
    assert!(verify_range(p.cid(), n, start, len, &[&a]).is_err());
    assert!(verify_range(p.cid(), n, u64::MAX, 2, &[]).is_err());
}

#[test]
fn pinned_dataset_snapshot_projects_to_masl_without_rehashing_links() {
    use wirefold::content::snapshot;
    let body = b"abc";
    let manifest = br#"{"version":1,"files":[{"path":"data/train.jsonl","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","size":3}]}"#;
    let expected = cas::dasl(manifest);
    let (root, metadata) = snapshot::project_json(expected, manifest).unwrap();
    let cid = masl::resolve(root, &metadata, "/data/train.jsonl")
        .unwrap()
        .unwrap();
    assert_eq!(cid, cas::dasl(body));
    assert!(cas::verify(cid, body).is_ok());
    assert!(cas::verify(cid, b"xyz").is_err());
    assert!(snapshot::project_json(cas::dasl(b"other"), manifest).is_err());
    let duplicate = br#"{"version":1,"files":[{"path":"a","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","size":3},{"path":"a","sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","size":3}]}"#;
    assert!(snapshot::project_json(cas::dasl(duplicate), duplicate).is_err());
    assert!(snapshot::raw_sha256_digest(&"0".repeat(63)).is_err());
}

#[cfg(feature = "bao-ranges")]
#[test]
fn bao_exact_unaligned_spans_fail_closed() {
    use wirefold::content::bao_pages::{verify_span, Publisher, MAX_SPAN};
    let data: Vec<u8> = (0..500_017).map(|i| (i % 251) as u8).collect();
    let publisher = Publisher::new(&data);
    for (start, len) in [(1, 8), (65_535, 19), (150_993, 90_002), (500_009, 8)] {
        let proof = publisher.encode_span(start, len).unwrap();
        assert_eq!(
            verify_span(publisher.cid(), data.len() as u64, start, len, &proof).unwrap(),
            data[start as usize..(start + len) as usize]
        );
        let mut corrupt = proof.clone();
        let n = corrupt.len() - 1;
        corrupt[n] ^= 1;
        assert!(verify_span(publisher.cid(), data.len() as u64, start, len, &corrupt).is_err());
        assert!(verify_span(
            publisher.cid(),
            data.len() as u64,
            start,
            len,
            &proof[..proof.len() - 1]
        )
        .is_err());
        let mut trailing = proof.clone();
        trailing.push(0);
        assert!(verify_span(publisher.cid(), data.len() as u64, start, len, &trailing).is_err());
        assert!(verify_span(publisher.cid(), data.len() as u64 + 1, start, len, &proof).is_err());
    }
    assert!(publisher.encode_span(0, 0).is_err());
    assert!(publisher.encode_span(u64::MAX, 2).is_err());
    assert!(publisher.encode_span(0, MAX_SPAN + 1).is_err());
}
