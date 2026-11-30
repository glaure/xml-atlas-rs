//! Tools > Compare with revision… (`docs/spec/diff.md`, DIFF-12): a window that lists the
//! document's file in git, newest commit first, and starts the compare view with the one
//! chosen on the left and the document as it is now on the right.
//!
//! The history is read on a thread of its own (git can be slow in a large repository); the
//! window says so until it is there, and says why when git cannot answer.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Context, RichText, ScrollArea, Ui};
use xml_atlas_engine::git::{self, DEFAULT_HISTORY, GitError, GitFile, Revision};

use crate::compare_view::Input;
use crate::lang::Lang;

/// What was chosen: the two sides to compare, each with its name.
pub type Choice = ((String, Input), (String, Input));

/// The window.
pub struct Picker {
    /// The document's file, and its name for the sides' labels.
    path: PathBuf,
    name: String,
    /// The document's text, the right side.
    document: Arc<Vec<u8>>,
    state: State,
}

enum State {
    Reading(Receiver<Result<(GitFile, Vec<Revision>), GitError>>),
    Ready(GitFile, Vec<Revision>),
    Failed(GitError),
}

/// What the window asks for this frame.
pub enum Request {
    None,
    Close,
    Compare(Box<Choice>),
}

impl Picker {
    /// Starts reading the history of `path`, the file of a document whose text is `document`.
    pub fn open(ctx: &Context, path: &Path, name: String, document: Arc<Vec<u8>>) -> Self {
        let (tx, rx) = channel();
        let (file, ctx) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let found = git::locate(&file)
                .and_then(|git| git.history(DEFAULT_HISTORY).map(|history| (git, history)));
            let _ = tx.send(found);
            ctx.request_repaint();
        });
        Self {
            path: path.to_path_buf(),
            name,
            document,
            state: State::Reading(rx),
        }
    }

    /// Draws the window.
    pub fn show(&mut self, ctx: &Context, lang: Lang) -> Request {
        if let State::Reading(rx) = &self.state {
            match rx.try_recv() {
                Ok(Ok((git, history))) => self.state = State::Ready(git, history),
                Ok(Err(e)) => self.state = State::Failed(e),
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(TryRecvError::Disconnected) => {
                    self.state = State::Failed(GitError::Failed("stopped".into()));
                }
            }
        }
        let mut request = Request::None;
        let mut open = true;
        egui::Window::new(lang.revision_title())
            .open(&mut open)
            .default_size([560.0, 380.0])
            .show(ctx, |ui| request = self.contents(ui, lang));
        if !open && matches!(request, Request::None) {
            request = Request::Close;
        }
        request
    }

    fn contents(&self, ui: &mut Ui, lang: Lang) -> Request {
        match &self.state {
            State::Reading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(lang.revision_loading(&self.name));
                });
                Request::None
            }
            State::Failed(e) => {
                ui.label(crate::engine_words::git_error(lang, e));
                Request::None
            }
            State::Ready(git, history) => self.list(ui, lang, git, history),
        }
    }

    /// The index, the file on disk, then the commits; a click chooses one.
    fn list(&self, ui: &mut Ui, lang: Lang, git: &GitFile, history: &[Revision]) -> Request {
        let document = (self.name.clone(), Input::Bytes(Arc::clone(&self.document)));
        let mut chosen = None;
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        // Two rows that are not commits, then the commits.
        let rows = 2 + history.len();
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_h, rows, |ui, range| {
                for i in range {
                    let (label, side) = match i {
                        0 => (
                            lang.revision_index().to_owned(),
                            (
                                lang.revision_label_index(&self.name),
                                Input::Staged(git.clone()),
                            ),
                        ),
                        1 => (
                            lang.revision_disk().to_owned(),
                            (
                                lang.revision_label_disk(&self.name),
                                Input::File(self.path.clone()),
                            ),
                        ),
                        n => {
                            let r = &history[n - 2];
                            (
                                format!(
                                    "{}  {}  {}  {}",
                                    r.short,
                                    r.date.get(..10).unwrap_or(&r.date),
                                    r.author,
                                    r.subject
                                ),
                                (
                                    format!("{} @ {}", self.name, r.short),
                                    Input::Revision {
                                        file: git.clone(),
                                        id: r.id.clone(),
                                        path: r.path.clone(),
                                    },
                                ),
                            )
                        }
                    };
                    if zebra_row(ui, i, row_h, &label) {
                        chosen = Some(side);
                    }
                }
            });
        if history.is_empty() {
            ui.label(RichText::new(lang.revision_none()).weak());
        }
        match chosen {
            Some(side) => Request::Compare(Box::new((side, document))),
            None => Request::None,
        }
    }
}

/// One row of the list: every second row on a tinted ground (a zebra view), the one under
/// the pointer a little more. Returns whether it was clicked. The text is cut at the row's
/// edge rather than wrapped, so rows keep one height for the list to be virtualized.
fn zebra_row(ui: &mut Ui, index: usize, height: f32, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    let visuals = ui.visuals();
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 0.0, visuals.widgets.hovered.weak_bg_fill);
    } else if index % 2 == 1 {
        ui.painter().rect_filled(rect, 0.0, visuals.faint_bg_color);
    }
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().text_color();
    ui.painter().with_clip_rect(rect).text(
        egui::pos2(rect.left() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// `git`, started without a console window of its own: this program is built for the
    /// Windows GUI subsystem, tests included, so every console program it starts would
    /// otherwise open a terminal.
    #[cfg(windows)]
    fn git_command() -> Command {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("git");
        command.creation_flags(0x0800_0000);
        command
    }

    #[cfg(not(windows))]
    fn git_command() -> Command {
        Command::new("git")
    }

    /// A repository in a folder of its own with one file in two versions; `None` where git is
    /// not installed.
    fn repo(name: &str) -> Option<(PathBuf, PathBuf)> {
        git_command().arg("--version").output().ok()?;
        let dir =
            std::env::temp_dir().join(format!("xml-atlas-picker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let out = git_command()
                .arg("-C")
                .arg(&dir)
                .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
                .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}");
        };
        git(&["init", "-q"]);
        let file = dir.join("doc.xml");
        std::fs::write(&file, "\u{feff}<r>\r\n<t>Größe</t>\r\n</r>\r\n").unwrap();
        git(&["add", "doc.xml"]);
        git(&["commit", "-q", "-m", "erste Fassung"]);
        std::fs::write(&file, "<r><t>Grösse</t></r>").unwrap();
        git(&["commit", "-q", "-a", "-m", "zweite Fassung"]);
        Some((dir, file))
    }

    fn frame(ctx: &Context, picker: &mut Picker) -> Vec<String> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            picker.show(ui.ctx(), Lang::En);
        });
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    /// Draws frames until the history is read.
    fn settled(ctx: &Context, picker: &mut Picker) -> Vec<String> {
        for _ in 0..500 {
            frame(ctx, picker);
            if !matches!(picker.state, State::Reading(_)) {
                return frame(ctx, picker);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the history was not read");
    }

    /// DIFF-12: the window lists the index, the file on disk and the commits, newest first.
    #[test]
    fn the_window_lists_the_revisions() {
        let Some((dir, file)) = repo("list") else {
            return;
        };
        let ctx = Context::default();
        let mut picker = Picker::open(&ctx, &file, "doc.xml".into(), Arc::new(b"<r/>".to_vec()));
        let texts = settled(&ctx, &mut picker);
        let has = |part: &str| texts.iter().any(|t| t.contains(part));
        assert!(has("Index (staged)") && has("File on disk"), "{texts:?}");
        assert!(has("zweite Fassung") && has("erste Fassung"), "{texts:?}");
        let at = |part: &str| texts.iter().position(|t| t.contains(part)).unwrap();
        assert!(at("zweite") < at("erste"), "newest first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// DIFF-12: a file outside a repository is told so in the window, in git's absence too.
    #[test]
    fn a_file_outside_a_repository_says_so() {
        let ctx = Context::default();
        let dir = std::env::temp_dir().join(format!("xml-atlas-picker-out-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut picker = Picker::open(&ctx, &dir.join("x.xml"), "x.xml".into(), Arc::default());
        let texts = settled(&ctx, &mut picker);
        let _ = std::fs::remove_dir_all(&dir);
        // Where the temp folder is itself in a repository this finds one.
        let said = texts
            .iter()
            .any(|t| t.contains("not in a git repository") || t.contains("Git is not installed"));
        assert!(
            said || matches!(picker.state, State::Ready(..)),
            "{texts:?}"
        );
    }

    /// DIFF-12: an old revision on the left and the document as it is on the right, through
    /// the compare view; the stored bytes keep their byte order mark and CRLF.
    #[test]
    fn a_revision_is_compared_with_the_document() {
        let Some((dir, file)) = repo("compare") else {
            return;
        };
        let git = xml_atlas_engine::git::locate(&file).unwrap();
        let history = git.history(10).unwrap();
        let first = history.last().unwrap();
        let ctx = Context::default();
        let mut state = crate::compare_view::start(
            &ctx,
            (
                "doc.xml @ first".into(),
                Input::Revision {
                    file: git,
                    id: first.id.clone(),
                    path: first.path.clone(),
                },
            ),
            (
                "doc.xml".into(),
                Input::Bytes(Arc::new(std::fs::read(&file).unwrap())),
            ),
        );
        for _ in 0..500 {
            state.poll(&ctx);
            if !matches!(state, crate::compare_view::State::Running(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let crate::compare_view::State::Shown(c) = &state else {
            panic!("not done");
        };
        let lines: Vec<_> = c
            .result
            .differences
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(lines, ["~ /r/t/text(): \"Größe\" -> \"Grösse\""]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every second row of the list is on a tinted ground, and a click on a row still
    /// chooses it.
    #[test]
    fn the_rows_are_a_zebra_and_a_click_chooses() {
        let Some((dir, file)) = repo("zebra") else {
            return;
        };
        let ctx = Context::default();
        // A window fades in over a moment, which tints its colours: not while counting them.
        ctx.all_styles_mut(|style| style.animation_time = 0.0);
        let mut picker = Picker::open(&ctx, &file, "doc.xml".into(), Arc::new(b"<r/>".to_vec()));
        settled(&ctx, &mut picker);
        let faint = ctx.global_style().visuals.faint_bg_color;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        // A frame with the given events; the grounds of the rows and where each text is.
        let run = |picker: &mut Picker, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut request = Request::None;
            let mut out = ctx.run_ui(input, |ui| {
                request = picker.show(ui.ctx(), Lang::En);
            });
            out.textures_delta.clear();
            let (mut grounds, mut texts) = (Vec::new(), Vec::new());
            for shape in out.shapes {
                match shape.shape {
                    egui::Shape::Rect(r) if r.fill == faint => grounds.push(r.rect),
                    egui::Shape::Text(t) => texts.push((t.galley.text().to_owned(), t.pos)),
                    _ => {}
                }
            }
            (request, grounds, texts)
        };
        let (_, grounds, texts) = run(&mut picker, Vec::new());
        // Index, file on disk, two commits: the second and the fourth are tinted.
        let y = |part: &str| {
            texts
                .iter()
                .find(|(t, _)| t.contains(part))
                .unwrap_or_else(|| panic!("{part}: {texts:?}"))
                .1
                .y
        };
        let tinted = |at: f32| grounds.iter().any(|g| g.y_range().contains(at + 3.0));
        assert!(
            !tinted(y("Index (staged)")),
            "first row is plain: {grounds:?}"
        );
        assert!(
            tinted(y("File on disk")),
            "second row is tinted: {grounds:?} {texts:?}"
        );
        assert!(!tinted(y("zweite")), "third row is plain");
        assert!(tinted(y("erste")), "fourth row is tinted");

        // A click on the second row chooses the file on disk.
        let at = egui::pos2(300.0, y("File on disk") + 5.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(&mut picker, vec![egui::Event::PointerMoved(at)]);
        run(&mut picker, vec![press(true)]);
        let (request, _, _) = run(&mut picker, vec![press(false)]);
        let Request::Compare(choice) = request else {
            panic!("the click chose nothing");
        };
        assert_eq!(choice.0.0, "doc.xml (on disk)");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
