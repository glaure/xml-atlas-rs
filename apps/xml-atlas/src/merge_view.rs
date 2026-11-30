//! The merge view, with a base or without (`docs/spec/diff.md`, DIFF-35 to DIFF-38 and
//! DIFF-41; D49).
//!
//! The result is a tab's document, and the view stands in the place of that tab's own views:
//! the changes in a list, the files side by side, and the result below them. The
//! engine merges and makes the result; this view keeps the choices at the conflicts and has
//! the result made again on a thread when one changes. While a conflict is open the result
//! is locked; once it is edited by hand the choices are fixed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{RichText, ScrollArea, Ui};
use xml_atlas_engine::diff::Change;
use xml_atlas_engine::merge3::{Choice, Merge3Error, Merged, Origin, ThreeWay, merge2, merge3};
use xml_atlas_engine::{Document, FormatOptions};

use crate::app::Open;
use crate::compare_view::{Mark, NEXT, PREVIOUS};
use crate::engine_words::{merge3_choice, merge3_entry, merge3_error};
use crate::lang::Lang;

/// The files, in the order base, mine, theirs. Mine and theirs are there; the base is not
/// in a merge of two files (DIFF-41).
pub type Files = [Option<PathBuf>; 3];

/// What was read and merged. The result is made from these again whenever a choice
/// changes.
pub struct Inputs {
    pub base: Option<Document>,
    pub mine: Document,
    pub theirs: Document,
    pub three_way: ThreeWay,
}

impl Inputs {
    /// The result with `choices`; without a base, mine stands for it.
    fn result(&self, choices: &HashMap<usize, Choice>) -> Result<Merged, Merge3Error> {
        let base = self.base.as_ref().unwrap_or(&self.mine);
        self.three_way
            .result(base, &self.mine, &self.theirs, choices)
    }
}

/// What reading and merging on a thread gives: the first result has mine at every
/// conflict.
pub struct Loaded {
    pub inputs: Arc<Inputs>,
    pub first: Result<Merged, Merge3Error>,
}

/// Why there is no merge.
pub enum LoadError {
    Open(PathBuf, std::io::Error),
    Merge(Merge3Error),
}

/// What the user asked of the view this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    None,
    Save,
}

/// A merge and its choices.
pub struct MergeView {
    inputs: Arc<Inputs>,
    files: Files,
    /// Base, mine and theirs, read only: the conflicts marked, and in mine and theirs
    /// what each changed. There is no base in a merge of two files.
    pub sides: [Option<Open>; 3],
    /// The places of the conflicts in the entries.
    conflicts: Vec<usize>,
    choices: HashMap<usize, Choice>,
    /// Goes up with every change of the choices.
    wanted: u64,
    /// The [`MergeView::wanted`] that the result shown was made for.
    shown: u64,
    /// The result for the choices at a [`MergeView::wanted`], being made on a thread.
    pending: Option<(u64, Receiver<Result<Merged, Merge3Error>>)>,
    /// Why the choices give no result; the one shown stays.
    refused: Option<Merge3Error>,
    /// What made the result shown from mine.
    edit: Option<xml_atlas_engine::Edit>,
    pub selected: Option<usize>,
    /// The list shows the selected row on the next frame.
    reveal: bool,
    /// Where Save result writes, when that is known before the first save.
    pub output: Option<PathBuf>,
}

/// Reads the three files and merges them, on a thread of its own (DIFF-35).
pub fn load(ctx: &egui::Context, files: Files) -> Receiver<Result<Loaded, LoadError>> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(read_and_merge(&files));
        ctx.request_repaint();
    });
    rx
}

impl MergeView {
    /// The view, and the result for its tab.
    pub fn new(loaded: Loaded, files: Files) -> Result<(Self, Document), Merge3Error> {
        let Loaded { inputs, first } = loaded;
        let first = first?;
        let conflicts: Vec<usize> = inputs.three_way.conflicts().map(|(i, _)| i).collect();
        let docs = [
            inputs.base.as_ref(),
            Some(&inputs.mine),
            Some(&inputs.theirs),
        ];
        let side = |k: usize| {
            let mut open = Open::new(docs[k]?.copy_unnamed(), egui::Id::unique(("merge-side", k)));
            open.read_only = true;
            open.diff_marks = marks(&inputs.three_way, k);
            highlight_nothing(&mut open);
            Some(open)
        };
        let sides = [side(0), side(1), side(2)];
        let view = Self {
            inputs,
            files,
            sides,
            conflicts,
            choices: HashMap::new(),
            wanted: 0,
            shown: 0,
            pending: None,
            refused: None,
            edit: first.edit,
            selected: None,
            reveal: false,
            output: None,
        };
        Ok((view, first.document))
    }

    /// The file's name of base (0), mine (1) or theirs (2).
    pub fn name(&self, k: usize) -> String {
        let path = self.files[k].as_deref();
        path.map(crate::app::file_name).unwrap_or_default()
    }

    /// Whether this merges two files, without a base (DIFF-41).
    pub fn two_way(&self) -> bool {
        self.files[0].is_none()
    }

    /// Whether `path` is the base or theirs, which the result is never saved over. Mine
    /// it may replace: the result is mine with what was merged in (DIFF-24).
    pub fn is_protected(&self, path: &Path) -> bool {
        let [base, _, theirs] = &self.files;
        let mut files = [base, theirs].into_iter().flatten();
        files.any(|f| crate::app::same_file(f, path))
    }

    /// Mine's file.
    pub fn mine(&self) -> Option<&Path> {
        self.files[1].as_deref()
    }

    /// How many conflicts have no choice.
    pub fn unresolved(&self) -> usize {
        self.conflicts.len() - self.choices.len()
    }

    /// Whether the result shown is not yet the one for the choices.
    pub fn busy(&self) -> bool {
        self.wanted != self.shown
    }

    /// Why the result cannot be saved now (DIFF-38).
    pub fn why_not_save(&self, lang: Lang) -> Option<String> {
        if self.unresolved() > 0 {
            Some(lang.merge3_resolve_first(self.unresolved() as u64))
        } else if let Some(e) = &self.refused {
            Some(merge3_error(lang, e))
        } else {
            self.busy().then(|| lang.merge3_making().to_owned())
        }
    }

    /// Whether the choices are fixed because the result was edited by hand (DIFF-37):
    /// undoing back to the result as it was made frees them.
    pub fn fixed(&self, result: &Open) -> bool {
        !self.busy() && result.doc.history.undo_label().is_some()
    }

    /// Chooses at the conflict `entry` (DIFF-29), unless the choices are fixed.
    pub fn choose(&mut self, result: &mut Open, entry: usize, choice: Choice) {
        let offered = self
            .inputs
            .three_way
            .entries
            .get(entry)
            .is_some_and(|e| e.choices().contains(&choice));
        if offered && !self.fixed(result) && self.choices.get(&entry) != Some(&choice) {
            self.choices.insert(entry, choice);
            self.wanted += 1;
            // Nothing is typed into a result that is about to be made again.
            self.lock(result);
        }
    }

    /// Chooses `choice` at every conflict that is open and offers it (DIFF-41).
    pub fn choose_all(&mut self, result: &mut Open, choice: Choice) {
        if self.fixed(result) {
            return;
        }
        let before = self.choices.len();
        for &i in &self.conflicts {
            if self.inputs.three_way.entries[i].choices().contains(&choice) {
                self.choices.entry(i).or_insert(choice);
            }
        }
        if self.choices.len() > before {
            self.wanted += 1;
            self.lock(result);
        }
    }

    /// Keeps `result`, the tab's document, in step with the choices: takes a result made on
    /// a thread, starts the next one, and locks the document while it may not be edited.
    /// Call every frame.
    pub fn sync(&mut self, ctx: &egui::Context, result: &mut Open) {
        if let Some((wanted, rx)) = &self.pending {
            let wanted = *wanted;
            match rx.try_recv() {
                Ok(made) => {
                    self.pending = None;
                    self.take(wanted, made, result);
                    ctx.request_repaint();
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.shown = wanted;
                    self.refused = Some(Merge3Error::BadResult);
                }
            }
        }
        if self.pending.is_none() && self.busy() {
            let (tx, rx) = channel();
            let (inputs, ctx) = (Arc::clone(&self.inputs), ctx.clone());
            let mut choices = self.choices.clone();
            // A conflict that is open is shown as mine has it.
            for &i in &self.conflicts {
                choices.entry(i).or_insert(Choice::Mine);
            }
            std::thread::spawn(move || {
                let _ = tx.send(inputs.result(&choices));
                ctx.request_repaint();
            });
            self.pending = Some((self.wanted, rx));
        }
        self.lock(result);
    }

    /// Locks the result while a conflict is open, while it is made again, and while the
    /// choices give none (DIFF-37). The engine's lock holds off every command, the text
    /// view's own keeps keys from being tried.
    fn lock(&self, result: &mut Open) {
        let locked = self.unresolved() > 0 || self.busy() || self.refused.is_some();
        result.read_only = locked;
        result.doc.set_read_only(locked);
    }

    /// Selects entry `i` and shows it in mine, theirs and the result (DIFF-36).
    pub fn select(&mut self, i: usize, result: &mut Open) {
        let entries = &self.inputs.three_way.entries;
        let Some(entry) = entries.get(i) else {
            return;
        };
        self.selected = Some(i);
        self.reveal = true;
        let ranges = [&entry.base, &entry.mine, &entry.theirs];
        for (open, range) in self.sides.iter_mut().zip(ranges) {
            let Some(open) = open else { continue };
            // A part that a side does not have has no place there.
            open.mark = range.as_ref().map(|r| r.start as u64..r.end as u64);
            if let Some(r) = range {
                open.scroll_text_to = Some(r.start as u64);
            }
        }
        // In the result: where mine's part went, or else what is before it in mine.
        let at = entry.mine.as_ref().map(|r| r.start).or_else(|| {
            entries[..i]
                .iter()
                .rev()
                .find_map(|e| e.mine.as_ref().map(|r| r.end))
        });
        if !self.busy() && !self.fixed(result) {
            let len = result.doc.src.len();
            let moved = |at: usize| {
                let at = self.edit.as_ref().map_or(at, |e| e.position_after(at));
                at.min(len) as u64
            };
            result.scroll_text_to = Some(moved(at.unwrap_or(0)));
            result.mark = entry.mine.as_ref().map(|r| moved(r.start)..moved(r.end));
        }
    }

    /// The next (`1`) or previous (`-1`) entry, going round at the ends (DIFF-14); with
    /// `open_only`, the next conflict without a choice (DIFF-36).
    pub fn step(&mut self, by: isize, open_only: bool, result: &mut Open) {
        let n = self.inputs.three_way.entries.len();
        let wanted = |i: &usize| {
            !open_only || (self.conflicts.binary_search(i).is_ok() && !self.choices.contains_key(i))
        };
        let from = self.selected;
        let next = if by < 0 {
            let before = (0..from.unwrap_or(n)).rev();
            before.chain((0..n).rev()).find(wanted)
        } else {
            let after = from.map_or(0, |i| i + 1)..n;
            after.chain(0..n).find(wanted)
        };
        if let Some(i) = next {
            self.select(i, result);
        }
    }

    /// A result made on a thread, for the choices at `wanted`.
    fn take(&mut self, wanted: u64, made: Result<Merged, Merge3Error>, result: &mut Open) {
        self.shown = wanted;
        match made {
            Ok(made) => {
                self.refused = None;
                self.edit = made.edit;
                // A result saved before keeps its file as the one to save to; the new
                // text has not been saved.
                if let Some(saved) = result.doc.path.clone() {
                    self.output = Some(saved);
                }
                let fresh = made.document;
                result.text_sel = None;
                result.refresh(|doc| {
                    doc.reload_from(fresh);
                    true
                });
                highlight_nothing(result);
                // The chosen entry is shown in the new text.
                if let Some(i) = self.selected {
                    self.select(i, result);
                }
            }
            Err(e) => self.refused = Some(e),
        }
    }

    /// A row of the list: whether it is open, what became of it and where.
    fn row(&self, lang: Lang, i: usize) -> String {
        let entry = &self.inputs.three_way.entries[i];
        let sign = match (entry.origin, self.choices.get(&i)) {
            (Origin::Conflict(_), None) => "!".to_owned(),
            (Origin::Conflict(_), Some(&c)) => format!("= {}:", merge3_choice(lang, c)),
            _ => "+".to_owned(),
        };
        format!("{sign} {}", merge3_entry(lang, entry))
    }
}

/// Draws the view in the place of the result tab's own views; `result` is that tab.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    view: &mut MergeView,
    result: &mut Open,
    lang: Lang,
    format: &FormatOptions,
    wrap: bool,
    font: &egui::FontId,
) -> Request {
    let mut request = Request::None;
    for open in view.sides.iter_mut().flatten() {
        open.lang = lang;
    }
    let theme = crate::theme::current(ui);
    bar(ui, view, result, lang, &mut request);
    let entries = view.inputs.three_way.entries.len();
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    egui::Panel::left("merge-list")
        .resizable(true)
        .default_size(320.0)
        .frame(theme.view_frame(ui.style(), false))
        .show(ui, |ui| {
            let mut clicked = None;
            let reveal = std::mem::take(&mut view.reveal);
            let mut area = ScrollArea::vertical().auto_shrink([false, false]);
            if let (true, Some(i)) = (reveal, view.selected) {
                area = area.vertical_scroll_offset((i as f32 - 3.0).max(0.0) * row_h);
            }
            area.show_rows(ui, row_h, entries, |ui, rows| {
                for i in rows {
                    let text = view.row(lang, i);
                    let row = crate::zebra::row(ui, i, row_h, &text, view.selected == Some(i));
                    // A row that the list cuts off is whole on hover.
                    if row.on_hover_text(&text).clicked() {
                        clicked = Some(i);
                    }
                }
            });
            if let Some(i) = clicked {
                view.select(i, result);
            }
        });
    // The result below mine and theirs.
    let height = ui.available_height() * 0.45;
    egui::Panel::bottom("merge-result")
        .resizable(true)
        .default_size(height)
        .frame(theme.view_frame(ui.style(), true))
        .show(ui, |ui| {
            let title = if result.read_only {
                lang.merge3_result_locked()
            } else {
                lang.merge3_result()
            };
            ui.label(RichText::new(title).strong());
            ui.push_id(result.id, |ui| {
                crate::text_view::show(ui, result, format, wrap, font)
            });
        });
    egui::CentralPanel::default()
        .frame(theme.view_frame(ui.style(), true))
        .show(ui, |ui| {
            let names = [
                lang.merge3_base(&view.name(0)),
                lang.merge3_mine(&view.name(1)),
                lang.merge3_theirs(&view.name(2)),
            ];
            let selected = view.selected.is_some();
            let shown = view.sides.iter_mut().zip(names);
            let mut shown: Vec<_> = shown.filter_map(|(o, n)| Some((o.as_mut()?, n))).collect();
            ui.columns(shown.len(), |cols| {
                for (ui, (open, name)) in cols.iter_mut().zip(&mut shown) {
                    ui.add(egui::Label::new(RichText::new(name.as_str()).strong()).truncate());
                    // The chosen entry's part may not be in this file.
                    if selected && open.mark.is_none() {
                        ui.label(RichText::new(lang.compare_only_other_side()).weak());
                    }
                    ui.push_id(open.id, |ui| {
                        crate::text_view::show(ui, open, format, wrap, font)
                    });
                }
            });
        });
    request
}

/// The conflicts left, stepping through them, saving, and the choices at the chosen one.
fn bar(ui: &mut Ui, view: &mut MergeView, result: &mut Open, lang: Lang, request: &mut Request) {
    egui::Panel::top("merge-bar").show(ui, |ui| {
        ui.horizontal(|ui| {
            let left = view.unresolved();
            let count = if left == 0 {
                lang.merge3_none_left().to_owned()
            } else {
                lang.merge3_left(left as u64)
            };
            ui.label(RichText::new(count).strong());
            let any = left > 0;
            for (label, by, tip) in [
                ("<", -1, lang.merge3_previous_open()),
                (">", 1, lang.merge3_next_open()),
            ] {
                if ui
                    .add_enabled(any, egui::Button::new(label))
                    .on_hover_text(tip)
                    .clicked()
                {
                    view.step(by, true, result);
                }
            }
            let why = view.why_not_save(lang);
            let mut save = ui.add_enabled(why.is_none(), egui::Button::new(lang.merge3_save()));
            if let Some(why) = why {
                save = save.on_disabled_hover_text(why);
            }
            if save.clicked() {
                *request = Request::Save;
            }
            // Without a base every difference is open at first, which may be many.
            if view.two_way() {
                for (label, choice, tip) in [
                    (
                        lang.merge3_all_mine(),
                        Choice::Mine,
                        lang.merge3_all_mine_hint(),
                    ),
                    (
                        lang.merge3_all_theirs(),
                        Choice::Theirs,
                        lang.merge3_all_theirs_hint(),
                    ),
                ] {
                    let button = ui.add_enabled(any, egui::Button::new(label));
                    if button.on_hover_text(tip).clicked() {
                        view.choose_all(result, choice);
                    }
                }
            }
            if view.busy() {
                ui.spinner();
                ui.label(RichText::new(lang.merge3_making()).weak());
            }
        });
        if let Some(e) = &view.refused {
            let why = merge3_error(lang, e);
            ui.label(RichText::new(why).color(ui.visuals().error_fg_color));
        }
        // The choices at the chosen conflict, on a line of their own.
        ui.horizontal_wrapped(|ui| {
            let Some(i) = view.selected else {
                ui.label(RichText::new(lang.merge3_choose_entry()).weak());
                return;
            };
            let choices = view.inputs.three_way.entries[i].choices();
            if choices.is_empty() {
                ui.label(RichText::new(lang.merge3_no_conflict()).weak());
                return;
            }
            ui.label(lang.merge3_resolve_with());
            let fixed = view.fixed(result);
            for &choice in choices {
                let on = view.choices.get(&i) == Some(&choice);
                let button = egui::RadioButton::new(on, merge3_choice(lang, choice));
                let response = ui
                    .add_enabled(!fixed, button)
                    .on_disabled_hover_text(lang.merge3_fixed());
                if response.clicked() {
                    view.choose(result, i, choice);
                }
            }
            if fixed {
                ui.label(RichText::new(lang.merge3_fixed()).weak());
            }
        });
    });
}

/// F8 and Shift+F8 step through the list (DIFF-36, DIFF-14).
pub fn keys(ctx: &egui::Context, view: &mut MergeView, result: &mut Open) {
    // Shift+F8 first: F8 would match it too.
    if crate::keys::consume(ctx, &PREVIOUS) {
        view.step(-1, false, result);
    } else if crate::keys::consume(ctx, &NEXT) {
        view.step(1, false, result);
    }
}

/// No element is highlighted as selected: there is no tree here to select in, and a new
/// document would have its root, so its whole text, highlighted.
pub(crate) fn highlight_nothing(open: &mut Open) {
    open.selected = None;
    open.focus = None;
    open.mark = None;
}

fn read_and_merge(files: &Files) -> Result<Loaded, LoadError> {
    // Each file is read on a thread of its own.
    let docs = std::thread::scope(|s| {
        files
            .each_ref()
            .map(|path| {
                path.as_deref()
                    .map(|p| s.spawn(move || Document::open(p).map_err(|e| (p.to_owned(), e))))
            })
            .map(|t| t.map(|t| t.join().expect("reading a file")).transpose())
    });
    let [base, mine, theirs] = docs.map(|d| d.map_err(|(path, e)| LoadError::Open(path, e)));
    let base = base?;
    let (mine, theirs) = (
        mine?.expect("there is always mine"),
        theirs?.expect("there is always theirs"),
    );
    let three_way = match &base {
        Some(base) => merge3(base, &mine, &theirs),
        None => merge2(&mine, &theirs),
    }
    .map_err(LoadError::Merge)?;
    let mine_everywhere = three_way
        .conflicts()
        .map(|(i, _)| (i, Choice::Mine))
        .collect();
    let inputs = Inputs {
        base,
        mine,
        theirs,
        three_way,
    };
    let first = inputs.result(&mine_everywhere);
    Ok(Loaded {
        inputs: Arc::new(inputs),
        first,
    })
}

/// What a document's text has marked, in document order: for base (`k` 0) the conflicts,
/// for mine (1) and theirs (2) also what that side changed. A conflict is marked as
/// changed, what a side did on its own as added.
fn marks(three_way: &ThreeWay, k: usize) -> Vec<Mark> {
    use xml_atlas_engine::diff::Part;
    let mut marks: Vec<Mark> = three_way
        .entries
        .iter()
        .filter_map(|e| {
            let side_changed = match e.origin {
                Origin::Conflict(_) => true,
                Origin::Both => k != 0,
                Origin::Mine => k == 1,
                Origin::Theirs => k == 2,
            };
            let range = [&e.base, &e.mine, &e.theirs][k];
            let range = range.as_ref().filter(|_| side_changed)?;
            Some(Mark {
                range: range.start as u64..range.end as u64,
                change: match e.origin {
                    Origin::Conflict(_) => Change::Changed,
                    _ => Change::Added,
                },
                attribute: match &e.part {
                    Some(Part::Attribute(name)) => Some(name.clone()),
                    _ => None,
                },
            })
        })
        .collect();
    marks.sort_by_key(|m| (m.range.start, m.range.end));
    marks
}
