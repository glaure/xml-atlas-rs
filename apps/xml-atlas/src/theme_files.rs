//! The theme files (WIN-10): `.toml` files in `themes/` next to the settings file, each a
//! style (WIN-9). The folder is read at start and again when the window gets the focus back,
//! never per frame; a file is read again only when its time or length changed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::theme::{FileProblem, Theme};

/// The most copies *Save a copy of this theme* numbers before it gives up.
const MAX_COPIES: usize = 999;

/// One theme file, as last read.
pub struct ThemeFile {
    /// Its file name, with `.toml`.
    pub name: String,
    pub light: Arc<Theme>,
    pub dark: Arc<Theme>,
    /// The lines left out (WIN-10).
    pub problems: Vec<FileProblem>,
    /// Counts reads: a new number each time this file is read anew.
    pub version: u64,
    stamp: Stamp,
}

/// The theme files in a folder, in alphabetical order.
pub struct ThemeFiles {
    dir: Option<PathBuf>,
    files: Vec<ThemeFile>,
    /// A new number whenever a file came, went or changed.
    generation: u64,
}

/// What tells that a file changed: when it was written, and its length.
type Stamp = (Option<SystemTime>, u64);

/// `themes/` next to the settings file; `None` when there is no settings file (WIN-3).
pub fn folder() -> Option<PathBuf> {
    Some(crate::settings::path()?.parent()?.join("themes"))
}

impl ThemeFiles {
    /// The theme files in `dir`, read now.
    pub fn new(dir: Option<PathBuf>) -> Self {
        let mut files = Self {
            dir,
            files: Vec::new(),
            generation: 0,
        };
        files.refresh();
        files
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn files(&self) -> &[ThemeFile] {
        &self.files
    }

    pub fn get(&self, name: &str) -> Option<&ThemeFile> {
        self.files.iter().find(|f| f.name == name)
    }

    /// A new number whenever a file came, went or changed.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Reads the folder again: a new file is read, a changed one read anew, a gone one
    /// dropped. Whether anything changed.
    pub fn refresh(&mut self) -> bool {
        let Some(dir) = &self.dir else {
            return false;
        };
        let mut found: Vec<(String, PathBuf, Stamp)> = match std::fs::read_dir(dir) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    let meta = e.metadata().ok().filter(|m| m.is_file())?;
                    name.ends_with(".toml")
                        .then(|| (name, e.path(), (meta.modified().ok(), meta.len())))
                })
                .collect(),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    log::warn!("cannot read the themes folder {}: {e}", dir.display());
                }
                Vec::new()
            }
        };
        found.sort_by_key(|(name, ..)| name.to_lowercase());
        let mut old = std::mem::take(&mut self.files);
        let mut changed = false;
        for (name, path, stamp) in found {
            if let Some(i) = old.iter().position(|f| f.name == name && f.stamp == stamp) {
                self.files.push(old.swap_remove(i));
                continue;
            }
            changed = true;
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let (light, dark, problems) =
                        Theme::from_file(&String::from_utf8_lossy(&bytes));
                    for p in &problems {
                        log::warn!(
                            "theme {name}, line {} in [{}]: {:?} left out: {}",
                            p.line,
                            p.part,
                            p.text,
                            p.why
                        );
                    }
                    self.generation += 1;
                    self.files.push(ThemeFile {
                        name,
                        light: Arc::new(light),
                        dark: Arc::new(dark),
                        problems,
                        version: self.generation,
                        stamp,
                    });
                }
                Err(e) => log::warn!("cannot read the theme {}: {e}", path.display()),
            }
        }
        changed |= !old.is_empty();
        if changed {
            self.generation += 1;
        }
        changed
    }

    /// Writes `light` and `dark` as `<label> copy.toml` in the folder, made first if there is
    /// none, numbered when that exists (WIN-10), and reads the folder again. The file's name.
    pub fn save_copy(
        &mut self,
        label: &str,
        light: &Theme,
        dark: &Theme,
    ) -> std::io::Result<String> {
        let dir = self
            .dir
            .clone()
            .ok_or_else(|| std::io::Error::other("no settings folder"))?;
        std::fs::create_dir_all(&dir)?;
        let name = (1..=MAX_COPIES)
            .map(|n| match n {
                1 => format!("{label} copy.toml"),
                n => format!("{label} copy {n}.toml"),
            })
            .find(|name| !dir.join(name).exists())
            .ok_or_else(|| std::io::Error::other("too many copies"))?;
        xml_atlas_engine::save_atomic(&dir.join(&name), Theme::to_file(light, dark).as_bytes())?;
        self.refresh();
        Ok(name)
    }
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::*;

    fn folder(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("xml-atlas-themes-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// WIN-10: a saved copy reads back as the same two themes, under a non-ASCII name; a
    /// second copy is numbered; a changed file is read anew and a gone one dropped.
    #[test]
    fn a_saved_copy_reads_back_and_follows_the_folder() {
        let dir = folder("copy");
        let mut files = ThemeFiles::new(Some(dir.clone()));
        assert!(files.files().is_empty(), "no folder yet");
        let (light, dark) = (Theme::light_classic(), Theme::dark());
        let name = files.save_copy("Größe", &light, &dark).unwrap();
        assert_eq!(name, "Größe copy.toml");
        let file = files.get(&name).unwrap();
        for (read, written) in [(&file.light, &light), (&file.dark, &dark)] {
            for colour in crate::theme::COLOUR_NAMES {
                assert_eq!(
                    read.colour(colour),
                    written.written_colour(colour),
                    "{colour}"
                );
            }
        }
        assert_eq!(file.light.shape, light.shape);
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        let second = files.save_copy("Größe", &light, &dark).unwrap();
        assert_eq!(second, "Größe copy 2.toml");
        assert_eq!(files.files().len(), 2);

        let generation = files.generation();
        assert!(!files.refresh(), "nothing changed");
        assert_eq!(files.generation(), generation);
        // Another time and length: CRLF and a byte order mark, as an editor may write it.
        let path = dir.join(&name);
        let text = std::fs::read_to_string(&path).unwrap();
        let text = format!("\u{feff}{}", text.replace("\n", "\r\n"));
        let text = text.replacen("tag = \"#0000b0\"", "tag = \"#123456\"", 1);
        std::fs::write(&path, text).unwrap();
        assert!(files.refresh());
        let file = files.get(&name).unwrap();
        assert_eq!(file.light.syntax.tag, Color32::from_rgb(0x12, 0x34, 0x56));
        assert!(file.problems.is_empty(), "{:?}", file.problems);
        std::fs::remove_file(dir.join(&second)).unwrap();
        assert!(files.refresh());
        assert!(files.get(&second).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// WIN-10, D29: what reading the themes folder adds to the start, with no folder and
    /// with 20 files. `cargo test --release -p xml-atlas theme_files_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "measures"]
    #[allow(clippy::print_stdout)]
    fn theme_files_cost() {
        let dir = folder("cost");
        let time = |dir: &Path| {
            let mut times: Vec<_> = (0..50)
                .map(|_| {
                    let t = std::time::Instant::now();
                    let files = ThemeFiles::new(Some(dir.to_path_buf()));
                    std::hint::black_box(files.files().len());
                    t.elapsed()
                })
                .collect();
            times.sort();
            times[times.len() / 2]
        };
        println!("no folder: median {:?}", time(&dir));
        let mut files = ThemeFiles::new(Some(dir.clone()));
        for _ in 0..20 {
            files
                .save_copy("Größe", &Theme::light(), &Theme::dark())
                .unwrap();
        }
        println!("20 files: median {:?}", time(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
