//! The MCP tools on real files: a byte order mark and CRLF, Latin-1, a broken file, wide
//! parents and long lines. Saving must change only the bytes asked for (AGENTS.md, rule 7).

use std::path::PathBuf;

use serde_json::{Map, Value, json};
use xml_atlas_mcp::{Files, Folders, MAX_TEXT, ToolError, tools};

/// A copy of a corpus file in a folder of its own, to change and save.
fn copy(name: &str, test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mcp-{test}"));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join(name);
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/corpus");
    std::fs::copy(corpus.join(name), &to).unwrap();
    to
}

fn write(name: &str, test: &str, bytes: &[u8]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mcp-{test}"));
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join(name);
    std::fs::write(&to, bytes).unwrap();
    to
}

/// The tests' own folder, where every file they open is: the folder the agent may use.
fn tmp() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

/// A tool call with the tests' folder to read and write in.
fn call(docs: &mut Files, tool: &str, a: &Map<String, Value>) -> Result<Value, ToolError> {
    let folders = Folders::new(&[tmp()], &[], &tmp()).unwrap();
    xml_atlas_mcp::call(docs, tool, a, &folders)
}

fn args(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

fn run(docs: &mut Files, tool: &str, a: Value) -> Value {
    call(docs, tool, &args(a)).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

#[test]
fn tools_are_described_whole() {
    let all = tools();
    let mut names: Vec<_> = all.iter().map(|t| t.name).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all.len(), "a name twice");
    for t in &all {
        assert_eq!(t.schema["type"], "object", "{}", t.name);
        for r in t.schema["required"].as_array().unwrap() {
            assert!(
                t.schema["properties"].get(r.as_str().unwrap()).is_some(),
                "{}: required {r} is not a property",
                t.name
            );
        }
    }
}

#[test]
fn read_and_edit_a_file_with_bom_and_crlf() {
    let path = copy("utf8_bom_crlf.xml", "bom");
    let before = std::fs::read(&path).unwrap();
    let mut docs = Files::default();
    let opened = run(&mut docs, "open", json!({"path": path}));
    assert_eq!(opened["root"], "orders");
    assert_eq!(opened["well_formed"], true);
    assert_eq!(opened["encoding"], "UTF-8");
    let doc = opened["document"].clone();

    let order = run(
        &mut docs,
        "element",
        json!({"document": doc, "path": "/orders/order"}),
    );
    assert_eq!(order["line"], 4);
    assert_eq!(
        order["attributes"][1],
        json!({"name": "city", "value": "Ä"})
    );
    assert_eq!(
        order["children"][0],
        json!({"name": "customer", "count": 1})
    );

    let rows = run(
        &mut docs,
        "children",
        json!({"document": doc, "path": "/orders"}),
    );
    assert_eq!(rows["total"], 1);
    assert_eq!(rows["rows"][0]["path"], "/orders/order");
    assert_eq!(rows["rows"][0]["cells"]["customer"], "Günther & Söhne");

    let found = run(
        &mut docs,
        "find",
        json!({"document": doc, "query": "Söhne"}),
    );
    assert_eq!(found["total"], 1);
    assert_eq!(found["matches"][0]["line"], 5);
    assert_eq!(found["matches"][0]["path"], "/orders/order/customer");

    run(
        &mut docs,
        "set_text",
        json!({"document": doc, "path": "/orders/order/customer", "text": "Ärger <&> Co"}),
    );
    run(&mut docs, "undo", json!({"document": doc}));
    run(&mut docs, "redo", json!({"document": doc}));
    run(&mut docs, "save", json!({"document": doc}));
    let after = std::fs::read(&path).unwrap();
    let old = "Günther &amp; Söhne".as_bytes();
    let new = "Ärger &lt;&amp;&gt; Co".as_bytes();
    let at = before.windows(old.len()).position(|w| w == old).unwrap();
    let expected = [&before[..at], new, &before[at + old.len()..]].concat();
    assert_eq!(after, expected, "only the customer's text changed");
    assert!(after.starts_with(b"\xef\xbb\xbf") && after.windows(2).any(|w| w == b"\r\n"));
}

#[test]
fn latin1_is_saved_as_latin1() {
    let path = copy("latin1.xml", "latin1");
    let mut docs = Files::default();
    let doc = run(&mut docs, "open", json!({"path": path}))["document"].clone();
    run(
        &mut docs,
        "set_attribute",
        json!({"document": doc, "path": "/r/n", "name": "a", "value": "Bäume"}),
    );
    run(&mut docs, "save", json!({"document": doc}));
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.windows(6).any(|w| w == b"B\xe4ume\""), "{bytes:?}");
    assert!(bytes.windows(10).any(|w| w == b"Gr\xf6\xdfe \xfcber"));
}

#[test]
fn a_broken_file_is_read_but_not_edited() {
    let path = copy("malformed_unclosed.xml", "broken");
    let mut docs = Files::default();
    let opened = run(&mut docs, "open", json!({"path": path}));
    assert_eq!(opened["well_formed"], false);
    let doc = opened["document"].clone();
    let problems = run(&mut docs, "problems", json!({"document": doc}));
    assert!(problems["total"].as_u64().unwrap() >= 1);
    assert_eq!(problems["problems"][0]["severity"], "error");
    let refused = call(
        &mut docs,
        "rename",
        &args(json!({"document": doc, "path": "/shop/owner", "name": "x"})),
    );
    assert!(matches!(refused, Err(ToolError::Refused(_))), "{refused:?}");
}

#[test]
fn a_replace_that_would_break_the_document_is_undone() {
    let path = copy("utf8_bom_crlf.xml", "replace");
    let mut docs = Files::default();
    let doc = run(&mut docs, "open", json!({"path": path}))["document"].clone();
    let before = run(&mut docs, "text", json!({"document": doc}))["text"].clone();
    let refused = call(
        &mut docs,
        "replace",
        &args(json!({"document": doc, "query": "</note>", "with": ""})),
    );
    assert!(matches!(refused, Err(ToolError::Refused(_))), "{refused:?}");
    assert_eq!(
        run(&mut docs, "text", json!({"document": doc}))["text"],
        before
    );
    let replaced = run(
        &mut docs,
        "replace",
        json!({"document": doc, "query": "café", "with": "Café"}),
    );
    assert_eq!(replaced["replaced"], 1);
}

#[test]
fn lists_come_in_pages() {
    let items: String = (1..=250).map(|i| format!("<item n=\"{i}\"/>\n")).collect();
    let path = write(
        "wide.xml",
        "pages",
        format!("<list>\n{items}</list>\n").as_bytes(),
    );
    let mut docs = Files::default();
    let doc = run(&mut docs, "open", json!({"path": path}))["document"].clone();
    let page = run(
        &mut docs,
        "children",
        json!({"document": doc, "path": "/list", "offset": 200, "limit": 100}),
    );
    assert_eq!(page["total"], 250);
    assert_eq!(page["rows"].as_array().unwrap().len(), 50);
    assert_eq!(page["rows"][0]["path"], "/list/item[201]");
    assert_eq!(page["rows"][0]["cells"]["@n"], "201");
    // The path a row gives leads back to it.
    let item = run(
        &mut docs,
        "element",
        json!({"document": doc, "path": "/list/item[201]"}),
    );
    assert_eq!(item["attributes"][0]["value"], "201");
    let found = run(
        &mut docs,
        "find",
        json!({"document": doc, "query": "item", "limit": 5}),
    );
    assert_eq!(found["total"], 250);
    assert_eq!(found["matches"].as_array().unwrap().len(), 5);
    // Within one element: only the match in its tag, not the 249 others.
    let found = run(
        &mut docs,
        "find",
        json!({"document": doc, "query": "item", "within": "/list/item[201]"}),
    );
    assert_eq!(found["total"], 1);
    assert_eq!(found["matches"][0]["path"], "/list/item[201]");
}

#[test]
fn long_text_is_cut() {
    let long = "x".repeat(MAX_TEXT * 2);
    let path = write(
        "long.xml",
        "long",
        format!("<r a=\"{long}\">{long}</r>").as_bytes(),
    );
    let mut docs = Files::default();
    let doc = run(&mut docs, "open", json!({"path": path}))["document"].clone();
    let r = run(&mut docs, "element", json!({"document": doc, "path": "/r"}));
    let text = r["text"].as_str().unwrap();
    assert!(
        text.len() < MAX_TEXT + 100 && text.ends_with("bytes in all]"),
        "{}",
        text.len()
    );
    let source = run(&mut docs, "text", json!({"document": doc}));
    assert_eq!(source["cut_at_64_kib"], true);
    assert!(source["text"].as_str().unwrap().len() <= MAX_TEXT);
}

#[test]
fn unknown_documents_and_tools_are_named() {
    let mut docs = Files::default();
    let e = call(
        &mut docs,
        "element",
        &args(json!({"document": 7, "path": "/r"})),
    )
    .unwrap_err();
    assert_eq!(e.to_string(), "no open document 7; `documents` lists them");
    let e = call(&mut docs, "nonsense", &Map::new()).unwrap_err();
    assert_eq!(e.to_string(), "unknown tool nonsense");
}

#[test]
fn xpath_gives_nodes_in_pages_and_values() {
    let path = write(
        "xpath.xml",
        "xpath",
        "\u{feff}<r>\r\n  <a n=\"1\">Größe</a>\r\n  <a n=\"2\"/>\r\n  <a n=\"3\"/>\r\n</r>\r\n"
            .as_bytes(),
    );
    let mut docs = Files::default();
    let doc = run(&mut docs, "open", json!({"path": path}))["document"].clone();
    let x = |docs: &mut Files, a: Value| {
        let mut a = args(a);
        a.insert("document".into(), doc.clone());
        call(docs, "xpath", &a)
    };
    let page = x(
        &mut docs,
        json!({"expr": "//a | //a/@n", "offset": 1, "limit": 2}),
    )
    .unwrap();
    assert_eq!(page["total"], 6);
    assert_eq!(
        page["nodes"],
        json!([
            {"kind": "attribute", "path": "/r/a[1]/@n", "line": 2, "column": 6, "name": "n", "value": "1"},
            {"kind": "element", "path": "/r/a[2]", "line": 3, "column": 3, "name": "a", "value": ""},
        ])
    );
    let text = x(&mut docs, json!({"expr": "//a/text()"})).unwrap();
    assert_eq!(text["nodes"][0]["kind"], "text");
    assert_eq!(text["nodes"][0]["value"], "Größe");
    assert_eq!(
        x(&mut docs, json!({"expr": "sum(//@n) div count(//a)"})).unwrap(),
        json!({"type": "number", "value": 2.0})
    );
    assert_eq!(
        x(&mut docs, json!({"expr": "1 div 0"})).unwrap(),
        json!({"type": "number", "value": "Infinity"})
    );
    assert_eq!(
        x(&mut docs, json!({"expr": "string(//a[1])"})).unwrap(),
        json!({"type": "string", "value": "Größe"})
    );
    assert_eq!(
        x(&mut docs, json!({"expr": "count(//a) = 3"})).unwrap(),
        json!({"type": "boolean", "value": true})
    );
    // Wrong expressions say what is wrong, and where.
    let e = x(&mut docs, json!({"expr": "//a[@n = '1'"})).unwrap_err();
    assert_eq!(e.to_string(), "expected `]`, found the end at 13");
    let e = x(&mut docs, json!({"expr": "//p:a"})).unwrap_err();
    assert_eq!(
        e.to_string(),
        "the prefix `p` is not declared on the root element"
    );
    assert!(matches!(
        call(&mut docs, "xpath", &args(json!({"document": doc}))),
        Err(ToolError::Argument("expr"))
    ));
}

// ---------------------------------------------------------------------------------------------
// The folders an agent may use (D54)

/// A fresh folder for one test, with `Bücher` to read and write, `Bücher2` beside it with the
/// same start, `Archiv` to read only, and `Außen` that is none of them.
fn folders_test(test: &str) -> (PathBuf, Folders) {
    let dir = tmp().join(format!("mcp-folders-{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["Bücher", "Bücher2", "Archiv", "Außen"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        std::fs::write(
            dir.join(sub).join("ä.xml"),
            "\u{feff}<r>\r\n  <a/>\r\n</r>\r\n",
        )
        .unwrap();
    }
    let folders =
        Folders::new(&[PathBuf::from("Bücher")], &[PathBuf::from("Archiv")], &dir).unwrap();
    (dir, folders)
}

fn refused_by(folders: &Folders, docs: &mut Files, tool: &str, a: Value) -> String {
    match xml_atlas_mcp::call(docs, tool, &args(a), folders) {
        Ok(v) => panic!("{tool} was not refused: {v}"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn files_open_and_save_only_inside_the_folders() {
    let (dir, folders) = folders_test("paths");
    let mut docs = Files::default();
    let ok = |docs: &mut Files, tool: &str, a: Value| {
        xml_atlas_mcp::call(docs, tool, &args(a), &folders).unwrap_or_else(|e| panic!("{e}"))
    };

    // Inside, by an absolute path and by one relative to where the server started.
    let doc = ok(&mut docs, "open", json!({"path": dir.join("Bücher/ä.xml")}))["document"].clone();
    ok(&mut docs, "open", json!({"path": "Bücher/ä.xml"}));
    ok(&mut docs, "save", json!({"document": doc}));
    ok(
        &mut docs,
        "save_as",
        json!({"document": doc, "path": "Bücher/neu.xml"}),
    );
    assert!(dir.join("Bücher/neu.xml").exists());

    // Outside: another folder, a sibling whose name starts the same, `..` that leads out.
    for path in [
        dir.join("Außen/ä.xml"),
        dir.join("Bücher2/ä.xml"),
        dir.join("Bücher/../Außen/ä.xml"),
    ] {
        let why = refused_by(&folders, &mut docs, "open", json!({"path": path}));
        assert!(
            why.contains("outside the folders the agent may read"),
            "{why}"
        );
        assert!(
            why.contains("Bücher"),
            "the refusal names the folders: {why}"
        );
    }
    let why = refused_by(
        &folders,
        &mut docs,
        "save_as",
        json!({"document": doc, "path": dir.join("Außen/neu.xml")}),
    );
    assert!(why.contains("may write"), "{why}");
    assert!(!dir.join("Außen/neu.xml").exists());

    // A folder to read only: open, but neither save nor save as there.
    let archived = ok(&mut docs, "open", json!({"path": "Archiv/ä.xml"}))["document"].clone();
    for (tool, a) in [
        ("save", json!({"document": archived})),
        (
            "save_as",
            json!({"document": doc, "path": "Archiv/neu.xml"}),
        ),
    ] {
        let why = refused_by(&folders, &mut docs, tool, a);
        assert!(why.contains("may write"), "{tool}: {why}");
    }
    assert!(!dir.join("Archiv/neu.xml").exists());
}

/// A link inside a folder that leads out of it is followed before the check, and refused.
#[test]
fn a_link_out_of_a_folder_is_refused() {
    let (dir, folders) = folders_test("link");
    let link = dir.join("Bücher/hinaus");
    let target = dir.join("Außen");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    // A junction, which Windows lets anyone make, unlike a symbolic link.
    #[cfg(windows)]
    {
        // mklink takes only backslashes.
        let windows = |p: &PathBuf| p.to_string_lossy().replace('/', "\\");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J", &windows(&link), &windows(&target)])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    assert!(link.join("ä.xml").exists());
    let mut docs = Files::default();
    let why = refused_by(
        &folders,
        &mut docs,
        "open",
        json!({"path": link.join("ä.xml")}),
    );
    assert!(why.contains("outside the folders"), "{why}");
    let doc = xml_atlas_mcp::call(
        &mut docs,
        "open",
        &args(json!({"path": "Bücher/ä.xml"})),
        &folders,
    )
    .unwrap()["document"]
        .clone();
    let why = refused_by(
        &folders,
        &mut docs,
        "save_as",
        json!({"document": doc, "path": link.join("neu.xml")}),
    );
    assert!(why.contains("outside the folders"), "{why}");
    assert!(!target.join("neu.xml").exists());
}

/// A schema the document names outside the folders is not read: it is a problem at the
/// attribute that names it. One inside is read and checked.
#[test]
fn a_schema_outside_the_folders_is_not_read() {
    let (dir, folders) = folders_test("schema");
    let schema = "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">\
                  <xs:element name=\"Größe\" type=\"xs:positiveInteger\"/></xs:schema>";
    std::fs::write(dir.join("Außen/menge.xsd"), schema).unwrap();
    std::fs::write(dir.join("Bücher/menge.xsd"), schema).unwrap();
    let doc_naming = |location: &str| {
        format!(
            "<?xml version=\"1.0\"?>\r\n<Größe xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
             xsi:noNamespaceSchemaLocation=\"{location}\">-3</Größe>\r\n"
        )
    };
    std::fs::write(
        dir.join("Bücher/außen.xml"),
        doc_naming("../Außen/menge.xsd"),
    )
    .unwrap();
    std::fs::write(dir.join("Bücher/innen.xml"), doc_naming("menge.xsd")).unwrap();
    let mut docs = Files::default();
    let mut problems = |file: &str| {
        let doc = xml_atlas_mcp::call(&mut docs, "open", &args(json!({"path": file})), &folders)
            .unwrap()["document"]
            .clone();
        xml_atlas_mcp::call(
            &mut docs,
            "problems",
            &args(json!({"document": doc})),
            &folders,
        )
        .unwrap()
    };

    let outside = problems("Bücher/außen.xml");
    assert_eq!(outside["total"], 1, "{outside}");
    let message = outside["problems"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("outside the folders the agent may read"),
        "{message}"
    );
    assert_eq!(outside["problems"][0]["line"], 2);

    let inside = problems("Bücher/innen.xml");
    assert_eq!(inside["total"], 1, "{inside}");
    let message = inside["problems"][0]["message"].as_str().unwrap();
    assert!(
        message.starts_with("Schema: "),
        "validated against it: {message}"
    );
}

#[test]
fn the_folders_must_be_given_and_exist() {
    let base = tmp();
    let none = Folders::new(&[], &[], &base).unwrap_err();
    assert!(
        none.contains("--root DIR") && none.contains("--read-root DIR"),
        "{none}"
    );
    let missing = Folders::new(&[PathBuf::from("gibt-es-nicht-ß")], &[], &base).unwrap_err();
    assert!(missing.contains("gibt-es-nicht-ß"), "{missing}");
}
