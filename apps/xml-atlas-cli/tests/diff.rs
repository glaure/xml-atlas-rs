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

/// DIFF-13: `diff FILE`, `diff --rev X FILE` and two `--rev` compare versions in git; git is
/// only read.
#[test]
fn diff_compares_git_revisions() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("xml-atlas-cli-diff-git-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let file = dir.join("doc.xml");
    git(&["init", "-q"]);
    std::fs::write(&file, "\u{feff}<r>\r\n  <t>Größe</t>\r\n</r>\r\n").unwrap();
    git(&["add", "doc.xml"]);
    git(&["commit", "-q", "-m", "one"]);
    std::fs::write(&file, "<r><t>Grösse</t><n/></r>").unwrap();
    git(&["commit", "-q", "-a", "-m", "two"]);
    // The file on disk differs from HEAD again, in layout only and in one attribute.
    std::fs::write(&file, "<r>\n<t>Grösse</t>\n<n k=\"v\"/>\n</r>").unwrap();
    let status = git(&["status", "--porcelain"]);
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
            .arg("diff")
            .args(args)
            .arg(&file)
            .output()
            .unwrap();
        (
            out.status.code(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    // HEAD against the file on disk.
    let (code, out, _) = run(&[]);
    assert_eq!(code, Some(1));
    assert_eq!(out.lines().collect::<Vec<_>>(), ["+ /r/n/@k: \"v\""]);
    // The first commit against the file on disk, then against the second commit.
    let (code, out, _) = run(&["--rev", "HEAD~1"]);
    assert_eq!(code, Some(1));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        ["~ /r/t/text(): \"Größe\" -> \"Grösse\"", "+ /r/n"]
    );
    let (code, out, _) = run(&["--rev", "HEAD~1", "--rev", "HEAD"]);
    assert_eq!(code, Some(1));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        ["~ /r/t/text(): \"Größe\" -> \"Grösse\"", "+ /r/n"]
    );
    // The same revision twice has none.
    let (code, out, _) = run(&["--rev", "HEAD", "--rev", "HEAD"]);
    assert_eq!((code, out.as_str()), (Some(0), ""));
    // A revision that is not one, and an option in its place.
    let (code, _, err) = run(&["--rev", "nonsense"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("nonsense"), "{err}");
    let (code, _, err) = run(&["--rev=--output=x"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("Not a revision"), "{err}");
    // Reading changed nothing.
    assert_eq!(git(&["status", "--porcelain"]), status);
    let _ = std::fs::remove_dir_all(&dir);
}

/// DATA-18, DATA-19: JSON files are compared as values, a JSON file and an XML one are
/// refused, and `merge` says it is for XML.
#[test]
fn diff_compares_json_files() {
    let dir = std::env::temp_dir().join(format!("xml-atlas-cli-diff-json-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, same, other, xml) = (
        dir.join("a.json"),
        dir.join("same.json"),
        dir.join("other.json"),
        dir.join("x.xml"),
    );
    // A byte order mark, CRLF and non-ASCII text on the left; the right is laid out
    // differently, with its keys in another order and a string written with an escape.
    std::fs::write(
        &a,
        "\u{feff}{\r\n  \"name\": \"Größe\",\r\n  \"n\": [1, 2]\r\n}\r\n",
    )
    .unwrap();
    std::fs::write(&same, r#"{"n":[1,2],"name":"Größe"}"#).unwrap();
    std::fs::write(&other, r#"{"name":"Grösse","n":[1,2,3]}"#).unwrap();
    std::fs::write(&xml, "<r/>").unwrap();
    let run = |left: &std::path::Path, right: &std::path::Path, command: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
            .arg(command)
            .arg(left)
            .arg(right)
            .output()
            .unwrap();
        (
            out.status.code(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let (code, out, _) = run(&a, &same, "diff");
    assert_eq!((code, out.as_str()), (Some(0), ""));
    let (code, out, _) = run(&a, &other, "diff");
    assert_eq!(code, Some(1));
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        [
            r#"~ $.name: "\"Größe\"" -> "\"Grösse\"""#,
            r#"+ $.n[2]: "3""#
        ]
    );
    let (code, _, err) = run(&a, &xml, "diff");
    assert_ne!(code, Some(0));
    assert!(err.contains("different kinds"), "{err}");
    let (code, _, err) = run(&a, &other, "merge");
    assert_ne!(code, Some(0));
    assert!(err.contains("XML"), "{err}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// DATA-23: TOML files are compared by their data: another layout is no difference, and a
/// changed value is named by its path.
#[test]
fn diff_compares_toml_files() {
    let dir = std::env::temp_dir().join(format!("xml-atlas-cli-diff-toml-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, c) = (dir.join("a.toml"), dir.join("b.toml"), dir.join("c.toml"));
    std::fs::write(&a, "\u{feff}[shop]\r\nname = \"Größe\"\r\n").unwrap();
    std::fs::write(&b, "# moved\nshop.name = 'Größe'\n").unwrap();
    std::fs::write(&c, "shop = { name = \"Menge\" }\n").unwrap();
    let run = |other: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
            .arg("diff")
            .arg(&a)
            .arg(other)
            .output()
            .unwrap()
    };
    assert_eq!(run(&b).status.code(), Some(0));
    let changed = run(&c);
    assert_eq!(changed.status.code(), Some(1));
    let out = String::from_utf8(changed.stdout).unwrap();
    assert!(out.contains("~ shop.name"), "{out}");
    std::fs::remove_dir_all(dir).unwrap();
}
