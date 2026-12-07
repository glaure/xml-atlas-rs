//! The kinds of document (D57, DATA-1): XML, JSON and TOML.

use std::path::Path;

use xml_atlas_xml::Index;

/// File names that open as JSON, as the end of the name, in any letter case.
const JSON_ENDINGS: &[&str] = &[".json", ".geojson", ".jsonld", ".webmanifest"];

/// The same for TOML, and the one file named by its whole name.
const TOML_ENDINGS: &[&str] = &[".toml"];
const TOML_NAMES: &[&str] = &["cargo.lock"];

/// What a document is. It says which reader indexes the text and which Format applies. It is
/// found from the file's name (DATA-1), never from the content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DocKind {
    #[default]
    Xml,
    /// Strict JSON (DATA-4).
    Json,
    /// TOML 1.0 (DATA-5).
    Toml,
}

impl std::fmt::Display for DocKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Xml => "XML",
            Self::Json => "JSON",
            Self::Toml => "TOML",
        })
    }
}

impl DocKind {
    /// The kind a file of this name opens as: JSON for the names of DATA-1, XML for all others.
    pub fn of_path(path: &Path) -> Self {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return Self::Xml;
        };
        let name = name.to_ascii_lowercase();
        if JSON_ENDINGS.iter().any(|ending| name.ends_with(ending)) {
            Self::Json
        } else if TOML_ENDINGS.iter().any(|ending| name.ends_with(ending))
            || TOML_NAMES.contains(&name.as_str())
        {
            Self::Toml
        } else {
            Self::Xml
        }
    }

    /// Whether this is data, not markup: JSON or TOML. Their nodes are values, not elements.
    pub fn is_data(self) -> bool {
        self != Self::Xml
    }

    /// Whether documents of this kind are compared (DATA-18). TOML's comparison is not built.
    pub fn compares(self) -> bool {
        self != Self::Toml
    }

    /// The node index of `src`, read by the reader of this kind.
    pub fn index(self, src: &[u8]) -> Index {
        match self {
            Self::Xml => xml_atlas_xml::index(src),
            Self::Json => xml_atlas_xml::index_json(src),
            Self::Toml => xml_atlas_xml::index_toml(src),
        }
    }

    /// Whether the nodes can be updated for a change inside one of them, and kept while the
    /// text is broken (D9, D19). Only XML's can; a change to anything else is read again whole.
    pub fn updates_in_place(self) -> bool {
        self == Self::Xml
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_decides_in_any_letter_case() {
        for name in [
            "a.json",
            "A.JSON",
            "dir/x.GeoJSON",
            "x.jsonld",
            "app.webmanifest",
            ".json",
        ] {
            assert_eq!(DocKind::of_path(Path::new(name)), DocKind::Json, "{name}");
        }
        for name in [
            "a.xml",
            "a.jsonc",
            "a.json.xml",
            "json",
            "a.json5",
            "",
            "a.txt",
        ] {
            assert_eq!(DocKind::of_path(Path::new(name)), DocKind::Xml, "{name}");
        }
    }

    #[test]
    fn toml_is_by_the_name_in_any_letter_case() {
        for name in [
            "a.toml",
            "A.TOML",
            "dir/pyproject.Toml",
            "Cargo.lock",
            "x/CARGO.LOCK",
        ] {
            assert_eq!(DocKind::of_path(Path::new(name)), DocKind::Toml, "{name}");
        }
        for name in [
            "a.tom",
            "a.toml.xml",
            "my-cargo.lock",
            "toml",
            "a.toml.json",
        ] {
            assert_ne!(DocKind::of_path(Path::new(name)), DocKind::Toml, "{name}");
        }
        assert_eq!(DocKind::Toml.to_string(), "TOML");
        assert!(DocKind::Toml.is_data() && !DocKind::Toml.compares());
    }

    /// A file in the temp folder, removed when dropped.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let dir =
                std::env::temp_dir().join(format!("xml-atlas-kind-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("a folder");
            let path = dir.join(name);
            std::fs::write(&path, bytes).expect("a file");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().expect("a folder"));
        }
    }

    #[test]
    fn a_json_file_opens_as_json_and_an_xml_file_as_xml() {
        let json = Scratch::new("a.json", b"\xEF\xBB\xBF{\"k\": [1, 2]}\r\n");
        let doc = crate::Document::open(&json.0).expect("opens");
        assert_eq!(doc.kind, DocKind::Json);
        assert!(doc.index.error.is_none());
        assert_eq!(doc.index.nodes.len(), 5);
        // The same bytes under an XML name are an XML document, with an error.
        let xml = Scratch::new("a.xml", b"{\"k\": [1, 2]}");
        let doc = crate::Document::open(&xml.0).expect("opens");
        assert_eq!(doc.kind, DocKind::Xml);
    }

    #[test]
    fn edits_read_a_json_document_again_and_undo_restores_it() {
        use crate::{Edit, StepName};
        let file = Scratch::new("e.json", br#"{"a": 1, "b": [2]}"#);
        let mut doc = crate::Document::open(&file.0).expect("opens");
        let at = doc.src.iter().position(|&b| b == b'2').expect("a 2");
        let typed = |range, text: &[u8]| Edit::new(StepName::Typing).replace(range, text.to_vec());
        doc.apply_typed(typed(at..at + 1, b"2, 3")).expect("edits");
        assert!(
            doc.stale().is_none(),
            "JSON is read again at once, never stale"
        );
        assert_eq!(doc.index.nodes.len(), 6);
        // Typing that breaks the text shows its error at once.
        doc.apply_typed(typed(at..at + 1, b"@")).expect("edits");
        assert!(doc.index.error.is_some());
        assert!(doc.stale().is_none());
        assert!(doc.undo().is_some());
        assert!(doc.index.error.is_none());
        assert_eq!(doc.index.nodes.len(), 6);
    }

    #[test]
    fn a_repeated_key_is_a_warning_in_the_problems() {
        let file = Scratch::new("d.json", br#"{"a": 1, "a": 2}"#);
        let doc = crate::Document::open(&file.0).expect("opens");
        let problems = doc.problems();
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].severity, crate::problems::Severity::Warning);
        assert_eq!(problems[0].offset, 9);
        assert_eq!(
            problems[0].message.to_string(),
            "The key \"a\" is used twice in the object"
        );
    }

    #[test]
    fn format_and_compact_follow_the_kind() {
        let file = Scratch::new("f.json", br#"{"a":[1,2]}"#);
        let doc = crate::Document::open(&file.0).expect("opens");
        let options = crate::FormatOptions {
            indent_size: 2,
            ..Default::default()
        };
        let laid = doc.format(&options).expect("formats");
        assert_eq!(laid, b"{\n  \"a\": [\n    1,\n    2\n  ]\n}");
        assert_eq!(doc.compact(&options).expect("compacts"), br#"{"a":[1,2]}"#);
        assert!(doc.format_options(options).from_document.is_empty());
    }
}
