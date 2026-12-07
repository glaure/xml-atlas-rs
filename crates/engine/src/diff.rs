//! Compares two documents by structure (`docs/spec/diff.md`, DIFF-1 to DIFF-7;
//! `docs/decisions.md`, D47): layout is not a difference, so a file and its Format are equal.
//!
//! Every element gets a hash of its normalized content, children before parents, so equal
//! subtrees are found without looking inside them. The children of two elements whose hashes
//! differ are paired: first the equal ones (a longest common subsequence of hashes), then,
//! between those, the ones with the same kind and name. Paired elements are compared the same
//! way, the others are additions and removals. Nothing recurses: a deeply nested file cannot
//! overflow the stack.

use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::Hasher;
use std::ops::Range;

use xml_atlas_xml::{Index, NodeId, NodeKind, ParseError, ROOT, unescape};

use crate::{DocKind, Document};

/// Differences kept by default; more are counted as [`Comparison::truncated`].
pub const DEFAULT_MAX_DIFFERENCES: usize = 10_000;

/// A part of a document that is longer is shortened to this many characters in
/// [`Difference::old`] and [`Difference::new`].
const VALUE_CHARS: usize = 200;

/// The largest table the pairing of children may fill, in cells. Wider changed stretches are
/// paired by position (DIFF-3).
const MAX_TABLE: usize = 4_000_000;

/// One of the two documents of a comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Side::Left => "left",
            Side::Right => "right",
        })
    }
}

/// What to leave out of the comparison (DIFF-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffOptions {
    pub ignore_comments: bool,
    pub ignore_processing_instructions: bool,
    /// The most differences to collect; the comparison stops there.
    pub max_differences: usize,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            ignore_comments: false,
            ignore_processing_instructions: false,
            max_differences: DEFAULT_MAX_DIFFERENCES,
        }
    }
}

/// How a part differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Only in the right document.
    Added,
    /// Only in the left document.
    Removed,
    /// In both, with other content.
    Changed,
}

/// What differs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Element,
    Text,
    Comment,
    ProcessingInstruction,
    /// An attribute of the element at the difference's path, by name.
    Attribute(String),
    /// A JSON member, item or top value (DATA-19).
    Value,
}

/// One difference between the two documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub change: Change,
    pub part: Part,
    /// Where it is, in XPath's words, in the document that has it (the left one for a
    /// change): the element's path, or its parent's with `/text()`, `/comment()`,
    /// `/processing-instruction()` or `/@name` after it.
    pub path: String,
    /// The bytes in the left document; `None` for an addition. For an attribute, the start
    /// tag of its element.
    pub left: Option<Range<usize>>,
    /// The bytes in the right document; `None` for a removal.
    pub right: Option<Range<usize>>,
    /// The left value of a changed attribute or text, shortened.
    pub old: Option<String>,
    /// The right value of a changed attribute or text, or the value of an added attribute,
    /// shortened.
    pub new: Option<String>,
    /// For a part that is only on one side: where it would go in the other document (DIFF-17).
    /// For an element, comment, processing instruction or text, the place among its new
    /// siblings; for an attribute, the element it would be added to, with `at` at its start
    /// tag.
    pub place: Option<Place>,
}

/// Where a part that is only on one side would go in the other document: below `parent`, at
/// byte `at`, which is the end of the part's nearest earlier sibling that the other document
/// has too, or else the start of the parent's content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The element, or the document node, in the other document.
    pub parent: NodeId,
    pub at: usize,
}

/// What a document's bytes were when it was compared, so that a merge can tell that they have
/// changed since (DIFF-20): the length and a hash of every byte. Not a protection against
/// anyone trying to fool it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fingerprint {
    pub len: usize,
    pub hash: u64,
}

impl Fingerprint {
    pub fn of(bytes: &[u8]) -> Self {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        // Four lanes that do not wait for each other: several times faster than one.
        let mut lanes = [bytes.len() as u64, 1, 2, 3];
        let (blocks, rest) = bytes.as_chunks::<32>();
        for block in blocks {
            let (words, _) = block.as_slice().as_chunks::<8>();
            for (lane, word) in lanes.iter_mut().zip(words) {
                *lane = (lane.rotate_left(5) ^ u64::from_le_bytes(*word)).wrapping_mul(K);
            }
        }
        let mut hash = 0u64;
        for lane in lanes {
            hash = (hash.rotate_left(5) ^ lane).wrapping_mul(K);
        }
        for &b in rest {
            hash = (hash.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
        }
        Self {
            len: bytes.len(),
            hash,
        }
    }
}

/// The result of [`compare`].
#[derive(Clone, Debug, Default)]
pub struct Comparison {
    /// In document order, up to [`DiffOptions::max_differences`].
    pub differences: Vec<Difference>,
    /// There were more differences than were collected.
    pub truncated: bool,
    /// A document that is not well-formed is compared as far as its index goes (DIFF-5).
    pub left_error: Option<ParseError>,
    pub right_error: Option<ParseError>,
    /// The bytes of the two documents that were compared.
    pub left_fingerprint: Fingerprint,
    pub right_fingerprint: Fingerprint,
}

impl Comparison {
    pub fn is_equal(&self) -> bool {
        self.differences.is_empty()
    }
}

impl fmt::Display for Difference {
    /// One line in English, as the CLI prints it: `+` and `-` for a part only in the right
    /// or the left document, `~` for one that changed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = match self.change {
            Change::Added => '+',
            Change::Removed => '-',
            Change::Changed => '~',
        };
        write!(f, "{sign} {}", self.path)?;
        match (&self.old, &self.new) {
            (Some(old), Some(new)) => write!(f, ": {old:?} -> {new:?}"),
            (None, Some(new)) => write!(f, ": {new:?}"),
            (Some(old), None) => write!(f, ": {old:?}"),
            (None, None) => Ok(()),
        }
    }
}

/// Compares two documents (DIFF-1 to DIFF-5). Layout is ignored (DIFF-2).
///
/// Two JSON documents are compared as trees of values (DATA-19), two TOML documents by the
/// data they describe (DATA-23). The two must be of one kind ([`comparable`]); XML is
/// compared when they are not.
pub fn compare(left: &Document, right: &Document, options: &DiffOptions) -> Comparison {
    match (left.kind, right.kind) {
        (DocKind::Json, DocKind::Json) => crate::diff_json::compare(left, right, options),
        (DocKind::Toml, DocKind::Toml) => crate::diff_toml::compare(left, right, options),
        _ => compare_indexed(&left.src, &left.index, &right.src, &right.index, options),
    }
}

/// Two documents of different kinds are not compared (DATA-18).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("The two documents are of different kinds ({left} and {right}): they cannot be compared")]
pub struct KindMismatch {
    pub left: DocKind,
    pub right: DocKind,
}

/// Whether two documents can be compared: they are of one kind (DATA-18).
pub fn comparable(left: &Document, right: &Document) -> Result<(), KindMismatch> {
    if left.kind == right.kind {
        Ok(())
    } else {
        Err(KindMismatch {
            left: left.kind,
            right: right.kind,
        })
    }
}

/// The element on the other side that the comparison paired with the element `node` on side
/// `from`, so that selecting one selects the other (DIFF-46). `None` when the element, or one
/// of its ancestors, is only on its side, or when the comparison was cut short.
///
/// The pairs are not kept: an element pairs with one of the same name, in order, and every
/// element left unpaired is a removal or an addition. So among the child elements of two
/// paired elements, those that are not one are paired in order. Costs the siblings of each
/// ancestor and a set of the parts on one side, once per call; nothing per frame.
pub fn counterpart(
    result: &Comparison,
    left: &Index,
    right: &Index,
    from: Side,
    node: NodeId,
) -> Option<NodeId> {
    if result.truncated {
        return None;
    }
    let one_sided = |side: Side| -> std::collections::HashSet<usize> {
        result
            .differences
            .iter()
            .filter(|d| d.part == Part::Element)
            .filter_map(|d| match (side, d.change) {
                (Side::Left, Change::Removed) => d.left.as_ref().map(|r| r.start),
                (Side::Right, Change::Added) => d.right.as_ref().map(|r| r.start),
                _ => None,
            })
            .collect()
    };
    let (this, other) = match from {
        Side::Left => (left, right),
        Side::Right => (right, left),
    };
    let (this_only, other_only) = (one_sided(from), one_sided(from.other()));
    // The element and its ancestors, from the top.
    let mut chain = Vec::new();
    let mut at = node;
    while at != ROOT {
        if at == xml_atlas_xml::NONE || this.node(at).kind != NodeKind::Element {
            return None;
        }
        chain.push(at);
        at = this.node(at).parent;
    }
    let paired_children =
        |index: &'_ Index, parent: NodeId, only: &std::collections::HashSet<usize>| {
            index
                .children(parent)
                .filter(|&c| index.node(c).kind == NodeKind::Element)
                .filter(|&c| !only.contains(&(index.node(c).start as usize)))
                .collect::<Vec<_>>()
        };
    let mut there = ROOT;
    let mut here = ROOT;
    for &c in chain.iter().rev() {
        if this_only.contains(&(this.node(c).start as usize)) {
            return None;
        }
        let k = paired_children(this, here, &this_only)
            .iter()
            .position(|&x| x == c)?;
        there = *paired_children(other, there, &other_only).get(k)?;
        here = c;
    }
    (there != ROOT).then_some(there)
}

/// [`counterpart`] for two documents, of any kind.
pub fn counterpart_in(
    result: &Comparison,
    left: &Document,
    right: &Document,
    from: Side,
    node: NodeId,
) -> Option<NodeId> {
    match (left.kind, right.kind) {
        (DocKind::Json, DocKind::Json) => {
            crate::diff_json::counterpart(result, left, right, from, node)
        }
        (DocKind::Toml, DocKind::Toml) => {
            crate::diff_toml::counterpart(result, left, right, from, node)
        }
        _ => counterpart(result, &left.index, &right.index, from, node),
    }
}

/// [`compare`] for sources that are indexed already.
pub fn compare_indexed(
    left_src: &[u8],
    left_index: &Index,
    right_src: &[u8],
    right_index: &Index,
    options: &DiffOptions,
) -> Comparison {
    let l = Reader {
        src: left_src,
        index: left_index,
        options,
    };
    let r = Reader {
        src: right_src,
        index: right_index,
        options,
    };
    // Each side is read by one thread; both only read (D25).
    let ((lh, lf), (rh, rf)) = std::thread::scope(|s| {
        // The fingerprints of the bytes run beside the hashes of the elements.
        let right = s.spawn(|| r.hashes());
        let (left_print, right_print) = (
            s.spawn(|| Fingerprint::of(left_src)),
            s.spawn(|| Fingerprint::of(right_src)),
        );
        let left_hashes = l.hashes();
        (
            (
                left_hashes,
                left_print.join().expect("fingerprinting the left document"),
            ),
            (
                right.join().expect("hashing the right document"),
                right_print
                    .join()
                    .expect("fingerprinting the right document"),
            ),
        )
    });
    let mut run = Run {
        l,
        r,
        lh,
        rh,
        out: Comparison {
            left_error: left_index.error.clone(),
            right_error: right_index.error.clone(),
            left_fingerprint: lf,
            right_fingerprint: rf,
            ..Comparison::default()
        },
        max: options.max_differences,
    };
    if run.lh[ROOT as usize] != run.rh[ROOT as usize] {
        run.walk();
    }
    run.out
}

// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Element,
    Text,
    Comment,
    Pi,
}

/// A child that takes part in the comparison. Whitespace between tags, the XML declaration and
/// the DOCTYPE are not items; adjacent text and CDATA are one item.
#[derive(Clone, Copy)]
pub(crate) struct Item {
    pub(crate) kind: Kind,
    /// Equal for equal content, in any document.
    pub(crate) hash: u64,
    /// The element, comment or processing instruction; the first node of a text.
    pub(crate) first: NodeId,
    /// The last node of a text; `first` otherwise.
    last: NodeId,
}

#[derive(Clone, Copy)]
pub(crate) struct Reader<'a> {
    pub(crate) src: &'a [u8],
    pub(crate) index: &'a Index,
    pub(crate) options: &'a DiffOptions,
}

impl Reader<'_> {
    /// The hash of every element (and of the document node), by node id; 0 elsewhere. Nodes
    /// follow their parent in the index, so the last node goes first and finds its children
    /// done.
    pub(crate) fn hashes(&self) -> Vec<u64> {
        let mut hashes = vec![0u64; self.index.len()];
        let mut items = Vec::new();
        for id in (0..self.index.len() as NodeId).rev() {
            let kind = self.index.node(id).kind;
            if kind != NodeKind::Element && kind != NodeKind::Document {
                continue;
            }
            self.items(id, &hashes, &mut items);
            let mut h = DefaultHasher::new();
            h.write_u8(0);
            if kind == NodeKind::Element {
                h.write(self.index.name(self.src, id));
                let (sum, count) = self.attribute_digest(id);
                h.write_u64(sum);
                h.write_usize(count);
            }
            for item in &items {
                h.write_u8(item.kind as u8);
                h.write_u64(item.hash);
            }
            hashes[id as usize] = h.finish();
        }
        hashes
    }

    /// The attributes as numbers that do not depend on their order: the sum of their hashes,
    /// and how many there are.
    fn attribute_digest(&self, id: NodeId) -> (u64, usize) {
        let (mut sum, mut count) = (0u64, 0usize);
        for (name, value) in self.index.attribute_pairs(self.src, id) {
            let mut h = DefaultHasher::new();
            h.write(name);
            h.write_u8(b'=');
            h.write(unescape(value).as_bytes());
            sum = sum.wrapping_add(h.finish());
            count += 1;
        }
        (sum, count)
    }

    /// The items below `parent`, in order, into `out`. `hashes` has the elements below it.
    pub(crate) fn items(&self, parent: NodeId, hashes: &[u64], out: &mut Vec<Item>) {
        out.clear();
        let index = self.index;
        if index.node(parent).folded != xml_atlas_xml::Folded::No {
            out.push(Item {
                kind: Kind::Text,
                hash: text_hash(&index.text(self.src, parent)),
                first: parent,
                last: parent,
            });
            return;
        }
        let mut text: Option<(String, NodeId, NodeId)> = None;
        let flush = |text: &mut Option<(String, NodeId, NodeId)>, out: &mut Vec<Item>| {
            if let Some((s, first, last)) = text.take() {
                out.push(Item {
                    kind: Kind::Text,
                    hash: text_hash(&s),
                    first,
                    last,
                });
            }
        };
        for child in index.children(parent) {
            let kind = match index.node(child).kind {
                NodeKind::Text | NodeKind::CData => {
                    let piece = index.text(self.src, child);
                    match &mut text {
                        Some((s, _, last)) => {
                            s.push_str(&piece);
                            *last = child;
                        }
                        None => text = Some((piece.into_owned(), child, child)),
                    }
                    continue;
                }
                NodeKind::Element => Kind::Element,
                NodeKind::Comment if !self.options.ignore_comments => Kind::Comment,
                NodeKind::ProcessingInstruction if !self.options.ignore_processing_instructions => {
                    Kind::Pi
                }
                // The declaration and the DOCTYPE, and what was asked to be left out.
                _ => continue,
            };
            flush(&mut text, out);
            let hash = match kind {
                Kind::Element => hashes[child as usize],
                _ => {
                    let mut h = DefaultHasher::new();
                    h.write(index.raw(self.src, child));
                    h.finish()
                }
            };
            out.push(Item {
                kind,
                hash,
                first: child,
                last: child,
            });
        }
        flush(&mut text, out);
        // Whitespace between tags is not shown by the tree (DIFF-2); a text alone is kept.
        if out.iter().any(|i| i.kind != Kind::Text) {
            out.retain(|i| i.kind != Kind::Text || !self.is_blank(i));
        }
    }

    /// Whether a text item is whitespace alone.
    fn is_blank(&self, item: &Item) -> bool {
        (item.first..=item.last).all(|id| {
            matches!(
                self.index.node(id).kind,
                NodeKind::Text | NodeKind::CData | NodeKind::Element
            ) && self.index.text(self.src, id).trim().is_empty()
        })
    }

    /// Where the content of `parent` starts: after its start tag, or for the document node
    /// after the declaration and the DOCTYPE.
    pub(crate) fn content_start(&self, parent: NodeId) -> usize {
        if parent != ROOT {
            let n = self.index.node(parent);
            return n.start as usize + n.head_len as usize;
        }
        let prolog_end = self
            .index
            .children(ROOT)
            .filter(|&c| {
                matches!(
                    self.index.node(c).kind,
                    NodeKind::Declaration | NodeKind::DocType
                )
            })
            .map(|c| self.index.node(c).end as usize)
            .last();
        prolog_end.unwrap_or(if self.src.starts_with(xml_atlas_xml::UTF8_BOM) {
            xml_atlas_xml::UTF8_BOM.len()
        } else {
            0
        })
    }

    /// Where a part would go below `parent` in this document, after the item `prev` of
    /// `items` if there is one.
    fn place_after(&self, items: &[Item], prev: Option<usize>, parent: NodeId) -> Place {
        let at = match prev {
            Some(i) => self.span(&items[i]).end,
            None => self.content_start(parent),
        };
        Place { parent, at }
    }

    fn item_name(&self, item: &Item) -> &[u8] {
        match item.kind {
            Kind::Element => self.index.name(self.src, item.first),
            Kind::Pi => {
                let raw = self.index.raw(self.src, item.first);
                let raw = raw.get(2..).unwrap_or_default();
                let end = raw
                    .iter()
                    .position(|b| b.is_ascii_whitespace() || *b == b'?')
                    .unwrap_or(raw.len());
                &raw[..end]
            }
            Kind::Text | Kind::Comment => &[],
        }
    }

    /// The bytes an item covers.
    pub(crate) fn span(&self, item: &Item) -> Range<usize> {
        let first = self.index.node(item.first);
        if item.kind == Kind::Text {
            if let Some(folded) = self.index.folded_span(self.src, item.first) {
                return folded;
            }
            return first.span().start..self.index.node(item.last).span().end;
        }
        first.span()
    }

    fn text_of(&self, item: &Item) -> String {
        let mut s = String::new();
        for id in item.first..=item.last {
            let kind = self.index.node(id).kind;
            if matches!(kind, NodeKind::Text | NodeKind::CData | NodeKind::Element) {
                s.push_str(&self.index.text(self.src, id));
            }
        }
        s
    }
}

fn text_hash(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    h.write(line_feeds(s).as_bytes());
    h.finish()
}

/// `s` with every line break a line feed: an XML parser reads a CRLF or a CR in text as one
/// (XML 1.0, 2.11), so it is layout (DIFF-2). Text arrives here unescaped, so a CR written as
/// `&#13;`, which a parser keeps, is not told from one written out: a difference lost.
fn line_feeds(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains('\r') {
        std::borrow::Cow::Owned(s.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

/// `s` shortened for a [`Difference`].
pub(crate) fn shorten(s: &str) -> String {
    crate::truncate(s, VALUE_CHARS)
}

/// Work to do, so that differences come out in document order without recursion.
enum Task {
    /// Two elements (or the two document nodes) of different hashes.
    Pair(NodeId, NodeId),
    Emit(Box<Difference>),
}

struct Run<'a> {
    l: Reader<'a>,
    r: Reader<'a>,
    lh: Vec<u64>,
    rh: Vec<u64>,
    out: Comparison,
    max: usize,
}

impl Run<'_> {
    fn walk(&mut self) {
        let mut stack = vec![Task::Pair(ROOT, ROOT)];
        while let Some(task) = stack.pop() {
            match task {
                Task::Emit(d) => {
                    if self.out.differences.len() >= self.max {
                        self.out.truncated = true;
                        return;
                    }
                    self.out.differences.push(*d);
                }
                Task::Pair(a, b) => self.pair(a, b, &mut stack),
            }
        }
    }

    /// Compares two elements: their attributes, then their children. Pushes what it finds so
    /// that it is taken in order.
    fn pair(&mut self, a: NodeId, b: NodeId, stack: &mut Vec<Task>) {
        let mut tasks: Vec<Task> = Vec::new();
        // The path costs a walk to the root, so it is made only when something needs it.
        let path = std::cell::OnceCell::new();
        let path_of = || {
            path.get_or_init(|| self.l.index.path(self.l.src, a))
                .clone()
        };
        if a != ROOT {
            self.attributes(a, b, &path_of, &mut tasks);
        }
        let (mut li, mut ri) = (Vec::new(), Vec::new());
        self.l.items(a, &self.lh, &mut li);
        self.r.items(b, &self.rh, &mut ri);
        let pairs = pair_items(&self.l, &li, &self.r, &ri);
        let (mut next_l, mut next_r) = (0, 0);
        let below = |name: &str| {
            let path = path_of();
            if path == "/" {
                format!("/{name}")
            } else {
                format!("{path}/{name}")
            }
        };
        // The pair before the items being told of: where they would go in the other document.
        let removed =
            |this: &Self, tasks: &mut Vec<Task>, i: usize, prev: Option<(usize, usize)>| {
                let item = &li[i];
                tasks.push(Task::Emit(Box::new(Difference {
                    change: Change::Removed,
                    part: part_of(item.kind),
                    path: this.item_path(&this.l, item, &below),
                    left: Some(this.l.span(item)),
                    right: None,
                    old: None,
                    new: None,
                    place: Some(this.r.place_after(&ri, prev.map(|(_, j)| j), b)),
                })));
            };
        let added = |this: &Self, tasks: &mut Vec<Task>, j: usize, prev: Option<(usize, usize)>| {
            let item = &ri[j];
            // An added element's path is its own in the right document.
            tasks.push(Task::Emit(Box::new(Difference {
                change: Change::Added,
                part: part_of(item.kind),
                path: this.item_path(&this.r, item, &below),
                left: None,
                right: Some(this.r.span(item)),
                old: None,
                new: None,
                place: Some(this.l.place_after(&li, prev.map(|(i, _)| i), a)),
            })));
        };
        let mut prev: Option<(usize, usize)> = None;
        for (i, j) in pairs {
            while next_l < i {
                removed(self, &mut tasks, next_l, prev);
                next_l += 1;
            }
            while next_r < j {
                added(self, &mut tasks, next_r, prev);
                next_r += 1;
            }
            next_l = i + 1;
            next_r = j + 1;
            prev = Some((i, j));
            let (x, y) = (&li[i], &ri[j]);
            if x.hash == y.hash {
                continue;
            }
            match x.kind {
                Kind::Element => tasks.push(Task::Pair(x.first, y.first)),
                kind => {
                    let (old, new) = match kind {
                        Kind::Text => (self.l.text_of(x), self.r.text_of(y)),
                        _ => (String::new(), String::new()),
                    };
                    tasks.push(Task::Emit(Box::new(Difference {
                        change: Change::Changed,
                        part: part_of(kind),
                        path: below(match kind {
                            Kind::Text => "text()",
                            Kind::Comment => "comment()",
                            _ => "processing-instruction()",
                        }),
                        left: Some(self.l.span(x)),
                        right: Some(self.r.span(y)),
                        old: (kind == Kind::Text).then(|| shorten(&old)),
                        new: (kind == Kind::Text).then(|| shorten(&new)),
                        place: None,
                    })));
                }
            }
        }
        while next_l < li.len() {
            removed(self, &mut tasks, next_l, prev);
            next_l += 1;
        }
        while next_r < ri.len() {
            added(self, &mut tasks, next_r, prev);
            next_r += 1;
        }
        // The stack gives the last task first.
        stack.extend(tasks.into_iter().rev());
    }

    /// The path of an item below the element whose path is made by `below`.
    fn item_path(&self, side: &Reader, item: &Item, below: &dyn Fn(&str) -> String) -> String {
        match item.kind {
            Kind::Element => side.index.path(side.src, item.first),
            Kind::Text => below("text()"),
            Kind::Comment => below("comment()"),
            Kind::Pi => below("processing-instruction()"),
        }
    }

    /// The attributes that differ between two paired elements.
    fn attributes(
        &self,
        a: NodeId,
        b: NodeId,
        path_of: &dyn Fn() -> String,
        tasks: &mut Vec<Task>,
    ) {
        let decode = |side: &Reader, id| -> Vec<(String, String)> {
            side.index
                .attribute_pairs(side.src, id)
                .map(|(n, v)| {
                    (
                        String::from_utf8_lossy(n).into_owned(),
                        unescape(v).into_owned(),
                    )
                })
                .collect()
        };
        let (la, ra) = (decode(&self.l, a), decode(&self.r, b));
        let head = |side: &Reader, id: NodeId| {
            let n = side.index.node(id);
            n.start as usize..(n.start + u64::from(n.head_len)) as usize
        };
        let (lhead, rhead) = (head(&self.l, a), head(&self.r, b));
        let at = |name: &str| format!("{}/@{name}", path_of());
        for (name, old) in &la {
            match ra.iter().find(|(n, _)| n == name) {
                None => tasks.push(Task::Emit(Box::new(Difference {
                    change: Change::Removed,
                    part: Part::Attribute(name.clone()),
                    path: at(name),
                    left: Some(lhead.clone()),
                    right: None,
                    old: Some(shorten(old)),
                    new: None,
                    // The element it would go back to in the right document.
                    place: Some(Place {
                        parent: b,
                        at: rhead.start,
                    }),
                }))),
                Some((_, new)) if new != old => tasks.push(Task::Emit(Box::new(Difference {
                    change: Change::Changed,
                    part: Part::Attribute(name.clone()),
                    path: at(name),
                    left: Some(lhead.clone()),
                    right: Some(rhead.clone()),
                    old: Some(shorten(old)),
                    new: Some(shorten(new)),
                    place: None,
                }))),
                Some(_) => {}
            }
        }
        for (name, new) in &ra {
            if !la.iter().any(|(n, _)| n == name) {
                tasks.push(Task::Emit(Box::new(Difference {
                    change: Change::Added,
                    part: Part::Attribute(name.clone()),
                    path: self.r.index.path(self.r.src, b) + "/@" + name,
                    left: None,
                    right: Some(rhead.clone()),
                    old: None,
                    new: Some(shorten(new)),
                    // The element it would be added to in the left document.
                    place: Some(Place {
                        parent: a,
                        at: lhead.start,
                    }),
                })));
            }
        }
    }
}

fn part_of(kind: Kind) -> Part {
    match kind {
        Kind::Element => Part::Element,
        Kind::Text => Part::Text,
        Kind::Comment => Part::Comment,
        Kind::Pi => Part::ProcessingInstruction,
    }
}

/// The pairs `(left, right)` of items, in order (DIFF-3): items of one hash first, then,
/// between those, items of one kind and name. Items of equal hashes come back too; the caller
/// tells them by their hashes.
fn pair_items(l: &Reader, li: &[Item], r: &Reader, ri: &[Item]) -> Vec<(usize, usize)> {
    pair_items_by(l, li, r, ri, |_, _| true)
}

/// [`pair_items`], where items of one kind and name are paired only if `may` lets them.
pub(crate) fn pair_items_by(
    l: &Reader,
    li: &[Item],
    r: &Reader,
    ri: &[Item],
    may: impl Fn(&Item, &Item) -> bool,
) -> Vec<(usize, usize)> {
    let anchors = lcs(li, ri, |a, b| a.hash == b.hash && a.kind == b.kind, false);
    let same_key =
        |a: &Item, b: &Item| a.kind == b.kind && l.item_name(a) == r.item_name(b) && may(a, b);
    let mut pairs = Vec::new();
    let (mut from_l, mut from_r) = (0, 0);
    let anchors_and_end = anchors
        .iter()
        .copied()
        .chain(std::iter::once((li.len(), ri.len())));
    for (i, j) in anchors_and_end {
        // The stretch between two anchors.
        let gap = lcs(&li[from_l..i], &ri[from_r..j], same_key, true);
        pairs.extend(gap.into_iter().map(|(a, b)| (a + from_l, b + from_r)));
        if i < li.len() {
            pairs.push((i, j));
        }
        from_l = i + 1;
        from_r = j + 1;
    }
    pairs
}

/// A longest common subsequence of `a` and `b` under `same`, as pairs of positions in order.
/// What the two begin and end with is paired first, then a table is filled for the rest while
/// it has at most [`MAX_TABLE`] cells; a wider stretch is paired by position when
/// `by_position`, and not at all otherwise.
pub(crate) fn lcs<T>(
    a: &[T],
    b: &[T],
    same: impl Fn(&T, &T) -> bool,
    by_position: bool,
) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let mut start = 0;
    while start < a.len() && start < b.len() && same(&a[start], &b[start]) {
        pairs.push((start, start));
        start += 1;
    }
    let (mut ea, mut eb) = (a.len(), b.len());
    let mut tail = Vec::new();
    while ea > start && eb > start && same(&a[ea - 1], &b[eb - 1]) {
        ea -= 1;
        eb -= 1;
        tail.push((ea, eb));
    }
    let (n, m) = (ea - start, eb - start);
    if n > 0 && m > 0 {
        if n.saturating_mul(m) <= MAX_TABLE {
            // table[i][j]: the length of the sequence of a[start + i..] and b[start + j..].
            let w = m + 1;
            let mut table = vec![0u32; (n + 1) * w];
            for i in (0..n).rev() {
                for j in (0..m).rev() {
                    table[i * w + j] = if same(&a[start + i], &b[start + j]) {
                        table[(i + 1) * w + j + 1] + 1
                    } else {
                        table[(i + 1) * w + j].max(table[i * w + j + 1])
                    };
                }
            }
            let (mut i, mut j) = (0, 0);
            while i < n && j < m {
                if same(&a[start + i], &b[start + j]) {
                    pairs.push((start + i, start + j));
                    i += 1;
                    j += 1;
                } else if table[(i + 1) * w + j] >= table[i * w + j + 1] {
                    i += 1;
                } else {
                    j += 1;
                }
            }
        } else if by_position {
            for k in 0..n.min(m) {
                if same(&a[start + k], &b[start + k]) {
                    pairs.push((start + k, start + k));
                }
            }
        }
    }
    pairs.extend(tail.into_iter().rev());
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compare_text(left: &str, right: &str) -> Comparison {
        compare_with(left, right, &DiffOptions::default())
    }

    fn compare_with(left: &str, right: &str, options: &DiffOptions) -> Comparison {
        let l = Document::from_bytes(left.as_bytes().to_vec());
        let r = Document::from_bytes(right.as_bytes().to_vec());
        compare(&l, &r, options)
    }

    fn lines(c: &Comparison) -> Vec<String> {
        c.differences.iter().map(ToString::to_string).collect()
    }

    /// DIFF-46: an element's counterpart is the one the comparison paired it with: past an
    /// element added before it, among siblings of one name, in either direction; none for a
    /// part on one side only, nor for what is inside one.
    #[test]
    fn an_element_finds_its_counterpart_past_one_sided_siblings() {
        let left = "\u{feff}<Bücher>\r\n  <Buch n=\"1\"/>\r\n  <Größe/>\r\n  \
                    <Buch n=\"2\"><Seite/><Seite>ä</Seite></Buch>\r\n  <alt><Seite/></alt>\r\n\
                    </Bücher>\r\n";
        let right = "<Bücher><neu><Seite/></neu><Buch n=\"1\"/><Größe/>\
                     <Buch n=\"3\"><Seite/><Seite>ö</Seite></Buch></Bücher>";
        let (l, r) = (
            Document::from_bytes(left.as_bytes().to_vec()),
            Document::from_bytes(right.as_bytes().to_vec()),
        );
        let result = compare(&l, &r, &DiffOptions::default());
        let at = |d: &Document, path: &str| crate::command::resolve(d, path).unwrap();
        let find = |from: Side, d: &Document, path: &str| {
            counterpart(&result, &l.index, &r.index, from, at(d, path))
        };
        for (lp, rp) in [
            ("/Bücher", "/Bücher"),
            ("/Bücher/Buch[1]", "/Bücher/Buch[1]"),
            ("/Bücher/Größe", "/Bücher/Größe"),
            ("/Bücher/Buch[2]/Seite[2]", "/Bücher/Buch[2]/Seite[2]"),
        ] {
            assert_eq!(find(Side::Left, &l, lp), Some(at(&r, rp)), "{lp}");
            assert_eq!(find(Side::Right, &r, rp), Some(at(&l, lp)), "{rp}");
        }
        // Only on one side, and inside such a part.
        assert_eq!(find(Side::Right, &r, "/Bücher/neu"), None);
        assert_eq!(find(Side::Right, &r, "/Bücher/neu/Seite"), None);
        assert_eq!(find(Side::Left, &l, "/Bücher/alt/Seite"), None);

        let cut = compare(
            &l,
            &r,
            &DiffOptions {
                max_differences: 1,
                ..DiffOptions::default()
            },
        );
        assert!(cut.truncated);
        let root = at(&l, "/Bücher");
        assert_eq!(
            counterpart(&cut, &l.index, &r.index, Side::Left, root),
            None
        );
    }

    /// DIFF-2: layout is not a difference.
    #[test]
    fn layout_is_not_a_difference() {
        let compact = "<a x=\"1\" y=\"2\"><b>t</b><c/><d></d><!--k--></a>";
        let spread = "<?xml version=\"1.0\"?>\r\n<a   y='2'\r\n x=\"1\">\r\n  <b>t</b>\r\n  <c></c>\r\n  <d/>\r\n  <!--k-->\r\n</a>\r\n";
        assert!(compare_text(compact, spread).is_equal());
        assert!(compare_text(spread, compact).is_equal());
    }

    /// DIFF-2: how a character is written, CDATA, a byte order mark and a declared encoding.
    #[test]
    fn spelling_and_prolog_are_not_differences() {
        let plain = "<a>caf\u{e9} &amp; <![CDATA[x < y]]> z</a>";
        let escaped =
            "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><a>caf&#233; &amp; x &lt; y z</a>";
        assert!(
            compare_text(plain, escaped).is_equal(),
            "{:?}",
            lines(&compare_text(plain, escaped))
        );
    }

    /// DIFF-2: the same file in UTF-16 is the same document.
    #[test]
    fn another_encoding_is_not_a_difference() {
        let text = "<?xml version=\"1.0\" encoding=\"UTF-16\"?><a>k\u{e4}se</a>";
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let l = Document::from_bytes(utf16);
        let r = Document::from_bytes("<a>k\u{e4}se</a>".as_bytes().to_vec());
        assert!(compare(&l, &r, &DiffOptions::default()).is_equal());
    }

    /// DIFF-1: each kind of difference, in document order.
    #[test]
    fn each_kind_of_difference() {
        let left = "<r a=\"1\" gone=\"x\"><k>old</k><drop/><!--c1--><?p one?></r>";
        let right = "<r a=\"2\" new=\"y\"><k>new</k><!--c2--><?p two?><add/></r>";
        let c = compare_text(left, right);
        assert_eq!(
            lines(&c),
            [
                "~ /r/@a: \"1\" -> \"2\"",
                "- /r/@gone: \"x\"",
                "+ /r/@new: \"y\"",
                "~ /r/k/text(): \"old\" -> \"new\"",
                "- /r/drop",
                "~ /r/comment()",
                "~ /r/processing-instruction()",
                "+ /r/add",
            ]
        );
        assert!(!c.truncated);
    }

    /// DIFF-3: swapping the sides swaps additions and removals and nothing else.
    #[test]
    fn swapping_the_sides_swaps_additions_and_removals() {
        let (a, b) = ("<r><x/><y>1</y><z/></r>", "<r><x/><w/><y>2</y></r>");
        let ab = lines(&compare_text(a, b));
        let ba = lines(&compare_text(b, a));
        assert_eq!(ab.len(), ba.len());
        let flip = |s: &String| match s.as_bytes()[0] {
            b'+' => s.replacen('+', "-", 1),
            b'-' => s.replacen('-', "+", 1),
            _ => s.clone(),
        };
        let mut flipped: Vec<_> = ab.iter().map(flip).collect();
        // Changed text swaps its two values too.
        for line in &mut flipped {
            if line.starts_with('~') {
                *line = line.replace("\"1\" -> \"2\"", "\"2\" -> \"1\"");
            }
        }
        flipped.sort();
        let mut ba = ba;
        ba.sort();
        assert_eq!(flipped, ba);
    }

    /// DIFF-3: an element inserted among equal ones is one addition, not a shifted list.
    #[test]
    fn an_insertion_among_equals_is_one_addition() {
        let items = |extra: bool| {
            let mut s = String::from("<r>");
            for i in 0..50 {
                if extra && i == 25 {
                    s.push_str("<item>new</item>");
                }
                s.push_str(&format!("<item>{i}</item>"));
            }
            s.push_str("</r>");
            s
        };
        let c = compare_text(&items(false), &items(true));
        assert_eq!(lines(&c), ["+ /r/item[26]"]);
    }

    /// DIFF-4: comments and processing instructions can be left out.
    #[test]
    fn comments_and_instructions_can_be_ignored() {
        let (a, b) = ("<r><!--a--><?p 1?><x/></r>", "<r><!--b--><?p 2?><x/></r>");
        assert_eq!(compare_text(a, b).differences.len(), 2);
        let ignore = DiffOptions {
            ignore_comments: true,
            ignore_processing_instructions: true,
            ..DiffOptions::default()
        };
        assert!(compare_with(a, b, &ignore).is_equal());
    }

    /// DIFF-2: text between elements is dropped, the inner whitespace of text is not.
    #[test]
    fn inner_whitespace_of_text_counts() {
        let c = compare_text("<a><b>x y</b></a>", "<a><b>x  y</b></a>");
        assert_eq!(c.differences.len(), 1);
        assert_eq!(c.differences[0].part, Part::Text);
        // The index keeps no text of whitespace alone, so it never counts.
        assert!(compare_text("<a> </a>", "<a/>").is_equal());
    }

    /// DIFF-5: a document that is not well-formed is compared as far as it goes.
    #[test]
    fn a_broken_document_is_still_compared() {
        let c = compare_text("<a><b>1</b><c></a>", "<a><b>2</b><c></c></a>");
        assert!(c.left_error.is_some());
        assert!(c.right_error.is_none());
        assert!(c.differences.iter().any(|d| d.path == "/a/b/text()"));
    }

    /// DIFF-6: ranges point at the bytes, in the documents' own encoding of UTF-8.
    #[test]
    fn ranges_cover_the_parts() {
        let left = "<r>\u{e4}<a x=\"1\"/></r>";
        let right = "<r>\u{e4}</r>";
        let c = compare_text(left, right);
        assert_eq!(c.differences.len(), 1);
        let d = &c.differences[0];
        assert_eq!(d.change, Change::Removed);
        assert_eq!(&left[d.left.clone().unwrap()], "<a x=\"1\"/>");
        assert!(d.right.is_none());
    }

    /// DIFF-6: the comparison stops at the limit and says so.
    #[test]
    fn many_differences_are_cut_off() {
        let make = |t: &str| format!("<r>{}</r>", format!("<i>{t}</i>").repeat(100));
        let options = DiffOptions {
            max_differences: 10,
            ..DiffOptions::default()
        };
        let c = compare_with(&make("a"), &make("b"), &options);
        assert_eq!(c.differences.len(), 10);
        assert!(c.truncated);
    }

    /// Deep nesting does not overflow the stack.
    #[test]
    fn deep_nesting_is_compared() {
        let deep = |t: &str| format!("{}{t}{}", "<a>".repeat(20_000), "</a>".repeat(20_000));
        let c = compare_text(&deep("x"), &deep("y"));
        assert_eq!(c.differences.len(), 1);
        assert!(compare_text(&deep("x"), &deep("x")).is_equal());
    }

    /// A file and its Format are equal (the point of D47).
    #[test]
    fn a_file_equals_its_format() {
        let src = "<?xml version=\"1.0\"?><cat><book id=\"1\"><t>K\u{f6}nig &amp; Co</t><!-- n --></book><book id=\"2\"/></cat>";
        let doc = Document::from_bytes(src.as_bytes().to_vec());
        let options = crate::FormatOptions {
            indent_size: 3,
            tabs: false,
            max_attributes: 0,
            remove_comments: false,
            trim_text: false,
        };
        let formatted = doc.format(&options).unwrap();
        let other = Document::from_bytes(formatted);
        assert!(compare(&doc, &other, &DiffOptions::default()).is_equal());
    }

    /// DIFF-2: a line break inside text is read as an XML parser reads it: CRLF, CR and LF are
    /// one, and a space is not a line break.
    #[test]
    fn line_breaks_in_text_are_layout() {
        let crlf = "<a>one".to_owned() + "\r\n" + "two" + "\r" + "three</a>";
        assert!(compare_text(&crlf, "<a>one\ntwo\nthree</a>").is_equal());
        assert_eq!(
            compare_text("<a>one two</a>", "<a>one\ntwo</a>")
                .differences
                .len(),
            1
        );
    }
}
