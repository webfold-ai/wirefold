use std::collections::BTreeSet;
use wirefold::codec::syntax::{
    owl_declarations, parse_rdfxml_typed, parse_turtle_typed, OwlDeclarationKind, RdfTerm,
    RdfTriple,
};
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
fn graph(t: Vec<RdfTriple>) -> BTreeSet<RdfTriple> {
    t.into_iter().collect()
}
fn parse(s: &str) -> Vec<RdfTriple> {
    parse_rdfxml_typed(s, "fixture-A").unwrap()
}
fn wrap(s: &str) -> String {
    format!(
        r#"<rdf:RDF xmlns:rdf="{RDF}" xmlns:o="{OWL}" xmlns:x="https://example.invalid/vocab#">{s}</rdf:RDF>"#
    )
}
fn iri(s: &str) -> RdfTerm {
    RdfTerm::Iri(s.to_owned())
}
fn lit(s: &str, datatype: &str, lang: Option<&str>) -> RdfTerm {
    RdfTerm::Literal {
        lexical: s.to_owned(),
        datatype: datatype.to_owned(),
        language: lang.map(str::to_owned),
    }
}
fn triple(s: &str, p: &str, o: RdfTerm) -> RdfTriple {
    RdfTriple {
        subject: iri(s),
        predicate: p.to_owned(),
        object: o,
    }
}
#[test]
fn namespace_vs_local_name() {
    let xml = wrap(
        r#"<x:ObjectProperty rdf:about="https://example.invalid/custom"></x:ObjectProperty><o:ObjectProperty rdf:about="https://example.invalid/owl"></o:ObjectProperty>"#,
    );
    let expected = graph(vec![
        triple(
            "https://example.invalid/custom",
            &format!("{RDF}type"),
            iri("https://example.invalid/vocab#ObjectProperty"),
        ),
        triple(
            "https://example.invalid/owl",
            &format!("{RDF}type"),
            iri(&format!("{OWL}ObjectProperty")),
        ),
    ]);
    assert_eq!(parse(&xml).len(), 2);
    assert_eq!(graph(parse(&xml)), expected);
    let renamed = xml
        .replace("rdf:", "r:")
        .replace("xmlns:rdf", "xmlns:r")
        .replace("o:", "ontology:")
        .replace("xmlns:o=", "xmlns:ontology=");
    assert_eq!(graph(parse(&renamed)), expected);
    let typed = parse(&xml);
    assert_eq!(
        owl_declarations(&typed),
        BTreeSet::from([(
            "https://example.invalid/owl",
            OwlDeclarationKind::ObjectProperty
        )])
    );
}
#[test]
fn prefix_shadowing_and_scope() {
    let xml = wrap(
        r#"<o:ObjectProperty rdf:about="urn:a" xmlns:o="urn:custom:"></o:ObjectProperty><o:ObjectProperty rdf:about="urn:b"/>"#,
    );
    assert_eq!(
        graph(parse(&xml)),
        graph(vec![
            triple(
                "urn:a",
                &format!("{RDF}type"),
                iri("urn:custom:ObjectProperty")
            ),
            triple(
                "urn:b",
                &format!("{RDF}type"),
                iri(&format!("{OWL}ObjectProperty"))
            )
        ])
    );
}
#[test]
fn default_namespace_and_renamed_attributes() {
    let xml = format!(
        r#"<RDF xmlns="{RDF}" xmlns:r="{RDF}"><Description r:about="urn:a"><name xmlns="urn:p:" r:resource="urn:b"/></Description></RDF>"#
    );
    assert_eq!(
        parse(&xml),
        vec![triple("urn:a", "urn:p:name", iri("urn:b"))]
    );
}
#[test]
fn literal_and_resource_not_equal() {
    let xml = wrap(
        r#"<rdf:Description rdf:about="urn:a"><x:p rdf:resource="urn:foo"/><x:p>urn:foo</x:p><x:p/></rdf:Description>"#,
    );
    let expected=graph(parse_turtle_typed(r#"@prefix x: <https://example.invalid/vocab#> . <urn:a> x:p <urn:foo>, "urn:foo", "" ."#,"fixture-A").unwrap());
    assert_eq!(graph(parse(&xml)), expected);
    assert_eq!(expected.len(), 3);
}
#[test]
fn language_reset_escape_and_lexical() {
    let xml = format!(
        r#"<rdf:RDF xmlns:rdf="{RDF}" xmlns:x="urn:p:" xml:lang="EN-au"><rdf:Description rdf:about="urn:a"><x:p>  café &amp; &#x3C; ß  </x:p><x:p xml:lang="">  a  </x:p><x:p rdf:datatype="http://www.w3.org/2001/XMLSchema#integer">001</x:p><x:p><![CDATA[a&b]]></x:p></rdf:Description></rdf:RDF>"#
    );
    let vals = parse(&xml);
    assert_eq!(
        vals.iter().map(|t| t.object.clone()).collect::<Vec<_>>(),
        vec![
            lit("  café & < ß  ", &format!("{RDF}langString"), Some("en-au")),
            lit("  a  ", "http://www.w3.org/2001/XMLSchema#string", None),
            lit("001", "http://www.w3.org/2001/XMLSchema#integer", None),
            lit("a&b", &format!("{RDF}langString"), Some("en-au"))
        ]
    );
}
#[test]
fn blanks_scoped() {
    let xml = wrap(r#"<rdf:Description rdf:nodeID="b"><x:p rdf:nodeID="b"/></rdf:Description>"#);
    let a = parse(&xml);
    let b = parse_rdfxml_typed(&xml, "fixture-B").unwrap();
    assert_eq!(a[0].subject, a[0].object);
    assert_ne!(a[0].subject, b[0].subject);
}
#[test]
fn fail_closed() {
    for inner in [
        r#"<x:C rdf:about="a"/>"#,
        r#"<x:C xml:base="urn:a:" rdf:about="urn:a"/>"#,
        r#"<x:C/>"#,
        r#"<z:C rdf:about="urn:a"/>"#,
        r#"<x:C rdf:about="urn:a"><x:p rdf:parseType="Resource"/></x:C>"#,
        r#"<x:C rdf:about="urn:a"><x:p><x:C rdf:about="urn:b"/></x:p></x:C>"#,
        r#"<x:C rdf:about="urn:a"><x:p rdf:resource="urn:b" rdf:nodeID="b"/></x:C>"#,
        r#"<x:C rdf:about="urn:a"><x:p rdf:resource="urn:b">text</x:p></x:C>"#,
        r#"<x:C rdf:about="urn:a"><x:p>&unknown;</x:p></x:C>"#,
        r#"<x:C rdf:about="urn:a"><x:p>&#0;</x:p></x:C>"#,
        r#"<x:C rdf:about="urn:a" xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" r:about="urn:b"/>"#,
        r#"<rdf:li rdf:about="urn:a"/>"#,
    ] {
        assert!(
            parse_rdfxml_typed(&wrap(inner), "fixture-A").is_err(),
            "{inner}"
        );
    }
    for input in [
        format!("<!DOCTYPE RDF>{}", wrap("")),
        wrap("").repeat(2),
        wrap("") + "<unclosed>",
        wrap("").replace(RDF, "urn:fake:"),
        "<rdf:RDF>".to_owned(),
        format!("<root/>{}", wrap("")),
    ] {
        assert!(parse_rdfxml_typed(&input, "fixture-A").is_err(), "{input}");
    }
}
#[test]
fn resource_attributes_and_xml_eols() {
    let xml=wrap("<rdf:Description rdf:about=\"urn:a\"><x:p rdf:resource=\"urn:a&amp;b\"/><x:q> a\r\nb\rc </x:q></rdf:Description>");
    let vals = parse(&xml);
    assert_eq!(vals[0].object, iri("urn:a&b"));
    assert_eq!(
        vals[1].object,
        lit(" a\nb\nc ", "http://www.w3.org/2001/XMLSchema#string", None)
    );
}
#[test]
fn empty_document_and_scope() {
    assert!(parse(&format!(r#"<RDF xmlns="{RDF}"/>"#)).is_empty());
    assert!(parse_rdfxml_typed(&wrap(""), "").is_err());
}

#[test]
fn owl_declarations_are_typed_and_deduplicated() {
    let body = format!(
        r#"<rdf:Description rdf:about="urn:literal"><rdf:type>{OWL}ObjectProperty</rdf:type></rdf:Description><o:ObjectProperty rdf:about="urn:one"/><o:ObjectProperty rdf:about="urn:one"/><rdf:Description rdf:about="urn:other"><x:type rdf:resource="{OWL}ObjectProperty"/></rdf:Description><o:ObjectProperty rdf:nodeID="blank"/>"#
    );
    let typed = parse(&wrap(&body));
    assert_eq!(
        owl_declarations(&typed),
        BTreeSet::from([("urn:one", OwlDeclarationKind::ObjectProperty)])
    );
}
#[test]
fn many_prefix_permutations() {
    let original = wrap(
        r#"<o:ObjectProperty rdf:about="urn:one"><x:p rdf:resource="urn:two"/></o:ObjectProperty>"#,
    );
    let expected = graph(parse(&original));
    for i in 0..96 {
        let renamed = original
            .replace("rdf:", &format!("r{i}:"))
            .replace("xmlns:rdf", &format!("xmlns:r{i}"))
            .replace("o:", &format!("o{i}:"))
            .replace("xmlns:o=", &format!("xmlns:o{i}="))
            .replace("x:", &format!("x{i}:"))
            .replace("xmlns:x=", &format!("xmlns:x{i}="));
        let typed = parse(&renamed);
        assert_eq!(graph(typed.clone()), expected);
        assert_eq!(
            owl_declarations(&typed),
            BTreeSet::from([("urn:one", OwlDeclarationKind::ObjectProperty)])
        );
    }
}
