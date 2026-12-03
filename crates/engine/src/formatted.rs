//! The formatted view (`docs/spec/text.md`, TEXT-24, TEXT-37 to TEXT-44; `docs/decisions.md`,
//! D52): a document shown as Format would write it, without changing a byte of it.
//!
//! Each row is the file's own bytes, in the file's order, after an indent the view adds. Where
//! the line breaks and indents go is Format's rule (`format.rs`): the children of an element
//! that holds only elements, comments and processing instructions each start a row; anything
//! else is shown as it is in the file, with its own line breaks. Comments are always shown and
//! text is never trimmed (TEXT-37), so the rows read as Format's result with *Remove comments*
//! and *Trim text* off.
//!
//! Nothing is kept per row or per node: [`Formatted::new`] reads the index once and keeps the
//! row every [`MARK_EVERY`]th node starts on. Rows are made for what is asked, from the mark
//! before it. A node that spans many lines in the file (a long comment, an element with
//! `xml:space="preserve"`) is not walked line by line: its rows are the file's lines, found
//! through the line index.

use std::ops::Range;

use xml_atlas_xml::{Index, NodeId, NodeKind, ROOT};

use crate::format::{self, FormatError, FormatOptions};
use crate::{Document, NodesVersion};

/// A mark is kept every this many nodes that start rows.
pub const MARK_EVERY: usize = 1024;

/// A run of text shorter than this has its line breaks counted by stepping through the line
/// starts; a longer one by searching them.
const COUNT_BY_READING: usize = 4096;

/// A document laid out as Format would write it: how many rows, and where every
/// [`MARK_EVERY`]th node starts. Made again when the nodes change ([`Formatted::is_for`]).
#[derive(Clone, Debug)]
pub struct Formatted {
    options: FormatOptions,
    version: NodesVersion,
    rows: usize,
    marks: Vec<Mark>,
}

/// One row: an indent of `depth` levels, then the file's bytes `bytes`, then `tail` when the
/// row is not one stretch of the file. The only such row is the last of a start tag that Format
/// breaks over rows (FMT-11): its last attribute, then the `>` and what follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub depth: usize,
    pub bytes: Range<usize>,
    pub tail: Option<Range<usize>>,
}

/// Node `node` starts on row `row`.
#[derive(Clone, Copy, Debug)]
struct Mark {
    node: NodeId,
    row: usize,
}

/// What one step of the walk shows: some rows of its own, then, when `run` is set, the file's
/// bytes `run`. The first line of the run goes on the last row; each line after it is a row.
struct Item {
    start: usize,
    end: usize,
    /// Rows past the first line of `run`.
    lines: usize,
    run: Option<Range<usize>>,
    /// Whether it is a node that starts rows, as opposed to an end tag.
    node: Option<NodeId>,
}

/// Walks a document in Format's order, from a node that starts rows.
struct Walk<'a> {
    doc: &'a Document,
    options: &'a FormatOptions,
    /// Elements whose children are on rows of their own, outermost first.
    open: Vec<NodeId>,
    next: usize,
    /// The first line start after where the walk is: line breaks are counted by moving it
    /// on, as the walk only goes forward.
    line: usize,
}

impl Formatted {
    /// Lays out `doc` with `options` (indent, tabs and attributes per tag line: FMT-10,
    /// FMT-11, with the document's own, FMT-15). Reads the whole index once. A document that
    /// is not well-formed has no formatted view (TEXT-42).
    pub fn new(doc: &Document, options: FormatOptions) -> Result<Self, FormatError> {
        if let Some(e) = &doc.index.error {
            return Err(FormatError::Malformed(e.clone()));
        }
        let options = Self::shown_options(doc, options);
        let mut marks = Vec::new();
        let mut rows = 0;
        let mut nodes = 0;
        let mut first = Vec::new();
        let mut walk = Walk::from(doc, &options, 1);
        while let Some(item) = walk.step(&mut first, false) {
            if let Some(node) = item.node {
                if nodes % MARK_EVERY == 0 {
                    marks.push(Mark { node, row: rows });
                }
                nodes += 1;
            }
            rows += first.len() + item.lines;
            first.clear();
        }
        Ok(Self {
            options,
            version: doc.nodes_version(),
            rows,
            marks,
        })
    }

    /// The options the view uses for `doc`: `base` with what the document's settings comment
    /// sets, comments kept and text untrimmed (TEXT-37).
    pub fn shown_options(doc: &Document, base: FormatOptions) -> FormatOptions {
        FormatOptions {
            remove_comments: false,
            trim_text: false,
            ..doc.format_options(base).options
        }
    }

    /// Whether this layout is still the one of `doc` with `options`.
    pub fn is_for(&self, doc: &Document, options: FormatOptions) -> bool {
        self.is_current(doc) && self.options == Self::shown_options(doc, options)
    }

    /// Whether it was made from `doc`'s nodes as they are. Rows are only found in a layout
    /// that is: [`Formatted::rows`] gives none and [`Formatted::row_of`] row 0 in another.
    pub fn is_current(&self, doc: &Document) -> bool {
        self.version == doc.nodes_version()
    }

    /// How many rows there are.
    pub fn len(&self) -> usize {
        self.rows
    }

    pub fn is_empty(&self) -> bool {
        self.rows == 0
    }

    /// What one indent level is: a tab, or the indent's spaces (FMT-10).
    pub fn indent_unit(&self) -> &'static str {
        const SPACES: &str = "                                ";
        if self.options.tabs {
            "\t"
        } else {
            &SPACES[..self.options.indent_size.min(SPACES.len())]
        }
    }

    /// The indent of `row`, as written.
    pub fn indent(&self, row: &Row) -> String {
        self.indent_unit().repeat(row.depth)
    }

    /// Rows `from` to `from + count`, fewer at the end.
    pub fn rows(&self, doc: &Document, from: usize, count: usize) -> Vec<Row> {
        let mut out = Vec::with_capacity(count.min(1024));
        if count == 0 || from >= self.rows || !self.is_current(doc) {
            return out;
        }
        let (mut walk, mut row) = self.walk_from_row(doc, from);
        let mut first = Vec::new();
        while out.len() < count {
            let Some(item) = walk.step(&mut first, true) else {
                break;
            };
            let here = first.len() + item.lines;
            if row + here <= from {
                row += here;
                first.clear();
                continue;
            }
            for k in 0..here {
                if row + k >= from && out.len() < count {
                    out.push(match first.get(k) {
                        Some(r) => r.clone(),
                        None => continued(doc, &item, k + 1 - first.len()),
                    });
                }
            }
            row += here;
            first.clear();
        }
        out
    }

    /// The row byte `at` of the file is shown on: the row that holds it, or for a byte the
    /// view leaves out (whitespace between nodes) the row after it. At the end of one row and
    /// the start of the next, the next.
    pub fn row_of(&self, doc: &Document, at: usize) -> usize {
        if self.rows == 0 || !self.is_current(doc) {
            return 0;
        }
        let i = self
            .marks
            .partition_point(|m| doc.index.node(m.node).start as usize <= at)
            .max(1)
            - 1;
        let mark = self.marks[i];
        let mut walk = Walk::resume(doc, &self.options, mark.node);
        let mut row = mark.row;
        let mut first = Vec::new();
        // A row that ends at `at`, kept in case the next one does not start there.
        let mut ends_here = None;
        while let Some(item) = walk.step(&mut first, true) {
            let here = first.len() + item.lines;
            if let Some(r) = ends_here {
                let starts = first.first().map_or(item.start, |f| f.bytes.start);
                return if starts == at { row } else { r };
            }
            if item.end < at {
                row += here;
                first.clear();
                continue;
            }
            // In this item: in its own rows, or in a line of its run.
            if let Some(run) = &item.run {
                let first_line_end = line_end(&doc.src, run.start, run.end);
                if item.lines > 0 && at > first_line_end {
                    let k = doc.line_of(at as u64) - doc.line_of(run.start as u64);
                    return row + first.len() - 1 + k.min(item.lines);
                }
            }
            for (k, r) in first.iter().enumerate() {
                let end = row_end(r);
                if end > at || end == at && first.get(k + 1).is_none_or(|n| n.bytes.start != at) {
                    if end == at && k + 1 == first.len() && item.lines == 0 {
                        // The item's last row ends at `at`: the next item may start there.
                        ends_here = Some(row + k);
                        break;
                    }
                    return row + k;
                }
            }
            if ends_here.is_none() {
                // Past the item's own rows: its last.
                return row + here - 1;
            }
            row += here;
            first.clear();
        }
        ends_here.unwrap_or(self.rows - 1)
    }

    /// The text from byte `a` to byte `b` as the view shows it (TEXT-41): with the indents
    /// and line breaks it adds, each line break the file's own (FMT-5; LF for a file of one
    /// line). An indent is copied when what is copied takes its whole row.
    pub fn text(&self, doc: &Document, range: Range<usize>) -> String {
        let (a, b) = (range.start, range.end);
        if a >= b || self.rows == 0 || !self.is_current(doc) {
            return String::new();
        }
        let newline = format::newline_style(&doc.src);
        let from = self.row_of(doc, a);
        let mut to = self.row_of(doc, b);
        // `b` at the start of a row: that row is not copied, nor the line break before it.
        if to > from
            && self
                .rows(doc, to, 1)
                .first()
                .is_some_and(|r| r.start() >= b)
        {
            to -= 1;
        }
        let mut out = Vec::new();
        for (i, row) in self.rows(doc, from, to - from + 1).iter().enumerate() {
            if i > 0 {
                out.extend_from_slice(newline);
            }
            if a <= row.bytes.start {
                out.extend_from_slice(self.indent(row).as_bytes());
            }
            for part in segments(row) {
                let s = part.start.max(a);
                let e = part.end.min(b);
                if s < e {
                    out.extend_from_slice(&doc.src[s..e]);
                }
            }
        }
        crate::text::decode(&out)
    }

    /// A walk that starts at the mark at or before row `row`, and that mark's row.
    fn walk_from_row<'a>(&'a self, doc: &'a Document, row: usize) -> (Walk<'a>, usize) {
        let i = self.marks.partition_point(|m| m.row <= row).max(1) - 1;
        let mark = self.marks[i];
        (Walk::resume(doc, &self.options, mark.node), mark.row)
    }
}

impl Row {
    /// The first byte shown.
    pub fn start(&self) -> usize {
        self.bytes.start
    }

    /// Past the last byte shown.
    pub fn end(&self) -> usize {
        row_end(self)
    }
}

/// The stretches of the file a row shows, in order.
pub fn segments(row: &Row) -> impl Iterator<Item = Range<usize>> + '_ {
    std::iter::once(row.bytes.clone()).chain(row.tail.clone())
}

fn row_end(row: &Row) -> usize {
    row.tail.as_ref().map_or(row.bytes.end, |t| t.end)
}

impl<'a> Walk<'a> {
    fn from(doc: &'a Document, options: &'a FormatOptions, next: usize) -> Self {
        Self {
            doc,
            options,
            open: Vec::new(),
            next,
            line: 0,
        }
    }

    /// A walk that goes on from `node`, which starts rows: its ancestors are open.
    fn resume(doc: &'a Document, options: &'a FormatOptions, node: NodeId) -> Self {
        let index = &doc.index;
        let mut open = Vec::new();
        let mut cur = index.node(node).parent;
        while cur != ROOT && cur != xml_atlas_xml::NONE {
            open.push(cur);
            cur = index.node(cur).parent;
        }
        open.reverse();
        let start = index.node(node).start;
        Self {
            doc,
            options,
            open,
            next: node as usize,
            line: doc.line_starts.partition_point(|&s| s <= start),
        }
    }

    /// The next item: its own rows go into `first`, which is empty. With `exact`, the end of
    /// the first line of a run is found, so that the last row of `first` holds it; without,
    /// only the rows are counted.
    fn step(&mut self, first: &mut Vec<Row>, exact: bool) -> Option<Item> {
        let index = &self.doc.index;
        if let Some(&top) = self.open.last() {
            let end = top as usize + 1 + index.node(top).descendants as usize;
            if self.next >= end {
                self.open.pop();
                let n = index.node(top);
                let close = n.end as usize - format::end_tag(index.raw(&self.doc.src, top)).len();
                first.push(Row {
                    depth: self.open.len(),
                    bytes: close..n.end as usize,
                    tail: None,
                });
                return Some(Item {
                    start: close,
                    end: n.end as usize,
                    lines: 0,
                    run: None,
                    node: None,
                });
            }
        }
        if self.next >= index.len() {
            return None;
        }
        let id = self.next as NodeId;
        let n = index.node(id);
        let depth = self.open.len();
        let (start, end) = (n.start as usize, n.end as usize);
        let head = start..start + n.head_len as usize;
        let src = &self.doc.src[..];
        let element = n.kind == NodeKind::Element;
        let reindents = element && reindents(src, index, id);
        let run = if element && (reindents || !format::preserves_space(src, index, id)) {
            let wrapped = self.wrapped_head(id, depth, &head, first);
            match (wrapped, reindents) {
                (true, true) => None,
                (true, false) => Some(head.end..end),
                (false, true) => Some(head.clone()),
                (false, false) => Some(start..end),
            }
        } else {
            Some(start..end)
        };
        if first.is_empty() {
            first.push(Row {
                depth,
                bytes: start..start,
                tail: None,
            });
        }
        if reindents {
            self.open.push(id);
            self.next += 1;
        } else {
            self.next += 1 + n.descendants as usize;
        }
        let mut lines = 0;
        if let Some(run) = &run {
            lines = self.line_breaks(run);
            if exact {
                let last = first.last_mut().expect("a row");
                extend(last, run.start..line_end(src, run.start, run.end));
            }
        }
        Some(Item {
            start,
            end: if reindents { head.end } else { end },
            lines,
            run,
            node: Some(id),
        })
    }

    /// How many line breaks the file has in `run`, which starts at or after where the last
    /// run ended.
    fn line_breaks(&mut self, run: &Range<usize>) -> usize {
        let starts = &self.doc.line_starts;
        let past = |at: usize| move |&s: &u64| s as usize <= at;
        if run.len() >= COUNT_BY_READING {
            // Many lines may lie ahead: found, not walked.
            let first = starts.partition_point(past(run.start));
            self.line = starts.partition_point(past(run.end));
            return self.line - first;
        }
        while self.line < starts.len() && starts[self.line] as usize <= run.start {
            self.line += 1;
        }
        let first = self.line;
        while self.line < starts.len() && starts[self.line] as usize <= run.end {
            self.line += 1;
        }
        self.line - first
    }

    /// The start tag of element `id` over rows, one attribute on each, when it has more than
    /// the options allow (FMT-11). Returns whether it did.
    fn wrapped_head(
        &self,
        id: NodeId,
        depth: usize,
        head: &Range<usize>,
        first: &mut Vec<Row>,
    ) -> bool {
        let max = self.options.max_attributes;
        let src = &self.doc.src[..];
        let bytes = &src[head.clone()];
        // Every attribute has an `=`: with no more than allowed, there is nothing to wrap.
        if max == 0 || memchr::memchr_iter(b'=', bytes).nth(max).is_none() {
            return false;
        }
        let index = &self.doc.index;
        let spans = index.attribute_spans(src, id);
        if spans.len() <= max {
            return false;
        }
        let n = index.node(id);
        first.push(Row {
            depth,
            bytes: head.start..head.start + 1 + n.name_len as usize,
            tail: None,
        });
        for span in spans {
            first.push(Row {
                depth: depth + 1,
                bytes: span,
                tail: None,
            });
        }
        let close = if bytes.ends_with(b"/>") { 2 } else { 1 };
        if let Some(last) = first.last_mut() {
            last.tail = Some(head.end - close..head.end);
        }
        true
    }
}

/// Row `k` (from 1) after the first line of `item`'s run: a line of the file, cut at the
/// run's end.
fn continued(doc: &Document, item: &Item, k: usize) -> Row {
    let run = item.run.as_ref().expect("a run");
    let line = doc.line_of(run.start as u64) + k;
    let start = doc.line_starts[line] as usize;
    Row {
        depth: 0,
        bytes: start..line_end(&doc.src, start, run.end),
        tail: None,
    }
}

/// Puts `more` after what `row` shows: in its tail when the tail ends where `more` starts,
/// else where its bytes end.
fn extend(row: &mut Row, more: Range<usize>) {
    if more.is_empty() {
        return;
    }
    match &mut row.tail {
        Some(t) if t.end == more.start => t.end = more.end,
        Some(_) => {}
        None if row.bytes.end == more.start => row.bytes.end = more.end,
        None => row.tail = Some(more),
    }
}

/// Where the line that starts at `from` ends, before its line ending, or `to`.
fn line_end(src: &[u8], from: usize, to: usize) -> usize {
    match memchr::memchr(b'\n', &src[from..to]) {
        Some(i) if i > 0 && src[from + i - 1] == b'\r' => from + i - 1,
        Some(i) => from + i,
        None => to,
    }
}

/// Whether element `id`'s children go on rows of their own: it has children, all elements,
/// comments or processing instructions, and no `xml:space="preserve"` (FMT-1, FMT-3). A wide
/// element's list of children answers without walking them (D24).
fn reindents(src: &[u8], index: &Index, id: NodeId) -> bool {
    if !index.node(id).has_children() {
        return false;
    }
    let layout_only = match index.child_elements(src, id) {
        Some(list) => !list.text,
        None => index.children(id).all(|c| {
            matches!(
                index.node(c).kind,
                NodeKind::Element | NodeKind::Comment | NodeKind::ProcessingInstruction
            )
        }),
    };
    layout_only && !format::preserves_space(src, index, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document {
        Document::from_bytes(text.as_bytes().to_vec())
    }

    /// The rows as text, each with its indent.
    fn shown(doc: &Document, f: &Formatted) -> Vec<String> {
        f.rows(doc, 0, f.len())
            .iter()
            .map(|r| {
                let mut s = f.indent(r).into_bytes();
                for part in segments(r) {
                    s.extend_from_slice(&doc.src[part]);
                }
                String::from_utf8(s).unwrap()
            })
            .collect()
    }

    /// What Format writes, as lines without their line endings and the byte order mark.
    fn format_lines(doc: &Document, options: &FormatOptions) -> Vec<String> {
        let out = doc.format(options).expect("formats");
        let out = out.strip_prefix(xml_atlas_xml::UTF8_BOM).unwrap_or(&out);
        let text = String::from_utf8(out.to_vec()).unwrap();
        let mut lines: Vec<String> = text
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
            .collect();
        assert_eq!(lines.pop().as_deref(), Some(""), "ends with a line break");
        lines
    }

    fn same_as_format(text: &str, options: FormatOptions) {
        let d = doc(text);
        let f = Formatted::new(&d, options).expect("well-formed");
        let rows = shown(&d, &f);
        assert_eq!(
            rows,
            format_lines(&d, &Formatted::shown_options(&d, options))
        );
        assert_eq!(f.len(), rows.len());
    }

    const MINIFIED: &str = "\u{feff}<?xml version=\"1.0\"?><!-- Kopf --><Bestellungen><Bestellung nr=\"1\"><Kunde>Söhne &amp; Töchter</Kunde><数量>3</数量></Bestellung><Bestellung nr=\"2\"><p xml:space=\"preserve\"> <b>x</b>\r\n  y </p><leer/></Bestellung></Bestellungen>";

    #[test]
    fn rows_read_as_format_writes() {
        same_as_format(MINIFIED, FormatOptions::default());
        same_as_format(
            MINIFIED,
            FormatOptions {
                tabs: true,
                ..Default::default()
            },
        );
        let d = doc(MINIFIED);
        let f = Formatted::new(&d, FormatOptions::default()).unwrap();
        let rows = shown(&d, &f);
        assert_eq!(rows[3], "    <Bestellung nr=\"1\">");
        assert_eq!(rows[4], "        <Kunde>Söhne &amp; Töchter</Kunde>");
        // `xml:space="preserve"` keeps its own line break; the next line is the file's.
        assert_eq!(rows[8], "        <p xml:space=\"preserve\"> <b>x</b>");
        assert_eq!(rows[9], "  y </p>");
    }

    #[test]
    fn comments_stay_and_text_is_not_trimmed() {
        // Remove comments and Trim text are for Format, not for the view (TEXT-37).
        let options = FormatOptions {
            remove_comments: true,
            trim_text: true,
            ..Default::default()
        };
        let d = doc("<r><!-- c --><t>  x  </t></r>");
        let f = Formatted::new(&d, options).unwrap();
        assert_eq!(
            shown(&d, &f),
            ["<r>", "    <!-- c -->", "    <t>  x  </t>", "</r>"]
        );
    }

    #[test]
    fn many_attributes_go_one_on_a_row() {
        let text = "<r>\r\n<e a=\"1\"  b=\"2\" c=\"ü\"  >text</e>\r\n<f a='1' b='2' c='3'/></r>";
        let options = FormatOptions {
            max_attributes: 2,
            ..Default::default()
        };
        same_as_format(text, options);
        let d = doc(text);
        let f = Formatted::new(&d, options).unwrap();
        let rows = f.rows(&d, 0, f.len());
        // `c="ü"`, then the `>` after the spaces and what follows it.
        let last = &rows[4];
        assert_eq!(&d.src[last.bytes.clone()], "c=\"ü\"".as_bytes());
        assert_eq!(&d.src[last.tail.clone().unwrap()], b">text</e>");
        // The settings comment of the document wins (FMT-15).
        same_as_format(
            "<!-- Indentation Settings\nXML Marker: Indent Size = 2\n--><r><a/></r>",
            FormatOptions::default(),
        );
    }

    #[test]
    fn the_corpus_reads_as_format_writes() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let d = Document::open(&path).unwrap();
            if d.index.error.is_some() {
                assert!(Formatted::new(&d, FormatOptions::default()).is_err());
                continue;
            }
            for options in [
                FormatOptions::default(),
                FormatOptions {
                    tabs: true,
                    max_attributes: 1,
                    ..Default::default()
                },
            ] {
                let f = Formatted::new(&d, options).unwrap();
                assert_eq!(
                    shown(&d, &f),
                    format_lines(&d, &Formatted::shown_options(&d, options)),
                    "{}",
                    path.display()
                );
            }
        }
    }

    /// Many nodes, so that rows are found from marks, and a long run of lines inside one node.
    fn big() -> String {
        let mut s = String::from("\u{feff}<r>");
        for i in 0..5000 {
            s.push_str(&format!("<o n=\"{i}\"><k>Grüße {i}</k></o>"));
            if i == 2500 {
                s.push_str("<pre xml:space=\"preserve\">");
                for j in 0..3000 {
                    s.push_str(&format!("Zeile {j}\r\n"));
                }
                s.push_str("</pre>");
            }
        }
        s.push_str("</r>");
        s
    }

    #[test]
    fn rows_from_anywhere_are_the_same_rows() {
        let d = doc(&big());
        let f = Formatted::new(&d, FormatOptions::default()).unwrap();
        assert!(f.marks.len() >= 9, "{} marks", f.marks.len());
        let all = f.rows(&d, 0, f.len());
        assert_eq!(all.len(), f.len());
        for from in [0, 1, 1023, 1024, 5000, 7504, 7505, 9000, f.len() - 3] {
            assert_eq!(
                f.rows(&d, from, 3),
                all[from..(from + 3).min(all.len())],
                "{from}"
            );
        }
        assert!(f.rows(&d, f.len(), 3).is_empty());
    }

    #[test]
    fn each_byte_is_found_on_its_row() {
        let d = doc(&big());
        let f = Formatted::new(&d, FormatOptions::default()).unwrap();
        let all = f.rows(&d, 0, f.len());
        for (i, row) in all.iter().enumerate().step_by(7) {
            for at in segments(row).flat_map(|s| s.start..s.end) {
                // The last byte of a row's end is also the next row's start.
                assert_eq!(f.row_of(&d, at), i, "byte {at}");
            }
        }
        // Whitespace the view leaves out goes to the row after it: here the CRLF inside
        // the preserved element is shown as a row break, so its bytes are on no row.
        let pre = d.src.windows(5).position(|w| w == b"<pre ").unwrap();
        let row = f.row_of(&d, pre);
        assert_eq!(all[row].start(), pre);
        assert_eq!(f.row_of(&d, 0), 0, "the byte order mark");
        assert_eq!(f.row_of(&d, d.src.len()), f.len() - 1);
    }

    #[test]
    fn a_byte_at_a_row_break_is_on_the_next_row() {
        let d = doc("<r><a/><b/></r>");
        let f = Formatted::new(&d, FormatOptions::default()).unwrap();
        // `<b/>` starts at 7, where `<a/>` ends: the cursor there is before `<b/>`.
        assert_eq!(f.row_of(&d, 7), 2);
        assert_eq!(f.row_of(&d, 11), 3, "before </r>");
        assert_eq!(f.row_of(&d, 15), 3, "the end");
        let d = doc("<r>\n  <a/>  \n</r>");
        let f = Formatted::new(&d, FormatOptions::default()).unwrap();
        assert_eq!(f.row_of(&d, 10), 1, "right after <a/>");
        assert_eq!(f.row_of(&d, 11), 2, "in the spaces after it: the next row");
    }

    #[test]
    fn copy_gives_what_is_shown() {
        let d = doc("\u{feff}<r>\r\n<a>Grüße</a><b/></r>");
        let f = Formatted::new(&d, FormatOptions::default()).unwrap();
        let start = d.src.windows(3).position(|w| w == b"<a>").unwrap();
        let all = f.text(&d, start..d.src.len());
        assert_eq!(all, "    <a>Grüße</a>\r\n    <b/>\r\n</r>");
        // Up to the start of the next row: without it.
        let b = d.src.windows(4).position(|w| w == b"<b/>").unwrap();
        assert_eq!(f.text(&d, start..b), "    <a>Grüße</a>");
        // Part of a row: no indent.
        let mid = start + 3;
        assert_eq!(f.text(&d, mid..mid + "Grüße".len()), "Grüße");
        // A file of one line: LF.
        let d = doc("<r><a/><b/></r>");
        let f = Formatted::new(&d, FormatOptions::default()).unwrap();
        assert_eq!(f.text(&d, 0..d.src.len()), "<r>\n    <a/>\n    <b/>\n</r>");
    }

    #[test]
    fn not_well_formed_has_no_formatted_view() {
        assert!(Formatted::new(&doc("<r><a></r>"), FormatOptions::default()).is_err());
    }

    #[test]
    fn a_change_makes_it_out_of_date() {
        let mut d = doc("<r><a/></r>");
        let options = FormatOptions::default();
        let f = Formatted::new(&d, options).unwrap();
        assert!(f.is_for(&d, options));
        assert!(!f.is_for(
            &d,
            FormatOptions {
                indent_size: 2,
                ..options
            }
        ));
        d.apply(crate::Edit::new(crate::StepName::Replace).replace(4..5, b"b".to_vec()))
            .unwrap();
        assert!(!f.is_for(&d, options));
    }

    /// TEXT-44: laying out the 100 MiB fixture and a compacted copy of it, and finding rows
    /// in it. `cargo test --release -p xml-atlas-engine layout_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "measures; needs fixtures/orders.xml"]
    #[allow(clippy::print_stdout)]
    fn layout_cost() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/orders.xml");
        let formatted = Document::open(path).expect("fixtures/orders.xml");
        let one_line = doc_from(formatted.compact(&FormatOptions::default()).unwrap());
        for (name, d) in [("formatted", formatted), ("compacted", one_line)] {
            let mut times = Vec::new();
            let mut f = None;
            for _ in 0..5 {
                let t = std::time::Instant::now();
                f = Some(Formatted::new(&d, FormatOptions::default()).unwrap());
                times.push(t.elapsed());
            }
            times.sort();
            let f = f.unwrap();
            let t = std::time::Instant::now();
            let mut n = 0;
            for i in 0..100 {
                n += f.rows(&d, f.len() / 100 * i, 60).len();
            }
            let rows = t.elapsed() / 100;
            let t = std::time::Instant::now();
            for i in 0..100 {
                n += f.row_of(&d, d.src.len() / 100 * i);
            }
            let row_of = t.elapsed() / 100;
            println!(
                "{name}: {} rows, {} marks ({} bytes); new: median {:?} (min {:?}, max {:?}); 60 rows {rows:?}; row_of {row_of:?} ({n})",
                f.len(),
                f.marks.len(),
                f.marks.len() * std::mem::size_of::<Mark>(),
                times[2],
                times[0],
                times[4],
            );
        }
    }

    fn doc_from(bytes: Vec<u8>) -> Document {
        Document::from_bytes(bytes)
    }
}
