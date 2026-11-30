//! Takes differences of a comparison into one of its two documents (`docs/spec/diff.md`,
//! DIFF-15 to DIFF-21; `docs/decisions.md`, D48).
//!
//! The document to change is the *target*, the other the *source*. A part only in the source
//! is inserted, one only in the target is deleted, one that differs is given the source's
//! content. The result is an [`Edit`] for the target: one undo step, every other byte as it
//! was. Nothing is written here; the caller applies it.

use std::ops::Range;

use xml_atlas_xml::{Folded, NodeId, NodeKind, ROOT};

use crate::command::{self, CommandError, escape_text, own_lines};
use crate::diff::{Comparison, Difference, Fingerprint, Part, Place, Side};
use crate::{Document, Edit, StepName, TakenPart};

/// Why a take was refused. The target is unchanged.
#[derive(Debug, thiserror::Error)]
pub enum MergeError {
    #[error("The {0} document is not well-formed")]
    NotWellFormed(Side),
    /// A document is not the bytes that were compared.
    #[error("The documents have changed since they were compared")]
    Stale,
    #[error("There is no difference {0}")]
    NoSuchDifference(usize),
    /// Only some of the differences are listed.
    #[error("The comparison lists only some of the differences")]
    Truncated,
    #[error("There is nothing to take")]
    Nothing,
    /// The root elements differ in name: a document has one.
    #[error("The root elements differ, and a document has only one")]
    RootElement,
    /// A taken element uses a namespace prefix that the target does not declare there.
    #[error("The prefix {prefix} is not declared where <{element}> would go")]
    UndeclaredPrefix { prefix: String, element: String },
    #[error(transparent)]
    Command(#[from] CommandError),
}

/// Takes difference `index` of `comparison` into the `target` side, as an edit for that
/// document (DIFF-16 to DIFF-18). `left` and `right` are the documents that were compared.
pub fn take(
    left: &Document,
    right: &Document,
    comparison: &Comparison,
    target: Side,
    index: usize,
) -> Result<Edit, MergeError> {
    check(left, right, comparison)?;
    let difference = comparison
        .differences
        .get(index)
        .ok_or(MergeError::NoSuchDifference(index))?;
    let (t, s) = sides(left, right, target);
    let planned = plan(t, s, difference, target)?;
    let mut parts = Parts::new(StepName::Take(planned.taken));
    parts.add(planned.edit, planned.opens);
    Ok(parts.finish(t))
}

/// Takes every difference of `comparison` into the `target` side in one edit (DIFF-18).
pub fn take_all(
    left: &Document,
    right: &Document,
    comparison: &Comparison,
    target: Side,
) -> Result<Edit, MergeError> {
    check(left, right, comparison)?;
    if comparison.truncated {
        return Err(MergeError::Truncated);
    }
    let all: Vec<usize> = (0..comparison.differences.len()).collect();
    take_listed(left, right, comparison, target, &all)
}

/// Takes the differences `indexes` of `comparison` into the `target` side in one edit; the
/// edit is named for all of them (DIFF-21). Each may be given more than once.
pub fn take_some(
    left: &Document,
    right: &Document,
    comparison: &Comparison,
    target: Side,
    indexes: &[usize],
) -> Result<Edit, MergeError> {
    check(left, right, comparison)?;
    take_listed(left, right, comparison, target, indexes)
}

fn take_listed(
    left: &Document,
    right: &Document,
    comparison: &Comparison,
    target: Side,
    indexes: &[usize],
) -> Result<Edit, MergeError> {
    let mut indexes = indexes.to_vec();
    indexes.sort_unstable();
    indexes.dedup();
    if indexes.is_empty() {
        return Err(MergeError::Nothing);
    }
    let (t, s) = sides(left, right, target);
    let mut parts = Parts::new(StepName::TakeAll(indexes.len()));
    for index in indexes {
        let difference = comparison
            .differences
            .get(index)
            .ok_or(MergeError::NoSuchDifference(index))?;
        let planned = plan(t, s, difference, target)?;
        parts.add(planned.edit, planned.opens);
    }
    Ok(parts.finish(t))
}

/// What a take does, what to call it, and the element written `<a/>` that it puts something
/// in, which has to be opened up once however many parts go in.
struct Planned {
    edit: Edit,
    taken: TakenPart,
    opens: Option<NodeId>,
}

impl Planned {
    fn new(edit: Edit, taken: TakenPart) -> Self {
        Self {
            edit,
            taken,
            opens: None,
        }
    }
}

/// The edits of several parts, put together into one. An element written `<a/>` that gets
/// something is opened up once, however many parts go in: the `/` goes, and an end tag
/// follows what is put in.
pub(crate) struct Parts {
    label: StepName,
    /// What goes into an element that is opened up.
    inside: Edit,
    /// Everything else.
    outside: Edit,
    opens: std::collections::BTreeSet<NodeId>,
}

impl Parts {
    pub(crate) fn new(label: StepName) -> Self {
        let none = || Edit::new(StepName::Other(String::new()));
        Self {
            label,
            inside: none(),
            outside: none(),
            opens: Default::default(),
        }
    }

    /// Adds one part's edit; `opens` is the element written `<a/>` that it goes into.
    pub(crate) fn add(&mut self, edit: Edit, opens: Option<NodeId>) {
        let none = || Edit::new(StepName::Other(String::new()));
        match opens {
            Some(parent) => {
                self.opens.insert(parent);
                self.inside = std::mem::replace(&mut self.inside, none()).and(edit);
            }
            None => self.outside = std::mem::replace(&mut self.outside, none()).and(edit),
        }
    }

    pub(crate) fn finish(self, t: &Document) -> Edit {
        let mut opened = Edit::new(self.label);
        let mut closers = Edit::new(StepName::Other(String::new()));
        for parent in self.opens {
            let Some(tag) = self_closing(t, parent) else {
                continue;
            };
            opened = opened.replace(tag.start..tag.start + 1, "");
            let mut end_tag = b"</".to_vec();
            end_tag.extend_from_slice(t.index.name(&t.src, parent));
            end_tag.push(b'>');
            closers = closers.replace(tag.end..tag.end, end_tag);
        }
        // At the byte after `<a/>` come, in this order, what goes into it, its end tag and
        // what goes after it: changes at one place keep the order they are added in.
        opened.and(self.inside).and(closers).and(self.outside)
    }
}

/// The target and the source.
fn sides<'a>(
    left: &'a Document,
    right: &'a Document,
    target: Side,
) -> (&'a Document, &'a Document) {
    match target {
        Side::Left => (left, right),
        Side::Right => (right, left),
    }
}

/// The documents are well-formed and the bytes that were compared (DIFF-20).
fn check(left: &Document, right: &Document, comparison: &Comparison) -> Result<(), MergeError> {
    for (doc, side) in [(left, Side::Left), (right, Side::Right)] {
        if doc.index.error.is_some() {
            return Err(MergeError::NotWellFormed(side));
        }
    }
    if Fingerprint::of(&left.src) != comparison.left_fingerprint
        || Fingerprint::of(&right.src) != comparison.right_fingerprint
    {
        return Err(MergeError::Stale);
    }
    Ok(())
}

/// What taking `d` into `t` changes, and what to call it.
fn plan(t: &Document, s: &Document, d: &Difference, target: Side) -> Result<Planned, MergeError> {
    let (in_target, in_source) = match target {
        Side::Left => (&d.left, &d.right),
        Side::Right => (&d.right, &d.left),
    };
    if let Part::Attribute(name) = &d.part {
        let (edit, taken) = attribute(t, s, d, name, in_target.as_ref(), in_source.as_ref())?;
        return Ok(Planned::new(edit, taken));
    }
    match (in_target, in_source) {
        (None, Some(source)) => insert(t, s, d, source),
        (Some(target), None) => {
            let (edit, taken) = delete(t, &d.part, target)?;
            Ok(Planned::new(edit, taken))
        }
        (Some(target), Some(source)) => {
            let (edit, taken) = replace(t, s, &d.part, target, source)?;
            Ok(Planned::new(edit, taken))
        }
        (None, None) => Err(MergeError::Stale),
    }
}

// --- an attribute ----------------------------------------------------------------------

fn attribute(
    t: &Document,
    s: &Document,
    d: &Difference,
    name: &str,
    in_target: Option<&Range<usize>>,
    in_source: Option<&Range<usize>>,
) -> Result<(Edit, TakenPart), MergeError> {
    let value = |source: &Range<usize>| -> Result<String, MergeError> {
        let id = element_at(s, source)?;
        s.index
            .attributes(&s.src, id)
            .into_iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
            .ok_or(MergeError::Stale)
    };
    let (id, edit) = match (in_target, in_source) {
        // Only in the target: remove it.
        (Some(target), None) => {
            let id = element_at(t, target)?;
            (id, command::remove_attribute(t, id, name)?)
        }
        // In both: the source's value.
        (Some(target), Some(source)) => {
            let id = element_at(t, target)?;
            (id, command::set_attribute(t, id, name, &value(source)?)?)
        }
        // Only in the source: add it to the element it belongs to in the target.
        (None, Some(source)) => {
            let id = d.place.ok_or(MergeError::Stale)?.parent;
            (id, command::set_attribute(t, id, name, &value(source)?)?)
        }
        (None, None) => return Err(MergeError::Stale),
    };
    let taken = TakenPart::Attribute {
        attribute: name.to_owned(),
        element: command::name(t, id),
    };
    Ok((edit, taken))
}

/// The element whose start tag is `head`.
fn element_at(doc: &Document, head: &Range<usize>) -> Result<NodeId, MergeError> {
    let id = doc.index.innermost_at(head.start as u64);
    let n = doc.index.node(id);
    if n.kind == NodeKind::Element && n.start as usize == head.start {
        Ok(id)
    } else {
        Err(MergeError::Stale)
    }
}

// --- a part only in the target: delete it ----------------------------------------------

pub(crate) fn delete(
    t: &Document,
    part: &Part,
    target: &Range<usize>,
) -> Result<(Edit, TakenPart), MergeError> {
    if *part == Part::Text {
        let element = parent_element(t, target.start);
        let edit = Edit::new(StepName::Other(String::new())).replace(target.clone(), "");
        return Ok((edit, TakenPart::Text { element }));
    }
    let id = node_at(t, target)?;
    let taken = match part {
        Part::Element => TakenPart::Element(command::name(t, id)),
        Part::Comment => TakenPart::Comment,
        _ => TakenPart::ProcessingInstruction,
    };
    match command::delete(t, id) {
        Ok(edit) => Ok((edit, taken)),
        Err(CommandError::RootElement) => Err(MergeError::RootElement),
        Err(e) => Err(e.into()),
    }
}

/// The node that spans exactly `range`.
pub(crate) fn node_at(doc: &Document, range: &Range<usize>) -> Result<NodeId, MergeError> {
    let id = doc.index.innermost_at(range.start as u64);
    if id != ROOT && doc.index.node(id).span() == *range {
        Ok(id)
    } else {
        Err(MergeError::Stale)
    }
}

/// The name of the element that holds the byte `at`.
fn parent_element(doc: &Document, at: usize) -> String {
    let id = doc.index.innermost_at(at as u64);
    let id = match doc.index.node(id).kind {
        NodeKind::Element => id,
        _ => doc.index.node(id).parent,
    };
    command::name(doc, id)
}

// --- a part that differs ---------------------------------------------------------------

pub(crate) fn replace(
    t: &Document,
    s: &Document,
    part: &Part,
    target: &Range<usize>,
    source: &Range<usize>,
) -> Result<(Edit, TakenPart), MergeError> {
    let label = StepName::Other(String::new());
    match part {
        Part::Comment | Part::ProcessingInstruction => {
            let bytes = normalized(t, &s.src[source.clone()]);
            let taken = if *part == Part::Comment {
                TakenPart::Comment
            } else {
                TakenPart::ProcessingInstruction
            };
            Ok((Edit::new(label).replace(target.clone(), bytes), taken))
        }
        _ => {
            let text = text_in(s, source);
            let element = parent_element(t, target.start);
            // An element that holds only this text keeps a CDATA section a CDATA section.
            let id = t.index.innermost_at(target.start as u64);
            let whole = t.index.node(id).kind == NodeKind::Element
                && t.index.node(id).folded != Folded::No
                && t.index.folded_span(&t.src, id).as_ref() == Some(target);
            let edit = if whole {
                command::set_text(t, id, &text)?
            } else {
                let bytes = escape_text(&text, t.newline());
                Edit::new(label).replace(target.clone(), bytes)
            };
            Ok((edit, TakenPart::Text { element }))
        }
    }
}

/// The text of the text and CDATA nodes in `range`, unescaped: what a text item says.
fn text_in(doc: &Document, range: &Range<usize>) -> String {
    let index = &doc.index;
    let id = index.innermost_at(range.start as u64);
    let n = index.node(id);
    if n.kind == NodeKind::Element
        && n.folded != Folded::No
        && index.folded_span(&doc.src, id).as_ref() == Some(range)
    {
        return index.text(&doc.src, id).into_owned();
    }
    let parent = if matches!(n.kind, NodeKind::Text | NodeKind::CData) {
        n.parent
    } else {
        id
    };
    let mut out = String::new();
    for child in index.children(parent) {
        let c = index.node(child);
        if matches!(c.kind, NodeKind::Text | NodeKind::CData)
            && c.start as usize >= range.start
            && c.end as usize <= range.end
        {
            out.push_str(&index.text(&doc.src, child));
        }
    }
    out
}

// --- a part only in the source: insert it ----------------------------------------------

fn insert(
    t: &Document,
    s: &Document,
    d: &Difference,
    source: &Range<usize>,
) -> Result<Planned, MergeError> {
    let place = d.place.ok_or(MergeError::Stale)?;
    let label = StepName::Other(String::new());
    let (taken, (edit, opens)) = match d.part {
        Part::Text => {
            let element = command::name(t, place.parent);
            let bytes = normalized(t, &s.src[source.clone()]);
            (TakenPart::Text { element }, inline(t, label, &place, bytes))
        }
        _ => {
            let id = node_at(s, source)?;
            let taken = match d.part {
                Part::Element => {
                    undeclared_prefix(s, id, t, place.parent)?;
                    TakenPart::Element(command::name(s, id))
                }
                Part::Comment => TakenPart::Comment,
                _ => TakenPart::ProcessingInstruction,
            };
            let kids: Vec<NodeId> = t.index.children(place.parent).collect();
            (
                taken,
                lines_or_inline(t, s, id, label, &place, source, &kids),
            )
        }
    };
    Ok(Planned { edit, taken, opens })
}

/// Puts `bytes` at the place, with no line break of their own; in an element written `<a/>`
/// at its end, and the element is to be opened up (the second of the pair).
pub(crate) fn inline(
    t: &Document,
    label: StepName,
    place: &Place,
    bytes: Vec<u8>,
) -> (Edit, Option<NodeId>) {
    if let Some(tag) = self_closing(t, place.parent) {
        return (
            Edit::new(label).replace(tag.end..tag.end, bytes),
            Some(place.parent),
        );
    }
    (Edit::new(label).replace(place.at..place.at, bytes), None)
}

/// The `/>` that ends the start tag of an element written `<a/>`.
fn self_closing(t: &Document, element: NodeId) -> Option<Range<usize>> {
    if element == ROOT {
        return None;
    }
    let n = t.index.node(element);
    (n.head_len as u64 == n.end - n.start).then(|| n.end as usize - 2..n.end as usize)
}

/// An element, comment or processing instruction goes on lines of its own with the
/// indentation of its new neighbours when they stand on lines of their own, and else in
/// place (DIFF-17).
pub(crate) fn lines_or_inline(
    t: &Document,
    s: &Document,
    part: NodeId,
    label: StepName,
    place: &Place,
    source: &Range<usize>,
    // The children of `place.parent`, in order.
    kids: &[NodeId],
) -> (Edit, Option<NodeId>) {
    let index = &t.index;
    let span = |id: NodeId| index.node(id).span();
    let prev = kids
        .get(kids.partition_point(|&k| span(k).end < place.at))
        .copied()
        .filter(|&k| span(k).end == place.at);
    let next = kids
        .get(kids.partition_point(|&k| span(k).start < place.at))
        .copied();
    let newline = t.newline();
    let own = |range: Range<usize>| own_lines(&t.src, range);
    let indent_of = |lines_start: usize, node_start: usize| t.src[lines_start..node_start].to_vec();
    // The source part's own indentation, to re-indent its inner lines by.
    let from =
        own_lines(&s.src, source.clone()).map(|l| s.src[l.lines.start..source.start].to_vec());
    let keep = unchanged_ranges(s, part);
    let render = |indent: &[u8]| {
        let layout = Layout {
            from: from.as_deref(),
            to: indent,
            offset: source.start,
            keep: &keep,
        };
        rendered(t, &s.src[source.clone()], Some(&layout))
    };
    if let Some(p) = prev
        && let Some(l) = own(span(p))
    {
        let indent = indent_of(l.lines.start, span(p).start);
        let mut bytes = indent.clone();
        bytes.extend(render(&indent));
        if l.ends_with_newline {
            bytes.extend_from_slice(newline);
            return (
                Edit::new(label).replace(l.lines.end..l.lines.end, bytes),
                None,
            );
        }
        // The last line of the file, with no line ending after it.
        let mut with_break = newline.to_vec();
        with_break.extend(bytes);
        return (
            Edit::new(label).replace(span(p).end..span(p).end, with_break),
            None,
        );
    }
    if prev.is_none()
        && let Some(n) = next
        && let Some(l) = own(span(n))
    {
        let indent = indent_of(l.lines.start, span(n).start);
        let mut bytes = indent.clone();
        bytes.extend(render(&indent));
        bytes.extend_from_slice(newline);
        return (
            Edit::new(label).replace(l.lines.start..l.lines.start, bytes),
            None,
        );
    }
    inline(t, label, place, normalized(t, &s.src[source.clone()]))
}

/// The element, comment or processing instruction `target` of `t` becomes `source` of `s`,
/// moved from the indentation it has there to the one it has here.
pub(crate) fn replace_element(
    t: &Document,
    target: &Range<usize>,
    s: &Document,
    source: &Range<usize>,
) -> Result<Edit, MergeError> {
    let part = node_at(s, source)?;
    node_at(t, target)?;
    let indent = |d: &Document, span: &Range<usize>| {
        own_lines(&d.src, span.clone()).map(|l| d.src[l.lines.start..span.start].to_vec())
    };
    let raw = &s.src[source.clone()];
    let bytes = match (indent(s, source), indent(t, target)) {
        (Some(from), Some(to)) => {
            let keep = unchanged_ranges(s, part);
            let layout = Layout {
                from: Some(&from),
                to: &to,
                offset: source.start,
                keep: &keep,
            };
            rendered(t, raw, Some(&layout))
        }
        _ => normalized(t, raw),
    };
    Ok(Edit::new(StepName::Other(String::new())).replace(target.clone(), bytes))
}

/// `raw` with the target's line endings.
pub(crate) fn normalized(t: &Document, raw: &[u8]) -> Vec<u8> {
    rendered(t, raw, None)
}

/// How the inner lines of a part move from the source's indentation to the target's.
struct Layout<'a> {
    /// The indentation of the line the part starts on in the source.
    from: Option<&'a [u8]>,
    /// The indentation it gets in the target.
    to: &'a [u8],
    /// Where `raw` starts in the source.
    offset: usize,
    /// Ranges of the source that are content and keep their lines as they are, in order.
    keep: &'a [Range<usize>],
}

/// `raw`, a part of the source, for the target: its line breaks are the target's, and with a
/// `layout` its inner lines move from the source's indentation to the target's, except
/// where the line begins inside text, a comment or an attribute value: that whitespace is
/// content (rule 7).
fn rendered(t: &Document, raw: &[u8], layout: Option<&Layout>) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut at = 0;
    for (i, line) in raw.split(|&b| b == b'\n').enumerate() {
        let start = at;
        at += line.len() + 1;
        if i > 0 {
            out.extend_from_slice(t.newline());
        }
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let moved = layout.filter(|_| i > 0).and_then(|l| {
            let from = l.from?;
            let here = l.offset + start;
            let inside = l.keep.partition_point(|r| r.end <= here);
            let content = l.keep.get(inside).is_some_and(|r| r.start <= here);
            (line.starts_with(from) && !content).then_some((l.to, from.len()))
        });
        match moved {
            Some((to, skip)) => {
                out.extend_from_slice(to);
                out.extend_from_slice(&line[skip..]);
            }
            None => out.extend_from_slice(line),
        }
    }
    out
}

/// The ranges of the part `id` of the source whose lines are content, not layout: text,
/// CDATA, comments, processing instructions and attribute values. In order, not overlapping.
fn unchanged_ranges(s: &Document, id: NodeId) -> Vec<Range<usize>> {
    let index = &s.index;
    let end = id as u64 + 1 + u64::from(index.node(id).descendants);
    let mut out = Vec::new();
    for k in id as u64..end {
        let k = k as NodeId;
        let n = index.node(k);
        match n.kind {
            NodeKind::Text
            | NodeKind::CData
            | NodeKind::Comment
            | NodeKind::ProcessingInstruction => {
                out.push(n.span());
            }
            NodeKind::Element => {
                out.extend(index.attribute_spans(&s.src, k));
                out.extend(index.folded_span(&s.src, k));
            }
            _ => {}
        }
    }
    out.sort_by_key(|r| r.start);
    out
}

// --- namespace prefixes ----------------------------------------------------------------

/// Refuses an element whose names use a prefix that is declared neither inside it nor above
/// `parent` in the target (DIFF-20).
fn undeclared_prefix(
    s: &Document,
    element: NodeId,
    t: &Document,
    parent: NodeId,
) -> Result<(), MergeError> {
    let index = &s.index;
    let prefix_of = |name: &[u8]| -> Option<String> {
        let colon = name.iter().position(|&b| b == b':')?;
        Some(String::from_utf8_lossy(&name[..colon]).into_owned())
    };
    // What the target declares at the place.
    let mut outside = Vec::new();
    let mut up = parent;
    while up != ROOT && up != xml_atlas_xml::NONE {
        outside.extend(declared(t, up));
        up = t.index.node(up).parent;
    }
    // Walk the part in order, with what is declared on the elements around each node.
    let end = element as u64 + 1 + u64::from(index.node(element).descendants);
    let mut scopes: Vec<(u64, Vec<String>)> = Vec::new();
    for id in element as u64..end {
        let id = id as NodeId;
        let n = index.node(id);
        if n.kind != NodeKind::Element {
            continue;
        }
        while scopes.last().is_some_and(|(end, _)| n.start >= *end) {
            scopes.pop();
        }
        scopes.push((n.end, declared(s, id)));
        let bound = |prefix: &str| {
            prefix == "xml"
                || prefix == "xmlns"
                || scopes.iter().any(|(_, d)| d.iter().any(|p| p == prefix))
                || outside.iter().any(|p| p == prefix)
        };
        let names = std::iter::once(index.name(&s.src, id)).chain(
            index
                .attribute_names(&s.src, id)
                .filter(|a| !a.starts_with(b"xmlns")),
        );
        for name in names {
            if let Some(prefix) = prefix_of(name)
                && !bound(&prefix)
            {
                return Err(MergeError::UndeclaredPrefix {
                    prefix,
                    element: command::name(s, element),
                });
            }
        }
    }
    Ok(())
}

/// The prefixes an element declares.
fn declared(doc: &Document, element: NodeId) -> Vec<String> {
    doc.index
        .attribute_names(&doc.src, element)
        .filter_map(|a| a.strip_prefix(b"xmlns:"))
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{DiffOptions, compare};

    fn doc(text: &str) -> Document {
        Document::from_bytes(text.as_bytes().to_vec())
    }

    /// A document made again from another's text, as the compare view and this test do.
    fn again(d: &Document) -> Document {
        Document::from_utf8(d.src.to_vec())
    }

    fn text_of(d: &Document) -> String {
        String::from_utf8(d.src.to_vec()).unwrap()
    }

    /// `target` with every difference from `source` taken, as text; the two then compare
    /// equal (DIFF-16).
    fn merged(target: &str, source: &str, side: Side) -> String {
        let (l, r) = match side {
            Side::Left => (doc(target), doc(source)),
            Side::Right => (doc(source), doc(target)),
        };
        let comparison = compare(&l, &r, &DiffOptions::default());
        let edit = take_all(&l, &r, &comparison, side).unwrap();
        let mut changed = match side {
            Side::Left => l,
            Side::Right => r,
        };
        changed.apply(edit).unwrap();
        let other = doc(source);
        let again = match side {
            Side::Left => compare(&changed, &other, &DiffOptions::default()),
            Side::Right => compare(&other, &changed, &DiffOptions::default()),
        };
        assert!(again.is_equal(), "{:?}", again.differences);
        text_of(&changed)
    }

    /// DIFF-16, DIFF-17: an element between neighbours on lines of their own goes on a line
    /// of its own, and one that is gone from the source goes with its line.
    #[test]
    fn an_element_goes_in_and_out_on_its_own_line() {
        let with = "<r>\n  <a/>\n  <b x=\"1\"/>\n  <c/>\n</r>\n";
        let without = "<r>\n  <a/>\n  <c/>\n</r>\n";
        for side in [Side::Left, Side::Right] {
            assert_eq!(merged(without, with, side), with);
            assert_eq!(merged(with, without, side), without);
        }
        // First and last among the siblings, and the last line of a file with no line ending.
        assert_eq!(
            merged(
                "<r>\n  <b/>\n</r>",
                "<r>\n  <a/>\n  <b/>\n  <c/>\n</r>",
                Side::Left
            ),
            "<r>\n  <a/>\n  <b/>\n  <c/>\n</r>"
        );
    }

    /// DIFF-17: the part's inner lines take the target's indentation and line endings, and a
    /// byte order mark and CRLF stay.
    #[test]
    fn indentation_and_line_endings_are_the_targets() {
        let target = "\u{feff}<r>\r\n    <a/>\r\n</r>\r\n";
        let source = "<r>\n  <a/>\n  <b>\n    <c>Größe\n  x</c>\n  </b>\n</r>\n";
        let out = merged(target, source, Side::Left);
        assert_eq!(
            out,
            "\u{feff}<r>\r\n    <a/>\r\n    <b>\r\n      <c>Größe\r\n  x</c>\r\n    </b>\r\n</r>\r\n"
        );
        // The same into a document with LF.
        let lf = merged("<r>\n    <a/>\n</r>\n", source, Side::Left);
        assert!(!lf.contains('\r'), "{lf:?}");
    }

    /// DIFF-16: texts, in an element of their own and in mixed content.
    #[test]
    fn texts_are_replaced_added_and_removed() {
        for side in [Side::Left, Side::Right] {
            assert_eq!(
                merged(
                    "<r><a>old &amp; <![CDATA[x]]></a></r>",
                    "<r><a>new</a></r>",
                    side
                ),
                "<r><a>new</a></r>"
            );
            assert_eq!(
                merged("<r>one <b/> two</r>", "<r>1 &lt; 2 <b/> two</r>", side),
                "<r>1 &lt; 2 <b/> two</r>"
            );
            assert_eq!(
                merged("<r><a/></r>", "<r><a>text</a></r>", side),
                "<r><a>text</a></r>"
            );
            assert_eq!(
                merged("<r><a>text</a></r>", "<r><a/></r>", side),
                "<r><a></a></r>"
            );
        }
        // A CDATA section stays one when the new text allows it.
        assert_eq!(
            merged("<r><a><![CDATA[x]]></a></r>", "<r><a>y</a></r>", Side::Left),
            "<r><a><![CDATA[y]]></a></r>"
        );
    }

    /// DIFF-16: attributes are added, removed and given the source's value.
    #[test]
    fn attributes_are_added_removed_and_changed() {
        for side in [Side::Left, Side::Right] {
            // The value keeps the quote it had, a new attribute goes last, a removed one takes
            // the whitespace before it.
            assert_eq!(
                merged("<r a='1' b=\"2\"/>", "<r a=\"9\" c=\"3\"/>", side),
                "<r a='9' c=\"3\"/>"
            );
        }
    }

    /// DIFF-16: comments and processing instructions.
    #[test]
    fn comments_and_instructions_are_taken() {
        for side in [Side::Left, Side::Right] {
            let a = "<r>\n  <!--one-->\n  <?p 1?>\n  <x/>\n</r>\n";
            let b = "<r>\n  <!--two-->\n  <?p 2?>\n  <x/>\n  <!--new-->\n</r>\n";
            assert_eq!(merged(a, b, side), b);
            assert_eq!(merged(b, a, side), a);
        }
    }

    /// An element written `<a/>` is opened up to take a child.
    #[test]
    fn an_empty_element_is_opened_up() {
        assert_eq!(
            merged(
                "<r><a x=\"1\"/></r>",
                "<r><a x=\"1\"><b/></a></r>",
                Side::Left
            ),
            "<r><a x=\"1\"><b/></a></r>"
        );
    }

    /// DIFF-17: what goes into an element written `<a/>` and what goes right after that
    /// element, at the same byte, stay where they belong.
    #[test]
    fn what_follows_an_opened_element_stays_outside_it() {
        for source in [
            "<r><c><x/></c>text</r>",
            "<r><c><x/></c><y/></r>",
            "<r><c><x/>in</c>out<c2/></r>",
        ] {
            let target = if source.contains("c2") {
                "<r><c/><c2/></r>"
            } else {
                "<r><c/></r>"
            };
            assert_eq!(merged(target, source, Side::Left), source);
        }
    }

    /// DIFF-18: a take is one undo step with a name, and undo takes it back.
    #[test]
    fn a_take_is_one_named_undo_step() {
        let mut target = doc("<r>\n  <a/>\n</r>\n");
        let source = doc("<r>\n  <a k=\"1\"/>\n  <b/>\n</r>\n");
        let before = text_of(&target);
        let comparison = compare(&target, &source, &DiffOptions::default());
        let names: Vec<String> = (0..comparison.differences.len())
            .map(|i| {
                take(&target, &source, &comparison, Side::Left, i)
                    .unwrap()
                    .label()
                    .to_string()
            })
            .collect();
        assert_eq!(names, ["Take k of <a>", "Take <b>"]);
        let edit = take(&target, &source, &comparison, Side::Left, 0).unwrap();
        target.apply(edit).unwrap();
        assert_eq!(text_of(&target), "<r>\n  <a k=\"1\"/>\n</r>\n");
        assert_eq!(target.undo().unwrap().to_string(), "Take k of <a>");
        assert_eq!(text_of(&target), before);
        // Take all is one step too.
        let all = take_all(&target, &source, &comparison, Side::Left).unwrap();
        assert_eq!(all.label().to_string(), "Take all (2 differences)");
        target.apply(all).unwrap();
        assert_eq!(
            target.undo().unwrap().to_string(),
            "Take all (2 differences)"
        );
        assert_eq!(text_of(&target), before);
    }

    /// DIFF-20: what no longer fits, what is not well-formed, and what cannot be taken.
    #[test]
    fn refusals() {
        let mut target = doc("<r><a/></r>");
        let source = doc("<r><b/></r>");
        let comparison = compare(&target, &source, &DiffOptions::default());
        // The target changed since.
        target
            .apply(Edit::new(StepName::Typing).replace(3..3, "x"))
            .unwrap();
        assert!(matches!(
            take(&target, &source, &comparison, Side::Left, 0),
            Err(MergeError::Stale)
        ));
        // Not well-formed.
        let broken = doc("<r><a></r>");
        let comparison = compare(&broken, &source, &DiffOptions::default());
        assert!(matches!(
            take_all(&broken, &source, &comparison, Side::Left),
            Err(MergeError::NotWellFormed(Side::Left))
        ));
        // No such difference, nothing to take, root elements that differ.
        let same = doc("<r><b/></r>");
        let comparison = compare(&same, &source, &DiffOptions::default());
        assert!(matches!(
            take(&same, &source, &comparison, Side::Left, 0),
            Err(MergeError::NoSuchDifference(0))
        ));
        assert!(matches!(
            take_all(&same, &source, &comparison, Side::Left),
            Err(MergeError::Nothing)
        ));
        let (x, y) = (doc("<x/>"), doc("<y/>"));
        let comparison = compare(&x, &y, &DiffOptions::default());
        assert!(matches!(
            take_all(&x, &y, &comparison, Side::Left),
            Err(MergeError::RootElement)
        ));
        // Only some differences are listed.
        let (p, q) = (doc("<r><a/><b/></r>"), doc("<r><c/><d/></r>"));
        let options = DiffOptions {
            max_differences: 1,
            ..DiffOptions::default()
        };
        let comparison = compare(&p, &q, &options);
        assert!(matches!(
            take_all(&p, &q, &comparison, Side::Left),
            Err(MergeError::Truncated)
        ));
    }

    /// DIFF-20: a prefix the target does not declare there.
    #[test]
    fn an_undeclared_prefix_is_refused() {
        let source = doc("<r xmlns:p=\"u\"><p:b p:k=\"1\"/><c xmlns:q=\"v\"><q:d/></c></r>");
        let target = doc("<r/>");
        let comparison = compare(&target, &source, &DiffOptions::default());
        let element = comparison
            .differences
            .iter()
            .position(|d| d.part == Part::Element)
            .unwrap();
        let e = take(&target, &source, &comparison, Side::Left, element).unwrap_err();
        assert!(
            matches!(&e, MergeError::UndeclaredPrefix { prefix, .. } if prefix == "p"),
            "{e}"
        );
        // Declared above in the target, and declared inside the part itself.
        let declared = "<r xmlns:p=\"u\"><p:b p:k=\"1\"/><c xmlns:q=\"v\"><q:d/></c></r>";
        let out = merged("<r xmlns:p=\"u\"/>", declared, Side::Left);
        assert_eq!(out, declared);
    }

    /// Real-world files (a byte order mark, CRLF, mixed content, CDATA, `xml:space`,
    /// namespaces, other encodings): a copy changed in three places and the original take
    /// each other's changes, in both directions, until the two compare equal; and the
    /// document that was changed has every byte it did not need to change.
    #[test]
    fn corpus_files_take_changes_in_both_directions() {
        const FILES: [(&str, &[u8]); 10] = [
            (
                "utf8_bom_crlf",
                include_bytes!("../tests/corpus/utf8_bom_crlf.xml"),
            ),
            (
                "utf8_no_declaration",
                include_bytes!("../tests/corpus/utf8_no_declaration.xml"),
            ),
            (
                "tabs_and_mixed_content",
                include_bytes!("../tests/corpus/tabs_and_mixed_content.xml"),
            ),
            (
                "namespaces",
                include_bytes!("../tests/corpus/namespaces.xml"),
            ),
            ("doctype", include_bytes!("../tests/corpus/doctype.xml")),
            ("one_line", include_bytes!("../tests/corpus/one_line.xml")),
            ("latin1", include_bytes!("../tests/corpus/latin1.xml")),
            (
                "windows1252",
                include_bytes!("../tests/corpus/windows1252.xml"),
            ),
            (
                "utf16le_bom",
                include_bytes!("../tests/corpus/utf16le_bom.xml"),
            ),
            (
                "utf16be_bom",
                include_bytes!("../tests/corpus/utf16be_bom.xml"),
            ),
        ];
        for (name, bytes) in FILES {
            let original = Document::from_bytes(bytes.to_vec());
            assert!(original.index.error.is_none(), "{name}");
            let root = original.index.root_element().unwrap();
            // An attribute on the root, the first child element gone, and a new child.
            let mut changed = Document::from_bytes(bytes.to_vec());
            let e = command::set_attribute(&changed, root, "added", "1 & 2 \"x\"").unwrap();
            changed.apply(e).unwrap();
            let root = changed.index.root_element().unwrap();
            let first = changed
                .index
                .children(root)
                .find(|&c| changed.index.node(c).kind == NodeKind::Element);
            if let Some(first) = first {
                let e = command::delete(&changed, first).unwrap();
                changed.apply(e).unwrap();
            }
            let at = changed.index.node(root).end as usize
                - changed.index.name(&changed.src, root).len()
                - 3;
            let e = Edit::new(StepName::Typing).replace(at..at, "<fresh k=\"v\">Größe</fresh>");
            changed.apply(e).unwrap();
            let changed = again(&changed);
            assert!(
                changed.index.error.is_none(),
                "{name}: {}",
                text_of(&changed)
            );
            let original = again(&original);

            for side in [Side::Left, Side::Right] {
                // Take the changes into the original, and the original's back into the copy.
                for (target, source) in [(&original, &changed), (&changed, &original)] {
                    let (l, r) = match side {
                        Side::Left => (target, source),
                        Side::Right => (source, target),
                    };
                    let comparison = compare(l, r, &DiffOptions::default());
                    let edit = take_all(l, r, &comparison, side)
                        .unwrap_or_else(|e| panic!("{name}: {e}\n{:?}", comparison.differences));
                    let mut out = again(target);
                    out.apply(edit).unwrap();
                    let out = again(&out);
                    let again = compare(&out, source, &DiffOptions::default());
                    assert!(
                        again.is_equal(),
                        "{name} {side:?}: {:?}\n{}",
                        again.differences,
                        text_of(&out)
                    );
                }
            }
        }
    }
}
