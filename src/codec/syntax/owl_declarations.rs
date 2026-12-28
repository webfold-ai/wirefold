//! A database-independent view over explicit, typed RDF declarations.
//! No entailment, authorization or persistence. Preserve the RDF graph; this
//! projection is not a replacement for it or a complete OWL schema lift.
use super::rdf::{RdfTerm, RdfTriple};
use std::collections::BTreeSet;

/// Explicitly asserted declaration/characteristic recognized by the projection.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum OwlDeclarationKind {
    Class,
    ObjectProperty,
    DatatypeProperty,
    AnnotationProperty,
    NamedIndividual,
    Ontology,
    RdfProperty,
    RdfsDatatype,
    FunctionalProperty,
    InverseFunctionalProperty,
    TransitiveProperty,
    SymmetricProperty,
}

/// Explicit named declarations, with exact IRI object identity and set semantics.
/// Borrowed subject names are not copied. Blank nodes, literal object strings,
/// other namespaces and undeclared classes are not promoted into declarations.
pub fn owl_declarations(triples: &[RdfTriple]) -> BTreeSet<(&str, OwlDeclarationKind)> {
    use OwlDeclarationKind::*;
    triples
        .iter()
        .filter_map(|t| {
            if t.predicate != "http://www.w3.org/1999/02/22-rdf-syntax-ns#type" {
                return None;
            }
            let (RdfTerm::Iri(s), RdfTerm::Iri(o)) = (&t.subject, &t.object) else {
                return None;
            };
            let kind = match o.as_str() {
                "http://www.w3.org/2002/07/owl#Class"
                | "http://www.w3.org/2000/01/rdf-schema#Class" => Class,
                "http://www.w3.org/2002/07/owl#ObjectProperty" => ObjectProperty,
                "http://www.w3.org/2002/07/owl#DatatypeProperty" => DatatypeProperty,
                "http://www.w3.org/2002/07/owl#AnnotationProperty" => AnnotationProperty,
                "http://www.w3.org/2002/07/owl#NamedIndividual" => NamedIndividual,
                "http://www.w3.org/2002/07/owl#Ontology" => Ontology,
                "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property" => RdfProperty,
                "http://www.w3.org/2000/01/rdf-schema#Datatype" => RdfsDatatype,
                "http://www.w3.org/2002/07/owl#FunctionalProperty" => FunctionalProperty,
                "http://www.w3.org/2002/07/owl#InverseFunctionalProperty" => {
                    InverseFunctionalProperty
                }
                "http://www.w3.org/2002/07/owl#TransitiveProperty" => TransitiveProperty,
                "http://www.w3.org/2002/07/owl#SymmetricProperty" => SymmetricProperty,
                _ => return None,
            };
            Some((s.as_str(), kind))
        })
        .collect()
}
