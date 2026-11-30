//! `xml-atlas-cli merge3` merges two files changed from one base (D49, DIFF-33), also as
//! git's merge driver (DIFF-34).

use std::path::{Path, PathBuf};
use std::process::Command;

const CLI: &str = env!("CARGO_BIN_EXE_xml-atlas-cli");

const BASE: &str = "<r>\n  <name>Größe</name>\n  <server port=\"1\"/>\n</r>\n";
/// With a byte order mark, CRLF and another indentation.
const MINE: &str = "\u{feff}<r>\r\n    <name>Länge</name>\r\n    <server port=\"1\"/>\r\n</r>\r\n";
const THEIRS: &str = "<r>\n  <name>Größe</name>\n  <server port=\"2\"/>\n  <maß/>\n</r>\n";
const MERGED: &str =
    "\u{feff}<r>\r\n    <name>Länge</name>\r\n    <server port=\"2\"/>\r\n    <maß/>\r\n</r>\r\n";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xml-atlas-cli-merge3-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn files(dir: &Path, contents: [&str; 3]) -> [PathBuf; 3] {
    let paths = ["base.xml", "mine.xml", "theirs.xml"].map(|n| dir.join(n));
    for (path, content) in paths.iter().zip(contents) {
        std::fs::write(path, content).unwrap();
    }
    paths
}

fn run(files: &[PathBuf; 3], extra: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(CLI)
        .arg("merge3")
        .args(files)
        .args(extra)
        .output()
        .unwrap();
    (
        out.status.code(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn a_clean_merge_is_printed_or_written() {
    let dir = folder("clean");
    let paths = files(&dir, [BASE, MINE, THEIRS]);
    let (code, out, err) = run(&paths, &[]);
    assert_eq!((code, out.as_str()), (Some(0), MERGED), "{err}");
    let output = dir.join("merged.xml");
    let (code, out, err) = run(&paths, &["-o", output.to_str().unwrap()]);
    assert_eq!((code, out.as_str()), (Some(0), ""), "{err}");
    assert_eq!(std::fs::read_to_string(&output).unwrap(), MERGED);
    // The three files are as they were.
    for (path, content) in paths.iter().zip([BASE, MINE, THEIRS]) {
        assert_eq!(std::fs::read_to_string(path).unwrap(), content);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn with_conflicts_nothing_is_written() {
    let dir = folder("conflict");
    let theirs = THEIRS.replace("Größe", "Weite");
    let paths = files(&dir, [BASE, MINE, &theirs]);
    let output = dir.join("merged.xml");
    std::fs::write(&output, "as it was").unwrap();
    for extra in [&[][..], &["-o", output.to_str().unwrap()]] {
        let (code, out, err) = run(&paths, extra);
        assert_eq!((code, out.as_str()), (Some(1), ""), "{err}");
        assert!(
            err.contains("conflict: /r/name/text(): changed by both"),
            "{err}"
        );
        assert!(err.contains("1 conflict(s)"), "{err}");
    }
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "as it was");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_cannot_be_merged_exits_with_2() {
    let dir = folder("refused");
    for (contents, why) in [
        (
            [BASE, "<r><a></r>", THEIRS],
            "mine document is not well-formed",
        ),
        // Git gives an empty base when both added the file.
        (["", MINE, THEIRS], "root elements"),
        ([BASE, MINE, "<s/>"], "root elements"),
    ] {
        let paths = files(&dir, contents);
        let (code, out, err) = run(&paths, &[]);
        assert_eq!((code, out.as_str()), (Some(2), ""), "{err}");
        assert!(err.contains(why), "{why}: {err}");
    }
    let mut paths = files(&dir, [BASE, MINE, THEIRS]);
    paths[2] = dir.join("no-such-file.xml");
    assert_eq!(run(&paths, &[]).0, Some(2));
    std::fs::remove_dir_all(dir).unwrap();
}

/// DIFF-34: `git merge` with the driver: a clean merge is committed with the result; with a
/// conflict git stops and the file keeps mine's bytes. Does nothing without git.
#[test]
fn git_merges_with_the_driver() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = folder("git");
    // Git runs the driver with a shell, which takes `/` on every system.
    let driver = format!("\"{}\" merge3 %O %A %B -o %A", CLI.replace('\\', "/"));
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(["-c", &format!("merge.xml-atlas.driver={driver}")])
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let ok = |args: &[&str]| {
        let (done, err) = git(args);
        assert!(done, "git {args:?}: {err}");
    };
    let file = dir.join("Maße.xml");
    let commit = |content: &str, message: &str| {
        std::fs::write(&file, content).unwrap();
        ok(&["add", "-A"]);
        ok(&["commit", "-q", "-m", message]);
    };
    ok(&["init", "-q"]);
    ok(&["checkout", "-q", "-b", "mine"]);
    std::fs::write(dir.join(".gitattributes"), "*.xml merge=xml-atlas\n").unwrap();
    commit(BASE, "base");
    ok(&["checkout", "-q", "-b", "theirs"]);
    commit(THEIRS, "theirs");
    ok(&["checkout", "-q", "-b", "other", "mine"]);
    commit(&THEIRS.replace("Größe", "Weite"), "other");
    ok(&["checkout", "-q", "mine"]);
    commit(MINE, "mine");

    ok(&["merge", "-q", "--no-edit", "theirs"]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), MERGED);

    // Back to mine alone, then the branch that changed the same name.
    ok(&["reset", "-q", "--hard", "HEAD~1"]);
    let (done, err) = git(&["merge", "-q", "--no-edit", "other"]);
    assert!(!done, "{err}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), MINE);
    std::fs::remove_dir_all(dir).unwrap();
}
