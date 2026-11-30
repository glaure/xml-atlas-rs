//! What the program is started with: files to open, or a merge for git's merge tool
//! (`docs/spec/diff.md`, DIFF-34, DIFF-39).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::merge_view::Files;

/// How `--merge` is used, in English as the logs are (LANG-3).
const USAGE: &str = "usage: xml-atlas --merge BASE MINE THEIRS -o OUTPUT";

/// What the command line asks for.
#[derive(Debug)]
pub enum Start {
    /// Each in its own tab (OPEN-1, OPEN-5).
    Open(Vec<PathBuf>),
    Merge(MergeTool),
}

/// A merge asked for by another program, which waits for the window to close.
#[derive(Debug)]
pub struct MergeTool {
    /// No base where git had none to give.
    pub files: Files,
    /// Where Save result writes.
    pub output: PathBuf,
    /// Set once a result has been saved there, which the exit code says (DIFF-39).
    pub saved: Saved,
}

/// Whether the merge tool's result was saved; shared with whoever ends the program.
#[derive(Clone, Debug, Default)]
pub struct Saved(Arc<AtomicBool>);

impl Saved {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Reads the arguments after the program's name. Only a first argument `--merge` asks for a
/// merge; everything else is a file to open.
pub fn parse(args: Vec<OsString>) -> Result<Start, String> {
    if args.first().is_none_or(|a| a != "--merge") {
        return Ok(Start::Open(args.into_iter().map(PathBuf::from).collect()));
    }
    let Ok([_, base, mine, theirs, flag, output]) = <[OsString; 6]>::try_from(args) else {
        return Err(USAGE.into());
    };
    if flag != "-o" {
        return Err(USAGE.into());
    }
    // The paths git gives are relative to where it started the program; kept whole, they
    // still say where they are in the recent files.
    let [base, mine, theirs, output] = [base, mine, theirs, output].map(|path| {
        let path = PathBuf::from(path);
        std::path::absolute(&path).unwrap_or(path)
    });
    if [&base, &theirs]
        .iter()
        .any(|input| crate::app::same_file(input, &output))
    {
        return Err("the output cannot be the base or theirs".into());
    }
    // Where both branches added a file, git has no base and gives an empty one: that is a
    // merge of two files (DIFF-41).
    let base = Some(base).filter(|b| !is_empty_file(b));
    Ok(Start::Merge(MergeTool {
        files: [base, Some(mine), Some(theirs)],
        output,
        saved: Saved::default(),
    }))
}

fn is_empty_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn files_are_opened_as_before() {
        for list in [&[][..], &["a.xml", "--merge"], &["größe b.xml", "-o"]] {
            let Ok(Start::Open(paths)) = parse(args(list)) else {
                panic!("{list:?}");
            };
            assert_eq!(paths, list.iter().map(PathBuf::from).collect::<Vec<_>>());
        }
    }

    /// DIFF-34: the paths are made whole; an empty base, git's way of saying that there is
    /// none, gives a merge of two files; one that is missing stays, to be refused.
    #[test]
    fn a_merge_is_read() {
        let dir = std::env::temp_dir().join(format!("xml-atlas-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let empty = dir.join("leer.xml");
        let full = dir.join("Grundlage.xml");
        std::fs::write(&empty, "").unwrap();
        std::fs::write(&full, "<r/>").unwrap();
        let merge = |base: &Path| {
            let mut list = args(&["--merge"]);
            list.push(base.into());
            list.extend(args(&["./meine datei.xml", "andere.xml", "-o", "aus.xml"]));
            match parse(list) {
                Ok(Start::Merge(tool)) => tool,
                other => panic!("{other:?}"),
            }
        };
        let here = std::env::current_dir().unwrap();
        let tool = merge(&full);
        assert_eq!(
            tool.files,
            [
                Some(full.clone()),
                Some(here.join("meine datei.xml")),
                Some(here.join("andere.xml")),
            ]
        );
        assert_eq!(tool.output, here.join("aus.xml"));
        assert!(!tool.saved.get());
        assert_eq!(merge(&empty).files[0], None);
        let missing = dir.join("fehlt.xml");
        assert_eq!(merge(&missing).files[0], Some(missing.clone()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_wrong_merge_is_refused() {
        for list in [
            &["--merge"][..],
            &["--merge", "b", "m", "t"],
            &["--merge", "b", "m", "t", "out"],
            &["--merge", "b", "m", "t", "--out", "out"],
            &["--merge", "b", "m", "t", "-o", "out", "more"],
        ] {
            assert_eq!(parse(args(list)).unwrap_err(), USAGE, "{list:?}");
        }
        for output in ["b", "t", "./t"] {
            let said = parse(args(&["--merge", "b", "m", "t", "-o", output])).unwrap_err();
            assert!(said.contains("base or theirs"), "{said}");
        }
        assert!(parse(args(&["--merge", "b", "m", "t", "-o", "m"])).is_ok());
    }
}
