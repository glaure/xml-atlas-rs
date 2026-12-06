//! The JSON reader (D57, DATA-4): strict JSON, RFC 8259, into the same [`Index`] as XML.
//!
//! One node for each value. A value that is a member of an object has its key in the node: the
//! node starts at the key's opening quote, [`Node::name_len`] is the length of the key's text
//! between the quotes (as written, escapes not decoded), and [`Node::head_len`] reaches from
//! the node's start to the value's first byte. An array item, or the top value, has
//! `head_len` 0. So [`Node::name_span`] is the key for a member, as it is the name of an
//! element.
//!
//! Reading stops at the first error: the nodes read so far stay, the containers still open
//! end where it is, and [`Index::error`] says what and where.

use std::fmt;

use memchr::memchr2;

use crate::{
    Folded, Index, MAX_NAME_LEN, NONE, Node, NodeId, NodeKind, ParseError, ParseReason, ROOT,
    UTF8_BOM, WideChildren,
};

/// What is wrong with text that is not strict JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsonError {
    /// A value was expected: `{`, `[`, a string, a number, `true`, `false` or `null`.
    ExpectedValue,
    /// A member of an object starts with a string, its key.
    ExpectedKey,
    ExpectedColon,
    /// After a value of an array: `,` or `]`; of an object: `,` or `}`.
    ExpectedCommaOrEnd {
        object: bool,
    },
    /// A comma before `]` or `}`.
    TrailingComma,
    /// `//` or `/*`: JSON has no comments.
    Comment,
    BadEscape,
    /// A control character (below U+0020) inside a string must be written as an escape.
    ControlInString,
    UnterminatedString,
    BadNumber,
    /// Something after the value that fills the document (JSON Lines is not supported).
    ExtraValue,
    /// A key longer than `max` bytes.
    KeyTooLong {
        max: usize,
    },
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ExpectedValue => "expecting a value",
            Self::ExpectedKey => "expecting a string as the key",
            Self::ExpectedColon => "expecting a colon",
            Self::ExpectedCommaOrEnd { object: true } => "expecting a comma or }",
            Self::ExpectedCommaOrEnd { object: false } => "expecting a comma or ]",
            Self::TrailingComma => "a comma before the end of the object or array",
            Self::Comment => "JSON has no comments",
            Self::BadEscape => "not an escape of JSON",
            Self::ControlInString => "a control character in a string must be escaped",
            Self::UnterminatedString => "the string is not closed",
            Self::BadNumber => "not a number of JSON",
            Self::ExtraValue => "more text after the value",
            Self::KeyTooLong { max } => return write!(f, "key longer than {max} bytes"),
        })
    }
}

/// An object or array still open: its node, and whether it is an object.
struct Open {
    id: NodeId,
    object: bool,
}

/// A member's key, found before its value: where the key starts, how long its text is, and
/// where the value starts.
#[derive(Clone, Copy)]
struct Key {
    start: usize,
    len: usize,
}

struct Reader<'s> {
    src: &'s [u8],
    nodes: Vec<Node>,
    open: Vec<Open>,
    values: u32,
    max_depth: u16,
}

/// Builds the index of the JSON in `src`. Never fails; see [`Index::error`].
pub fn index(src: &[u8]) -> Index {
    let base = if src.starts_with(UTF8_BOM) {
        UTF8_BOM.len()
    } else {
        0
    };
    let mut nodes = Vec::with_capacity(src.len() / 24 + 1);
    nodes.push(Node {
        start: 0,
        end: src.len() as u64,
        parent: NONE,
        descendants: 0,
        head_len: 0,
        name_len: 0,
        kind: NodeKind::Document,
        folded: Folded::No,
    });
    let mut reader = Reader {
        src,
        nodes,
        open: Vec::new(),
        values: 0,
        max_depth: 0,
    };
    let mut errors = Vec::new();
    if let Err((offset, reason)) = reader.run(base) {
        errors.push(ParseError {
            offset: offset as u64,
            reason: ParseReason::Json(reason),
        });
    }
    // Text that is not UTF-8 is read as bytes; it is also said.
    if let Err(e) = std::str::from_utf8(&src[base..]) {
        errors.push(ParseError {
            offset: (base + e.valid_up_to()) as u64,
            reason: ParseReason::NotUtf8(e),
        });
    }
    errors.sort_by_key(|e| e.offset);
    errors.truncate(crate::MAX_ERRORS);
    reader.nodes.shrink_to_fit();
    let mut errors = errors.into_iter();
    Index {
        nodes: reader.nodes,
        error: errors.next(),
        more_errors: errors.collect(),
        element_count: reader.values,
        max_depth: reader.max_depth,
        last_splice: None,
        wide: WideChildren::default(),
    }
}

impl Reader<'_> {
    /// Reads the whole text from `i`. On an error, the open containers end at it.
    fn run(&mut self, i: usize) -> Result<(), (usize, JsonError)> {
        let end = self.src.len();
        let result = self.read(i);
        if let Err((at, _)) = &result {
            let at = (*at).min(end) as u64;
            while let Some(open) = self.open.pop() {
                self.close(open.id, at);
            }
        }
        // The document node ends where the source does, whatever was read.
        self.close(ROOT, end as u64);
        result
    }

    fn read(&mut self, mut i: usize) -> Result<(), (usize, JsonError)> {
        let src = self.src;
        i = skip_white(src, i);
        let mut key = None;
        loop {
            // A value is expected at `i`.
            let start = key.map_or(i, |k: Key| k.start);
            let head = i - start;
            let name_len = key.map_or(0, |k| k.len);
            key = None;
            match src.get(i) {
                Some(b'{') | Some(b'[') => {
                    let object = src[i] == b'{';
                    let kind = if object {
                        NodeKind::Object
                    } else {
                        NodeKind::Array
                    };
                    let id = self.add(kind, start, i, head, name_len);
                    self.open.push(Open { id, object });
                    let depth = u16::try_from(self.open.len()).unwrap_or(u16::MAX);
                    self.max_depth = self.max_depth.max(depth);
                    i = skip_white(src, i + 1);
                    let close = if object { b'}' } else { b']' };
                    if src.get(i) == Some(&close) {
                        self.open.pop();
                        self.close(id, i as u64 + 1);
                        i = skip_white(src, i + 1);
                    } else if object {
                        (key, i) = self.key(i)?;
                        continue;
                    } else {
                        continue;
                    }
                }
                Some(b'"') => {
                    let end = string(src, i)?;
                    self.add_scalar(NodeKind::String, start, end, head, name_len);
                    i = skip_white(src, end);
                }
                Some(b'-' | b'0'..=b'9') => {
                    let end = number(src, i)?;
                    self.add_scalar(NodeKind::Number, start, end, head, name_len);
                    i = skip_white(src, end);
                }
                Some(b't') => i = self.word(b"true", NodeKind::True, (start, i, head, name_len))?,
                Some(b'f') => {
                    i = self.word(b"false", NodeKind::False, (start, i, head, name_len))?
                }
                Some(b'n') => i = self.word(b"null", NodeKind::Null, (start, i, head, name_len))?,
                Some(b'/') => return Err((i, comment_or(src, i))),
                _ => return Err((i, JsonError::ExpectedValue)),
            }
            // A value is complete; what comes after it depends on what is open.
            loop {
                let Some(top) = self.open.last() else {
                    return if i < src.len() {
                        Err((
                            i,
                            if src[i] == b'/' {
                                JsonError::Comment
                            } else {
                                JsonError::ExtraValue
                            },
                        ))
                    } else {
                        Ok(())
                    };
                };
                let object = top.object;
                match src.get(i) {
                    Some(b',') => {
                        let at = i;
                        i = skip_white(src, i + 1);
                        let close = if object { b'}' } else { b']' };
                        if src.get(i) == Some(&close) {
                            return Err((at, JsonError::TrailingComma));
                        }
                        if object {
                            (key, i) = self.key(i)?;
                        }
                        break;
                    }
                    Some(&c) if c == if object { b'}' } else { b']' } => {
                        let id = self.open.pop().expect("an open container").id;
                        self.close(id, i as u64 + 1);
                        i = skip_white(src, i + 1);
                    }
                    Some(b'/') => return Err((i, comment_or(src, i))),
                    _ => return Err((i, JsonError::ExpectedCommaOrEnd { object })),
                }
            }
        }
    }

    /// Reads a member's key at `i` and the colon after it; returns the key and where the
    /// value starts.
    fn key(&self, i: usize) -> Result<(Option<Key>, usize), (usize, JsonError)> {
        let src = self.src;
        match src.get(i) {
            Some(b'"') => {}
            Some(b'/') => return Err((i, comment_or(src, i))),
            _ => return Err((i, JsonError::ExpectedKey)),
        }
        let end = string(src, i)?;
        let len = end - i - 2;
        if len > MAX_NAME_LEN {
            return Err((i, JsonError::KeyTooLong { max: MAX_NAME_LEN }));
        }
        let at = skip_white(src, end);
        if src.get(at) != Some(&b':') {
            return Err((at, JsonError::ExpectedColon));
        }
        Ok((Some(Key { start: i, len }), skip_white(src, at + 1)))
    }

    fn word(
        &mut self,
        word: &[u8],
        kind: NodeKind,
        (start, at, head, name_len): (usize, usize, usize, usize),
    ) -> Result<usize, (usize, JsonError)> {
        let src = self.src;
        let end = at + word.len();
        if src.get(at..end) != Some(word) || src.get(end).is_some_and(u8::is_ascii_alphanumeric) {
            return Err((at, JsonError::ExpectedValue));
        }
        self.add_scalar(kind, start, end, head, name_len);
        Ok(skip_white(src, end))
    }

    fn add(
        &mut self,
        kind: NodeKind,
        start: usize,
        value: usize,
        head: usize,
        name_len: usize,
    ) -> NodeId {
        debug_assert_eq!(start + head, value);
        let id = self.nodes.len() as NodeId;
        let parent = self.open.last().map_or(ROOT, |o| o.id);
        self.values += 1;
        self.nodes.push(Node {
            start: start as u64,
            end: value as u64,
            parent,
            descendants: 0,
            head_len: head as u32,
            name_len: name_len as u16,
            kind,
            folded: Folded::No,
        });
        id
    }

    fn add_scalar(
        &mut self,
        kind: NodeKind,
        start: usize,
        end: usize,
        head: usize,
        name_len: usize,
    ) {
        let id = self.add(kind, start, start + head, head, name_len);
        self.nodes[id as usize].end = end as u64;
    }

    /// Ends node `id` at byte `end`; its subtree is everything added since.
    fn close(&mut self, id: NodeId, end: u64) {
        let descendants = (self.nodes.len() - 1 - id as usize) as u32;
        let n = &mut self.nodes[id as usize];
        n.end = end;
        n.descendants = descendants;
    }
}

fn skip_white(src: &[u8], mut i: usize) -> usize {
    while let Some(b' ' | b'\t' | b'\n' | b'\r') = src.get(i) {
        i += 1;
    }
    i
}

fn comment_or(src: &[u8], i: usize) -> JsonError {
    if matches!(src.get(i + 1), Some(b'/' | b'*')) {
        JsonError::Comment
    } else {
        JsonError::ExpectedValue
    }
}

/// The end of the string whose opening quote is at `i`.
fn string(src: &[u8], i: usize) -> Result<usize, (usize, JsonError)> {
    let mut at = i + 1;
    loop {
        let Some(found) = memchr2(b'"', b'\\', &src[at..]) else {
            return Err((i, JsonError::UnterminatedString));
        };
        let stop = at + found;
        if let Some(c) = src[at..stop].iter().position(|&b| b < 0x20) {
            return Err((at + c, JsonError::ControlInString));
        }
        if src[stop] == b'"' {
            return Ok(stop + 1);
        }
        match src.get(stop + 1) {
            Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => at = stop + 2,
            Some(b'u')
                if src
                    .get(stop + 2..stop + 6)
                    .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) =>
            {
                at = stop + 6;
            }
            _ => return Err((stop, JsonError::BadEscape)),
        }
    }
}

/// The end of the number at `i`: `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`.
fn number(src: &[u8], i: usize) -> Result<usize, (usize, JsonError)> {
    let digits = |mut at: usize| {
        let from = at;
        while src.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        (at > from).then_some(at)
    };
    let bad = Err((i, JsonError::BadNumber));
    let mut at = if src[i] == b'-' { i + 1 } else { i };
    match src.get(at) {
        Some(b'0') => at += 1,
        Some(b'1'..=b'9') => at = digits(at).expect("a digit"),
        _ => return bad,
    }
    if src.get(at) == Some(&b'.') {
        match digits(at + 1) {
            Some(end) => at = end,
            None => return bad,
        }
    }
    if let Some(b'e' | b'E') = src.get(at) {
        let mut sign = at + 1;
        if let Some(b'+' | b'-') = src.get(sign) {
            sign += 1;
        }
        match digits(sign) {
            Some(end) => at = end,
            None => return bad,
        }
    }
    // `01`, `1.5.2` and `12abc` are one wrong number, not a number and something else.
    if src
        .get(at)
        .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
    {
        return bad;
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One line per node: depth, kind, key, and the value's text for a scalar.
    fn dump(src: &[u8]) -> (Vec<String>, Index) {
        let index = index(src);
        let mut lines = Vec::new();
        let mut depth = vec![0usize; index.nodes.len()];
        for (id, n) in index.nodes.iter().enumerate().skip(1) {
            depth[id] = depth[n.parent as usize] + 1;
            let key = if n.head_len > 0 {
                format!("{} = ", String::from_utf8_lossy(&src[n.name_span()]))
            } else {
                String::new()
            };
            let value = match n.kind {
                NodeKind::Object | NodeKind::Array => format!("{:?}", n.kind),
                _ => String::from_utf8_lossy(
                    &src[n.start as usize + n.head_len as usize..n.end as usize],
                )
                .into_owned(),
            };
            lines.push(format!("{}{key}{value}", " ".repeat(depth[id] - 1)));
        }
        (lines, index)
    }

    #[test]
    fn a_document_is_one_node_for_each_value() {
        let (lines, index) =
            dump(br#"{"id":7,"tags":["a","b"],"price":1.50,"note":null,"ok":true}"#);
        assert_eq!(
            lines,
            [
                "Object",
                " id = 7",
                " tags = Array",
                "  \"a\"",
                "  \"b\"",
                " price = 1.50",
                " note = null",
                " ok = true"
            ]
        );
        assert!(index.error.is_none());
        let root = &index.nodes[1];
        assert_eq!((root.start, root.descendants), (0, 7));
        assert_eq!(index.nodes[ROOT as usize].descendants, 8);
        // Subtrees are runs: `tags` holds the next two nodes, and its next sibling follows.
        assert_eq!(index.nodes[3].descendants, 2);
        assert_eq!(index.nodes[3 + 1 + 2].kind, NodeKind::Number);
        assert_eq!(index.nodes[4].kind, NodeKind::String);
        assert_eq!(index.nodes[8].kind, NodeKind::True);
    }

    #[test]
    fn empty_containers_and_deep_nesting() {
        let (lines, index) = dump(b"[{}, [], {\"a\": {}}]");
        assert_eq!(
            lines,
            ["Array", " Object", " Array", " Object", "  a = Object"]
        );
        assert!(index.error.is_none());
        assert_eq!(index.max_depth, 3);
        // 100,000 levels need no recursion.
        let mut deep = vec![b'['; 100_000];
        deep.extend(vec![b']'; 100_000]);
        let deep = super::index(&deep);
        assert!(deep.error.is_none());
        assert_eq!(deep.nodes.len(), 100_001);
        assert_eq!(deep.nodes[1].descendants, 99_999);
    }

    #[test]
    fn a_byte_order_mark_crlf_and_non_ascii_keys() {
        let mut src = UTF8_BOM.to_vec();
        src.extend_from_slice("{\r\n  \"Grüße\": \"日本\",\r\n  \"\": 1\r\n}\r\n".as_bytes());
        let (lines, index) = dump(&src);
        assert_eq!(lines, ["Object", " Grüße = \"日本\"", "  = 1"]);
        assert!(index.error.is_none());
        // The empty key is a key: `head_len` says so, `name_len` is 0.
        let empty = &index.nodes[3];
        assert_eq!((empty.name_len, empty.head_len > 0), (0, true));
        // The document node ends at the end of the source, the value before the final line.
        assert_eq!(index.nodes[0].end, src.len() as u64);
    }

    fn first_error(src: &[u8]) -> (u64, String) {
        let index = index(src);
        let e = index.error.expect("an error");
        (e.offset, e.reason.to_string())
    }

    #[test]
    fn errors_say_what_and_where() {
        assert_eq!(
            first_error(b"[1, 2,]"),
            (5, "a comma before the end of the object or array".into())
        );
        assert_eq!(first_error(b"{\"a\": 1,}").0, 7);
        assert_eq!(first_error(b"{\"a\" 1}"), (5, "expecting a colon".into()));
        assert_eq!(
            first_error(b"{a: 1}"),
            (1, "expecting a string as the key".into())
        );
        assert_eq!(first_error(b"[1 2]"), (3, "expecting a comma or ]".into()));
        assert_eq!(
            first_error(b"{\"a\": 1 \"b\": 2}").1,
            "expecting a comma or }"
        );
        assert_eq!(
            first_error(b"[1, // one\n 2]"),
            (4, "JSON has no comments".into())
        );
        assert_eq!(first_error(b"/* a */ {}").1, "JSON has no comments");
        assert_eq!(
            first_error(b"{} {}"),
            (3, "more text after the value".into())
        );
        assert_eq!(first_error(b"{} // end").1, "JSON has no comments");
        assert_eq!(first_error(b"\"abc").1, "the string is not closed");
        assert_eq!(first_error(b"\"a\\qb\"").1, "not an escape of JSON");
        assert_eq!(first_error(b"\"a\\u12G4\"").1, "not an escape of JSON");
        assert_eq!(
            first_error(b"\"a\tb\"").1,
            "a control character in a string must be escaped"
        );
        assert_eq!(first_error(b"").1, "expecting a value");
        assert_eq!(first_error(b"  \n").1, "expecting a value");
        assert_eq!(first_error(b"[tru]").1, "expecting a value");
        assert_eq!(first_error(b"[nulls]").1, "expecting a value");
        for bad in [
            "01", "1.", ".5", "-", "1e", "1e+", "+1", "1.5.2", "12abc", "--1", "NaN",
        ] {
            assert!(index(bad.as_bytes()).error.is_some(), "{bad}");
        }
        for good in [
            "0",
            "-0",
            "1.50",
            "1e5",
            "1E-5",
            "-12.5e+3",
            "123456789012345678901234567890",
        ] {
            assert!(index(good.as_bytes()).error.is_none(), "{good}");
        }
    }

    #[test]
    fn what_was_read_before_an_error_stays_with_its_containers_closed() {
        let (lines, index) = dump(b"{\"a\": [1, 2, 3 x");
        assert_eq!(lines, ["Object", " a = Array", "  1", "  2", "  3"]);
        let e = index.error.as_ref().expect("an error");
        assert_eq!(e.offset, 15);
        assert_eq!(index.nodes[1].end, 15);
        assert_eq!(index.nodes[2].end, 15);
        assert_eq!(index.nodes[0].descendants, 5);
    }

    #[test]
    fn bytes_that_are_not_utf8_are_said_and_read_anyway() {
        let index = index(b"{\"a\": \"\xFF\"}");
        let e = index.error.as_ref().expect("an error");
        assert_eq!(e.offset, 7);
        assert!(matches!(e.reason, ParseReason::NotUtf8(_)));
        assert_eq!(index.nodes.len(), 3);
    }

    #[test]
    fn a_key_with_escapes_is_kept_as_written() {
        let src = br#"{"a\"b\u00e9": true}"#;
        let (lines, _) = dump(src);
        assert_eq!(lines[1], r#" a\"b\u00e9 = true"#);
    }

    /// `XML_ATLAS_BENCH=path cargo test -p xml-atlas-xml --release measure -- --ignored --nocapture`
    /// times the reader on a file (AGENTS.md rule 1; DATA-17). `.xml` files go through the XML
    /// index, to compare.
    #[test]
    #[ignore = "a measurement, not a test"]
    fn measure() {
        let Ok(path) = std::env::var("XML_ATLAS_BENCH") else {
            return;
        };
        let src = std::fs::read(&path).expect("the file");
        let xml = path.ends_with(".xml");
        let mut times = Vec::new();
        let mut nodes = 0;
        for _ in 0..7 {
            let t = std::time::Instant::now();
            let index = if xml {
                crate::index(&src)
            } else {
                super::index(&src)
            };
            times.push(t.elapsed());
            assert!(index.error.is_none(), "{:?}", index.error);
            nodes = index.nodes.len();
        }
        times.sort();
        println!(
            "{path}: {} MiB, {nodes} nodes, best {:?}, median {:?}, {:.0} MiB/s",
            src.len() >> 20,
            times[0],
            times[3],
            src.len() as f64 / (1 << 20) as f64 / times[3].as_secs_f64()
        );
    }
}
