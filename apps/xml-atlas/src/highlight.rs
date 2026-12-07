//! XML syntax colouring, a line at a time.
//!
//! Cost scales with what is on screen, not with the file. The scanner walks bytes and cuts the
//! line only at ASCII markup characters, which are always character boundaries; lookahead
//! compares bytes and never slices in the middle of a character. A line starts in the
//! [`State`] the one above ended in; the first line on screen gets it from the index
//! ([`state_at`]), so comments, CDATA sections and attribute values that span lines are
//! coloured right (TEXT-3).

use std::ops::Range;

use egui::FontId;
use egui::text::{LayoutJob, TextFormat};
use xml_atlas_engine::xml::{Folded, Index, NodeKind, ROOT};

use crate::theme::Syntax;

/// Where in the markup a line starts or ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Text,
    TagName,
    InTag,
    /// Inside an attribute value quoted with this byte.
    Value(u8),
    Comment,
    CData,
}

/// What a piece of a line is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Text,
    Tag,
    Attr,
    Value,
    Comment,
    Punct,
}

/// Lays out `line`, which starts in state `start`. Returns the job and the state at its end:
/// what the next row of a wrapped line starts in (TEXT-13). The next line starts in
/// [`after_line_break`] of it.
pub fn line_job(line: &str, font: &FontId, p: &Syntax, start: State) -> (LayoutJob, State) {
    let mut job = LayoutJob::default();
    let end = walk(line.as_bytes(), start, |r, role| {
        let color = match role {
            Role::Text => p.text,
            Role::Tag => p.tag,
            Role::Attr => p.attribute_name,
            Role::Value => p.attribute_value,
            Role::Comment => p.comment,
            Role::Punct => p.punctuation,
        };
        job.append(
            &line[r],
            0.0,
            TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
    });
    (job, end)
}

/// [`line_job`] for JSON (DATA-6): keys, strings, numbers, `true`, `false`, `null` and the
/// punctuation each in a colour of the theme. A string never spans lines, so only a wrapped
/// row can start inside one (`State::Value`); every line starts in `State::Text`.
pub fn json_line_job(line: &str, font: &FontId, p: &Syntax, start: State) -> (LayoutJob, State) {
    let mut job = LayoutJob::default();
    let end = json_walk(line.as_bytes(), start, |r, role| {
        let color = match role {
            Role::Text => p.text,
            Role::Tag => p.tag,
            Role::Attr => p.attribute_name,
            Role::Value => p.attribute_value,
            Role::Comment => p.comment,
            Role::Punct => p.punctuation,
        };
        job.append(
            &line[r],
            0.0,
            TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
    });
    (job, end)
}

/// [`line_job`] for TOML (DATA-7): comments, keys, strings, numbers and dates, `true` and
/// `false`, and the names of tables each in a colour of the theme. A string that spans
/// lines starts the next in `State::Comment` (`\"\"\"`) or `State::CData` (`'''`); a wrapped row
/// can also start inside a one-line string (`State::Value`).
pub fn toml_line_job(line: &str, font: &FontId, p: &Syntax, start: State) -> (LayoutJob, State) {
    let mut job = LayoutJob::default();
    let end = toml_walk(line.as_bytes(), start, |r, role| {
        let color = match role {
            Role::Text => p.text,
            Role::Tag => p.tag,
            Role::Attr => p.attribute_name,
            Role::Value => p.attribute_value,
            Role::Comment => p.comment,
            Role::Punct => p.punctuation,
        };
        job.append(
            &line[r],
            0.0,
            TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
    });
    (job, end)
}

/// The state a TOML line starting at byte `at` starts in: inside a string that spans lines,
/// or not.
pub fn toml_state_at(index: &Index, src: &[u8], at: usize) -> State {
    let id = index.innermost_at(at as u64);
    if id == ROOT {
        return State::Text;
    }
    let n = index.node(id);
    let value = n.start as usize + n.head_len as usize;
    if n.kind != NodeKind::String || at <= value || at >= n.end as usize {
        return State::Text;
    }
    match src.get(value..value + 3) {
        Some(b"\"\"\"") => State::Comment,
        Some(b"'''") => State::CData,
        _ => State::Text,
    }
}

/// The end of the string of `quote` whose text starts at `at`, after its closing quote(s);
/// `None` when the line ends first. `triple` is for the multi-line kinds.
fn toml_string_end(b: &[u8], mut at: usize, quote: u8, triple: bool) -> Option<usize> {
    while at < b.len() {
        match b[at] {
            c if c == quote => {
                let run = b[at..].iter().take_while(|&&c| c == quote).count();
                if !triple {
                    return Some(at + 1);
                }
                if run >= 3 {
                    return Some(at + run.min(5));
                }
                at += run;
            }
            b'\\' if quote == b'"' => at += 2,
            _ => at += 1,
        }
    }
    None
}

/// Walks one line of TOML from `state`, handing each non-empty piece to `emit`.
fn toml_walk(b: &[u8], state: State, mut emit: impl FnMut(Range<usize>, Role)) -> State {
    let mut i = 0;
    let carried = match state {
        State::Comment => Some((b'"', true)),
        State::CData => Some((b'\'', true)),
        State::Value(q) => Some((q, false)),
        _ => None,
    };
    if let Some((quote, triple)) = carried {
        match toml_string_end(b, 0, quote, triple) {
            Some(end) => {
                emit(0..end, Role::Value);
                i = end;
            }
            None => {
                emit(0..b.len(), Role::Value);
                return state;
            }
        }
    }
    let first = b.iter().position(|c| !matches!(c, b' ' | b'\t'));
    // A key is before the first `=` outside strings.
    let mut key_end = 0;
    let mut quote = None;
    for (at, &c) in b.iter().enumerate() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(c),
            (None, b'=') => {
                key_end = at;
                break;
            }
            (None, b'#') => break,
            _ => {}
        }
    }
    let mut header = i == 0 && first.is_some_and(|f| b[f] == b'[') && state == State::Text;
    while i < b.len() {
        let c = b[i];
        let start = i;
        match c {
            b'#' => {
                emit(start..b.len(), Role::Comment);
                return State::Text;
            }
            b'"' | b'\'' => {
                let triple = b[i..].starts_with(&[c; 3]);
                let from = if triple { i + 3 } else { i + 1 };
                let Some(end) = toml_string_end(b, from, c, triple) else {
                    emit(start..b.len(), Role::Value);
                    return match (c, triple) {
                        (b'"', true) => State::Comment,
                        (_, true) => State::CData,
                        _ => State::Value(c),
                    };
                };
                let next = b[end..].iter().find(|c| !matches!(c, b' ' | b'\t'));
                let key = header || next == Some(&b'=') || (start < key_end && next == Some(&b'.'));
                emit(start..end, if key { Role::Attr } else { Role::Value });
                i = end;
            }
            b' ' | b'\t' | b'\r' | b'\n' => {
                while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
                    i += 1;
                }
                emit(start..i, Role::Text);
            }
            b'[' | b']' => {
                emit(start..i + 1, Role::Punct);
                i += 1;
                if c == b']' && header && !b[i..].starts_with(b"]") {
                    header = false;
                }
            }
            b'{' | b'}' | b',' | b'=' => {
                emit(start..i + 1, Role::Punct);
                i += 1;
            }
            b'.' if start < key_end || header => {
                emit(start..i + 1, Role::Punct);
                i += 1;
            }
            _ => {
                // A bare key, name, number, date or word, up to a byte that ends it.
                while i < b.len()
                    && !matches!(
                        b[i],
                        b' ' | b'\t'
                            | b'\r'
                            | b'\n'
                            | b'='
                            | b','
                            | b'{'
                            | b'}'
                            | b'['
                            | b']'
                            | b'#'
                            | b'"'
                            | b'\''
                    )
                    && !(b[i] == b'.' && (start < key_end || header))
                {
                    i += 1;
                }
                if i == start {
                    i += 1;
                }
                let word = &b[start..i];
                let next = b[i..].iter().find(|c| !matches!(c, b' ' | b'\t'));
                let role = if header {
                    Role::Tag
                } else if next == Some(&b'=') || (start < key_end && next == Some(&b'.')) {
                    Role::Attr
                } else if matches!(word, b"true" | b"false") {
                    Role::Punct
                } else if word[0].is_ascii_digit() || matches!(word[0], b'+' | b'-' | b'i' | b'n') {
                    Role::Tag
                } else {
                    Role::Text
                };
                emit(start..i, role);
            }
        }
    }
    State::Text
}

/// Walks one line of JSON from `state`, handing each non-empty piece to `emit`.
fn json_walk(b: &[u8], state: State, mut emit: impl FnMut(Range<usize>, Role)) -> State {
    let mut i = 0;
    if state == State::Value(b'"') {
        // The rest of a string a wrapped row cut.
        match string_end(b, 0) {
            Some(end) => {
                emit(0..end, Role::Value);
                i = end;
            }
            None => {
                emit(0..b.len(), Role::Value);
                return state;
            }
        }
    }
    while i < b.len() {
        let c = b[i];
        let start = i;
        match c {
            b'"' => match string_end(b, i + 1) {
                Some(end) => {
                    // A key is the string a colon follows.
                    let colon = b[end..].iter().find(|c| !matches!(c, b' ' | b'\t')) == Some(&b':');
                    emit(start..end, if colon { Role::Attr } else { Role::Value });
                    i = end;
                }
                None => {
                    emit(start..b.len(), Role::Value);
                    return State::Value(b'"');
                }
            },
            b'{' | b'}' | b'[' | b']' | b',' | b':' => {
                emit(start..i + 1, Role::Punct);
                i += 1;
            }
            b' ' | b'\t' | b'\r' | b'\n' => {
                while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
                    i += 1;
                }
                emit(start..i, Role::Text);
            }
            b'-' | b'0'..=b'9' => {
                while i < b.len() && matches!(b[i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    i += 1;
                }
                emit(start..i, Role::Tag);
            }
            b'a'..=b'z' | b'A'..=b'Z' => {
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word = &b[start..i];
                let known = matches!(word, b"true" | b"false" | b"null");
                emit(start..i, if known { Role::Punct } else { Role::Text });
            }
            _ => {
                // Anything else, up to a byte that starts something: always on a boundary.
                i += 1;
                while i < b.len() && !starts_json(b[i]) {
                    i += 1;
                }
                emit(start..i, Role::Text);
            }
        }
    }
    State::Text
}

/// Whether a byte starts a piece of JSON of its own: anything else belongs to the run before it.
fn starts_json(c: u8) -> bool {
    matches!(
        c,
        b'"' | b'{' | b'}' | b'[' | b']' | b',' | b':' | b' ' | b'\t' | b'\r' | b'\n' | b'-'
            | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z'
    )
}

/// The end of a string from `at`, just after its closing quote; `None` when the line ends
/// first.
fn string_end(b: &[u8], mut at: usize) -> Option<usize> {
    while at < b.len() {
        match b[at] {
            b'"' => return Some(at + 1),
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
    None
}

/// The state at the end of `line`, which starts in `start`, without laying it out: for a
/// view that keeps each line's start state, such as the reference preview (REF-5).
pub fn end_state(line: &str, start: State) -> State {
    walk(line.as_bytes(), start, |_, _| {})
}

/// The state a line starts in after a line that ended in `end`: the line break after an
/// element name ends the name.
pub fn after_line_break(end: State) -> State {
    if end == State::TagName {
        State::InTag
    } else {
        end
    }
}

/// The state at byte `at` of the source, from the node that holds it: what a line starting
/// there starts in. Reads only the start tag around `at`, if any.
pub fn state_at(index: &Index, src: &[u8], at: usize) -> State {
    let id = index.innermost_at(at as u64);
    if id == ROOT {
        return State::Text;
    }
    let n = index.node(id);
    let start = n.start as usize;
    if at <= start {
        return State::Text;
    }
    let markup = |end: usize| {
        walk(
            src.get(start..end).unwrap_or_default(),
            State::Text,
            |_, _| {},
        )
    };
    match n.kind {
        NodeKind::Comment => State::Comment,
        NodeKind::CData => State::CData,
        NodeKind::Element if at < start + n.head_len as usize => markup(at),
        NodeKind::Element => match index.folded_span(src, id) {
            Some(r) if n.folded == Folded::CData && r.start < at && at < r.end => State::CData,
            _ => State::Text,
        },
        NodeKind::ProcessingInstruction | NodeKind::Declaration | NodeKind::DocType => markup(at),
        // JSON has its own highlighting, when the window opens it (D57).
        NodeKind::Text | NodeKind::Document => State::Text,
        NodeKind::Object
        | NodeKind::Array
        | NodeKind::String
        | NodeKind::Number
        | NodeKind::True
        | NodeKind::False
        | NodeKind::Null
        | NodeKind::DateTime
        | NodeKind::Table
        | NodeKind::TableArray => State::Text,
    }
}

/// Walks `b` from `state`, handing each non-empty piece to `emit`, and returns the state at
/// its end.
fn walk(b: &[u8], mut state: State, mut emit: impl FnMut(Range<usize>, Role)) -> State {
    let mut push = |r: Range<usize>, role: Role| {
        if !r.is_empty() {
            emit(r, role);
        }
    };
    let mut seg = 0;
    // The opening quote of the value being walked, when it is on this line.
    let mut quote_at = None;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match state {
            State::Text if c == b'<' => {
                push(seg..i, Role::Text);
                if b[i..].starts_with(b"<!--") {
                    state = State::Comment;
                    seg = i;
                    i += 4;
                    continue;
                }
                if b[i..].starts_with(b"<![CDATA[") {
                    push(i..i + 9, Role::Punct);
                    state = State::CData;
                    i += 9;
                    seg = i;
                    continue;
                }
                let n = if b
                    .get(i + 1)
                    .is_some_and(|&n| n == b'/' || n == b'?' || n == b'!')
                {
                    2
                } else {
                    1
                };
                push(i..i + n, Role::Punct);
                i += n;
                seg = i;
                state = State::TagName;
                continue;
            }
            State::Comment if b[i..].starts_with(b"-->") => {
                push(seg..i + 3, Role::Comment);
                i += 3;
                seg = i;
                state = State::Text;
                continue;
            }
            State::CData if b[i..].starts_with(b"]]>") => {
                push(seg..i, Role::Text);
                push(i..i + 3, Role::Punct);
                i += 3;
                seg = i;
                state = State::Text;
                continue;
            }
            State::TagName if c.is_ascii_whitespace() || c == b'>' || c == b'/' || c == b'?' => {
                push(seg..i, Role::Tag);
                seg = i;
                state = State::InTag;
                continue;
            }
            State::InTag if c == b'"' || c == b'\'' => {
                push(seg..i, Role::Attr);
                seg = i;
                quote_at = Some(i);
                state = State::Value(c);
            }
            State::InTag if c == b'=' || c == b'>' || c == b'/' || c == b'?' => {
                push(seg..i, Role::Attr);
                push(i..i + 1, Role::Punct);
                seg = i + 1;
                if c == b'>' {
                    state = State::Text;
                }
            }
            State::Value(q) if c == q && quote_at != Some(i) => {
                push(seg..i + 1, Role::Value);
                seg = i + 1;
                state = State::InTag;
            }
            _ => {}
        }
        i += 1;
    }
    let role = match state {
        State::Text | State::CData => Role::Text,
        State::TagName => Role::Tag,
        State::InTag => Role::Attr,
        State::Value(_) => Role::Value,
        State::Comment => Role::Comment,
    };
    push(seg..b.len(), role);
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use egui::Color32;

    fn pieces(line: &str) -> Vec<(String, Color32)> {
        pieces_from(line, State::Text).0
    }

    fn pieces_from(line: &str, start: State) -> (Vec<(String, Color32)>, State) {
        let (job, end) = line_job(line, &FontId::monospace(13.0), &Theme::dark().syntax, start);
        let pieces = job
            .sections
            .iter()
            .map(|s| {
                let range = s.byte_range.start.0..s.byte_range.end.0;
                (job.text[range].to_string(), s.format.color)
            })
            .collect();
        (pieces, after_line_break(end))
    }

    /// A comment, a CDATA section and an attribute value over several lines, with a byte order
    /// mark, CRLF and umlauts.
    const SPANNING: &str = "\u{feff}<?xml version=\"1.0\"?>\r\n<r>\r\n<!-- Größe\r\n  <a x=\"1\"> Maße -->\r\n<c><![CDATA[ä\r\n<b x=\"\r\n]]></c>\r\n<d t=\"eins\r\nzwei\" u='\r\n'>Öl</d>\r\n<e\r\n  k=\"v\"/>\r\n</r>\r\n";

    /// The lines of `src` after the byte order mark, each with where it starts.
    fn lines(src: &str) -> Vec<(usize, &str)> {
        let bom = if src.starts_with('\u{feff}') { 3 } else { 0 };
        let mut at = bom;
        src[bom..]
            .split('\n')
            .map(|l| {
                let start = at;
                at += l.len() + 1;
                (start, l.trim_end_matches('\r'))
            })
            .collect()
    }

    /// Lines inside a comment, CDATA or a value are coloured as such, not from scratch
    /// (TEXT-3).
    #[test]
    fn constructs_over_lines_keep_their_colour() {
        let p = Theme::dark().syntax;
        let mut state = State::Text;
        let mut got = Vec::new();
        for (_, line) in lines(SPANNING) {
            let (pieces, end) = pieces_from(line, state);
            got.push(pieces);
            state = end;
        }
        let at = |line: usize| got[line].clone();
        // Line 3: `  <a x="1"> Maße -->`, all comment.
        assert_eq!(at(3), [("  <a x=\"1\"> Maße -->".to_string(), p.comment)]);
        // Line 5: `<b x="` inside CDATA is text; then `]]>` ends it.
        assert_eq!(at(5), [("<b x=\"".to_string(), p.text)]);
        // egui joins neighbouring pieces of one colour.
        assert_eq!(at(6)[0], ("]]></".to_string(), p.punctuation));
        assert_eq!(at(6)[1], ("c".to_string(), p.tag));
        // Line 8: `zwei"` closes the value; ` u` is an attribute again.
        assert_eq!(at(8)[0], ("zwei\"".to_string(), p.attribute_value));
        assert_eq!(at(8)[1], (" u".to_string(), p.attribute_name));
        // Line 9: `'>Öl</d>`: a value that is only its closing quote.
        assert_eq!(at(9)[0], ("'".to_string(), p.attribute_value));
        assert_eq!(at(9)[2], ("Öl".to_string(), p.text));
        // Line 11: `  k="v"/>`, an attribute after a line break in the start tag.
        assert_eq!(at(11)[0], ("  k".to_string(), p.attribute_name));
        assert_eq!(state, State::Text);
    }

    /// The state the index gives for each line's start is the one carried down from the top,
    /// so the view may start at any line.
    #[test]
    fn state_from_the_index_equals_the_carried_state() {
        let src = SPANNING.as_bytes();
        let index = xml_atlas_engine::xml::index(src);
        assert!(index.error.is_none());
        let mut state = State::Text;
        for (n, (start, line)) in lines(SPANNING).into_iter().enumerate() {
            assert_eq!(state_at(&index, src, start), state, "line {n}: {line}");
            state = pieces_from(line, state).1;
        }
    }

    fn joined(line: &str) -> String {
        pieces(line).into_iter().map(|(text, _)| text).collect()
    }

    #[test]
    fn non_ascii_text_does_not_panic_and_is_kept() {
        for line in [
            "<!-- Größe und Maße -->",
            "<!-- 日本語 – ünïcödé",
            "ünïcödé --> <a>",
            "<größe maß=\"Füße\">Äpfel &amp; Öl</größe>",
            "<a b='€'/>€",
            "é",
        ] {
            assert_eq!(joined(line), line);
        }
    }

    #[test]
    fn colours_each_part() {
        let p = Theme::dark().syntax;
        let got = pieces("<a x=\"1\">t</a><!-- c -->");
        let want = [
            ("<", p.punctuation),
            ("a", p.tag),
            (" x", p.attribute_name),
            ("=", p.punctuation),
            ("\"1\"", p.attribute_value),
            (">", p.punctuation),
            ("t", p.text),
            ("</", p.punctuation),
            ("a", p.tag),
            (">", p.punctuation),
            ("<!-- c -->", p.comment),
        ];
        let want: Vec<_> = want.iter().map(|(t, c)| (t.to_string(), *c)).collect();
        assert_eq!(got, want);
    }

    fn json_pieces(line: &str, start: State) -> (Vec<(String, Role)>, State) {
        let mut out = Vec::new();
        let end = json_walk(line.as_bytes(), start, |r, role| {
            out.push((line[r].to_string(), role))
        });
        (out, end)
    }

    /// DATA-6: keys, strings, numbers and words each have a colour; nothing is lost or split
    /// in the middle of a character.
    #[test]
    fn json_lines_are_cut_into_keys_strings_numbers_and_words() {
        let line = r#"  "a b": [1, -2.5e3, true, "x\"y é", null],"#;
        let (pieces, end) = json_pieces(line, State::Text);
        let roles: Vec<(&str, Role)> = pieces.iter().map(|(t, r)| (t.as_str(), *r)).collect();
        assert_eq!(
            roles,
            [
                ("  ", Role::Text),
                (r#""a b""#, Role::Attr),
                (":", Role::Punct),
                (" ", Role::Text),
                ("[", Role::Punct),
                ("1", Role::Tag),
                (",", Role::Punct),
                (" ", Role::Text),
                ("-2.5e3", Role::Tag),
                (",", Role::Punct),
                (" ", Role::Text),
                ("true", Role::Punct),
                (",", Role::Punct),
                (" ", Role::Text),
                (r#""x\"y é""#, Role::Value),
                (",", Role::Punct),
                (" ", Role::Text),
                ("null", Role::Punct),
                ("]", Role::Punct),
                (",", Role::Punct),
            ]
        );
        assert_eq!(end, State::Text);
        let joined: String = pieces.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(joined, line);
    }

    #[test]
    fn a_row_that_cuts_a_json_string_goes_on_in_the_next() {
        let (pieces, end) = json_pieces(r#"{"long": "start of a str"#, State::Text);
        assert_eq!(pieces.last().unwrap().1, Role::Value);
        assert_eq!(end, State::Value(b'"'));
        let (pieces, end) = json_pieces(r#"ing", 1"#, end);
        assert_eq!(pieces[0], (r#"ing""#.to_string(), Role::Value));
        assert_eq!(end, State::Text);
        let (_, end) = json_pieces("no end", State::Value(b'"'));
        assert_eq!(end, State::Value(b'"'));
    }

    /// Whatever the bytes, every piece is cut on a character boundary and together they are
    /// the line.
    #[test]
    fn json_noise_is_covered_without_loss() {
        for line in [
            r#"#$%&é日本😀 ?? "é"#,
            r#"{"日本": 😀}"#,
            "tru e nul",
            "-",
            "1e",
            r"\",
            r#""\"#,
        ] {
            let (pieces, _) = json_pieces(line, State::Text);
            let joined: String = pieces.iter().map(|(t, _)| t.as_str()).collect();
            assert_eq!(joined, line);
        }
    }
}
