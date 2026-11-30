//! A file's history in git, read only (`docs/spec/diff.md`, DIFF-12, DIFF-13).
//!
//! The engine runs the `git` program found on the path: `rev-parse` to find the file in its
//! repository, `log --follow` for its commits and `cat-file blob` for its bytes at one of
//! them, as stored. Nothing here writes: no command that changes the repository, the index or
//! the working tree is run, and `GIT_OPTIONAL_LOCKS=0` keeps even a read from refreshing the
//! index.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The most commits [`GitFile::history`] gives unless asked for more.
pub const DEFAULT_HISTORY: usize = 500;

/// Why git could not answer.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("Git is not installed, or not on the path")]
    NotInstalled,
    #[error("The file is not in a git repository")]
    NotRepository,
    /// A revision that could be taken for an option, or that holds a line break.
    #[error("Not a revision: {0}")]
    BadRevision(String),
    /// git's own message, for anything else.
    #[error("git: {0}")]
    Failed(String),
}

/// One commit that touched the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    /// The full hash.
    pub id: String,
    /// The abbreviated hash.
    pub short: String,
    pub author: String,
    /// The author's date, as ISO 8601.
    pub date: String,
    /// The first line of the message.
    pub subject: String,
    /// The file's path in the repository at this commit: it differs from the current one
    /// before a rename.
    pub path: String,
}

/// A file inside a git working tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitFile {
    /// The folder git is run in: the file's own.
    dir: PathBuf,
    /// The file's name in that folder.
    name: String,
    /// The file's path from the top of the repository, with `/`.
    path: String,
}

/// Finds `file` in its repository (DIFF-12). Fails when `git` is not there, or the file is not
/// inside a working tree.
pub fn locate(file: &Path) -> Result<GitFile, GitError> {
    let dir = match file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .ok_or(GitError::NotRepository)?;
    let prefix = run(&dir, &["rev-parse", "--show-prefix"]).map_err(|e| match e {
        // Git says "not a git repository" in its own words, in the user's language.
        GitError::Failed(_) => GitError::NotRepository,
        other => other,
    })?;
    let prefix = String::from_utf8_lossy(&prefix).trim().replace('\\', "/");
    Ok(GitFile {
        dir,
        path: format!("{prefix}{name}"),
        name,
    })
}

impl GitFile {
    /// The file's path from the top of the repository.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The commits that touched the file, newest first, following renames, at most `limit`.
    /// Empty for a file git does not know.
    pub fn history(&self, limit: usize) -> Result<Vec<Revision>, GitError> {
        let max = format!("--max-count={}", limit.max(1));
        let out = run(
            &self.dir,
            &[
                "log",
                "--follow",
                &max,
                "--format=%x1e%H%x1f%h%x1f%an%x1f%aI%x1f%s",
                "--name-only",
                "--",
                &self.name,
            ],
        );
        // A branch without a commit has no history to give. `log` fails there, and what it
        // says is in the user's language, so git is asked whether HEAD names a commit.
        let out = match out {
            Err(GitError::Failed(_)) if !self.has_commit() => return Ok(Vec::new()),
            other => other?,
        };
        Ok(parse_history(&String::from_utf8_lossy(&out)))
    }

    /// Whether HEAD names a commit; the answer is git's exit status, in any language.
    fn has_commit(&self) -> bool {
        run(&self.dir, &["rev-parse", "--quiet", "--verify", "HEAD"]).is_ok()
    }

    /// The file's bytes at `revision`, as git stores them: no line ending or other filter is
    /// applied. `revision` is a commit, branch, tag or anything git names a commit by.
    /// `path` is the file's path at that revision ([`Revision::path`]); `None` is the current
    /// one.
    pub fn at(&self, revision: &str, path: Option<&str>) -> Result<Vec<u8>, GitError> {
        check_revision(revision)?;
        let spec = format!("{revision}:{}", path.unwrap_or(&self.path));
        run(&self.dir, &["cat-file", "blob", &spec])
    }

    /// The file as staged in the index.
    pub fn staged(&self) -> Result<Vec<u8>, GitError> {
        run(&self.dir, &["cat-file", "blob", &format!(":{}", self.path)])
    }
}

/// A revision that git could take for an option, or that has a line break, is refused before
/// it reaches git.
fn check_revision(revision: &str) -> Result<(), GitError> {
    if revision.is_empty() || revision.starts_with('-') || revision.contains(['\n', '\r', '\0']) {
        return Err(GitError::BadRevision(revision.to_owned()));
    }
    Ok(())
}

/// What `log` printed with the format of [`GitFile::history`].
fn parse_history(text: &str) -> Vec<Revision> {
    text.split('\u{1e}')
        .filter(|chunk| !chunk.trim().is_empty())
        .filter_map(|chunk| {
            let mut lines = chunk.lines();
            let mut fields = lines.next()?.split('\u{1f}');
            let id = fields.next()?.to_owned();
            let short = fields.next()?.to_owned();
            let author = fields.next()?.to_owned();
            let date = fields.next()?.to_owned();
            let subject = fields.collect::<Vec<_>>().join("\u{1f}");
            // The file's name at that commit follows the header; a merge has none.
            let path = lines.find(|l| !l.trim().is_empty())?.to_owned();
            Some(Revision {
                id,
                short,
                author,
                date,
                subject,
                path,
            })
        })
        .collect()
}

/// Runs `git` in `dir`; its standard output, or why it failed.
fn run(dir: &Path, args: &[&str]) -> Result<Vec<u8>, GitError> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        // No console window flashing up from the window program.
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let out = command.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            GitError::NotInstalled
        } else {
            GitError::Failed(e.to_string())
        }
    })?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let message = String::from_utf8_lossy(&out.stderr);
        let message = message.trim();
        Err(GitError::Failed(
            message.lines().next().unwrap_or("failed").to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository in a folder of its own, made by running git; `None` where git is not
    /// installed, so that a test then does nothing.
    struct Repo(PathBuf);

    impl Repo {
        fn new(name: &str) -> Option<Self> {
            let dir =
                std::env::temp_dir().join(format!("xml-atlas-git-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let repo = Repo(dir);
            if Command::new("git").arg("--version").output().is_err() {
                return None;
            }
            repo.git(&["init", "-q"]);
            Some(repo)
        }

        fn git(&self, args: &[&str]) -> String {
            let out = Command::new("git")
                .arg("-C")
                .arg(&self.0)
                .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
                .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).into_owned()
        }

        fn commit(&self, file: &str, bytes: &[u8], message: &str) {
            let path = self.0.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
            self.git(&["add", "--", file]);
            self.git(&["commit", "-q", "-m", message]);
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// DIFF-12: the history follows a rename, newest first, and each revision's bytes come
    /// back as stored: a byte order mark, CRLF and non-ASCII text included.
    #[test]
    fn history_and_bytes_follow_a_rename() {
        let Some(repo) = Repo::new("history") else {
            return;
        };
        let v1 = "\u{feff}<r>\r\n  <t>Größe</t>\r\n</r>\r\n".as_bytes();
        let v2 = "\u{feff}<r>\r\n  <t>Grösse</t>\r\n</r>\r\n".as_bytes();
        repo.commit("data/old.xml", v1, "first, with ü");
        repo.git(&["mv", "data/old.xml", "data/new.xml"]);
        repo.git(&["commit", "-q", "-m", "rename"]);
        repo.commit("data/new.xml", v2, "second");
        let file = locate(&repo.0.join("data/new.xml")).unwrap();
        assert_eq!(file.path(), "data/new.xml");
        let history = file.history(DEFAULT_HISTORY).unwrap();
        let subjects: Vec<_> = history.iter().map(|r| r.subject.as_str()).collect();
        assert_eq!(subjects, ["second", "rename", "first, with ü"]);
        assert_eq!(history[0].path, "data/new.xml");
        assert_eq!(history[2].path, "data/old.xml");
        assert_eq!(history[0].author, "Test");
        assert!(history[0].date.starts_with("20"), "{}", history[0].date);
        assert_eq!(history[0].id.len(), 40);
        // Bytes as stored, by the path at that commit; HEAD and the index too.
        assert_eq!(file.at(&history[0].id, Some(&history[0].path)).unwrap(), v2);
        assert_eq!(file.at(&history[2].id, Some(&history[2].path)).unwrap(), v1);
        assert_eq!(file.at("HEAD", None).unwrap(), v2);
        assert_eq!(file.staged().unwrap(), v2);
        // The limit.
        assert_eq!(file.history(1).unwrap().len(), 1);
    }

    /// DIFF-12: reading leaves the repository as it was.
    #[test]
    fn reading_changes_nothing() {
        let Some(repo) = Repo::new("readonly") else {
            return;
        };
        repo.commit("a.xml", b"<a/>", "one");
        std::fs::write(repo.0.join("a.xml"), b"<a><b/></a>").unwrap();
        let before = repo.git(&["status", "--porcelain"]);
        let index = std::fs::read(repo.0.join(".git/index")).unwrap();
        let file = locate(&repo.0.join("a.xml")).unwrap();
        file.history(10).unwrap();
        file.at("HEAD", None).unwrap();
        file.staged().unwrap();
        assert_eq!(repo.git(&["status", "--porcelain"]), before);
        assert_eq!(std::fs::read(repo.0.join(".git/index")).unwrap(), index);
        assert_eq!(std::fs::read(repo.0.join("a.xml")).unwrap(), b"<a><b/></a>");
    }

    /// The ways it fails, said as values.
    #[test]
    fn failures_are_told_apart() {
        let Some(repo) = Repo::new("failures") else {
            return;
        };
        // A repository with no commit, and a file git does not know.
        std::fs::write(repo.0.join("new.xml"), b"<a/>").unwrap();
        let file = locate(&repo.0.join("new.xml")).unwrap();
        assert_eq!(file.history(10).unwrap(), []);
        repo.commit("a.xml", b"<a/>", "one");
        assert!(matches!(file.at("HEAD", None), Err(GitError::Failed(_))));
        assert_eq!(file.history(10).unwrap(), []);
        // Not an option, not a line break.
        for bad in ["", "--output=x", "-x", "HEAD\\nfoo"] {
            let bad = bad.replace("\\n", "\n");
            assert!(
                matches!(file.at(&bad, None), Err(GitError::BadRevision(_))),
                "{bad:?}"
            );
        }
        // Outside a repository: the system's temp folder is none.
        let outside =
            std::env::temp_dir().join(format!("xml-atlas-git-outside-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        let result = locate(&outside.join("x.xml"));
        let _ = std::fs::remove_dir_all(&outside);
        // Where the temp folder is itself inside a repository this finds one; elsewhere not.
        assert!(
            matches!(result, Err(GitError::NotRepository) | Ok(_)),
            "{result:?}"
        );
    }

    /// DIFF-12: a new branch with no commit of its own, in a repository that has commits,
    /// has an empty history, and is not an error.
    #[test]
    fn a_branch_without_a_commit_has_no_history() {
        let Some(repo) = Repo::new("orphan") else {
            return;
        };
        repo.commit("Größe.xml", b"<a/>", "one");
        let file = locate(&repo.0.join("Größe.xml")).unwrap();
        assert_eq!(file.history(10).unwrap().len(), 1);
        repo.git(&["checkout", "-q", "--orphan", "neu"]);
        assert_eq!(file.history(10).unwrap(), []);
    }

    #[test]
    fn a_header_without_a_file_is_skipped() {
        let text = "\u{1e}a\u{1f}b\u{1f}An\u{1f}2026-01-01T00:00:00+00:00\u{1f}s1\n\nx.xml\n\
                    \u{1e}c\u{1f}d\u{1f}Bo\u{1f}2026-01-02T00:00:00+00:00\u{1f}merge\n\n";
        let parsed = parse_history(text);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].path, "x.xml");
        assert_eq!(parsed[0].subject, "s1");
    }
}
