//! Compares two JSON or two TOML documents as trees of values (`docs/spec/data.md`, DATA-19,
//! DATA-20 and DATA-23). JSON's tree is its index; TOML's is put together in `diff_toml`. The
//! pairing is one, over [`Values`].
//!
//! Every value gets a hash of its normalized content, children before parents, so equal
//! subtrees are found without looking inside them. An object's hash does not depend on the
//! order of its members, and a string's hash is of its text with the escapes read. The
//! members of two objects whose hashes differ are paired by key; the items of two arrays by
//! DIFF-3's two steps. Nothing recurses.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hasher;
use std::ops::Range;

use xml_atlas_xml::{NodeId, NodeKind, ROOT};

use crate::Document;
use crate::diff::{
    Change, Comparison, DiffOptions, Difference, Fingerprint, Part, Place, Side, lcs, shorten,
};
use crate::grid_json::{key_text, segment};
use crate::tree::{child_count, json_unescape, root, scalar_text};

/// A scalar in a difference is cut at this many characters.
pub(crate) const CHARS: usize = 200;

/// A document as a tree of values, each with a number; a child's is larger than its parent's.
pub(crate) trait Values: Sync {
    /// How many numbers there are.
    fn len(&self) -> usize;
    /// The value that is the whole document.
    fn top(&self) -> Option<u32>;
    /// Its kind, `None` for a number that stands for no value.
    fn kind(&self, id: u32) -> Option<NodeKind>;
    fn children(&self, id: u32) -> impl Iterator<Item = u32>;
    fn parent(&self, id: u32) -> Option<u32>;
    /// The key of a member of an object.
    fn key(&self, id: u32) -> Cow<'_, str>;
    /// Where the value is written, with its key.
    fn span(&self, id: u32) -> Range<usize>;
    /// Where a first member or item of the container would be written.
    fn content(&self, id: u32) -> usize;
    /// What a scalar says, for its hash; its kind is in the hash already.
    fn hash_scalar(&self, id: u32, h: &mut DefaultHasher);
    /// What a difference says of a value: a scalar as written, a container by its size.
    fn describe(&self, id: u32) -> String;
    /// The path of the whole document, and of the member `key` of the value at `path`.
    fn top_path(&self) -> String;
    fn member_path(&self, path: &str, key: &str) -> String;
    /// The node of the document's index that stands for a value.
    fn node(&self, id: u32) -> NodeId;
    /// The value that a node of the index stands for.
    fn value_of(&self, node: NodeId) -> Option<u32>;
}

/// A JSON document: its values are the nodes of its index.
struct Json<'a>(&'a Document);

/// Compares two JSON documents.
pub(crate) fn compare(left: &Document, right: &Document, options: &DiffOptions) -> Comparison {
    compare_values(&Json(left), &Json(right), (left, right), options)
}

/// Compares two trees of values, of the documents `docs`.
pub(crate) fn compare_values<T: Values>(
    left: &T,
    right: &T,
    docs: (&Document, &Document),
    options: &DiffOptions,
) -> Comparison {
    // Each side is hashed by one thread; both only read (D25).
    let ((lh, lf), (rh, rf)) = std::thread::scope(|s| {
        let right_side = s.spawn(|| (hashes(right), Fingerprint::of(&docs.1.src)));
        let left_side = (hashes(left), Fingerprint::of(&docs.0.src));
        (
            left_side,
            right_side.join().expect("hashing the right document"),
        )
    });
    let mut run = Run {
        l: left,
        r: right,
        lh,
        rh,
        out: Comparison {
            left_error: docs.0.index.error.clone(),
            right_error: docs.1.index.error.clone(),
            left_fingerprint: lf,
            right_fingerprint: rf,
            ..Comparison::default()
        },
        max: options.max_differences,
    };
    if let (Some(a), Some(b)) = (left.top(), right.top()) {
        run.start(a, b);
    }
    // In document order: a part only on the right stands where it would go on the left.
    run.out
        .differences
        .sort_by_key(|d| match (&d.left, d.place) {
            (Some(l), _) => l.start,
            (None, Some(place)) => place.at,
            (None, None) => 0,
        });
    run.out
}

/// The node on the other side that the comparison paired with `node` on side `from`, so
/// that selecting one selects the other (DIFF-46). `None` when the value, or one of its
/// ancestors, is only on its side, or when the comparison was cut short.
pub(crate) fn counterpart(
    result: &Comparison,
    left: &Document,
    right: &Document,
    from: Side,
    node: NodeId,
) -> Option<NodeId> {
    counterpart_values(result, &Json(left), &Json(right), from, node)
}

/// [`counterpart`] over trees of values.
///
/// The pairs are not kept. Members are paired by key, in order of appearance; the items of an
/// array that are not told of as additions or removals are paired in order. Costs the
/// siblings of each ancestor, once per call; nothing per frame.
pub(crate) fn counterpart_values<T: Values>(
    result: &Comparison,
    left: &T,
    right: &T,
    from: Side,
    node: NodeId,
) -> Option<NodeId> {
    if result.truncated {
        return None;
    }
    let one_sided = |side: Side| -> HashSet<(usize, usize)> {
        result
            .differences
            .iter()
            .filter_map(|d| match (side, d.change) {
                (Side::Left, Change::Removed) => d.left.as_ref(),
                (Side::Right, Change::Added) => d.right.as_ref(),
                _ => None,
            })
            .map(|r| (r.start, r.end))
            .collect()
    };
    let (this, other) = match from {
        Side::Left => (left, right),
        Side::Right => (right, left),
    };
    let (this_only, other_only) = (one_sided(from), one_sided(from.other()));
    let only = |tree: &T, id: u32, set: &HashSet<(usize, usize)>| {
        let span = tree.span(id);
        set.contains(&(span.start, span.end))
    };
    // The value and its ancestors, from the top.
    let top = this.top()?;
    let mut chain = Vec::new();
    let mut at = this.value_of(node)?;
    while at != top {
        chain.push(at);
        at = this.parent(at)?;
    }
    let (mut here, mut there) = (top, other.top()?);
    if only(this, here, &this_only) {
        return None;
    }
    for &c in chain.iter().rev() {
        if only(this, c, &this_only) {
            return None;
        }
        let next = if this.kind(here) == Some(NodeKind::Object) {
            // The same key, the same number of times before it.
            let key = this.key(c);
            let before = this
                .children(here)
                .take_while(|&m| m != c)
                .filter(|&m| this.key(m) == key)
                .count();
            other
                .children(there)
                .filter(|&m| other.key(m) == key)
                .nth(before)
        } else {
            let k = this
                .children(here)
                .filter(|&m| !only(this, m, &this_only))
                .position(|m| m == c)?;
            other
                .children(there)
                .filter(|&m| !only(other, m, &other_only))
                .nth(k)
        }?;
        here = c;
        there = next;
    }
    Some(other.node(there))
}

// ---------------------------------------------------------------------------------------------

impl Values for Json<'_> {
    fn len(&self) -> usize {
        self.0.index.len()
    }

    fn top(&self) -> Option<u32> {
        root(self.0)
    }

    fn kind(&self, id: u32) -> Option<NodeKind> {
        Some(self.0.index.node(id).kind).filter(|k| k.is_value())
    }

    fn children(&self, id: u32) -> impl Iterator<Item = u32> {
        self.0.index.children(id)
    }

    fn parent(&self, id: u32) -> Option<u32> {
        Some(self.0.index.node(id).parent).filter(|&p| p != ROOT && p != xml_atlas_xml::NONE)
    }

    fn key(&self, id: u32) -> Cow<'_, str> {
        key_text(&self.0.src[self.0.index.node(id).name_span()])
    }

    fn span(&self, id: u32) -> Range<usize> {
        self.0.index.node(id).span()
    }

    fn content(&self, id: u32) -> usize {
        let n = self.0.index.node(id);
        n.start as usize + n.head_len as usize + 1
    }

    fn hash_scalar(&self, id: u32, h: &mut DefaultHasher) {
        let n = self.0.index.node(id);
        let value = n.start as usize + n.head_len as usize;
        match n.kind {
            NodeKind::String => {
                let from = value + 1;
                let to = (n.end as usize).saturating_sub(1).max(from);
                let raw = &self.0.src[from..to];
                if raw.contains(&b'\\') {
                    h.write(json_unescape(raw).as_bytes());
                } else {
                    h.write(raw);
                }
            }
            NodeKind::Number => h.write(&self.0.src[value..n.end as usize]),
            // `true`, `false` and `null` are told by their kind.
            _ => {}
        }
    }

    fn describe(&self, id: u32) -> String {
        match self.0.index.node(id).kind {
            NodeKind::Object => format!("object ({} members)", child_count(self.0, id)),
            NodeKind::Array => format!("array ({} items)", child_count(self.0, id)),
            _ => shorten(&scalar_text(self.0, id, CHARS)),
        }
    }

    fn top_path(&self) -> String {
        "$".into()
    }

    fn member_path(&self, path: &str, key: &str) -> String {
        format!("{path}{}", segment(key))
    }

    fn node(&self, id: u32) -> NodeId {
        id
    }

    fn value_of(&self, node: NodeId) -> Option<u32> {
        (node != ROOT && self.0.index.node(node).kind.is_value()).then_some(node)
    }
}

/// The hash of every value, by number; 0 elsewhere. A child's number is larger than its
/// parent's, so the last goes first and finds its children done.
fn hashes<T: Values>(tree: &T) -> Vec<u64> {
    let mut hashes = vec![0u64; tree.len()];
    for id in (0..tree.len() as u32).rev() {
        let Some(kind) = tree.kind(id) else {
            continue;
        };
        let mut h = DefaultHasher::new();
        h.write_u8(kind as u8);
        match kind {
            NodeKind::Object => {
                // Without an order: the sum of what each member says.
                let (mut sum, mut count) = (0u64, 0usize);
                for m in tree.children(id) {
                    let mut k = DefaultHasher::new();
                    k.write(tree.key(m).as_bytes());
                    k.write_u64(hashes[m as usize]);
                    sum = sum.wrapping_add(k.finish());
                    count += 1;
                }
                h.write_u64(sum);
                h.write_usize(count);
            }
            NodeKind::Array => {
                for m in tree.children(id) {
                    h.write_u64(hashes[m as usize]);
                }
            }
            _ => tree.hash_scalar(id, &mut h),
        }
        hashes[id as usize] = h.finish();
    }
    hashes
}

enum Task {
    /// Two objects, or two arrays, of different hashes, and their paths in each document.
    Pair(u32, u32, String, String),
    Emit(Box<Difference>),
}

/// An item of an array.
#[derive(Clone, Copy)]
struct Item {
    id: u32,
    hash: u64,
    kind: NodeKind,
}

struct Run<'a, T> {
    l: &'a T,
    r: &'a T,
    lh: Vec<u64>,
    rh: Vec<u64>,
    out: Comparison,
    max: usize,
}

impl<T: Values> Run<'_, T> {
    fn start(&mut self, a: u32, b: u32) {
        if self.lh[a as usize] == self.rh[b as usize] {
            return;
        }
        let mut stack = Vec::new();
        let mut tasks = Vec::new();
        let (lp, rp) = (self.l.top_path(), self.r.top_path());
        self.values(a, b, lp, rp, &mut tasks);
        stack.extend(tasks.into_iter().rev());
        while let Some(task) = stack.pop() {
            match task {
                Task::Emit(d) => {
                    if self.out.differences.len() >= self.max {
                        self.out.truncated = true;
                        return;
                    }
                    self.out.differences.push(*d);
                }
                Task::Pair(a, b, lp, rp) => {
                    let mut tasks = Vec::new();
                    if self.l.kind(a) == Some(NodeKind::Object) {
                        self.objects(a, b, &lp, &rp, &mut tasks);
                    } else {
                        self.arrays(a, b, &lp, &rp, &mut tasks);
                    }
                    // The stack gives the last task first.
                    stack.extend(tasks.into_iter().rev());
                }
            }
        }
    }

    /// Two values of different hashes: two containers of one kind are looked into; any
    /// other pair is one change (DATA-19).
    fn values(&self, a: u32, b: u32, lp: String, rp: String, tasks: &mut Vec<Task>) {
        let (x, y) = (self.l.kind(a), self.r.kind(b));
        if x == y && matches!(x, Some(NodeKind::Object | NodeKind::Array)) {
            tasks.push(Task::Pair(a, b, lp, rp));
            return;
        }
        tasks.push(Task::Emit(Box::new(Difference {
            change: Change::Changed,
            part: Part::Value,
            path: lp,
            left: Some(self.l.span(a)),
            right: Some(self.r.span(b)),
            old: Some(self.l.describe(a)),
            new: Some(self.r.describe(b)),
            place: None,
        })));
    }

    fn removed(&self, id: u32, path: String, place: Place) -> Task {
        Task::Emit(Box::new(Difference {
            change: Change::Removed,
            part: Part::Value,
            path,
            left: Some(self.l.span(id)),
            right: None,
            old: Some(self.l.describe(id)),
            new: None,
            place: Some(place),
        }))
    }

    fn added(&self, id: u32, path: String, place: Place) -> Task {
        Task::Emit(Box::new(Difference {
            change: Change::Added,
            part: Part::Value,
            path,
            left: None,
            right: Some(self.r.span(id)),
            old: None,
            new: Some(self.r.describe(id)),
            place: Some(place),
        }))
    }

    /// The members of two objects, paired by key (DATA-20): a key used twice is paired with
    /// the other side's occurrences in order.
    fn objects(&self, a: u32, b: u32, lp: &str, rp: &str, tasks: &mut Vec<Task>) {
        let right: Vec<u32> = self.r.children(b).collect();
        let mut by_key: HashMap<Cow<'_, str>, VecDeque<usize>> = HashMap::new();
        for (j, &m) in right.iter().enumerate() {
            by_key.entry(self.r.key(m)).or_default().push_back(j);
        }
        let mut partner: Vec<Option<u32>> = vec![None; right.len()];
        // Where the previous paired member ends, on each side, for the places.
        let mut prev_right: Option<u32> = None;
        for m in self.l.children(a) {
            let key = self.l.key(m);
            match by_key.get_mut(key.as_ref()).and_then(|q| q.pop_front()) {
                Some(j) => {
                    partner[j] = Some(m);
                    prev_right = Some(right[j]);
                    if self.lh[m as usize] != self.rh[right[j] as usize] {
                        self.values(
                            m,
                            right[j],
                            self.l.member_path(lp, &key),
                            self.r.member_path(rp, &key),
                            tasks,
                        );
                    }
                }
                None => {
                    let place = after(self.r, b, prev_right);
                    tasks.push(self.removed(m, self.l.member_path(lp, &key), place));
                }
            }
        }
        let mut prev_left: Option<u32> = None;
        for (j, &m) in right.iter().enumerate() {
            match partner[j] {
                Some(p) => prev_left = Some(p),
                None => {
                    let path = self.r.member_path(rp, &self.r.key(m));
                    let place = after(self.l, a, prev_left);
                    tasks.push(self.added(m, path, place));
                }
            }
        }
    }

    /// The items of two arrays, paired as DIFF-3 pairs children (DATA-20).
    fn arrays(&self, a: u32, b: u32, lp: &str, rp: &str, tasks: &mut Vec<Task>) {
        let items = |tree: &T, hashes: &[u64], parent: u32| -> Vec<Item> {
            tree.children(parent)
                .map(|id| Item {
                    id,
                    hash: hashes[id as usize],
                    kind: tree.kind(id).unwrap_or(NodeKind::Null),
                })
                .collect()
        };
        let li = items(self.l, &self.lh, a);
        let ri = items(self.r, &self.rh, b);
        let pairs = pair_items(&li, &ri);
        let (mut next_l, mut next_r) = (0, 0);
        let mut prev: Option<(usize, usize)> = None;
        for (i, j) in pairs {
            while next_l < i {
                let place = after(self.r, b, prev.map(|(_, j)| ri[j].id));
                tasks.push(self.removed(li[next_l].id, format!("{lp}[{next_l}]"), place));
                next_l += 1;
            }
            while next_r < j {
                let place = after(self.l, a, prev.map(|(i, _)| li[i].id));
                tasks.push(self.added(ri[next_r].id, format!("{rp}[{next_r}]"), place));
                next_r += 1;
            }
            next_l = i + 1;
            next_r = j + 1;
            prev = Some((i, j));
            if li[i].hash != ri[j].hash {
                self.values(
                    li[i].id,
                    ri[j].id,
                    format!("{lp}[{i}]"),
                    format!("{rp}[{j}]"),
                    tasks,
                );
            }
        }
        while next_l < li.len() {
            let place = after(self.r, b, prev.map(|(_, j)| ri[j].id));
            tasks.push(self.removed(li[next_l].id, format!("{lp}[{next_l}]"), place));
            next_l += 1;
        }
        while next_r < ri.len() {
            let place = after(self.l, a, prev.map(|(i, _)| li[i].id));
            tasks.push(self.added(ri[next_r].id, format!("{rp}[{next_r}]"), place));
            next_r += 1;
        }
    }
}

/// Where a part would go below `parent` of `tree`: after `prev`, or at the start of the
/// container's content.
fn after<T: Values>(tree: &T, parent: u32, prev: Option<u32>) -> Place {
    Place {
        parent: tree.node(parent),
        at: prev.map_or_else(|| tree.content(parent), |id| tree.span(id).end),
    }
}

/// The items of two arrays that are paired, in order: equal ones first, by a longest common
/// subsequence of their hashes, then, between those, ones of one kind (DATA-20).
fn pair_items(li: &[Item], ri: &[Item]) -> Vec<(usize, usize)> {
    let anchors = lcs(li, ri, |a, b| a.hash == b.hash && a.kind == b.kind, false);
    let mut pairs = Vec::new();
    let (mut from_l, mut from_r) = (0, 0);
    for (i, j) in anchors
        .iter()
        .copied()
        .chain(std::iter::once((li.len(), ri.len())))
    {
        let gap = lcs(
            &li[from_l..i],
            &ri[from_r..j],
            |a, b| class(a.kind) == class(b.kind),
            true,
        );
        pairs.extend(gap.into_iter().map(|(a, b)| (a + from_l, b + from_r)));
        if i < li.len() {
            pairs.push((i, j));
        }
        from_l = i + 1;
        from_r = j + 1;
    }
    pairs
}

/// The kind of value that items are paired by: `true` and `false` are both a boolean.
fn class(kind: NodeKind) -> NodeKind {
    match kind {
        NodeKind::False => NodeKind::True,
        k => k,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DocKind;

    fn json(src: &str) -> Document {
        Document::from_bytes_as(DocKind::Json, src.as_bytes().to_vec())
    }

    fn diff(left: &str, right: &str) -> Comparison {
        crate::diff::compare(&json(left), &json(right), &DiffOptions::default())
    }

    fn lines(c: &Comparison) -> Vec<String> {
        c.differences.iter().map(|d| d.to_string()).collect()
    }

    /// DATA-19: layout, key order and the way a string is written are not differences.
    #[test]
    fn layout_key_order_and_escapes_are_not_differences() {
        let a = r#"{"a": 1, "b": [1, 2, {"c": "é"}], "d": null}"#;
        let b = "\u{FEFF}{\r\n  \"d\": null,\r\n  \"b\": [1,\r\n 2, {\"c\": \"\\u00e9\"}],\r\n \"a\": 1\r\n}\r\n";
        assert!(diff(a, b).is_equal());
        assert!(diff(a, a).is_equal());
    }

    /// DATA-19, the acceptance test: a change of kind is one difference, and an item only on
    /// one side is told of.
    #[test]
    fn a_kind_and_an_item_differ() {
        let c = diff(r#"{"a":1,"b":[1,2,3]}"#, r#"{"a":"1","b":[1,3]}"#);
        assert_eq!(lines(&c), [r#"~ $.a: "1" -> "\"1\"""#, r#"- $.b[1]: "2""#]);
    }

    /// DATA-19: numbers are compared as written.
    #[test]
    fn numbers_are_compared_as_written() {
        assert_eq!(diff("[1]", "[1.0]").differences.len(), 1);
        assert_eq!(diff("[1e2]", "[100]").differences.len(), 1);
        assert!(diff("[1.50]", "[1.50]").is_equal());
        assert_eq!(diff("[true]", "[false]").differences.len(), 1);
        // The kind differs: in an object it is one change, in an array a removal and an addition.
        assert_eq!(diff(r#"{"a": null}"#, r#"{"a": 0}"#).differences.len(), 1);
        assert_eq!(diff("[null]", "[0]").differences.len(), 2);
    }

    /// DATA-19: members only on one side are told of, with the path in the document that has
    /// them.
    #[test]
    fn members_on_one_side_only() {
        let c = diff(
            r#"{"a":1,"gone":2,"s":{"x":1}}"#,
            r#"{"a":1,"new":3,"s":{"x":1,"y":2}}"#,
        );
        assert_eq!(
            lines(&c),
            [r#"+ $.new: "3""#, r#"- $.gone: "2""#, r#"+ $.s.y: "2""#]
        );
    }

    /// DATA-20: an item inserted among equal ones is one addition, and a changed item shows
    /// what changed inside it.
    #[test]
    fn arrays_are_paired_like_xml_children() {
        let c = diff("[1, 2, 3, 4]", "[1, 2, 9, 3, 4]");
        assert_eq!(lines(&c), [r#"+ $[2]: "9""#]);
        let c = diff(
            r#"[{"a": 1, "b": 1}, {"a": 2}]"#,
            r#"[{"a": 1, "b": 2}, {"a": 2}]"#,
        );
        assert_eq!(lines(&c), [r#"~ $[0].b: "1" -> "2""#]);
        // A moved item is a removal and an addition.
        let c = diff("[1, 2, 3]", "[3, 1, 2]");
        assert_eq!(c.differences.len(), 2);
        // Items of another kind are not paired.
        let c = diff(r#"[1]"#, r#"["1"]"#);
        assert_eq!(c.differences.len(), 2);
    }

    /// DATA-19: a key used twice is paired with the same key's occurrences in order.
    #[test]
    fn a_repeated_key_is_paired_in_order() {
        let c = diff(r#"{"a": 1, "a": 2}"#, r#"{"a": 1, "a": 3}"#);
        assert_eq!(lines(&c), [r#"~ $.a: "2" -> "3""#]);
    }

    /// DATA-20: swapping the sides swaps additions and removals and changes nothing else.
    #[test]
    fn swapping_the_sides_swaps_additions_and_removals() {
        let (a, b) = (r#"{"a": [1, 2], "x": 1}"#, r#"{"a": [1, 2, 3], "y": 2}"#);
        let there = diff(a, b);
        let back = diff(b, a);
        assert_eq!(there.differences.len(), back.differences.len());
        let count =
            |c: &Comparison, change| c.differences.iter().filter(|d| d.change == change).count();
        assert_eq!(count(&there, Change::Added), count(&back, Change::Removed));
        assert_eq!(count(&there, Change::Removed), count(&back, Change::Added));
        assert_eq!(
            count(&there, Change::Changed),
            count(&back, Change::Changed)
        );
    }

    /// The ranges cover the parts, and an addition says where it would go (DATA-21).
    #[test]
    fn ranges_and_places() {
        let (a, b) = (
            r#"{"k": [1, 2], "z": 0}"#,
            r#"{"k": [1, 5, 2], "z": 0, "n": true}"#,
        );
        let (l, r) = (json(a), json(b));
        let c = crate::diff::compare(&l, &r, &DiffOptions::default());
        assert_eq!(lines(&c), [r#"+ $.k[1]: "5""#, r#"+ $.n: "true""#]);
        let d = &c.differences[0];
        assert_eq!(&r.src[d.right.clone().unwrap()], b"5");
        // After the item 1 of the left array.
        let place = d.place.unwrap();
        assert_eq!(&l.src[place.at - 1..place.at], b"1");
        let n = &c.differences[1];
        assert_eq!(&r.src[n.right.clone().unwrap()], br#""n": true"#);
        // After `"z": 0`, the last member the left object has.
        assert_eq!(&l.src[n.place.unwrap().at - 1..n.place.unwrap().at], b"0");
    }

    /// DIFF-46: selecting a value selects its counterpart, past what is on one side only.
    #[test]
    fn a_value_finds_its_counterpart() {
        let (l, r) = (
            json(r#"{"a": [1, 2, 3], "b": {"x": 1}}"#),
            json(r#"{"b": {"x": 1, "y": 2}, "a": [0, 1, 2, 3]}"#),
        );
        let c = crate::diff::compare(&l, &r, &DiffOptions::default());
        let find = |doc: &Document, needle: &str| {
            let at = doc
                .src
                .windows(needle.len())
                .position(|w| w == needle.as_bytes())
                .unwrap() as u64;
            (0..doc.index.len() as NodeId)
                .find(|&id| doc.index.node(id).start == at && doc.index.node(id).kind.is_value())
                .unwrap()
        };
        let three = find(&l, "3");
        let there = counterpart(&c, &l, &r, Side::Left, three).unwrap();
        assert_eq!(
            r.index.node(there).start as usize,
            r.src.windows(1).rposition(|w| w == b"3").unwrap()
        );
        let x = counterpart(&c, &l, &r, Side::Left, find(&l, r#""x""#)).unwrap();
        assert_eq!(
            r.index.node(x).start,
            r.index.node(find(&r, r#""x""#)).start
        );
        // The value that is only on the right has no counterpart.
        assert_eq!(
            counterpart(&c, &l, &r, Side::Right, find(&r, r#""y""#)),
            None
        );
        assert_eq!(counterpart(&c, &l, &r, Side::Right, find(&r, "0")), None);
    }

    /// A deeply nested file is compared without a stack overflow, and many differences are
    /// cut off.
    #[test]
    fn depth_and_many_differences() {
        let deep = |end: &str| format!("{}{end}{}", "[".repeat(900), "]".repeat(900));
        assert_eq!(diff(&deep("1"), &deep("2")).differences.len(), 1);
        let many = |v: &str| format!("[{}]", vec![v; 50].join(","));
        let options = DiffOptions {
            max_differences: 10,
            ..DiffOptions::default()
        };
        let c = crate::diff::compare(&json(&many("1")), &json(&many("2")), &options);
        assert_eq!(c.differences.len(), 10);
        assert!(c.truncated);
    }

    /// DATA-18: two documents of different kinds are not compared.
    #[test]
    fn different_kinds_are_refused() {
        let x = Document::from_bytes(b"<a/>".to_vec());
        let j = json("{}");
        let e = crate::diff::comparable(&x, &j).unwrap_err();
        assert_eq!(
            e.to_string(),
            "The two documents are of different kinds (XML and JSON): they cannot be compared"
        );
        assert!(crate::diff::comparable(&j, &json("[]")).is_ok());
    }

    /// A file equals its Format (DIFF-2).
    #[test]
    fn a_file_equals_its_format() {
        let before = json(r#"{"a":[1,2,{"b":"x"}],"c":null}"#);
        let formatted = json(
            std::str::from_utf8(
                &before
                    .format(&crate::format::FormatOptions::default())
                    .unwrap(),
            )
            .unwrap(),
        );
        assert_ne!(formatted.src, before.src);
        assert!(crate::diff::compare(&before, &formatted, &DiffOptions::default()).is_equal());
    }

    /// Times a comparison of a large file with a copy that has a few changes:
    /// `XML_ATLAS_BENCH=path cargo test -p xml-atlas-engine --release diff_json::tests::measure
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a large file"]
    #[allow(clippy::print_stdout)]
    fn measure() {
        use std::time::Instant;
        let path = std::env::var("XML_ATLAS_BENCH").expect("XML_ATLAS_BENCH");
        let left = Document::open(&path).unwrap();
        let mut bytes = left.src.to_vec();
        // Change a digit near the middle, and one near the end.
        for from in [bytes.len() / 2, bytes.len() - bytes.len() / 10] {
            let at = from
                + bytes[from..]
                    .iter()
                    .position(|b| b.is_ascii_digit())
                    .unwrap();
            bytes[at] = if bytes[at] == b'7' { b'8' } else { b'7' };
        }
        let right = Document::from_bytes_as(DocKind::Json, bytes);
        let mut times = Vec::new();
        let mut found = 0;
        for _ in 0..5 {
            let t = Instant::now();
            let c = crate::diff::compare(&left, &right, &DiffOptions::default());
            times.push(t.elapsed());
            found = c.differences.len();
        }
        times.sort();
        println!(
            "{found} differences; best {:?}, median {:?}",
            times[0], times[2]
        );
    }
}
