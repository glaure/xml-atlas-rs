//! Rows of the tree (`docs/spec/tree.md`, TREE-1).
//!
//! Under an element come first its attributes, one row each, then its text and child elements
//! in document order. Comments and processing instructions are not rows. Attributes are not
//! nodes in the index, so a row is either a node or "attribute `index` of `element`"; nothing
//! is stored for an attribute until its element is expanded.
//!
//! A JSON document has one row for each value, nothing else (`docs/spec/data.md`, DATA-6): an
//! object's members and an array's items are the rows under it.

use xml_atlas_xml::{AttributeParts, Decoded, Folded, NodeId, NodeKind, NodeSplice, ROOT};

use crate::{DocKind, Document, truncate_chars};

/// Characters of text or attribute value shown in a row.
pub const VALUE_CHARS: usize = 60;

/// Characters of the first attribute's value in an element's hint (TREE-2).
pub const HINT_ATTRIBUTE_CHARS: usize = 40;

/// What the tree shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeOptions {
    /// Attribute rows under each element. The user can turn them off (TREE-1).
    pub attributes: bool,
}

impl Default for TreeOptions {
    fn default() -> Self {
        Self { attributes: true }
    }
}

/// One row of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    /// An element, or a text or CDATA node.
    Node(NodeId),
    /// The text or CDATA that the index keeps inside `element` (D11). Shown like a text node.
    FoldedText(NodeId),
    /// The `index`th attribute of `element`, counted from zero.
    Attribute { element: NodeId, index: u32 },
}

/// The kind of a row, for its icon (TREE-11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// An element with child elements (also when it has text between them).
    Parent,
    /// An element that holds only text or CDATA.
    TextElement,
    /// An element with no child elements and no text; it may have attributes.
    Empty,
    Attribute,
    /// A text or CDATA node.
    Text,
    /// The kinds of JSON value (DATA-6).
    Object,
    Array,
    String,
    Number,
    True,
    False,
    Null,
    /// The kinds of TOML that JSON has not (DATA-7): a date or time, a `[table]` and a
    /// `[[table]]` of an array of tables.
    DateTime,
    Table,
    TableArray,
}

/// What a row says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Label {
    /// Element name, and the hint shown after it (TREE-2).
    Element { name: String, hint: Option<String> },
    /// Attribute name and value, shown as `name = "value"`.
    Attribute { name: String, value: String },
    /// Text or CDATA content, trimmed and cut at [`VALUE_CHARS`].
    Text(String),
    /// A JSON value: what names it, and what it shows after the name (DATA-6).
    Value { name: ValueName, shown: ValueShown },
}

/// What names a JSON row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueName {
    /// A member's key, with its escapes read.
    Key(String),
    /// An item of an array, counted from zero.
    Item(usize),
    /// The top value of the document.
    Top,
}

/// What a JSON row shows after its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueShown {
    /// An object: how many members it has.
    Members(usize),
    /// An array: how many items it has.
    Items(usize),
    /// A scalar, as written (a string with its quotes), cut at [`VALUE_CHARS`].
    Text(String),
}

impl Row {
    /// The element a row belongs to: itself, the attribute's element, or the text's parent.
    pub fn element(self, doc: &Document) -> NodeId {
        match self {
            Row::Attribute { element, .. } | Row::FoldedText(element) => element,
            Row::Node(id) if doc.index.node(id).kind == NodeKind::Element => id,
            Row::Node(id) if doc.index.node(id).kind.is_value() => id,
            Row::Node(id) => doc.index.node(id).parent,
        }
    }

    /// The node a row is filed under. Rows in tree order never go down in it: an element's
    /// attribute and text rows follow its own, and its children have higher ids.
    pub fn id(self) -> NodeId {
        match self {
            Row::Node(id) | Row::FoldedText(id) | Row::Attribute { element: id, .. } => id,
        }
    }

    /// The same row after a change replaced nodes ([`NodeSplice`]); `None` when its node
    /// was replaced.
    pub fn follow(self, ns: &NodeSplice) -> Option<Row> {
        let id = ns.map(self.id())?;
        Some(match self {
            Row::Node(_) => Row::Node(id),
            Row::FoldedText(_) => Row::FoldedText(id),
            Row::Attribute { index, .. } => Row::Attribute { element: id, index },
        })
    }

    /// Nesting level: 0 for the root element.
    pub fn depth(self, doc: &Document) -> u16 {
        match self {
            Row::Node(id) => doc.index.depth(id).saturating_sub(1),
            Row::Attribute { element, .. } | Row::FoldedText(element) => doc.index.depth(element),
        }
    }
}

/// The top row's node: the root element, or the top value of a JSON document.
pub fn root(doc: &Document) -> Option<NodeId> {
    match doc.kind {
        DocKind::Xml => doc.index.root_element(),
        DocKind::Json | DocKind::Toml => doc
            .index
            .children(ROOT)
            .find(|&c| doc.index.node(c).kind.is_value()),
    }
}

/// Rows directly under `id`: attributes first (when shown), then text and child elements.
pub fn children(doc: &Document, id: NodeId, options: TreeOptions) -> Vec<Row> {
    let idx = &doc.index;
    if doc.kind.is_data() {
        return idx.children(id).map(Row::Node).collect();
    }
    let mut rows = own_rows(doc, id, options);
    match idx.child_elements(&doc.src, id) {
        // A wide parent keeps a list of its child elements (D24); they are its rows unless
        // it has text between them.
        Some(list) if !list.text || id == ROOT => {
            rows.extend(list.ids.iter().map(|&c| Row::Node(c)));
        }
        _ => rows.extend(
            idx.children(id)
                .filter(|&c| is_row(doc, c, id))
                .map(Row::Node),
        ),
    }
    rows
}

/// Whether a row can be expanded: an element with any rows under it.
pub fn has_children(doc: &Document, row: Row, options: TreeOptions) -> bool {
    expandable(doc, row, kind(doc, row), options)
}

/// [`has_children`] of a row of kind `kind`.
pub(crate) fn expandable(doc: &Document, row: Row, kind: RowKind, options: TreeOptions) -> bool {
    match (row, kind) {
        // Its children that are rows are its elements and its text.
        (_, RowKind::Parent | RowKind::TextElement) => true,
        (
            Row::Node(id),
            RowKind::Object | RowKind::Array | RowKind::Table | RowKind::TableArray,
        ) => doc.index.node(id).descendants > 0,
        (Row::Node(id), RowKind::Empty) => {
            options.attributes && doc.index.attribute_parts(&doc.src, id).next().is_some()
        }
        _ => false,
    }
}

/// The rows to show, in order: every top-level row, and the rows under every expanded element.
/// `expanded` has one entry per node of the index.
pub fn visible_rows(doc: &Document, expanded: &[bool], options: TreeOptions, out: &mut Vec<Row>) {
    out.clear();
    push_rows(doc, children(doc, ROOT, options), expanded, options, out);
}

/// Expands or collapses the element `id`, changing only the rows under it: `expanded` and
/// `rows` become what [`visible_rows`] makes for the new state. So the cost follows the rows
/// that come or go, not the rows of the whole tree.
pub fn set_expanded(
    doc: &Document,
    id: NodeId,
    on: bool,
    expanded: &mut [bool],
    options: TreeOptions,
    rows: &mut Vec<Row>,
) {
    let Some(e) = expanded.get_mut(id as usize) else {
        return;
    };
    if *e == on {
        return;
    }
    *e = on;
    if !doc.index.node(id).kind.is_container() {
        return;
    }
    // Rows never go down in id ([`Row::id`]), and an element's own row comes first among
    // those filed under it.
    let at = rows.partition_point(|r| r.id() < id);
    if rows.get(at) != Some(&Row::Node(id)) {
        return; // Not shown: an ancestor is collapsed.
    }
    if on && at + 1 == rows.len() {
        push_rows(doc, children(doc, id, options), expanded, options, rows);
    } else if on {
        let mut made = Vec::new();
        push_rows(
            doc,
            children(doc, id, options),
            expanded,
            options,
            &mut made,
        );
        rows.splice(at + 1..at + 1, made);
    } else {
        let last = id + doc.index.node(id).descendants;
        let end = rows.partition_point(|r| r.id() <= last);
        rows.drain(at + 1..end);
    }
}

/// Follows a change that replaced nodes ([`NodeSplice`], D19) in the tree's state, instead
/// of building it again: `expanded` (one entry per node) and `rows` (as [`visible_rows`]
/// made them before the change) become what they are for the changed document. Only the
/// rows of the replaced nodes are made again, and the parent's own attribute and text rows
/// (its start tag may have changed); the rows after them only change their ids. So the cost
/// follows what changed, not how many rows the parent has. A replaced node keeps its
/// expansion when as many nodes came back as went, else only the first of them keeps it.
pub fn follow(
    doc: &Document,
    ns: &NodeSplice,
    expanded: &mut Vec<bool>,
    options: TreeOptions,
    rows: &mut Vec<Row>,
) {
    let at = ns.at as usize;
    if ns.removed != ns.inserted {
        let first = ns.removed > 0 && expanded[at];
        expanded.splice(
            at..at + ns.removed as usize,
            std::iter::repeat_n(false, ns.inserted as usize),
        );
        if ns.inserted > 0 {
            expanded[at] = first;
        }
    }
    debug_assert_eq!(expanded.len(), doc.index.len());
    let parent = ns.parent;
    // The rows of the replaced nodes: ids from `at` up to the first id after them.
    let lo = rows.partition_point(|r| r.id() < ns.at);
    let hi = rows.partition_point(|r| r.id() < ns.at + ns.removed);
    for r in &mut rows[hi..] {
        *r = r.follow(ns).expect("rows after the replaced nodes stay");
    }
    // Shown when the parent is shown and expanded (the document node always is).
    let own = rows.partition_point(|r| r.id() < parent);
    let shown = parent == ROOT || rows.get(own) == Some(&Row::Node(parent));
    if !shown || (parent != ROOT && !expanded[parent as usize]) {
        debug_assert_eq!(lo, hi, "nothing under a hidden parent is shown");
        return;
    }
    let top: Vec<Row> = ns
        .new_ids()
        .filter(|&id| doc.index.node(id).parent == parent && is_row(doc, id, parent))
        .map(Row::Node)
        .collect();
    let mut made = Vec::new();
    push_rows(doc, top, expanded, options, &mut made);
    rows.splice(lo..hi, made);
    if parent != ROOT {
        let first = own + 1;
        let old = rows[first..]
            .iter()
            .take_while(|r| r.id() == parent)
            .count();
        rows.splice(first..first + old, own_rows(doc, parent, options));
    }
}

/// The rows an element has of its own, before its children: its attributes (when shown) and
/// its folded text.
fn own_rows(doc: &Document, id: NodeId, options: TreeOptions) -> Vec<Row> {
    let idx = &doc.index;
    let mut rows = Vec::new();
    if id == ROOT || doc.index.node(id).kind.is_value() {
        return rows;
    }
    if options.attributes {
        let count = idx.attribute_parts(&doc.src, id).count() as u32;
        rows.extend((0..count).map(|index| Row::Attribute { element: id, index }));
    }
    if idx.node(id).folded != Folded::No {
        rows.push(Row::FoldedText(id));
    }
    rows
}

/// Appends `top` and, depth first, the rows under every expanded element among them.
fn push_rows(
    doc: &Document,
    mut top: Vec<Row>,
    expanded: &[bool],
    options: TreeOptions,
    out: &mut Vec<Row>,
) {
    top.reverse();
    let mut stack = top;
    while let Some(row) = stack.pop() {
        out.push(row);
        if let Row::Node(id) = row
            && expanded[id as usize]
            && doc.index.node(id).kind.is_container()
        {
            let start = stack.len();
            stack.extend(children(doc, id, options));
            stack[start..].reverse();
        }
    }
}

/// The kind of `row`.
pub fn kind(doc: &Document, row: Row) -> RowKind {
    let id = match row {
        Row::Attribute { .. } => return RowKind::Attribute,
        Row::FoldedText(_) => return RowKind::Text,
        Row::Node(id) => id,
    };
    let idx = &doc.index;
    match idx.node(id).kind {
        NodeKind::Element => {}
        NodeKind::Object => return RowKind::Object,
        NodeKind::Array => return RowKind::Array,
        NodeKind::String => return RowKind::String,
        NodeKind::Number => return RowKind::Number,
        NodeKind::True => return RowKind::True,
        NodeKind::False => return RowKind::False,
        NodeKind::Null => return RowKind::Null,
        NodeKind::DateTime => return RowKind::DateTime,
        NodeKind::Table => return RowKind::Table,
        NodeKind::TableArray => return RowKind::TableArray,
        _ => return RowKind::Text,
    }
    let mut text = idx.node(id).folded != Folded::No;
    for c in idx.children(id) {
        match idx.node(c).kind {
            NodeKind::Element => return RowKind::Parent,
            NodeKind::Text | NodeKind::CData => text = true,
            _ => {}
        }
    }
    if text {
        RowKind::TextElement
    } else {
        RowKind::Empty
    }
}

/// What `row` shows.
pub fn label(doc: &Document, row: Row) -> Label {
    label_in(doc, row, &mut AttributeWalk::default())
}

/// How far the walk along one element's attributes has come, so that its rows, which follow
/// one another, share it.
#[derive(Default)]
pub(crate) struct AttributeWalk<'d> {
    /// The element, the index of its next attribute, and the walk from there.
    at: Option<(NodeId, u32, AttributeParts<'d>)>,
}

/// [`label`], going on with `walk` for an attribute row.
pub(crate) fn label_in<'d>(doc: &'d Document, row: Row, walk: &mut AttributeWalk<'d>) -> Label {
    let idx = &doc.index;
    let src = &doc.src;
    match row {
        Row::Attribute { element, index } => {
            let (next, mut parts) = match walk.at.take() {
                Some((of, next, parts)) if of == element && next <= index => (next, parts),
                _ => (0, idx.attribute_parts(src, element)),
            };
            let (name, value) = parts.nth((index - next) as usize).unwrap_or_default();
            walk.at = Some((element, index + 1, parts));
            Label::Attribute {
                name: String::from_utf8_lossy(&name).into_owned(),
                value: truncate_chars(Decoded::escaped(&value), VALUE_CHARS),
            }
        }
        Row::Node(id) if idx.node(id).kind == NodeKind::Element => Label::Element {
            name: String::from_utf8_lossy(idx.name(src, id)).into_owned(),
            hint: hint(doc, id),
        },
        Row::Node(id) if idx.node(id).kind.is_value() => value_label(doc, id),
        Row::Node(id) | Row::FoldedText(id) => {
            Label::Text(truncate_chars(idx.text_chars(src, id), VALUE_CHARS))
        }
    }
}

/// What a JSON row says (DATA-6).
fn value_label(doc: &Document, id: NodeId) -> Label {
    let idx = &doc.index;
    let n = idx.node(id);
    let name = if doc.kind == DocKind::Toml {
        toml_name(doc, id)
    } else if n.parent == ROOT {
        ValueName::Top
    } else if n.head_len > 0 {
        ValueName::Key(json_unescape(&doc.src[n.name_span()]))
    } else {
        ValueName::Item(item_index(doc, id))
    };
    let shown = match n.kind {
        NodeKind::Object | NodeKind::Table | NodeKind::TableArray => {
            ValueShown::Members(child_count(doc, id))
        }
        NodeKind::Array => ValueShown::Items(child_count(doc, id)),
        _ => ValueShown::Text(scalar_text(doc, id, VALUE_CHARS)),
    };
    Label::Value { name, shown }
}

/// What names a row of a TOML document (DATA-7): a key as written, a header with its
/// brackets, an item of an array by its number.
fn toml_name(doc: &Document, id: NodeId) -> ValueName {
    let n = doc.index.node(id);
    let name = String::from_utf8_lossy(&doc.src[n.name_span()]);
    ValueName::Key(match n.kind {
        NodeKind::Table => format!("[{}]", name.trim()),
        NodeKind::TableArray => format!("[[{}]]", name.trim()),
        _ if n.head_len > 0 => name.into_owned(),
        _ => return ValueName::Item(item_index(doc, id)),
    })
}

/// A JSON scalar as written (a string with its quotes), cut at `chars` characters. Reads as
/// much as that needs, not the whole value: a string can be megabytes.
pub(crate) fn scalar_text(doc: &Document, id: NodeId, chars: usize) -> String {
    let n = doc.index.node(id);
    let value = n.start as usize + n.head_len as usize;
    let end = (value + 4 * chars + 4).min(n.end as usize);
    let text = String::from_utf8_lossy(&doc.src[value..end]);
    // A multi-line string of TOML is shown on the one line a row has.
    truncate_chars(
        text.chars().map(|c| match c {
            '\r' | '\n' => ' ',
            c => c,
        }),
        chars,
    )
}

/// How many members or items a JSON container has.
pub(crate) fn child_count(doc: &Document, id: NodeId) -> usize {
    match doc.index.child_elements(&doc.src, id) {
        Some(list) => list.ids.len(),
        None => doc.index.child_count(id),
    }
}

/// Where item `id` stands among the items of its array. A wide array keeps a list of its
/// items (D24), so this costs a search, not a walk along them.
pub(crate) fn item_index(doc: &Document, id: NodeId) -> usize {
    let idx = &doc.index;
    let parent = idx.node(id).parent;
    match idx.child_elements(&doc.src, parent) {
        Some(list) => list.ids.binary_search(&id).unwrap_or(0),
        None => idx.children(parent).take_while(|&c| c != id).count(),
    }
}

/// The text of a JSON string as written between its quotes, with its escapes read
/// (`\n`, `\u00e9`, a pair of surrogates). A lone surrogate becomes U+FFFD.
pub fn json_unescape(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    if !text.contains('\\') {
        return text.into_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    let mut units: Vec<u16> = Vec::new();
    let flush = |units: &mut Vec<u16>, out: &mut String| {
        out.extend(char::decode_utf16(units.drain(..)).map(|c| c.unwrap_or('\u{FFFD}')));
    };
    while let Some(c) = chars.next() {
        if c != '\\' {
            flush(&mut units, &mut out);
            out.push(c);
            continue;
        }
        let mut escape = chars.clone();
        match escape.next() {
            Some('u') => {
                let hex: String = escape.clone().take(4).collect();
                if let Ok(unit) = u16::from_str_radix(&hex, 16)
                    && hex.len() == 4
                {
                    units.push(unit);
                    chars = escape;
                    chars.nth(3);
                    continue;
                }
                flush(&mut units, &mut out);
                out.push('\u{FFFD}');
                chars.next();
            }
            Some(e) => {
                flush(&mut units, &mut out);
                out.push(match e {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    other => other,
                });
                chars.next();
            }
            None => out.push('\\'),
        }
    }
    flush(&mut units, &mut out);
    out
}

/// Elements always; text and CDATA only under an element (text outside the root element is
/// not content).
fn is_row(doc: &Document, id: NodeId, parent: NodeId) -> bool {
    match doc.index.node(id).kind {
        NodeKind::Element => true,
        NodeKind::Text | NodeKind::CData => parent != ROOT,
        kind => kind.is_value(),
    }
}

/// Short hint after an element's name: the text of an element that holds only text, otherwise
/// its first attribute (TREE-2).
fn hint(doc: &Document, id: NodeId) -> Option<String> {
    let idx = &doc.index;
    let src = &doc.src;
    if idx.is_text_only(id) {
        // Its only text: folded into it, or its one child.
        let from = match idx.node(id).folded {
            Folded::No => idx.children(id).next()?,
            Folded::Text | Folded::CData | Folded::Bare => id,
        };
        return Some(truncate_chars(idx.text_chars(src, from), VALUE_CHARS));
    }
    idx.attribute_parts(src, id).next().map(|(name, value)| {
        format!(
            "{}=\"{}\"",
            String::from_utf8_lossy(&name),
            truncate_chars(Decoded::escaped(&value), HINT_ATTRIBUTE_CHARS)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOP: &str = r#"<?xml version="1.0"?>
<!-- top -->
<shop name="Zentrale" city="Graz">
  <!-- inner -->
  <owner id="7">Günther &amp; Söhne</owner>
  <mixed>Hello <b>big</b> world</mixed>
  <script><![CDATA[a < b]]></script>
  <?pi x?>
  <empty/>
</shop>"#;

    fn doc() -> Document {
        Document::from_bytes(SHOP.as_bytes().to_vec())
    }

    fn element(doc: &Document, name: &str) -> NodeId {
        (0..doc.index.len() as NodeId)
            .find(|&id| {
                doc.index.node(id).kind == NodeKind::Element
                    && doc.index.name(&doc.src, id) == name.as_bytes()
            })
            .unwrap()
    }

    fn labels(doc: &Document, rows: &[Row]) -> Vec<Label> {
        rows.iter().map(|&r| label(doc, r)).collect()
    }

    fn el(name: &str, hint: Option<&str>) -> Label {
        Label::Element {
            name: name.into(),
            hint: hint.map(Into::into),
        }
    }

    fn attr(name: &str, value: &str) -> Label {
        Label::Attribute {
            name: name.into(),
            value: value.into(),
        }
    }

    fn text(s: &str) -> Label {
        Label::Text(s.into())
    }

    /// TREE-1: attributes first, then text and elements in document order; no comments or
    /// processing instructions.
    #[test]
    fn rows_under_an_element() {
        let d = doc();
        let shop = element(&d, "shop");
        assert_eq!(
            labels(&d, &children(&d, shop, TreeOptions::default())),
            [
                attr("name", "Zentrale"),
                attr("city", "Graz"),
                el("owner", Some("Günther & Söhne")),
                el("mixed", None),
                el("script", Some("a < b")),
                el("empty", None),
            ]
        );
        assert_eq!(
            labels(
                &d,
                &children(&d, element(&d, "owner"), TreeOptions::default())
            ),
            [attr("id", "7"), text("Günther & Söhne")]
        );
        assert_eq!(
            labels(
                &d,
                &children(&d, element(&d, "mixed"), TreeOptions::default())
            ),
            [text("Hello"), el("b", Some("big")), text("world")]
        );
    }

    /// The top level holds only the root element: no comments, declaration or whitespace.
    #[test]
    fn top_level_is_the_root_element() {
        let d = doc();
        assert_eq!(
            children(&d, ROOT, TreeOptions::default()),
            [Row::Node(element(&d, "shop"))]
        );
    }

    #[test]
    fn attribute_rows_can_be_hidden() {
        let d = doc();
        let off = TreeOptions { attributes: false };
        assert_eq!(
            labels(&d, &children(&d, element(&d, "shop"), off))[..2],
            [el("owner", Some("Günther & Söhne")), el("mixed", None)]
        );
        // `<empty/>` has nothing under it either way; `owner` still has its text.
        assert!(!has_children(&d, Row::Node(element(&d, "empty")), off));
        assert!(has_children(&d, Row::Node(element(&d, "owner")), off));
    }

    #[test]
    fn expandable_rows() {
        let d = doc();
        let on = TreeOptions::default();
        assert!(has_children(&d, Row::Node(element(&d, "shop")), on));
        assert!(!has_children(&d, Row::Node(element(&d, "empty")), on));
        let owner_rows = children(&d, element(&d, "owner"), on);
        assert!(owner_rows.iter().all(|&r| !has_children(&d, r, on)));
    }

    #[test]
    fn visible_rows_follow_expansion() {
        let d = doc();
        let on = TreeOptions::default();
        let mut expanded = vec![false; d.index.len()];
        let mut rows = Vec::new();

        visible_rows(&d, &expanded, on, &mut rows);
        assert_eq!(labels(&d, &rows), [el("shop", Some("name=\"Zentrale\""))]);

        expanded[element(&d, "shop") as usize] = true;
        expanded[element(&d, "owner") as usize] = true;
        visible_rows(&d, &expanded, on, &mut rows);
        assert_eq!(rows.len(), 1 + 2 + 4 + 2);
        assert_eq!(
            labels(&d, &rows[3..6]),
            [
                el("owner", Some("Günther & Söhne")),
                attr("id", "7"),
                text("Günther & Söhne")
            ]
        );
        let depths: Vec<u16> = rows.iter().map(|r| r.depth(&d)).collect();
        assert_eq!(depths, [0, 1, 1, 1, 2, 2, 1, 1, 1]);
    }

    #[test]
    fn row_kinds() {
        let d = doc();
        let shop = element(&d, "shop");
        let kinds: Vec<RowKind> = children(&d, shop, TreeOptions::default())
            .into_iter()
            .map(|r| kind(&d, r))
            .collect();
        // name, city, owner (text), mixed (text and <b>), script (CDATA), empty
        assert_eq!(
            kinds,
            [
                RowKind::Attribute,
                RowKind::Attribute,
                RowKind::TextElement,
                RowKind::Parent,
                RowKind::TextElement,
                RowKind::Empty,
            ]
        );
        assert_eq!(kind(&d, Row::Node(shop)), RowKind::Parent);
        let owner_text = children(&d, element(&d, "owner"), TreeOptions::default())[1];
        assert_eq!(kind(&d, owner_text), RowKind::Text);
        // Attributes alone do not make an element a parent.
        let e = Document::from_bytes(b"<r><x a=\"1\"/></r>".to_vec());
        assert_eq!(kind(&e, Row::Node(element(&e, "x"))), RowKind::Empty);
    }

    #[test]
    fn row_element() {
        let d = doc();
        let owner = element(&d, "owner");
        let rows = children(&d, owner, TreeOptions::default());
        assert!(rows.iter().all(|r| r.element(&d) == owner));
        assert_eq!(Row::Node(owner).element(&d), owner);
        // The text of a text-only element is kept in the element (D11); its row says so.
        assert_eq!(rows[1], Row::FoldedText(owner));
        let script = element(&d, "script");
        assert_eq!(
            children(&d, script, TreeOptions::default()),
            [Row::FoldedText(script)]
        );
        // Mixed content keeps its text nodes.
        let mixed = children(&d, element(&d, "mixed"), TreeOptions::default());
        assert!(matches!(mixed[0], Row::Node(_)));
    }

    /// Cutting takes only what the cut needs, or a label would cost as much as its value.
    #[test]
    fn cutting_takes_no_more_than_it_needs() {
        let mut taken = 0;
        let endless = std::iter::repeat('ü').inspect(|_| taken += 1);
        assert_eq!(
            truncate_chars(endless.take(1_000_000), 60).chars().count(),
            61
        );
        assert_eq!(taken, 61);
        for s in [
            "",
            " ",
            " a ",
            "ab",
            "abc",
            "ab  ",
            " a b",
            "a  b",
            "\r\nü\u{a0}",
            "ab c  ",
        ] {
            for max in 0..5 {
                assert_eq!(
                    truncate_chars(s.chars(), max),
                    crate::truncate(s, max),
                    "{s:?} at {max}"
                );
            }
        }
    }

    /// What a row shows is what its element's attributes and texts give when decoded whole
    /// (TREE-2, TREE-7): checked on documents of awkward pieces, whole and while typing has
    /// broken them.
    #[test]
    fn rows_show_what_decoding_the_whole_gives() {
        let long = "Größe ".repeat(20);
        let late_bad = format!("&amp; {long}&unknown;");
        let late_ref = format!("  {long}&#252;\r\n");
        let edge = format!("{}&amp; ", "ü".repeat(VALUE_CHARS - 1));
        let over = format!("{}  &#32; x", "ü".repeat(VALUE_CHARS));
        let blank = format!("{}&#32;\r\n", "ü".repeat(HINT_ATTRIBUTE_CHARS));
        let pieces: [&str; 27] = [
            "<e>",
            "</e>",
            "<größe/>",
            "<e a=\"&lt;1&gt;\">",
            "<e a=1 b='2'/>",
            "<e a=\"1\"b=\"2\"/>",
            "<e =\"1\" c=\"3\">",
            "<e a = '1' a='2' d>",
            "<!--c-->",
            "<?p?>",
            "<![CDATA[ &amp; ü ]]>",
            "&amp;",
            "&",
            "&bad;",
            "&#0;",
            " ",
            "\r\n",
            "Zoë",
            &long,
            &late_bad,
            &late_ref,
            &edge,
            &over,
            &blank,
            "\"",
            "<",
            ">",
        ];
        let mut rng = Lcg(20261122);
        let mut seen = 0;
        for round in 0..6000 {
            let mut src: String = if round % 2 == 0 { "\u{feff}" } else { "" }.to_owned();
            let value = pieces[18 + rng.below(6)];
            src.push_str(&format!("<r a=\"{value}\" b='2'>\r\n"));
            for _ in 0..rng.below(9) {
                let piece = pieces[rng.below(pieces.len())];
                src.push_str(&match rng.below(5) {
                    0 => format!("<t>{piece}</t>"),
                    1 => format!("<v k=\"{piece}\" l='{value}'/>"),
                    _ => piece.to_owned(),
                });
            }
            src.push_str("</r>");
            let mut bytes = src.into_bytes();
            if round % 11 == 0 {
                let at = rng.below(bytes.len());
                bytes[at] = 0xC3;
            }
            let mut doc = Document::from_bytes(bytes);
            for typed in 0..3 {
                if typed > 0 {
                    let at = crate::text::snap(&doc.src, rng.below(doc.src.len() + 1));
                    let sel = crate::text::Selection::cursor(at);
                    if let Some(edit) = match rng.below(3) {
                        0 => crate::text::backspace(&doc, sel, false),
                        _ => crate::text::insert(&doc, sel, TYPED[rng.below(TYPED.len())]),
                    }
                    .map(|change| change.edit)
                    {
                        let _ = doc.apply_typed(edit);
                    }
                }
                let options = TreeOptions {
                    attributes: rng.below(4) != 0,
                };
                let mut rows = Vec::new();
                visible_rows(&doc, &vec![true; doc.index.len()], options, &mut rows);
                let mut kept = crate::tree_rows::Rows::default();
                for (&row, shown) in rows.iter().zip(kept.show(&doc, options, &rows)) {
                    let (depth, expandable, kind, label) = decoded_whole(&doc, row, options);
                    let at = format!("{row:?} in {:?}", String::from_utf8_lossy(&doc.src));
                    assert_eq!(shown.depth, depth, "{at}");
                    assert_eq!(shown.expandable, expandable, "{at}");
                    assert_eq!(shown.kind, kind, "{at}");
                    assert_eq!(shown.label, label, "{at}");
                    assert_eq!(super::label(&doc, row), label, "{at}");
                    if let Row::Node(id) = row
                        && options.attributes
                        && doc.index.node(id).kind == NodeKind::Element
                    {
                        let all = doc.index.attributes(&doc.src, id).len();
                        let own = own_rows(&doc, id, options);
                        let shown = own.iter().filter(|r| matches!(r, Row::Attribute { .. }));
                        assert_eq!(shown.count(), all, "{at}");
                    }
                    seen += 1;
                }
            }
        }
        assert!(seen > 50_000, "{seen}");
    }

    /// A row worked out from its element's attributes and texts decoded whole.
    fn decoded_whole(
        doc: &Document,
        row: Row,
        options: TreeOptions,
    ) -> (u16, bool, RowKind, Label) {
        let (idx, src) = (&doc.index, &doc.src[..]);
        let depth = row.depth(doc);
        match row {
            Row::Attribute { element, index } => {
                let (name, value) = idx.attributes(src, element).swap_remove(index as usize);
                let value = crate::truncate(&value, VALUE_CHARS);
                (
                    depth,
                    false,
                    RowKind::Attribute,
                    Label::Attribute { name, value },
                )
            }
            Row::Node(id) if idx.node(id).kind == NodeKind::Element => {
                let all = idx.attributes(src, id);
                let element = idx
                    .children(id)
                    .any(|c| idx.node(c).kind == NodeKind::Element);
                let text = idx.has_text(id);
                let kind = match (element, text) {
                    (true, _) => RowKind::Parent,
                    (false, true) => RowKind::TextElement,
                    (false, false) => RowKind::Empty,
                };
                let expandable = element || text || (options.attributes && !all.is_empty());
                let hint = if idx.is_text_only(id) {
                    Some(crate::truncate(&idx.element_text(src, id), VALUE_CHARS))
                } else {
                    all.first().map(|(k, v)| {
                        format!("{k}=\"{}\"", crate::truncate(v, HINT_ATTRIBUTE_CHARS))
                    })
                };
                let name = String::from_utf8_lossy(idx.name(src, id)).into_owned();
                (depth, expandable, kind, Label::Element { name, hint })
            }
            Row::Node(id) | Row::FoldedText(id) => {
                let text = crate::truncate(&idx.text(src, id), VALUE_CHARS);
                (depth, false, RowKind::Text, Label::Text(text))
            }
        }
    }

    /// Small generator for edits; no dependency needed.
    struct Lcg(u64);

    impl Lcg {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % n.max(1)
        }
    }

    const TYPED: &[&str] = &[
        "x", "ü", "<", ">", "\"", "<a/>", "</", " b=\"1\"", "\r\n", "&amp;",
    ];

    /// Random typed changes, kept local by the index (D9) or stale (D19): following them
    /// gives the rows a full rebuild gives, and every node that stays keeps its expansion.
    fn check_follow(src: Vec<u8>, seed: u64, rounds: usize) {
        let mut rng = Lcg(seed);
        let mut doc = Document::from_bytes(src);
        for _ in 0..rounds {
            let options = TreeOptions {
                attributes: rng.below(4) != 0,
            };
            let mut expanded = vec![false; doc.index.len()];
            for e in expanded.iter_mut() {
                *e = rng.below(3) != 0;
            }
            let mut rows = Vec::new();
            visible_rows(&doc, &expanded, options, &mut rows);
            let before = expanded.clone();

            let len = doc.src.len();
            let at = crate::text::snap(&doc.src, rng.below(len + 1));
            let sel = if rng.below(3) == 0 {
                let to = crate::text::snap(&doc.src, (at + rng.below(8)).min(len));
                crate::text::Selection {
                    anchor: at,
                    head: to,
                }
            } else {
                crate::text::Selection::cursor(at)
            };
            let typed = TYPED[rng.below(TYPED.len())];
            let change = if rng.below(4) == 0 {
                crate::text::backspace(&doc, sel, false)
            } else {
                crate::text::insert(&doc, sel, typed)
            };
            let Some(change) = change else { continue };
            doc.apply_typed(change.edit).unwrap();
            let Some(ns) = doc.node_splice() else {
                panic!("seed {seed}: a typed change is always local");
            };
            follow(&doc, &ns, &mut expanded, options, &mut rows);
            let mut fresh = Vec::new();
            visible_rows(&doc, &expanded, options, &mut fresh);
            assert_eq!(rows, fresh, "seed {seed}: {ns:?}");
            for (old, &e) in before.iter().enumerate() {
                if let Some(new) = ns.map(old as NodeId) {
                    assert_eq!(expanded[new as usize], e, "seed {seed}: node {old}");
                }
            }
            // Read again now and then, as the editor does after a pause.
            if rng.below(5) == 0 {
                doc.reparse();
            }
        }
    }

    /// Random expanding and collapsing: the rows are what a rebuild gives.
    fn check_toggles(src: Vec<u8>, seed: u64, rounds: usize) {
        let mut rng = Lcg(seed);
        let doc = Document::from_bytes(src);
        let options = TreeOptions {
            attributes: rng.below(4) != 0,
        };
        let elements: Vec<NodeId> = (0..doc.index.len() as NodeId)
            .filter(|&id| doc.index.node(id).kind == NodeKind::Element)
            .collect();
        let mut expanded = vec![false; doc.index.len()];
        for &id in &elements {
            expanded[id as usize] = rng.below(3) == 0;
        }
        let mut rows = Vec::new();
        visible_rows(&doc, &expanded, options, &mut rows);
        let mut fresh = Vec::new();
        for _ in 0..rounds {
            // Mostly elements near the top, so the wide root is toggled often.
            let pick = if rng.below(2) == 0 { 4 } else { elements.len() };
            let id = elements[rng.below(pick.min(elements.len()))];
            let on = !expanded[id as usize];
            set_expanded(&doc, id, on, &mut expanded, options, &mut rows);
            assert_eq!(expanded[id as usize], on);
            visible_rows(&doc, &expanded, options, &mut fresh);
            assert_eq!(rows, fresh, "seed {seed}: node {id} to {on}");
        }
    }

    #[test]
    fn expanding_and_collapsing_equals_a_rebuild() {
        let sample = "\u{FEFF}<?xml version=\"1.0\"?>\r\n<r a=\"1\">\r\n  <b c=\"2\">Grüße</b>\r\n  <!--x-->\r\n  <d><e/><e f=\"3\">t</e>text<![CDATA[<]]></d>\r\n</r>\r\n";
        for seed in 0..40 {
            check_toggles(sample.as_bytes().to_vec(), seed, 60);
        }
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
        for (i, entry) in std::fs::read_dir(dir).expect("corpus").enumerate() {
            let src = std::fs::read(entry.expect("entry").path()).expect("read");
            check_toggles(src, 1000 + i as u64, 40);
        }
    }

    /// A wide parent's rows come from its list of child elements (D24), and its text rows
    /// are still there when it has text.
    #[test]
    fn wide_parent_rows() {
        let n = xml_atlas_xml::WIDE_DESCENDANTS as usize;
        for between in ["", "Grüße"] {
            let mut src = "<r>\r\n".to_string();
            for i in 0..n {
                src.push_str(&format!("  <ä i=\"{i}\"><b>{i}</b></ä>\r\n"));
                if i == n / 2 {
                    src.push_str(between);
                }
            }
            src.push_str("</r>\r\n");
            let d = Document::from_bytes(src.into_bytes());
            let root = d.index.root_element().unwrap();
            let rows = children(&d, root, TreeOptions::default());
            let walked: Vec<Row> = d
                .index
                .children(root)
                .filter(|&c| is_row(&d, c, root))
                .map(Row::Node)
                .collect();
            assert_eq!(rows, walked, "{between:?}");
            assert_eq!(rows.len(), n + usize::from(!between.is_empty()));
            for seed in 0..4 {
                check_toggles(d.src.to_vec(), seed, 30);
            }
        }
    }

    #[test]
    fn following_a_change_equals_a_rebuild() {
        let sample = "\u{FEFF}<?xml version=\"1.0\"?>\r\n<r a=\"1\">\r\n  <b c=\"2\">Grüße</b>\r\n  <!--x-->\r\n  <d><e/><e f=\"3\">t</e>text<![CDATA[<]]></d>\r\n</r>\r\n";
        for seed in 0..40 {
            check_follow(sample.as_bytes().to_vec(), seed, 60);
        }
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
        for (i, entry) in std::fs::read_dir(dir).expect("corpus").enumerate() {
            let src = std::fs::read(entry.expect("entry").path()).expect("read");
            check_follow(src, 1000 + i as u64, 40);
        }
    }

    fn json(src: &str) -> Document {
        Document::from_bytes_as(DocKind::Json, src.as_bytes().to_vec())
    }

    /// One line per visible row: indent, name, and what it shows.
    fn json_lines(doc: &Document, expanded: &[bool]) -> Vec<String> {
        let mut rows = Vec::new();
        visible_rows(doc, expanded, TreeOptions::default(), &mut rows);
        rows.iter()
            .map(|&row| {
                let Label::Value { name, shown } = label(doc, row) else {
                    panic!("a JSON row is a value");
                };
                let name = match name {
                    ValueName::Key(k) => k,
                    ValueName::Item(i) => format!("[{i}]"),
                    ValueName::Top => "$".into(),
                };
                let shown = match shown {
                    ValueShown::Members(n) => format!("{{{n}}}"),
                    ValueShown::Items(n) => format!("[{n}]"),
                    ValueShown::Text(t) => t,
                };
                let kind = format!("{:?}", kind(doc, row));
                format!(
                    "{}{name} {shown} {kind}",
                    "  ".repeat(row.depth(doc) as usize)
                )
            })
            .collect()
    }

    #[test]
    fn json_rows_are_values_with_their_names_and_kinds() {
        let d = json(r#"{"id": 7, "tags": ["a", true, null], "pr\u00e9": {"x": 1.50}, "e": {}}"#);
        let top = root(&d).unwrap();
        let mut expanded = vec![false; d.index.len()];
        assert_eq!(json_lines(&d, &expanded), ["$ {4} Object"]);
        expanded.fill(true);
        assert_eq!(
            json_lines(&d, &expanded),
            [
                "$ {4} Object",
                "  id 7 Number",
                "  tags [3] Array",
                "    [0] \"a\" String",
                "    [1] true True",
                "    [2] null Null",
                "  pr\u{e9} {1} Object",
                "    x 1.50 Number",
                "  e {0} Object",
            ]
        );
        // Only containers with something in them can be opened.
        let rows = children(&d, top, TreeOptions::default());
        let openable: Vec<bool> = rows
            .iter()
            .map(|&r| has_children(&d, r, TreeOptions::default()))
            .collect();
        assert_eq!(openable, [false, true, true, false]);
    }

    fn toml(src: &str) -> Document {
        Document::from_bytes_as(DocKind::Toml, src.as_bytes().to_vec())
    }

    /// DATA-7: the rows follow the layout of the file: the keys before the first header,
    /// then each header with the keys under it, whatever the dots in the names say.
    #[test]
    fn toml_rows_follow_the_layout_of_the_file() {
        let d = toml(
            "\u{FEFF}# shop\r\ntitle = \"Atelier \u{2013} Gr\u{fc}\u{df}e\"\r\na.b = 1\r\n\r\n\
             [server]\r\nport = 8_080\r\nhosts = [\"a\", 2]\r\nwhen = 1979-05-27T07:32:00Z\r\n\
             limits = { max = 1.5, on = true }\r\n\r\n[[products]]\r\nname = 'x'\r\n\
             [[products]]\r\n\r\n[server.log]\r\nlevel = \"info\"\r\n",
        );
        assert!(d.problems().is_empty(), "{:?}", d.problems());
        assert!(root(&d).is_some());
        let mut expanded = vec![false; d.index.len()];
        assert_eq!(
            json_lines(&d, &expanded),
            [
                "title \"Atelier \u{2013} Gr\u{fc}\u{df}e\" String",
                "a.b 1 Number",
                "[server] {4} Table",
                "[[products]] {1} TableArray",
                "[[products]] {0} TableArray",
                "[server.log] {1} Table",
            ]
        );
        expanded.fill(true);
        assert_eq!(
            json_lines(&d, &expanded)[2..13],
            [
                "[server] {4} Table",
                "  port 8_080 Number",
                "  hosts [2] Array",
                "    [0] \"a\" String",
                "    [1] 2 Number",
                "  when 1979-05-27T07:32:00Z DateTime",
                "  limits {2} Object",
                "    max 1.5 Number",
                "    on true True",
                "[[products]] {1} TableArray",
                "  name 'x' String",
            ]
        );
        // Only a header or a container with something in it opens.
        let rows = children(&d, ROOT, TreeOptions::default());
        let openable: Vec<bool> = rows
            .iter()
            .map(|&r| has_children(&d, r, TreeOptions::default()))
            .collect();
        assert_eq!(openable, [false, false, true, true, false, true]);
    }

    #[test]
    fn expanding_and_collapsing_json_rows_changes_only_the_rows_under_them() {
        let d = json(r#"[{"a": [1, 2]}, {"b": 3}, 4]"#);
        let mut expanded = vec![false; d.index.len()];
        let mut rows = Vec::new();
        visible_rows(&d, &expanded, TreeOptions::default(), &mut rows);
        assert_eq!(rows.len(), 1);
        let top = root(&d).unwrap();
        set_expanded(
            &d,
            top,
            true,
            &mut expanded,
            TreeOptions::default(),
            &mut rows,
        );
        assert_eq!(rows.len(), 4);
        let first = children(&d, top, TreeOptions::default())[0].id();
        set_expanded(
            &d,
            first,
            true,
            &mut expanded,
            TreeOptions::default(),
            &mut rows,
        );
        assert_eq!(rows.len(), 5);
        set_expanded(
            &d,
            top,
            false,
            &mut expanded,
            TreeOptions::default(),
            &mut rows,
        );
        assert_eq!(rows.len(), 1);
        // Made again from scratch, the same rows as by steps.
        set_expanded(
            &d,
            top,
            true,
            &mut expanded,
            TreeOptions::default(),
            &mut rows,
        );
        let mut fresh = Vec::new();
        visible_rows(&d, &expanded, TreeOptions::default(), &mut fresh);
        assert_eq!(rows, fresh);
    }

    #[test]
    fn a_wide_array_numbers_its_items_without_walking_them() {
        let items: Vec<String> = (0..30_000).map(|i| i.to_string()).collect();
        let d = json(&format!("[{}]", items.join(",")));
        let rows = children(&d, root(&d).unwrap(), TreeOptions::default());
        assert_eq!(rows.len(), 30_000);
        for at in [0usize, 1, 9_999, 10_000, 29_999] {
            let Label::Value { name, shown } = label(&d, rows[at]) else {
                panic!()
            };
            assert_eq!(name, ValueName::Item(at));
            assert_eq!(shown, ValueShown::Text(at.to_string()));
        }
        let Label::Value { shown, .. } = label(&d, Row::Node(root(&d).unwrap())) else {
            panic!()
        };
        assert_eq!(shown, ValueShown::Items(30_000));
    }

    #[test]
    fn a_long_value_is_cut_and_a_key_has_its_escapes_read() {
        let long = "x".repeat(5_000_000);
        let d = json(&format!(r#"{{"a\tb\u00e9\ud83d\ude00\q": "{long}"}}"#));
        let row = children(&d, root(&d).unwrap(), TreeOptions::default())[0];
        let Label::Value { name, shown } = label(&d, row) else {
            panic!()
        };
        // `\q` is not an escape of JSON (an error elsewhere); it reads as `q`.
        assert_eq!(name, ValueName::Key("a\tb\u{e9}\u{1F600}q".into()));
        let ValueShown::Text(text) = shown else {
            panic!()
        };
        assert_eq!(text.chars().count(), VALUE_CHARS + 1);
        assert!(text.starts_with("\"xxx") && text.ends_with('\u{2026}'));
        assert_eq!(json_unescape(br"\ud83d"), "\u{FFFD}");
        assert_eq!(json_unescape(br"\u12"), "\u{FFFD}12");
    }

    #[test]
    fn an_xml_document_is_not_changed_by_any_of_it() {
        let d = doc();
        assert_eq!(root(&d), d.index.root_element());
    }
}
