#![cfg(feature = "codec")]
use wirefold::codec::{DecodeError, proto_cursor::{Cursor,Field,PackedVarints,Value}};
#[test]
fn all_wire_arms_borrow_raw_bytes() {
    let bytes=[0x08,0x96,0x01, 0x11,1,2,3,4,5,6,7,8, 0x1a,2,9,10, 0x25,11,12,13,14];
    let mut cursor=Cursor::new(&bytes,4);
    assert_eq!(cursor.next_field().unwrap(),Some(Field{number:1,value:Value::Varint(150)}));
    let fixed=cursor.next_field().unwrap().unwrap();
    assert_eq!(fixed,Field{number:2,value:Value::Fixed64(&bytes[4..12])});
    let Value::Fixed64(s)=fixed.value else {panic!()};
    assert_eq!(s.as_ptr(),bytes[4..].as_ptr());
    let len=cursor.next_field().unwrap().unwrap();
    assert_eq!(len,Field{number:3,value:Value::Bytes(&bytes[14..16])});
    let Value::Bytes(s)=len.value else {panic!()};
    assert_eq!(s.as_ptr(),bytes[14..].as_ptr());
    assert_eq!(cursor.next_field().unwrap(),Some(Field{number:4,value:Value::Fixed32(&bytes[17..21])}));
    assert_eq!(cursor.next_field().unwrap(),None);
}
#[test]
fn limits_and_empty_are_distinct() {
    let mut empty=Cursor::new(&[],0);
    assert_eq!(empty.next_field().unwrap(),None);
    let mut c=Cursor::new(&[8,1,8,2],1);
    assert!(c.next_field().unwrap().is_some());
    assert!(matches!(c.next_field(),Err(DecodeError::TooLarge)));
    let mut p=PackedVarints::new(&[0,0x96,0x01],2);
    assert_eq!(p.next_value().unwrap(),Some(0));
    assert_eq!(p.next_value().unwrap(),Some(150));
    assert_eq!(p.next_value().unwrap(),None);
    assert!(matches!(PackedVarints::new(&[1],0).next_value(),Err(DecodeError::TooLarge)));
}
#[test]
fn refuses_invalid_truncated_and_overflow() {
    for bytes in [&[0][..],&[0x0b],&[0x0c],&[0x0e],&[0x0f],&[0x80,0x80,0x80,0x80,0x10]] {
        assert!(matches!(Cursor::new(bytes,2).next_field(),Err(DecodeError::Malformed)));
    }
    for bytes in [&[8,0x80][..],&[0x11,1,2],&[0x1a,3,1],&[0x25,1,2],&[0x80]] {
        assert!(matches!(Cursor::new(bytes,2).next_field(),Err(DecodeError::Truncated)));
    }
    assert!(matches!(PackedVarints::new(&[0xff;10],1).next_value(),Err(DecodeError::Malformed)));
}
