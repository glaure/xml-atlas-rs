//! What the grid needs of a TOML document (`docs/spec/data.md`, DATA-9). The tree follows the
//! layout of the file (DATA-7), so no node stands for an array of tables, and a table's
//! sub-tables are not under it: both are put together here from the headers.
//!
//! A header's name is read only when it differs from the one before, so that a file of many
//! `[[package]]` tables reads one name.

use std::borrow::Cow;
use std::collections::HashMap;

use xml_atlas_xml::{NodeId, NodeKind, ROOT, toml_key_segments};

use crate::Document;
use crate::tree::item_index;

/// What a header adds to a table: `[products.details]` is the key `details` of a product.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Sub {
    pub key: String,
    /// The header, for an array of tables its first.
    pub node: NodeId,
    /// For an array of tables, how many it has; else none.
    pub tables: Option<usize>,
}

/// The keys the headers add to one table, in file order.
#[derive(Default)]
struct Subs {
    list: Vec<Sub>,
    by_key: HashMap<String, usize>,
}

/// The names of headers, as their segments.
struct Names<'d> {
    doc: &'d Document,
    raw: &'d [u8],
    segments: Vec<Cow<'d, str>>,
}

/// The tables of the array of tables that the header `at` is one of, in file order, and what
/// other headers add to each. An array inside another (`[[fruit.variety]]`) is that of one
/// `[[fruit]]` only.
pub(crate) fn array_of(doc: &Document, at: NodeId) -> (Vec<NodeId>, HashMap<NodeId, Vec<Sub>>) {
    let mut names = Names::new(doc);
    let path = names.owned(at);
    let mut rows = Vec::new();
    let mut added: HashMap<NodeId, Subs> = HashMap::new();
    let mut found = false;
    for id in headers(doc) {
        let array = doc.index.node(id).kind == NodeKind::TableArray;
        let name = names.of(id);
        if array && name.len() < path.len() && starts(&path, name) {
            // The next table of an array around this one: its own arrays start anew.
            if found {
                break;
            }
            rows.clear();
            added.clear();
        } else if starts(name, &path) {
            if name.len() > path.len() {
                if let Some(&row) = rows.last() {
                    let rest = &name[path.len()..];
                    added.entry(row).or_default().add(rest, id, array);
                }
            } else if array {
                rows.push(id);
                found |= id == at;
            }
        }
    }
    let added = added.into_iter().map(|(row, subs)| (row, subs.list));
    (rows, added.collect())
}

/// The header `at` and the headers of the tables under it, in file order. Under a `[[table]]`
/// they are those up to the array's next one; a `[table]`'s may also stand before it.
pub(crate) fn family(doc: &Document, at: NodeId) -> Vec<NodeId> {
    let mut names = Names::new(doc);
    let path = names.owned(at);
    let item = doc.index.node(at).kind == NodeKind::TableArray;
    let mut family = Vec::new();
    let mut found = false;
    for id in headers(doc) {
        if id == at {
            found = true;
            family.push(id);
            continue;
        }
        let array = doc.index.node(id).kind == NodeKind::TableArray;
        let name = names.of(id);
        if array && name.len() < path.len() && starts(&path, name) {
            if found {
                break;
            }
            family.clear();
        } else if item && array && found && name.len() == path.len() && starts(name, &path) {
            break;
        } else if (found || !item) && name.len() > path.len() && starts(name, &path) {
            family.push(id);
        }
    }
    family
}

/// What other headers add to the table of the `[header]` `at`. They may stand before it.
pub(crate) fn under(doc: &Document, at: NodeId) -> Vec<Sub> {
    let mut names = Names::new(doc);
    let path = names.owned(at);
    let mut subs = Subs::default();
    let mut found = false;
    for id in headers(doc) {
        let array = doc.index.node(id).kind == NodeKind::TableArray;
        let name = names.of(id);
        found |= id == at;
        if array && name.len() < path.len() && starts(&path, name) {
            if found {
                break;
            }
            subs = Subs::default();
        } else if name.len() > path.len() && starts(name, &path) {
            subs.add(&name[path.len()..], id, array);
        }
    }
    subs.list
}

/// Where a value or a table is, as `fruit[1].variety[0].name`.
pub(crate) fn path(doc: &Document, id: NodeId) -> String {
    let idx = &doc.index;
    let mut parts = Vec::new();
    let mut at = id;
    while at != ROOT && !is_header(doc, at) {
        let n = idx.node(at);
        if n.head_len > 0 {
            parts.push(format!(".{}", key_name(&doc.src[n.name_span()])));
        } else {
            parts.push(format!("[{}]", item_index(doc, at)));
        }
        at = n.parent;
    }
    parts.reverse();
    let rest = parts.concat();
    match at {
        ROOT => rest.strip_prefix('.').unwrap_or(&rest).to_string(),
        header => header_path(doc, header, true) + &rest,
    }
}

/// Where the table of the header `at` is. Each array of tables on the way says which of its
/// tables; the header's own does only when `own` is set.
pub(crate) fn header_path(doc: &Document, at: NodeId, own: bool) -> String {
    let mut names = Names::new(doc);
    let path = names.owned(at);
    // How many tables the array at each length of the path has had, up to `at`.
    let mut counts = vec![0usize; path.len()];
    for id in headers(doc) {
        if doc.index.node(id).kind == NodeKind::TableArray {
            let name = names.of(id);
            if !name.is_empty() && starts(&path, name) {
                let last = name.len() - 1;
                counts[last] += 1;
                counts[last + 1..].fill(0);
            }
        }
        if id == at {
            break;
        }
    }
    let mut out = String::new();
    for (i, segment) in path.iter().enumerate() {
        if i > 0 {
            out.push('.');
        }
        out.push_str(&written(segment));
        if counts[i] > 0 && (own || i + 1 < path.len()) {
            out.push_str(&format!("[{}]", counts[i] - 1));
        }
    }
    out
}

/// A key as the grid names it, however the file writes it: `a . "b"` is `a.b`. A segment that
/// is not a bare key keeps quotes, so `"a.b"` stays apart from `a.b`.
pub(crate) fn key_name(raw: &[u8]) -> Cow<'_, str> {
    if raw.iter().all(|&b| is_bare(char::from(b)) || b == b'.') {
        return String::from_utf8_lossy(raw);
    }
    join(&toml_key_segments(raw)).into()
}

/// A number of TOML as a value, to sort by.
pub(crate) fn number(text: &str) -> f64 {
    let digits = text.replace('_', "");
    let radix = match digits.get(..2) {
        Some("0x") => 16,
        Some("0o") => 8,
        Some("0b") => 2,
        _ => return digits.parse().unwrap_or(f64::NAN),
    };
    u64::from_str_radix(&digits[2..], radix).map_or(f64::NAN, |n| n as f64)
}

impl Subs {
    /// Adds the header `node`, whose name goes on with `rest` after the table's.
    fn add(&mut self, rest: &[Cow<'_, str>], node: NodeId, array: bool) {
        // Under an array of tables added before, it belongs to a table of that array.
        for end in 1..rest.len() {
            let of = self.by_key.get(&join(&rest[..end]));
            if of.is_some_and(|&i| self.list[i].tables.is_some()) {
                return;
            }
        }
        let key = join(rest);
        if let Some(&i) = self.by_key.get(&key) {
            if let Some(n) = &mut self.list[i].tables {
                *n += 1;
            }
            return;
        }
        self.by_key.insert(key.clone(), self.list.len());
        self.list.push(Sub {
            key,
            node,
            tables: array.then_some(1),
        });
    }
}

impl<'d> Names<'d> {
    fn new(doc: &'d Document) -> Self {
        Self {
            doc,
            raw: &[],
            segments: Vec::new(),
        }
    }

    fn of(&mut self, header: NodeId) -> &[Cow<'d, str>] {
        let raw = &self.doc.src[self.doc.index.node(header).name_span()];
        if raw != self.raw {
            self.raw = raw;
            self.segments = toml_key_segments(raw);
        }
        &self.segments
    }

    fn owned(&mut self, header: NodeId) -> Vec<String> {
        self.of(header).iter().map(|s| s.to_string()).collect()
    }
}

fn headers(doc: &Document) -> impl Iterator<Item = NodeId> + '_ {
    doc.index.children(ROOT).filter(|&id| is_header(doc, id))
}

fn is_header(doc: &Document, id: NodeId) -> bool {
    matches!(
        doc.index.node(id).kind,
        NodeKind::Table | NodeKind::TableArray
    )
}

/// Whether `name` starts with all of `with`.
fn starts<A: AsRef<str>, B: AsRef<str>>(name: &[A], with: &[B]) -> bool {
    name.len() >= with.len() && name.iter().zip(with).all(|(a, b)| a.as_ref() == b.as_ref())
}

fn join<S: AsRef<str>>(segments: &[S]) -> String {
    let parts: Vec<_> = segments.iter().map(|s| written(s.as_ref())).collect();
    parts.join(".")
}

/// A segment of a key as a path names it: quoted when it is no bare key.
pub(crate) fn written(segment: &str) -> Cow<'_, str> {
    if !segment.is_empty() && segment.chars().all(is_bare) {
        segment.into()
    } else {
        format!("{segment:?}").into()
    }
}

fn is_bare(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}
