#![cfg(feature = "syntax")]
use wirefold::codec::syntax::{
    otlp::{any_value, decode, AnyValue, Error, Status},
    SyntaxTermRef,
};
const A: &str = r#"{"traceId":"0123456789abcdef0123456789abcdef","spanId":"0123456789abcdef","name":"first","startTimeUnixNano":"1","endTimeUnixNano":"18446744073709551615","status":{"code":18446744073709551615}}"#;
const B: &str = r#"{"traceId":"0123456789abcdef0123456789abcdef","spanId":"1123456789abcdef","parentSpanId":"0123456789abcdef","name":"second","startTimeUnixNano":"2","endTimeUnixNano":"3","status":{"code":1}}"#;
fn envelope(a: &str, b: &str) -> String {
    format!(
        r#"{{"resourceSpans":[{{"resource":{{"attributes":[{{"key":"service.name","value":{{"stringValue":"api"}}}}]}},"schemaUrl":"res-schema","scopeSpans":[{{"scope":{{"name":"scope-a","version":"1"}},"schemaUrl":"scope-schema","spans":[{a},{b}]}}]}}]}}"#
    )
}
#[test]
fn all_spans_and_status_preserved() {
    let input = envelope(A, B);
    let e = decode(&input).unwrap();
    let v: Vec<_> = e.spans().collect();
    assert_eq!(e.len(), 2);
    assert_eq!(v[0].source_path, [0, 0, 0]);
    assert_eq!(v[1].source_path, [0, 0, 1]);
    assert_eq!(v[0].status, Status::Unsupported(u64::MAX));
    assert_eq!(v[1].status, Status::Ok);
    assert_eq!(v[0].end_unix_nano, u64::MAX);
    assert_eq!(v[0].resource, v[1].resource);
    assert_eq!(v[0].scope, v[1].scope);
    assert_eq!(v[0].resource_schema_url, Some("res-schema"));
    assert_eq!(v[0].scope_schema_url, Some("scope-schema"));
}
#[test]
fn malformed_sibling_rejects_entire_batch() {
    let input = envelope(
        A,
        &B.replace("\"endTimeUnixNano\":\"3\"", "\"endTimeUnixNano\":\"1\""),
    );
    assert_eq!(decode(&input).err(), Some(Error::Time));
}
#[test]
fn invalid_first_refuses_entire_envelope() {
    let input = envelope(
        &A.replace(
            "\"startTimeUnixNano\":\"1\"",
            "\"startTimeUnixNano\":\"bad\"",
        ),
        B,
    );
    assert_eq!(decode(&input).err(), Some(Error::Type));
}
#[test]
fn all_resource_and_scope_groups() {
    let input = format!(
        r#"{{"resourceSpans":[{{"scopeSpans":[{{"spans":[{A}]}},{{"scope":{{}},"spans":[{B}]}}]}},{{"resource":{{}},"scopeSpans":[{{"spans":[{A}]}}]}}]}}"#
    );
    let e = decode(&input).unwrap();
    let v: Vec<_> = e.spans().collect();
    assert_eq!(
        v.iter().map(|s| s.source_path).collect::<Vec<_>>(),
        vec![[0, 0, 0], [0, 1, 0], [1, 0, 0]]
    );
    assert!(v[0].resource.is_none());
    assert!(v[2].resource.is_some());
    assert!(v[0].scope.is_none());
    assert!(v[1].scope.is_some());
}
#[test]
fn all_anyvalue_arms_preserved() {
    let a=A.replace("\"name\":\"first\"",
    r#""name":"first","attributes":[{"key":"s","value":{"stringValue":"文字"}},{"key":"b","value":{"boolValue":true}},{"key":"i","value":{"intValue":"-9223372036854775808"}},{"key":"d","value":{"doubleValue":"Infinity"}},{"key":"by","value":{"bytesValue":"AQI="}},{"key":"l","value":{"arrayValue":{"values":[{"intValue":"9007199254740993"},{}]}}},{"key":"m","value":{"kvlistValue":{"values":[{"key":"k","value":{"boolValue":false}}]}}}]"#);
    let input = envelope(&a, B);
    let e = decode(&input).unwrap();
    let first = e.spans().next().unwrap();
    let SyntaxTermRef::Bu(fields) = first.span else {
        panic!()
    };
    let (_, SyntaxTermRef::Fourth(attrs)) = fields.iter().find(|(k, _)| k == "attributes").unwrap()
    else {
        panic!()
    };
    fn av<'r, 'a>(t: &'r SyntaxTermRef<'a>) -> AnyValue<'r, 'a> {
        let SyntaxTermRef::Bu(o) = t else { panic!() };
        any_value(&o.iter().find(|(k, _)| k == "value").unwrap().1).unwrap()
    }
    assert_eq!(av(&attrs[0]), AnyValue::String("文字"));
    assert_eq!(av(&attrs[1]), AnyValue::Bool(true));
    assert_eq!(av(&attrs[2]), AnyValue::Int(i64::MIN));
    assert_eq!(av(&attrs[3]), AnyValue::Double("Infinity"));
    assert_eq!(av(&attrs[4]), AnyValue::BytesBase64("AQI="));
    let AnyValue::Array(v) = av(&attrs[5]) else {
        panic!()
    };
    assert_eq!(any_value(&v[0]).unwrap(), AnyValue::Int(9007199254740993));
    assert_eq!(any_value(&v[1]).unwrap(), AnyValue::Empty);
    assert!(matches!(av(&attrs[6]), AnyValue::KvList(_)));
}
#[test]
fn duplicate_attributes_and_union_collision_refused() {
    let a=A.replace("\"name\":\"first\"",r#""name":"first","attributes":[{"key":"a","value":{"boolValue":true}},{"key":"a","value":{"intValue":"1"}}]"#);
    assert_eq!(
        decode(&envelope(&a, B)).err(),
        Some(Error::DuplicateAttribute)
    );
    let a = A.replace(
        "\"name\":\"first\"",
        r#""name":"first","attributes":[{"key":"a","value":{"boolValue":true,"intValue":"1"}}]"#,
    );
    assert_eq!(decode(&envelope(&a, B)).err(), Some(Error::AnyValue));
}
#[test]
fn invalid_base64_and_overflow_refused() {
    let a = A.replace(
        "\"name\":\"first\"",
        r#""name":"first","attributes":[{"key":"a","value":{"bytesValue":"A==="}}]"#,
    );
    assert_eq!(decode(&envelope(&a, B)).err(), Some(Error::Type));
    let a = A.replace("18446744073709551615", "18446744073709551616");
    assert_eq!(decode(&envelope(&a, B)).err(), Some(Error::Type));
}
#[test]
fn duplicate_json_keys_refused() {
    let a = A.replace(
        "\"name\":\"first\"",
        "\"name\":\"first\",\"name\":\"second\"",
    );
    assert_eq!(decode(&envelope(&a, B)).err(), Some(Error::Json));
}
#[test]
fn malformed_resource_and_scope_refused() {
    let input = envelope(A, B).replace("\"version\":\"1\"", "\"version\":1");
    assert_eq!(decode(&input).err(), Some(Error::Type));
    let input = envelope(A, B).replace("{\"stringValue\":\"api\"}", "{\"stringValue\":3}");
    assert_eq!(decode(&input).err(), Some(Error::Type));
}
#[test]
fn compact_span_is_not_envelope() {
    assert_eq!(decode(B).err(), Some(Error::Missing));
}
#[test]
fn empty_valid_envelope_and_missing_list_distinct() {
    assert!(decode(r#"{"resourceSpans":[]}"#).unwrap().is_empty());
    assert_eq!(decode("{}").err(), Some(Error::Missing));
}
#[test]
fn malformed_parent_and_event_are_refused() {
    let b = B.replace(
        "0123456789abcdef\",\"name\":\"second",
        "1123456789abcdef\",\"name\":\"second",
    );
    assert_eq!(decode(&envelope(A, &b)).err(), Some(Error::Identity));
    let a = A.replace(
        "\"name\":\"first\"",
        r#""name":"first","events":[{"name":"bad","timeUnixNano":"0"}]"#,
    );
    assert_eq!(decode(&envelope(&a, B)).err(), Some(Error::Time));
}

#[test]
fn single_view_cannot_discard_siblings() {
    let x = envelope(A, B);
    let e = decode(&x).unwrap();
    assert_eq!(e.single().err(), Some(Error::NotSingle));
    let x = format!(r#"{{"resourceSpans":[{{"scopeSpans":[{{"spans":[{A}]}}]}}]}}"#);
    let e = decode(&x).unwrap();
    assert_eq!(e.single().unwrap().span_id, "0123456789abcdef");
}
#[test]
fn invalid_ids_refused() {
    let x = r#"{"resourceSpans":[{"resource":{"attributes":[]},"scopeSpans":[{"scope":{"name":"synthetic.harness"},"spans":[{"traceId":"t9","spanId":"s9","name":"harness.generate","startTimeUnixNano":"1","endTimeUnixNano":"2","status":{"code":1},"attributes":[{"key":"context_bytes","value":{"stringValue":"123"}}]}]}]}]}"#;
    assert_eq!(decode(x).err(), Some(Error::Identity));
}
