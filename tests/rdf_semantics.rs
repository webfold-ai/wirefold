#![cfg(feature = "syntax")]

use wirefold::codec::syntax::{parse_rdfxml, parse_turtle, render_turtle, Atom, SyntaxTerm};

fn objects<'a>(term: &'a SyntaxTerm, subject: &str, predicate: &str) -> &'a [SyntaxTerm] {
    let SyntaxTerm::Bu(subjects) = term else {
        panic!("subjects")
    };
    let SyntaxTerm::Bu(predicates) = &subjects.iter().find(|(s, _)| s == subject).unwrap().1 else {
        panic!("predicates")
    };
    let SyntaxTerm::Fourth(items) = &predicates.iter().find(|(p, _)| p == predicate).unwrap().1
    else {
        panic!("objects")
    };
    items
}

#[test]
fn turtle_iri_and_literal_with_the_same_text_remain_distinct() {
    let iri = parse_turtle("<urn:s> <urn:p> <urn:o> .").unwrap();
    let literal = parse_turtle("<urn:s> <urn:p> \"urn:o\" .").unwrap();
    assert_ne!(iri, literal);
    assert_eq!(parse_turtle(&render_turtle(&literal)).unwrap(), literal);
}

#[test]
fn rdfxml_iri_and_literal_with_the_same_text_remain_distinct() {
    let prefix = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:ex=\"urn:\"><rdf:Description rdf:about=\"urn:s\">";
    let suffix = "</rdf:Description></rdf:RDF>";
    let iri = parse_rdfxml(&format!("{prefix}<ex:p rdf:resource=\"urn:o\" />{suffix}")).unwrap();
    let literal = parse_rdfxml(&format!("{prefix}<ex:p>urn:o</ex:p>{suffix}")).unwrap();
    assert_ne!(iri, literal);
}

#[test]
fn nested_blank_node_properties_preserve_owl_restriction_edges() {
    let term = parse_turtle("@prefix owl: <http://www.w3.org/2002/07/owl#> .\n<urn:Pump> <urn:subClassOf> [ a owl:Restriction ; owl:onProperty <urn:hasMotor> ; owl:someValuesFrom <urn:Motor> ] .").unwrap();
    let SyntaxTerm::B(Atom::Str(blank)) = &objects(&term, "urn:Pump", "urn:subClassOf")[0] else {
        panic!("blank reference")
    };
    assert!(blank.starts_with("_:"));
    assert_eq!(
        objects(&term, blank, "http://www.w3.org/2002/07/owl#onProperty"),
        &[SyntaxTerm::B(Atom::Str("urn:hasMotor".into()))]
    );
    assert_eq!(parse_turtle(&render_turtle(&term)).unwrap(), term);
}

#[test]
fn anonymous_blank_nodes_do_not_alias_explicit_labels() {
    let term = parse_turtle("_:wirefold0 <urn:p> <urn:a> . <urn:s> <urn:p> [ <urn:p> <urn:b> ] .")
        .unwrap();
    let SyntaxTerm::B(Atom::Str(blank)) = &objects(&term, "urn:s", "urn:p")[0] else {
        panic!("blank reference")
    };
    assert_ne!(blank, "_:wirefold0");
    assert_eq!(
        objects(&term, "_:wirefold0", "urn:p"),
        &[SyntaxTerm::B(Atom::Str("urn:a".into()))]
    );
}

#[test]
fn shacl_property_shape_syntax_preserves_path_and_minimum() {
    let term = parse_turtle("@prefix sh: <http://www.w3.org/ns/shacl#> . <urn:Shape> sh:property [ sh:path <urn:hasPoint> ; sh:minCount 1 ] .").unwrap();
    let SyntaxTerm::B(Atom::Str(blank)) =
        &objects(&term, "urn:Shape", "http://www.w3.org/ns/shacl#property")[0]
    else {
        panic!("blank reference")
    };
    assert_eq!(
        objects(&term, blank, "http://www.w3.org/ns/shacl#minCount"),
        &[SyntaxTerm::B(Atom::Str("1".into()))]
    );
}

#[test]
fn utf8_and_escaped_unicode_literals_have_the_same_lexical_value() {
    let utf8 = parse_turtle("<urn:s> <urn:p> \"café 🐦\" .").unwrap();
    let escaped = parse_turtle("<urn:s> <urn:p> \"caf\\u00e9 \\U0001f426\" .").unwrap();
    assert_eq!(utf8, escaped);
    assert_eq!(parse_turtle(&render_turtle(&utf8)).unwrap(), utf8);
}

#[test]
fn turtle_renderer_preserves_multiple_objects_and_literal_annotations() {
    let term = parse_turtle("<urn:s> <urn:p> \"a: b\"@en , \"2\"^^<http://www.w3.org/2001/XMLSchema#integer>, <urn:o> .").unwrap();
    assert_eq!(parse_turtle(&render_turtle(&term)).unwrap(), term);
}

#[test]
fn literals_cannot_be_subjects_and_statements_require_separators() {
    assert!(parse_turtle("\"invalid\" <urn:p> <urn:o> .").is_err());
    assert!(parse_turtle("<urn:s> <urn:p> <urn:o> <urn:q> <urn:r> .").is_err());
    assert!(parse_turtle("<urn:s> <urn:p> <urn:o>").is_err());
}
