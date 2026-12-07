//! Structured edits of JSON and TOML documents (`docs/spec/data.md`, DATA-14): change a
//! value, rename a key or table, delete, duplicate and move.
//!
//! Each command looks at the document and returns a [`DataEdit`], one undo step that changes
//! only the bytes it is about (AGENTS.md, rule 7), and says where the thing it worked on is
//! afterwards. The document should have no syntax error: the ranges of a broken one cannot be
//! relied on.

use std::ops::Range;

use xml_atlas_xml::{
    Folded, MAX_NAME_LEN, Node, NodeId, NodeKind, ROOT, UTF8_BOM, index_json, index_toml,
    toml_string_text,
};

use crate::command::{CommandError, Direction};
use crate::tree::{item_index, json_unescape};
use crate::{DocKind, Document, Edit, StepName, grid_toml};

/// A string longer than this many bytes is edited in the text view, not in a field.
const FIELD_BYTES: usize = 10_000;

/// A change to a data document, and where things are after it.
#[derive(Clone, Debug)]
pub struct DataEdit {
    pub edit: Edit,
    /// Where the thing the command worked on starts afterwards; after a delete, what took
    /// its place.
    pub select: usize,
    /// What changed places: a range of the old source and where it starts now.
    moved: Vec<(Range<usize>, usize)>,
}

impl DataEdit {
    /// Where the byte at `at` of the old source is afterwards, so that open tree rows stay
    /// with their values.
    pub fn position_after(&self, at: usize) -> usize {
        match self.moved.iter().find(|(from, _)| from.contains(&at)) {
            Some((from, to)) => to + (at - from.start),
            None => self.edit.position_after(at),
        }
    }
}

/// What can be done with a node, for menus. Cheap enough for a frame: whether a `[[table]]`
/// has a neighbour is told only when it is moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allowed {
    pub value: bool,
    pub name: bool,
    pub delete: bool,
    pub duplicate: bool,
    pub up: bool,
    pub down: bool,
}

pub fn allowed(doc: &Document, id: NodeId) -> Allowed {
    let mut allowed = Allowed {
        value: has_value(doc, id),
        name: has_name(doc, id),
        ..Allowed::default()
    };
    let Ok(place) = place(doc, id) else {
        return allowed;
    };
    allowed.delete = true;
    let n = doc.index.node(id);
    match place {
        Place::Header => {
            let item = n.kind == NodeKind::TableArray;
            allowed.duplicate = item;
            allowed.up = item;
            allowed.down = item;
        }
        Place::Line | Place::Bracketed => {
            allowed.duplicate = doc.index.node(n.parent).kind == NodeKind::Array;
            let (before, after) = neighbours(doc, id);
            allowed.up = before.is_some();
            allowed.down = after.is_some();
        }
    }
    allowed
}

/// Whether `id` is a value [`set_value`] changes. Costs nothing, for every cell of a frame.
pub fn has_value(doc: &Document, id: NodeId) -> bool {
    scalar(doc, id).is_ok()
}

/// Whether `id` has a name [`rename`] changes; as cheap as [`has_value`].
pub fn has_name(doc: &Document, id: NodeId) -> bool {
    name_range(doc, id).is_ok()
}

/// The text a field shows to change the value of `id`: a string without its quotes and with
/// its escapes read, another value as written.
pub fn value_text(doc: &Document, id: NodeId) -> Result<String, CommandError> {
    let n = scalar(doc, id)?;
    let raw = &doc.src[value_range(n)];
    if n.kind != NodeKind::String {
        return Ok(String::from_utf8_lossy(raw).into_owned());
    }
    if raw.len() > FIELD_BYTES {
        return Err(CommandError::LongValue);
    }
    let text = string_value(doc.kind, raw);
    if text.contains(['\n', '\r']) {
        return Err(CommandError::LongValue);
    }
    Ok(text)
}

/// Changes a scalar to what was typed. A string stays a string: `typed` is its text. Another
/// value takes any literal of the format, `"text"` with its quotes included. `None` when
/// nothing would change.
pub fn set_value(
    doc: &Document,
    id: NodeId,
    typed: &str,
) -> Result<Option<DataEdit>, CommandError> {
    let n = scalar(doc, id)?;
    let range = value_range(n);
    let raw = &doc.src[range.clone()];
    let new = if n.kind == NodeKind::String {
        if string_value(doc.kind, raw) == typed {
            return Ok(None);
        }
        quoted(doc.kind, typed, raw.first() == Some(&b'\''))
    } else {
        let typed = typed.trim();
        if typed.as_bytes() == raw {
            return Ok(None);
        }
        if !is_literal(doc.kind, typed) {
            return Err(CommandError::BadValue(typed.to_owned()));
        }
        typed.to_owned()
    };
    let label = StepName::SetValue {
        name: label(doc, id),
    };
    Ok(Some(DataEdit {
        edit: Edit::new(label).replace(range, new),
        select: n.start as usize,
        moved: Vec::new(),
    }))
}

/// The text a field shows to rename `id`: a JSON key with its escapes read; a TOML key, or
/// the name in a header's brackets, as written.
pub fn name_text(doc: &Document, id: NodeId) -> Result<String, CommandError> {
    let range = name_range(doc, id)?;
    let raw = &doc.src[range];
    Ok(match doc.kind {
        DocKind::Toml => String::from_utf8_lossy(raw).into_owned(),
        _ => json_unescape(raw),
    })
}

/// Renames a key, or in TOML a table's header: only the row named, not the headers or dotted
/// keys that go through it. A TOML name that is no key is quoted. `None` when nothing would
/// change.
pub fn rename(doc: &Document, id: NodeId, typed: &str) -> Result<Option<DataEdit>, CommandError> {
    let range = name_range(doc, id)?;
    let old = name_text(doc, id)?;
    let toml = doc.kind == DocKind::Toml;
    let typed = if toml { typed.trim() } else { typed };
    if typed == old {
        return Ok(None);
    }
    let new = if !toml {
        escaped(typed)
    } else if is_key(typed) {
        typed.to_owned()
    } else if typed.is_empty() {
        return Err(CommandError::BadName(String::new()));
    } else {
        quoted(DocKind::Toml, typed, false)
    };
    if new.len() > MAX_NAME_LEN {
        return Err(CommandError::BadName(typed.to_owned()));
    }
    let taken = if toml {
        // What TOML allows to be defined twice depends on the whole file: read it with the
        // new name.
        let mut changed = doc.src.to_vec();
        changed.splice(range.clone(), new.bytes());
        index_toml(&changed).error.is_some()
    } else {
        let parent = doc.index.node(id).parent;
        doc.index
            .children(parent)
            .any(|c| c != id && json_unescape(&doc.src[doc.index.node(c).name_span()]) == typed)
    };
    if taken {
        return Err(CommandError::NameTaken(typed.to_owned()));
    }
    let label = StepName::RenameKey {
        from: old,
        to: typed.to_owned(),
    };
    Ok(Some(DataEdit {
        edit: Edit::new(label).replace(range, new),
        select: doc.index.node(id).start as usize,
        moved: Vec::new(),
    }))
}

/// Removes a member or an item with its comma, a TOML key's line with its comment, or a TOML
/// table with its keys and the tables under it.
pub fn delete(doc: &Document, id: NodeId) -> Result<DataEdit, CommandError> {
    let place = place(doc, id)?;
    let label = StepName::DeleteValue {
        name: label(doc, id),
    };
    let n = *doc.index.node(id);
    let src = &doc.src;
    let (edit, next) = match place {
        Place::Header => {
            let family = grid_toml::family(doc, id);
            let mut edit = Edit::new(label);
            for range in blocks(doc, &family, false) {
                edit = edit.replace(with_blank_lines(src, range), "");
            }
            let headers = || {
                doc.index
                    .children(ROOT)
                    .filter(|&h| is_header(doc, h) && family.binary_search(&h).is_err())
            };
            let next = headers()
                .find(|&h| h > id)
                .or_else(|| headers().take_while(|&h| h < id).last());
            (edit, next)
        }
        Place::Line => {
            let (before, after) = neighbours(doc, id);
            let lines = line_start(src, n.start as usize)..next_line(src, n.end as usize);
            (Edit::new(label).replace(lines, ""), after.or(before))
        }
        Place::Bracketed => {
            let (before, after) = neighbours(doc, id);
            let edit = delete_between_brackets(doc, id, label, before, after);
            (edit, after.or(before))
        }
    };
    // With nothing beside it, the selection goes to what held it.
    let next = next.unwrap_or(n.parent);
    let select = edit.position_after(doc.index.node(next).start as usize);
    Ok(DataEdit {
        edit,
        select,
        moved: Vec::new(),
    })
}

/// Puts a copy of an array's item, or of a TOML `[[table]]` with the tables under it, right
/// after it. A key cannot be copied: it would be used twice.
pub fn duplicate(doc: &Document, id: NodeId) -> Result<DataEdit, CommandError> {
    let place = place(doc, id)?;
    let n = *doc.index.node(id);
    let src = &doc.src;
    let label = StepName::DuplicateValue {
        name: label(doc, id),
    };
    let (at, separator, copied, offset) = match place {
        Place::Header if n.kind == NodeKind::TableArray => {
            let range = one_block(doc, id)?;
            let blank =
                is_blank_before(src, range.start) || is_blank_line(src, next_line(src, range.end));
            let newline = doc.newline();
            let separator = if blank {
                [newline, newline].concat()
            } else {
                newline.to_vec()
            };
            let offset = n.start as usize - range.start;
            (range.end, separator, src[range].to_vec(), offset)
        }
        Place::Bracketed if doc.index.node(n.parent).kind == NodeKind::Array => {
            let separator = [b",".as_slice(), &separator(doc, id)].concat();
            (n.end as usize, separator, src[n.span()].to_vec(), 0)
        }
        _ => return Err(CommandError::OnlyItems),
    };
    let select = at + separator.len() + offset;
    let bytes = [separator, copied].concat();
    Ok(DataEdit {
        edit: Edit::new(label).replace(at..at, bytes),
        select,
        moved: Vec::new(),
    })
}

/// Swaps a member, item or key line with its neighbour, or a TOML `[[table]]` with the one
/// before or after it in the same array, each with the tables under it. What lies between the
/// two stays where it is.
pub fn move_value(
    doc: &Document,
    id: NodeId,
    direction: Direction,
) -> Result<DataEdit, CommandError> {
    let place = place(doc, id)?;
    let n = *doc.index.node(id);
    let src = &doc.src;
    let name = label(doc, id);
    let other = match place {
        Place::Header if n.kind == NodeKind::TableArray => {
            let (rows, _) = grid_toml::array_of(doc, id);
            let at = rows.iter().position(|&r| r == id).unwrap_or_default();
            match direction {
                Direction::Up => at.checked_sub(1).map(|i| rows[i]),
                Direction::Down => rows.get(at + 1).copied(),
            }
        }
        Place::Header => return Err(CommandError::OnlyItems),
        Place::Line | Place::Bracketed => {
            let (before, after) = neighbours(doc, id);
            match direction {
                Direction::Up => before,
                Direction::Down => after,
            }
        }
    };
    let other = other.ok_or_else(|| CommandError::NoNeighbour(name.clone()))?;
    let (first, second) = match direction {
        Direction::Up => (other, id),
        Direction::Down => (id, other),
    };
    let label = match direction {
        Direction::Up => StepName::MoveValueUp { name },
        Direction::Down => StepName::MoveValueDown { name },
    };
    // The two ranges, and the comments that go with them.
    let (a, b, comments) = match place {
        Place::Header => (one_block(doc, first)?, one_block(doc, second)?, None),
        _ => {
            let comments = (doc.kind == DocKind::Toml)
                .then(|| {
                    Some((
                        line_comment(src, doc.index.node(first))?,
                        line_comment(src, doc.index.node(second))?,
                    ))
                })
                .flatten()
                .filter(|(x, y)| !x.is_empty() || !y.is_empty());
            (
                doc.index.node(first).span(),
                doc.index.node(second).span(),
                comments,
            )
        }
    };
    let mut edit = Edit::new(label)
        .replace(a.clone(), src[b.clone()].to_vec())
        .replace(b.clone(), src[a.clone()].to_vec());
    let mut grown = b.len() as isize - a.len() as isize;
    if let Some((x, y)) = comments {
        grown += y.len() as isize - x.len() as isize;
        edit = edit
            .replace(x.clone(), src[y.clone()].to_vec())
            .replace(y, src[x].to_vec());
    }
    // Where the first of the two, and so the second, starts afterwards.
    let moved = vec![
        (a.clone(), (b.start as isize + grown) as usize),
        (b.clone(), a.start),
    ];
    let mut out = DataEdit {
        edit,
        select: 0,
        moved,
    };
    out.select = out.position_after(n.start as usize);
    Ok(out)
}

/// Where a node stands, which says how it is taken out or moved.
#[derive(Clone, Copy)]
enum Place {
    /// A TOML `[table]` or `[[table]]`.
    Header,
    /// A TOML key-value line.
    Line,
    /// A member or item between brackets or braces.
    Bracketed,
}

fn place(doc: &Document, id: NodeId) -> Result<Place, CommandError> {
    if id == ROOT {
        return Err(CommandError::TopValue);
    }
    if is_header(doc, id) {
        return Ok(Place::Header);
    }
    let parent = doc.index.node(id).parent;
    let toml = doc.kind == DocKind::Toml;
    match doc.index.node(parent).kind {
        NodeKind::Object | NodeKind::Array => Ok(Place::Bracketed),
        NodeKind::Document if !toml => Err(CommandError::TopValue),
        _ => Ok(Place::Line),
    }
}

fn is_header(doc: &Document, id: NodeId) -> bool {
    matches!(
        doc.index.node(id).kind,
        NodeKind::Table | NodeKind::TableArray
    )
}

fn scalar(doc: &Document, id: NodeId) -> Result<&Node, CommandError> {
    let n = doc.index.node(id);
    match n.kind {
        NodeKind::String
        | NodeKind::Number
        | NodeKind::True
        | NodeKind::False
        | NodeKind::Null
        | NodeKind::DateTime => Ok(n),
        _ => Err(CommandError::NotScalar),
    }
}

fn value_range(n: &Node) -> Range<usize> {
    n.start as usize + n.head_len as usize..n.end as usize
}

/// The bytes a rename replaces.
fn name_range(doc: &Document, id: NodeId) -> Result<Range<usize>, CommandError> {
    let n = doc.index.node(id);
    let keyed = match doc.kind {
        DocKind::Toml => is_header(doc, id) || n.folded == Folded::Bare,
        _ => n.head_len > 0,
    };
    if id == ROOT || !keyed {
        return Err(CommandError::NoName);
    }
    let mut range = n.name_span();
    if is_header(doc, id) {
        // `[ a ]`: the spaces inside the brackets stay.
        let raw = &doc.src[range.clone()];
        let before = raw.len() - raw.trim_ascii_start().len();
        range = range.start + before..range.start + before + raw.trim_ascii().len();
    }
    Ok(range)
}

/// What an undo step calls a node: its key, `[2]` for an item, a header with its brackets.
fn label(doc: &Document, id: NodeId) -> String {
    let n = doc.index.node(id);
    match n.kind {
        NodeKind::Table => format!("[{}]", name_text(doc, id).unwrap_or_default()),
        NodeKind::TableArray => format!("[[{}]]", name_text(doc, id).unwrap_or_default()),
        _ => name_text(doc, id).unwrap_or_else(|_| format!("[{}]", item_index(doc, id))),
    }
}

fn string_value(kind: DocKind, raw: &[u8]) -> String {
    if kind == DocKind::Toml {
        return toml_string_text(raw);
    }
    let inner = raw.strip_prefix(b"\"").unwrap_or(raw);
    json_unescape(inner.strip_suffix(b"\"").unwrap_or(inner))
}

/// A string as the format writes it. TOML keeps a `'literal'` one when the text allows it.
fn quoted(kind: DocKind, text: &str, literal: bool) -> String {
    let plain = |c: char| c != '\'' && (c == '\t' || !c.is_control());
    if kind == DocKind::Toml && literal && text.chars().all(plain) {
        return format!("'{text}'");
    }
    format!("\"{}\"", escaped(text))
}

/// The escapes JSON and TOML's basic strings share.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c < ' ' || c == '\u{7f}' => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

/// Whether `text` is one scalar of the format and nothing more.
fn is_literal(kind: DocKind, text: &str) -> bool {
    let (index, start) = match kind {
        DocKind::Toml => (index_toml(format!("v = {text}").as_bytes()), 4),
        _ => (index_json(text.as_bytes()), 0),
    };
    index.error.is_none() && index.len() == 2 && {
        let n = index.node(1);
        !n.kind.is_container()
            && n.start as usize + n.head_len as usize == start
            && n.end as usize == start + text.len()
    }
}

/// Whether `text` is a TOML key, dotted or not, as it stands.
fn is_key(text: &str) -> bool {
    let index = index_toml(format!("{text} = 1").as_bytes());
    index.error.is_none() && index.len() == 2 && index.node(1).name_len as usize == text.len()
}

/// The member or item before and after `id`. Between TOML key lines a header is neither.
fn neighbours(doc: &Document, id: NodeId) -> (Option<NodeId>, Option<NodeId>) {
    let idx = &doc.index;
    let parent = idx.node(id).parent;
    let before = match idx.child_elements(&doc.src, parent) {
        Some(list) => {
            let at = list.ids.binary_search(&id).unwrap_or_default();
            at.checked_sub(1).map(|i| list.ids[i])
        }
        None => idx.children(parent).take_while(|&c| c != id).last(),
    };
    let keep = |c: &NodeId| !is_header(doc, *c);
    (before.filter(keep), idx.next_sibling(id).filter(keep))
}

/// Takes out a member or item. A TOML array may be written over lines with comments: an item
/// on lines of its own goes with them.
fn delete_between_brackets(
    doc: &Document,
    id: NodeId,
    label: StepName,
    before: Option<NodeId>,
    after: Option<NodeId>,
) -> Edit {
    let src = &doc.src;
    let n = doc.index.node(id);
    let (start, end) = (n.start as usize, n.end as usize);
    let edit = Edit::new(label);
    // The node, the comma after it and the spaces up to what comes next on the line.
    let comma = skip_space(src, end);
    let with_comma = if src.get(comma) == Some(&b',') {
        start..skip_space(src, comma + 1)
    } else {
        start..end
    };
    if doc.kind == DocKind::Toml && starts_line(src, start) {
        let rest = skip_space(src, with_comma.end);
        if matches!(src.get(rest), Some(b'#' | b'\r' | b'\n')) {
            return edit.replace(line_start(src, start)..next_line(src, rest), "");
        }
    }
    let comment = |gap: Range<usize>| src[gap].contains(&b'#');
    match (before, after) {
        (_, Some(after)) => {
            let after = doc.index.node(after).start as usize;
            if comment(end..after) {
                edit.replace(with_comma, "")
            } else {
                edit.replace(start..after, "")
            }
        }
        (Some(before), None) => {
            let before = doc.index.node(before).end as usize;
            if comment(before..start) {
                // Keep the comment: only the comma before it and the item go.
                let at = before + comma_in(&src[before..start]);
                edit.replace(at..at + 1, "").replace(start..end, "")
            } else {
                edit.replace(before..end, "")
            }
        }
        (None, None) => {
            let parent = doc.index.node(n.parent);
            let inside = value_range(parent).start + 1..parent.end as usize - 1;
            if comment(inside.start..start) || comment(end..inside.end) {
                edit.replace(with_comma, "")
            } else {
                edit.replace(inside, "")
            }
        }
    }
}

/// Where the comma is in the white space and comments between two values.
fn comma_in(gap: &[u8]) -> usize {
    let mut comment = false;
    for (i, &b) in gap.iter().enumerate() {
        match b {
            b'#' => comment = true,
            b'\n' => comment = false,
            b',' if !comment => return i,
            _ => {}
        }
    }
    0
}

/// What goes between a copied item's comma and the copy: a new line with the item's
/// indentation when it stands on one, else the space its neighbours have.
fn separator(doc: &Document, id: NodeId) -> Vec<u8> {
    let src = &doc.src;
    let start = doc.index.node(id).start as usize;
    if starts_line(src, start) {
        let indent = &src[line_start(src, start)..start];
        return [doc.newline(), indent].concat();
    }
    let space = |from: NodeId, to: NodeId| {
        let gap = &src[doc.index.node(from).end as usize..doc.index.node(to).start as usize];
        let after = gap.strip_prefix(b",")?;
        after.iter().all(|&b| b == b' ').then(|| after.to_vec())
    };
    let (before, after) = neighbours(doc, id);
    before
        .and_then(|b| space(b, id))
        .or_else(|| after.and_then(|a| space(id, a)))
        .unwrap_or_else(|| b" ".to_vec())
}

/// The comment at the end of the line of a node that starts its line, with the spaces before
/// it: empty at the place one would go. `None` for a node that shares its line.
fn line_comment(src: &[u8], n: &Node) -> Option<Range<usize>> {
    if !starts_line(src, n.start as usize) {
        return None;
    }
    let end = n.end as usize;
    let comma = skip_space(src, end);
    let from = if src.get(comma) == Some(&b',') {
        comma + 1
    } else {
        end
    };
    match src.get(skip_space(src, from)) {
        Some(b'#') => Some(from..content_end(src, from)),
        None | Some(b'\r' | b'\n') => Some(from..from),
        Some(_) => None,
    }
}

/// The lines of each of the headers: the comment right above it, the header and its keys.
/// Those with nothing but empty lines between are one; with `comments`, comment lines between
/// them join them too.
fn blocks(doc: &Document, headers: &[NodeId], comments: bool) -> Vec<Range<usize>> {
    let src = &doc.src;
    let mut out: Vec<Range<usize>> = Vec::new();
    for &header in headers {
        let n = doc.index.node(header);
        let first = line_start(src, n.start as usize);
        let mut start = first;
        while let Some(above) = line_above(src, start) {
            if src.get(skip_space(src, above)) != Some(&b'#') {
                break;
            }
            start = above;
        }
        // A comment at the very top is the file's, not the table's.
        if line_above(src, start).is_none() {
            start = first;
        }
        let end = content_end(src, n.end as usize);
        let joins = |last: &Range<usize>| {
            src[last.end..start].split(|&b| b == b'\n').all(|line| {
                let line = line.trim_ascii();
                line.is_empty() || (comments && line.starts_with(b"#"))
            })
        };
        match out.last_mut() {
            Some(last) if joins(last) => last.end = end,
            _ => out.push(start..end),
        }
    }
    out
}

/// The lines of a table and the tables under it, which must stand together.
fn one_block(doc: &Document, header: NodeId) -> Result<Range<usize>, CommandError> {
    let mut found = blocks(doc, &grid_toml::family(doc, header), true);
    match (found.pop(), found.is_empty()) {
        (Some(range), true) => Ok(range),
        _ => Err(CommandError::SpreadTable(label(doc, header))),
    }
}

/// A block to delete: with its line ending and the empty lines after it; at the end of the
/// file, the empty lines before it instead.
fn with_blank_lines(src: &[u8], block: Range<usize>) -> Range<usize> {
    let mut end = next_line(src, block.end);
    while end < src.len() && is_blank_line(src, end) {
        end = next_line(src, end);
    }
    let mut start = block.start;
    if end == src.len() {
        while is_blank_before(src, start) {
            start = line_above(src, start).unwrap_or(start);
        }
    }
    start..end
}

/// Where the line that holds `at` starts; the byte order mark is before the first line.
fn line_start(src: &[u8], at: usize) -> usize {
    let first = if src.starts_with(UTF8_BOM) {
        UTF8_BOM.len()
    } else {
        0
    };
    memchr::memrchr(b'\n', &src[..at]).map_or(first, |i| i + 1)
}

/// Where the line before the one starting at `start` starts.
fn line_above(src: &[u8], start: usize) -> Option<usize> {
    (start > 0 && src[start - 1] == b'\n').then(|| line_start(src, start - 1))
}

/// Where the line that holds `at` ends, before its line ending.
fn content_end(src: &[u8], at: usize) -> usize {
    let end = memchr::memchr(b'\n', &src[at..]).map_or(src.len(), |i| at + i);
    if end > at && src[end - 1] == b'\r' {
        end - 1
    } else {
        end
    }
}

fn next_line(src: &[u8], at: usize) -> usize {
    memchr::memchr(b'\n', &src[at..]).map_or(src.len(), |i| at + i + 1)
}

fn is_blank_line(src: &[u8], start: usize) -> bool {
    start < src.len() && src[start..content_end(src, start)].trim_ascii().is_empty()
}

fn is_blank_before(src: &[u8], start: usize) -> bool {
    line_above(src, start).is_some_and(|above| is_blank_line(src, above))
}

/// Whether only spaces come before `at` on its line.
fn starts_line(src: &[u8], at: usize) -> bool {
    src[line_start(src, at)..at].trim_ascii().is_empty()
}

fn skip_space(src: &[u8], mut at: usize) -> usize {
    while matches!(src.get(at), Some(b' ' | b'\t')) {
        at += 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use xml_atlas_xml::NodeKind;

    use super::*;

    fn json(src: &str) -> Document {
        Document::from_bytes_as(DocKind::Json, src.as_bytes().to_vec())
    }

    fn toml(src: &str) -> Document {
        Document::from_bytes_as(DocKind::Toml, src.as_bytes().to_vec())
    }

    /// The node whose text starts with `from`, at its first place; `skip` takes a later one.
    fn at(doc: &Document, from: &str, skip: usize) -> NodeId {
        let start = String::from_utf8_lossy(&doc.src)
            .match_indices(from)
            .nth(skip)
            .unwrap_or_else(|| panic!("no {from}"))
            .0 as u64;
        (1..doc.index.len() as NodeId)
            .find(|&id| doc.index.node(id).start == start)
            .unwrap_or_else(|| panic!("no node at {from}"))
    }

    /// The text after the edit; checks that it reads without error, that the selection is
    /// at a node, and that undo restores the old text.
    fn apply(doc: &mut Document, change: DataEdit) -> (String, String) {
        let before = doc.src.to_vec();
        let select = change.select;
        doc.apply(change.edit).unwrap();
        assert!(doc.index.error.is_none(), "{:?}", doc.index.error);
        let after = String::from_utf8(doc.src.to_vec()).unwrap();
        let rest = after[select..].lines().next().unwrap_or("").to_string();
        doc.undo();
        assert_eq!(*doc.src, before);
        (after, rest)
    }

    const JSON: &str = "\u{feff}{\r\n  \"name\": \"Gr\\u00fc\u{df}e\",\r\n  \"n\": 1.50,\r\n  \"tags\": [\r\n    \"a\",\r\n    \"b\"\r\n  ],\r\n  \"one\": [1,2]\r\n}\r\n";

    fn with(src: &str, from: &str, to: &str) -> String {
        assert_eq!(src.matches(from).count(), 1, "{from}");
        src.replace(from, to)
    }

    #[test]
    fn a_json_string_stays_a_string_and_keeps_its_escapes_when_unchanged() {
        let mut d = json(JSON);
        let name = at(&d, "\"name\"", 0);
        assert_eq!(value_text(&d, name).unwrap(), "Gr\u{fc}\u{df}e");
        assert!(set_value(&d, name, "Gr\u{fc}\u{df}e").unwrap().is_none());
        let change = set_value(&d, name, "say \"7\"\\\t\u{e4}").unwrap().unwrap();
        let (after, _) = apply(&mut d, change);
        assert_eq!(
            after,
            with(
                JSON,
                "\"Gr\\u00fc\u{df}e\"",
                "\"say \\\"7\\\"\\\\\\t\u{e4}\""
            )
        );
        // Digits stay a string.
        let change = set_value(&d, name, "7").unwrap().unwrap();
        assert!(apply(&mut d, change).0.contains("\"name\": \"7\","));
    }

    #[test]
    fn another_value_takes_any_literal_and_refuses_what_is_none() {
        let mut d = json(JSON);
        let n = at(&d, "\"n\"", 0);
        assert!(set_value(&d, n, " 1.50 ").unwrap().is_none());
        for typed in ["null", "true", "-2e3", "\"text\""] {
            let change = set_value(&d, n, typed).unwrap().unwrap();
            let (after, _) = apply(&mut d, change);
            assert_eq!(after, with(JSON, "1.50", typed));
        }
        for typed in ["", "1,2", "[1]", "{}", "yes", "1 2", "\"open"] {
            assert_eq!(
                set_value(&d, n, typed).unwrap_err(),
                CommandError::BadValue(typed.trim().into()),
                "{typed}"
            );
        }
        let tags = at(&d, "\"tags\"", 0);
        assert_eq!(
            set_value(&d, tags, "1").unwrap_err(),
            CommandError::NotScalar
        );
        let long = json("{\"a\": \"one\\ntwo\"}");
        assert_eq!(
            value_text(&long, at(&long, "\"a\"", 0)).unwrap_err(),
            CommandError::LongValue
        );
    }

    #[test]
    fn toml_values_keep_their_quotes_where_they_can() {
        let src = "a = 'C:\\x' # path\r\nb = \"\u{e4}\"\r\nc = 1979-05-27\r\n";
        let mut d = toml(src);
        let a = at(&d, "a =", 0);
        assert_eq!(value_text(&d, a).unwrap(), "C:\\x");
        let change = set_value(&d, a, "D:\\y").unwrap().unwrap();
        assert_eq!(apply(&mut d, change).0, with(src, "'C:\\x'", "'D:\\y'"));
        let change = set_value(&d, a, "it's\\").unwrap().unwrap();
        assert_eq!(
            apply(&mut d, change).0,
            with(src, "'C:\\x'", "\"it's\\\\\"")
        );
        let c = at(&d, "c =", 0);
        let change = set_value(&d, c, "0x10").unwrap().unwrap();
        assert_eq!(apply(&mut d, change).0, with(src, "1979-05-27", "0x10"));
        for typed in ["1 # no", "yes", "1\nd = 2", "[1]", "{a = 1}"] {
            assert!(set_value(&d, c, typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn a_json_key_is_renamed_unless_the_object_has_it() {
        let mut d = json(JSON);
        let n = at(&d, "\"n\"", 0);
        let change = rename(&d, n, "L\u{e4}nge \"x\"").unwrap().unwrap();
        let (after, selected) = apply(&mut d, change);
        assert_eq!(after, with(JSON, "\"n\"", "\"L\u{e4}nge \\\"x\\\"\""));
        assert!(selected.starts_with("\"L\u{e4}nge"));
        assert!(rename(&d, n, "n").unwrap().is_none());
        assert_eq!(
            rename(&d, n, "tags").unwrap_err(),
            CommandError::NameTaken("tags".into())
        );
        let item = at(&d, "\"a\"", 0);
        assert_eq!(rename(&d, item, "x").unwrap_err(), CommandError::NoName);
    }

    #[test]
    fn a_toml_name_is_quoted_as_needed_and_only_its_row_changes() {
        let src = "[ server ]\nport = 1\nhost.name = \"x\"\n\n[server.limits]\nmax = 2\n";
        let mut d = toml(src);
        let server = at(&d, "[ server ]", 0);
        assert_eq!(name_text(&d, server).unwrap(), "server");
        let change = rename(&d, server, "back end").unwrap().unwrap();
        assert_eq!(
            apply(&mut d, change).0,
            with(src, "[ server ]", "[ \"back end\" ]")
        );
        let port = at(&d, "port", 0);
        let change = rename(&d, port, "net.port").unwrap().unwrap();
        assert_eq!(apply(&mut d, change).0, with(src, "port", "net.port"));
        assert_eq!(
            rename(&d, port, "host").unwrap_err(),
            CommandError::NameTaken("host".into())
        );
        assert_eq!(
            rename(&d, server, "server.limits").unwrap_err(),
            CommandError::NameTaken("server.limits".into())
        );
        assert!(rename(&d, port, "").is_err());
    }

    #[test]
    fn a_json_member_goes_with_its_comma() {
        let mut d = json(JSON);
        // A member in the middle, the last one, an item, the only item, the first of a line.
        for (from, gone, to, selected) in [
            ("\"n\"", "\"n\": 1.50,\r\n  ", "", "\"tags\""),
            ("\"one\"", ",\r\n  \"one\": [1,2]", "", "\"tags\""),
            ("\"b\"", ",\r\n    \"b\"", "", "\"a\""),
            ("1,2", "[1,2]", "[2]", "2]"),
        ] {
            let change = delete(&d, at(&d, from, 0)).unwrap();
            let (after, rest) = apply(&mut d, change);
            assert_eq!(after, with(JSON, gone, to), "{from}");
            assert!(rest.starts_with(selected), "{from}: {rest}");
        }
        let mut one = json("{\"a\": [ 1 ]}");
        let change = delete(&one, at(&one, "1", 0)).unwrap();
        assert_eq!(apply(&mut one, change).0, "{\"a\": []}");
        assert_eq!(
            delete(&one, at(&one, "{", 0)).unwrap_err(),
            CommandError::TopValue
        );
    }

    const LIST: &str = "a = [\r\n  1, # one\r\n  # about two\r\n  2, # two\r\n  3 # three\r\n] # all\r\nb = { x = 1, y = 2 }\r\n";

    #[test]
    fn a_toml_line_or_item_goes_with_its_comment() {
        let mut d = toml(LIST);
        for (from, skip, gone) in [
            ("1, #", 0, "  1, # one\r\n"),
            ("2, #", 0, "  2, # two\r\n"),
            ("3 #", 0, "  3 # three\r\n"),
            ("x =", 0, "x = 1, "),
            ("y =", 0, ", y = 2"),
        ] {
            let change = delete(&d, at(&d, from, skip)).unwrap();
            assert_eq!(apply(&mut d, change).0, with(LIST, gone, ""), "{from}");
        }
        let change = delete(&d, at(&d, "b =", 0)).unwrap();
        assert_eq!(
            apply(&mut d, change).0,
            with(LIST, "b = { x = 1, y = 2 }\r\n", "")
        );
        let change = delete(&d, at(&d, "a =", 0)).unwrap();
        assert_eq!(apply(&mut d, change).0, "b = { x = 1, y = 2 }\r\n");
    }

    #[test]
    fn an_item_is_copied_with_the_spacing_around_it() {
        let mut d = json(JSON);
        let change = duplicate(&d, at(&d, "\"a\"", 0)).unwrap();
        let (after, rest) = apply(&mut d, change);
        assert_eq!(after, with(JSON, "\"a\",", "\"a\",\r\n    \"a\","));
        assert!(rest.starts_with("\"a\""));
        let change = duplicate(&d, at(&d, "1,2", 0)).unwrap();
        assert_eq!(apply(&mut d, change).0, with(JSON, "[1,2]", "[1,1,2]"));
        assert_eq!(
            duplicate(&d, at(&d, "\"n\"", 0)).unwrap_err(),
            CommandError::OnlyItems
        );
        let mut one = json("[\"\u{e4}\"]");
        let change = duplicate(&one, at(&one, "\"", 0)).unwrap();
        assert_eq!(apply(&mut one, change).0, "[\"\u{e4}\", \"\u{e4}\"]");
    }

    #[test]
    fn members_items_and_lines_swap_with_their_neighbours() {
        let mut d = json(JSON);
        let n = at(&d, "\"n\"", 0);
        let change = move_value(&d, n, Direction::Down).unwrap();
        let (after, rest) = apply(&mut d, change);
        assert_eq!(
            after,
            with(
                JSON,
                "\"n\": 1.50,\r\n  \"tags\": [\r\n    \"a\",\r\n    \"b\"\r\n  ]",
                "\"tags\": [\r\n    \"a\",\r\n    \"b\"\r\n  ],\r\n  \"n\": 1.50"
            )
        );
        assert_eq!(rest, "\"n\": 1.50,");
        assert_eq!(
            move_value(&d, at(&d, "\"a\"", 0), Direction::Up).unwrap_err(),
            CommandError::NoNeighbour("[0]".into())
        );
        // A comment at the end of a line goes with its item or key.
        let mut t = toml(LIST);
        let change = move_value(&t, at(&t, "3 #", 0), Direction::Up).unwrap();
        let (after, rest) = apply(&mut t, change);
        assert_eq!(
            after,
            with(LIST, "2, # two\r\n  3 # three", "3, # three\r\n  2 # two")
        );
        assert_eq!(rest, "3, # three");
        let mut keys = toml("aa = 1 # first\nb = 22\n[t]\nc = 3\n");
        let change = move_value(&keys, at(&keys, "aa", 0), Direction::Down).unwrap();
        let (after, rest) = apply(&mut keys, change);
        assert_eq!(after, "b = 22\naa = 1 # first\n[t]\nc = 3\n");
        assert_eq!(rest, "aa = 1 # first");
        assert!(move_value(&keys, at(&keys, "b =", 0), Direction::Down).is_err());
    }

    const TABLES: &str = "# the list\r\n\r\n# first\r\n[[item]]\r\nname = \"\u{e4}\" # a\r\n\r\n[item.size]\r\ncm = 1\r\n\r\n[[item]]\r\nname = \"b\"\r\n\r\n[server]\r\nport = 1\r\n\r\n[server.limits]\r\nmax = 2\r\n";

    #[test]
    fn a_table_goes_with_its_keys_and_the_tables_under_it() {
        let mut d = toml(TABLES);
        let change = delete(&d, at(&d, "[[item]]", 0)).unwrap();
        let (after, rest) = apply(&mut d, change);
        assert_eq!(
            after,
            with(
                TABLES,
                "# first\r\n[[item]]\r\nname = \"\u{e4}\" # a\r\n\r\n[item.size]\r\ncm = 1\r\n\r\n",
                ""
            )
        );
        assert_eq!(rest, "[[item]]");
        let change = delete(&d, at(&d, "[server]", 0)).unwrap();
        let (after, _) = apply(&mut d, change);
        assert_eq!(
            after,
            with(
                TABLES,
                "\r\n[server]\r\nport = 1\r\n\r\n[server.limits]\r\nmax = 2\r\n",
                ""
            )
        );
        // A comment at the top of the file is not the first table's.
        let mut top = toml("# the shop\n[a]\nx = 1\n[b]\n");
        let change = delete(&top, at(&top, "[a]", 0)).unwrap();
        assert_eq!(apply(&mut top, change).0, "# the shop\n[b]\n");
    }

    #[test]
    fn array_tables_move_and_copy_with_what_is_under_them() {
        let mut d = toml(TABLES);
        let second = at(&d, "[[item]]", 1);
        let change = move_value(&d, second, Direction::Up).unwrap();
        let (after, rest) = apply(&mut d, change);
        let first = "# first\r\n[[item]]\r\nname = \"\u{e4}\" # a\r\n\r\n[item.size]\r\ncm = 1";
        let two = "[[item]]\r\nname = \"b\"";
        assert_eq!(
            after,
            with(
                TABLES,
                &format!("{first}\r\n\r\n{two}"),
                &format!("{two}\r\n\r\n{first}")
            )
        );
        assert_eq!(rest, "[[item]]");
        assert!(after[..after.find("# first").unwrap()].contains("name = \"b\""));
        let change = duplicate(&d, at(&d, "[[item]]", 0)).unwrap();
        let (after, rest) = apply(&mut d, change);
        assert_eq!(
            after,
            with(TABLES, first, &format!("{first}\r\n\r\n{first}"))
        );
        assert_eq!(rest, "[[item]]");
        assert_eq!(
            move_value(&d, second, Direction::Down).unwrap_err(),
            CommandError::NoNeighbour("[[item]]".into())
        );
        let server = at(&d, "[server]", 0);
        assert_eq!(duplicate(&d, server).unwrap_err(), CommandError::OnlyItems);
        assert_eq!(
            move_value(&d, server, Direction::Up).unwrap_err(),
            CommandError::OnlyItems
        );
        assert_eq!(d.index.node(server).kind, NodeKind::Table);
    }

    #[test]
    fn a_table_spread_over_the_file_is_not_moved() {
        let d = toml("[[a]]\n[b]\n[a.c]\n[[a]]\n");
        assert_eq!(
            move_value(&d, at(&d, "[[a]]", 0), Direction::Down).unwrap_err(),
            CommandError::SpreadTable("[[a]]".into())
        );
        // Deleting it takes both places.
        let mut d = d;
        let change = delete(&d, at(&d, "[[a]]", 0)).unwrap();
        assert_eq!(apply(&mut d, change).0, "[b]\n[[a]]\n");
    }
}
