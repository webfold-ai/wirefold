//! Lossless bounded OTLP observation -> Wirefold typed RDF dataset projection.
//! No OTLP decoder, store, auth evaluator or incident command. Caller must derive
//! authorized scope, producer identity, receipt digest and canonical service from
//! validated credentials/authoritative source. Never take these from span attrs.
use std::fmt::Write;
use crate::codec::syntax::{RdfQuad, RdfTerm, RdfTriple};

const NS: &str = "urn:webfold:ops:telemetry:v1:";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const XSD_U64: &str = "http://www.w3.org/2001/XMLSchema#unsignedLong";
const PROV_DERIVED: &str = "http://www.w3.org/ns/prov#wasDerivedFrom";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unset,
    Ok,
    Error,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope<'a> {
    pub tenant: &'a str,
    pub workspace: &'a str,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source<'a> {
    pub scope: Scope<'a>,
    pub producer: &'a str,
    /// Original event/receipt identifier, not an HTTP delivery request id.
    pub event: &'a str,
    /// Lowercase SHA256 of verified original receipt. Verification lives upstream.
    pub receipt_sha256: &'a str,
    pub observed_unix_nano: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span<'a> {
    pub trace_id: &'a str,
    pub span_id: &'a str,
    pub parent_span_id: Option<&'a str>,
    pub name: &'a str,
    pub start_unix_nano: u64,
    pub end_unix_nano: u64,
    pub status: Status,
    pub service_namespace: Option<&'a str>,
    pub service_name: &'a str,
    /// Existing canonical universal service id from authorized catalogue lookup.
    /// None means unknown, not an invitation to derive identity from a display name.
    pub canonical_service_id: Option<&'a str>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Scope,
    Source,
    Identity,
    Text,
    Time,
}
fn text(v: &str, max: usize) -> bool {
    !v.is_empty() && v.len() <= max && !v.chars().any(char::is_control)
}
fn hex(v: &str, n: usize, nonzero: bool) -> bool {
    v.len() == n
        && v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && (!nonzero || v.bytes().any(|b| b != b'0'))
}
// Escaping by full byte representation avoids path separator/Unicode collisions.
// These IRIs encode exact keys, not hashes or Apeiron placement coordinates.
fn token(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        write!(out, "{b:02x}").expect("write string");
    }
    out
}
fn iri(s: impl Into<String>) -> RdfTerm {
    RdfTerm::Iri(s.into())
}
fn lit(s: impl Into<String>, datatype: &str) -> RdfTerm {
    RdfTerm::Literal {
        lexical: s.into(),
        datatype: datatype.into(),
        language: None,
    }
}
fn u64lit(v: u64) -> RdfTerm {
    lit(v.to_string(), XSD_U64)
}

/// Append exactly one observed span's typed RDF quads. On validation failure,
/// leaves destination unchanged. Named graph = authorized tenant + workspace.
/// A replay is identical; same underlying span reported by two producers is
/// two observations linked to one correlation node (not one overwritten fact).
/// Source receipt distinct from span; one receipt may include many spans.
/// This is an RDF view at the query boundary, not a per-event hot path.
pub fn project(source: Source<'_>, span: Span<'_>, dst: &mut Vec<RdfQuad>) -> Result<(), Error> {
    if !text(source.scope.tenant, 128) || !text(source.scope.workspace, 128) {
        return Err(Error::Scope);
    }
    if !text(source.producer, 128)
        || !text(source.event, 256)
        || !hex(source.receipt_sha256, 64, false)
    {
        return Err(Error::Source);
    }
    if !hex(span.trace_id, 32, true)
        || !hex(span.span_id, 16, true)
        || span
            .parent_span_id
            .is_some_and(|p| !hex(p, 16, true) || p == span.span_id)
    {
        return Err(Error::Identity);
    }
    if !text(span.name, 1024)
        || !text(span.service_name, 256)
        || span.service_namespace.is_some_and(|v| !text(v, 256))
        || span.canonical_service_id.is_some_and(|v| !text(v, 256))
    {
        return Err(Error::Text);
    }
    if span.start_unix_nano == 0
        || span.end_unix_nano < span.start_unix_nano
        || source.observed_unix_nano == 0
    {
        return Err(Error::Time);
    }
    let base = format!(
        "{NS}scope:{}:{}",
        token(source.scope.tenant),
        token(source.scope.workspace)
    );
    let graph = Some(iri(&base));
    let trace = format!("{base}:trace:{}", span.trace_id);
    let span_key = format!("{trace}:span:{}", span.span_id);
    let receipt = format!(
        "{base}:source:{}:receipt:{}",
        token(source.producer),
        token(source.event)
    );
    let observation = format!("{receipt}:trace:{}:span:{}", span.trace_id, span.span_id);
    let mut push = |subject: &str, pred: &str, object: RdfTerm| {
        dst.push(RdfQuad {
            triple: RdfTriple {
                subject: iri(subject),
                predicate: pred.into(),
                object,
            },
            graph: graph.clone(),
        })
    };
    // Universal observation, trace correlation, immutable source receipt.
    // Only observation-specific descriptive claims, never owl:sameAs.
    push(&observation, RDF_TYPE, iri(format!("{NS}SpanObservation")));
    push(&observation, PROV_DERIVED, iri(&receipt));
    push(&observation, &format!("{NS}observedSpan"), iri(&span_key));
    push(&span_key, RDF_TYPE, iri(format!("{NS}SpanCorrelation")));
    push(&trace, RDF_TYPE, iri(format!("{NS}TraceCorrelation")));
    push(&receipt, RDF_TYPE, iri(format!("{NS}SourceReceipt")));
    push(&span_key, &format!("{NS}trace"), iri(&trace));
    push(
        &receipt,
        &format!("{NS}producer"),
        lit(source.producer, XSD_STRING),
    );
    push(
        &receipt,
        &format!("{NS}eventId"),
        lit(source.event, XSD_STRING),
    );
    push(
        &receipt,
        &format!("{NS}sha256"),
        lit(source.receipt_sha256, XSD_STRING),
    );
    push(
        &receipt,
        &format!("{NS}observedUnixNano"),
        u64lit(source.observed_unix_nano),
    );
    push(
        &observation,
        &format!("{NS}name"),
        lit(span.name, XSD_STRING),
    );
    push(
        &observation,
        &format!("{NS}startUnixNano"),
        u64lit(span.start_unix_nano),
    );
    push(
        &observation,
        &format!("{NS}endUnixNano"),
        u64lit(span.end_unix_nano),
    );
    push(
        &observation,
        &format!("{NS}durationNano"),
        u64lit(span.end_unix_nano - span.start_unix_nano),
    );
    push(
        &observation,
        &format!("{NS}status"),
        lit(
            match span.status {
                Status::Unset => "UNSET",
                Status::Ok => "OK",
                Status::Error => "ERROR",
            },
            XSD_STRING,
        ),
    );
    push(
        &observation,
        &format!("{NS}serviceName"),
        lit(span.service_name, XSD_STRING),
    );
    if let Some(v) = span.service_namespace {
        push(
            &observation,
            &format!("{NS}serviceNamespace"),
            lit(v, XSD_STRING),
        );
    }
    if let Some(p) = span.parent_span_id {
        push(
            &observation,
            &format!("{NS}parentSpan"),
            iri(format!("{trace}:span:{p}")),
        );
    }
    if let Some(s) = span.canonical_service_id {
        // Scoped canonical resource identifier, not external IRI injection.
        push(
            &observation,
            &format!("{NS}service"),
            iri(format!("{base}:entity:{}", token(s))),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Source<'static> = Source {
        scope: Scope {
            tenant: "t",
            workspace: "w",
        },
        producer: "otel",
        event: "receipt-a",
        receipt_sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        observed_unix_nano: u64::MAX,
    };
    const P: Span<'static> = Span {
        trace_id: "0123456789abcdef0123456789abcdef",
        span_id: "0123456789abcdef",
        parent_span_id: None,
        name: "GET",
        start_unix_nano: u64::MAX - 10,
        end_unix_nano: u64::MAX,
        status: Status::Ok,
        service_namespace: Some("prod"),
        service_name: "api",
        canonical_service_id: Some("service-42"),
    };
    fn rows(s: Source<'_>, p: Span<'_>) -> Vec<RdfQuad> {
        let mut r = vec![];
        project(s, p, &mut r).unwrap();
        r
    }
    fn pred<'a>(r: &'a [RdfQuad], suffix: &str) -> &'a RdfTerm {
        &r.iter()
            .find(|q| q.triple.predicate.ends_with(suffix))
            .unwrap()
            .triple
            .object
    }
    #[test]
    fn exact_time_and_distinct_lexical_type() {
        let r = rows(S, P);
        assert_eq!(pred(&r, "endUnixNano"), &u64lit(u64::MAX));
        assert_eq!(pred(&r, "durationNano"), &u64lit(10));
        assert_eq!(pred(&r, "observedUnixNano"), &u64lit(u64::MAX));
    }
    #[test]
    fn nquads_boundary_exact_identity() {
        let r = rows(S, P);
        let graph = r[0].graph.as_ref().unwrap();
        let node = &r[0].triple.subject;
        let (RdfTerm::Iri(g), RdfTerm::Iri(n)) = (graph, node) else {
            panic!("IRI")
        };
        let fixture = format!(
            "<{n}> <{NS}endUnixNano> \"{}\"^^<{XSD_U64}> <{g}> .",
            u64::MAX
        );
        let parsed = crate::codec::syntax::parse_nquads_typed(&fixture, "fixture").unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(r.contains(&parsed[0]));
    }
    #[test]
    fn replay_equal() {
        assert_eq!(rows(S, P), rows(S, P));
    }
    #[test]
    fn tenant_graph_isolation() {
        let r = rows(S, P);
        let q = rows(
            Source {
                scope: Scope {
                    tenant: "x",
                    ..S.scope
                },
                ..S
            },
            P,
        );
        assert_ne!(r[0].graph, q[0].graph);
        assert_ne!(r[0].triple.subject, q[0].triple.subject);
    }
    #[test]
    fn workspace_graph_isolation() {
        let r = rows(S, P);
        let q = rows(
            Source {
                scope: Scope {
                    workspace: "x",
                    ..S.scope
                },
                ..S
            },
            P,
        );
        assert_ne!(r[0].graph, q[0].graph);
        assert_ne!(pred(&r, "observedSpan"), pred(&q, "observedSpan"));
    }
    #[test]
    fn source_distinct_not_overwrite() {
        let r = rows(S, P);
        let q = rows(
            Source {
                producer: "other",
                ..S
            },
            P,
        );
        assert_ne!(r[0].triple.subject, q[0].triple.subject);
        assert_eq!(pred(&r, "observedSpan"), pred(&q, "observedSpan"));
    }
    #[test]
    fn receipt_multiple_spans() {
        let r = rows(S, P);
        let q = rows(
            S,
            Span {
                span_id: "1123456789abcdef",
                ..P
            },
        );
        assert_ne!(r[0].triple.subject, q[0].triple.subject);
        assert_eq!(pred(&r, "wasDerivedFrom"), pred(&q, "wasDerivedFrom"));
    }
    #[test]
    fn same_service_name_not_identity() {
        let r = rows(
            S,
            Span {
                canonical_service_id: None,
                ..P
            },
        );
        assert!(!r.iter().any(|q| q.triple.predicate.ends_with(":service")));
        assert_eq!(pred(&r, "serviceName"), &lit("api", XSD_STRING));
    }
    #[test]
    fn parent_remains_trace_scoped() {
        let q = rows(
            S,
            Span {
                parent_span_id: Some("1123456789abcdef"),
                ..P
            },
        );
        let r = rows(
            S,
            Span {
                span_id: "1123456789abcdef",
                ..P
            },
        );
        assert_eq!(pred(&r, "observedSpan"), pred(&q, "parentSpan"));
    }
    #[test]
    fn invalid_identity_is_atomic() {
        let mut r = rows(S, P);
        let before = r.clone();
        assert_eq!(
            project(
                S,
                Span {
                    span_id: "0000000000000000",
                    ..P
                },
                &mut r
            ),
            Err(Error::Identity)
        );
        assert_eq!(r, before);
    }
    #[test]
    fn malformed_time_is_atomic() {
        let mut r = vec![];
        assert_eq!(
            project(
                S,
                Span {
                    start_unix_nano: 10,
                    end_unix_nano: 0,
                    ..P
                },
                &mut r
            ),
            Err(Error::Time)
        );
        assert!(r.is_empty());
    }
    #[test]
    fn collision_free_exact_keys() {
        let a = rows(
            Source {
                scope: Scope {
                    tenant: "a:b",
                    workspace: "c",
                },
                ..S
            },
            P,
        );
        let b = rows(
            Source {
                scope: Scope {
                    tenant: "a",
                    workspace: "b:c",
                },
                ..S
            },
            P,
        );
        assert_ne!(a[0].graph, b[0].graph);
    }
    #[test]
    fn unknown_not_ok() {
        let r = rows(
            S,
            Span {
                status: Status::Unset,
                ..P
            },
        );
        assert_eq!(pred(&r, "status"), &lit("UNSET", XSD_STRING));
    }
    #[test]
    fn bad_source_digest_and_control_text_refused() {
        let mut r = vec![];
        assert_eq!(
            project(
                Source {
                    receipt_sha256: "x",
                    ..S
                },
                P,
                &mut r
            ),
            Err(Error::Source)
        );
        assert_eq!(
            project(S, Span { name: "\n", ..P }, &mut r),
            Err(Error::Text)
        );
        assert!(r.is_empty());
    }
}
