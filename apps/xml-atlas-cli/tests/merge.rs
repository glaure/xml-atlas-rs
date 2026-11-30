//! `xml-atlas-cli merge` takes differences of one file into another (D48, DIFF-21).

use std::path::Path;
use std::process::Command;

fn run(args: &[&Path], extra: &[&str]) -> (Option<i32>, Vec<u8>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
        .arg("merge")
        .args(args)
        .args(extra)
        .output()
        .unwrap();
    (
        out.status.code(),
        out.stdout,
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn merge_takes_differences_and_keeps_every_other_byte() {
    let dir = std::env::temp_dir().join(format!("xml-atlas-cli-merge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The target has a byte order mark, CRLF and non-ASCII text; the source is laid out
    // differently and differs in three places: an attribute, a text and a new element.
    let target = dir.join("target.xml");
    let source = dir.join("source.xml");
    let before = "\u{feff}<r id='1'>\r\n    <t>Größe</t>\r\n    <u>same</u>\r\n</r>\r\n";
    std::fs::write(&target, before).unwrap();
    std::fs::write(
        &source,
        "<r id=\"2\">\n  <t>Grösse</t>\n  <u>same</u>\n  <n k=\"v\">neu\n  </n>\n</r>\n",
    )
    .unwrap();

    // All of them: the quote and the indentation are the target's, so are its line endings.
    let (code, out, err) = run(&[&target, &source], &[]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\u{feff}<r id='2'>\r\n    <t>Grösse</t>\r\n    <u>same</u>\r\n    <n k=\"v\">neu\r\n  </n>\r\n</r>\r\n"
    );
    // The files are as they were.
    assert_eq!(std::fs::read_to_string(&target).unwrap(), before);

    // Only the second difference, numbered as `diff` lists them.
    let diff = Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
        .arg("diff")
        .arg(&target)
        .arg(&source)
        .output()
        .unwrap();
    let listed = String::from_utf8(diff.stdout).unwrap();
    assert_eq!(listed.lines().count(), 3, "{listed}");
    assert!(
        listed.lines().nth(1).unwrap().contains("/r/t/text()"),
        "{listed}"
    );
    let (code, out, _) = run(&[&target, &source], &["--take", "2"]);
    assert_eq!(code, Some(0));
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\u{feff}<r id='1'>\r\n    <t>Grösse</t>\r\n    <u>same</u>\r\n</r>\r\n"
    );

    // -o writes the result, and TARGET stays as it was unless it is the one named.
    let merged = dir.join("merged.xml");
    let (code, out, _) = run(&[&target, &source], &["-o", merged.to_str().unwrap()]);
    assert_eq!((code, out.len()), (Some(0), 0));
    assert!(
        std::fs::read_to_string(&merged)
            .unwrap()
            .contains("<n k=\"v\">")
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), before);

    // Merged, the two are the same document.
    let again = Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
        .arg("diff")
        .arg(&merged)
        .arg(&source)
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(0));

    // It cannot merge what it cannot take, and says why.
    let (code, out, err) = run(&[&target, &source], &["--take", "9"]);
    assert_eq!((code, out.len()), (Some(1), 0));
    assert!(
        err.contains("there is no difference 9: 3 are listed"),
        "{err}"
    );
    let other = dir.join("other.xml");
    std::fs::write(&other, "<x/>").unwrap();
    let (code, out, err) = run(&[&target, &other], &[]);
    assert_eq!((code, out.len()), (Some(1), 0));
    assert!(err.contains("The root elements differ"), "{err}");
    let (code, _, err) = run(&[&target, &dir.join("missing.xml")], &[]);
    assert_eq!(code, Some(1));
    assert!(err.contains("missing.xml"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
