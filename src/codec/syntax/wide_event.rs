//! Wirefold syntax-level typed wide events and dense column projection. No logger, network, global state or application persistence.
use std::collections::{BTreeMap, BTreeSet};
use crate::codec::syntax::{Atom, SyntaxTerm as Term};

pub const MAX_FIELDS: usize = 256;
const MAX_NAME: usize = 96;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal { Shape, Scope, Identity, Schema, UnknownField, WrongType, Conflict, Overflow, Capacity }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Counter, Gauge, Flag,
    /// Only reviewed static tokens. No unstructured user/model/tool content.
    Tag(&'static [&'static str]),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field { pub key: &'static str, pub kind: Kind }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value { Count(u64), Gauge(i64), Flag(bool), Tag(&'static str) }

fn token(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_NAME &&
        s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-:".contains(&b))
}
fn key(s: &str) -> bool {
    let reserved = ["authorization","cookie","secret","password","token","apikey","api_key",
                    "payload","prompt","message","headers","body","tenant","workspace","trace_id","span_id",
                    "parent_span_id","session_id","customer_id","user_id"];
    token(s) && s.contains('.') && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._".contains(&b))
        && s.split('.').all(|p| !p.is_empty() && !reserved.iter().any(|r| p == *r))
}
fn id(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
        && s.bytes().any(|x| x != b'0')
}
fn matches(kind: Kind, value: Value) -> bool {
    match (kind, value) {
        (Kind::Counter, Value::Count(_)) | (Kind::Gauge, Value::Gauge(_)) | (Kind::Flag, Value::Flag(_)) => true,
        (Kind::Tag(tags), Value::Tag(v)) => tags.contains(&v),
        _ => false,
    }
}
pub struct Schema { service: &'static str, operation: &'static str, fields: BTreeMap<&'static str, Kind> }
impl Schema {
    pub fn new(service: &'static str, operation: &'static str, fields: &'static [Field]) -> Result<Self, Refusal> {
        if !token(service) || !token(operation) || fields.len() > MAX_FIELDS { return Err(Refusal::Schema); }
        let mut all = BTreeMap::new();
        for f in fields {
            if !key(f.key) || all.insert(f.key, f.kind).is_some() { return Err(Refusal::Schema); }
            if let Kind::Tag(tags) = f.kind {
                let mut seen = BTreeSet::new();
                if tags.is_empty() || tags.len() > 64 || !tags.iter().all(|x| token(x) && seen.insert(*x)) {
                    return Err(Refusal::Schema);
                }
            }
        }
        Ok(Self { service, operation, fields: all })
    }
}
/// IDs must come from the authenticated scope and the existing trace context, never arbitrary request metadata.
/// The constructor validates shape, not authentication; the caller remains the authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope { workspace: String, trace: String, span: String, parent: Option<String> }
impl Scope {
    pub fn new(workspace: &str, trace: &str, span: &str, parent: Option<&str>) -> Result<Self, Refusal> {
        if !token(workspace) || !id(trace,32) || !id(span,16) ||
            parent.is_some_and(|p| !id(p,16) || p == span) { return Err(Refusal::Identity); }
        Ok(Self { workspace: workspace.into(), trace: trace.into(), span: span.into(), parent: parent.map(str::to_owned) })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome { Ok, Error, Cancelled, Timeout, Denied }
impl Outcome {
    fn as_str(self) -> &'static str {
        match self { Self::Ok=>"ok", Self::Error=>"error", Self::Cancelled=>"cancelled",
                     Self::Timeout=>"timeout", Self::Denied=>"denied" }
    }
    fn parse(s: &str) -> Result<Self, Refusal> {
        match s { "ok"=>Ok(Self::Ok), "error"=>Ok(Self::Error), "cancelled"=>Ok(Self::Cancelled),
            "timeout"=>Ok(Self::Timeout), "denied"=>Ok(Self::Denied), _=>Err(Refusal::Shape) }
    }
}
/// A request-local accumulator. It deliberately cannot emit itself or finalize twice.
pub struct Builder<'a> {
    schema: &'a Schema, scope: Scope, sequence: u64, started_ms: u64,
    values: BTreeMap<&'static str, Value>, rejected: u64,
}
impl<'a> Builder<'a> {
    pub fn new(schema: &'a Schema, scope: Scope, sequence: u64, started_ms: u64) -> Self {
        Self { schema, scope, sequence, started_ms, values: BTreeMap::new(), rejected: 0 }
    }
    fn refuse<T>(&mut self, why: Refusal) -> Result<T, Refusal> {
        self.rejected = self.rejected.saturating_add(1); Err(why)
    }
    pub fn set(&mut self, name: &str, value: Value) -> Result<(), Refusal> {
        let Some((&canonical, &kind)) = self.schema.fields.get_key_value(name) else { return self.refuse(Refusal::UnknownField) };
        if !matches(kind, value) { return self.refuse(Refusal::WrongType); }
        if let Some(&old) = self.values.get(canonical) {
            return if old == value { Ok(()) } else { self.refuse(Refusal::Conflict) };
        }
        if self.values.len() >= MAX_FIELDS { return self.refuse(Refusal::Capacity); }
        self.values.insert(canonical, value); Ok(())
    }
    pub fn add(&mut self, name: &str, delta: u64) -> Result<(), Refusal> {
        let Some((&canonical, &kind)) = self.schema.fields.get_key_value(name) else { return self.refuse(Refusal::UnknownField) };
        if kind != Kind::Counter { return self.refuse(Refusal::WrongType); }
        let old = match self.values.get(canonical) { Some(Value::Count(v))=>*v, None=>0, _=>return self.refuse(Refusal::WrongType) };
        let Some(new) = old.checked_add(delta) else { return self.refuse(Refusal::Overflow) };
        if !self.values.contains_key(canonical) && self.values.len() >= MAX_FIELDS { return self.refuse(Refusal::Capacity); }
        self.values.insert(canonical, Value::Count(new)); Ok(())
    }
    /// Monotonic elapsed duration passed separately from wall clock. A backwards wall clock is preserved.
    pub fn finish(self, finished_ms: u64, duration_us: u64, outcome: Outcome) -> Event {
        Event { service: self.schema.service, operation: self.schema.operation, scope: self.scope,
            sequence: self.sequence, started_ms: self.started_ms, finished_ms, duration_us, outcome,
            fields: self.values, rejected: self.rejected }
    }
}
#[derive(Debug, PartialEq, Eq)]
pub struct Event {
    service: &'static str, operation: &'static str, scope: Scope,
    sequence: u64, started_ms: u64, finished_ms: u64, duration_us: u64,
    outcome: Outcome, fields: BTreeMap<&'static str, Value>, rejected: u64,
}
fn str_t(s: &str) -> Term { Term::B(Atom::Str(s.into())) }
fn num_t(n: impl ToString) -> Term { Term::B(Atom::Num(n.to_string())) }
fn bool_t(b: bool) -> Term { Term::B(Atom::Bool(b)) }
fn field_t(v: Value) -> Term {
    match v { Value::Count(v)=>num_t(v), Value::Gauge(v)=>num_t(v), Value::Flag(v)=>bool_t(v), Value::Tag(v)=>str_t(v) }
}
fn obj(fields: impl IntoIterator<Item=(&'static str,Term)>) -> Term {
    Term::Bu(fields.into_iter().map(|(k,v)|(k.into(),v)).collect())
}
impl Event {
    pub fn term(&self) -> Term {
        obj([
            ("version", num_t(1)), ("workspace_id",str_t(&self.scope.workspace)),
            ("trace_id",str_t(&self.scope.trace)), ("span_id",str_t(&self.scope.span)),
            ("parent_span_id",self.scope.parent.as_deref().map(str_t).unwrap_or(Term::Nb)),
            ("service",str_t(self.service)), ("operation",str_t(self.operation)),
            ("sequence",num_t(self.sequence)), ("started_ms",num_t(self.started_ms)),
            ("finished_ms",num_t(self.finished_ms)), ("duration_us",num_t(self.duration_us)),
            ("outcome",str_t(self.outcome.as_str())), ("clock_reversed",bool_t(self.finished_ms < self.started_ms)),
            ("rejected_fields",num_t(self.rejected)),
            ("fields",Term::Bu(self.fields.iter().map(|(k,&v)|((*k).into(),field_t(v))).collect())),
        ])
    }
    /// A retention hint for errors, denials, cancellations, timeouts and refused telemetry dimensions.
    /// The caller can sample other events consistently by trace ID; this is not a billing/audit gate.
    pub fn must_keep(&self) -> bool { self.outcome != Outcome::Ok || self.rejected != 0 || self.finished_ms < self.started_ms }

}
fn object(term: &Term, max: usize) -> Result<BTreeMap<&str,&Term>,Refusal> {
    let Term::Bu(fields) = term else { return Err(Refusal::Shape) };
    if fields.len() > max { return Err(Refusal::Capacity); }
    let mut result = BTreeMap::new();
    for (k,v) in fields { if result.insert(k.as_str(),v).is_some() { return Err(Refusal::Conflict); } }
    Ok(result)
}
fn text(t: &Term) -> Result<&str,Refusal> { if let Term::B(Atom::Str(s))=t { Ok(s) } else { Err(Refusal::WrongType) } }
fn integer<T: std::str::FromStr+ToString>(t: &Term) -> Result<T,Refusal> {
    if let Term::B(Atom::Num(s))=t {
        let n:T=s.parse().map_err(|_|Refusal::WrongType)?;
        if n.to_string()==*s {return Ok(n)}
    }
    Err(Refusal::WrongType)
}
fn flag(t: &Term) -> Result<bool,Refusal> { if let Term::B(Atom::Bool(v))=t { Ok(*v) } else {Err(Refusal::WrongType)} }
/// Verify a lexical event against a caller-supplied trusted scope and known schema.
/// Never use the event's own identifiers to authorize it. Labels are re-checked against a known producer schema.
pub fn admit(term: &Term, schema: &Schema, trusted: &Scope) -> Result<Event,Refusal> {
    let e=object(term,15)?;
    if e.len()!=15 { return Err(Refusal::Shape); }
    let get=|s|e.get(s).copied().ok_or(Refusal::Shape);
    if integer::<u64>(get("version")?)? != 1 {return Err(Refusal::Shape)}
    let parent = match get("parent_span_id")? {Term::Nb=>None,t=>Some(text(t)?)};
    let stated=Scope::new(text(get("workspace_id")?)?,text(get("trace_id")?)?,text(get("span_id")?)?,parent)?;
    if &stated!=trusted {return Err(Refusal::Scope)}
    if text(get("service")?)? != schema.service || text(get("operation")?)? != schema.operation { return Err(Refusal::Schema); }
    let (started_ms, finished_ms): (u64,u64)=(integer(get("started_ms")?)?,integer(get("finished_ms")?)?);
    if flag(get("clock_reversed")?)? != (finished_ms<started_ms) {return Err(Refusal::Shape)}
    let mut fields=BTreeMap::new();
    for (name,term) in object(get("fields")?,MAX_FIELDS)? {
        let (&canonical,&kind)=schema.fields.get_key_value(name).ok_or(Refusal::UnknownField)?;
        let value=match kind {
            Kind::Counter=>Value::Count(integer(term)?),Kind::Gauge=>Value::Gauge(integer(term)?),
            Kind::Flag=>Value::Flag(flag(term)?),
            Kind::Tag(tags)=>{let s=text(term)?; Value::Tag(*tags.iter().find(|&&v|v==s).ok_or(Refusal::WrongType)?)}
        };
        fields.insert(canonical,value);
    }
    Ok(Event{scope:stated,service:schema.service,operation:schema.operation,sequence:integer(get("sequence")?)?,
        started_ms,finished_ms,duration_us:integer(get("duration_us")?)?,outcome:Outcome::parse(text(get("outcome")?)?)?,
        fields,rejected:integer(get("rejected_fields")?)?})
}

/// Compiled-slot producer and borrowed column packing primitives.
pub mod dense;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::syntax::{parse_surface,render_surface,Surface};
    const FIELDS:&[Field]=&[
        Field{key:"cache.hit",kind:Kind::Flag}, Field{key:"provider.name",kind:Kind::Tag(&["openai","local"])},
        Field{key:"model.output_count",kind:Kind::Counter},Field{key:"runtime.delta",kind:Kind::Gauge}];
    fn schema()->Schema {Schema::new("telos","turn",FIELDS).unwrap()}
    fn scope()->Scope {Scope::new("workspace-a","0123456789abcdef0123456789abcdef","0123456789abcdef",Some("fedcba9876543210")).unwrap()}
    fn other()->Scope {Scope::new("workspace-b","0123456789abcdef0123456789abcdef","0123456789abcdef",Some("fedcba9876543210")).unwrap()}
    fn event()->Event {
        let s=schema();let mut b=Builder::new(&s,scope(),3,1770000000000);
        b.set("cache.hit",Value::Flag(true)).unwrap();b.add("model.output_count",u64::MAX-1).unwrap();
        b.add("model.output_count",1).unwrap();b.set("provider.name",Value::Tag("local")).unwrap();
        b.set("runtime.delta",Value::Gauge(-3)).unwrap();
        b.finish(1770000000002,2200,Outcome::Ok)
    }
    fn replace(t:&mut Term,key:&str,v:Term){if let Term::Bu(o)=t {o.iter_mut().find(|(k,_)|k==key).unwrap().1=v}else{panic!()}}
    #[test] fn actual_wirefold_json_roundtrip_exact() {
        let x=event(); let json=render_surface(&x.term(),Surface::Json);
        assert!(json.contains("18446744073709551615")); let decoded=parse_surface(Surface::Json,&json).unwrap();
        let y=admit(&decoded,&schema(),&scope()).unwrap(); assert_eq!(x,y); assert_eq!(json,render_surface(&y.term(),Surface::Json));
    }
    #[test] fn deterministic_fields_independent_order() {
        let s=schema(); let mut a=Builder::new(&s,scope(),3,1);let mut b=Builder::new(&s,scope(),3,1);
        a.set("cache.hit",Value::Flag(true)).unwrap();a.set("provider.name",Value::Tag("local")).unwrap();
        b.set("provider.name",Value::Tag("local")).unwrap();b.set("cache.hit",Value::Flag(true)).unwrap();
        assert_eq!(a.finish(2,10,Outcome::Ok).term(),b.finish(2,10,Outcome::Ok).term());
    }
    #[test] fn tenant_and_parent_bound() {
        assert_eq!(admit(&event().term(),&schema(),&other()),Err(Refusal::Scope));
        let mut bad=event().term();replace(&mut bad,"parent_span_id",Term::Nb);
        assert_eq!(admit(&bad,&schema(),&scope()),Err(Refusal::Scope));
    }
    #[test] fn invalid_trace_ids_refused() {
        assert!(Scope::new("a","00000000000000000000000000000000","0123456789abcdef",None).is_err());
        assert!(Scope::new("a","0123456789abcdef0123456789abcdef","0123456789abcdef",Some("0123456789abcdef")).is_err());
    }
    #[test] fn rejected_fields_do_not_leak_and_mark_event() {
        let s=schema();let mut b=Builder::new(&s,scope(),0,1);
        assert_eq!(b.set("request.authorization",Value::Tag("super-secret-sentinel")),Err(Refusal::UnknownField));
        assert_eq!(b.set("provider.name",Value::Tag("super-secret-sentinel")),Err(Refusal::WrongType));
        let e=b.finish(2,10,Outcome::Ok);let output=render_surface(&e.term(),Surface::Json);
        assert!(!output.contains("super-secret-sentinel"));assert!(!output.contains("authorization"));
        assert!(e.must_keep());assert!(output.contains(r#""rejected_fields":2"#));
    }
    #[test] fn no_field_overwrite_or_counter_wrap() {
        let s=schema();let mut b=Builder::new(&s,scope(),0,1);
        b.set("cache.hit",Value::Flag(true)).unwrap();b.set("cache.hit",Value::Flag(true)).unwrap();
        assert_eq!(b.set("cache.hit",Value::Flag(false)),Err(Refusal::Conflict));
        b.add("model.output_count",u64::MAX).unwrap();assert_eq!(b.add("model.output_count",1),Err(Refusal::Overflow));
        let e=b.finish(2,10,Outcome::Error);assert_eq!(e.fields["cache.hit"],Value::Flag(true));assert_eq!(e.fields["model.output_count"],Value::Count(u64::MAX));
    }
    #[test] fn invalid_nested_payload_or_duplicates_fail() {
        let mut t=event().term();replace(&mut t,"fields",obj([("provider.name",str_t("super-secret-sentinel"))]));
        assert_eq!(admit(&t,&schema(),&scope()),Err(Refusal::WrongType));
        replace(&mut t,"fields",obj([("provider.name",str_t("local")),("provider.name",str_t("openai"))]));
        assert_eq!(admit(&t,&schema(),&scope()),Err(Refusal::Conflict));
        replace(&mut t,"fields",obj([("request.raw",obj([("secret",str_t("hidden"))]))]));
        assert_eq!(admit(&t,&schema(),&scope()),Err(Refusal::UnknownField));
    }
    #[test] fn shape_and_integer_checks() {
        let mut t=event().term();replace(&mut t,"duration_us",Term::B(Atom::Num("1.0".into())));
        assert_eq!(admit(&t,&schema(),&scope()),Err(Refusal::WrongType));
        let mut t=event().term();replace(&mut t,"clock_reversed",bool_t(true));
        assert_eq!(admit(&t,&schema(),&scope()),Err(Refusal::Shape));
    }
    #[test] fn correct_retention_and_clock() {
        let s=schema();for o in [Outcome::Error,Outcome::Cancelled,Outcome::Timeout,Outcome::Denied] {
            assert!(Builder::new(&s,scope(),1,10).finish(11,1,o).must_keep());
        }
        assert!(!Builder::new(&s,scope(),1,10).finish(11,1,Outcome::Ok).must_keep());
        let e=Builder::new(&s,scope(),1,10).finish(9,1,Outcome::Ok);
        assert!(e.must_keep());assert_eq!(admit(&e.term(),&s,&scope()).unwrap(),e);
    }
    #[test] fn schema_refuses_reserved_and_duplicate() {
        const UNKNOWN:&[Field]=&[Field{key:"request.authorization",kind:Kind::Flag}];
        const DUP:&[Field]=&[Field{key:"cache.hit",kind:Kind::Flag},Field{key:"cache.hit",kind:Kind::Counter}];
        assert!(Schema::new("telos","turn",UNKNOWN).is_err());assert!(Schema::new("telos","turn",DUP).is_err());
    }
}
