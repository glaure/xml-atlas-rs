//! The compare view (`docs/spec/diff.md`, DIFF-8 to DIFF-11): the active document on the left,
//! another file on the right, the differences between them in a list and marked in both texts.
//!
//! Both sides are the text view, read only, with the differences tinted and signed in the
//! gutter. The comparison and the second file's reading run on a thread of their own; the view
//! says so until they are done. Nothing here changes either document.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Key, KeyboardShortcut, Modifiers, RichText, ScrollArea, Ui};
use xml_atlas_engine::Document;
use xml_atlas_engine::FormatOptions;
use xml_atlas_engine::diff::{Change, Comparison, DiffOptions, Part, compare, compare_indexed};
use xml_atlas_engine::git::GitFile;
use xml_atlas_engine::xml::{NONE, NodeKind, ROOT};

use crate::app::Open;
use crate::lang::Lang;

/// The next difference (DIFF-9, DIFF-14).
pub const NEXT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F8);
/// The previous difference.
pub const PREVIOUS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::F8);

/// A part of a document that differs, as the text view paints it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub range: Range<u64>,
    pub change: Change,
    /// The name, for a difference in one attribute: the range is then its element's start
    /// tag, and only that attribute's row is marked in the tree.
    pub attribute: Option<String>,
}

/// What the compare view is doing.
pub enum State {
    /// Reading the second file and comparing, on a thread.
    Running(Running),
    Shown(Box<Compare>),
    /// The second file could not be read.
    Failed(String),
}

pub struct Running {
    rx: Receiver<Result<Built, String>>,
    left_name: String,
    right_name: String,
}

struct Built {
    left: Document,
    right: Document,
    result: Comparison,
}

/// Two documents side by side with what differs.
pub struct Compare {
    pub left: Open,
    pub right: Open,
    pub result: Comparison,
    pub selected: Option<usize>,
    left_name: String,
    right_name: String,
    /// The list shows this row on the next frame.
    reveal: bool,
    /// What is left out of the comparison (DIFF-4).
    options: DiffOptions,
    /// The comparison with other options, on a thread, until it is done.
    pending: Option<Receiver<Comparison>>,
}

/// What the user asked of the view this frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    None,
    Close,
}

/// Where one side's text comes from.
pub enum Input {
    /// A document's text as it is now.
    Bytes(Arc<Vec<u8>>),
    File(PathBuf),
    /// The file at a git revision, as stored (DIFF-12).
    Revision {
        file: GitFile,
        id: String,
        path: String,
    },
    /// The file as staged in git's index.
    Staged(GitFile),
}

impl Input {
    /// Reads it; on a thread of its own, as git and the disk take their time.
    fn load(self) -> Result<Document, String> {
        let git = |e: xml_atlas_engine::git::GitError| e.to_string();
        match self {
            // Text that is UTF-8 already: a tab's, whatever its file's encoding was.
            Input::Bytes(bytes) => Ok(Document::from_utf8(bytes.as_ref().clone())),
            Input::File(path) => {
                Document::open(&path).map_err(|e| format!("{}: {e}", path.display()))
            }
            Input::Revision { file, id, path } => file
                .at(&id, Some(&path))
                .map(Document::from_bytes)
                .map_err(git),
            Input::Staged(file) => file.staged().map(Document::from_bytes).map_err(git),
        }
    }
}

/// Starts comparing `left` with `right`, each with the name the view shows for it (DIFF-8,
/// DIFF-12).
pub fn start(
    ctx: &egui::Context,
    (left_name, left): (String, Input),
    (right_name, right): (String, Input),
) -> State {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        // Each side is read on a thread of its own: two files, or git and a file.
        let (l, r) = std::thread::scope(|s| {
            let r = s.spawn(|| right.load());
            (left.load(), r.join().expect("reading the right side"))
        });
        let built = l.and_then(|left| {
            r.map(|right| {
                let result = compare(&left, &right, &DiffOptions::default());
                Built {
                    left,
                    right,
                    result,
                }
            })
        });
        let _ = tx.send(built);
        ctx.request_repaint();
    });
    State::Running(Running {
        rx,
        left_name,
        right_name,
    })
}

impl State {
    /// Takes the result when the thread is done.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let State::Running(run) = self else { return };
        match run.rx.try_recv() {
            Ok(Ok(built)) => {
                let (l, r) = (
                    std::mem::take(&mut run.left_name),
                    std::mem::take(&mut run.right_name),
                );
                *self = State::Shown(Box::new(Compare::new(built, l, r)));
            }
            Ok(Err(e)) => *self = State::Failed(e),
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100))
            }
            Err(TryRecvError::Disconnected) => {
                *self = State::Failed("the comparison stopped".into())
            }
        }
    }
}

impl Compare {
    fn new(built: Built, left_name: String, right_name: String) -> Self {
        let (lm, rm) = (marks(&built.result, true), marks(&built.result, false));
        let side = |doc: Document, name: &str, marks: Vec<Mark>| {
            let mut open = Open::new(doc, egui::Id::unique(name));
            open.read_only = true;
            open.diff_marks = marks;
            open
        };
        Self {
            left: side(built.left, "compare-left", lm),
            right: side(built.right, "compare-right", rm),
            result: built.result,
            selected: None,
            left_name,
            right_name,
            reveal: false,
            options: DiffOptions::default(),
            pending: None,
        }
    }

    /// Compares again with other options, on a thread (DIFF-4); the old result stays until the
    /// new one is there.
    fn compare_again(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (ls, li) = (
            Arc::clone(&self.left.doc.src),
            Arc::clone(&self.left.doc.index),
        );
        let (rs, ri) = (
            Arc::clone(&self.right.doc.src),
            Arc::clone(&self.right.doc.index),
        );
        let (options, ctx) = (self.options, ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(compare_indexed(&ls, &li, &rs, &ri, &options));
            ctx.request_repaint();
        });
        self.pending = Some(rx);
    }

    /// Takes the new comparison when the thread is done.
    fn poll_again(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(result) => {
                self.pending = None;
                self.left.diff_marks = marks(&result, true);
                self.right.diff_marks = marks(&result, false);
                self.result = result;
                self.selected = None;
                self.left.mark = None;
                self.right.mark = None;
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            Err(TryRecvError::Disconnected) => self.pending = None,
        }
    }

    /// Selects difference `i`: marks it in both texts and brings each to it.
    pub fn select(&mut self, i: usize) {
        let Some(d) = self.result.differences.get(i) else {
            return;
        };
        self.selected = Some(i);
        self.reveal = true;
        for (open, range) in [(&mut self.left, &d.left), (&mut self.right, &d.right)] {
            // A part that is only on the other side has no place here (DIFF-9).
            open.mark = range.as_ref().map(|r| r.start as u64..r.end as u64);
            if let Some(r) = range {
                open.scroll_text_to = Some(r.start as u64);
                reveal_in_tree(open, r.start as u64);
            }
        }
    }

    /// The next (`1`) or previous (`-1`) difference, going round at the ends (DIFF-9).
    pub fn step(&mut self, by: isize) {
        let n = self.result.differences.len() as isize;
        if n == 0 {
            return;
        }
        let next = match self.selected {
            Some(i) => (i as isize + by).rem_euclid(n),
            None if by < 0 => n - 1,
            None => 0,
        };
        self.select(next as usize);
    }
}

/// The parts of one side that differ, for the text view and the tree (DIFF-10).
pub(crate) fn marks(result: &Comparison, left: bool) -> Vec<Mark> {
    result
        .differences
        .iter()
        .filter_map(|d| {
            let r = if left { &d.left } else { &d.right };
            r.as_ref().map(|r| Mark {
                range: r.start as u64..r.end as u64,
                change: d.change,
                attribute: match &d.part {
                    Part::Attribute(name) => Some(name.clone()),
                    _ => None,
                },
            })
        })
        .collect()
}

/// Opens the tree up to the element that holds the byte `at` and scrolls to it.
fn reveal_in_tree(open: &mut Open, at: u64) {
    let index = &open.doc.index;
    let node = index.innermost_at(at);
    if node == ROOT || node == NONE {
        return;
    }
    let element = if index.node(node).kind == NodeKind::Element {
        node
    } else {
        index.node(node).parent
    };
    if element != ROOT && element != NONE {
        open.tree.reveal(&open.doc, element);
    }
}

/// Draws the view in the place of the document's own views. `font` and `wrap` are the text
/// view's, as the settings have them.
pub fn show(
    ui: &mut Ui,
    state: &mut State,
    lang: Lang,
    format: &FormatOptions,
    wrap: bool,
    font: &egui::FontId,
) -> Request {
    let mut request = Request::None;
    match state {
        State::Running(run) => {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(lang.compare_running(&run.left_name, &run.right_name));
                });
                if ui.button(lang.compare_close()).clicked() {
                    request = Request::Close;
                }
            });
        }
        State::Failed(why) => {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.label(lang.compare_failed(why));
                if ui.button(lang.compare_close()).clicked() {
                    request = Request::Close;
                }
            });
        }
        State::Shown(c) => request = shown(ui, c, lang, format, wrap, font),
    }
    request
}

fn shown(
    ui: &mut Ui,
    c: &mut Compare,
    lang: Lang,
    format: &FormatOptions,
    wrap: bool,
    font: &egui::FontId,
) -> Request {
    let mut request = Request::None;
    c.left.lang = lang;
    c.right.lang = lang;
    let theme = crate::theme::current(ui);
    c.poll_again(ui.ctx());
    egui::Panel::top("compare-bar").show(ui, |ui| {
        ui.horizontal(|ui| {
            let n = c.result.differences.len();
            let count = if n == 0 {
                lang.compare_none().to_owned()
            } else {
                lang.compare_count(n as u64)
            };
            ui.label(RichText::new(count).strong());
            let ctx = ui.ctx().clone();
            let tip = |what: &str, key: &KeyboardShortcut| crate::keys::tip(&ctx, lang, what, key);
            if ui
                .add_enabled(n > 0, egui::Button::new("<"))
                .on_hover_text(tip(lang.compare_previous(), &PREVIOUS))
                .clicked()
            {
                c.step(-1);
            }
            if ui
                .add_enabled(n > 0, egui::Button::new(">"))
                .on_hover_text(tip(lang.compare_next(), &NEXT))
                .clicked()
            {
                c.step(1);
            }
            if c.result.truncated {
                ui.label(RichText::new(lang.compare_truncated(&n.to_string())).weak());
            }
            // What is left out (DIFF-4): a change compares again.
            let mut options = c.options;
            ui.checkbox(&mut options.ignore_comments, lang.compare_ignore_comments());
            ui.checkbox(
                &mut options.ignore_processing_instructions,
                lang.compare_ignore_instructions(),
            );
            if options != c.options {
                c.options = options;
                c.compare_again(ui.ctx());
            }
            if c.pending.is_some() {
                ui.spinner();
                ui.label(RichText::new(lang.compare_again()).weak());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(lang.compare_close()).clicked() {
                    request = Request::Close;
                }
            });
        });
        for (name, error) in [
            (&c.left_name, &c.result.left_error),
            (&c.right_name, &c.result.right_error),
        ] {
            if error.is_some() {
                ui.label(RichText::new(lang.compare_not_well_formed(name)).weak());
            }
        }
    });
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    egui::Panel::left("compare-list")
        .resizable(true)
        .default_size(300.0)
        .frame(theme.view_frame(ui.style(), false))
        .show(ui, |ui| {
            let mut clicked = None;
            let reveal = std::mem::take(&mut c.reveal);
            let mut area = ScrollArea::vertical().auto_shrink([false, false]);
            if let (true, Some(i)) = (reveal, c.selected) {
                // Keep the selected row in view, a row above its top at most.
                area = area.vertical_scroll_offset((i as f32 - 3.0).max(0.0) * row_h);
            }
            area.show_rows(ui, row_h, c.result.differences.len(), |ui, rows| {
                for i in rows {
                    let d = &c.result.differences[i];
                    let text = d.to_string();
                    if crate::zebra::row(ui, i, row_h, &text, c.selected == Some(i)) {
                        clicked = Some(i);
                    }
                }
            });
            if let Some(i) = clicked {
                c.select(i);
            }
        });
    egui::CentralPanel::default()
        .frame(theme.view_frame(ui.style(), true))
        .show(ui, |ui| {
            let selected = c.selected;
            ui.columns(2, |cols| {
                let [left, right] = cols else { return };
                for (ui, name, open) in [
                    (left, &c.left_name, &mut c.left),
                    (right, &c.right_name, &mut c.right),
                ] {
                    ui.label(RichText::new(name).strong());
                    if open.mark.is_none() && selected.is_some() {
                        ui.label(RichText::new(lang.compare_only_other_side()).weak());
                    }
                    // The tree above the text, in a pane of its own that can be resized.
                    let height = ui.available_height() * 0.35;
                    egui::Panel::top(open.id.with("compare-tree"))
                        .resizable(true)
                        .default_size(height)
                        .frame(theme.view_frame(ui.style(), false))
                        .show(ui, |ui| {
                            let clicks = crate::tree::draw::<()>(
                                ui,
                                &open.doc,
                                &mut open.tree,
                                Some(font),
                                "compare-tree",
                                crate::tree::Overlay {
                                    stale: NONE,
                                    marks: &open.diff_marks,
                                },
                                None,
                            );
                            if let Some(id) = clicks.toggle {
                                open.tree.toggle(&open.doc, id);
                            }
                            if let Some(row) = clicks.clicked {
                                crate::tree::select_row(open, row);
                            }
                        });
                    ui.push_id(open.id, |ui| {
                        crate::text_view::show(ui, open, format, wrap, font)
                    });
                }
            });
        });
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(left: &str, right: &str) -> Built {
        let left = Document::from_bytes(left.as_bytes().to_vec());
        let right = Document::from_bytes(right.as_bytes().to_vec());
        let result = compare(&left, &right, &DiffOptions::default());
        Built {
            left,
            right,
            result,
        }
    }

    fn sample() -> Compare {
        // Non-ASCII text, a byte order mark and CRLF on the left; the right is laid out
        // differently and differs in three places.
        let left = "\u{feff}<r id=\"1\">\r\n  <t>Größe</t>\r\n  <u/>\r\n</r>\r\n";
        let right = "<r id='2'><t>Grösse</t></r>";
        Compare::new(built(left, right), "a.xml".into(), "b.xml".into())
    }

    /// DIFF-9: F8 and Shift+F8 step through the differences in order and go round; each
    /// side marks its own part, and a part the other side lacks leaves it unmarked.
    #[test]
    fn stepping_marks_both_sides() {
        let mut c = sample();
        assert_eq!(c.result.differences.len(), 3);
        c.step(1);
        assert_eq!(c.selected, Some(0));
        let d = &c.result.differences[0];
        let (l, r) = (d.left.clone().unwrap(), d.right.clone().unwrap());
        assert_eq!(c.left.mark, Some(l.start as u64..l.end as u64));
        assert_eq!(c.right.mark, Some(r.start as u64..r.end as u64));
        c.step(1);
        c.step(1);
        // The removed `<u/>` exists on the left only.
        assert_eq!(c.selected, Some(2));
        assert!(c.left.mark.is_some() && c.right.mark.is_none());
        c.step(1);
        assert_eq!(c.selected, Some(0));
        c.step(-1);
        assert_eq!(c.selected, Some(2));
        // Both sides are read only and carry their marks (DIFF-10, DIFF-11).
        assert!(c.left.read_only && c.right.read_only);
        assert_eq!(c.left.diff_marks.len(), 3);
        assert_eq!(c.right.diff_marks.len(), 2);
    }

    /// DIFF-9, DIFF-10: the view draws the count, the list, both file names and the signs,
    /// and no text leaves the window.
    #[test]
    fn the_view_draws_the_differences() {
        let mut state = State::Shown(Box::new(sample()));
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
        let mut texts = Vec::new();
        for frame in 0..4 {
            if frame == 1 {
                let State::Shown(c) = &mut state else {
                    panic!()
                };
                c.step(1);
            }
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show(
                    ui,
                    &mut state,
                    Lang::En,
                    &FormatOptions::default(),
                    false,
                    &egui::FontId::monospace(13.0),
                );
            });
            out.textures_delta.clear();
            texts = out
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.galley.rect)),
                    _ => None,
                })
                .collect();
        }
        let has = |part: &str| texts.iter().any(|(t, _)| t.contains(part));
        for part in [
            "3 differences",
            "a.xml",
            "b.xml",
            "Close comparison",
            "~ /r/@id: \"1\" -> \"2\"",
            "- /r/u",
            "Größe",
            "Grösse",
        ] {
            assert!(has(part), "{part}: {texts:?}");
        }
        // The signs of the tinted lines in the text gutters.
        assert!(texts.iter().any(|(t, _)| t == "~"), "{texts:?}");
        for (text, rect) in &texts {
            assert!(rect.right() <= 1280.0 + 1.0, "{text:?} leaves the window");
        }
    }

    /// A file that cannot be read is reported, not left running.
    #[test]
    fn a_missing_file_is_reported() {
        let ctx = egui::Context::default();
        let missing = std::env::temp_dir().join("xml-atlas-no-such-file.xml");
        let mut state = start(
            &ctx,
            ("a.xml".into(), Input::Bytes(Arc::new(b"<a/>".to_vec()))),
            ("b.xml".into(), Input::File(missing)),
        );
        for _ in 0..500 {
            state.poll(&ctx);
            if !matches!(state, State::Running(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let State::Failed(why) = &state else {
            panic!("not failed");
        };
        assert!(why.contains("no-such-file.xml"), "{why}");
    }

    /// DIFF-2 through the thread: a file and a copy with other layout, quoting, attribute
    /// order and a byte order mark have no differences.
    #[test]
    fn a_reformatted_copy_has_none() {
        let dir = std::env::temp_dir().join(format!("xml-atlas-compare-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b.xml");
        std::fs::write(&path, "<r>\n\t<a x='1'  y='2'>t</a>\n</r>").unwrap();
        let ctx = egui::Context::default();
        let left = Arc::new(b"\xEF\xBB\xBF<r><a y=\"2\" x=\"1\">t</a></r>".to_vec());
        let mut state = start(
            &ctx,
            ("a.xml".into(), Input::Bytes(left)),
            ("b.xml".into(), Input::File(path)),
        );
        for _ in 0..500 {
            state.poll(&ctx);
            if !matches!(state, State::Running(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let State::Shown(c) = &state else {
            panic!("not done");
        };
        assert!(c.result.is_equal());
    }

    /// DIFF-4: the two options compare again on a thread, and the marks follow.
    #[test]
    fn the_options_compare_again() {
        let left = "<r><!--a--><?p 1?><x k=\"1\"/></r>";
        let right = "<r><!--b--><?p 2?><x k=\"2\"/></r>";
        let mut c = Compare::new(built(left, right), "a.xml".into(), "b.xml".into());
        assert_eq!(c.result.differences.len(), 3);
        c.step(1);
        let ctx = egui::Context::default();
        c.options.ignore_comments = true;
        c.options.ignore_processing_instructions = true;
        c.compare_again(&ctx);
        for _ in 0..500 {
            c.poll_again(&ctx);
            if c.pending.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(c.pending.is_none());
        let lines: Vec<_> = c
            .result
            .differences
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(lines, ["~ /r/x/@k: \"1\" -> \"2\""]);
        // The marks and the selection follow the new result.
        assert_eq!(c.left.diff_marks.len(), 1);
        assert_eq!(c.selected, None);
        assert_eq!(c.left.mark, None);
        assert_eq!(c.left.diff_marks[0].attribute.as_deref(), Some("k"));
    }

    /// DIFF-9: choosing a difference opens each tree up to it.
    #[test]
    fn choosing_a_difference_opens_the_trees() {
        let left = "<a><b><c x=\"1\"><d/></c></b></a>";
        let right = "<a><b><c x=\"2\"><d/></c></b></a>";
        let mut c = Compare::new(built(left, right), "a.xml".into(), "b.xml".into());
        let b = |open: &Open| {
            open.doc
                .index
                .children(open.doc.index.root_element().unwrap())
                .next()
                .unwrap()
        };
        assert!(!c.left.tree.expanded_ids().any(|id| id == b(&c.left)));
        c.step(1);
        assert!(c.left.tree.expanded_ids().any(|id| id == b(&c.left)));
        assert!(c.right.tree.expanded_ids().any(|id| id == b(&c.right)));
    }

    /// DIFF-9: the list of differences is a zebra view: every second row is tinted, and the
    /// selected one is in the selection's colour.
    #[test]
    fn the_difference_list_is_a_zebra() {
        let mut state = State::Shown(Box::new(sample()));
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        let (faint, selection) = {
            let v = ctx.global_style().visuals.clone();
            (v.faint_bg_color, v.selection.bg_fill)
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
        // The list's grounds (the left panel) and where its rows' texts are.
        let frame = |state: &mut State| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show(
                    ui,
                    state,
                    Lang::En,
                    &FormatOptions::default(),
                    false,
                    &egui::FontId::monospace(13.0),
                );
            });
            out.textures_delta.clear();
            let (mut faint_rows, mut selected_rows, mut texts) =
                (Vec::new(), Vec::new(), Vec::new());
            for shape in out.shapes {
                match shape.shape {
                    egui::Shape::Rect(r) if r.rect.left() < 100.0 && r.fill == faint => {
                        faint_rows.push(r.rect)
                    }
                    egui::Shape::Rect(r) if r.rect.left() < 100.0 && r.fill == selection => {
                        selected_rows.push(r.rect)
                    }
                    egui::Shape::Text(t) => texts.push((t.galley.text().to_owned(), t.pos)),
                    _ => {}
                }
            }
            (faint_rows, selected_rows, texts)
        };
        let mut seen = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..3 {
            seen = frame(&mut state);
        }
        let y = |texts: &[(String, egui::Pos2)], part: &str| {
            texts
                .iter()
                .find(|(t, _)| t.contains(part))
                .unwrap_or_else(|| panic!("{part}: {texts:?}"))
                .1
                .y
        };
        let (faint_rows, _, texts) = &seen;
        let tinted = |at: f32| faint_rows.iter().any(|r| r.y_range().contains(at + 3.0));
        assert!(!tinted(y(texts, "/r/@id")), "first row is plain");
        assert!(tinted(y(texts, "/r/t/text()")), "second row is tinted");
        assert!(!tinted(y(texts, "- /r/u")), "third row is plain");

        // The selected row, the first, is in the selection's colour.
        let State::Shown(c) = &mut state else {
            panic!()
        };
        c.step(1);
        for _ in 0..3 {
            seen = frame(&mut state);
        }
        let (_, selected_rows, texts) = &seen;
        let first = y(texts, "/r/@id");
        assert!(
            selected_rows
                .iter()
                .any(|r| r.y_range().contains(first + 3.0)),
            "{selected_rows:?}"
        );
    }

    /// A tab opened from a Latin-1 file holds UTF-8 text that still declares ISO-8859-1: the
    /// view must not convert it a second time (it showed `GrÃ¶ÃŸe` as a difference).
    #[test]
    fn a_tab_from_a_latin_1_file_is_compared_as_it_reads() {
        let dir = std::env::temp_dir().join(format!("xml-atlas-latin1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("b.xml");
        let file =
            b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<r>Gr\xF6\xDFe</r>\n".to_vec();
        std::fs::write(&path, &file).unwrap();
        // The tab, as the app holds it: converted to UTF-8.
        let tab = Document::from_bytes(file);
        assert!(String::from_utf8_lossy(&tab.src).contains("Größe"));
        let ctx = egui::Context::default();
        let mut state = start(
            &ctx,
            ("a.xml".into(), Input::Bytes(Arc::new(tab.src.to_vec()))),
            ("b.xml".into(), Input::File(path)),
        );
        for _ in 0..500 {
            state.poll(&ctx);
            if !matches!(state, State::Running(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let State::Shown(c) = &state else {
            panic!("not done");
        };
        assert!(c.result.is_equal(), "{:?}", c.result.differences);
    }
}
