//! `xml-atlas-cli diff` compares two files by structure (D47, DIFF-6).

use std::process::Command;

#[test]
fn diff_prints_differences_and_exits_with_one() {
    let dir = std::env::temp_dir().join(format!("xml-atlas-cli-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The first file has a byte order mark, CRLF and non-ASCII text; the second is the same
    // document laid out differently, then one that really differs.
    let a = dir.join("a.xml");
    let same = dir.join("same.xml");
    let other = dir.join("other.xml");
    std::fs::write(
        &a,
        "\u{feff}<r id=\"1\" k=\"v\">\r\n  <t>Größe</t>\r\n  <u/>\r\n</r>\r\n",
    )
    .unwrap();
    std::fs::write(&same, "<r k='v' id='1'><t>Gr&#246;&#223;e</t><u></u></r>").unwrap();
    std::fs::write(&other, "<r id=\"2\" k=\"v\"><t>Grösse</t></r>").unwrap();
    let run = |left: &std::path::Path, right: &std::path::Path, args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
            .arg("diff")
            .arg(left)
            .arg(right)
            .args(args)
            .output()
            .unwrap();
        (
            out.status.code(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let (code, out, _) = run(&a, &same, &[]);
    assert_eq!((code, out.as_str()), (Some(0), ""));
    let (code, out, _) = run(&a, &other, &[]);
    assert_eq!(code, Some(1));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            "~ /r/@id: \"1\" -> \"2\"",
            "~ /r/t/text(): \"Größe\" -> \"Grösse\"",
            "- /r/u",
        ]
    );
    let (code, out, _) = run(&a, &other, &["--limit", "1"]);
    assert_eq!(code, Some(1));
    assert!(out.contains("--limit 1"), "{out}");
    let (code, _, err) = run(&a, &dir.join("missing.xml"), &[]);
    assert_eq!(code, Some(1));
    assert!(err.contains("missing.xml"), "{err}");
}
