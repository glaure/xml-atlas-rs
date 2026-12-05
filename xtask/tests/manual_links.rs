//! The developer manual's links and paths lead somewhere (`docs/spec/developer_manual.md`,
//! DEV-20): every relative Markdown link in `docs/development/` goes to a file that exists,
//! and to a heading that exists when it names one; every repository path the manual names
//! in backticks exists.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Paths in backticks that start with one of these are checked. `fixtures/` is not: its
/// files are generated (`cargo xtask gen-fixture`) and not in git.
const CHECKED_PREFIXES: [&str; 6] = [
    "crates/",
    "apps/",
    "xtask/",
    "packaging/",
    "docs/",
    ".github/",
];

#[test]
fn every_link_and_path_in_the_manual_exists() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let manual = root.join("docs/development");
    let mut problems = Vec::new();
    let mut files: Vec<PathBuf> = fs::read_dir(&manual)
        .expect("docs/development exists")
        .map(|e| e.expect("readable entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no chapters in docs/development");

    for file in &files {
        let text = fs::read_to_string(file).expect("chapter is UTF-8");
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let text = without_code_blocks(&text);
        for target in links(&text) {
            if let Err(why) = check_link(file, &target) {
                problems.push(format!("{name}: link ({target}): {why}"));
            }
        }
        for path in code_paths(&text) {
            if !root.join(&path).exists() {
                problems.push(format!("{name}: `{path}` does not exist"));
            }
        }
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// The text with fenced code blocks blanked out: examples there are not links.
fn without_code_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// The targets of `[text](target)` links that are neither web links nor mail links.
fn links(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = &rest[..end];
        if !target.contains("://") && !target.starts_with("mailto:") && !target.is_empty() {
            found.push(target.to_string());
        }
        rest = &rest[end..];
    }
    found
}

/// Checks that a relative link's file exists, and its heading when it names one in a
/// Markdown file.
fn check_link(from: &Path, target: &str) -> Result<(), String> {
    let (path, anchor) = match target.split_once('#') {
        Some((p, a)) => (p, Some(a)),
        None => (target, None),
    };
    let file = if path.is_empty() {
        from.to_path_buf()
    } else {
        from.parent().unwrap().join(path)
    };
    if !file.exists() {
        return Err("no such file".into());
    }
    if let Some(anchor) = anchor
        && file.extension().is_some_and(|x| x == "md")
    {
        let text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        if !anchors(&text).contains(anchor) {
            return Err(format!("no heading #{anchor}"));
        }
    }
    Ok(())
}

/// The anchors GitHub gives the headings of a Markdown text: lower case, spaces as `-`,
/// punctuation other than `-` and `_` left out.
fn anchors(text: &str) -> HashSet<String> {
    without_code_blocks(text)
        .lines()
        .filter(|l| l.starts_with('#'))
        .map(|l| {
            l.trim_start_matches('#')
                .trim()
                .to_lowercase()
                .chars()
                .filter_map(|c| match c {
                    ' ' => Some('-'),
                    c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

/// Repository paths named in backticks. Patterns and placeholders (`*`, `<code>`, `…`) are
/// left out; they name no one file.
fn code_paths(text: &str) -> Vec<String> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .filter(|s| CHECKED_PREFIXES.iter().any(|p| s.starts_with(p)))
        .filter(|s| !s.contains([' ', '*', '<', '…', '{']))
        .map(|s| s.trim_end_matches([',', '.', ':']).to_string())
        .collect()
}

#[test]
fn anchors_are_made_as_github_makes_them() {
    let a = anchors("# Testing\n## A new or changed text in the window\n### Ignored tests\n");
    assert!(a.contains("testing"));
    assert!(a.contains("a-new-or-changed-text-in-the-window"));
    assert!(a.contains("ignored-tests"));
}

#[test]
fn code_paths_skip_patterns_and_commands() {
    let found = code_paths("`crates/engine` and `apps/x/*.rs` and `cargo xtask` `docs/a.md`.");
    assert_eq!(found, ["crates/engine", "docs/a.md"]);
}

#[test]
fn a_missing_file_or_heading_is_found() {
    let readme = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/development/README.md");
    assert!(check_link(&readme, "testing.md#ignored-tests").is_ok());
    assert!(check_link(&readme, "testing.md#no-such-heading").is_err());
    assert!(check_link(&readme, "no-such-chapter.md").is_err());
}
