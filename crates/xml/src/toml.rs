//! The TOML reader (D57, DATA-5): TOML 1.0 into the same [`Index`] as XML and JSON.
//!
//! The nodes follow the layout of the file, not the nesting its keys describe (DATA-7). Under
//! the document node come the key-value lines before the first header, then one
//! [`NodeKind::Table`] or [`NodeKind::TableArray`] node for each `[header]` or `[[header]]`,
//! each holding the key-value lines up to the next header. So a row is one range of the
//! file. A key-value node starts at its key and has [`Folded::Bare`]: its name is the key as
//! written (`a.b`, `"a b"`), from the node's first byte, and [`Node::head_len`] reaches to the
//! value. An inline table is an [`NodeKind::Object`], an array an [`NodeKind::Array`] with
//! its items as nodes. A header node's name is the text between its brackets.
//!
//! Comments are not nodes; they stay in the text. After an error the reader goes on from the
//! next line (DATA-3), so lines that are right are still nodes. What it checks beyond the
//! syntax: a key used twice, a table defined twice, a key that is no table.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;

use crate::{
    Folded, Index, MAX_ERRORS, MAX_NAME_LEN, NONE, Node, NodeId, NodeKind, ParseError, ParseReason,
    ROOT, UTF8_BOM, WideChildren,
};

const TAB: u8 = 9;
const LF: u8 = 10;
const CR: u8 = 13;
const BACKSLASH: u8 = 92;

/// Arrays and inline tables inside one another, deepest allowed.
const MAX_NESTING: usize = 128;

/// A table with more keys than this finds them with a hash map, not by comparing.
const FEW_KEYS: u32 = 16;

/// What is wrong with text that is not TOML 1.0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TomlError {
    /// A key was expected: bare (`a-b_1`), `"quoted"` or `'literal'`.
    ExpectedKey,
    ExpectedEquals,
    /// A value was expected on the same line as its key.
    ExpectedValue,
    /// More text on the line after a value or a header.
    ExpectedEndOfLine,
    /// After an item of an array: `,` or `]`; of an inline table: `,` or `}`.
    ExpectedCommaOrEnd {
        array: bool,
    },
    /// The `]` or `]]` that ends a header.
    ExpectedTableEnd {
        array: bool,
    },
    /// A comma before the `}` of an inline table.
    TrailingComma,
    /// An inline table is on one line.
    NewlineInInlineTable,
    BadEscape,
    ControlInString,
    UnterminatedString,
    BadNumber,
    BadDateTime,
    /// A key used twice in one table, or a key that was a value and is used as a table.
    DuplicateKey,
    /// A table defined twice, or a table that cannot be added to (an inline table).
    TableDefinedTwice,
    /// A header or a dotted key goes through a key that holds a value, not a table.
    NotATable,
    /// A key longer than `max` bytes.
    KeyTooLong {
        max: usize,
    },
    /// Arrays or inline tables nested deeper than `max`.
    TooDeep {
        max: usize,
    },
}

impl fmt::Display for TomlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ExpectedKey => "expecting a key",
            Self::ExpectedEquals => "expecting = after the key",
            Self::ExpectedValue => "expecting a value after the key",
            Self::ExpectedEndOfLine => "more text after the value; a line holds one key and value",
            Self::ExpectedCommaOrEnd { array: true } => "expecting a comma or ]",
            Self::ExpectedCommaOrEnd { array: false } => "expecting a comma or }",
            Self::ExpectedTableEnd { array: true } => "expecting ]] to end the table header",
            Self::ExpectedTableEnd { array: false } => "expecting ] to end the table header",
            Self::TrailingComma => "a comma before the end of an inline table",
            Self::NewlineInInlineTable => "an inline table must be on one line",
            Self::BadEscape => "not an escape of TOML",
            Self::ControlInString => "a control character in a string must be escaped",
            Self::UnterminatedString => "the string is not closed",
            Self::BadNumber => "not a number of TOML",
            Self::BadDateTime => "not a date or time of TOML",
            Self::DuplicateKey => "this key is already defined",
            Self::TableDefinedTwice => "this table is already defined",
            Self::NotATable => "this key holds a value, not a table",
            Self::KeyTooLong { max } => return write!(f, "key longer than {max} bytes"),
            Self::TooDeep { max } => return write!(f, "nested deeper than {max} levels"),
        })
    }
}

/// How a table came to be, which says what may still be added to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// Only on the way of a header (`[a.b.c]` makes `a` and `a.b`); a header may define it.
    Implicit,
    /// Defined by `[header]`, or the document itself.
    Header,
    /// Made by a dotted key (`a.b = 1` makes `a`); more dotted keys may add to it.
    Dotted,
    /// An inline table, closed.
    Inline,
}

/// What a key stands for in its table.
enum Slot {
    Value,
    Table(usize),
    /// An array of tables, with the newest of them: the only one that can be added to.
    Tables(usize),
}

struct Table {
    origin: Origin,
    /// Its newest key in [`Reader::entries`], or [`NONE`].
    newest: u32,
    keys: u32,
}

/// One key of a table. The keys of all tables are in one list, so that a file of many tables
/// allocates for none of them (AGENTS.md rule 2).
struct Entry<'s> {
    /// The key as read: the file's own bytes, unless an escape had to be read.
    key: Cow<'s, [u8]>,
    slot: Slot,
    /// The key before it in the same table, or [`NONE`].
    before: u32,
}

/// What a key found, copied out so that the table can be changed.
enum Found {
    Nothing,
    Value,
    Table(usize),
    Tables(usize),
}

/// A key-value's key: where it starts and how long its text is.
#[derive(Clone, Copy)]
struct Key {
    start: usize,
    len: usize,
}

type Fail = (usize, TomlError);

struct Reader<'s> {
    src: &'s [u8],
    nodes: Vec<Node>,
    errors: Vec<ParseError>,
    /// The arrays and inline tables still open inside a value.
    open: Vec<NodeId>,
    /// The header node open, and the byte where its last line ends.
    table: Option<(NodeId, u64)>,
    tables: Vec<Table>,
    entries: Vec<Entry<'s>>,
    /// The entry of each key of the tables with more than [`FEW_KEYS`].
    wide: HashMap<(usize, Cow<'s, [u8]>), u32>,
    /// The segments of the key being read, kept to be used again.
    path: Vec<Cow<'s, [u8]>>,
    /// The table the key-value lines now add to.
    current: usize,
    values: u32,
    max_depth: u16,
}

/// Builds the index of the TOML in `src`. Never fails; see [`Index::error`].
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
        errors: Vec::new(),
        open: Vec::new(),
        table: None,
        tables: vec![Table {
            origin: Origin::Header,
            newest: NONE,
            keys: 0,
        }],
        entries: Vec::new(),
        wide: HashMap::new(),
        path: Vec::new(),
        current: 0,
        values: 0,
        max_depth: 0,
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
    reader.nodes.shrink_to_fit();
    let mut errors = errors.into_iter();
    Index {
        nodes: reader.nodes,
        error: errors.next(),
        more_errors: errors.collect(),
        warnings: Vec::new(),
        element_count: reader.values,
        max_depth: reader.max_depth,
        last_splice: None,
        wide: WideChildren::default(),
    }
}

/// The segments of a key or a header's name as the file writes it (`a."b c".d`), each with
/// its quotes taken off and its escapes read. Stops at text that is no key.
pub fn key_segments(raw: &[u8]) -> Vec<Cow<'_, str>> {
    let mut segments = Vec::new();
    let mut at = skip_inline(raw, 0);
    while let Ok((read, end)) = segment(raw, at) {
        segments.push(match read {
            Cow::Borrowed(bytes) => String::from_utf8_lossy(bytes),
            Cow::Owned(bytes) => String::from_utf8_lossy(&bytes).into_owned().into(),
        });
        let after = skip_inline(raw, end);
        if raw.get(after) != Some(&b'.') {
            break;
        }
        at = skip_inline(raw, after + 1);
    }
    segments
}

/// The text a string stands for: `raw` is the whole value with its quotes, of any of the
/// four kinds. Of a string cut short, what is there.
pub fn string_text(raw: &[u8]) -> String {
    let Some(&quote @ (b'"' | b'\'')) = raw.first() else {
        return String::from_utf8_lossy(raw).into_owned();
    };
    let width = if raw.starts_with(&[quote; 3]) { 3 } else { 1 };
    let mut inner = &raw[width.min(raw.len())..];
    if inner.ends_with(&[quote; 3][..width]) {
        inner = &inner[..inner.len() - width];
    }
    if width == 3 {
        // A line break right after the opening quotes is not part of the text.
        inner = inner.strip_prefix(&[CR]).unwrap_or(inner);
        inner = inner.strip_prefix(&[LF]).unwrap_or(inner);
    }
    if quote != b'"' {
        return String::from_utf8_lossy(inner).into_owned();
    }
    if width == 1 {
        return unescape(inner);
    }
    // A backslash at the end of a line takes the break and the white space after it.
    let mut joined = Vec::with_capacity(inner.len());
    let mut at = 0;
    while at < inner.len() {
        if inner[at] != BACKSLASH {
            joined.push(inner[at]);
            at += 1;
            continue;
        }
        let after = skip_inline(inner, at + 1);
        if matches!(inner.get(after), Some(&LF | &CR)) {
            at = after;
            while matches!(inner.get(at), Some(b' ' | &TAB | &LF | &CR)) {
                at += 1;
            }
        } else {
            let end = (at + 2).min(inner.len());
            joined.extend_from_slice(&inner[at..end]);
            at = end;
        }
    }
    unescape(&joined)
}

impl<'s> Reader<'s> {
    fn read(&mut self, base: usize) {
        let src = self.src;
        let mut i = base;
        loop {
            i = blank(src, i);
            if i >= src.len() || self.errors.len() >= MAX_ERRORS {
                break;
            }
            let step = if src[i] == b'[' {
                self.header(i)
            } else {
                self.line(i)
            };
            i = match step {
                Ok(next) => next,
                Err((at, reason)) => self.fail(at, reason),
            };
        }
        self.close_table();
        self.close(ROOT, src.len() as u64);
    }

    /// An error at `at`: it is kept, what was open ends there, and reading goes on at the
    /// next line (DATA-3).
    fn fail(&mut self, at: usize, reason: TomlError) -> usize {
        if self.errors.last().is_none_or(|e| e.offset != at as u64) {
            self.errors.push(ParseError {
                offset: at as u64,
                reason: ParseReason::Toml(reason),
            });
        }
        while let Some(id) = self.open.pop() {
            self.close(id, at as u64);
        }
        let from = at.min(self.src.len());
        memchr::memchr(LF, &self.src[from..]).map_or(self.src.len(), |n| from + n + 1)
    }

    /// A key-value line at `i`; returns where the next line starts.
    fn line(&mut self, i: usize) -> Result<usize, Fail> {
        let end = self.key_value(i, self.current)?;
        let next = self.end_of_line(end)?;
        if let Some((_, last)) = &mut self.table {
            *last = end as u64;
        }
        Ok(next)
    }

    /// A `[header]` or `[[header]]` line at `i`; returns where the next line starts.
    fn header(&mut self, i: usize) -> Result<usize, Fail> {
        let src = self.src;
        let array = src.get(i + 1) == Some(&b'[');
        let open = if array { 2 } else { 1 };
        let key_end = self.key(i + open)?;
        let at = skip_inline(src, key_end);
        let close: &[u8] = if array { b"]]" } else { b"]" };
        if !src[at..].starts_with(close) {
            return Err((at, TomlError::ExpectedTableEnd { array }));
        }
        let end = at + close.len();
        let inner = at - (i + open);
        if inner > MAX_NAME_LEN {
            return Err((i, TomlError::KeyTooLong { max: MAX_NAME_LEN }));
        }
        // A header that cannot be defined still starts a table: what follows is its own.
        let path = std::mem::take(&mut self.path);
        let opened = self.open_table(&path, array);
        self.path = path;
        let (target, wrong) = match opened {
            Ok(target) => (target, None),
            Err(reason) => (self.new_table(Origin::Header), Some(reason)),
        };
        self.close_table();
        let kind = if array {
            NodeKind::TableArray
        } else {
            NodeKind::Table
        };
        let id = self.add(kind, (i, end, end - i, inner), false);
        self.nodes[id as usize].end = end as u64;
        self.table = Some((id, end as u64));
        self.current = target;
        if let Some(reason) = wrong {
            return Err((i, reason));
        }
        self.end_of_line(end)
    }

    /// The key and value at `i`, added to table `table`; returns where the value ends.
    fn key_value(&mut self, i: usize, table: usize) -> Result<usize, Fail> {
        let src = self.src;
        let key_end = self.key(i)?;
        let len = key_end - i;
        if len > MAX_NAME_LEN {
            return Err((i, TomlError::KeyTooLong { max: MAX_NAME_LEN }));
        }
        let at = skip_inline(src, key_end);
        if src.get(at) != Some(&b'=') {
            return Err((at, TomlError::ExpectedEquals));
        }
        let value = skip_inline(src, at + 1);
        let inline = src.get(value) == Some(&b'{');
        // Taken while in use; an inline table's keys come after, in `value`.
        let path = std::mem::take(&mut self.path);
        let claimed = self.claim(table, &path, i, inline);
        self.path = path;
        let made = claimed?;
        self.value(value, Some(Key { start: i, len }), made)
    }

    /// The end of the line after `i`: white space and a comment, then the line's end. Returns
    /// where the next line starts.
    fn end_of_line(&self, i: usize) -> Result<usize, Fail> {
        let src = self.src;
        let mut at = skip_inline(src, i);
        if src.get(at) == Some(&b'#') {
            at = memchr::memchr(LF, &src[at..]).map_or(src.len(), |n| at + n);
        }
        match src.get(at) {
            None => Ok(src.len()),
            Some(&LF) => Ok(at + 1),
            Some(&CR) if src.get(at + 1) == Some(&LF) => Ok(at + 2),
            Some(_) => Err((at, TomlError::ExpectedEndOfLine)),
        }
    }

    /// A key, possibly dotted, at `i`: its segments are read into [`Reader::path`]. Returns
    /// where its last one ends.
    fn key(&mut self, i: usize) -> Result<usize, Fail> {
        let src = self.src;
        self.path.clear();
        let mut at = skip_inline(src, i);
        loop {
            let (segment, end) = segment(src, at)?;
            self.path.push(segment);
            let after = skip_inline(src, end);
            if src.get(after) == Some(&b'.') {
                at = skip_inline(src, after + 1);
            } else {
                return Ok(end);
            }
        }
    }

    /// Reads the value at `i`. `key` is the key of the member it belongs to; `table` the
    /// inline table made for it by [`Reader::claim`].
    fn value(&mut self, i: usize, key: Option<Key>, table: Option<usize>) -> Result<usize, Fail> {
        let src = self.src;
        let at = match key {
            Some(k) => (k.start, i - k.start, k.len, true),
            None => (i, 0, 0, false),
        };
        let place = (at.0, i, at.1, at.2);
        let bare = at.3;
        match src.get(i) {
            Some(b'{') => self.inline_table(place, bare, table),
            Some(b'[') => self.array(place, bare),
            Some(&q @ (b'"' | b'\'')) => {
                let triple = src[i..].starts_with(&[q; 3]);
                let end = match (q, triple) {
                    (b'"', false) => basic(src, i)?,
                    (b'"', true) => multi_basic(src, i)?,
                    (_, false) => literal(src, i)?,
                    (_, true) => multi_literal(src, i)?,
                };
                Ok(self.scalar(NodeKind::String, place, bare, end))
            }
            Some(b't' | b'f') => {
                let (word, kind): (&[u8], NodeKind) = if src[i] == b't' {
                    (b"true", NodeKind::True)
                } else {
                    (b"false", NodeKind::False)
                };
                let end = i + word.len();
                if !src[i..].starts_with(word) || src.get(end).is_some_and(|&b| is_bare(b)) {
                    return Err((i, TomlError::ExpectedValue));
                }
                Ok(self.scalar(kind, place, bare, end))
            }
            Some(b'0'..=b'9' | b'+' | b'-' | b'i' | b'n') => {
                let end = token_end(src, i);
                let kind = classify(&src[i..end]).map_err(|reason| (i, reason))?;
                Ok(self.scalar(kind, place, bare, end))
            }
            _ => Err((i, TomlError::ExpectedValue)),
        }
    }

    /// `{ ... }` at `place.1`, on one line.
    fn inline_table(
        &mut self,
        place: (usize, usize, usize, usize),
        bare: bool,
        table: Option<usize>,
    ) -> Result<usize, Fail> {
        let src = self.src;
        let i = place.1;
        let table = table.unwrap_or_else(|| self.new_table(Origin::Inline));
        let id = self.container(NodeKind::Object, place, bare)?;
        let _ = id;
        let mut at = self.inline_white(i + 1)?;
        if src.get(at) == Some(&b'}') {
            return Ok(self.pop(at + 1));
        }
        loop {
            let end = self.key_value(at, table)?;
            at = self.inline_white(end)?;
            match src.get(at) {
                Some(b',') => {
                    at = self.inline_white(at + 1)?;
                    if src.get(at) == Some(&b'}') {
                        return Err((at, TomlError::TrailingComma));
                    }
                }
                Some(b'}') => return Ok(self.pop(at + 1)),
                _ => return Err((at, TomlError::ExpectedCommaOrEnd { array: false })),
            }
        }
    }

    /// `[ ... ]` at `place.1`; its items may stand on lines of their own.
    fn array(&mut self, place: (usize, usize, usize, usize), bare: bool) -> Result<usize, Fail> {
        let src = self.src;
        self.container(NodeKind::Array, place, bare)?;
        let mut at = blank(src, place.1 + 1);
        loop {
            if src.get(at) == Some(&b']') {
                return Ok(self.pop(at + 1));
            }
            let end = self.value(at, None, None)?;
            at = blank(src, end);
            match src.get(at) {
                Some(b',') => at = blank(src, at + 1),
                Some(b']') => return Ok(self.pop(at + 1)),
                _ => return Err((at, TomlError::ExpectedCommaOrEnd { array: true })),
            }
        }
    }

    /// White space inside an inline table: none of it may be a line break.
    fn inline_white(&self, i: usize) -> Result<usize, Fail> {
        let at = skip_inline(self.src, i);
        match self.src.get(at) {
            Some(&LF | &CR | b'#') => Err((at, TomlError::NewlineInInlineTable)),
            _ => Ok(at),
        }
    }

    // The tables the keys make, to find a key or a table used twice.

    fn new_table(&mut self, origin: Origin) -> usize {
        self.tables.push(Table {
            origin,
            newest: NONE,
            keys: 0,
        });
        self.tables.len() - 1
    }

    /// The entry of `key` in `table`.
    fn entry(&self, table: usize, key: &[u8]) -> Option<u32> {
        let t = &self.tables[table];
        if t.keys > FEW_KEYS {
            return self.wide.get(&(table, Cow::Borrowed(key))).copied();
        }
        let mut at = t.newest;
        while at != NONE {
            let entry = &self.entries[at as usize];
            if *entry.key == *key {
                return Some(at);
            }
            at = entry.before;
        }
        None
    }

    /// Adds `key`, which `table` does not have yet.
    fn insert(&mut self, table: usize, key: Cow<'s, [u8]>, slot: Slot) {
        let id = self.entries.len() as u32;
        let t = &mut self.tables[table];
        let before = std::mem::replace(&mut t.newest, id);
        t.keys += 1;
        let keys = t.keys;
        self.entries.push(Entry {
            key: key.clone(),
            slot,
            before,
        });
        if keys == FEW_KEYS + 1 {
            // It grew past comparing: all its keys so far go into the map.
            let mut at = id;
            while at != NONE {
                let entry = &self.entries[at as usize];
                self.wide.insert((table, entry.key.clone()), at);
                at = entry.before;
            }
        } else if keys > FEW_KEYS {
            self.wide.insert((table, key.clone()), id);
        }
    }

    fn find(&self, table: usize, key: &[u8]) -> Found {
        match self
            .entry(table, key)
            .map(|e| &self.entries[e as usize].slot)
        {
            None => Found::Nothing,
            Some(Slot::Value) => Found::Value,
            Some(Slot::Table(t)) => Found::Table(*t),
            Some(Slot::Tables(t)) => Found::Tables(*t),
        }
    }

    /// The table a `[header]` or `[[header]]` of `path` stands for, made when new.
    fn open_table(&mut self, path: &[Cow<'s, [u8]>], array: bool) -> Result<usize, TomlError> {
        let (last, parents) = path.split_last().expect("a key has a segment");
        let mut table = 0;
        for segment in parents {
            table = match self.find(table, segment) {
                Found::Nothing => {
                    let made = self.new_table(Origin::Implicit);
                    self.insert(table, segment.clone(), Slot::Table(made));
                    made
                }
                Found::Table(t) if self.tables[t].origin == Origin::Inline => {
                    return Err(TomlError::TableDefinedTwice);
                }
                Found::Table(t) | Found::Tables(t) => t,
                Found::Value => return Err(TomlError::NotATable),
            };
        }
        match (self.find(table, last), array) {
            (Found::Nothing, false) => {
                let made = self.new_table(Origin::Header);
                self.insert(table, last.clone(), Slot::Table(made));
                Ok(made)
            }
            (Found::Nothing, true) => {
                let made = self.new_table(Origin::Header);
                self.insert(table, last.clone(), Slot::Tables(made));
                Ok(made)
            }
            (Found::Table(t), false) if self.tables[t].origin == Origin::Implicit => {
                self.tables[t].origin = Origin::Header;
                Ok(t)
            }
            (Found::Tables(_), true) => {
                let made = self.new_table(Origin::Header);
                if let Some(e) = self.entry(table, last) {
                    self.entries[e as usize].slot = Slot::Tables(made);
                }
                Ok(made)
            }
            (Found::Value, _) => Err(TomlError::DuplicateKey),
            _ => Err(TomlError::TableDefinedTwice),
        }
    }

    /// Makes the key of `path`, a dotted key in `table`, belong to the table; the tables on
    /// its way are made. `inline` is whether its value is an inline table, which is made too
    /// and returned.
    fn claim(
        &mut self,
        table: usize,
        path: &[Cow<'s, [u8]>],
        at: usize,
        inline: bool,
    ) -> Result<Option<usize>, Fail> {
        let (last, parents) = path.split_last().expect("a key has a segment");
        let mut table = table;
        for segment in parents {
            table = match self.find(table, segment) {
                Found::Nothing => {
                    let made = self.new_table(Origin::Dotted);
                    self.insert(table, segment.clone(), Slot::Table(made));
                    made
                }
                Found::Table(t) if self.tables[t].origin == Origin::Dotted => t,
                Found::Table(_) | Found::Tables(_) => {
                    return Err((at, TomlError::TableDefinedTwice));
                }
                Found::Value => return Err((at, TomlError::NotATable)),
            };
        }
        if !matches!(self.find(table, last), Found::Nothing) {
            return Err((at, TomlError::DuplicateKey));
        }
        let (slot, made) = if inline {
            let made = self.new_table(Origin::Inline);
            (Slot::Table(made), Some(made))
        } else {
            (Slot::Value, None)
        };
        self.insert(table, last.clone(), slot);
        Ok(made)
    }

    // The nodes.

    /// The node `parent` of what is added now: the container inside which it stands.
    fn parent(&self) -> NodeId {
        self.open
            .last()
            .copied()
            .or(self.table.map(|t| t.0))
            .unwrap_or(ROOT)
    }

    /// Adds a node; `place` is where it starts, where its value starts, the length from the
    /// first to the second, and the length of its name.
    fn add(&mut self, kind: NodeKind, place: (usize, usize, usize, usize), bare: bool) -> NodeId {
        let id = self.nodes.len() as NodeId;
        let (start, value, head, name_len) = place;
        debug_assert_eq!(start + head, value);
        self.values += 1;
        self.nodes.push(Node {
            start: start as u64,
            end: value as u64,
            parent: self.parent(),
            descendants: 0,
            head_len: head as u32,
            name_len: name_len as u16,
            kind,
            folded: if bare { Folded::Bare } else { Folded::No },
        });
        id
    }

    fn scalar(
        &mut self,
        kind: NodeKind,
        place: (usize, usize, usize, usize),
        bare: bool,
        end: usize,
    ) -> usize {
        let id = self.add(kind, place, bare);
        self.nodes[id as usize].end = end as u64;
        end
    }

    /// Adds an array or inline table and opens it.
    fn container(
        &mut self,
        kind: NodeKind,
        place: (usize, usize, usize, usize),
        bare: bool,
    ) -> Result<NodeId, Fail> {
        if self.open.len() >= MAX_NESTING {
            return Err((place.1, TomlError::TooDeep { max: MAX_NESTING }));
        }
        let id = self.add(kind, place, bare);
        self.open.push(id);
        let depth = self.open.len() + 1 + usize::from(self.table.is_some());
        self.max_depth = self.max_depth.max(u16::try_from(depth).unwrap_or(u16::MAX));
        Ok(id)
    }

    /// Ends the innermost open array or inline table at byte `end`; returns `end`.
    fn pop(&mut self, end: usize) -> usize {
        let id = self.open.pop().expect("an open container");
        self.close(id, end as u64);
        end
    }

    /// Ends the open header node, after its last line.
    fn close_table(&mut self) {
        if let Some((id, end)) = self.table.take() {
            self.close(id, end);
        }
    }

    fn close(&mut self, id: NodeId, end: u64) {
        let descendants = (self.nodes.len() - 1 - id as usize) as u32;
        let n = &mut self.nodes[id as usize];
        n.end = end;
        n.descendants = descendants;
    }
}

/// One segment of a key at `at`: bare, `"basic"` or `'literal'`, and where it ends. It
/// borrows the file's bytes unless an escape had to be read.
fn segment(src: &[u8], at: usize) -> Result<(Cow<'_, [u8]>, usize), Fail> {
    match src.get(at) {
        Some(b'"') => {
            let end = basic(src, at)?;
            let inner = &src[at + 1..end - 1];
            let read = if memchr::memchr(BACKSLASH, inner).is_some() {
                Cow::Owned(unescape(inner).into_bytes())
            } else {
                Cow::Borrowed(inner)
            };
            Ok((read, end))
        }
        Some(b'\'') => {
            let end = literal(src, at)?;
            Ok((Cow::Borrowed(&src[at + 1..end - 1]), end))
        }
        Some(&b) if is_bare(b) => {
            let mut end = at;
            while src.get(end).is_some_and(|&b| is_bare(b)) {
                end += 1;
            }
            Ok((Cow::Borrowed(&src[at..end]), end))
        }
        _ => Err((at, TomlError::ExpectedKey)),
    }
}

/// A character of a bare key.
fn is_bare(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Spaces and tabs from `i` on.
fn skip_inline(src: &[u8], mut i: usize) -> usize {
    while let Some(b' ' | &TAB) = src.get(i) {
        i += 1;
    }
    i
}

/// The first byte at or after `i` that is not white space, a line break or in a comment.
fn blank(src: &[u8], mut i: usize) -> usize {
    loop {
        match src.get(i) {
            Some(b' ' | &TAB | &LF | &CR) => i += 1,
            Some(b'#') => i = memchr::memchr(LF, &src[i..]).map_or(src.len(), |n| i + n),
            _ => return i,
        }
    }
}

/// A control character a string must not hold as it is. A tab may be.
fn is_control(b: u8) -> bool {
    (b < 0x20 && b != TAB) || b == 0x7f
}

/// The end of the escape whose backslash is at `i`.
fn escape(src: &[u8], i: usize) -> Result<usize, Fail> {
    let hex = |digits: usize| {
        src.get(i + 2..i + 2 + digits)
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .and_then(char::from_u32)
            .map(|_| i + 2 + digits)
    };
    let end = match src.get(i + 1) {
        Some(b'b' | b't' | b'n' | b'f' | b'r' | b'"' | &BACKSLASH) => Some(i + 2),
        Some(b'u') => hex(4),
        Some(b'U') => hex(8),
        _ => None,
    };
    end.ok_or((i, TomlError::BadEscape))
}

/// The end of the `"basic string"` whose opening quote is at `i`.
fn basic(src: &[u8], i: usize) -> Result<usize, Fail> {
    let mut at = i + 1;
    loop {
        match src.get(at) {
            None | Some(&LF | &CR) => return Err((i, TomlError::UnterminatedString)),
            Some(b'"') => return Ok(at + 1),
            Some(&BACKSLASH) => at = escape(src, at)?,
            Some(&b) if is_control(b) => return Err((at, TomlError::ControlInString)),
            Some(_) => at += 1,
        }
    }
}

/// The end of the `'literal string'` whose opening quote is at `i`.
fn literal(src: &[u8], i: usize) -> Result<usize, Fail> {
    let mut at = i + 1;
    loop {
        match src.get(at) {
            None | Some(&LF | &CR) => return Err((i, TomlError::UnterminatedString)),
            Some(b'\'') => return Ok(at + 1),
            Some(&b) if is_control(b) => return Err((at, TomlError::ControlInString)),
            Some(_) => at += 1,
        }
    }
}

/// The end of the `"""multi-line basic string"""` whose opening quotes are at `i`.
fn multi_basic(src: &[u8], i: usize) -> Result<usize, Fail> {
    let mut at = i + 3;
    loop {
        match src.get(at) {
            None => return Err((i, TomlError::UnterminatedString)),
            Some(b'"') => {
                let run = src[at..].iter().take_while(|&&b| b == b'"').count();
                if run >= 3 {
                    // Up to two quotes may end the text.
                    return Ok(at + run.min(5));
                }
                at += run;
            }
            Some(&BACKSLASH) => {
                // A backslash at the end of a line takes the white space after it.
                let after = skip_inline(src, at + 1);
                if matches!(src.get(after), Some(&LF | &CR)) {
                    at = after;
                    while let Some(b' ' | &TAB | &LF | &CR) = src.get(at) {
                        at += 1;
                    }
                } else {
                    at = escape(src, at)?;
                }
            }
            Some(&CR) if src.get(at + 1) != Some(&LF) => {
                return Err((at, TomlError::ControlInString));
            }
            Some(&b) if is_control(b) && b != LF && b != CR => {
                return Err((at, TomlError::ControlInString));
            }
            Some(_) => at += 1,
        }
    }
}

/// The end of the `'''multi-line literal string'''` whose opening quotes are at `i`.
fn multi_literal(src: &[u8], i: usize) -> Result<usize, Fail> {
    let mut at = i + 3;
    loop {
        match src.get(at) {
            None => return Err((i, TomlError::UnterminatedString)),
            Some(b'\'') => {
                let run = src[at..].iter().take_while(|&&b| b == b'\'').count();
                if run >= 3 {
                    return Ok(at + run.min(5));
                }
                at += run;
            }
            Some(&CR) if src.get(at + 1) != Some(&LF) => {
                return Err((at, TomlError::ControlInString));
            }
            Some(&b) if is_control(b) && b != LF && b != CR => {
                return Err((at, TomlError::ControlInString));
            }
            Some(_) => at += 1,
        }
    }
}

/// The text of a basic string between its quotes, with its escapes read.
fn unescape(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    if !text.contains(char::from(BACKSLASH)) {
        return text.into_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != char::from(BACKSLASH) {
            out.push(c);
            continue;
        }
        let digits = match chars.next() {
            Some('b') => {
                out.push(char::from(8));
                continue;
            }
            Some('t') => {
                out.push(char::from(TAB));
                continue;
            }
            Some('n') => {
                out.push(char::from(LF));
                continue;
            }
            Some('f') => {
                out.push(char::from(12));
                continue;
            }
            Some('r') => {
                out.push(char::from(CR));
                continue;
            }
            Some('u') => 4,
            Some('U') => 8,
            Some(other) => {
                out.push(other);
                continue;
            }
            None => break,
        };
        let code: String = chars.by_ref().take(digits).collect();
        out.push(
            u32::from_str_radix(&code, 16)
                .ok()
                .and_then(char::from_u32)
                .unwrap_or('\u{FFFD}'),
        );
    }
    out
}

/// The end of the bare value (number, date or time) at `i`. A date and a time may be
/// separated by one space.
fn token_end(src: &[u8], i: usize) -> usize {
    let mut end = i;
    while src
        .get(end)
        .is_some_and(|&b| !matches!(b, b' ' | TAB | LF | CR | b',' | b']' | b'}' | b'#'))
    {
        end += 1;
    }
    let date = end - i == 10 && date_shape(&src[i..end]);
    if date
        && src.get(end) == Some(&b' ')
        && src.get(end + 1).is_some_and(u8::is_ascii_digit)
        && src.get(end + 2).is_some_and(u8::is_ascii_digit)
        && src.get(end + 3) == Some(&b':')
    {
        end += 1;
        while src
            .get(end)
            .is_some_and(|&b| !matches!(b, b' ' | TAB | LF | CR | b',' | b']' | b'}' | b'#'))
        {
            end += 1;
        }
    }
    end
}

/// `dddd-dd-dd`, whatever the digits.
fn date_shape(t: &[u8]) -> bool {
    t.len() >= 10
        && t[..4].iter().all(u8::is_ascii_digit)
        && t[4] == b'-'
        && t[5..7].iter().all(u8::is_ascii_digit)
        && t[7] == b'-'
        && t[8..10].iter().all(u8::is_ascii_digit)
}

/// What the bare value `t` is: a number, or a date or time.
fn classify(t: &[u8]) -> Result<NodeKind, TomlError> {
    let time_shape = t.len() >= 8 && t[..2].iter().all(u8::is_ascii_digit) && t[2] == b':';
    if date_shape(t) || time_shape {
        if date_time(t) {
            Ok(NodeKind::DateTime)
        } else {
            Err(TomlError::BadDateTime)
        }
    } else if number(t) {
        Ok(NodeKind::Number)
    } else {
        Err(TomlError::BadNumber)
    }
}

/// Digits of `radix`, one or more, with single underscores between digits.
fn digits(t: &[u8], radix: u32) -> bool {
    !t.is_empty()
        && t.first() != Some(&b'_')
        && t.last() != Some(&b'_')
        && !t.windows(2).any(|w| w == b"__")
        && t.iter()
            .all(|&b| b == b'_' || char::from(b).is_digit(radix))
}

/// An integer or a float of TOML.
fn number(t: &[u8]) -> bool {
    let (signed, rest) = match t.first() {
        Some(b'+' | b'-') => (true, &t[1..]),
        _ => (false, t),
    };
    if rest == b"inf" || rest == b"nan" {
        return true;
    }
    if !signed && rest.len() > 2 && rest[0] == b'0' {
        let radix = match rest[1] {
            b'x' => 16,
            b'o' => 8,
            b'b' => 2,
            _ => 0,
        };
        if radix != 0 {
            return digits(&rest[2..], radix);
        }
    }
    let (whole, tail) = match rest.iter().position(|&b| matches!(b, b'.' | b'e' | b'E')) {
        Some(p) => rest.split_at(p),
        None => (rest, &rest[rest.len()..]),
    };
    if !digits(whole, 10) || (whole.len() > 1 && whole[0] == b'0') {
        return false;
    }
    let (fraction, exponent) = match tail.first() {
        Some(b'.') => {
            let end = tail.iter().position(|&b| matches!(b, b'e' | b'E'));
            let (f, e) = tail[1..].split_at(end.map_or(tail.len() - 1, |p| p - 1));
            (Some(f), e)
        }
        _ => (None, tail),
    };
    if fraction.is_some_and(|f| !digits(f, 10)) {
        return false;
    }
    match exponent.first() {
        None => true,
        Some(b'e' | b'E') => {
            let e = &exponent[1..];
            let e = match e.first() {
                Some(b'+' | b'-') => &e[1..],
                _ => e,
            };
            digits(e, 10)
        }
        Some(_) => false,
    }
}

/// A date, a time, or both with an offset, as in TOML 1.0.
fn date_time(t: &[u8]) -> bool {
    let number = |s: &[u8]| -> Option<u32> {
        (s.iter().all(u8::is_ascii_digit) && !s.is_empty())
            .then(|| s.iter().fold(0, |n, &d| n * 10 + u32::from(d - b'0')))
    };
    let (date, rest) = if date_shape(t) {
        (Some(&t[..10]), &t[10..])
    } else {
        (None, t)
    };
    if let Some(d) = date {
        let (year, month, day) = (number(&d[..4]), number(&d[5..7]), number(&d[8..10]));
        let (Some(year), Some(month), Some(day)) = (year, month, day) else {
            return false;
        };
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let last = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return false,
        };
        if day < 1 || day > last {
            return false;
        }
        if rest.is_empty() {
            return true;
        }
    }
    let time = match (date, rest.first()) {
        (Some(_), Some(b'T' | b't' | b' ')) => &rest[1..],
        (None, _) => rest,
        _ => return false,
    };
    // `hh:mm:ss`, with a fraction, then for a full date-time an offset.
    if time.len() < 8 || time[2] != b':' || time[5] != b':' {
        return false;
    }
    let (hour, minute, second) = (number(&time[..2]), number(&time[3..5]), number(&time[6..8]));
    let (Some(hour), Some(minute), Some(second)) = (hour, minute, second) else {
        return false;
    };
    if hour > 23 || minute > 59 || second > 60 {
        return false;
    }
    let mut tail = &time[8..];
    if tail.first() == Some(&b'.') {
        let n = tail[1..].iter().take_while(|b| b.is_ascii_digit()).count();
        if n == 0 {
            return false;
        }
        tail = &tail[1 + n..];
    }
    match (date, tail) {
        (_, []) => true,
        (Some(_), [b'Z' | b'z']) => true,
        (Some(_), [b'+' | b'-', h1, h2, b':', m1, m2]) => {
            let (Some(h), Some(m)) = (number(&[*h1, *h2]), number(&[*m1, *m2])) else {
                return false;
            };
            h <= 23 && m <= 59
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One line per node: depth, kind, name, and the value's text for a scalar.
    fn dump(src: &[u8]) -> (Vec<String>, Index) {
        let index = index(src);
        let mut lines = Vec::new();
        let mut depth = vec![0usize; index.nodes.len()];
        for (id, n) in index.nodes.iter().enumerate().skip(1) {
            depth[id] = depth[n.parent as usize] + 1;
            let name = if n.head_len > 0 {
                format!("{} = ", String::from_utf8_lossy(&src[n.name_span()]))
            } else {
                String::new()
            };
            let value = match n.kind {
                NodeKind::Object | NodeKind::Array | NodeKind::Table | NodeKind::TableArray => {
                    format!("{:?}", n.kind)
                }
                _ => String::from_utf8_lossy(
                    &src[n.start as usize + n.head_len as usize..n.end as usize],
                )
                .into_owned(),
            };
            lines.push(format!("{}{name}{value}", " ".repeat(depth[id] - 1)));
        }
        (lines, index)
    }

    fn errors(src: &str) -> Vec<(u64, String)> {
        let index = index(src.as_bytes());
        index
            .error
            .iter()
            .chain(&index.more_errors)
            .map(|e| (e.offset, e.reason.to_string()))
            .collect()
    }

    fn fine(src: &str) {
        assert_eq!(errors(src), [], "{src}");
    }

    fn wrong(src: &str) {
        assert!(!errors(src).is_empty(), "{src}");
    }

    #[test]
    fn the_nodes_follow_the_layout_of_the_file() {
        let src = r#"# the shop
title = "Atelier"

[server]
port = 8080
hosts = ["a", "b"]

[server.limits]
max = 1_000
"#;
        let (lines, index) = dump(src.as_bytes());
        assert_eq!(
            lines,
            [
                "title = \"Atelier\"",
                "server = Table",
                " port = 8080",
                " hosts = Array",
                "  \"a\"",
                "  \"b\"",
                "server.limits = Table",
                " max = 1_000",
            ]
        );
        assert!(index.error.is_none());
        // A header's name is the text between its brackets; its row ends after its last line.
        let table = &index.nodes[2];
        assert_eq!(&src.as_bytes()[table.name_span()], b"server");
        assert!(src[table.span()].ends_with("[\"a\", \"b\"]"));
        let limits = &index.nodes[7];
        assert_eq!(&src.as_bytes()[limits.name_span()], b"server.limits");
        assert_eq!(index.nodes[0].descendants, 8);
    }

    #[test]
    fn arrays_of_tables_inline_tables_and_dotted_keys() {
        let src = r#"a.b = 1
point = { x = 1, y = { z = 2 } }
[[products]]
name = "Hammer"
[[products]]
name = "Nail"
"#;
        let (lines, index) = dump(src.as_bytes());
        assert_eq!(
            lines,
            [
                "a.b = 1",
                "point = Object",
                " x = 1",
                " y = Object",
                "  z = 2",
                "products = TableArray",
                " name = \"Hammer\"",
                "products = TableArray",
                " name = \"Nail\"",
            ]
        );
        assert!(index.error.is_none());
        assert_eq!(&src.as_bytes()[index.nodes[6].name_span()], b"products");
        let key = &index.nodes[1];
        assert_eq!(&src.as_bytes()[key.name_span()], b"a.b");
    }

    #[test]
    fn keys_are_kept_as_written_with_their_quotes() {
        let src = "\"a b\" = 1\n'c' . d = 2\n\u{e9}t\u{e9} = 3\n";
        let (lines, index) = dump(src.as_bytes());
        // The bare key of a non-ASCII letter is not TOML 1.0.
        assert_eq!(lines[..2], ["\"a b\" = 1", "'c' . d = 2"]);
        assert_eq!(index.error.as_ref().map(|e| e.offset), Some(22));
    }

    #[test]
    fn values_have_kinds() {
        let src = r#"s = "x"
l = 'y'
m = """
two"""
i = -17
h = 0xDEAD_beef
f = 6.626e-34
n = inf
b = true
c = false
d = 1979-05-27
t = 07:32:00.5
o = 1979-05-27T07:32:00-08:00
p = 1979-05-27 07:32:00Z
"#;
        let index = index(src.as_bytes());
        assert!(index.error.is_none(), "{:?}", index.error);
        let kinds: Vec<NodeKind> = index.nodes[1..].iter().map(|n| n.kind).collect();
        use NodeKind::*;
        assert_eq!(
            kinds,
            [
                String, String, String, Number, Number, Number, Number, True, False, DateTime,
                DateTime, DateTime, DateTime
            ]
        );
        // A date and a time with a space are one value.
        let last = index.nodes.last().unwrap();
        assert!(src[last.span()].ends_with("1979-05-27 07:32:00Z"));
    }

    #[test]
    fn what_toml_one_point_zero_allows() {
        for text in [
            "a = 1",
            "a = +1\nb = -0\nc = 0",
            "a = 1e06\nb = 1E+6\nc = 5_0.1_0e1_0",
            "a = 0o17\nb = 0b1_0",
            "a = [ ]\nb = [\n 1, # one\n 2,\n]\nc = [[1], [\"a\", 2.5]]",
            "a = {}\nb = { c = 1, d.e = \"x\" }",
            "[a]\n[b.c]\n[a.d]",
            "[b.c]\n[b]\nx = 1",
            "[[a]]\n[a.b]\n[[a]]\n[a.b]",
            "a.b = 1\na.c = 2",
            "[x]\na.b = 1\n[x.a.c]\nd = 1",
            "a = \"\"\"\"\"quoted\"\"\"\"\"",
            "a = '''x'''\nb = '''\n'''",
            "a = \"\"\"one \\\n   two\"\"\"",
            "a = \"\\u00e9\\U0001F600\\t\"",
            "a = 2024-02-29",
            "\u{feff}a = 1",
            "a = 1 # comment\n# another\n",
            "a = 1\r\nb = 2\r\n",
            "",
            "  \n\n",
            "[ a . b ]\nc=1",
            "a = nan\nb = -inf",
            "e = 1979-05-27t07:32:00z",
        ] {
            fine(text);
        }
    }

    #[test]
    fn what_it_is_not() {
        for text in [
            "a",
            "a =",
            "a = ",
            "= 1",
            "a = 1 2",
            "a == 1",
            "a = 01",
            "a = 1__0",
            "a = _1",
            "a = 1_",
            "a = 1.",
            "a = .5",
            "a = 1e",
            "a = 0x",
            "a = +0x10",
            "a = 0b12",
            "a = infinity",
            "a = +nan1",
            "a = 2023-02-29",
            "a = 2024-13-01",
            "a = 24:00:00",
            "a = 1979-05-27T07:32",
            "a = 07:32:00Z",
            "a = 'x",
            "a = \"x",
            "a = \"x\ny\"",
            "a = \"\\q\"",
            "a = \"\\u00e\"",
            "a = \"\\uD800\"",
            "a = \"\"\"x\"\"\"\"\"\"",
            "a = [1, 2",
            "a = [1 2]",
            "a = [,]",
            "a = {b = 1,}",
            "a = {b = 1\n}",
            "a = {b = 1 c = 2}",
            "a = {b = 1}\na.c = 2",
            "[a",
            "[a]]",
            "[[a]",
            "[a] b",
            "[]",
            "[a.]",
            "a = 1\na = 2",
            "[a]\n[a]",
            "a = 1\n[a]",
            "[a]\nb = 1\n[a.b]",
            "a = [1]\n[a]",
            "[[a]]\n[a]",
            "[a]\n[[a]]",
            "a = {}\n[a]",
            "a.b = 1\n[a]",
            "a = 1\na.b = 2",
            "a = true1",
            "a = tru",
            "a = \"tab\u{1}\"",
        ] {
            wrong(text);
        }
    }

    #[test]
    fn errors_have_a_place_and_what_follows_is_read() {
        let src = "a = 1\nb = \nc = 3\n[t]\nd = x\ne = 5\n";
        let (lines, index) = dump(src.as_bytes());
        let found: Vec<u64> = index
            .error
            .iter()
            .chain(&index.more_errors)
            .map(|e| e.offset)
            .collect();
        assert_eq!(found, [10, 25]);
        assert_eq!(lines, ["a = 1", "c = 3", "t = Table", " e = 5"]);
    }

    #[test]
    fn a_key_used_twice_is_an_error_where_the_second_stands() {
        assert_eq!(
            errors("a = 1\nb = 2\na = 3\n"),
            [(12, "this key is already defined".to_string())]
        );
        assert_eq!(
            errors("[a]\n[a]\n"),
            [(4, "this table is already defined".to_string())]
        );
    }

    #[test]
    fn text_that_is_not_utf8_opens_with_a_problem() {
        let index = index(b"a = \"\xff\"\n");
        assert!(matches!(
            index.error.as_ref().map(|e| &e.reason),
            Some(ParseReason::NotUtf8(_))
        ));
        assert_eq!(index.nodes.len(), 2);
    }

    #[test]
    fn a_byte_order_mark_and_crlf_do_not_move_the_ranges() {
        let src = "\u{feff}[t]\r\nname = \"\u{e9}t\u{e9}\"\r\nlist = [\r\n  1,\r\n  2,\r\n]\r\n";
        let (lines, index) = dump(src.as_bytes());
        assert_eq!(
            lines,
            [
                "t = Table",
                " name = \"\u{e9}t\u{e9}\"",
                " list = Array",
                "  1",
                "  2"
            ]
        );
        assert!(index.error.is_none());
        let list = &index.nodes[3];
        assert!(src[list.span()].starts_with("list = ["));
        assert!(src[list.span()].ends_with(']'));
        assert_eq!(index.nodes[1].start, 3);
    }

    #[test]
    fn nesting_has_a_limit() {
        let deep = format!("a = {}1{}", "[".repeat(300), "]".repeat(300));
        assert!(
            errors(&deep).iter().any(|e| e.1.contains("nested deeper")),
            "{:?}",
            errors(&deep)
        );
        fine(&format!("a = {}1{}", "[".repeat(100), "]".repeat(100)));
    }

    #[test]
    #[ignore = "a measurement, not a check"]
    #[allow(clippy::print_stdout)]
    fn measure() {
        // A synthetic file of 100 MiB, `[[package]]` after `[[package]]` as in a Cargo.lock:
        // cargo test -p xml-atlas-xml --release toml::tests::measure -- --ignored --nocapture
        let nl = char::from(10);
        let mut text = String::new();
        let mut n = 0u64;
        while text.len() < 100 << 20 {
            text.push_str(&format!(
                r#"[[package]]{nl}name = "crate-{n}"{nl}version = "1.{}.0"{nl}source = "registry+https://example.org/index"{nl}checksum = "{:064x}"{nl}dependencies = [{nl} "a-{n}",{nl} "b",{nl}]{nl}{nl}"#,
                n % 50,
                n * 7919
            ));
            n += 1;
        }
        let mut times = Vec::new();
        for _ in 0..7 {
            let t = std::time::Instant::now();
            let index = index(text.as_bytes());
            times.push(t.elapsed());
            assert!(index.error.is_none());
            std::hint::black_box(&index);
        }
        times.sort();
        let index = index(text.as_bytes());
        println!(
            "{} MiB, {n} packages, {} nodes: best {:?}, median {:?}",
            text.len() >> 20,
            index.nodes.len(),
            times[0],
            times[3]
        );
    }

    #[test]
    fn a_key_used_twice_is_found_in_a_table_of_many_keys() {
        // More keys than are compared one by one, with a byte order mark, CRLF and non-ASCII.
        let nl = [char::from(CR), char::from(LF)].iter().collect::<String>();
        for table in ["t", "u"] {
            let mut text = format!("\u{feff}[{table}]{nl}");
            for n in 0..40 {
                text.push_str(&format!("\"schlüssel{n}\" = {n}{nl}"));
            }
            assert!(index(text.as_bytes()).error.is_none());
            for again in [0, 16, 17, 39] {
                let twice = format!("{text}'schlüssel{again}' = 1{nl}");
                let error = index(twice.as_bytes()).error.expect("a key used twice");
                assert_eq!(error.offset, text.len() as u64);
                assert_eq!(error.reason, ParseReason::Toml(TomlError::DuplicateKey));
            }
        }
    }

    #[test]
    fn a_key_is_what_it_says_however_it_is_written() {
        for text in [
            r#"a = 1
"a" = 2"#,
            r#""ü" = 1
"ü" = 2"#,
            r#"x = { a = 1, 'a' = 2 }"#,
        ] {
            let error = index(text.as_bytes()).error.expect("a key used twice");
            assert_eq!(error.reason, ParseReason::Toml(TomlError::DuplicateKey));
        }
        // Each table of an array has keys of its own.
        let text = "[[p]]
a = 1
[p.q]
b = 1
[[p]]
a = 2
[p.q]
b = 2
";
        assert!(index(text.as_bytes()).error.is_none());
    }

    #[test]
    fn keys_and_strings_are_read_as_what_they_say() {
        let key = r#" a . "b.c" .'d e'. "ü" "#;
        assert_eq!(key_segments(key.as_bytes()), ["a", "b.c", "d e", "ü"]);
        // A basic string reads its escapes, a literal one does not.
        assert_eq!(string_text(br#""a\tb""#), "a\tb");
        assert_eq!(string_text(br#"'a\tb'"#), r"a\tb");
        let multi = "\"\"\"\r\none \\\r\n   two\"\"\"";
        assert_eq!(string_text(multi.as_bytes()), "one two");
        assert_eq!(string_text(b"\"cut"), "cut");
        assert_eq!(string_text(b"\""), "");
    }

    #[test]
    fn garbage_does_not_loop_or_panic() {
        let junk: Vec<&[u8]> = vec![
            b"[[[[[",
            b"\"\"\"",
            b"'''",
            b"a = {",
            b"a = [",
            b"=",
            b"[",
            b"]",
            b"\\",
            b"a.",
            b"a = \"\\",
            b"\xef\xbb",
            b"a = 1979-",
            b"a = 0x_",
        ];
        for text in junk {
            let index = index(text);
            assert!(index.nodes[0].descendants as usize == index.nodes.len() - 1);
        }
    }
}
