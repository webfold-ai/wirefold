//! The two RDF ontology surfaces — Turtle and RDF/XML — parsers and renderers. Entry points
//! ([`parse_turtle`], [`parse_rdfxml`], [`render_turtle`], [`render_rdfxml`]) are re-exported by
//! [`super`]. The honest scope of each is stated in the headers below.

use super::surfaces::{depth_error, MAX_NESTING_DEPTH};
use super::{Atom, SyntaxError, SyntaxTerm};
use crate::{Coord, FoldKey};

// ═══════════════════════════════════════════════════════════════════════════
// Turtle (RDF 1.1 Turtle) and RDF/XML — OWL ontology ingestion surfaces.
// ═══════════════════════════════════════════════════════════════════════════
//
// Turtle and RDF/XML are the two wire formats SEPA, SAREF, OEO, Brick, OWL
// ontologies, and every published smart-grid/cim/rdf export actually ship in.
// A single `SyntaxTerm` tree holds either, walked the same way by the
// ontology-store OWL lifter. Scope (honest): supports the subset that every
// real ontology actually uses — `@prefix` declarations, IRIs (`<...>` and
// prefixed), blank nodes (`_:b`), string literals with `^^xsd:` and `@lang`
// tags, the `a` shorthand for `rdf:type`, `;` for repeated predicates on the
// same subject, `,` for multiple objects on the same predicate, `.` for
// statement terminators. Anything more exotic (nested blank-node property
// lists `[ ... ]`, RDF collections `( ... )`, reified statements) fails
// loudly — better than a parser that silently mis-lifts an ontology.

/// Turtle parser. The lifted shape:
/// `Bu { subject_iri → Bu { predicate_iri → Fourth([object_term, ...]) } }`
/// where each `object_term` is either `B(Str(iri))` for a resource reference
/// or `B(Str(literal))` for a plain string literal (typed literals carry the
/// `^^xsd:...` suffix in the string — the ontology walker can split it).
/// Lossless RDF 1.1 term identity for the supported Turtle subset.
/// A blank node is scoped to its source document, not a globally named resource.
/// Term equality is distinct from SPARQL value equality (no numeric coercion).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RdfTerm {
    Iri(String),
    Blank { document_scope: String, label: String },
    Literal { lexical: String, datatype: String, language: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RdfTriple {
    pub subject: RdfTerm,
    pub predicate: String,
    pub object: RdfTerm,
}

// Native Apeiron placement coordinates, not content identities. The Table
// retains full Eq keys and therefore handles coordinate collisions. Tags
// distinguish resources, blanks, literals and absent language/graph.
impl Coord for RdfTerm {
    fn coord(&self) -> u64 {
        match self {
            Self::Iri(iri) => (0u8, iri).coord(),
            Self::Blank { document_scope, label } => (1u8, (document_scope, label)).coord(),
            Self::Literal { lexical, datatype, language } => {
                let lang = language.as_deref().map_or((0u8, ""), |v| (1u8, v));
                (2u8, (lexical, datatype, lang)).coord()
            }
        }
    }
    fn coord_keyed(&self, key: FoldKey) -> u64 {
        match self {
            Self::Iri(iri) => (0u8, iri).coord_keyed(key),
            Self::Blank { document_scope, label } => (1u8, (document_scope, label)).coord_keyed(key),
            Self::Literal { lexical, datatype, language } => {
                let lang = language.as_deref().map_or((0u8, ""), |v| (1u8, v));
                (2u8, (lexical, datatype, lang)).coord_keyed(key)
            }
        }
    }
}

impl Coord for RdfTriple {
    fn coord(&self) -> u64 {
        (&self.subject, &self.predicate, &self.object).coord()
    }
    fn coord_keyed(&self, key: FoldKey) -> u64 {
        (&self.subject, &self.predicate, &self.object).coord_keyed(key)
    }
}

type RawTerm = (String, u8);
type RawStatement = (RawTerm, Vec<(String, RawTerm)>);

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
const XSD_DECIMAL: &str = "http://www.w3.org/2001/XMLSchema#decimal";
const XSD_DOUBLE: &str = "http://www.w3.org/2001/XMLSchema#double";
const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
const RDF_LANG_STRING: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString";

fn absolute_iri(text: String) -> Result<String, SyntaxError> {
    let Some((scheme, _)) = text.split_once(':') else {
        return Err(SyntaxError::new("relative IRI unsupported in typed Turtle"));
    };
    if !scheme.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        || text.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\'))
    {
        return Err(SyntaxError::new("invalid or unresolved IRI in typed Turtle"));
    }
    Ok(text)
}

fn typed_term(raw: RawTerm, document_scope: &str) -> Result<RdfTerm, SyntaxError> {
    let (value, first) = raw;
    match first {
        b'"' => {
            // The existing tokenizer decodes the literal lexical form and appends
            // the unambiguous closing quote + datatype/lang suffix. rfind handles
            // decoded embedded quotes without confusing them with the final delimiter.
            let end = value.rfind('"').ok_or_else(|| SyntaxError::new("literal delimiter"))?;
            let lexical = value.get(1..end).ok_or_else(|| SyntaxError::new("literal delimiter"))?.to_owned();
            let tail = &value[end + 1..];
            let (datatype, language) = if let Some(lang) = tail.strip_prefix('@') {
                let mut parts = lang.split('-');
                let head = parts.next().unwrap_or("");
                if head.is_empty() || !head.bytes().all(|b| b.is_ascii_alphabetic())
                    || parts.any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric()))
                {
                    return Err(SyntaxError::new("invalid language tag"));
                }
                (RDF_LANG_STRING.to_owned(), Some(lang.to_ascii_lowercase()))
            } else if let Some(iri) = tail.strip_prefix("^^") {
                (absolute_iri(iri.to_owned())?, None)
            } else if tail.is_empty() {
                (XSD_STRING.to_owned(), None)
            } else {
                return Err(SyntaxError::new("invalid literal suffix"));
            };
            Ok(RdfTerm::Literal { lexical, datatype, language })
        }
        b'_' if value.starts_with("_:") => Ok(RdfTerm::Blank {
            document_scope: document_scope.to_owned(), label: value[2..].to_owned(),
        }),
        b'+' | b'-' | b'.' | b'0'..=b'9' => {
            let datatype = if value.contains(['e','E']) { XSD_DOUBLE }
                else if value.contains('.') { XSD_DECIMAL } else { XSD_INTEGER };
            Ok(RdfTerm::Literal { lexical: value, datatype: datatype.to_owned(), language: None })
        }
        b't' | b'f' if value == "true" || value == "false" => Ok(RdfTerm::Literal {
            lexical: value, datatype: XSD_BOOLEAN.to_owned(), language: None,
        }),
        _ => Ok(RdfTerm::Iri(absolute_iri(value)?)),
    }
}

struct TurtleParser<'a> {
    s: &'a [u8],
    pos: usize,
    /// `prefix → full_iri` — accumulated `@prefix` declarations.
    prefixes: Vec<(String, String)>,
    /// `@base <http://...>` declaration, if any.
    base: String,
}

impl<'a> TurtleParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            s: input.as_bytes(),
            pos: 0,
            prefixes: Vec::new(),
            base: String::new(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn ws(&mut self) {
        while let Some(b) = self.peek() {
            if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' {
                self.pos += 1;
            } else if b == b'#' {
                // comment to end of line
                while let Some(c) = self.peek() {
                    if c == b'\n' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    fn skip_one_ws(&mut self) {
        // skip exactly one whitespace character (Turtle allows single
        // whitespace between tokens but not always comments — handled in ws()).
        if let Some(b) = self.peek() {
            if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' {
                self.pos += 1;
            }
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), SyntaxError> {
        if self.peek() == Some(c) {
            self.pos += 1;
            Ok(())
        } else {
            Err(SyntaxError::new(format!(
                "expected `{}`, found `{}`",
                c as char,
                self.peek().map_or('?', |b| b as char)
            )))
        }
    }

    fn take(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn _at_dot(&mut self) -> bool {
        self.ws();
        self.peek() == Some(b'.')
    }

    /// Read a string literal `"..."` with `\"`, `\\`, `\n`, `\t`, `\r`, `\uXXXX`, `\UXXXXXXXX` escapes.
    fn read_string(&mut self) -> Result<String, SyntaxError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let b = self
                .bump()
                .ok_or_else(|| SyntaxError::new("unterminated string literal"))?;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self
                        .bump()
                        .ok_or_else(|| SyntaxError::new("dangling escape"))?;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        b'r' => out.push('\r'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'u' => out.push(self.read_hex(4)?),
                        b'U' => out.push(self.read_hex(8)?),
                        other => {
                            return Err(SyntaxError::new(format!(
                                "unknown escape `\\{}`",
                                other as char
                            )))
                        }
                    }
                }
                b'\n' | b'\r' => return Err(SyntaxError::new("newline inside short literal")),
                other if other.is_ascii() => out.push(other as char),
                other => {
                    // Input is &str. Decode only this scalar, not the remaining document.
                    let width = match other {
                        0xC2..=0xDF => 2,
                        0xE0..=0xEF => 3,
                        0xF0..=0xF4 => 4,
                        _ => return Err(SyntaxError::new("invalid UTF-8 lead byte")),
                    };
                    let start = self.pos - 1;
                    let end = start + width;
                    let scalar = self.s.get(start..end)
                        .and_then(|bytes| std::str::from_utf8(bytes).ok())
                        .ok_or_else(|| SyntaxError::new("invalid UTF-8 scalar"))?;
                    out.push_str(scalar);
                    self.pos = end;
                }
            }
        }
    }

    fn read_hex(&mut self, n: usize) -> Result<char, SyntaxError> {
        let mut val = 0u32;
        for _ in 0..n {
            let b = self
                .bump()
                .ok_or_else(|| SyntaxError::new("short hex escape"))?;
            val = val * 16
                + match b {
                    b'0'..=b'9' => (b - b'0') as u32,
                    b'a'..=b'f' => (b - b'a' + 10) as u32,
                    b'A'..=b'F' => (b - b'A' + 10) as u32,
                    _ => return Err(SyntaxError::new("non-hex char in \\uXXXX")),
                };
        }
        char::from_u32(val).ok_or_else(|| SyntaxError::new("invalid unicode escape"))
    }

    /// Read an IRI in `<...>` form. Returns the inner text (raw — caller
    /// applies URI-relative resolution against `@base` if needed).
    fn read_iri(&mut self) -> Result<String, SyntaxError> {
        self.expect(b'<')?;
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b == b'>' {
                let s = std::str::from_utf8(&self.s[start..self.pos])
                    .map_err(|_| SyntaxError::new("non-UTF8 in IRI"))?
                    .to_string();
                self.pos += 1;
                return Ok(s);
            }
            if b <= 0x20 || matches!(b, b'<' | b'"' | b'{' | b'}' | b'|' | b'^' | b'`') {
                return Err(SyntaxError::new("invalid character inside IRI"));
            }
            self.pos += 1;
        }
        Err(SyntaxError::new("unterminated IRI"))
    }

    /// Read a prefixed name (`prefix:local`) or the `a` shorthand. Returns
    /// the full IRI by expanding against the `prefixes` table.
    fn read_prefixed(&mut self, allow_a: bool) -> Result<String, SyntaxError> {
        let start = self.pos;
        // A prefixed name has the shape `prefix:localname`. We read up to
        // the FIRST non-name character (a name character is alphanumeric,
        // `_`, `-`, `.`, or the separating `:`). After this, the local
        // part is whatever followed the first `:`.
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' || b == b':' {
                self.pos += 1;
            } else {
                break;
            }
        }
        // A PN_LOCAL cannot end in a dot; leave statement terminators untouched.
        while self.pos > start && self.s[self.pos - 1] == b'.' {
            self.pos -= 1;
        }
        let raw = std::str::from_utf8(&self.s[start..self.pos])
            .map_err(|_| SyntaxError::new("non-UTF8 in prefixed name"))?
            .to_string();
        if allow_a && raw == "a" {
            return Ok("http://www.w3.org/1999/02/22-rdf-syntax-ns#type".to_string());
        }
        let (prefix, local) = match raw.split_once(':') {
            Some((p, l)) => (p, l),
            None => {
                return Err(SyntaxError::new(format!(
                    "bare token `{raw}` is not a valid prefixed name"
                )))
            }
        };
        for (p, iri) in &self.prefixes {
            if p == prefix {
                return Ok(format!("{iri}{local}"));
            }
        }
        Err(SyntaxError::new(format!(
            "unknown prefix `{prefix}` in `{raw}`"
        )))
    }

    /// Read a subject/object — IRI, blank node, prefixed name, or literal.
    fn read_term(&mut self) -> Result<(String, bool), SyntaxError> {
        self.ws();
        match self.peek() {
            Some(b'<') => Ok((self.read_iri()?, false)),
            Some(b'"') => {
                // string literal: `"..."` optionally followed by `^^<type>` or `@lang`
                let s = self.read_string()?;
                let mut full = format!("\"{s}\"");
                self.skip_one_ws();
                if self.take(b'^') {
                    self.skip_one_ws();
                    if self.take(b'^') {
                        self.ws();
                        let dtype = if self.peek() == Some(b'<') {
                            self.read_iri()?
                        } else {
                            self.read_prefixed(false)?
                        };
                        full.push_str("^^");
                        full.push_str(&dtype);
                    } else {
                        return Err(SyntaxError::new("expected `^^` for typed literal"));
                    }
                } else if self.peek() == Some(b'@') {
                    self.pos += 1;
                    let lang_start = self.pos;
                    while let Some(b) = self.peek() {
                        if b.is_ascii_alphanumeric() || b == b'-' {
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    let lang = std::str::from_utf8(&self.s[lang_start..self.pos])
                        .unwrap_or("")
                        .to_string();
                    full.push('@');
                    full.push_str(&lang);
                }
                Ok((full, true))
            }
            Some(b'_') => {
                // blank node label — `_:` followed by alphanumeric / `-` / `_`
                self.expect(b'_')?;
                self.expect(b':')?;
                let id_start = self.pos;
                while let Some(b) = self.peek() {
                    if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                while self.pos > id_start && self.s[self.pos - 1] == b'.' {
                    self.pos -= 1;
                }
                if self.pos == id_start {
                    return Err(SyntaxError::new("empty blank node label"));
                }
                let id = std::str::from_utf8(&self.s[id_start..self.pos])
                    .map_err(|_| SyntaxError::new("non-UTF8 in blank node label"))?
                    .to_string();
                Ok((format!("_:{id}"), false))
            }
            Some(b't') if self.s[self.pos..].starts_with(b"true")
                && self.s.get(self.pos + 4).is_none_or(|b| b.is_ascii_whitespace() || matches!(b, b'.' | b';' | b',' | b'#')) => {
                self.pos += 4;
                Ok(("true".into(), true))
            }
            Some(b'f') if self.s[self.pos..].starts_with(b"false")
                && self.s.get(self.pos + 5).is_none_or(|b| b.is_ascii_whitespace() || matches!(b, b'.' | b';' | b',' | b'#')) => {
                self.pos += 5;
                Ok(("false".into(), true))
            }
            Some(b) if b.is_ascii_alphabetic() || b == b'_' || b == b':' =>
                Ok((self.read_prefixed(false)?, false)),
            Some(b) if b.is_ascii_digit() || b == b'+' || b == b'-' || b == b'.' => {
                let start = self.pos;
                if matches!(self.peek(), Some(b'+' | b'-')) { self.pos += 1; }
                let int_start = self.pos;
                while self.peek().is_some_and(|c| c.is_ascii_digit()) { self.pos += 1; }
                let int_digits = self.pos - int_start;
                let mut frac_digits = 0;
                if self.peek() == Some(b'.') {
                    let dot = self.pos;
                    self.pos += 1;
                    let frac_start = self.pos;
                    while self.peek().is_some_and(|c| c.is_ascii_digit()) { self.pos += 1; }
                    frac_digits = self.pos - frac_start;
                    if frac_digits == 0 && !matches!(self.peek(), Some(b'e' | b'E')) {
                        self.pos = dot;
                    }
                }
                if int_digits + frac_digits == 0 {
                    return Err(SyntaxError::new("expected numeric literal"));
                }
                if matches!(self.peek(), Some(b'e' | b'E')) {
                    self.pos += 1;
                    if matches!(self.peek(), Some(b'+' | b'-')) { self.pos += 1; }
                    let exp_start = self.pos;
                    while self.peek().is_some_and(|c| c.is_ascii_digit()) { self.pos += 1; }
                    if self.pos == exp_start {
                        return Err(SyntaxError::new("missing exponent digits"));
                    }
                }
                let n = std::str::from_utf8(&self.s[start..self.pos])
                    .map_err(|_| SyntaxError::new("non-UTF8 numeric literal"))?.to_string();
                Ok((n, true))
            }
            Some(b) => Err(SyntaxError::new(format!(
                "unexpected `{}` in term",
                b as char
            ))),
            None => Err(SyntaxError::new("expected term, found EOF")),
        }
    }

    /// Read one triple-statement: subject, then zero or more (predicate, object-list),
    /// terminated by `.`. Multi-predicates via `;`, multi-objects via `,`.
    fn parse_statement(
        &mut self,
        out: &mut Vec<RawStatement>,
    ) -> Result<(), SyntaxError> {
        self.ws();
        let subject_first = self.peek().ok_or_else(|| SyntaxError::new("missing subject"))?;
        let (subject, is_lit) = self.read_term()?;
        if is_lit {
            return Err(SyntaxError::new("literal cannot be a subject"));
        }
        let mut triples: Vec<(String, RawTerm)> = Vec::new();
        loop {
            self.ws();
            // Trailing semicolon(s) are valid only after a predicate/object.
            if !triples.is_empty() && self.take(b'.') {
                break;
            }
            if !triples.is_empty() && self.take(b';') {
                continue;
            }
            let predicate = match self.peek() {
                Some(b'<') => self.read_iri()?,
                Some(b) if b.is_ascii_alphabetic() || b == b'_' || b == b':' =>
                    self.read_prefixed(true)?,
                _ => return Err(SyntaxError::new("expected IRI predicate")),
            };
            loop {
                self.ws();
                let first = self.peek().ok_or_else(|| SyntaxError::new("missing object"))?;
                let (obj, _) = self.read_term()?;
                triples.push((predicate.clone(), (obj, first)));
                self.ws();
                if self.take(b',') {
                    continue;
                }
                break;
            }
            self.ws();
            if self.take(b';') {
                continue;
            }
            if self.take(b'.') {
                break;
            }
            return Err(SyntaxError::new("expected semicolon or statement terminator"));
        }
        out.push(((subject, subject_first), triples));
        Ok(())
    }

    fn parse_directive(&mut self) -> Result<(), SyntaxError> {
        self.ws();
        if self.take(b'@') {
            let start = self.pos;
            while let Some(b) = self.peek() {
                if b.is_ascii_alphabetic() || b == b'-' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            let kw = std::str::from_utf8(&self.s[start..self.pos])
                .unwrap_or("")
                .to_string();
            self.ws();
            match kw.as_str() {
                "prefix" => {
                    // `@prefix label: <iri> .`
                    let label_start = self.pos;
                    while let Some(b) = self.peek() {
                        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    let label = std::str::from_utf8(&self.s[label_start..self.pos])
                        .unwrap_or("")
                        .to_string();
                    self.ws();
                    self.expect(b':')?;
                    self.ws();
                    let iri = self.read_iri()?;
                    self.ws();
                    self.expect(b'.')?;
                    self.prefixes.retain(|(p, _)| p != &label);
                    self.prefixes.push((label, iri));
                    Ok(())
                }
                "base" => {
                    self.base = self.read_iri()?;
                    self.ws();
                    self.expect(b'.')?;
                    Ok(())
                }
                _ => Err(SyntaxError::new(format!("unknown directive `@{kw}`"))),
            }
        } else {
            Err(SyntaxError::new("expected directive or statement"))
        }
    }

    /// Parse the whole document into `Bu { subject → Bu { predicate → Fourth(objects) } }`.
    fn parse_flat(mut self) -> Result<Vec<RawStatement>, SyntaxError> {
        let mut flat: Vec<RawStatement> = Vec::new();
        loop {
            self.ws();
            if self.peek().is_none() {
                break;
            }
            if self.peek() == Some(b'@') {
                self.parse_directive()?;
                continue;
            }
            self.parse_statement(&mut flat)?;
        }
        Ok(flat)
    }

    fn parse_document(self) -> Result<SyntaxTerm, SyntaxError> {
        let flat = self.parse_flat()?;
        // merge by subject → by predicate
        let mut subjects: Vec<(String, Vec<(String, Vec<String>)>)> = Vec::new();
        for ((subj, _), triples) in flat {
            // find or insert subject
            let subj_idx = if let Some(i) = subjects.iter().position(|(s, _)| s == &subj) {
                i
            } else {
                subjects.push((subj.clone(), Vec::new()));
                subjects.len() - 1
            };
            let preds = &mut subjects[subj_idx].1;
            for (pred, (obj, _)) in triples {
                let pred_idx = if let Some(i) = preds.iter().position(|(p, _)| p == &pred) {
                    i
                } else {
                    preds.push((pred.clone(), Vec::new()));
                    preds.len() - 1
                };
                preds[pred_idx].1.push(obj);
            }
        }
        let mut out = Vec::new();
        for (subj, preds) in subjects {
            let pred_fields: Vec<(String, SyntaxTerm)> = preds
                .into_iter()
                .map(|(p, objs)| {
                    let items: Vec<SyntaxTerm> = objs
                        .into_iter()
                        .map(|o| SyntaxTerm::B(Atom::Str(o)))
                        .collect();
                    (p, SyntaxTerm::Fourth(items))
                })
                .collect();
            out.push((subj, SyntaxTerm::Bu(pred_fields)));
        }
        Ok(SyntaxTerm::Bu(out))
    }
}

/// Parse Turtle (RDF 1.1 Turtle) into the same `SyntaxTerm` tree. The lifted shape:
/// `Bu { subject_iri → Bu { predicate_iri → Fourth([object_term, ...]) } }`
pub fn parse_turtle(input: &str) -> Result<SyntaxTerm, SyntaxError> {
    let p = TurtleParser::new(input);
    p.parse_document()
}

/// Parse the supported Turtle subset to typed triples without the legacy string
/// flattening. Callers supply an already-authorized, immutable document scope;
/// scope is not derived from blank node labels and cannot confer authorization.
/// Relative IRIs and unsupported grammar are refused, not guessed. The vector
/// preserves source assertions (including duplicates); graph storage deduplicates
/// facts separately from their evidence. Not a complete Turtle conformance claim.
pub fn parse_turtle_typed(input: &str, document_scope: &str) -> Result<Vec<RdfTriple>, SyntaxError> {
    if document_scope.is_empty() {
        return Err(SyntaxError::new("document scope must not be empty"));
    }
    let mut triples = Vec::new();
    for (subject, predicates) in TurtleParser::new(input).parse_flat()? {
        let subject = typed_term(subject, document_scope)?;
        if matches!(subject, RdfTerm::Literal { .. }) {
            return Err(SyntaxError::new("literal cannot be subject"));
        }
        for (predicate, object) in predicates {
            triples.push(RdfTriple {
                subject: subject.clone(),
                predicate: absolute_iri(predicate)?,
                object: typed_term(object, document_scope)?,
            });
        }
    }
    Ok(triples)
}

/// RDF dataset statement. None denotes the default graph; graph labels are
/// themselves RDF resources, scoped blank nodes or absolute IRIs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RdfQuad {
    pub triple: RdfTriple,
    pub graph: Option<RdfTerm>,
}

impl Coord for RdfQuad {
    fn coord(&self) -> u64 {
        match &self.graph {
            None => (0u8, &self.triple).coord(),
            Some(graph) => (1u8, (&self.triple, graph)).coord(),
        }
    }
    fn coord_keyed(&self, key: FoldKey) -> u64 {
        match &self.graph {
            None => (0u8, &self.triple).coord_keyed(key),
            Some(graph) => (1u8, (&self.triple, graph)).coord_keyed(key),
        }
    }
}

/// Parse a bounded N-Quads subset in the same typed term representation. No
/// prefixes, bare numerics, remote resolution, or implicit graph selection.
/// Blank-node scope comes from the authenticated document ingest caller.
pub fn parse_nquads_typed(input: &str, document_scope: &str) -> Result<Vec<RdfQuad>, SyntaxError> {
    const MAX_BYTES: usize = 4_000_000;
    const MAX_QUADS: usize = 65_536;
    if document_scope.is_empty() || input.len() > MAX_BYTES {
        return Err(SyntaxError::new("invalid document scope or N-Quads size limit"));
    }
    let mut quads = Vec::new();
    for line in input.lines() {
        let mut p = TurtleParser::new(line);
        p.ws();
        if p.peek().is_none() { continue; }
        fn term(p: &mut TurtleParser<'_>, scope: &str, literal: bool) -> Result<RdfTerm, SyntaxError> {
            p.ws();
            let first = p.peek().ok_or_else(|| SyntaxError::new("missing N-Quads term"))?;
            if !matches!(first, b'<' | b'_') && !(literal && first == b'"') {
                return Err(SyntaxError::new("N-Quads requires explicit IRI, blank node or quoted literal"));
            }
            let (value, _) = p.read_term()?;
            typed_term((value, first), scope)
        }
        fn separator(p: &mut TurtleParser<'_>) -> Result<(), SyntaxError> {
            // The legacy quote reader may already consume a single whitespace.
            let previous_space = p.pos.checked_sub(1)
                .and_then(|i| p.s.get(i)).is_some_and(u8::is_ascii_whitespace);
            if !previous_space && !p.peek().is_some_and(|b| b.is_ascii_whitespace()) {
                return Err(SyntaxError::new("N-Quads terms require whitespace"));
            }
            p.ws();
            Ok(())
        }
        let subject = term(&mut p, document_scope, false)?;
        separator(&mut p)?;
        if p.peek() != Some(b'<') { return Err(SyntaxError::new("N-Quads predicate must be IRI")); }
        let predicate = absolute_iri(p.read_iri()?)?;
        separator(&mut p)?;
        let object = term(&mut p, document_scope, true)?;
        let before_ws = p.pos;
        p.ws();
        let graph = if p.peek() == Some(b'.') {
            None
        } else {
            p.pos = before_ws;
            separator(&mut p)?;
            Some(term(&mut p, document_scope, false)?)
        };
        p.ws();
        p.expect(b'.')?;
        p.ws();
        if p.peek().is_some() { return Err(SyntaxError::new("trailing N-Quads input")); }
        if quads.len() == MAX_QUADS { return Err(SyntaxError::new("N-Quads statement limit")); }
        quads.push(RdfQuad { triple: RdfTriple { subject, predicate, object }, graph });
    }
    Ok(quads)
}

// ═══════════════════════════════════════════════════════════════════════════
// RDF/XML — the other wire format SEPA / SAREF / OEO ontologies ship in.
// ═══════════════════════════════════════════════════════════════════════════
//
// Scoped to the `rdf:RDF` wrapper of `rdf:Description` blocks: the shape
// practically every published OWL/RDF ontology uses. Each `rdf:Description`
// with an `rdf:about="..."` becomes one subject; each child element becomes
/// a predicate; `rdf:resource` attributes name object IRIs; child text becomes
/// a literal; `rdf:parseType="Resource"` lets a child element carry nested
/// predicate/object triples (the `rdf:nodeID` blank-node reference).

struct RdfXmlParser<'a> {
    s: &'a [u8],
    pos: usize,
    /// Open `rdf:parseType="Resource"` bodies; bounded by [`MAX_NESTING_DEPTH`].
    depth: usize,
}

impl<'a> RdfXmlParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            s: input.as_bytes(),
            pos: 0,
            depth: 0,
        }
    }

    /// Skip whitespace.
    fn ws(&mut self) {
        while let Some(b) = self.s.get(self.pos).copied() {
            if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn take(&mut self, c: u8) -> bool {
        self.ws();
        if self.s.get(self.pos) == Some(&c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_str(&mut self, s: &str) -> Result<(), SyntaxError> {
        self.ws();
        let bytes = s.as_bytes();
        if self.s.len() >= self.pos + bytes.len()
            && &self.s[self.pos..self.pos + bytes.len()] == bytes
        {
            self.pos += bytes.len();
            Ok(())
        } else {
            Err(SyntaxError::new(format!("expected `{s}`")))
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.pos).copied()
    }

    /// Read a tag name (letters, digits, `:`, `-`, `_`, `.`).
    fn read_name(&mut self) -> Result<String, SyntaxError> {
        self.ws();
        let start = self.pos;
        while let Some(b) = self.s.get(self.pos).copied() {
            if b.is_ascii_alphanumeric() || b == b':' || b == b'-' || b == b'_' || b == b'.' {
                self.pos += 1;
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.s[start..self.pos])
            .map(String::from)
            .map_err(|_| SyntaxError::new("non-UTF8 tag"))
    }

    /// Read a quoted XML attribute value (`"..."` or `'...'`).
    fn read_attr_value(&mut self) -> Result<String, SyntaxError> {
        self.ws();
        let quote = self
            .s
            .get(self.pos)
            .copied()
            .ok_or_else(|| SyntaxError::new("expected attribute value"))?;
        if quote != b'"' && quote != b'\'' {
            return Err(SyntaxError::new("attribute value must be quoted"));
        }
        self.pos += 1;
        let start = self.pos;
        while let Some(b) = self.s.get(self.pos).copied() {
            if b == quote {
                let v = std::str::from_utf8(&self.s[start..self.pos])
                    .unwrap_or("")
                    .to_string();
                self.pos += 1;
                return Ok(v);
            }
            self.pos += 1;
        }
        Err(SyntaxError::new("unterminated attribute value"))
    }

    /// Read `<name attr="..." attr2="...">` or `<name ... />`. Returns the
    /// tag name, its attributes, and a flag indicating whether the tag was
    /// self-closing. The self-closing flag lets callers distinguish
    /// `<foo/>` (one predicate, no body) from `<foo>...</foo>` (predicate
    /// with a body) without re-scanning the buffer.
    fn read_open_tag(&mut self) -> Result<(String, Vec<(String, String)>, bool), SyntaxError> {
        self.expect_str("<")?;
        let name = self.read_name()?;
        let mut attrs = Vec::new();
        let mut self_closing = false;
        loop {
            self.ws();
            match self.peek() {
                Some(b'/') => {
                    self.pos += 1;
                    self.expect_str(">")?;
                    self_closing = true;
                    return Ok((name, attrs, self_closing));
                }
                Some(b'>') => {
                    self.pos += 1;
                    return Ok((name, attrs, self_closing));
                }
                Some(_) => {
                    let attr_name = self.read_name()?;
                    self.ws();
                    if !self.take(b'=') {
                        let ctx: String = self.s
                            [self.pos..self.pos.saturating_add(20).min(self.s.len())]
                            .iter()
                            .map(|&b| {
                                if b.is_ascii_graphic() || b == b' ' {
                                    b as char
                                } else {
                                    '.'
                                }
                            })
                            .collect();
                        return Err(SyntaxError::new(format!(
                            "expected `=` after attribute `{attr_name}` at context `{ctx}`"
                        )));
                    }
                    let val = self.read_attr_value()?;
                    attrs.push((attr_name, val));
                }
                None => return Err(SyntaxError::new("unterminated tag")),
            }
        }
    }

    /// Skip until `</tag>` is found for the given tag name. Currently unused
    /// (kept for the `rdf:parseType="Resource"` nested-blank-node case which
    /// our recursive `read_description` handles directly) — rename without
    /// the underscore if a future path needs it.
    fn _skip_to_close(&mut self, tag: &str) -> Result<(), SyntaxError> {
        loop {
            if self.peek().is_none() {
                return Err(SyntaxError::new(format!("no `</{tag}>` found")));
            }
            if self.take(b'<') {
                if self.take(b'/') {
                    let got = self.read_name()?;
                    self.ws();
                    self.expect_str(">")?;
                    if got == tag {
                        return Ok(());
                    }
                    return Err(SyntaxError::new(format!(
                        "expected `</{tag}>`, found `</{got}>`"
                    )));
                }
                // skip nested opening tag — recurse one level
                let inner = self.read_name()?;
                self.ws();
                self.expect_str(">")?;
                self._skip_to_close(&inner)?;
            } else {
                self.pos += 1;
            }
        }
    }

    /// Read element body — either text content (literal) or nested
    /// `<predicate> ... </predicate>` triples. Kept for future use with
    /// blank-node nesting variants — the main `read_description` reads text
    /// bodies inline so this path isn't currently invoked.
    fn _read_body(
        &mut self,
        subject: &str,
        out: &mut Vec<(String, Vec<(String, String)>)>,
    ) -> Result<(), SyntaxError> {
        // skip whitespace
        self.ws();
        if self.take(b'<') {
            // could be nested triples or end tag
            if self.take(b'/') {
                // closing tag of the caller; rewind so the caller sees it
                self.pos -= 2;
                return Ok(());
            }
            // nested element — treat as predicate → subject/predicate-pair
            self.pos -= 1;
            self.read_description(subject, true, out)
        } else {
            // text body — literal value of the just-consumed predicate
            // (the caller reads the predicate first; we signal via a sentinel)
            Err(SyntaxError::new("read_description handles the body inline"))
        }
    }

    /// Read an `<rdf:Description>` block (or any element when `inline` is true).
    /// - When `inline == false`: reads `<rdf:Description rdf:about="..."> ... </rdf:Description>`.
    ///   The subject is taken from `rdf:about` (resource) or `rdf:nodeID` (blank).
    /// - When `inline == true`: reads a nested element where the tag name IS the
    ///   predicate, the subject is the parent's subject, the body either carries
    ///   `rdf:resource` / `rdf:nodeID` (object = resource/blank) or text (object = literal).
    fn read_description(
        &mut self,
        parent_subject: &str,
        inline: bool,
        out: &mut Vec<(String, Vec<(String, String)>)>,
    ) -> Result<(), SyntaxError> {
        if self.depth >= MAX_NESTING_DEPTH {
            return Err(depth_error());
        }
        self.depth += 1;
        let result = self.read_description_at(parent_subject, inline, out);
        self.depth -= 1;
        result
    }

    fn read_description_at(
        &mut self,
        parent_subject: &str,
        inline: bool,
        out: &mut Vec<(String, Vec<(String, String)>)>,
    ) -> Result<(), SyntaxError> {
        let (tag, attrs, _self_closing) = self.read_open_tag()?;
        // determine the subject for this description
        let subject = if inline {
            parent_subject.to_string()
        } else {
            // extract rdf:about or rdf:nodeID from attrs
            let mut subj = String::new();
            for (k, v) in &attrs {
                if k == "rdf:about" {
                    subj = v.clone();
                } else if k == "rdf:nodeID" {
                    subj = format!("_:{v}");
                }
            }
            subj
        };
        // collect triples for this description
        let mut triples: Vec<(String, String)> = Vec::new();
        // OWL/RDFS shorthand: an outer tag of `owl:Class` / `rdfs:Class` /
        // `owl:ObjectProperty` / etc. is implicit `rdf:type` for the subject —
        // `<owl:Class rdf:about="ex:Foo">` is exactly `ex:Foo a owl:Class` in Turtle.
        // Emit the implicit type triple so downstream walkers see the same shape
        // they would from a Turtle source.
        let tag_local = tag.rsplit(':').next().unwrap_or(&tag);
        let implicit_type = match tag_local {
            "Class"
                if tag.starts_with("http://www.w3.org/2002/07/owl#")
                    || tag == "owl:Class"
                    || tag.ends_with(":Class") && tag.contains("owl") =>
            {
                Some("http://www.w3.org/2002/07/owl#Class")
            }
            "Class"
                if tag.starts_with("http://www.w3.org/2000/01/rdf-schema#")
                    || tag == "rdfs:Class"
                    || tag.ends_with(":Class") && tag.contains("rdfs") =>
            {
                Some("http://www.w3.org/2000/01/rdf-schema#Class")
            }
            "ObjectProperty" => Some("http://www.w3.org/2002/07/owl#ObjectProperty"),
            "DatatypeProperty" => Some("http://www.w3.org/2002/07/owl#DatatypeProperty"),
            "AnnotationProperty" => Some("http://www.w3.org/2002/07/owl#AnnotationProperty"),
            "NamedIndividual" => Some("http://www.w3.org/2002/07/owl#NamedIndividual"),
            "Ontology" if tag.starts_with("owl") || tag == "owl:Ontology" => {
                Some("http://www.w3.org/2002/07/owl#Ontology")
            }
            _ => None,
        };
        if let Some(itype) = implicit_type {
            if !subject.is_empty() {
                triples.push((
                    "http://www.w3.org/1999/02/22-rdf-syntax-ns#type".to_string(),
                    itype.to_string(),
                ));
            }
        }
        loop {
            self.ws();
            // check for end tag
            if self.peek() == Some(b'<') {
                // peek further
                let save = self.pos;
                self.pos += 1;
                if self.take(b'/') {
                    let got = self.read_name()?;
                    self.ws();
                    self.expect_str(">")?;
                    if got == tag {
                        // done; flush triples
                        if !triples.is_empty() {
                            out.push((subject.clone(), triples));
                        } else if !inline && !subject.is_empty() {
                            // empty description — still record the subject with no triples
                            out.push((subject.clone(), Vec::new()));
                        }
                        return Ok(());
                    }
                    return Err(SyntaxError::new(format!(
                        "expected `</{tag}>`, got `</{got}>`"
                    )));
                }
                self.pos = save;
            }
            // parse a child predicate element
            let (pred, pred_attrs, pred_self_closing) = self.read_open_tag()?;
            let mut obj = String::new();
            let mut is_resource = false;
            let mut parse_type_resource = false;
            for (k, v) in &pred_attrs {
                match k.as_str() {
                    "rdf:resource" => {
                        obj = v.clone();
                        is_resource = true;
                    }
                    "rdf:nodeID" => {
                        obj = format!("_:{v}");
                        is_resource = true;
                    }
                    "rdf:parseType" if v == "Resource" => {
                        parse_type_resource = true;
                    }
                    _ => {}
                }
            }
            if parse_type_resource {
                // body is another description — same subject, predicate inherited
                self.read_description(&subject, true, out)?;
                triples.push((pred.clone(), format!("__nested__{}", triples.len())));
            } else if pred_self_closing {
                // The `<pred .../>` form — `read_open_tag` already consumed the `/>`,
                // so pos is past the close. Just push the (predicate, object) pair.
                if !obj.is_empty() || is_resource {
                    triples.push((pred.clone(), obj));
                }
            } else {
                // body: text → literal (read until `</pred>`)
                let text_start = self.pos;
                while let Some(b) = self.s.get(self.pos).copied() {
                    if b == b'<' {
                        break;
                    }
                    self.pos += 1;
                }
                obj = String::from_utf8_lossy(&self.s[text_start..self.pos])
                    .trim()
                    .to_string();
                self.expect_str("</")?;
                let got = self.read_name()?;
                self.ws();
                self.expect_str(">")?;
                if got != pred {
                    return Err(SyntaxError::new(format!(
                        "expected `</{pred}>`, got `</{got}>`"
                    )));
                }
                if !obj.is_empty() || is_resource {
                    triples.push((pred.clone(), obj));
                }
            }
        }
    }
}

/// Parse RDF/XML (`<rdf:RDF>...<rdf:Description>...</rdf:Description>...</rdf:RDF>`) into the
/// same `SyntaxTerm` shape as Turtle.
pub fn parse_rdfxml(input: &str) -> Result<SyntaxTerm, SyntaxError> {
    let mut p = RdfXmlParser::new(input);
    let mut flat: Vec<(String, Vec<(String, String)>)> = Vec::new();
    p.ws();
    // Skip the `<?xml ...?>` prolog and any XML comments / DOCTYPE declarations.
    // We just scan for the literal `<rdf:RDF` (with optional `:` prefix variant).
    loop {
        p.ws();
        if p.peek() != Some(b'<') {
            return Err(SyntaxError::new("no `<rdf:RDF>` in input"));
        }
        // peek ahead — skip XML prolog `<?...?>`, comments `<!--...-->`, and DOCTYPE
        let save = p.pos;
        p.pos += 1;
        if p.peek() == Some(b'?') || p.peek() == Some(b'!') {
            // skip until `?>` or `>` (for DOCTYPE/prolog)
            while let Some(b) = p.peek() {
                p.pos += 1;
                if b == b'>' {
                    break;
                }
            }
            continue;
        }
        // back up — the next char is the tag's first letter
        p.pos = save;
        break;
    }
    let (outer_tag, _attrs, _outer_self_closing) = p.read_open_tag()?;
    if outer_tag != "rdf:RDF" && outer_tag != "rdf" {
        return Err(SyntaxError::new(format!(
            "expected `<rdf:RDF>`, got `<{outer_tag}>`"
        )));
    }
    loop {
        p.ws();
        match p.peek() {
            None => return Err(SyntaxError::new("unterminated <rdf:RDF>")),
            Some(b'<') => {
                let save = p.pos;
                p.pos += 1;
                if p.take(b'/') {
                    let got = p.read_name()?;
                    p.ws();
                    p.expect_str(">")?;
                    if got != outer_tag {
                        return Err(SyntaxError::new(format!(
                            "expected `</{outer_tag}>`, got `</{got}>`"
                        )));
                    }
                    break;
                }
                p.pos = save;
                p.read_description("", false, &mut flat)?;
            }
            Some(_) => p.pos += 1,
        }
    }
    // merge by subject → by predicate, same as Turtle
    let mut subjects: Vec<(String, Vec<(String, Vec<String>)>)> = Vec::new();
    for (subj, triples) in flat {
        let subj_idx = if let Some(i) = subjects.iter().position(|(s, _)| s == &subj) {
            i
        } else {
            subjects.push((subj.clone(), Vec::new()));
            subjects.len() - 1
        };
        let preds = &mut subjects[subj_idx].1;
        for (pred, obj) in triples {
            let pred_idx = if let Some(i) = preds.iter().position(|(p, _)| p == &pred) {
                i
            } else {
                preds.push((pred.clone(), Vec::new()));
                preds.len() - 1
            };
            preds[pred_idx].1.push(obj);
        }
    }
    let mut out = Vec::new();
    for (subj, preds) in subjects {
        let pred_fields: Vec<(String, SyntaxTerm)> = preds
            .into_iter()
            .map(|(p, objs)| {
                let items: Vec<SyntaxTerm> = objs
                    .into_iter()
                    .map(|o| SyntaxTerm::B(Atom::Str(o)))
                    .collect();
                (p, SyntaxTerm::Fourth(items))
            })
            .collect();
        out.push((subj, SyntaxTerm::Bu(pred_fields)));
    }
    Ok(SyntaxTerm::Bu(out))
}

/// Render a `SyntaxTerm` back to Turtle. Sufficient for round-trip tests —
/// production rendering isn't required by the ontology ingestion path.
pub fn render_turtle(term: &SyntaxTerm) -> String {
    let mut out = String::new();
    out.push_str("@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .\n");
    if let SyntaxTerm::Bu(subjects) = term {
        for (subj, preds) in subjects {
            let SyntaxTerm::Bu(preds) = preds else {
                continue;
            };
            out.push_str(&format!("<{}>\n", turtle_escape_iri(subj)));
            let mut first = true;
            for (pred, objs) in preds {
                if first {
                    out.push_str("    ");
                    first = false;
                } else {
                    out.push_str(" ;\n    ");
                }
                out.push_str(&format!("<{}>", turtle_escape_iri(pred)));
                if let SyntaxTerm::Fourth(items) = objs {
                    let mut first_object = true;
                    for obj in items {
                        if let SyntaxTerm::B(Atom::Str(s)) = obj {
                            if !first_object {
                                out.push_str(" ,");
                            }
                            first_object = false;
                            out.push_str(&format!(" {}", turtle_format_object(s)));
                        }
                    }
                }
            }
            out.push_str(" .\n");
        }
    }
    out
}

/// Render a `SyntaxTerm` back to RDF/XML. Round-trip test scaffold.
pub fn render_rdfxml(term: &SyntaxTerm) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rdf:RDF\n");
    out.push_str("    xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
    if let SyntaxTerm::Bu(subjects) = term {
        for (subj, preds) in subjects {
            out.push_str(&format!(
                "  <rdf:Description rdf:about=\"{}\">\n",
                escape_xml_attr(subj)
            ));
            if let SyntaxTerm::Bu(preds) = preds {
                for (pred, objs) in preds {
                    let tag = pred.rsplit(['/', '#']).next().unwrap_or(pred);
                    if let SyntaxTerm::Fourth(items) = objs {
                        for obj in items {
                            if let SyntaxTerm::B(Atom::Str(s)) = obj {
                                if s.starts_with("_:")
                                    || s.starts_with("http")
                                    || s.starts_with("urn")
                                {
                                    out.push_str(&format!(
                                        "    <{} rdf:resource=\"{}\" />\n",
                                        tag,
                                        escape_xml_attr(s)
                                    ));
                                } else {
                                    out.push_str(&format!(
                                        "    <{}>{}</{}>\n",
                                        tag,
                                        escape_xml_text(s),
                                        tag
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            out.push_str("  </rdf:Description>\n");
        }
    }
    out.push_str("</rdf:RDF>\n");
    out
}

fn turtle_escape_iri(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('>', "\\>")
        .replace('<', "\\<")
}

fn turtle_format_object(s: &str) -> String {
    if s.starts_with("_:") || s.starts_with("http") || s.starts_with("urn") || s.contains(':') {
        format!("<{}>", turtle_escape_iri(s))
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn escape_xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn escape_xml_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(feature="rdf-xml")]
#[path="rdf_xml_typed.rs"]
mod rdf_xml_typed;
#[cfg(feature="rdf-xml")]
pub use rdf_xml_typed::parse_rdfxml_typed;
