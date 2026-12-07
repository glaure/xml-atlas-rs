//! Compares two TOML documents by the data they describe (`docs/spec/data.md`, DATA-23).
//!
//! The index follows the layout of the file (DATA-7), so the tree of tables, arrays and values
//! is put together here, from the headers and the dotted keys, and compared by the pairing of
//! `diff_json`. A table written as `[a]`, as `a = { }` or by dotted keys is the same table;
//! `[[a]]` headers are the items of an array.

use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::ops::Range;

use xml_atlas_xml::{NodeId, NodeKind, ROOT, toml_key_segments, toml_string_text};

use crate::Document;
use crate::diff::{Comparison, DiffOptions, Side, shorten};
use crate::diff_json::{CHARS, Values, compare_values, counterpart_values};
use crate::grid_toml::written;
use crate::tree::scalar_text;

/// No value: the parent of the top.
const NO_VALUE: u32 = u32::MAX;

/// A selection is matched on the other side only in files up to this size: both trees are put
/// together for it, while the window waits.
const FOLLOW_BYTES: usize = 16 << 20;

/// One table, array or scalar of the data.
struct Value<'a> {
    kind: NodeKind,
    /// The file's own bytes, unless an escape had to be read.
    key: Cow<'a, str>,
    parent: u32,
    children: Vec<u32>,
    /// The node of the index that says it: its line or its header; for a table that no header
    /// names, the first that mentions it.
    node: NodeId,
    /// Whether a header, an inline table or a line of its own defines it.
    defined: bool,
    span: Range<usize>,
}

/// The data of a TOML document; value 0 is the document's table.
struct Toml<'a> {
    doc: &'a Document,
    values: Vec<Value<'a>>,
}

/// Compares two TOML documents.
pub(crate) fn compare(left: &Document, right: &Document, options: &DiffOptions) -> Comparison {
    let (l, r) = both(left, right);
    compare_values(&l, &r, (left, right), options)
}

/// The node on the other side that the comparison paired with `node` on side `from`
/// (DIFF-46). Puts both trees together again, once per call; `None` in a file larger than
/// [`FOLLOW_BYTES`].
pub(crate) fn counterpart(
    result: &Comparison,
    left: &Document,
    right: &Document,
    from: Side,
    node: NodeId,
) -> Option<NodeId> {
    if left.src.len().max(right.src.len()) > FOLLOW_BYTES {
        return None;
    }
    let (l, r) = both(left, right);
    counterpart_values(result, &l, &r, from, node)
}

// ---------------------------------------------------------------------------------------------

/// The trees of both sides, each built by one thread; both only read (D25).
fn both<'a>(left: &'a Document, right: &'a Document) -> (Toml<'a>, Toml<'a>) {
    std::thread::scope(|s| {
        let right_side = s.spawn(|| Toml::of(right));
        let left_side = Toml::of(left);
        (
            left_side,
            right_side.join().expect("reading the right side"),
        )
    })
}

/// The tables and arrays that a later header or dotted key may go into, by their table and
/// key, while the tree is put together. A key with a value of its own is not among them: TOML
/// lets nothing be added to it.
type Keys<'a> = HashMap<(u32, Cow<'a, str>), u32>;

impl<'a> Toml<'a> {
    fn of(doc: &'a Document) -> Self {
        let mut tree = Self {
            doc,
            values: vec![Value {
                kind: NodeKind::Object,
                key: Cow::default(),
                parent: NO_VALUE,
                children: Vec::new(),
                node: ROOT,
                defined: true,
                span: 0..doc.src.len(),
            }],
        };
        tree.values.reserve(doc.index.len());
        let mut keys = Keys::new();
        for id in doc.index.children(ROOT) {
            match doc.index.node(id).kind {
                kind @ (NodeKind::Table | NodeKind::TableArray) => {
                    let table = tree.header(&mut keys, id, kind == NodeKind::TableArray);
                    for line in doc.index.children(id) {
                        tree.line(&mut keys, table, line);
                    }
                }
                _ => tree.line(&mut keys, 0, id),
            }
        }
        tree.spans();
        tree
    }

    /// The table that the header `node` starts.
    fn header(&mut self, keys: &mut Keys<'a>, node: NodeId, array: bool) -> u32 {
        let doc = self.doc;
        let mut segments = toml_key_segments(&doc.src[doc.index.node(node).name_span()]);
        let Some(last) = segments.pop() else {
            // A header that could not be read: what follows it is its own.
            return self.add(0, NodeKind::Object, Cow::default(), node);
        };
        let mut table = 0;
        for segment in segments {
            table = self.step(keys, table, segment, node);
        }
        let at = (table, last);
        let found = keys.get(&at).copied();
        if array {
            let list = match found {
                Some(v) if self.values[v as usize].kind == NodeKind::Array => v,
                _ => {
                    let v = self.add(table, NodeKind::Array, at.1.clone(), node);
                    keys.insert(at, v);
                    v
                }
            };
            let item = self.add(list, NodeKind::Object, Cow::default(), node);
            self.values[item as usize].defined = true;
            return item;
        }
        let v = match found {
            Some(v) if self.values[v as usize].kind == NodeKind::Object => v,
            _ => {
                let v = self.add(table, NodeKind::Object, at.1.clone(), node);
                keys.insert(at, v);
                v
            }
        };
        let value = &mut self.values[v as usize];
        if !value.defined {
            // Only mentioned before, as `[a.b]` mentions `a`: this is where it is written.
            value.node = node;
            value.span = doc.index.node(node).span();
            value.defined = true;
        }
        v
    }

    /// The table that the segment `key` of a header or a dotted key leads to from `table`: of
    /// an array of tables, its last one.
    fn step(&mut self, keys: &mut Keys<'a>, table: u32, key: Cow<'a, str>, node: NodeId) -> u32 {
        let at = (table, key);
        if let Some(&v) = keys.get(&at) {
            let value = &self.values[v as usize];
            match value.kind {
                NodeKind::Object => return v,
                NodeKind::Array => {
                    if let Some(&last) = value.children.last() {
                        return last;
                    }
                }
                _ => {}
            }
        }
        let v = self.add(table, NodeKind::Object, at.1.clone(), node);
        keys.insert(at, v);
        v
    }

    /// A key-value line of `table`. A key used twice gives two members, which are paired in
    /// order, as for JSON.
    fn line(&mut self, keys: &mut Keys<'a>, table: u32, node: NodeId) {
        let doc = self.doc;
        let raw = &doc.src[doc.index.node(node).name_span()];
        // Most keys are one bare word, which needs no list of segments.
        if let Ok(word) = std::str::from_utf8(raw)
            && word
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            self.value(keys, table, word.into(), node);
            return;
        }
        let mut segments = toml_key_segments(raw);
        let Some(last) = segments.pop() else {
            return;
        };
        let mut table = table;
        for segment in segments {
            table = self.step(keys, table, segment, node);
        }
        self.value(keys, table, last, node);
    }

    /// The value written at `node`, as the member or item `key` of `parent`.
    fn value(&mut self, keys: &mut Keys<'a>, parent: u32, key: Cow<'a, str>, node: NodeId) {
        let doc = self.doc;
        let kind = doc.index.node(node).kind;
        let v = self.add(parent, kind, key, node);
        self.values[v as usize].defined = true;
        // The reader allows 128 inside one another, so this may recurse.
        match kind {
            NodeKind::Object => {
                for line in doc.index.children(node) {
                    self.line(keys, v, line);
                }
            }
            NodeKind::Array => {
                for item in doc.index.children(node) {
                    self.value(keys, v, Cow::default(), item);
                }
            }
            _ => {}
        }
    }

    fn add(&mut self, parent: u32, kind: NodeKind, key: Cow<'a, str>, node: NodeId) -> u32 {
        let v = self.values.len() as u32;
        self.values[parent as usize].children.push(v);
        self.values.push(Value {
            kind,
            key,
            parent,
            children: Vec::new(),
            node,
            defined: false,
            span: self.doc.index.node(node).span(),
        });
        v
    }

    /// Lets a table or an array of tables cover what follows it and belongs to it with only
    /// blank lines and comments between: `[a]` and then `[a.b]` are one stretch of the file.
    fn spans(&mut self) {
        let mut order = Vec::new();
        for v in (1..self.values.len()).rev() {
            if self.values[v].children.is_empty() {
                continue;
            }
            // The children are in file order unless a header came back to an earlier table.
            order.clear();
            order.extend_from_slice(&self.values[v].children);
            let start = |c: &u32| self.values[*c as usize].span.start;
            if !order.is_sorted_by_key(start) {
                order.sort_by_key(start);
            }
            let mut span = self.values[v].span.clone();
            for &c in &order {
                let part = &self.values[c as usize].span;
                if part.start >= span.start && blank(&self.doc.src, span.end, part.start) {
                    span.end = span.end.max(part.end);
                }
            }
            self.values[v].span = span;
        }
    }
}

impl Values for Toml<'_> {
    fn len(&self) -> usize {
        self.values.len()
    }

    fn top(&self) -> Option<u32> {
        Some(0)
    }

    fn kind(&self, id: u32) -> Option<NodeKind> {
        Some(self.values[id as usize].kind)
    }

    fn children(&self, id: u32) -> impl Iterator<Item = u32> {
        self.values[id as usize].children.iter().copied()
    }

    fn parent(&self, id: u32) -> Option<u32> {
        Some(self.values[id as usize].parent).filter(|&p| p != NO_VALUE)
    }

    fn key(&self, id: u32) -> Cow<'_, str> {
        Cow::Borrowed(&self.values[id as usize].key)
    }

    fn span(&self, id: u32) -> Range<usize> {
        self.values[id as usize].span.clone()
    }

    fn content(&self, id: u32) -> usize {
        let node = self.values[id as usize].node;
        if node == ROOT {
            return 0;
        }
        let n = self.doc.index.node(node);
        match n.kind {
            // After the header, or inside the bracket.
            NodeKind::Table | NodeKind::TableArray => n.start as usize + n.head_len as usize,
            NodeKind::Object | NodeKind::Array => n.start as usize + n.head_len as usize + 1,
            _ => n.start as usize,
        }
    }

    fn hash_scalar(&self, id: u32, h: &mut DefaultHasher) {
        let value = &self.values[id as usize];
        let n = self.doc.index.node(value.node);
        let raw = &self.doc.src[n.start as usize + n.head_len as usize..n.end as usize];
        match value.kind {
            NodeKind::String => match plain(raw) {
                Some(text) => h.write(text),
                None => h.write(toml_string_text(raw).as_bytes()),
            },
            NodeKind::Number => h.write(number(raw).as_bytes()),
            NodeKind::DateTime => h.write(date_time(raw).as_bytes()),
            _ => {}
        }
    }

    fn describe(&self, id: u32) -> String {
        let value = &self.values[id as usize];
        match value.kind {
            NodeKind::Object => format!("table ({} keys)", value.children.len()),
            NodeKind::Array => format!("array ({} items)", value.children.len()),
            _ => shorten(&scalar_text(self.doc, value.node, CHARS)),
        }
    }

    fn top_path(&self) -> String {
        String::new()
    }

    fn member_path(&self, path: &str, key: &str) -> String {
        if path.is_empty() {
            written(key).into_owned()
        } else {
            format!("{path}.{}", written(key))
        }
    }

    fn node(&self, id: u32) -> NodeId {
        self.values[id as usize].node
    }

    /// A child comes after its parent, so of the values a node says, this is the innermost.
    fn value_of(&self, node: NodeId) -> Option<u32> {
        let found = self.values.iter().rposition(|v| v.node == node);
        found.filter(|&v| v > 0).map(|v| v as u32)
    }
}

/// The text of a string on one line that has no escape: what stands between its quotes.
fn plain(raw: &[u8]) -> Option<&[u8]> {
    let (&quote, rest) = raw.split_first()?;
    let inner = rest.strip_suffix(&[quote])?;
    (!inner.starts_with(&[quote]) && (quote == b'\'' || !inner.contains(&b'\\'))).then_some(inner)
}

/// Whether the bytes from `from` to `to` are white space and comments only.
fn blank(src: &[u8], from: usize, to: usize) -> bool {
    let mut comment = false;
    src.get(from..to).unwrap_or_default().iter().all(|&b| {
        comment = (comment || b == b'#') && b != b'\n';
        comment || b.is_ascii_whitespace()
    })
}

/// A number as it is compared: an integer by its value, however written (`1_000`, `+1000`,
/// `0x3E8`); a float as written, without `_` and a leading `+`.
fn number(raw: &[u8]) -> String {
    let text: String = String::from_utf8_lossy(raw).replace('_', "");
    let text = text.strip_prefix('+').unwrap_or(&text);
    let (radix, digits) = match text.get(..2) {
        Some("0x") => (16, &text[2..]),
        Some("0o") => (8, &text[2..]),
        Some("0b") => (2, &text[2..]),
        _ => (10, text),
    };
    match i64::from_str_radix(digits, radix) {
        Ok(n) => n.to_string(),
        Err(_) => text.to_string(),
    }
}

/// A date or time as it is compared: `T`, `t` and a space between the two are one, and so are
/// `Z` and `z`.
fn date_time(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw)
        .to_ascii_uppercase()
        .replace(' ', "T")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DocKind;
    use crate::diff::Change;

    fn toml(src: &str) -> Document {
        let doc = Document::from_bytes_as(DocKind::Toml, src.as_bytes().to_vec());
        assert!(doc.index.error.is_none(), "{src}: {:?}", doc.index.error);
        doc
    }

    fn diff(left: &str, right: &str) -> Comparison {
        crate::diff::compare(&toml(left), &toml(right), &DiffOptions::default())
    }

    fn lines(c: &Comparison) -> Vec<String> {
        c.differences.iter().map(|d| d.to_string()).collect()
    }

    /// DATA-23: layout is not a difference: tables written as headers, inline or by dotted
    /// keys, the order of keys and tables, comments, a byte order mark and CRLF.
    #[test]
    fn the_same_data_is_equal_however_it_is_laid_out() {
        let a = "# one\ntitle = \"é\"\n[server]\nport = 8000\nhost = 'h'\n[server.tls]\n\
                 on = true\n[[p]]\nname = \"a\"\n[[p]]\nname = \"b\"\n";
        let b = "\u{FEFF}p = [ { name = \"a\" }, { name = 'b' } ]\r\n\
                 server.tls.on = true # two\r\nserver.host = \"h\"\r\n\
                 server.port = 0x1F40\r\n\"title\" = \"\\u00e9\"\r\n";
        assert_eq!(lines(&diff(a, b)), [""; 0]);
        assert!(diff(a, a).is_equal());
        // A table defined after one of its sub-tables is one table.
        assert!(diff("[a.b]\nx = 1\n[a]\ny = 2\n", "[a]\ny = 2\nb = { x = 1 }\n").is_equal());
    }

    /// DATA-23: integers are compared by value and floats as written; strings by their text.
    #[test]
    fn values_differ_by_what_they_say() {
        assert!(diff("a = 1_000", "a = +1000").is_equal());
        assert!(diff("a = 1979-05-27T07:32:00Z", "a = 1979-05-27 07:32:00z").is_equal());
        assert!(diff("a = \"\"\"\nx\"\"\"", "a = 'x'").is_equal());
        for (a, b) in [
            ("a = 1", "a = 1.0"),
            ("a = 1.50", "a = 1.5"),
            ("a = 1", "a = \"1\""),
            ("a = 1979-05-27", "a = \"1979-05-27\""),
            ("a = true", "a = false"),
        ] {
            assert_eq!(diff(a, b).differences.len(), 1, "{a} / {b}");
        }
    }

    /// DATA-23: a difference is named by its path, and its range is where each side says it.
    #[test]
    fn differences_have_paths_and_ranges() {
        let a = "[server]\nport = 80\nold = 1\n\n[[p]]\nname = \"a\"\n\n[[p]]\nname = \"b\"\n";
        let b = "[server]\nport = 81\n\n[[p]]\nname = \"a\"\n\n[[p]]\nname = \"c\"\n\
                 \n[extra]\n\"k y\" = 1\n[extra.more]\n";
        let (l, r) = (toml(a), toml(b));
        let c = crate::diff::compare(&l, &r, &DiffOptions::default());
        assert_eq!(
            lines(&c),
            [
                r#"~ server.port: "80" -> "81""#,
                r#"- server.old: "1""#,
                r#"~ p[1].name: "\"b\"" -> "\"c\"""#,
                r#"+ extra: "table (2 keys)""#,
            ]
        );
        let text = |doc: &Document, range: &Range<usize>| {
            String::from_utf8(doc.src[range.clone()].to_vec()).unwrap()
        };
        assert_eq!(
            text(&l, c.differences[0].left.as_ref().unwrap()),
            "port = 80"
        );
        // A table covers its header and the sub-table that follows it.
        let added = c.differences[3].right.as_ref().unwrap();
        assert_eq!(text(&r, added), "[extra]\n\"k y\" = 1\n[extra.more]");
        assert_eq!(c.differences[1].change, Change::Removed);
        let place = c.differences[1].place.unwrap();
        assert_eq!(&r.src[place.at - 2..place.at], b"81");
    }

    /// DATA-20: a table inserted in an array of tables is one addition.
    #[test]
    fn an_inserted_table_is_one_addition() {
        let c = diff(
            "[[p]]\nn = 1\n[[p]]\nn = 3\n",
            "[[p]]\nn = 1\n[[p]]\nn = 2\n[[p]]\nn = 3\n",
        );
        assert_eq!(lines(&c), [r#"+ p[1]: "table (1 keys)""#]);
    }

    /// DIFF-46: a row finds its counterpart, however the other side writes it.
    #[test]
    fn a_row_finds_its_counterpart() {
        let l = toml("[server]\nport = 80\n[[p]]\nn = 1\n[[p]]\nn = 2\n");
        let r = toml("server.port = 81\np = [{ n = 0 }, { n = 1 }, { n = 2 }]\n");
        let c = crate::diff::compare(&l, &r, &DiffOptions::default());
        let find = |doc: &Document, needle: &str| {
            let at = doc
                .src
                .windows(needle.len())
                .position(|w| w == needle.as_bytes())
                .unwrap() as u64;
            (0..doc.index.len() as NodeId)
                .rfind(|&id| id != ROOT && doc.index.node(id).start == at)
                .unwrap()
        };
        let other = |needle: &str| {
            let node = find(&l, needle);
            let there = counterpart(&c, &l, &r, Side::Left, node)?;
            Some(r.src[r.index.node(there).span()].to_vec())
        };
        assert_eq!(other("port").unwrap(), b"server.port = 81");
        assert_eq!(other("n = 2").unwrap(), b"n = 2");
        // The second `[[p]]` is the third item on the right.
        let second = l.index.children(ROOT).nth(2).unwrap();
        let there = counterpart(&c, &l, &r, Side::Left, second).unwrap();
        assert_eq!(&r.src[r.index.node(there).span()], b"{ n = 2 }");
        // The item only on the right has none.
        assert_eq!(
            counterpart(&c, &l, &r, Side::Right, find(&r, "n = 0")),
            None
        );
    }

    /// DIFF-46: in a very large file a selection is not matched, rather than keep the window
    /// waiting.
    #[test]
    fn a_very_large_file_is_not_matched_row_by_row() {
        let small = "a = 1
";
        let large = format!(
            "{small}#{}
",
            "x".repeat(FOLLOW_BYTES)
        );
        for (text, found) in [(small.to_string(), true), (large, false)] {
            let (l, r) = (toml(&text), toml(&text));
            let c = crate::diff::compare(&l, &r, &DiffOptions::default());
            let row = l.index.children(ROOT).next().unwrap();
            let there = counterpart(&c, &l, &r, Side::Left, row);
            assert_eq!(there.is_some(), found);
        }
    }

    /// Times a comparison of a large file with a copy that has two changes:
    /// `XML_ATLAS_BENCH=path cargo test -p xml-atlas-engine --release diff_toml::tests::measure
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a large file"]
    #[allow(clippy::print_stdout)]
    fn measure() {
        use std::time::Instant;
        let path = std::env::var("XML_ATLAS_BENCH").expect("XML_ATLAS_BENCH");
        let left = Document::open(&path).unwrap();
        let mut bytes = left.src.to_vec();
        for from in [bytes.len() / 2, bytes.len() - bytes.len() / 10] {
            // A letter of a value, so that the file stays right.
            let at = from
                + bytes[from..]
                    .windows(6)
                    .position(|w| w == b"\"crate")
                    .unwrap()
                + 1;
            bytes[at] = b'k';
        }
        let right = Document::from_bytes_as(DocKind::Toml, bytes);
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
