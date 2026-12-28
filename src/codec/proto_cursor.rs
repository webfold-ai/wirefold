//! Borrowed protobuf framing shared by strict schema-specific decoders.
//! Fixed-width and packed repeated representations remain exact raw bytes.
use super::{read_uvarint,read_len,take_slice,DecodeError};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Value<'a>{
 /// Protobuf varint; callers apply signed/zigzag type semantics from schema.
 Varint(u64),
 /// Fixed64 raw little-endian bytes (can represent IEEE binary64).
 Fixed64(&'a [u8]),
 /// Borrowed length-delimited field, including packed scalars or raw tensor.
 Bytes(&'a [u8]),
 /// Fixed32 raw little-endian bytes (can represent IEEE binary32).
 Fixed32(&'a [u8]),
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Field<'a>{pub number:u32,pub value:Value<'a>}
/// Bounded nonrecursive cursor. A decoder must apply its own schema and nested-message budget.
pub struct Cursor<'a>{bytes:&'a[u8],pos:usize,left:usize}
impl<'a> Cursor<'a>{
 pub fn new(bytes:&'a[u8],max_fields:usize)->Self{Self{bytes,pos:0,left:max_fields}}
 pub fn next_field(&mut self)->Result<Option<Field<'a>>,DecodeError>{
  if self.pos==self.bytes.len(){return Ok(None)}
  if self.left==0{return Err(DecodeError::TooLarge)}self.left-=1;
  let tag=read_uvarint(self.bytes,&mut self.pos)?;
  let number=u32::try_from(tag>>3).map_err(|_|DecodeError::Malformed)?;
  if number==0||number>0x1fff_ffff{return Err(DecodeError::Malformed)}
  let value=match tag&7{
   0=>Value::Varint(read_uvarint(self.bytes,&mut self.pos)?),
   1=>Value::Fixed64(take_slice(self.bytes,&mut self.pos,8)?),
   2=>{let n=read_len(self.bytes,&mut self.pos)?;Value::Bytes(take_slice(self.bytes,&mut self.pos,n)?)},
   5=>Value::Fixed32(take_slice(self.bytes,&mut self.pos,4)?),
   _=>return Err(DecodeError::Malformed),
  };Ok(Some(Field{number,value}))
 }
}
/// Packed varint cursor, also bounded. Caller decides signed representation.
pub struct PackedVarints<'a>{bytes:&'a[u8],pos:usize,left:usize}
impl<'a>PackedVarints<'a>{
 pub fn new(bytes:&'a[u8],max:usize)->Self{Self{bytes,pos:0,left:max}}
 pub fn next_value(&mut self)->Result<Option<u64>,DecodeError>{
  if self.pos==self.bytes.len(){return Ok(None)}if self.left==0{return Err(DecodeError::TooLarge)}self.left-=1;
  read_uvarint(self.bytes,&mut self.pos).map(Some)
 }
}
