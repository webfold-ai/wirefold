//! One segmentation API over a document tree.
//!
//! `segment` turns a [`DocumentTree`] into a contiguous, non-overlapping
//! [`Vec<Segment>`] under one of four [`Strategy`] values:
//!
//! | Strategy | What it preserves |
//! |----------|-------------------|
//! | [`Strategy::MarkdownHeading`] | Section boundaries from markdown headings, then windows inside a section |
//! | [`Strategy::FixedWindow`] | A byte target, backing off to a paragraph, line, sentence or word boundary |
//! | [`Strategy::Sentence`] | Sentence ends, grouped up to a byte target |
//! | [`Strategy::StructureAware`] | Leaf blocks of the tree (paragraph, code, list, quote, table) kept whole when they fit |
//!
//! Every strategy is total: it accepts any UTF-8 document and any target
//! (zero is clamped to one), never panics, never returns an empty segment, and
//! tiles the source exactly once. [`rejoin`] is therefore the identity:
//!
//! ```
//! use segment::{segment, rejoin, DocumentTree, Strategy};
//! let doc = DocumentTree::from_markdown("# Title\n\nFirst. Second.\n");
//! let segments = segment(&doc, Strategy::Sentence { max_bytes: 8 });
//! assert_eq!(rejoin(&doc, &segments), doc.source());
//! ```
//!
//! # Which chunker this replaces, and which defects it closes
//!
//! Four independent chunkers exist in the fleet: `webfold::chunk_markdown`
//! (markdown seams), arXiv's character windows, `YouTube`'s time windows and the
//! folder line windows. The markdown one is the shared primitive and the least
//! tested. The defects recorded here are from
//! `webfold::clients::chunk_markdown` and `webfold::chunk_markdown`
//! (`html_extract.rs`), and each is answered by a test in this crate:
//!
//! 1. **It drops the separator.** `clients::chunk_markdown` cuts at a `\n\n`
//!    boundary and then resumes at `boundary + 2`, so the two newlines are in
//!    no chunk. Concatenating its output is not the input. Here segments are
//!    byte ranges that tile the source; `rejoin(segments()) == original` is a
//!    property test.
//! 2. **It slices at non-char boundaries.** `clients::chunk_markdown` indexes
//!    `markdown[start..i]` where `i` steps by `target_bytes`, which panics on
//!    any document whose target lands inside a multi-byte character. Every cut
//!    here is adjusted to a UTF-8 boundary, tested on arbitrary Unicode.
//! 3. **It emits whitespace-only chunks and loses them downstream.**
//!    `html_extract::chunk_markdown` returns byte ranges whose `as_str` trims
//!    to the empty string, and consumers then drop them. A segment here is
//!    never empty (`start < end`), but a target can still force a cut inside a
//!    blank-line run, so a segment may be whitespace-only. What changes is the
//!    invariant around it: the ranges tile the source exactly, so `rejoin` is
//!    the input and a consumer can skip or attach a whitespace segment without
//!    losing a byte. The property suite checks non-emptiness and tiling, not
//!    that every segment contains a non-whitespace byte.
//! 4. **It cuts through markdown structure.** Seams are punctuation and
//!    newlines, with no knowledge of fenced code, tables or list items, so a
//!    code fence or table row can be split in half. [`Strategy::StructureAware`]
//!    keeps every leaf block whole when it fits, and the document tree knows
//!    about fences, lists, quotes and tables.
//! 5. **It has no totality guarantee.** The seam search can leave a tail
//!    larger than the target when no seam exists, and the target is only
//!    partially clamped. The strategies here always make progress, always
//!    reach the end, and clamp zero to one.
//! 6. **It is not tested for tiling or boundaries.** The existing tests check
//!    the first and last offsets of one sample and one UTF-8 string. The
//!    property suite here checks rejoin, contiguity, char boundaries,
//!    non-emptiness and the size target for every strategy over arbitrary text.
//!
//! The crate is a workspace member of `webfold-ai/wirefold` (its home beside
//! the other shared crates). It has no runtime dependencies: consumers in
//! webfold, arXiv, `YouTube` and corpusforge migrate to it in follow-up PRs.

#![warn(missing_docs)]
#![warn(clippy::pedantic)]

use std::ops::Range;

/// One node of a [`DocumentTree`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(usize);

impl NodeId {
    /// The node's index in the tree. Stable only for the tree that produced it.
    #[must_use]
    pub fn index(self) -> usize {
        self.0
    }
}

/// The kind of a [`Node`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// The document root.
    Document,
    /// A heading-delimited section; its span covers the heading and its body.
    Section,
    /// One heading line.
    Heading,
    /// A run of prose lines.
    Paragraph,
    /// A fenced code block.
    CodeBlock,
    /// A list block.
    ListItem,
    /// A block quote.
    BlockQuote,
    /// A table block.
    Table,
}

/// One node of a [`DocumentTree`]: a kind, a byte span, and parent/child links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// This node's id.
    pub id: NodeId,
    /// The parent, absent only for the root.
    pub parent: Option<NodeId>,
    /// Child nodes in document order.
    pub children: Vec<NodeId>,
    /// What the node is.
    pub kind: NodeKind,
    /// Half-open byte range into [`DocumentTree::source`].
    pub span: Range<usize>,
    /// Depth below the root; the root is zero.
    pub depth: u8,
    /// Heading level for [`NodeKind::Section`] and [`NodeKind::Heading`], else zero.
    pub level: u8,
}

impl Node {
    /// The node's text.
    #[must_use]
    pub fn text<'a>(&self, doc: &'a DocumentTree) -> &'a str {
        &doc.source[self.span.start..self.span.end]
    }

    /// Whether this node has no children.
    #[must_use]
    pub fn is_leaf(&self) -> bool {
        self.children.is_empty()
    }
}

/// A document as a tree of sections and leaf blocks, with byte spans into its source.
///
/// Build one with [`DocumentTree::from_markdown`] (headings become sections) or
/// [`DocumentTree::from_text`] (blank-line paragraphs under the root). The tree
/// borrows nothing: it owns the source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentTree {
    source: String,
    nodes: Vec<Node>,
    root: NodeId,
}

impl DocumentTree {
    /// A tree of blank-line-separated paragraphs under the root.
    #[must_use]
    pub fn from_text(text: impl Into<String>) -> Self {
        let source = text.into();
        let lines = lines(&source);
        let mut builder = Builder::new(source.clone());
        let mut i = 0;
        while i < lines.len() {
            if lines[i].text.trim().is_empty() {
                i += 1;
                continue;
            }
            let start = lines[i].start;
            let mut end = lines[i].end;
            i += 1;
            while i < lines.len() && !lines[i].text.trim().is_empty() {
                end = lines[i].end;
                i += 1;
            }
            builder.leaf(NodeKind::Paragraph, start, end, 0);
        }
        builder.finish()
    }

    /// A tree parsed as markdown: ATX headings nest sections, and fenced code,
    /// lists, block quotes and tables are leaf blocks.
    #[must_use]
    pub fn from_markdown(markdown: impl Into<String>) -> Self {
        let source = markdown.into();
        let lines = lines(&source);
        let mut builder = Builder::new(source.clone());
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            if line.text.trim().is_empty() {
                i += 1;
                continue;
            }
            if let Some((level, _)) = heading(line.text) {
                builder.open_section(line.start, level);
                builder.heading(line.start, line.end, level);
                i += 1;
                continue;
            }
            if let Some(fence) = fence(line.text) {
                let start = line.start;
                let mut end = line.end;
                let mut j = i + 1;
                while j < lines.len() {
                    end = lines[j].end;
                    if closes_fence(lines[j].text, fence) {
                        j += 1;
                        break;
                    }
                    j += 1;
                }
                builder.leaf(NodeKind::CodeBlock, start, end, 0);
                i = j;
                continue;
            }
            if is_list_item(line.text) {
                let start = line.start;
                let mut end = line.end;
                let mut j = i + 1;
                while j < lines.len()
                    && !lines[j].text.trim().is_empty()
                    && (is_list_item(lines[j].text) || lines[j].text.starts_with(' '))
                {
                    end = lines[j].end;
                    j += 1;
                }
                builder.leaf(NodeKind::ListItem, start, end, 0);
                i = j;
                continue;
            }
            if line.text.trim_start().starts_with('>') {
                let start = line.start;
                let mut end = line.end;
                let mut j = i + 1;
                while j < lines.len() && lines[j].text.trim_start().starts_with('>') {
                    end = lines[j].end;
                    j += 1;
                }
                builder.leaf(NodeKind::BlockQuote, start, end, 0);
                i = j;
                continue;
            }
            if is_table_start(&lines, i) {
                let start = line.start;
                let mut end = line.end;
                let mut j = i + 1;
                while j < lines.len()
                    && !lines[j].text.trim().is_empty()
                    && lines[j].text.contains('|')
                {
                    end = lines[j].end;
                    j += 1;
                }
                builder.leaf(NodeKind::Table, start, end, 0);
                i = j;
                continue;
            }
            // A paragraph runs until a blank line or the start of another block.
            let start = line.start;
            let mut end = line.end;
            let mut j = i + 1;
            while j < lines.len()
                && !lines[j].text.trim().is_empty()
                && !starts_block(&lines, j)
            {
                end = lines[j].end;
                j += 1;
            }
            builder.leaf(NodeKind::Paragraph, start, end, 0);
            i = j;
        }
        builder.finish()
    }

    /// The source text.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The root node.
    #[must_use]
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// One node by id.
    #[must_use]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0]
    }

    /// A node's children in document order.
    #[must_use]
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id.0].children
    }

    /// Every node, root first, in document order.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.iter()
    }

    /// Every leaf except the root, in document order.
    pub fn leaves(&self) -> impl Iterator<Item = &Node> {
        self.nodes.iter().filter(|n| n.id != self.root && n.is_leaf())
    }

    /// The deepest node containing `offset` (a byte offset, clamped to the source).
    #[must_use]
    pub fn deepest_at(&self, offset: usize) -> NodeId {
        let offset = offset.min(self.source.len());
        let mut current = self.root;
        loop {
            let mut next = None;
            for &child in &self.nodes[current.0].children {
                let span = &self.nodes[child.0].span;
                if span.start <= offset
                    && (offset < span.end
                        || (offset == span.end && span.end == self.source.len()))
                {
                    next = Some(child);
                }
            }
            match next {
                Some(child) => current = child,
                None => return current,
            }
        }
    }

    /// The section ancestors of `offset`, outermost first.
    #[must_use]
    pub fn section_path_at(&self, offset: usize) -> Vec<NodeId> {
        let mut path = Vec::new();
        let mut current = Some(self.deepest_at(offset));
        while let Some(id) = current {
            let node = self.node(id);
            if node.kind == NodeKind::Section {
                path.push(id);
            }
            current = node.parent;
        }
        path.reverse();
        path
    }

    /// The text of a node.
    #[must_use]
    pub fn text(&self, id: NodeId) -> &str {
        self.node(id).text(self)
    }

    fn heading_starts(&self) -> Vec<usize> {
        let mut starts: Vec<usize> = self
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Heading)
            .map(|n| n.span.start)
            .collect();
        starts.sort_unstable();
        starts.dedup();
        starts
    }

    fn section_starts(&self) -> Vec<usize> {
        let mut starts: Vec<usize> = self
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Section)
            .map(|n| n.span.start)
            .collect();
        starts.sort_unstable();
        starts.dedup();
        starts
    }
}

/// How to cut a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// Cut at markdown heading lines, then window inside a section.
    MarkdownHeading {
        /// Target maximum segment size in bytes.
        max_bytes: usize,
    },
    /// Cut at a byte target, backing off to a paragraph, line, sentence or word boundary.
    FixedWindow {
        /// Target maximum segment size in bytes.
        target_bytes: usize,
    },
    /// Cut at sentence ends, grouping sentences up to a byte target.
    Sentence {
        /// Target maximum segment size in bytes.
        max_bytes: usize,
    },
    /// Keep the tree's leaf blocks whole when they fit, merging up to a byte target.
    StructureAware {
        /// Target maximum segment size in bytes.
        max_bytes: usize,
    },
}

impl Strategy {
    /// The strategy's byte target. Zero is clamped to one by [`segment`].
    #[must_use]
    pub fn max_bytes(self) -> usize {
        match self {
            Self::MarkdownHeading { max_bytes }
            | Self::Sentence { max_bytes }
            | Self::StructureAware { max_bytes } => max_bytes,
            Self::FixedWindow { target_bytes } => target_bytes,
        }
    }

    /// A short stable name for diagnostics.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::MarkdownHeading { .. } => "markdown-heading",
            Self::FixedWindow { .. } => "fixed-window",
            Self::Sentence { .. } => "sentence",
            Self::StructureAware { .. } => "structure-aware",
        }
    }
}

/// One contiguous piece of a document, as a half-open byte range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// Start byte, inclusive.
    pub start: usize,
    /// End byte, exclusive.
    pub end: usize,
    /// The deepest tree node containing [`Segment::start`].
    pub node: NodeId,
}

impl Segment {
    /// The segment's text.
    #[must_use]
    pub fn text<'a>(&self, doc: &'a DocumentTree) -> &'a str {
        &doc.source()[self.start..self.end]
    }

    /// The segment's length in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.end - self.start
    }

    /// Whether the segment is empty. Segments produced by [`segment`] never are.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
}

/// Segment `doc` with `strategy`.
///
/// The result tiles the source: the first segment starts at zero, each segment
/// starts where the previous ended, the last ends at `doc.source().len()`, and
/// no segment is empty. An empty document yields no segments.
#[must_use]
pub fn segment(doc: &DocumentTree, strategy: Strategy) -> Vec<Segment> {
    let source = doc.source();
    let len = source.len();
    if len == 0 {
        return Vec::new();
    }
    let max = strategy.max_bytes().max(1);
    let cuts = match strategy {
        Strategy::MarkdownHeading { .. } => markdown_heading_cuts(doc, max),
        Strategy::FixedWindow { .. } => window_cuts(source, 0, len, max),
        Strategy::Sentence { .. } => sentence_cuts(source, max),
        Strategy::StructureAware { .. } => structure_cuts(doc, max),
    };
    finish(doc, cuts)
}

/// Concatenate the segments' text. For segments from [`segment`] this equals
/// [`DocumentTree::source`]; for anything else it is the literal concatenation.
#[must_use]
pub fn rejoin(doc: &DocumentTree, segments: &[Segment]) -> String {
    let mut out = String::with_capacity(doc.source().len());
    for segment in segments {
        out.push_str(segment.text(doc));
    }
    out
}

// ── segmentation internals ───────────────────────────────────────────────────

fn finish(doc: &DocumentTree, mut cuts: Vec<usize>) -> Vec<Segment> {
    let len = doc.source().len();
    cuts.push(len);
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    let mut start = 0;
    for cut in cuts {
        let mut end = cut.min(len);
        while end > start && !doc.source().is_char_boundary(end) {
            end -= 1;
        }
        if end <= start {
            continue;
        }
        out.push(Segment {
            start,
            end,
            node: doc.deepest_at(start),
        });
        start = end;
    }
    if start < len {
        out.push(Segment {
            start,
            end: len,
            node: doc.deepest_at(start),
        });
    }
    out
}

fn markdown_heading_cuts(doc: &DocumentTree, max: usize) -> Vec<usize> {
    let len = doc.source().len();
    let mut boundaries = vec![0];
    boundaries.extend(
        doc.heading_starts()
            .into_iter()
            .filter(|&start| start > 0 && start < len),
    );
    boundaries.push(len);
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut cuts = Vec::new();
    for pair in boundaries.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        if start > 0 {
            cuts.push(start);
        }
        cuts.extend(window_cuts(doc.source(), start, end, max));
    }
    cuts
}

fn structure_cuts(doc: &DocumentTree, max: usize) -> Vec<usize> {
    let source = doc.source();
    let len = source.len();
    let section_starts = doc.section_starts();
    let leaves: Vec<(usize, usize)> = doc
        .leaves()
        .map(|node| (node.span.start, node.span.end))
        .collect();
    let mut cuts = Vec::new();
    let mut group_start = 0;
    let mut section = 0;
    for (leaf_start, leaf_end) in leaves {
        while section < section_starts.len() && section_starts[section] <= leaf_start {
            section += 1;
        }
        let at_section = section > 0
            && section_starts
                .get(section - 1)
                .is_some_and(|&start| start == leaf_start);
        if leaf_start > group_start
            && group_start > 0
            && (at_section || leaf_end.saturating_sub(group_start) > max)
        {
            cuts.extend(window_cuts(source, group_start, leaf_start, max));
            cuts.push(leaf_start);
            group_start = leaf_start;
        }
        if leaf_end.saturating_sub(group_start) <= max {
            continue;
        }
        let inner = window_cuts(source, group_start, leaf_end, max);
        if let Some(&last) = inner.last() {
            group_start = last;
        }
        cuts.extend(inner);
    }
    if len.saturating_sub(group_start) > max {
        cuts.extend(window_cuts(source, group_start, len, max));
    }
    cuts
}

fn sentence_cuts(source: &str, max: usize) -> Vec<usize> {
    let mut cuts = Vec::new();
    let mut group_start = 0;
    let mut sentence_start = 0;
    for sentence_end in sentence_ends(source) {
        if sentence_end <= group_start {
            sentence_start = sentence_end;
            continue;
        }
        if sentence_end - group_start <= max {
            sentence_start = sentence_end;
            continue;
        }
        if sentence_start > group_start {
            cuts.push(sentence_start);
            group_start = sentence_start;
        }
        let inner = window_cuts(source, group_start, sentence_end, max);
        if let Some(&last) = inner.last() {
            cuts.extend(inner);
            group_start = last;
        }
        sentence_start = sentence_end;
    }
    if source.len().saturating_sub(group_start) > max {
        cuts.extend(window_cuts(source, group_start, source.len(), max));
    }
    cuts
}

fn window_cuts(source: &str, start: usize, end: usize, max: usize) -> Vec<usize> {
    let mut cuts = Vec::new();
    let mut at = start;
    while end - at > max {
        let cut = window_cut(source, at, max, end);
        if cut <= at || cut >= end {
            break;
        }
        cuts.push(cut);
        at = cut;
    }
    cuts
}

/// Pick the next cut after `start`, at most `max` bytes later and never past
/// `limit`, preferring a paragraph, line, sentence, then word boundary in the
/// window's last two-fifths. Always returns a char boundary greater than
/// `start` (unless `start == limit`).
fn window_cut(source: &str, start: usize, max: usize, limit: usize) -> usize {
    let hard = start.saturating_add(max).min(limit);
    if hard >= limit {
        return limit;
    }
    let hard = char_floor(source, hard);
    if hard <= start {
        return next_char_boundary(source, start).min(limit);
    }
    let floor = start + (max.saturating_mul(2) / 5).max(1);
    let region = &source[start..hard];
    let patterns: [&str; 4] = ["\n\n", "\n", ". ", " "];
    let mut fallback = None;
    for pattern in patterns {
        if let Some(position) = region.rfind(pattern) {
            let cut = start + position + pattern.len();
            if cut > start && cut <= hard {
                if cut >= floor {
                    return cut;
                }
                if fallback.is_none() {
                    fallback = Some(cut);
                }
            }
        }
    }
    fallback.unwrap_or(hard)
}

fn char_floor(source: &str, mut index: usize) -> usize {
    index = index.min(source.len());
    while index > 0 && !source.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn next_char_boundary(source: &str, index: usize) -> usize {
    source[index..]
        .chars()
        .next()
        .map_or(index, |c| index + c.len_utf8())
}

fn sentence_ends(source: &str) -> Vec<usize> {
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    let mut ends = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (index, c) = chars[i];
        let terminator = matches!(c, '.' | '!' | '?' | '。' | '！' | '？');
        if !terminator {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len()
            && matches!(chars[j].1, '"' | '\'' | '”' | '’' | ')' | ']' | '}' | '»')
        {
            j += 1;
        }
        let next = chars.get(j).map(|(_, c)| *c);
        let boundary = if matches!(c, '。' | '！' | '？') {
            true
        } else if c == '.' {
            next.is_none_or(|n| {
                n.is_whitespace() || matches!(n, '"' | '\'' | '”' | '’' | ')' | ']' | '}')
            })
        } else {
            next.is_none_or(|n| n.is_whitespace() || !n.is_alphanumeric())
        };
        if boundary {
            let end = chars
                .get(j - 1)
                .map_or(index + c.len_utf8(), |(at, ch)| at + ch.len_utf8());
            ends.push(end);
            i = j;
        } else {
            i += 1;
        }
    }
    ends
}

// ── markdown tree parsing ────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Line<'a> {
    start: usize,
    end: usize,
    text: &'a str,
}

fn lines(source: &str) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut offset = 0;
    for raw in source.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        let text = raw.strip_suffix('\n').unwrap_or(raw);
        let text = text.strip_suffix('\r').unwrap_or(text);
        out.push(Line {
            start,
            end: start + text.len(),
            text,
        });
    }
    out
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let after = &trimmed[hashes..];
    if !after.starts_with(' ') {
        return None;
    }
    let title = after.trim().trim_end_matches('#').trim();
    if title.is_empty() {
        return None;
    }
    Some((u8::try_from(hashes).ok()?, title))
}

fn fence(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    ["```", "~~~"]
        .into_iter()
        .find(|&marker| trimmed.starts_with(marker))
}

fn closes_fence(line: &str, marker: &str) -> bool {
    line.trim().starts_with(marker)
}

fn is_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return true;
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    digits > 0
        && (trimmed[digits..].starts_with(". ") || trimmed[digits..].starts_with(") "))
}

fn is_table_start(lines: &[Line<'_>], index: usize) -> bool {
    let line = lines[index].text;
    if !line.contains('|') {
        return false;
    }
    let Some(next) = lines.get(index + 1) else {
        return false;
    };
    let delimiter = next.text.trim();
    delimiter.contains('|')
        && delimiter.contains('-')
        && delimiter
            .chars()
            .all(|c| c == '|' || c == '-' || c == ':' || c == ' ')
}

fn starts_block(lines: &[Line<'_>], index: usize) -> bool {
    let line = lines[index];
    heading(line.text).is_some()
        || fence(line.text).is_some()
        || is_list_item(line.text)
        || line.text.trim_start().starts_with('>')
        || is_table_start(lines, index)
}

struct Builder {
    source: String,
    nodes: Vec<Node>,
    root: NodeId,
    open: Vec<NodeId>,
}

impl Builder {
    fn new(source: String) -> Self {
        let root = NodeId(0);
        let node = Node {
            id: root,
            parent: None,
            children: Vec::new(),
            kind: NodeKind::Document,
            span: 0..source.len(),
            depth: 0,
            level: 0,
        };
        Self {
            source,
            nodes: vec![node],
            root,
            open: Vec::new(),
        }
    }

    fn parent(&self) -> NodeId {
        self.open.last().copied().unwrap_or(self.root)
    }

    fn add(
        &mut self,
        parent: NodeId,
        kind: NodeKind,
        start: usize,
        end: usize,
        level: u8,
    ) -> NodeId {
        let id = NodeId(self.nodes.len());
        let depth = self.nodes[parent.0].depth + 1;
        self.nodes.push(Node {
            id,
            parent: Some(parent),
            children: Vec::new(),
            kind,
            span: start..end,
            depth,
            level,
        });
        self.nodes[parent.0].children.push(id);
        id
    }

    fn leaf(&mut self, kind: NodeKind, start: usize, end: usize, level: u8) {
        let parent = self.parent();
        self.add(parent, kind, start, end, level);
    }

    fn heading(&mut self, start: usize, end: usize, level: u8) {
        let parent = self.parent();
        self.add(parent, NodeKind::Heading, start, end, level);
    }

    fn open_section(&mut self, start: usize, level: u8) {
        while let Some(&top) = self.open.last() {
            if self.nodes[top.0].level >= level {
                self.nodes[top.0].span.end = start;
                self.open.pop();
            } else {
                break;
            }
        }
        let parent = self.parent();
        let section = self.add(
            parent,
            NodeKind::Section,
            start,
            self.source.len(),
            level,
        );
        self.open.push(section);
    }

    fn finish(mut self) -> DocumentTree {
        let len = self.source.len();
        while let Some(id) = self.open.pop() {
            self.nodes[id.0].span.end = len;
        }
        DocumentTree {
            source: self.source,
            nodes: self.nodes,
            root: self.root,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_headings_nest_sections() {
        let doc = DocumentTree::from_markdown("# A\ntext\n## B\nmore\n# C\nlast\n");
        let sections: Vec<&Node> = doc
            .nodes()
            .filter(|n| n.kind == NodeKind::Section)
            .collect();
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[1].parent, Some(sections[0].id));
        assert_eq!(sections[2].parent, Some(doc.root()));
        assert_eq!(doc.text(sections[0].id), "# A\ntext\n## B\nmore\n");
    }

    #[test]
    fn fence_is_one_block_and_contains_no_heading() {
        let doc = DocumentTree::from_markdown("# T\n```rust\n# not a heading\n```\nafter\n");
        let headings: Vec<&str> = doc
            .nodes()
            .filter(|n| n.kind == NodeKind::Heading)
            .map(|n| n.text(&doc))
            .collect();
        assert_eq!(headings, vec!["# T"]);
        assert!(doc.nodes().any(|n| n.kind == NodeKind::CodeBlock));
    }

    #[test]
    fn text_tree_is_paragraphs() {
        let doc = DocumentTree::from_text("one\ntwo\n\nthree\n");
        let paragraphs: Vec<&str> = doc
            .nodes()
            .filter(|n| n.kind == NodeKind::Paragraph)
            .map(|n| n.text(&doc))
            .collect();
        assert_eq!(paragraphs, vec!["one\ntwo", "three"]);
    }

    #[test]
    fn empty_document_has_no_segments() {
        let doc = DocumentTree::from_text("");
        for strategy in [
            Strategy::MarkdownHeading { max_bytes: 4 },
            Strategy::FixedWindow { target_bytes: 4 },
            Strategy::Sentence { max_bytes: 4 },
            Strategy::StructureAware { max_bytes: 4 },
        ] {
            assert!(segment(&doc, strategy).is_empty());
        }
    }

    #[test]
    fn whitespace_only_document_is_one_segment() {
        let doc = DocumentTree::from_text("  \n\n\t ");
        let segments = segment(&doc, Strategy::StructureAware { max_bytes: 64 });
        assert_eq!(segments.len(), 1);
        assert_eq!(rejoin(&doc, &segments), doc.source());
    }

    #[test]
    fn a_cut_inside_a_blank_run_can_be_whitespace_only_but_still_tiles() {
        let doc = DocumentTree::from_text("a\n\n\n\nb");
        let segments = segment(&doc, Strategy::FixedWindow { target_bytes: 2 });
        assert!(segments.iter().any(|s| s.text(&doc).trim().is_empty()));
        assert_eq!(rejoin(&doc, &segments), doc.source());
    }

    #[test]
    fn zero_target_is_one_not_a_panic() {
        let doc = DocumentTree::from_text("ab");
        let segments = segment(&doc, Strategy::FixedWindow { target_bytes: 0 });
        assert_eq!(rejoin(&doc, &segments), "ab");
        assert!(segments.iter().all(|s| !s.is_empty()));
    }

    #[test]
    fn structure_aware_keeps_a_small_fence_whole() {
        let md = "# T\n```\nlet x = 1;\nlet y = 2;\n```\n";
        let doc = DocumentTree::from_markdown(md);
        let segments = segment(&doc, Strategy::StructureAware { max_bytes: 64 });
        let fence = doc
            .nodes()
            .find(|n| n.kind == NodeKind::CodeBlock)
            .unwrap();
        assert!(segments
            .iter()
            .any(|s| s.start <= fence.span.start && s.end >= fence.span.end));
    }

    #[test]
    fn sentence_strategy_ends_at_sentence_marks() {
        let doc = DocumentTree::from_text("One. Two! Three?");
        let segments = segment(&doc, Strategy::Sentence { max_bytes: 64 });
        assert_eq!(segments.len(), 1);
        for segment in &segments[..segments.len() - 1] {
            assert!(segment.text(&doc).trim_end().ends_with(['.', '!', '?']));
        }
        assert!(segments
            .last()
            .unwrap()
            .text(&doc)
            .trim_end()
            .ends_with('?'));
        assert_eq!(rejoin(&doc, &segments), doc.source());
    }

    #[test]
    fn section_path_follows_offsets() {
        let doc = DocumentTree::from_markdown("# A\n## B\nbody\n");
        let body = doc.source().find("body").unwrap();
        let path = doc.section_path_at(body);
        let titles: Vec<&str> = path.iter().map(|id| doc.text(*id).lines().next().unwrap()).collect();
        assert_eq!(titles, vec!["# A", "## B"]);
    }
}
