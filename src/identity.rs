//! Stable cross-surface subject identity key syntax.
//!
//! This is a lexical format, not a URL, filesystem path, ontology authority or
//! tenant authorization mechanism. Pass trusted scope/kind and encode a raw
//! source key exactly once. Existing wire IDs (including literal percent escapes
//! passed by existing callers) are intentionally left unchanged.
//! Initially extracted from iotaDB's Apache-2.0 ontology module.

/// Build the stable subject identity shared by ontology, planning, runtime,
/// simulation, and billing projections.
///
/// This is deliberately a string contract over the existing `Entity` shape,
/// not a second identity type. Each component is one path segment so the
/// resulting value is unambiguous and safe to use as a IotaDB/ontology key.
/// Source-specific ids remain aliases and must not replace this value.
#[must_use]
pub fn canonical_subject_id(scope: &str, kind: &str, key: &str) -> Option<String> {
    let parts = [scope, kind, key];
    if parts.iter().any(|part| {
        let trimmed = part.trim();
        trimmed.is_empty()
            || trimmed != *part
            || trimmed.contains('/')
            || trimmed.contains('\n')
            || trimmed.contains('\r')
            || part.chars().any(char::is_control)
    }) {
        return None;
    }
    Some(parts.join("/"))
}

/// Encode a source key into one deterministic identity segment.
///
/// Paths and symbols legitimately contain `/` and `%`; callers must normalize those values
/// before passing them to [`canonical_subject_id`]. Percent-encoding every non-safe byte keeps
/// the operation reversible without permitting a source value to create a second identity path.
#[must_use]
pub fn canonical_key(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.trim() != raw || raw.chars().any(char::is_control) {
        return None;
    }
    let mut encoded = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b':') {
            encoded.push(byte as char);
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    Some(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_existing_cross_surface_identity_bytes() {
        assert_eq!(canonical_subject_id("tascloud:acme", "deployment", "app-1"),
            Some("tascloud:acme/deployment/app-1".into()));
        assert_eq!(canonical_key("src/lib%2F.rs"), Some("src%2Flib%252F.rs".into()));
        assert_eq!(canonical_key("src/über.rs"), Some("src%2F%C3%BCber.rs".into()));
        assert_eq!(canonical_subject_id("s", "k", "%2f"), Some("s/k/%2f".into()));
        assert_eq!(canonical_key(".."), Some("..".into()));
        assert_ne!(canonical_key("é"), canonical_key("e\u{301}"));
    }

    #[test]
    fn rejects_controls_and_ambiguous_components() {
        for raw in ["", " x", "x ", "\u{00a0}x", "x\u{00a0}", "x\n", "\0x",
            "x\t", "x\r", "x\u{7f}", "x\u{85}", "x\u{9f}"] {
            assert_eq!(canonical_key(raw), None, "{raw:?}");
            assert_eq!(canonical_subject_id(raw, "k", "x"), None, "{raw:?}");
            assert_eq!(canonical_subject_id("s", raw, "x"), None, "{raw:?}");
            assert_eq!(canonical_subject_id("s", "k", raw), None, "{raw:?}");
        }
        assert!(canonical_subject_id("s/k", "kind", "key").is_none());
        assert!(canonical_subject_id("scope", "k/ind", "key").is_none());
        assert!(canonical_subject_id("scope", "kind", "k/ey").is_none());
    }

    #[test]
    fn no_collision_between_raw_path_and_literal_escape() {
        let keys=["a/b","a%2Fb","a%2fb","a%252Fb","a b","a%20b","a+b",
            "a?b","a#b","a\\b","a%5Cb","%00","%","0","é","e\u{301}"];
        let mut seen=std::collections::BTreeSet::new();
        for raw in keys {
            let key=canonical_key(raw).expect("valid raw fixture");
            assert!(!key.contains('/'));
            assert!(key.is_ascii());
            assert!(seen.insert(key.clone()), "{raw}");
            let id=canonical_subject_id("scope", "kind", &key).expect("encoded segment");
            assert_eq!(id.split('/').count(), 3);
        }
    }

    #[test]
    fn distinct_printable_ascii_keys_and_sequences_remain_distinct() {
        let mut seen=std::collections::BTreeSet::new();
        for x in b'!'..=b'~' {
            let raw=char::from(x).to_string();
            let key=canonical_key(&raw).expect("printable scalar");
            assert!(seen.insert(key));
            for y in b'!'..=b'~' {
                let raw=format!("{}{}",char::from(x),char::from(y));
                let key=canonical_key(&raw).expect("printable pair");
                assert!(seen.insert(key), "{raw}");
            }
        }
        assert_eq!(seen.len(),94+94*94);
    }
}
