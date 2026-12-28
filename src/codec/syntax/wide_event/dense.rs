//! Dense, compiled-slot in-process producer, using Wirefold canonical term only at export.
use super::*;
use std::ptr;
pub struct Compiled<'a> {
    schema: &'a Schema,
    fields: Vec<(&'static str, Kind)>,
}
#[derive(Clone,Copy)]
pub struct Slot<'a> { owner: &'a Compiled<'a>, index: usize }
impl<'a> Compiled<'a> {
    pub fn new(schema: &'a Schema) -> Self {
        Self { schema, fields: schema.fields.iter().map(|(&key,&kind)|(key,kind)).collect() }
    }
    pub fn slot(&'a self, key: &str) -> Option<Slot<'a>> {
        let index=self.fields.binary_search_by_key(&key, |x| x.0).ok()?;
        Some(Slot {owner:self,index})
    }
    pub fn builder(&'a self, scope: Scope, sequence:u64, started_ms:u64) -> DenseBuilder<'a> {
        DenseBuilder {schema:self,scope,sequence,started_ms,words:[0;MAX_FIELDS],presence:[0;4],rejected:0}
    }
}
pub struct DenseBuilder<'a> {
    schema:&'a Compiled<'a>, scope:Scope, sequence:u64, started_ms:u64,
    words:[u64;MAX_FIELDS], presence:[u64;4], rejected:u64,
}
#[inline] fn marked(bits:&[u64;4],i:usize)->bool { bits[i/64]&(1u64<<(i%64))!=0 }
#[inline] fn mark(bits:&mut [u64;4],i:usize) { bits[i/64]|=1u64<<(i%64); }
fn encode(kind:Kind,v:Value)->Result<u64,Refusal>{
    match (kind,v) {
        (Kind::Counter,Value::Count(n))=>Ok(n),
        (Kind::Gauge,Value::Gauge(n))=>Ok(n as u64),
        (Kind::Flag,Value::Flag(b))=>Ok(b as u64),
        (Kind::Tag(tags),Value::Tag(t))=>tags.iter().position(|x|*x==t).map(|i|i as u64).ok_or(Refusal::WrongType),
        _=>Err(Refusal::WrongType)
    }
}
fn decode(kind:Kind,v:u64)->Value{
    match kind {Kind::Counter=>Value::Count(v),Kind::Gauge=>Value::Gauge(v as i64),
        Kind::Flag=>Value::Flag(v!=0),Kind::Tag(tags)=>Value::Tag(tags[v as usize])}
}
impl<'a> DenseBuilder<'a>{
    #[inline] fn refuse<T>(&mut self,e:Refusal)->Result<T,Refusal>{ self.rejected=self.rejected.saturating_add(1);Err(e) }
    #[inline] pub fn set(&mut self,slot:Slot<'a>,value:Value)->Result<(),Refusal>{
        if !ptr::eq(slot.owner,self.schema){return self.refuse(Refusal::Schema)}
        let i=slot.index;
        let word=match encode(self.schema.fields[i].1,value){Ok(v)=>v,Err(e)=>return self.refuse(e)};
        if marked(&self.presence,i) {if self.words[i]==word{return Ok(())}return self.refuse(Refusal::Conflict)}
        self.words[i]=word;mark(&mut self.presence,i);Ok(())
    }
    #[inline] pub fn add(&mut self,slot:Slot<'a>,delta:u64)->Result<(),Refusal>{
        if !ptr::eq(slot.owner,self.schema){return self.refuse(Refusal::Schema)}
        let i=slot.index;if self.schema.fields[i].1!=Kind::Counter{return self.refuse(Refusal::WrongType)}
        let Some(n)=self.words[i].checked_add(delta) else{return self.refuse(Refusal::Overflow)};
        self.words[i]=n;mark(&mut self.presence,i);Ok(())
    }
    pub fn set_named(&mut self,key:&str,value:Value)->Result<(),Refusal>{
        let Some(slot)=self.schema.slot(key)else{return self.refuse(Refusal::UnknownField)};self.set(slot,value)
    }
    pub fn finish(self,finished_ms:u64,duration_us:u64,outcome:Outcome)->DenseEvent<'a>{
        DenseEvent{inner:self,finished_ms,duration_us,outcome}
    }
}
pub struct DenseEvent<'a>{inner:DenseBuilder<'a>,finished_ms:u64,duration_us:u64,outcome:Outcome}
impl<'a> DenseEvent<'a>{
    /// Only for already-validated native producer objects; external wire data still requires parsing/admission.
    pub fn admit_typed(&self,schema:&Compiled<'a>,trusted:&Scope)->Result<(),Refusal>{
        if !ptr::eq(self.inner.schema,schema){return Err(Refusal::Schema)}
        if &self.inner.scope!=trusted{return Err(Refusal::Scope)} Ok(())
    }
    pub fn replay(&self,other:&Self)->Result<(),Refusal>{
        other.admit_typed(self.inner.schema,&self.inner.scope)?;
        if self.inner.sequence!=other.inner.sequence||self.inner.started_ms!=other.inner.started_ms
            ||self.finished_ms!=other.finished_ms||self.duration_us!=other.duration_us||self.outcome!=other.outcome
            ||self.inner.rejected!=other.inner.rejected||self.inner.presence!=other.inner.presence
            ||self.inner.words!=other.inner.words{return Err(Refusal::Conflict)}Ok(())
    }
    pub fn must_keep(&self)->bool{self.outcome!=Outcome::Ok||self.inner.rejected!=0||self.finished_ms<self.inner.started_ms}
    /// Numeric columns only, attached to the separately authenticated immutable row/schema.
    /// This is NOT a self-authenticating or complete wire envelope. One reusable Wirefold
    /// speed-face seed, no JSON, no entropy coding. The returned view is aligned and borrowed.
    pub fn pack_columns<'b>(&'b self,seed:&'b mut crate::codec::web::Seed)
        -> crate::codec::web::Wire<'b,u64> {
        let x=&self.inner;
        let mut row=[0u64;MAX_FIELDS+10];
        row[..6].copy_from_slice(&[x.sequence,x.started_ms,self.finished_ms,self.duration_us,self.outcome as u64,x.rejected]);
        row[6..10].copy_from_slice(&x.presence);
        let len=x.schema.fields.len();
        row[10..10+len].copy_from_slice(&x.words[..len]);
        crate::codec::web::pack_into(seed,&row[..10+len]);
        // The seed was just constructed with the matching type and length.
        crate::codec::web::Wire::open(seed.as_bytes()).expect("fresh Wirefold seed")
    }
    pub fn term(&self)->Term{
        let x=&self.inner;
        let fields=x.schema.fields.iter().enumerate().filter(|(i,_)|marked(&x.presence,*i))
            .map(|(i,(k,kind))|((*k).into(),field_t(decode(*kind,x.words[i])))).collect();
        obj([
            ("version",num_t(1)),("workspace_id",str_t(&x.scope.workspace)),
            ("trace_id",str_t(&x.scope.trace)),("span_id",str_t(&x.scope.span)),
            ("parent_span_id",x.scope.parent.as_deref().map(str_t).unwrap_or(Term::Nb)),
            ("service",str_t(x.schema.schema.service)),("operation",str_t(x.schema.schema.operation)),
            ("sequence",num_t(x.sequence)),("started_ms",num_t(x.started_ms)),
            ("finished_ms",num_t(self.finished_ms)),("duration_us",num_t(self.duration_us)),
            ("outcome",str_t(self.outcome.as_str())),("clock_reversed",bool_t(self.finished_ms<x.started_ms)),
            ("rejected_fields",num_t(x.rejected)),("fields",Term::Bu(fields)),
        ])
    }
}
#[cfg(test)]
mod tests{
 use super::*;
 use crate::codec::syntax::{parse_surface,render_surface,Surface,cerealize_term,decerealize_term};
 const F:&[Field]=&[Field{key:"model.count",kind:Kind::Counter},Field{key:"cache.hit",kind:Kind::Flag},Field{key:"runtime.gauge",kind:Kind::Gauge},Field{key:"provider.name",kind:Kind::Tag(&["local","remote"])}];
 fn scope(w:&str)->Scope{Scope::new(w,"0123456789abcdef0123456789abcdef","0123456789abcdef",None).unwrap()}
 #[test] fn parity_json_binary_tenant_replay() {
  let s=Schema::new("telos","turn",F).unwrap();let c=Compiled::new(&s);let ctx=scope("workspace");
  let mut a=Builder::new(&s,ctx.clone(),1,10);let mut b=c.builder(ctx.clone(),1,10);
  for (k,v) in [("model.count",Value::Count(u64::MAX)),("cache.hit",Value::Flag(false)),("runtime.gauge",Value::Gauge(i64::MIN)),("provider.name",Value::Tag("local"))]{
   a.set(k,v).unwrap();b.set(c.slot(k).unwrap(),v).unwrap();
  }
  assert_eq!(a.add("model.count",1),Err(Refusal::Overflow));assert_eq!(b.add(c.slot("model.count").unwrap(),1),Err(Refusal::Overflow));
  assert_eq!(a.set("provider.name",Value::Tag("secret")),Err(Refusal::WrongType));assert_eq!(b.set_named("provider.name",Value::Tag("secret")),Err(Refusal::WrongType));
  assert_eq!(a.set("request.raw",Value::Flag(true)),Err(Refusal::UnknownField));assert_eq!(b.set_named("request.raw",Value::Flag(true)),Err(Refusal::UnknownField));
  let a=a.finish(9,1,Outcome::Ok);let b=b.finish(9,1,Outcome::Ok);
  assert_eq!(a.term(),b.term());assert_eq!(a.must_keep(),b.must_keep());
  assert_eq!(b.admit_typed(&c,&scope("foreign")),Err(Refusal::Scope));
  assert_eq!(b.admit_typed(&c,&ctx),Ok(()));assert_eq!(b.replay(&b),Ok(()));
  let another=c.builder(ctx.clone(),2,10).finish(9,1,Outcome::Error);assert_eq!(b.replay(&another),Err(Refusal::Conflict));
  let json=render_surface(&b.term(),Surface::Json);
  assert!(!json.contains("secret"));assert_eq!(admit(&parse_surface(Surface::Json,&json).unwrap(),&s,&ctx).unwrap(),a);
  let bin=cerealize_term(&b.term());assert_eq!(admit(&decerealize_term(&bin).unwrap(),&s,&ctx).unwrap(),a);
  let mut seed=crate::codec::web::Seed::new();
  let wire=b.pack_columns(&mut seed);assert_eq!(wire.len(),14);assert_eq!(*wire.get(0),1);
  assert_eq!(*wire.get(10+c.slot("model.count").unwrap().index),u64::MAX);
  assert_eq!(*wire.get(10+c.slot("runtime.gauge").unwrap().index),i64::MIN as u64);
 }
 #[test] fn foreign_handle_rejected() {
  let s=Schema::new("telos","turn",F).unwrap();let a=Compiled::new(&s);let b=Compiled::new(&s);
  let mut acc=a.builder(scope("ws"),1,1);assert_eq!(acc.set(b.slot("model.count").unwrap(),Value::Count(1)),Err(Refusal::Schema));
 }
}
