//! Format and Compact for JSON (DATA-11): only the white space between tokens changes. Keys,
//! strings, numbers and their escapes stay as written, and so do the white space before the
//! first token and after the last, the byte order mark and the line ending.

use xml_atlas_xml::{Index, UTF8_BOM};

use crate::format::{FormatError, FormatOptions, newline_style};

/// The JSON of `src` laid out one member or item to a line, or, with `compact`, on one line.
/// Empty objects and arrays stay `{}` and `[]`. Refuses text that has an error.
pub fn write(
    src: &[u8],
    index: &Index,
    options: &FormatOptions,
    compact: bool,
) -> Result<Vec<u8>, FormatError> {
    if let Some(e) = &index.error {
        return Err(FormatError::Malformed(e.clone()));
    }
    let newline = newline_style(src);
    let unit: Vec<u8> = if options.tabs {
        b"\t".to_vec()
    } else {
        vec![b' '; options.indent_size]
    };
    let mut out = Vec::with_capacity(src.len() + src.len() / 4);
    let base = if src.starts_with(UTF8_BOM) {
        UTF8_BOM.len()
    } else {
        0
    };
    let mut i = base;
    let is_space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r');
    // White space before the first token stays.
    while src.get(i).copied().is_some_and(is_space) {
        i += 1;
    }
    out.extend_from_slice(&src[..i]);
    let last = src.iter().rposition(|&b| !is_space(b)).map_or(0, |p| p + 1);
    let mut depth = 0usize;
    let line = |out: &mut Vec<u8>, depth: usize| {
        out.extend_from_slice(newline);
        for _ in 0..depth {
            out.extend_from_slice(&unit);
        }
    };
    while i < last {
        let b = src[i];
        match b {
            _ if is_space(b) => i += 1,
            b'{' | b'[' => {
                out.push(b);
                i += 1;
                let mut next = i;
                while src.get(next).copied().is_some_and(is_space) {
                    next += 1;
                }
                let closer = if b == b'{' { b'}' } else { b']' };
                if src.get(next) == Some(&closer) {
                    out.push(closer);
                    i = next + 1;
                } else {
                    depth += 1;
                    if !compact {
                        line(&mut out, depth);
                    }
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                if !compact {
                    line(&mut out, depth);
                }
                out.push(b);
                i += 1;
            }
            b',' => {
                out.push(b',');
                if !compact {
                    line(&mut out, depth);
                }
                i += 1;
            }
            b':' => {
                out.push(b':');
                if !compact {
                    out.push(b' ');
                }
                i += 1;
            }
            b'"' => {
                let mut end = i + 1;
                while end < src.len() && src[end] != b'"' {
                    end += if src[end] == b'\\' { 2 } else { 1 };
                }
                let end = (end + 1).min(src.len());
                out.extend_from_slice(&src[i..end]);
                i = end;
            }
            _ => {
                let end = src[i..]
                    .iter()
                    .position(|&c| is_space(c) || matches!(c, b',' | b':' | b'}' | b']'))
                    .map_or(src.len(), |p| i + p);
                out.extend_from_slice(&src[i..end]);
                i = end;
            }
        }
    }
    // White space after the last token stays.
    out.extend_from_slice(&src[last.max(i)..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DocKind;

    fn run(src: &str, compact: bool) -> String {
        let options = FormatOptions {
            indent_size: 2,
            ..FormatOptions::default()
        };
        let bytes = src.as_bytes();
        let out = write(bytes, &DocKind::Json.index(bytes), &options, compact).expect("formats");
        String::from_utf8(out).expect("UTF-8")
    }

    #[test]
    fn lays_out_one_member_to_a_line() {
        assert_eq!(
            run(r#"{"a":1,"b":[true,null,{}],"c":{"d":[]}}"#, false),
            "{\n  \"a\": 1,\n  \"b\": [\n    true,\n    null,\n    {}\n  ],\n  \"c\": {\n    \"d\": []\n  }\n}"
        );
    }

    #[test]
    fn compact_is_the_opposite_and_both_are_stable() {
        let src = "{\n  \"a\": [1, 2.50, \"x y\"],\n\t\"b\"  :  { }\n}\n";
        let one = run(src, true);
        assert_eq!(one, "{\"a\":[1,2.50,\"x y\"],\"b\":{}}\n");
        let laid = run(src, false);
        assert_eq!(run(&laid, false), laid);
        assert_eq!(run(&laid, true), one);
        assert_eq!(run(&one, false), laid);
    }

    #[test]
    fn only_white_space_changes() {
        // Escapes, a number's text, key order, a key twice, and non-ASCII stay as written.
        let src = r#"{"b" : "\u00e9\"\\ é 日本", "a":1E+2 ,"b":-0.10}"#;
        let squeezed: String = src.chars().filter(|c| !matches!(c, ' ')).collect();
        let out = run(src, false);
        // Without its layout, the output is the input without its spaces outside strings.
        let strip = |s: &str| {
            let (mut out, mut inside, mut escaped) = (String::new(), false, false);
            for c in s.chars() {
                if inside {
                    out.push(c);
                    match (escaped, c) {
                        (false, '\\') => escaped = true,
                        (false, '"') => inside = false,
                        _ => escaped = false,
                    }
                } else if c == '"' {
                    inside = true;
                    out.push(c);
                } else if !c.is_whitespace() {
                    out.push(c);
                }
            }
            out
        };
        assert_eq!(strip(&out), strip(src));
        assert!(out.contains(r#""\u00e9\"\\ é 日本""#), "{out}");
        assert!(!squeezed.is_empty());
    }

    #[test]
    fn keeps_the_byte_order_mark_crlf_tabs_and_the_ends() {
        let src = "\u{FEFF}\r\n  {\"a\":[1]}\r\n\r\n";
        let bytes = src.as_bytes();
        let options = FormatOptions {
            tabs: true,
            ..FormatOptions::default()
        };
        let out = write(bytes, &DocKind::Json.index(bytes), &options, false).expect("formats");
        assert_eq!(
            String::from_utf8(out).expect("UTF-8"),
            "\u{FEFF}\r\n  {\r\n\t\"a\": [\r\n\t\t1\r\n\t]\r\n}\r\n\r\n"
        );
    }

    #[test]
    fn a_top_value_that_is_not_a_container_and_an_empty_file() {
        assert_eq!(run("  \"a\"  ", false), "  \"a\"  ");
        assert_eq!(run("12\n", true), "12\n");
        let bytes = b"";
        let r = write(
            bytes,
            &DocKind::Json.index(bytes),
            &FormatOptions::default(),
            false,
        );
        assert!(matches!(r, Err(FormatError::Malformed(_))));
    }

    #[test]
    fn refuses_text_with_an_error() {
        let bytes = br#"{"a": 1,}"#;
        let r = write(
            bytes,
            &DocKind::Json.index(bytes),
            &FormatOptions::default(),
            false,
        );
        assert!(matches!(r, Err(FormatError::Malformed(_))));
    }
}
