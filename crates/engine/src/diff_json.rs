//! Compares two JSON documents as trees of values (`docs/spec/data.md`, DATA-19 and DATA-20).
//!
//! Every value gets a hash of its normalized content, children before parents, so equal
//! subtrees are found without looking inside them. An object's hash does not depend on the
//! order of its members, and a string's hash is of its text with the escapes read. The
//! members of two objects whose hashes differ are paired by key; the items of two arrays by
//! DIFF-3's two steps. Nothing recurses.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;

use xml_atlas_xml::{NodeId, NodeKind, ROOT};

use crate::Document;
use crate::diff::{
    Change, Comparison, DiffOptions, Difference, Fingerprint, Part, Place, Side, lcs, shorten,
};
use crate::grid_json::{key_text, segment};
use crate::tree::{child_count, json_unescape, root, scalar_text};

/// What a difference shows of a value that is not a scalar.
const CHARS: usize = 200;

/// Compares two JSON documents.
pub(crate) fn compare(left: &Document, right: &Document, options: &DiffOptions) -> Comparison {
    // Each side is hashed by one thread; both only read (D25).
    let ((lh, lf), (rh, rf)) = std::thread::scope(|s| {
        let right_side = s.spawn(|| (hashes(right), Fingerprint::of(&right.src)));
        let left_side = (hashes(left), Fingerprint::of(&left.src));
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
            left_error: left.index.error.clone(),
            right_error: right.index.error.clone(),
            left_fingerprint: lf,
            right_fingerprint: rf,
            ..Comparison::default()
        },
        max: options.max_differences,
    };
    if let (Some(a), Some(b)) = (root(left), root(right)) {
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
///
/// The pairs are not kept. Members are paired by key, in order of appearance; the items of an
/// array that are not told of as additions or removals are paired in order. Costs the
/// siblings of each ancestor, once per call; nothing per frame.
pub(crate) fn counterpart(
    result: &Comparison,
    left: &Document,
    right: &Document,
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
    let mut chain = Vec::new();
    let mut at = node;
    while at != ROOT {
        if at == xml_atlas_xml::NONE || !this.index.node(at).kind.is_value() {
            return None;
        }
        chain.push(at);
        at = this.index.node(at).parent;
    }
    let mut here = ROOT;
    let mut there = ROOT;
    for &c in chain.iter().rev() {
        if this_only.contains(&(this.index.node(c).start as usize)) {
            return None;
        }
        let parent_kind = (here != ROOT).then(|| this.index.node(here).kind);
        let next = match parent_kind {
            Some(NodeKind::Object) => {
                // The same key, the same number of times before it.
                let key = key_text(&this.src[this.index.node(c).name_span()]).into_owned();
                let before = this
                    .index
                    .children(here)
                    .take_while(|&m| m != c)
                    .filter(|&m| key_text(&this.src[this.index.node(m).name_span()]) == key)
                    .count();
                other
                    .index
                    .children(there)
                    .filter(|&m| key_text(&other.src[other.index.node(m).name_span()]) == key)
                    .nth(before)
            }
            _ => {
                let paired =
                    |doc: &Document, parent: NodeId, only: &std::collections::HashSet<usize>| {
                        doc.index
                            .children(parent)
                            .filter(|&m| doc.index.node(m).kind.is_value())
                            .filter(|&m| !only.contains(&(doc.index.node(m).start as usize)))
                            .collect::<Vec<_>>()
                    };
                let k = paired(this, here, &this_only)
                    .iter()
                    .position(|&x| x == c)?;
                paired(other, there, &other_only).get(k).copied()
            }
        }?;
        here = c;
        there = next;
    }
    (there != ROOT).then_some(there)
}

// ---------------------------------------------------------------------------------------------

/// The hash of every value, by node id; 0 elsewhere. Nodes follow their parent in the index,
/// so the last node goes first and finds its children done.
fn hashes(doc: &Document) -> Vec<u64> {
    let idx = &doc.index;
    let mut hashes = vec![0u64; idx.len()];
    for id in (0..idx.len() as NodeId).rev() {
        let n = idx.node(id);
        if !n.kind.is_value() {
            continue;
        }
        let mut h = DefaultHasher::new();
        h.write_u8(n.kind as u8);
        match n.kind {
            NodeKind::Object => {
                // Without an order: the sum of what each member says.
                let (mut sum, mut count) = (0u64, 0usize);
                for m in idx.children(id) {
                    let mut k = DefaultHasher::new();
                    k.write(key_text(&doc.src[idx.node(m).name_span()]).as_bytes());
                    k.write_u64(hashes[m as usize]);
                    sum = sum.wrapping_add(k.finish());
                    count += 1;
                }
                h.write_u64(sum);
                h.write_usize(count);
            }
            NodeKind::Array => {
                for m in idx.children(id) {
                    h.write_u64(hashes[m as usize]);
                }
            }
            NodeKind::String => {
                let from = n.start as usize + n.head_len as usize + 1;
                let to = (n.end as usize).saturating_sub(1).max(from);
                let raw = &doc.src[from..to];
                if raw.contains(&b'\\') {
                    h.write(json_unescape(raw).as_bytes());
                } else {
                    h.write(raw);
                }
            }
            NodeKind::Number => {
                let from = n.start as usize + n.head_len as usize;
                h.write(&doc.src[from..n.end as usize]);
            }
            // `true`, `false` and `null` are told by their kind.
            _ => {}
        }
        hashes[id as usize] = h.finish();
    }
    hashes
}

enum Task {
    /// Two objects, or two arrays, of different hashes, and their paths in each document.
    Pair(NodeId, NodeId, String, String),
    Emit(Box<Difference>),
}

/// An item of an array.
#[derive(Clone, Copy)]
struct Item {
    id: NodeId,
    hash: u64,
    kind: NodeKind,
}

struct Run<'a> {
    l: &'a Document,
    r: &'a Document,
    lh: Vec<u64>,
    rh: Vec<u64>,
    out: Comparison,
    max: usize,
}

impl Run<'_> {
    fn start(&mut self, a: NodeId, b: NodeId) {
        if self.lh[a as usize] == self.rh[b as usize] {
            return;
        }
        let mut stack = Vec::new();
        let mut tasks = Vec::new();
        self.values(a, b, "$".into(), "$".into(), &mut tasks);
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
                    if self.l.index.node(a).kind == NodeKind::Object {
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
    fn values(&self, a: NodeId, b: NodeId, lp: String, rp: String, tasks: &mut Vec<Task>) {
        let (x, y) = (self.l.index.node(a).kind, self.r.index.node(b).kind);
        if x == y && matches!(x, NodeKind::Object | NodeKind::Array) {
            tasks.push(Task::Pair(a, b, lp, rp));
            return;
        }
        tasks.push(Task::Emit(Box::new(Difference {
            change: Change::Changed,
            part: Part::Value,
            path: lp,
            left: Some(self.l.index.node(a).span()),
            right: Some(self.r.index.node(b).span()),
            old: Some(describe(self.l, a)),
            new: Some(describe(self.r, b)),
            place: None,
        })));
    }

    fn removed(&self, id: NodeId, path: String, place: Place) -> Task {
        Task::Emit(Box::new(Difference {
            change: Change::Removed,
            part: Part::Value,
            path,
            left: Some(self.l.index.node(id).span()),
            right: None,
            old: Some(describe(self.l, id)),
            new: None,
            place: Some(place),
        }))
    }

    fn added(&self, id: NodeId, path: String, place: Place) -> Task {
        Task::Emit(Box::new(Difference {
            change: Change::Added,
            part: Part::Value,
            path,
            left: None,
            right: Some(self.r.index.node(id).span()),
            old: None,
            new: Some(describe(self.r, id)),
            place: Some(place),
        }))
    }

    /// The members of two objects, paired by key (DATA-20): a key used twice is paired with
    /// the other side's occurrences in order.
    fn objects(&self, a: NodeId, b: NodeId, lp: &str, rp: &str, tasks: &mut Vec<Task>) {
        let (li, ri) = (&self.l.index, &self.r.index);
        let right: Vec<NodeId> = ri.children(b).collect();
        let mut by_key: HashMap<String, std::collections::VecDeque<usize>> = HashMap::new();
        for (j, &m) in right.iter().enumerate() {
            by_key
                .entry(key_text(&self.r.src[ri.node(m).name_span()]).into_owned())
                .or_default()
                .push_back(j);
        }
        let mut partner: Vec<Option<NodeId>> = vec![None; right.len()];
        // Where the previous paired member ends, on each side, for the places.
        let mut prev_right: Option<NodeId> = None;
        for m in li.children(a) {
            let key = key_text(&self.l.src[li.node(m).name_span()]).into_owned();
            let step = segment(&key);
            match by_key.get_mut(&key).and_then(|q| q.pop_front()) {
                Some(j) => {
                    partner[j] = Some(m);
                    prev_right = Some(right[j]);
                    if self.lh[m as usize] != self.rh[right[j] as usize] {
                        self.values(
                            m,
                            right[j],
                            format!("{lp}{step}"),
                            format!("{rp}{step}"),
                            tasks,
                        );
                    }
                }
                None => {
                    let place = self.after(self.r, b, prev_right);
                    tasks.push(self.removed(m, format!("{lp}{step}"), place));
                }
            }
        }
        let mut prev_left: Option<NodeId> = None;
        for (j, &m) in right.iter().enumerate() {
            match partner[j] {
                Some(p) => prev_left = Some(p),
                None => {
                    let step = segment(&key_text(&self.r.src[ri.node(m).name_span()]));
                    let place = self.after(self.l, a, prev_left);
                    tasks.push(self.added(m, format!("{rp}{step}"), place));
                }
            }
        }
    }

    /// The items of two arrays, paired as DIFF-3 pairs children (DATA-20).
    fn arrays(&self, a: NodeId, b: NodeId, lp: &str, rp: &str, tasks: &mut Vec<Task>) {
        let items = |doc: &Document, hashes: &[u64], parent: NodeId| -> Vec<Item> {
            doc.index
                .children(parent)
                .map(|id| Item {
                    id,
                    hash: hashes[id as usize],
                    kind: doc.index.node(id).kind,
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
                let place = self.after(self.r, b, prev.map(|(_, j)| ri[j].id));
                tasks.push(self.removed(li[next_l].id, format!("{lp}[{next_l}]"), place));
                next_l += 1;
            }
            while next_r < j {
                let place = self.after(self.l, a, prev.map(|(i, _)| li[i].id));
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
            let place = self.after(self.r, b, prev.map(|(_, j)| ri[j].id));
            tasks.push(self.removed(li[next_l].id, format!("{lp}[{next_l}]"), place));
            next_l += 1;
        }
        while next_r < ri.len() {
            let place = self.after(self.l, a, prev.map(|(i, _)| li[i].id));
            tasks.push(self.added(ri[next_r].id, format!("{rp}[{next_r}]"), place));
            next_r += 1;
        }
    }

    /// Where a part would go below `parent` of `doc`: after `prev`, or at the start of the
    /// container's content.
    fn after(&self, doc: &Document, parent: NodeId, prev: Option<NodeId>) -> Place {
        let at = match prev {
            Some(id) => doc.index.node(id).end as usize,
            None => {
                let n = doc.index.node(parent);
                n.start as usize + n.head_len as usize + 1
            }
        };
        Place { parent, at }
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

/// What a difference says of a value: a scalar as written, a container by its size.
fn describe(doc: &Document, id: NodeId) -> String {
    match doc.index.node(id).kind {
        NodeKind::Object => format!("object ({} members)", child_count(doc, id)),
        NodeKind::Array => format!("array ({} items)", child_count(doc, id)),
        _ => shorten(&scalar_text(doc, id, CHARS)),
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
