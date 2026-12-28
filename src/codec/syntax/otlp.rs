//! Wirefold native, borrowed OTLP/HTTP JSON trace envelope boundary. No store,
//! network, auth, serde JSON or tenant selection. Entire envelope validates
//! before exposing any span. The preserved native tree remains source data.
use super::{parse_surface_ref, AtomRef, Surface, SyntaxTermRef};
use std::collections::HashSet;
type Term<'a> = SyntaxTermRef<'a>;
type Obj<'r, 'a> = &'r [(std::borrow::Cow<'a, str>, Term<'a>)];
type Result<T> = std::result::Result<T, Error>;
const MAX_BYTES: usize = 4_000_000;
const MAX_SPANS: usize = 100_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Size,
    Json,
    Shape,
    Missing,
    Type,
    DuplicateAttribute,
    AnyValue,
    Identity,
    Time,
    Limit,
    NotSingle,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unset,
    Ok,
    Error,
    Unsupported(u64),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnyValue<'r, 'a> {
    String(&'r str),
    Bool(bool),
    Int(i64),
    Double(&'r str),
    BytesBase64(&'r str),
    Array(&'r [Term<'a>]),
    KvList(&'r [Term<'a>]),
    Empty,
}
fn obj<'r, 'a>(t: &'r Term<'a>) -> Result<Obj<'r, 'a>> {
    match t {
        Term::Bu(v) => Ok(v),
        _ => Err(Error::Shape),
    }
}
fn field<'r, 'a>(o: Obj<'r, 'a>, k: &str) -> Option<&'r Term<'a>> {
    o.iter().find_map(|(key, v)| (key == k).then_some(v))
}
fn array<'r, 'a>(t: &'r Term<'a>) -> Result<&'r [Term<'a>]> {
    match t {
        Term::Fourth(v) => Ok(v),
        _ => Err(Error::Shape),
    }
}
fn list<'r, 'a>(o: Obj<'r, 'a>, k: &str) -> Result<&'r [Term<'a>]> {
    field(o, k).map_or(Ok(&[]), array)
}
fn strval<'r>(t: &'r Term<'_>) -> Result<&'r str> {
    match t {
        Term::B(AtomRef::Str(v)) => Ok(v),
        _ => Err(Error::Type),
    }
}
fn numeric<'r>(t: &'r Term<'_>) -> Result<&'r str> {
    match t {
        Term::B(AtomRef::Num(v) | AtomRef::Str(v)) => Ok(v),
        _ => Err(Error::Type),
    }
}
fn unsigned(t: &Term<'_>) -> Result<u64> {
    let s = numeric(t)?;
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Type);
    }
    s.parse().map_err(|_| Error::Type)
}
fn signed(t: &Term<'_>) -> Result<i64> {
    let s = numeric(t)?;
    let digits = s.strip_prefix('-').unwrap_or(s);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Type);
    }
    s.parse().map_err(|_| Error::Type)
}
fn opt_text(o: Obj<'_, '_>, k: &str) -> Result<()> {
    if let Some(t) = field(o, k) {
        strval(t)?;
    }
    Ok(())
}
fn opt_u32(o: Obj<'_, '_>, k: &str) -> Result<()> {
    if let Some(t) = field(o, k) {
        u32::try_from(unsigned(t)?).map_err(|_| Error::Type)?;
    }
    Ok(())
}
fn required<'r, 'a>(o: Obj<'r, 'a>, k: &str) -> Result<&'r Term<'a>> {
    field(o, k).ok_or(Error::Missing)
}
fn id<'r>(t: &'r Term<'_>, n: usize) -> Result<&'r str> {
    let s = strval(t)?;
    if s.len() != n || !s.bytes().all(|b| b.is_ascii_hexdigit()) || s.bytes().all(|b| b == b'0') {
        return Err(Error::Identity);
    }
    Ok(s)
}
fn time(t: &Term<'_>) -> Result<u64> {
    let n = unsigned(t)?;
    if n == 0 {
        Err(Error::Time)
    } else {
        Ok(n)
    }
}
fn valid_base64(s: &str) -> bool {
    let data = s.trim_end_matches('=');
    let pad = s.len() - data.len();
    let standard = data.contains(['+', '/']);
    let url = data.contains(['-', '_']);
    if standard && url
        || pad > 2
        || (pad != 0 && s.len() % 4 != 0)
        || data.len() % 4 == 1
        || !data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_'))
    {
        return false;
    }
    if pad != 0 && pad != (4 - data.len() % 4) % 4 {
        return false;
    }
    let val = |b: u8| match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'+' | b'-' => 62,
        b'/' | b'_' => 63,
        _ => 0,
    };
    data.bytes().last().is_none_or(|b| match data.len() % 4 {
        2 => val(b) & 15 == 0,
        3 => val(b) & 3 == 0,
        _ => true,
    })
}
pub fn any_value<'r, 'a>(t: &'r Term<'a>) -> Result<AnyValue<'r, 'a>> {
    let o = obj(t)?;
    if o.is_empty() {
        return Ok(AnyValue::Empty);
    }
    if o.len() != 1 {
        return Err(Error::AnyValue);
    }
    let (k, v) = &o[0];
    match k.as_ref() {
        "stringValue" => Ok(AnyValue::String(strval(v)?)),
        "boolValue" => match v {
            Term::B(AtomRef::Bool(b)) => Ok(AnyValue::Bool(*b)),
            _ => Err(Error::Type),
        },
        "intValue" => Ok(AnyValue::Int(signed(v)?)),
        "doubleValue" => {
            let s = numeric(v)?;
            if matches!(s, "NaN" | "Infinity" | "-Infinity")
                || s.parse::<f64>().is_ok_and(f64::is_finite)
            {
                Ok(AnyValue::Double(s))
            } else {
                Err(Error::Type)
            }
        }
        "bytesValue" => {
            let s = strval(v)?;
            if valid_base64(s) {
                Ok(AnyValue::BytesBase64(s))
            } else {
                Err(Error::Type)
            }
        }
        "arrayValue" => {
            let a = list(obj(v)?, "values")?;
            for t in a {
                any_value(t)?;
            }
            Ok(AnyValue::Array(a))
        }
        "kvlistValue" => {
            let a = list(obj(v)?, "values")?;
            attributes(a)?;
            Ok(AnyValue::KvList(a))
        }
        _ => Err(Error::AnyValue),
    }
}
fn attributes(a: &[Term<'_>]) -> Result<()> {
    let mut keys = HashSet::with_capacity(a.len());
    for t in a {
        let o = obj(t)?;
        let key = strval(required(o, "key")?)?;
        if key.is_empty() {
            return Err(Error::Type);
        }
        if !keys.insert(key) {
            return Err(Error::DuplicateAttribute);
        }
        any_value(required(o, "value")?)?;
    }
    Ok(())
}
fn metadata(t: &Term<'_>, scope: bool) -> Result<()> {
    let o = obj(t)?;
    attributes(list(o, "attributes")?)?;
    opt_u32(o, "droppedAttributesCount")?;
    if scope {
        opt_text(o, "name")?;
        opt_text(o, "version")?;
    }
    Ok(())
}
fn status(o: Obj<'_, '_>) -> Result<Status> {
    let Some(t) = field(o, "status") else {
        return Ok(Status::Unset);
    };
    let o = obj(t)?;
    opt_text(o, "message")?;
    let n = field(o, "code").map_or(Ok(0), unsigned)?;
    Ok(match n {
        0 => Status::Unset,
        1 => Status::Ok,
        2 => Status::Error,
        n => Status::Unsupported(n),
    })
}
fn validate_span(t: &Term<'_>) -> Result<()> {
    let o = obj(t)?;
    id(required(o, "traceId")?, 32)?;
    let span = id(required(o, "spanId")?, 16)?;
    if let Some(p) = field(o, "parentSpanId") {
        let pstr = strval(p)?;
        if !pstr.is_empty() && (id(p, 16)?.eq_ignore_ascii_case(span)) {
            return Err(Error::Identity);
        }
    }
    if strval(required(o, "name")?)?.is_empty() {
        return Err(Error::Type);
    }
    let a = time(required(o, "startTimeUnixNano")?)?;
    let b = time(required(o, "endTimeUnixNano")?)?;
    if b < a {
        return Err(Error::Time);
    }
    status(o)?;
    opt_text(o, "traceState")?;
    opt_u32(o, "kind")?;
    opt_u32(o, "flags")?;
    opt_u32(o, "droppedAttributesCount")?;
    opt_u32(o, "droppedEventsCount")?;
    opt_u32(o, "droppedLinksCount")?;
    attributes(list(o, "attributes")?)?;
    for e in list(o, "events")? {
        let e = obj(e)?;
        time(required(e, "timeUnixNano")?)?;
        strval(required(e, "name")?)?;
        attributes(list(e, "attributes")?)?;
        opt_u32(e, "droppedAttributesCount")?;
    }
    for l in list(o, "links")? {
        let l = obj(l)?;
        id(required(l, "traceId")?, 32)?;
        id(required(l, "spanId")?, 16)?;
        opt_text(l, "traceState")?;
        attributes(list(l, "attributes")?)?;
        opt_u32(l, "flags")?;
        opt_u32(l, "droppedAttributesCount")?;
    }
    Ok(())
}
/// Private validated source tree; caller may inspect complete raw native tree.
/// All decoded fields borrow wherever Wirefold's parser could borrow.
pub struct Envelope<'a> {
    root: Term<'a>,
    count: usize,
}
#[derive(Clone, Copy, Debug)]
pub struct SpanView<'r, 'a> {
    pub source_path: [usize; 3],
    pub resource: Option<&'r Term<'a>>,
    pub scope: Option<&'r Term<'a>>,
    pub resource_schema_url: Option<&'r str>,
    pub scope_schema_url: Option<&'r str>,
    pub span: &'r Term<'a>,
    pub trace_id: &'r str,
    pub span_id: &'r str,
    pub start_unix_nano: u64,
    pub end_unix_nano: u64,
    pub status: Status,
}
impl<'a> Envelope<'a> {
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    /// Explicit compatibility view: never silently discard siblings.
    pub fn single(&self) -> Result<SpanView<'_, 'a>> {
        if self.count != 1 {
            return Err(Error::NotSingle);
        }
        Ok(self.spans().next().expect("validated one span"))
    }
    pub fn native_tree(&self) -> &Term<'a> {
        &self.root
    }
    pub fn spans(&self) -> impl Iterator<Item = SpanView<'_, 'a>> {
        let r = obj(&self.root).expect("validated");
        list(r, "resourceSpans")
            .expect("validated")
            .iter()
            .enumerate()
            .flat_map(|(ri, r)| {
                let r = obj(r).expect("validated");
                let resource = field(r, "resource");
                let resource_schema_url =
                    field(r, "schemaUrl").map(|t| strval(t).expect("validated"));
                list(r, "scopeSpans")
                    .expect("validated")
                    .iter()
                    .enumerate()
                    .flat_map(move |(si, s)| {
                        let s = obj(s).expect("validated");
                        let scope = field(s, "scope");
                        let scope_schema_url =
                            field(s, "schemaUrl").map(|t| strval(t).expect("validated"));
                        list(s, "spans").expect("validated").iter().enumerate().map(
                            move |(pi, span)| {
                                let o = obj(span).expect("validated");
                                SpanView {
                                    source_path: [ri, si, pi],
                                    resource,
                                    scope,
                                    resource_schema_url,
                                    scope_schema_url,
                                    span,
                                    trace_id: strval(required(o, "traceId").unwrap()).unwrap(),
                                    span_id: strval(required(o, "spanId").unwrap()).unwrap(),
                                    start_unix_nano: unsigned(
                                        required(o, "startTimeUnixNano").unwrap(),
                                    )
                                    .unwrap(),
                                    end_unix_nano: unsigned(
                                        required(o, "endTimeUnixNano").unwrap(),
                                    )
                                    .unwrap(),
                                    status: status(o).unwrap(),
                                }
                            },
                        )
                    })
            })
    }
}
/// Pure strict OTLP JSON trace decoding. Empty envelopes valid, malformed sibling
/// fails entire batch, unknown fields retained in native tree (not interpreted).
pub fn decode(input: &str) -> Result<Envelope<'_>> {
    if input.len() > MAX_BYTES {
        return Err(Error::Size);
    }
    let root = parse_surface_ref(Surface::Json, input).map_err(|_| Error::Json)?;
    let r = obj(&root)?;
    let mut count = 0usize;
    // Explicitly require the OTLP envelope face; legacy JSONL has its own API.
    let resources = array(required(r, "resourceSpans")?)?;
    for resource in resources {
        let r = obj(resource)?;
        if let Some(t) = field(r, "resource") {
            metadata(t, false)?;
        }
        opt_text(r, "schemaUrl")?;
        for scope in list(r, "scopeSpans")? {
            let s = obj(scope)?;
            if let Some(t) = field(s, "scope") {
                metadata(t, true)?;
            }
            opt_text(s, "schemaUrl")?;
            for p in list(s, "spans")? {
                validate_span(p)?;
                count += 1;
                if count > MAX_SPANS {
                    return Err(Error::Limit);
                }
            }
        }
    }
    Ok(Envelope { root, count })
}
