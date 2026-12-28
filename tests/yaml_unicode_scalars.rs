#![cfg(feature = "syntax")]
use wirefold::codec::syntax::{parse_yaml, parse_surface_ref, Surface, SyntaxTerm, SyntaxTermRef, Atom, AtomRef};
#[test]
fn idempotent_plain_dictionary_scalars() {
    let yaml="labels:\n  - \u{3000}\n  - \u{00a0}\n  - \u{3000}字\u{3000}\n  - 한글\u{3000}\n  - 日本語\u{00a0}\n";
    let expected=["\u{3000}","\u{00a0}","\u{3000}字\u{3000}","한글\u{3000}","日本語\u{00a0}"];
    let owned=parse_yaml(yaml).unwrap();
    let SyntaxTerm::Bu(ref fields)=owned else {panic!()};
    let SyntaxTerm::Fourth(ref labels)=fields[0].1 else {panic!()};
    assert_eq!(labels.len(),expected.len());
    for (term,label) in labels.iter().zip(expected){
        assert_eq!(*term,SyntaxTerm::B(Atom::Str(label.into())));
    }
    let borrowed=parse_surface_ref(Surface::Yaml,yaml).unwrap();
    let SyntaxTermRef::Bu(ref fields)=borrowed else {panic!()};
    let SyntaxTermRef::Fourth(ref labels)=fields[0].1 else {panic!()};
    for (term,label) in labels.iter().zip(expected){
        let SyntaxTermRef::B(AtomRef::Str(s))=term else {panic!()};
        assert_eq!(s.as_ref(),label);
        assert!(matches!(s,std::borrow::Cow::Borrowed(_)));
    }
    assert_eq!(borrowed.into_owned(),owned);
}
#[test]
fn plain_comment_and_flow_preserve_unicode() {
    let yaml="first: 字\u{3000} # comment\nsecond: [\u{00a0}, \u{3000}字\u{3000}]\n";
    let SyntaxTerm::Bu(fields)=parse_yaml(yaml).unwrap() else {panic!()};
    assert_eq!(fields[0].1,SyntaxTerm::B(Atom::Str("字\u{3000}".into())));
    assert_eq!(fields[1].1,SyntaxTerm::Fourth(vec![SyntaxTerm::B(Atom::Str("\u{00a0}".into())),SyntaxTerm::B(Atom::Str("\u{3000}字\u{3000}".into()))]));
}
