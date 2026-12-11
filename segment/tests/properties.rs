//! Property tests for the segmentation contract: every strategy tiles any
//! UTF-8 document, at char boundaries, without empty segments, and respects its
//! byte target (except where one character is already longer than the target).

use proptest::prelude::*;
use segment::{rejoin, segment, DocumentTree, NodeKind, Strategy as Segmentation};

fn arbitrary_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<char>(), 0..400)
        .prop_map(|chars| chars.into_iter().collect())
}

fn strategies() -> impl Strategy<Value = Segmentation> {
    (0usize..64).prop_flat_map(|max| {
        prop_oneof![
            Just(Segmentation::MarkdownHeading { max_bytes: max }),
            Just(Segmentation::FixedWindow {
                target_bytes: max
            }),
            Just(Segmentation::Sentence { max_bytes: max }),
            Just(Segmentation::StructureAware { max_bytes: max }),
        ]
    })
}

fn markdown_with_headings() -> impl Strategy<Value = (String, usize)> {
    (arbitrary_text(), 1usize..64).prop_map(|(text, max)| {
        let body = text.repeat(3);
        (
            format!("# A\n{body}\n## B\n{body}\n### C\n{body}\n"),
            max,
        )
    })
}

fn documents(text: &str) -> [DocumentTree; 2] {
    [
        DocumentTree::from_text(text.to_owned()),
        DocumentTree::from_markdown(text.to_owned()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn every_strategy_tiles_any_document(text in arbitrary_text(), strategy in strategies()) {
        let max = strategy.max_bytes().max(1);
        for doc in documents(&text) {
            let segments = segment(&doc, strategy);
            prop_assert_eq!(rejoin(&doc, &segments), text.clone());

            let source = doc.source();
            let mut at = 0;
            for segment in &segments {
                prop_assert_eq!(segment.start, at);
                prop_assert!(segment.end > segment.start);
                prop_assert!(source.is_char_boundary(segment.start));
                prop_assert!(source.is_char_boundary(segment.end));
                prop_assert!(segment.len() <= max || segment.text(&doc).chars().count() == 1);
                at = segment.end;
            }
            prop_assert_eq!(at, text.len());
        }
    }

    #[test]
    fn markdown_headings_are_segment_starts((text, max) in markdown_with_headings()) {
        let doc = DocumentTree::from_markdown(text);
        let headings: Vec<usize> = doc
            .nodes()
            .filter(|n| n.kind == NodeKind::Heading)
            .map(|n| n.span.start)
            .collect();
        prop_assert!(headings.len() >= 3, "generator produced {} headings", headings.len());
        let segments = segment(&doc, Segmentation::MarkdownHeading { max_bytes: max });
        let starts: Vec<usize> = segments.iter().map(|s| s.start).collect();
        for heading in headings {
            prop_assert!(starts.contains(&heading), "heading at {} is not a cut", heading);
        }
    }

    #[test]
    fn structure_aware_never_splits_a_fitting_leaf(text in arbitrary_text(), max in 1usize..64) {
        let doc = DocumentTree::from_markdown(text);
        let segments = segment(&doc, Segmentation::StructureAware { max_bytes: max });
        for leaf in doc.leaves() {
            if leaf.span.end - leaf.span.start <= max {
                for segment in &segments {
                    prop_assert!(
                        !(segment.start > leaf.span.start && segment.start < leaf.span.end),
                        "a cut at {} split leaf {:?}",
                        segment.start,
                        leaf.span
                    );
                }
            }
        }
    }
}
