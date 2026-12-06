//! The JSON reader (D57, DATA-4): strict JSON, RFC 8259, into the same [`Index`] as XML.
//!
//! One node for each value. A value that is a member of an object has its key in the node: the
//! node starts at the key's opening quote, [`Node::name_len`] is the length of the key's text
//! between the quotes (as written, escapes not decoded), and [`Node::head_len`] reaches from
//! the node's start to the value's first byte. An array item, or the top value, has
//! `head_len` 0. So [`Node::name_span`] is the key for a member, as it is the name of an
//! element.
//!
//! After an error the reader goes on (DATA-3): it skips to the next `,`, `}` or `]` and reads
//! from there, so the members after a broken one are still nodes. What it skipped has no
//! nodes. A key used twice in one object is not an error but a warning ([`Index::warnings`]),
//! compared as written.

use std::collections::HashSet;
use std::fmt;

use memchr::memchr2;

use crate::{
    Folded, Index, MAX_ERRORS, MAX_NAME_LEN, NONE, Node, NodeId, NodeKind, ParseError, ParseReason,
    ROOT, UTF8_BOM, WideChildren,
};

/// An object with more keys than this checks repeats with a hash set, not by comparing.
const FEW_KEYS: usize = 16;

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
    /// A warning, not an error: the key at this offset is used twice in one object. Both
    /// members are read. The key is the text at the offset.
    DuplicateKey,
}

impl JsonError {
    /// Whether this is a warning: text that is JSON, but probably not what was meant.
    pub fn is_warning(&self) -> bool {
        matches!(self, Self::DuplicateKey)
    }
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
            Self::DuplicateKey => "a key is used twice in the object",
        })
    }
}

/// An object or array still open.
struct Open<'s> {
    id: NodeId,
    object: bool,
    /// Where this object's keys start in [`Reader::keys`].
    keys_from: usize,
    /// Its keys, once there are more than [`FEW_KEYS`].
    set: Option<HashSet<&'s [u8]>>,
}

/// A member's key, found before its value: where the key starts and how long its text is.
#[derive(Clone, Copy)]
struct Key {
    start: usize,
    len: usize,
}

/// What the reader does next.
enum State {
    /// A value is at this byte; the key is the one of the member it belongs to.
    Value(Option<Key>, usize),
    /// A value was read; what follows it is at this byte.
    After(usize),
    Done,
}

type Fail = (usize, JsonError);

struct Reader<'s> {
    src: &'s [u8],
    nodes: Vec<Node>,
    open: Vec<Open<'s>>,
    /// The keys of the objects still open, one after the other.
    keys: Vec<&'s [u8]>,
    errors: Vec<ParseError>,
    warnings: Vec<ParseError>,
    values: u32,
    max_depth: u16,
    /// Where the last recovery started to look: the next one starts after it.
    floor: Option<usize>,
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
        keys: Vec::new(),
        errors: Vec::new(),
        warnings: Vec::new(),
        values: 0,
        max_depth: 0,
        floor: None,
    };
    reader.read(base);
    // Text that is not UTF-8 is read as bytes; it is also said.
    if let Err(e) = std::str::from_utf8(&src[base..]) {
        reader.errors.push(ParseError {
            offset: (base + e.valid_up_to()) as u64,
            reason: ParseReason::NotUtf8(e),
        });
    }
    let mut errors = reader.errors;
    errors.sort_by_key(|e| e.offset);
    errors.truncate(MAX_ERRORS);
    let mut warnings = reader.warnings;
    warnings.sort_by_key(|e| e.offset);
    reader.nodes.shrink_to_fit();
    let mut errors = errors.into_iter();
    Index {
        nodes: reader.nodes,
        error: errors.next(),
        more_errors: errors.collect(),
        warnings,
        element_count: reader.values,
        max_depth: reader.max_depth,
        last_splice: None,
        wide: WideChildren::default(),
    }
}

impl<'s> Reader<'s> {
    fn read(&mut self, base: usize) {
        let mut state = State::Value(None, self.white(base));
        loop {
            let next = match state {
                State::Done => break,
                State::Value(key, i) => self.value(key, i),
                State::After(i) => self.after(i),
            };
            state = match next {
                Ok(state) => state,
                Err((at, reason)) => self.fail(at, reason),
            };
        }
        // What is still open ends with the text.
        let end = self.src.len() as u64;
        while let Some(open) = self.open.pop() {
            self.close(open.id, end);
        }
        self.close(ROOT, end);
    }

    /// Reads the value at `i`.
    fn value(&mut self, key: Option<Key>, i: usize) -> Result<State, Fail> {
        let src = self.src;
        let start = key.map_or(i, |k| k.start);
        let head = i - start;
        let name_len = key.map_or(0, |k| k.len);
        match src.get(i) {
            Some(&c @ (b'{' | b'[')) => {
                let object = c == b'{';
                let kind = if object {
                    NodeKind::Object
                } else {
                    NodeKind::Array
                };
                let id = self.add(kind, start, i, head, name_len);
                self.open.push(Open {
                    id,
                    object,
                    keys_from: self.keys.len(),
                    set: None,
                });
                let depth = u16::try_from(self.open.len()).unwrap_or(u16::MAX);
                self.max_depth = self.max_depth.max(depth);
                let at = self.white(i + 1);
                if src.get(at) == Some(&if object { b'}' } else { b']' }) {
                    self.pop(at as u64 + 1);
                    Ok(State::After(self.white(at + 1)))
                } else if object {
                    let (key, at) = self.key(at)?;
                    Ok(State::Value(key, at))
                } else {
                    Ok(State::Value(None, at))
                }
            }
            Some(b'"') => {
                let end = string(src, i, &mut self.errors)?;
                self.add_scalar(NodeKind::String, start, end, head, name_len);
                Ok(State::After(self.white(end)))
            }
            Some(b'-' | b'0'..=b'9') => {
                let end = number(src, i)?;
                self.add_scalar(NodeKind::Number, start, end, head, name_len);
                Ok(State::After(self.white(end)))
            }
            Some(b't') => self.word(b"true", NodeKind::True, (start, i, head, name_len)),
            Some(b'f') => self.word(b"false", NodeKind::False, (start, i, head, name_len)),
            Some(b'n') => self.word(b"null", NodeKind::Null, (start, i, head, name_len)),
            Some(b'/') => Err((i, comment_or(src, i, JsonError::ExpectedValue))),
            _ => Err((i, JsonError::ExpectedValue)),
        }
    }

    /// What follows a value, at `i`: a comma and the next one, or the end of its container.
    fn after(&mut self, i: usize) -> Result<State, Fail> {
        let src = self.src;
        let Some(top) = self.open.last() else {
            return if i < src.len() {
                Err((i, comment_or(src, i, JsonError::ExtraValue)))
            } else {
                Ok(State::Done)
            };
        };
        let object = top.object;
        match src.get(i) {
            Some(b',') => {
                let next = self.white(i + 1);
                if src.get(next) == Some(&if object { b'}' } else { b']' }) {
                    return Err((i, JsonError::TrailingComma));
                }
                if object {
                    let (key, at) = self.key(next)?;
                    Ok(State::Value(key, at))
                } else {
                    Ok(State::Value(None, next))
                }
            }
            Some(&c @ (b'}' | b']')) => {
                let closes_object = c == b'}';
                if closes_object == object {
                    self.pop(i as u64 + 1);
                } else if let Some(outer) =
                    self.open.iter().rposition(|o| o.object == closes_object)
                {
                    // It closes a container further out: those inside it were not closed.
                    self.error(i, JsonError::ExpectedCommaOrEnd { object });
                    while self.open.len() > outer {
                        self.pop(i as u64 + 1);
                    }
                } else {
                    return Err((i, JsonError::ExpectedCommaOrEnd { object }));
                }
                Ok(State::After(self.white(i + 1)))
            }
            Some(b'/') => Err((
                i,
                comment_or(src, i, JsonError::ExpectedCommaOrEnd { object }),
            )),
            _ => Err((i, JsonError::ExpectedCommaOrEnd { object })),
        }
    }

    /// Reads a member's key at `i` and the colon after it; returns the key and where the
    /// value starts.
    fn key(&mut self, i: usize) -> Result<(Option<Key>, usize), Fail> {
        let src = self.src;
        match src.get(i) {
            Some(b'"') => {}
            Some(b'/') => return Err((i, comment_or(src, i, JsonError::ExpectedKey))),
            _ => return Err((i, JsonError::ExpectedKey)),
        }
        let end = string(src, i, &mut self.errors)?;
        let len = end - i - 2;
        if len > MAX_NAME_LEN {
            return Err((i, JsonError::KeyTooLong { max: MAX_NAME_LEN }));
        }
        let at = self.white(end);
        if src.get(at) != Some(&b':') {
            return Err((at, JsonError::ExpectedColon));
        }
        self.note_key(&src[i + 1..end - 1], i);
        Ok((Some(Key { start: i, len }), self.white(at + 1)))
    }

    /// Remembers `text`, the key at `at`, as used in the innermost object, and warns when it
    /// was there already.
    fn note_key(&mut self, text: &'s [u8], at: usize) {
        let open = self.open.last_mut().expect("a key is inside an object");
        let repeated = match &mut open.set {
            Some(set) => !set.insert(text),
            None => {
                if self.keys[open.keys_from..].contains(&text) {
                    true
                } else {
                    self.keys.push(text);
                    if self.keys.len() - open.keys_from > FEW_KEYS {
                        open.set = Some(self.keys[open.keys_from..].iter().copied().collect());
                        self.keys.truncate(open.keys_from);
                    }
                    false
                }
            }
        };
        if repeated && self.warnings.len() < MAX_ERRORS {
            self.warnings.push(ParseError {
                offset: at as u64,
                reason: ParseReason::Json(JsonError::DuplicateKey),
            });
        }
    }

    /// An error at `at`: it is kept, and reading goes on from the next place that can
    /// continue (DATA-3).
    fn fail(&mut self, at: usize, reason: JsonError) -> State {
        let trailing = reason == JsonError::TrailingComma;
        self.error(at, reason);
        if self.errors.len() >= MAX_ERRORS || self.open.is_empty() {
            return State::Done;
        }
        if trailing {
            self.floor = Some(at);
            return State::After(self.white(at + 1));
        }
        // Each recovery starts after the last one, so an error found again cannot loop.
        let from = self.floor.map_or(at, |f| at.max(f + 1));
        self.floor = Some(from);
        match next_delimiter(self.src, from) {
            Some(at) => State::After(at),
            None => State::Done,
        }
    }

    /// The first byte at or after `i` that is not white space. A comment is skipped like white
    /// space, and is an error, once (JSON has none).
    fn white(&mut self, mut i: usize) -> usize {
        let src = self.src;
        loop {
            i = skip_white(src, i);
            match (src.get(i), src.get(i + 1)) {
                (Some(b'/'), Some(b'/')) => {
                    self.error(i, JsonError::Comment);
                    i = memchr::memchr(b'\n', &src[i..]).map_or(src.len(), |n| i + n);
                }
                (Some(b'/'), Some(b'*')) => {
                    self.error(i, JsonError::Comment);
                    i = memchr::memmem::find(&src[i + 2..], b"*/")
                        .map_or(src.len(), |n| i + 2 + n + 2);
                }
                _ => return i,
            }
        }
    }

    fn error(&mut self, at: usize, reason: JsonError) {
        if self.errors.last().is_some_and(|e| e.offset == at as u64) {
            return;
        }
        self.errors.push(ParseError {
            offset: at as u64,
            reason: ParseReason::Json(reason),
        });
    }

    fn word(
        &mut self,
        word: &[u8],
        kind: NodeKind,
        (start, at, head, name_len): (usize, usize, usize, usize),
    ) -> Result<State, Fail> {
        let src = self.src;
        let end = at + word.len();
        if src.get(at..end) != Some(word) || src.get(end).is_some_and(u8::is_ascii_alphanumeric) {
            return Err((at, JsonError::ExpectedValue));
        }
        self.add_scalar(kind, start, end, head, name_len);
        Ok(State::After(self.white(end)))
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

    /// Ends the innermost open container at byte `end`; its subtree is everything added
    /// since.
    fn pop(&mut self, end: u64) {
        let open = self.open.pop().expect("an open container");
        self.keys.truncate(open.keys_from);
        self.close(open.id, end);
    }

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

/// `Comment` when a comment starts at `i`, otherwise `other`.
fn comment_or(src: &[u8], i: usize, other: JsonError) -> JsonError {
    if matches!(src.get(i + 1), Some(b'/' | b'*')) {
        JsonError::Comment
    } else {
        other
    }
}

/// The first `,`, `}` or `]` from `i` on that is not inside a string.
fn next_delimiter(src: &[u8], mut i: usize) -> Option<usize> {
    while let Some(&b) = src.get(i) {
        match b {
            b',' | b'}' | b']' => return Some(i),
            b'"' => {
                // A string that is not closed ends with its line.
                i = match string(src, i, &mut Vec::new()) {
                    Ok(end) => end,
                    Err(_) => memchr::memchr(b'\n', &src[i..]).map_or(src.len(), |n| i + n),
                };
            }
            _ => i += 1,
        }
    }
    None
}

/// The end of the string whose opening quote is at `i`. A control character or a wrong
/// escape is an error kept in `errors`; the string is read to its end anyway.
fn string(src: &[u8], i: usize, errors: &mut Vec<ParseError>) -> Result<usize, Fail> {
    let mut soft = |at: usize, reason: JsonError| {
        if errors.len() < MAX_ERRORS && errors.last().is_none_or(|e| e.offset != at as u64) {
            errors.push(ParseError {
                offset: at as u64,
                reason: ParseReason::Json(reason),
            });
        }
    };
    let mut at = i + 1;
    loop {
        let Some(found) = memchr2(b'"', b'\\', &src[at..]) else {
            return Err((i, JsonError::UnterminatedString));
        };
        let stop = at + found;
        if let Some(c) = src[at..stop].iter().position(|&b| b < 0x20) {
            soft(at + c, JsonError::ControlInString);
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
            _ => {
                soft(stop, JsonError::BadEscape);
                at = stop + 1;
            }
        }
    }
}

/// The end of the number at `i`: `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`.
fn number(src: &[u8], i: usize) -> Result<usize, Fail> {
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
    fn what_was_read_before_an_error_stays_and_what_is_open_ends_with_the_text() {
        let (lines, index) = dump(b"{\"a\": [1, 2, 3 x");
        assert_eq!(lines, ["Object", " a = Array", "  1", "  2", "  3"]);
        let e = index.error.as_ref().expect("an error");
        assert_eq!(e.offset, 15);
        assert_eq!(index.nodes[1].end, 16);
        assert_eq!(index.nodes[2].end, 16);
        assert_eq!(index.nodes[0].descendants, 5);
    }

    #[test]
    fn reading_goes_on_after_an_error() {
        // The broken member has no node; the ones around it do.
        let (lines, index) = dump(b"{\"a\": 1, \"b\": ?, \"c\": 3}");
        assert_eq!(lines, ["Object", " a = 1", " c = 3"]);
        assert_eq!(index.error.as_ref().map(|e| e.offset), Some(14));
        let (lines, index) = dump(b"[1, 2 3, 4, , 5, 01, 6]");
        assert_eq!(lines, ["Array", " 1", " 2", " 4", " 5", " 6"]);
        assert_eq!(index.more_errors.len() + 1, 3);
        // A key without a colon, and one that is not a string.
        let (lines, _) = dump(b"{\"a\" 1, b: 2, \"c\": 3}");
        assert_eq!(lines, ["Object", " c = 3"]);
        // A trailing comma is one error and nothing is lost.
        let (lines, index) = dump(b"{\"a\": [1, 2,], \"b\": 3,}");
        assert_eq!(lines, ["Object", " a = Array", "  1", "  2", " b = 3"]);
        assert_eq!(index.more_errors.len() + 1, 2);
        // A closer that belongs further out closes what is open inside it.
        let (lines, index) = dump(b"[{\"a\": [1, 2}, 3]");
        assert_eq!(
            lines,
            ["Array", " Object", "  a = Array", "   1", "   2", " 3"]
        );
        assert_eq!(index.more_errors.len() + 1, 1);
        // A closer that belongs nowhere is skipped.
        let (lines, _) = dump(b"[1, }, 2]");
        assert_eq!(lines, ["Array", " 1", " 2"]);
    }

    #[test]
    fn a_comment_is_one_error_and_does_not_hide_what_follows() {
        let (lines, index) = dump(b"[1, // one\n 01, /* two\n lines */ 2, 3 /* end */]");
        assert_eq!(lines, ["Array", " 1", " 2", " 3"]);
        let at: Vec<u64> = index
            .error
            .iter()
            .chain(&index.more_errors)
            .map(|e| e.offset)
            .collect();
        // The first comment, the number after it, the second comment, the third.
        assert_eq!(at, [4, 12, 16, 38]);
        let (lines, index) = dump(b"{\"a\": 1 // c\n, \"b\": 2}");
        assert_eq!(lines, ["Object", " a = 1", " b = 2"]);
        assert_eq!(index.more_errors.len(), 0);
        let (_, index) = dump(b"{} /* never closed");
        assert_eq!(index.error.as_ref().map(|e| e.offset), Some(3));
    }

    #[test]
    fn a_wrong_string_is_a_node_and_an_error() {
        let src = b"[\"a\tb\", \"c\\qd\", \"ok\"]";
        let (lines, index) = dump(src);
        assert_eq!(lines.len(), 4);
        let errors: Vec<_> = index.error.iter().chain(&index.more_errors).collect();
        assert_eq!(errors.iter().map(|e| e.offset).collect::<Vec<_>>(), [3, 10]);
        // A string that is not closed ends with its line.
        let (lines, _) = dump(
            b"[\"abc
, 2]",
        );
        assert_eq!(lines, ["Array", " 2"]);
    }

    #[test]
    fn a_key_used_twice_is_a_warning_and_both_are_read() {
        let (lines, index) = dump(br#"{"a": 1, "b": {"a": 2}, "a": 3}"#);
        assert_eq!(
            lines,
            ["Object", " a = 1", " b = Object", "  a = 2", " a = 3"]
        );
        assert!(index.error.is_none());
        let at: Vec<_> = index.warnings.iter().map(|w| w.offset).collect();
        assert_eq!(at, [24]);
        assert_eq!(
            index.warnings[0].reason.to_string(),
            "a key is used twice in the object"
        );
        // Keys are compared as written, in the object they are in.
        let index = index_of(br#"{"a": 1, "\u0061": 2, "b": {"b": 1}}"#);
        assert!(index.warnings.is_empty());
        // More keys than the few that are compared one by one.
        let mut src = String::from("{");
        for k in 0..40 {
            src += &format!("\"k{k}\": {k}, ");
        }
        src += "\"k7\": 0, \"k39\": 0}";
        let index = index_of(src.as_bytes());
        assert_eq!(index.warnings.len(), 2);
        assert!(index.error.is_none());
    }

    fn index_of(src: &[u8]) -> Index {
        super::index(src)
    }

    /// Whatever the text, the index is a tree in document order: every parent comes before
    /// its children, and a subtree is the run of nodes after its root.
    #[test]
    fn noise_never_loops_and_always_makes_a_tree() {
        let pieces: [&[u8]; 20] = [
            b"{", b"}", b"[", b"]", b",", b":", b"\"", b"\\", b"1", b"-", b"e", b"true", b"null",
            b" ", b"
", b"\"k\"", b"/", b"\xFF", b"x", b".",
        ];
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..3000 {
            let mut src = Vec::new();
            for _ in 0..(seed % 40) {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                src.extend_from_slice(pieces[(seed >> 33) as usize % pieces.len()]);
            }
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let index = index_of(&src);
            let n = index.nodes.len();
            assert_eq!(index.nodes[0].descendants as usize, n - 1, "{src:?}");
            for (id, node) in index.nodes.iter().enumerate().skip(1) {
                assert!((node.parent as usize) < id, "{src:?}");
                let parent = &index.nodes[node.parent as usize];
                assert!(
                    id <= node.parent as usize + parent.descendants as usize,
                    "{src:?}"
                );
                assert!(id + (node.descendants as usize) < n, "{src:?}");
                assert!(
                    node.start <= node.end && node.end <= src.len() as u64,
                    "{src:?}"
                );
            }
        }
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
    #[allow(clippy::print_stdout)]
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
