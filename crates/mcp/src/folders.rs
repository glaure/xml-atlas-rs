//! The folders an agent may read and write (`docs/decisions.md`, D54).
//!
//! `xml-atlas-cli mcp` is started with `--root DIR` (read and write) and `--read-root DIR`
//! (read only). The tools open, save and read schemas only inside them; a tab the user
//! opened in the window may still be saved in place. A path is resolved before it is
//! checked: links, `..` and, on Windows, the `\\?\` form and the drive letter's case, so
//! none of them leads out. A folder is compared component by component, so `data2` is not
//! inside `data`.
//!
//! This stops an agent being talked into a file. It is no sandbox: a file swapped for a
//! link between the check and the open is not caught.

use std::io;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use crate::ToolError;

/// The folders, resolved, and the folder relative paths start from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    /// Where the agent may read: every folder given, both kinds.
    read: Vec<PathBuf>,
    /// Where it may write: the `--root` folders.
    write: Vec<PathBuf>,
    /// The CLI's working folder, for a relative path. In the window, too: it has its own.
    base: PathBuf,
}

impl Folders {
    /// The folders of `--root` (`write`) and `--read-root` (`read`), relative ones taken from
    /// `base`. Refuses none at all, and a folder that is not one.
    pub fn new(write: &[PathBuf], read: &[PathBuf], base: &Path) -> Result<Self, String> {
        if write.is_empty() && read.is_empty() {
            return Err(
                "xml-atlas-cli mcp needs the folders an agent may use: add `--root DIR` \
                 to read and write there, or `--read-root DIR` to read only"
                    .into(),
            );
        }
        let base = resolve_folder(base)?;
        let resolve_all = |dirs: &[PathBuf]| -> Result<Vec<PathBuf>, String> {
            dirs.iter().map(|d| resolve_folder(&base.join(d))).collect()
        };
        let write = resolve_all(write)?;
        let mut all = write.clone();
        all.extend(resolve_all(read)?);
        Ok(Self {
            read: all,
            write,
            base,
        })
    }

    /// `path`, made absolute from the base folder, when the agent may read it. The path is
    /// given back as written, not resolved, so that a tab and a saved file keep the name the
    /// agent used.
    pub fn may_read(&self, path: &Path) -> Result<PathBuf, ToolError> {
        self.check(path, &self.read, "read")
    }

    /// The same for writing: `save_as`, and `save` of a document the agent opened.
    pub fn may_write(&self, path: &Path) -> Result<PathBuf, ToolError> {
        self.check(path, &self.write, "write")
    }

    /// Whether the agent may read `path`, resolved as [`Folders::may_read`] does; for a
    /// schema a document names.
    pub fn readable(&self, path: &Path) -> bool {
        self.may_read(path).is_ok()
    }

    /// The folders, for the server's instructions to the agent.
    pub fn describe(&self) -> String {
        let list = |dirs: &[&PathBuf]| {
            dirs.iter()
                .map(|d| format!("`{}`", shown(d).display()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let read_only: Vec<&PathBuf> = self
            .read
            .iter()
            .filter(|d| !self.write.contains(d))
            .collect();
        let write: Vec<&PathBuf> = self.write.iter().collect();
        let mut out = String::from("Files can be opened only inside the folders given to it");
        if !write.is_empty() {
            out += &format!("; read and write: {}", list(&write));
        }
        if !read_only.is_empty() {
            out += &format!("; read only: {}", list(&read_only));
        }
        out += ". A relative path starts from ";
        out += &format!("`{}`.", shown(&self.base).display());
        out
    }

    /// As sent to the window with each call.
    pub fn to_json(&self) -> Value {
        json!({"read": self.read, "write": self.write, "base": self.base})
    }

    /// As the CLI sent them; `None` when they are missing or not as it writes them.
    pub fn from_json(v: &Value) -> Option<Self> {
        let paths = |key: &str| -> Option<Vec<PathBuf>> {
            v.get(key)?
                .as_array()?
                .iter()
                .map(|p| p.as_str().map(PathBuf::from))
                .collect()
        };
        let read = paths("read")?;
        if read.is_empty() {
            return None;
        }
        Some(Self {
            read,
            write: paths("write")?,
            base: PathBuf::from(v.get("base")?.as_str()?),
        })
    }

    fn check(&self, path: &Path, folders: &[PathBuf], what: &str) -> Result<PathBuf, ToolError> {
        let path = self.base.join(path);
        let refused = |why: String| ToolError::Refused(why);
        let resolved = resolve(&path).map_err(|e| {
            refused(format!(
                "cannot use {}: {e}. {}",
                path.display(),
                self.describe()
            ))
        })?;
        if folders.iter().any(|f| resolved.starts_with(f)) {
            Ok(path)
        } else {
            Err(refused(format!(
                "{} is outside the folders the agent may {what}. {}",
                path.display(),
                self.describe()
            )))
        }
    }
}

/// A folder given on the command line, resolved; an error that names it when it is none.
fn resolve_folder(dir: &Path) -> Result<PathBuf, String> {
    match std::fs::canonicalize(dir) {
        Ok(p) if p.is_dir() => Ok(p),
        Ok(_) => Err(format!("{} is not a folder", dir.display())),
        Err(e) => Err(format!("folder {}: {e}", dir.display())),
    }
}

/// `path` with links and `..` resolved. A file that does not exist yet is resolved by its
/// folder, which must; its name must be a plain one, not `..`.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    match std::fs::canonicalize(path) {
        Ok(p) => Ok(p),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let not_found = || io::Error::new(io::ErrorKind::NotFound, "its folder does not exist");
            let name = match path.components().next_back() {
                Some(Component::Normal(name)) => name,
                _ => return Err(not_found()),
            };
            let folder = path.parent().ok_or_else(not_found)?;
            Ok(std::fs::canonicalize(folder)?.join(name))
        }
        Err(e) => Err(e),
    }
}

/// A resolved path as people write it: on Windows without the `\\?\` that resolving adds.
fn shown(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}
