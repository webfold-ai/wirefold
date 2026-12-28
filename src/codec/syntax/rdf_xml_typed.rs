//! Explicit, bounded RDF/XML profile. XML namespace processing is delegated
//! to quick-xml rather than approximating namespace identity by tag spelling.
use super::{absolute_iri, RdfTerm, RdfTriple, SyntaxError, RDF_LANG_STRING, XSD_STRING};
use quick_xml::{
    events::{BytesStart, Event},
    name::ResolveResult,
    NsReader, XmlVersion,
};
use std::collections::BTreeSet;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const MAX_INPUT: usize = 8 * 1024 * 1024;
const MAX_TRIPLES: usize = 100_000;

type Result<T> = std::result::Result<T, SyntaxError>;
fn error(s: impl Into<String>) -> SyntaxError {
    SyntaxError::new(s.into())
}
fn xml_error(e: impl std::fmt::Display) -> SyntaxError {
    error(format!("RDF/XML: {e}"))
}
fn valid_char(c: char) -> bool {
    matches!(c, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}
fn ncname(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes
        .next()
        .is_some_and(|b| b == b'_' || b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
fn qualified(s: &str) -> bool {
    match s.split_once(':') {
        Some((p, l)) => ncname(p) && ncname(l),
        None => ncname(s),
    }
}
fn iri(s: String) -> Result<String> {
    absolute_iri(s).map_err(|_| error("RDF/XML profile requires valid absolute IRIs"))
}
fn expanded(ns: ResolveResult<'_>, local: &str) -> Result<(String, String)> {
    if !ncname(local) {
        return Err(error("unsupported XML name in RDF/XML profile"));
    }
    let ns = match ns {
        ResolveResult::Bound(n) => n.as_ref().to_owned(),
        ResolveResult::Unbound => String::new(),
        ResolveResult::Unknown(_) => return Err(error("unbound XML namespace prefix")),
    };
    if !ns.is_empty() {
        iri(ns.clone())?;
    }
    Ok((ns, local.to_owned()))
}
fn rdf(local: &str) -> String {
    format!("{RDF}{local}")
}
fn lang(value: &str) -> Result<Option<String>> {
    if value.is_empty() {
        return Ok(None);
    }
    let mut parts = value.split('-');
    if !parts
        .next()
        .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphabetic()))
        || parts.any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(error("invalid RDF language tag"));
    }
    Ok(Some(value.to_ascii_lowercase()))
}
fn attrs(reader: &NsReader<&[u8]>, e: &BytesStart<'_>) -> Result<Vec<(String, String, String)>> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for attr in e.attributes() {
        let a = attr.map_err(xml_error)?;
        let raw = a.key.as_ref();
        if !qualified(raw) {
            return Err(error("unsupported XML attribute name"));
        }
        if raw == "xmlns" || raw.starts_with("xmlns:") {
            // NsReader stores namespace URI bytes; do not silently mishandle
            // escaped/normalized namespace declarations in this strict profile.
            if a.value
                .bytes()
                .any(|b| matches!(b, b'&' | b'\t' | b'\r' | b'\n'))
            {
                return Err(error("escaped namespace URI unsupported"));
            }
            continue;
        }
        let (ns, local) = reader.resolver().resolve_attribute(a.key);
        let (ns, local) = expanded(ns, local.as_ref())?;
        if !seen.insert((ns.clone(), local.clone())) {
            return Err(error("duplicate expanded attribute"));
        }
        let value = a
            .normalized_value(XmlVersion::Explicit1_0)
            .map_err(xml_error)?
            .into_owned();
        if !value.chars().all(valid_char) {
            return Err(error("invalid XML character"));
        }
        out.push((ns, local, value));
    }
    Ok(out)
}
fn blank(s: String, scope: &str) -> Result<RdfTerm> {
    if !ncname(&s) {
        return Err(error("unsupported RDF nodeID"));
    }
    Ok(RdfTerm::Blank {
        document_scope: scope.to_owned(),
        label: s,
    })
}
fn xml_lang(
    attributes: &mut Vec<(String, String, String)>,
    inherited: Option<String>,
) -> Result<Option<String>> {
    let pos = attributes
        .iter()
        .position(|(ns, local, _)| ns == XML && local == "lang");
    if let Some(i) = pos {
        lang(&attributes.remove(i).2)
    } else {
        Ok(inherited)
    }
}
fn valid_rdf_name(ns: &str, local: &str, node: bool) -> bool {
    if ns.is_empty() || ns == XML {
        return false;
    }
    if ns != RDF {
        return true;
    }
    !matches!(
        local,
        "RDF"
            | "ID"
            | "about"
            | "parseType"
            | "resource"
            | "nodeID"
            | "datatype"
            | "li"
            | "aboutEach"
            | "aboutEachPrefix"
            | "bagID"
    ) && (node || local != "Description")
}
struct Node {
    subject: RdfTerm,
    language: Option<String>,
}
struct Property {
    predicate: String,
    object: Option<RdfTerm>,
    datatype: Option<String>,
    language: Option<String>,
    text: String,
}
struct Parser<'a> {
    scope: &'a str,
    root_open: bool,
    root_seen: bool,
    node: Option<Node>,
    root_language: Option<String>,
    property: Option<Property>,
    triples: Vec<RdfTriple>,
}
impl Parser<'_> {
    fn push(&mut self, triple: RdfTriple) -> Result<()> {
        if self.triples.len() >= MAX_TRIPLES {
            return Err(error("RDF/XML triple budget exceeded"));
        }
        self.triples.push(triple);
        Ok(())
    }
    fn start(&mut self, reader: &NsReader<&[u8]>, e: &BytesStart<'_>) -> Result<()> {
        let name = e.name();
        if !qualified(name.as_ref()) {
            return Err(error("unsupported XML element name"));
        }
        let (ns, local) = reader.resolver().resolve_element(name);
        let (ns, local) = expanded(ns, local.as_ref())?;
        let mut attributes = attrs(reader, e)?;
        if self.property.is_some() {
            return Err(error("nested RDF/XML properties unsupported"));
        }
        if !self.root_open {
            if self.root_seen || ns != RDF || local != "RDF" {
                return Err(error("expected one RDF namespace root"));
            }
            self.root_language = xml_lang(&mut attributes, None)?;
            if !attributes.is_empty() {
                return Err(error("unsupported RDF/XML root attribute"));
            }
            self.root_seen = true;
            self.root_open = true;
            return Ok(());
        }
        if self.node.is_none() {
            if !valid_rdf_name(&ns, &local, true) {
                return Err(error("unsupported RDF/XML node name"));
            }
            let language = xml_lang(&mut attributes, self.root_language.clone())?;
            let mut subject = None;
            for (a, l, v) in attributes {
                if a != RDF || subject.is_some() {
                    return Err(error("unsupported RDF/XML node attributes"));
                }
                subject = Some(match l.as_str() {
                    "about" => RdfTerm::Iri(iri(v)?),
                    "nodeID" => blank(v, self.scope)?,
                    _ => return Err(error("unsupported RDF/XML node attribute")),
                });
            }
            let subject = subject
                .ok_or_else(|| error("anonymous RDF/XML node unsupported; use named nodeID"))?;
            if ns != RDF || local != "Description" {
                self.push(RdfTriple {
                    subject: subject.clone(),
                    predicate: rdf("type"),
                    object: RdfTerm::Iri(iri(format!("{ns}{local}"))?),
                })?;
            }
            self.node = Some(Node { subject, language });
            return Ok(());
        }
        if !valid_rdf_name(&ns, &local, false) {
            return Err(error("unsupported RDF/XML property name"));
        }
        let language = xml_lang(
            &mut attributes,
            self.node.as_ref().unwrap().language.clone(),
        )?;
        let mut object = None;
        let mut datatype = None;
        for (a, l, v) in attributes {
            if a != RDF {
                return Err(error("unsupported RDF/XML property attribute"));
            }
            match l.as_str() {
                "resource" if object.is_none() => object = Some(RdfTerm::Iri(iri(v)?)),
                "nodeID" if object.is_none() => object = Some(blank(v, self.scope)?),
                "datatype" if datatype.is_none() => datatype = Some(iri(v)?),
                _ => {
                    return Err(error(
                        "unsupported or conflicting RDF/XML property attribute",
                    ))
                }
            }
        }
        if object.is_some() && datatype.is_some() {
            return Err(error("conflicting RDF/XML property types"));
        }
        self.property = Some(Property {
            predicate: iri(format!("{ns}{local}"))?,
            object,
            datatype,
            language,
            text: String::new(),
        });
        Ok(())
    }
    fn end(&mut self) -> Result<()> {
        if let Some(p) = self.property.take() {
            let object = if let Some(o) = p.object {
                if !p.text.is_empty() {
                    return Err(error("RDF/XML resource property contains text"));
                }
                o
            } else {
                let (datatype, language) = if let Some(d) = p.datatype {
                    if d == RDF_LANG_STRING {
                        return Err(error("rdf:langString requires a language tag"));
                    }
                    (d, None)
                } else if p.language.is_some() {
                    (RDF_LANG_STRING.to_owned(), p.language)
                } else {
                    (XSD_STRING.to_owned(), None)
                };
                RdfTerm::Literal {
                    lexical: p.text,
                    datatype,
                    language,
                }
            };
            self.push(RdfTriple {
                subject: self.node.as_ref().unwrap().subject.clone(),
                predicate: p.predicate,
                object,
            })?;
        } else if self.node.take().is_some() {
        } else if self.root_open {
            self.root_open = false;
        } else {
            return Err(error("unexpected closing RDF/XML element"));
        }
        Ok(())
    }
    fn text(&mut self, text: &str) -> Result<()> {
        if !text.chars().all(valid_char) {
            return Err(error("invalid XML character"));
        }
        if let Some(p) = &mut self.property {
            p.text.push_str(text);
        } else if !text
            .bytes()
            .all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
        {
            return Err(error("unexpected RDF/XML text"));
        }
        Ok(())
    }
}

/// Parse a strict RDF/XML 1.0 subset into typed RDF terms (RDF 1.1 identity).
/// Named nodes, scoped blank node IDs, typed nodes, text, language, datatypes
/// and resource properties are supported. Relative IRIs, xml:base, collections,
/// anonymous/nested nodes and reification are explicitly refused. Legacy
/// parse_rdfxml is unchanged; semantic consumers must use this typed path.
pub fn parse_rdfxml_typed(input: &str, document_scope: &str) -> Result<Vec<RdfTriple>> {
    if input.len() > MAX_INPUT || document_scope.is_empty() || !input.chars().all(valid_char) {
        return Err(error(
            "invalid RDF/XML input/scope or input budget exceeded",
        ));
    }
    let mut reader = NsReader::from_str(input);
    reader.config_mut().check_comments = true;
    reader.resolver_mut().set_max_namespace_bindings(256);
    let mut parser = Parser {
        scope: document_scope,
        root_open: false,
        root_seen: false,
        node: None,
        root_language: None,
        property: None,
        triples: Vec::new(),
    };
    let mut declaration_seen = false;
    loop {
        match reader.read_event().map_err(xml_error)? {
            Event::Start(e) => parser.start(&reader, &e)?,
            Event::Empty(e) => {
                parser.start(&reader, &e)?;
                parser.end()?;
            }
            Event::End(_) => parser.end()?,
            Event::Text(t) => parser.text(&t.xml10_content())?,
            Event::CData(t) => {
                if parser.property.is_none() {
                    return Err(error("CDATA outside RDF/XML property"));
                }
                parser.text(&t.xml10_content())?;
            }
            Event::GeneralRef(r) => {
                if parser.property.is_none() {
                    return Err(error("entity outside RDF/XML property"));
                }
                if let Some(c) = r.resolve_char_ref().map_err(xml_error)? {
                    parser.text(&c.to_string())?;
                } else {
                    let s = match r.as_ref() {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "apos" => "'",
                        "quot" => "\"",
                        _ => return Err(error("unsupported XML entity")),
                    };
                    parser.text(s)?;
                }
            }
            Event::Comment(_) => {}
            Event::Decl(d) => {
                if declaration_seen
                    || parser.root_seen
                    || d.version().map_err(xml_error)?.as_ref() != "1.0"
                    || d.encoding()
                        .transpose()
                        .map_err(xml_error)?
                        .is_some_and(|e| !e.eq_ignore_ascii_case("UTF-8"))
                {
                    return Err(error("unsupported XML declaration"));
                }
                declaration_seen = true;
            }
            Event::PI(_) => return Err(error("XML processing instruction unsupported")),
            Event::DocType(_) => return Err(error("DOCTYPE unsupported")),
            Event::Eof => {
                if !parser.root_seen || parser.root_open {
                    return Err(error("incomplete RDF/XML root"));
                }
                return Ok(parser.triples);
            }
        }
    }
}
