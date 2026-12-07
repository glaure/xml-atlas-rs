//! The compare view (`docs/spec/diff.md`, DIFF-8 to DIFF-23): a tab's document beside
//! another file or revision, the differences between them in a list and marked in both texts.
//!
//! Both sides are the text view, read only, with the differences tinted and signed in the
//! gutter. The comparison and the other side's reading run on a thread of their own; the view
//! says so until they are done. The document's side is a copy of the tab's text, compared
//! again when the tab changes (DIFF-19). Nothing here changes a document: a take is made as
//! an edit by the engine from the compared copy, and the app applies it to the tab.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Key, KeyboardShortcut, Modifiers, RichText, ScrollArea, Ui};
use xml_atlas_engine::DocKind;
use xml_atlas_engine::diff::{
    self, Change, Comparison, DiffOptions, Part, Side, compare, compare_indexed,
};
use xml_atlas_engine::git::GitFile;
use xml_atlas_engine::merge::{self, MergeError};
use xml_atlas_engine::xml::{NONE, NodeKind, ROOT};

use crate::app::Open;
use crate::lang::Lang;
use crate::tool_icons::{self, Tool};
use xml_atlas_engine::{Document, Edit, FormatOptions};

/// The most of the source's name that the button to take from it shows (DIFF-22).
const NAME_ON_BUTTON: usize = 32;

/// A text has moved when its place changed by more than this many lines: a hundredth of a
/// line, more than the rounding of a position written and read back.
const MOVED: f64 = 0.01;
/// How far past the end of a difference to look for the end of its line (DIFF-46): a few
/// blanks, not a long line of a minified file.
const BLANK_SCAN: usize = 256;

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

/// The open document of a comparison, which takes change (DIFF-15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// The tab's [`Open::id`].
    pub tab: egui::Id,
    /// The side that shows it.
    pub side: Side,
    /// The tab's [`Document::revision`] whose text that side holds.
    pub revision: u64,
}

/// What the compare view is doing.
pub enum State {
    /// Reading the second file and comparing, on a thread.
    Running(Running),
    Shown(Box<Compare>),
    /// The other side could not be read.
    Failed {
        tab: egui::Id,
        why: String,
    },
}

pub struct Running {
    rx: Receiver<Result<Built, String>>,
    left_name: String,
    right_name: String,
    target: Target,
    also: Option<Target>,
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
    pub target: Target,
    /// The other side's tab, when both sides are open tabs (DIFF-44): followed as the
    /// target is, but a take goes into the target only.
    pub also: Option<Target>,
    /// The difference to choose when the comparison after a take into this side is there
    /// (DIFF-19).
    then_select: Option<(usize, Side)>,
    /// The list shows this row on the next frame.
    reveal: bool,
    /// What is left out of the comparison (DIFF-4).
    options: DiffOptions,
    /// A new comparison, on a thread, until it is done.
    pending: Option<Receiver<Again>>,
    /// Lines that stand at the same place on both sides, for scrolling together (DIFF-46).
    anchors: Anchors,
    /// Where the two texts were scrolled to at the end of the last frame.
    last: Option<(f64, f64)>,
    /// The side that was scrolled to follow the other last frame: its move this frame is
    /// that, kept inside its text, not the user's.
    following: Option<Side>,
}

/// Pairs of lines (left, right) that stand at the same place, in order on both sides: the
/// start and end of each difference, the place a part on one side only would go on the
/// other, and both starts and ends (DIFF-46). Between two, a side moves by the same share of
/// its own lines.
#[derive(Debug, Default, PartialEq)]
struct Anchors(Vec<(f64, f64)>);

impl Anchors {
    fn new(result: &Comparison, left: &Document, right: &Document) -> Self {
        let line = |d: &Document, at: usize| d.line_of(at as u64) as f64;
        // Where an end stands: when only blanks follow it on its line, at the start of the
        // next, where a part on the other side starts.
        let end = |d: &Document, at: usize| {
            let rest = d.src.get(at..).unwrap_or_default();
            let blank = rest
                .iter()
                .take(BLANK_SCAN)
                .position(|&b| b == b'\n')
                .is_some_and(|n| rest[..n].iter().all(u8::is_ascii_whitespace));
            line(d, at) + if blank { 1.0 } else { 0.0 }
        };
        let mut pairs = vec![(0.0, 0.0)];
        for d in &result.differences {
            let place = |d2: &Document| d.place.map(|p| end(d2, p.at));
            let (l, r) = match (&d.left, &d.right) {
                (Some(l), Some(r)) => (
                    (line(left, l.start), end(left, l.end)),
                    (line(right, r.start), end(right, r.end)),
                ),
                // The other side stands still while the part passes.
                (Some(l), None) => {
                    let Some(p) = place(right) else { continue };
                    ((line(left, l.start), end(left, l.end)), (p, p))
                }
                (None, Some(r)) => {
                    let Some(p) = place(left) else { continue };
                    ((p, p), (line(right, r.start), end(right, r.end)))
                }
                (None, None) => continue,
            };
            pairs.push((l.0, r.0));
            pairs.push((l.1, r.1));
        }
        pairs.push((left.line_count() as f64, right.line_count() as f64));
        // In order on both sides: one out of order on the right is left out.
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut kept: Vec<(f64, f64)> = Vec::with_capacity(pairs.len());
        for p in pairs {
            if kept.last().is_none_or(|k| p.1 >= k.1) {
                kept.push(p);
            }
        }
        Self(kept)
    }

    /// Where the other side is when the side `from` is at `at`: between the two anchors
    /// around it, by the same share. A binary search, nothing that grows with the file
    /// (DIFF-47).
    fn across(&self, from: Side, at: f64) -> f64 {
        let left = from == Side::Left;
        let this = |p: &(f64, f64)| if left { p.0 } else { p.1 };
        let that = |p: &(f64, f64)| if left { p.1 } else { p.0 };
        let a = &self.0;
        let i = a.partition_point(|p| this(p) <= at);
        match (i.checked_sub(1).map(|j| &a[j]), a.get(i)) {
            (Some(lo), Some(hi)) if this(hi) > this(lo) => {
                let share = (at - this(lo)) / (this(hi) - this(lo));
                that(lo) + share * (that(hi) - that(lo))
            }
            (Some(lo), _) => that(lo),
            (None, Some(hi)) => that(hi),
            (None, None) => at,
        }
    }
}

/// What comparing again gives.
struct Again {
    result: Comparison,
    /// The sides read anew from their tabs, each with the tab's revision it was read at.
    documents: Vec<(Side, Box<Document>, u64)>,
}

/// What the user asked of the view this frame.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    None,
    Close,
    /// Take the chosen difference into the document on this side (DIFF-15, DIFF-45).
    Take(Side),
    /// Take every difference into the document on this side, as one step (DIFF-18).
    TakeAll(Side),
}

/// Where one side's text comes from.
pub enum Input {
    /// A document's text as it is now.
    Bytes(Arc<Vec<u8>>, DocKind),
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
            Input::Bytes(bytes, kind) => Ok(Document::from_utf8_as(kind, bytes.as_ref().clone())),
            Input::File(path) => {
                Document::open(&path).map_err(|e| format!("{}: {e}", path.display()))
            }
            Input::Revision { file, id, path } => {
                let kind = DocKind::of_path(std::path::Path::new(&path));
                file.at(&id, Some(&path))
                    .map(|bytes| Document::from_bytes_as(kind, bytes))
                    .map_err(git)
            }
            Input::Staged(file) => {
                let kind = DocKind::of_path(std::path::Path::new(file.path()));
                file.staged()
                    .map(|bytes| Document::from_bytes_as(kind, bytes))
                    .map_err(git)
            }
        }
    }
}

/// Starts comparing `left` with `right`, each with the name the view shows for it (DIFF-8,
/// DIFF-12). `target` says which of them is the tab's document; `also`, the other side's
/// tab when both are open tabs (DIFF-44).
pub fn start(
    ctx: &egui::Context,
    (left_name, left): (String, Input),
    (right_name, right): (String, Input),
    target: Target,
    also: Option<Target>,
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
            r.and_then(|right| {
                // Two documents of different kinds are not compared (DATA-18).
                xml_atlas_engine::diff::comparable(&left, &right).map_err(|e| e.to_string())?;
                let result = compare(&left, &right, &DiffOptions::default());
                Ok(Built {
                    left,
                    right,
                    result,
                })
            })
        });
        let _ = tx.send(built);
        ctx.request_repaint();
    });
    State::Running(Running {
        rx,
        left_name,
        right_name,
        target,
        also,
    })
}

impl State {
    /// The tab the comparison belongs to: the view shows while it is the active one, and
    /// closes with it (DIFF-8).
    pub fn tab(&self) -> egui::Id {
        match self {
            State::Running(run) => run.target.tab,
            State::Shown(c) => c.target.tab,
            State::Failed { tab, .. } => *tab,
        }
    }

    /// The tabs whose text it compares (DIFF-44): one, or both sides'.
    pub fn tabs(&self) -> Vec<egui::Id> {
        match self {
            State::Running(run) => [Some(run.target), run.also]
                .into_iter()
                .flatten()
                .map(|t| t.tab)
                .collect(),
            State::Shown(c) => c.tabs().collect(),
            State::Failed { tab, .. } => vec![*tab],
        }
    }

    /// The names of the left side and the right one.
    pub fn names(&self) -> Option<(&str, &str)> {
        match self {
            State::Running(run) => Some((&run.left_name, &run.right_name)),
            State::Shown(c) => Some((&c.left_name, &c.right_name)),
            State::Failed { .. } => None,
        }
    }

    /// Takes the result when the thread is done.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let State::Running(run) = self else { return };
        match run.rx.try_recv() {
            Ok(Ok(built)) => {
                let (l, r) = (
                    std::mem::take(&mut run.left_name),
                    std::mem::take(&mut run.right_name),
                );
                let mut c = Compare::new(built, l, r, run.target);
                c.also = run.also;
                *self = State::Shown(Box::new(c));
            }
            Ok(Err(why)) => {
                *self = State::Failed {
                    tab: run.target.tab,
                    why,
                }
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100))
            }
            Err(TryRecvError::Disconnected) => {
                *self = State::Failed {
                    tab: run.target.tab,
                    why: "the comparison stopped".into(),
                }
            }
        }
    }
}

impl Compare {
    fn new(built: Built, left_name: String, right_name: String, target: Target) -> Self {
        let (lm, rm) = (marks(&built.result, true), marks(&built.result, false));
        let side = |doc: Document, name: &str, marks: Vec<Mark>| {
            // Its own ids: egui keeps the trees' scrolling under them (DIFF-9).
            let mut open = Open::new(doc, crate::app::fresh_id(name));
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
            target,
            also: None,
            then_select: None,
            reveal: false,
            options: DiffOptions::default(),
            pending: None,
            anchors: Anchors::default(),
            last: None,
            following: None,
        }
        .with_anchors()
    }

    /// The anchors of the comparison as it is now.
    fn with_anchors(mut self) -> Self {
        self.anchors = Anchors::new(&self.result, &self.left.doc, &self.right.doc);
        self
    }

    /// The tabs' documents, as `doc` finds them by their id, are as they are now: a side
    /// whose text is not the one compared is read and compared again (DIFF-19, DIFF-44).
    /// Call every frame; it costs nothing while nothing changed.
    pub fn follow<'a>(
        &mut self,
        ctx: &egui::Context,
        doc: impl Fn(egui::Id) -> Option<&'a Document>,
    ) {
        if self.pending.is_some() {
            return;
        }
        let texts: Vec<_> = [Some(self.target), self.also]
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let d = doc(t.tab).filter(|d| d.revision() != t.revision)?;
                Some((t.side, Arc::clone(&d.src), d.revision()))
            })
            .collect();
        if !texts.is_empty() {
            self.compare_again(ctx, texts);
        }
    }

    /// The tabs this comparison holds the text of: the target's and, for two tabs, the
    /// other one's.
    pub fn tabs(&self) -> impl Iterator<Item = egui::Id> {
        [Some(self.target), self.also]
            .into_iter()
            .flatten()
            .map(|t| t.tab)
    }

    /// The tab on `side` that takes change, if that side is one: the target, or for two
    /// tabs either (DIFF-15, DIFF-45).
    pub fn target_on(&self, side: Side) -> Option<Target> {
        [Some(self.target), self.also]
            .into_iter()
            .flatten()
            .find(|t| t.side == side)
    }

    /// The edit for the document on side `into` that takes the chosen difference, or all of
    /// them, from the other side (DIFF-16 to DIFF-18, DIFF-45). It fits the text of that
    /// side's [`Target::revision`].
    pub fn take(&self, all: bool, into: Side) -> Result<Edit, MergeError> {
        let (left, right) = (&self.left.doc, &self.right.doc);
        match (all, self.selected) {
            (true, _) => merge::take_all(left, right, &self.result, into),
            (false, Some(i)) => merge::take(left, right, &self.result, into, i),
            (false, None) => Err(MergeError::Nothing),
        }
    }

    /// A take was applied to the tab on side `into`: the next difference is chosen once the
    /// view has compared that tab again (DIFF-19). The taken one is gone then, so the next
    /// has its number.
    pub fn taken(&mut self, all: bool, into: Side) {
        self.then_select = if all {
            None
        } else {
            self.selected.map(|i| (i, into))
        };
    }

    /// Why the chosen difference, or all of them, cannot be taken now, in the window's
    /// language; `None` when the button is on.
    fn why_not(&self, lang: Lang, all: bool) -> Option<String> {
        let error = |e: MergeError| crate::engine_words::merge_error(lang, &e);
        if self.left.doc.kind.is_data() {
            // Taking a difference and merging are for XML in step 1 (DATA-22).
            Some(lang.why_xml_only().to_owned())
        } else if self.pending.is_some() {
            Some(lang.compare_again().to_owned())
        } else if self.result.left_error.is_some() {
            Some(error(MergeError::NotWellFormed(Side::Left)))
        } else if self.result.right_error.is_some() {
            Some(error(MergeError::NotWellFormed(Side::Right)))
        } else if all && self.result.truncated {
            Some(error(MergeError::Truncated))
        } else if self.result.differences.is_empty() {
            Some(error(MergeError::Nothing))
        } else if !all && self.selected.is_none() {
            Some(lang.compare_choose_first().to_owned())
        } else {
            None
        }
    }

    /// The name of the side `side`.
    fn name(&self, side: Side) -> &str {
        match side {
            Side::Left => &self.left_name,
            Side::Right => &self.right_name,
        }
    }

    /// Compares again on a thread, with the options as they are now (DIFF-4) and with the
    /// tabs' new `texts`, each for its side, at a revision; the old result stays until the
    /// new one is there.
    fn compare_again(&mut self, ctx: &egui::Context, texts: Vec<(Side, Arc<Vec<u8>>, u64)>) {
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
        let kind = self.left.doc.kind;
        let data = kind
            .is_data()
            .then(|| (self.left.doc.copy_unnamed(), self.right.doc.copy_unnamed()));
        std::thread::spawn(move || {
            let documents: Vec<_> = texts
                .into_iter()
                .map(|(side, text, revision)| {
                    let doc = Document::from_utf8_as(kind, text.as_ref().clone());
                    (side, Box::new(doc), revision)
                })
                .collect();
            let new = |side| {
                documents
                    .iter()
                    .find(|(s, ..)| *s == side)
                    .map(|(_, d, _)| (&d.src, &d.index))
            };
            let (ls, li) = new(Side::Left).unwrap_or((&ls, &li));
            let (rs, ri) = new(Side::Right).unwrap_or((&rs, &ri));
            let result = match &data {
                // The values are compared from the documents themselves (DATA-19, DATA-23).
                Some((l, r)) => {
                    fn pick<'a>(
                        documents: &'a [(Side, Box<Document>, u64)],
                        side: Side,
                        old: &'a Document,
                    ) -> &'a Document {
                        documents
                            .iter()
                            .find(|(s, ..)| *s == side)
                            .map_or(old, |(_, d, _)| &**d)
                    }
                    compare(
                        pick(&documents, Side::Left, l),
                        pick(&documents, Side::Right, r),
                        &options,
                    )
                }
                None => compare_indexed(ls, li, rs, ri, &options),
            };
            let _ = tx.send(Again { result, documents });
            ctx.request_repaint();
        });
        self.pending = Some(rx);
    }

    /// Takes the new comparison when the thread is done.
    fn poll_again(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(Again { result, documents }) => {
                self.pending = None;
                // A take is followed by its tab changing (DIFF-19).
                let into = self.then_select.map(|(_, side)| side);
                let followed = documents.iter().any(|(side, ..)| Some(*side) == into);
                for (side, fresh, revision) in documents {
                    let open = match side {
                        Side::Left => &mut self.left,
                        Side::Right => &mut self.right,
                    };
                    // As for a file read again: what is expanded and scrolled to stays.
                    open.refresh(|doc| {
                        doc.reload_from(*fresh);
                        true
                    });
                    for t in [Some(&mut self.target), self.also.as_mut()]
                        .into_iter()
                        .flatten()
                    {
                        if t.side == side {
                            t.revision = revision;
                        }
                    }
                }
                self.left.diff_marks = marks(&result, true);
                self.right.diff_marks = marks(&result, false);
                self.result = result;
                self.anchors = Anchors::new(&self.result, &self.left.doc, &self.right.doc);
                self.selected = None;
                self.left.mark = None;
                self.right.mark = None;
                // The tab may have changed again meanwhile: the next frame follows.
                ctx.request_repaint();
                if followed && let Some((i, _)) = self.then_select.take() {
                    let n = self.result.differences.len();
                    // After the last one comes the first, as for Next.
                    self.select(if i < n { i } else { 0 });
                }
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
            // A part that is only on the other side has nothing to mark here; the side goes
            // to where it would be, after the sibling before it (DIFF-9).
            open.mark = range.as_ref().map(|r| r.start as u64..r.end as u64);
            let at = match (range, d.place) {
                (Some(r), _) => r.start,
                (None, Some(place)) => place.at.saturating_sub(1),
                (None, None) => continue,
            };
            open.text.scroll_to = Some(at as u64);
            reveal_in_tree(open, at as u64);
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

/// The side across from `side`.
fn other(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

/// A name as the button shows it: its start, with `…` for the rest.
fn shortened(name: &str) -> String {
    match name.char_indices().nth(NAME_ON_BUTTON) {
        Some((at, _)) => format!("{}…", &name[..at]),
        None => name.to_owned(),
    }
}

/// The parts of one side that differ, for the text view and the tree (DIFF-10).
pub(crate) fn marks(result: &Comparison, left: bool) -> Vec<Mark> {
    let mut marks: Vec<Mark> = result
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
        .collect();
    // The tree looks for a row's marks by where they start; the differences of JSON are in
    // the order of the left document, so the right side's can be out of order.
    marks.sort_by_key(|m| (m.range.start, std::cmp::Reverse(m.range.end)));
    marks
}

/// Opens the tree up to the element that holds the byte `at` and scrolls to it.
fn reveal_in_tree(open: &mut Open, at: u64) {
    let index = &open.doc.index;
    let node = index.innermost_at(at);
    if node == ROOT || node == NONE {
        return;
    }
    let kind = index.node(node).kind;
    let element = if kind == NodeKind::Element || kind.is_value() {
        node
    } else {
        index.node(node).parent
    };
    if element != ROOT && element != NONE {
        open.tree.reveal(&open.doc, element);
    }
}

/// Draws the view in the place of the document's own views. `font` and `wrap` are the text
/// view's, as the settings have them; `together` is *Scroll together* (DIFF-46).
pub fn show(
    ui: &mut Ui,
    state: &mut State,
    lang: Lang,
    format: &FormatOptions,
    wrap: bool,
    font: &egui::FontId,
    together: &mut bool,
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
        State::Failed { why, .. } => {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.label(lang.compare_failed(why));
                if ui.button(lang.compare_close()).clicked() {
                    request = Request::Close;
                }
            });
        }
        State::Shown(c) => request = shown(ui, c, lang, format, wrap, font, together),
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
    together: &mut bool,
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
            // Take from the other side, and Take all (DIFF-15, DIFF-22): no keys. Into each
            // side that is a tab, so both ways for two tabs (DIFF-45).
            let two = c.also.is_some();
            for to in [Side::Left, Side::Right] {
                if c.target_on(to).is_none() {
                    continue;
                }
                if two {
                    ui.separator();
                }
                let source = c.name(other(to));
                let (take_tip, all_label, all_tip) = if two {
                    let into = c.name(to);
                    (
                        lang.compare_take_into_tip(into, source),
                        lang.compare_take_all_from(&shortened(source)),
                        lang.compare_take_all_into_tip(into, source),
                    )
                } else {
                    (
                        lang.compare_take_tip(source),
                        lang.compare_take_all().to_owned(),
                        lang.compare_take_all_tip(source),
                    )
                };
                // The arrows point to the side that takes.
                for (all, icon, label, tip, asked) in [
                    (
                        false,
                        Tool::Take(to),
                        lang.compare_take(&shortened(source)),
                        take_tip,
                        Request::Take(to),
                    ),
                    (
                        true,
                        Tool::TakeAll(to),
                        all_label,
                        all_tip,
                        Request::TakeAll(to),
                    ),
                ] {
                    let why = c.why_not(lang, all);
                    let mut button =
                        tool_icons::labelled(ui, why.is_none(), icon, &label).on_hover_text(tip);
                    if let Some(why) = why {
                        button = button.on_disabled_hover_text(why);
                    }
                    if button.clicked() {
                        request = asked;
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(lang.compare_close()).clicked() {
                    request = Request::Close;
                }
            });
        });
        // What is listed and what is left out, on a line of their own.
        ui.horizontal_wrapped(|ui| {
            let n = c.result.differences.len();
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
                c.compare_again(ui.ctx(), Vec::new());
            }
            ui.separator();
            ui.checkbox(together, lang.compare_scroll_together())
                .on_hover_text(lang.compare_scroll_together_tip());
            if c.pending.is_some() {
                ui.spinner();
                ui.label(RichText::new(lang.compare_again()).weak());
            }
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
                    if crate::zebra::row(ui, i, row_h, &text, c.selected == Some(i)).clicked() {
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
            // The side whose tree was clicked, for the other tree to follow (DIFF-46).
            let mut tree_clicked = None;
            ui.columns(2, |cols| {
                let [left, right] = cols else { return };
                for (ui, side, name, open) in [
                    (left, Side::Left, &c.left_name, &mut c.left),
                    (right, Side::Right, &c.right_name, &mut c.right),
                ] {
                    // Which side a take changes, and which is only read (DIFF-15); two tabs
                    // both take change, and each is named by its tab (DIFF-45).
                    let title = if c.also.is_some() {
                        name.clone()
                    } else if side == c.target.side {
                        lang.compare_side_document(name)
                    } else {
                        lang.compare_side_source(name)
                    };
                    ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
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
                                    lang: open.lang,
                                },
                                None,
                            );
                            if let Some(id) = clicks.toggle {
                                open.tree.toggle(&open.doc, id);
                            }
                            if let Some(row) = clicks.clicked {
                                crate::tree::select_row(open, row);
                                tree_clicked = Some(side);
                            }
                        });
                    ui.push_id(open.id, |ui| {
                        crate::text_view::show(ui, open, format, wrap, font)
                    });
                }
            });
            if *together {
                if let Some(side) = tree_clicked {
                    c.follow_tree(side);
                }
                c.scroll_together(ui.ctx());
            } else {
                c.last = None;
            }
        });
    request
}

impl Compare {
    /// Selects in the other tree the match of what was selected on `side`, where there is
    /// one (DIFF-46); its text goes there too.
    fn follow_tree(&mut self, side: Side) {
        let this = match side {
            Side::Left => &self.left,
            Side::Right => &self.right,
        };
        let Some(selected) = this.selected else {
            return;
        };
        let (l, r) = (&self.left.doc, &self.right.doc);
        let Some(found) = diff::counterpart_in(&self.result, l, r, side, selected) else {
            return;
        };
        match side {
            Side::Left => self.right.select(found),
            Side::Right => self.left.select(found),
        }
    }

    /// After both texts are drawn: when one was scrolled, by the wheel, its bar or keys, the
    /// other goes to the same place (DIFF-46). Jumps that move both, such as choosing a
    /// difference (DIFF-9), are left as they are.
    fn scroll_together(&mut self, ctx: &egui::Context) {
        let now = (
            crate::text_view::position(&mut self.left),
            crate::text_view::position(&mut self.right),
        );
        let following = self.following.take();
        let moved =
            |side: Side, then: f64, now: f64| following != Some(side) && (then - now).abs() > MOVED;
        let Some(last) = self.last else {
            self.last = Some(now);
            return;
        };
        let lead = match (
            moved(Side::Left, last.0, now.0),
            moved(Side::Right, last.1, now.1),
        ) {
            (true, false) => Some(Side::Left),
            (false, true) => Some(Side::Right),
            _ => None,
        };
        let mut now = now;
        if let Some(lead) = lead {
            let (at, follower) = match lead {
                Side::Left => (now.0, &mut self.right),
                Side::Right => (now.1, &mut self.left),
            };
            let there = self.anchors.across(lead, at);
            crate::text_view::set_position(follower, there);
            let there = crate::text_view::position(follower);
            match lead {
                Side::Left => now.1 = there,
                Side::Right => now.0 = there,
            }
            self.following = Some(other(lead));
            // The follower is drawn where it now is on the next frame.
            ctx.request_repaint();
        }
        self.last = Some(now);
    }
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

    fn json_compared(left: &str, right: &str) -> Compare {
        let side = |s: &str| Document::from_bytes_as(DocKind::Json, s.as_bytes().to_vec());
        let (left, right) = (side(left), side(right));
        let result = compare(&left, &right, &DiffOptions::default());
        Compare::new(
            Built {
                left,
                right,
                result,
            },
            "a.json".into(),
            "b.json".into(),
            target(),
        )
    }

    /// DATA-21: F8 steps through the differences of two JSON documents, each side marks its
    /// own part, the trees open up to it and mark their rows, and a container that holds a
    /// difference is marked as changed.
    #[test]
    fn stepping_through_json_marks_texts_and_trees() {
        let left = r#"{"a": 1, "list": [{"id": 1}, {"id": 2}], "gone": true}"#;
        let right = r#"{"a": 1, "list": [{"id": 1}, {"id": 9}], "new": null}"#;
        let mut c = json_compared(left, right);
        let lines: Vec<_> = c.result.differences.iter().map(|d| d.to_string()).collect();
        assert_eq!(
            lines,
            [
                r#"~ $.list[1].id: "2" -> "9""#,
                r#"+ $.new: "null""#,
                r#"- $.gone: "true""#
            ]
        );
        c.step(1);
        let d = &c.result.differences[0];
        let (l, r) = (d.left.clone().unwrap(), d.right.clone().unwrap());
        assert_eq!(c.left.mark, Some(l.start as u64..l.end as u64));
        assert_eq!(c.right.mark, Some(r.start as u64..r.end as u64));
        // The tree is open up to the changed member, on both sides.
        for open in [&c.left, &c.right] {
            let at = open
                .doc
                .index
                .innermost_at(open.mark.clone().unwrap().start);
            assert!(open.tree.expanded_ids().count() >= 2, "{at}");
        }
        // The marks are in order for the tree to look them up, on each side.
        for open in [&c.left, &c.right] {
            let starts: Vec<_> = open.diff_marks.iter().map(|m| m.range.start).collect();
            assert!(starts.windows(2).all(|w| w[0] <= w[1]), "{starts:?}");
        }
        let (lm, rm) = (&c.left.diff_marks, &c.right.diff_marks);
        assert_eq!(
            lm.iter().map(|m| m.change).collect::<Vec<_>>(),
            [Change::Changed, Change::Removed]
        );
        assert_eq!(
            rm.iter().map(|m| m.change).collect::<Vec<_>>(),
            [Change::Changed, Change::Added]
        );
    }

    /// DIFF-46 for JSON: selecting a value on one side selects its match on the other.
    #[test]
    fn a_json_selection_follows_to_the_other_tree() {
        let mut c = json_compared(r#"{"p": [1, 2, 3]}"#, r#"{"p": [0, 1, 2, 3]}"#);
        let three = |open: &Open| {
            let at = open.doc.src.iter().position(|&b| b == b'3').unwrap() as u64;
            open.doc.index.innermost_at(at)
        };
        let left_three = three(&c.left);
        c.left.select(left_three);
        c.follow_tree(Side::Left);
        assert_eq!(c.right.selected, Some(three(&c.right)));
    }

    /// DATA-22: taking a difference is for XML; the reason says so, and the buttons are off.
    #[test]
    fn taking_is_off_for_json() {
        let mut c = json_compared("[1]", "[2]");
        c.step(1);
        for all in [false, true] {
            assert_eq!(
                c.why_not(Lang::En, all).as_deref(),
                Some(Lang::En.why_xml_only())
            );
        }
    }

    /// DATA-19, DIFF-19: typing in a side compares again, from the values.
    #[test]
    fn json_is_compared_again_after_typing() {
        let mut c = json_compared(r#"{"a": 1}"#, r#"{"a": 2}"#);
        assert_eq!(c.result.differences.len(), 1);
        let ctx = egui::Context::default();
        c.compare_again(
            &ctx,
            vec![(Side::Right, Arc::new(br#"{"a": 1}"#.to_vec()), 1)],
        );
        for _ in 0..500 {
            c.poll_again(&ctx);
            if c.pending.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(c.pending.is_none());
        assert!(c.result.is_equal());
        assert!(c.right.diff_marks.is_empty());
    }

    /// DATA-23: two TOML documents in the compare view: F8 marks both sides, a selection
    /// finds its match in another layout, taking is off, and typing compares again.
    #[test]
    fn toml_is_compared_in_the_view() {
        let side = |s: &str| Document::from_bytes_as(DocKind::Toml, s.as_bytes().to_vec());
        let left = side("# a\r\n[server]\r\nport = 80\r\nname = \"é\"\r\n");
        let right = side("server.name = 'é'\r\nserver.port = 81\r\n");
        let result = compare(&left, &right, &DiffOptions::default());
        let built = Built {
            left,
            right,
            result,
        };
        let mut c = Compare::new(built, "a.toml".into(), "b.toml".into(), target());
        let lines: Vec<_> = c.result.differences.iter().map(|d| d.to_string()).collect();
        assert_eq!(lines, [r#"~ server.port: "80" -> "81""#]);
        c.step(1);
        let marked = |open: &Open| {
            let mark = open.mark.clone().expect("a mark");
            open.doc.src[mark.start as usize..mark.end as usize].to_vec()
        };
        assert_eq!(marked(&c.left), b"port = 80");
        assert_eq!(marked(&c.right), b"server.port = 81");
        let line = |open: &Open, text: &str| {
            let at = open
                .doc
                .src
                .windows(text.len())
                .position(|w| w == text.as_bytes());
            open.doc.index.innermost_at(at.expect("the line") as u64)
        };
        let name = line(&c.left, "name");
        c.left.select(name);
        c.follow_tree(Side::Left);
        assert_eq!(c.right.selected, Some(line(&c.right, "server.name")));
        assert_eq!(
            c.why_not(Lang::En, false).as_deref(),
            Some(Lang::En.why_xml_only())
        );
        let ctx = egui::Context::default();
        let same = b"[server]\nport = 80\nname = '\xc3\xa9'\n".to_vec();
        c.compare_again(&ctx, vec![(Side::Right, Arc::new(same), 1)]);
        for _ in 0..500 {
            c.poll_again(&ctx);
            if c.pending.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(c.pending.is_none() && c.result.is_equal());
    }

    /// DATA-18: a JSON document and an XML one are not compared.
    #[test]
    fn a_json_and_an_xml_document_are_refused() {
        let ctx = egui::Context::default();
        let mut state = start(
            &ctx,
            (
                "a.json".into(),
                Input::Bytes(Arc::new(b"{}".to_vec()), DocKind::Json),
            ),
            (
                "b.xml".into(),
                Input::Bytes(Arc::new(b"<b/>".to_vec()), DocKind::Xml),
            ),
            target(),
            None,
        );
        for _ in 0..500 {
            state.poll(&ctx);
            if !matches!(state, State::Running(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let State::Failed { why, .. } = &state else {
            panic!("compared");
        };
        assert!(why.contains("different kinds"), "{why}");
    }

    /// The left side is a tab's document, as for Compare with….
    fn target() -> Target {
        Target {
            tab: egui::Id::unique("tab"),
            side: Side::Left,
            revision: 0,
        }
    }

    fn compared(left: &str, right: &str) -> Compare {
        Compare::new(built(left, right), "a.xml".into(), "b.xml".into(), target())
    }

    fn sample() -> Compare {
        // Non-ASCII text, a byte order mark and CRLF on the left; the right is laid out
        // differently and differs in three places.
        let left = "\u{feff}<r id=\"1\">\r\n  <t>Größe</t>\r\n  <u/>\r\n</r>\r\n";
        let right = "<r id='2'><t>Grösse</t></r>";
        compared(left, right)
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
                    &mut true,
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
            (
                "a.xml".into(),
                Input::Bytes(Arc::new(b"<a/>".to_vec()), DocKind::Xml),
            ),
            ("b.xml".into(), Input::File(missing)),
            target(),
            None,
        );
        for _ in 0..500 {
            state.poll(&ctx);
            if !matches!(state, State::Running(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let State::Failed { why, .. } = &state else {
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
            ("a.xml".into(), Input::Bytes(left, DocKind::Xml)),
            ("b.xml".into(), Input::File(path)),
            target(),
            None,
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
        let mut c = compared(left, right);
        assert_eq!(c.result.differences.len(), 3);
        c.step(1);
        let ctx = egui::Context::default();
        c.options.ignore_comments = true;
        c.options.ignore_processing_instructions = true;
        c.compare_again(&ctx, Vec::new());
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
        let mut c = compared(left, right);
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
                    &mut true,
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
            (
                "a.xml".into(),
                Input::Bytes(Arc::new(tab.src.to_vec()), DocKind::Xml),
            ),
            ("b.xml".into(), Input::File(path)),
            target(),
            None,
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

    /// Orders 1 to 8599, on the right with one more, `id="99999"`, after order 17: one
    /// difference, a part that is only on the right.
    fn one_order_more() -> (String, String) {
        let order = |i: usize| {
            format!("  <order id=\"{i}\">\r\n    <name>Größe {i}</name>\r\n  </order>\r\n")
        };
        let mut left = String::from("\u{feff}<?xml version=\"1.0\"?>\r\n<orders>\r\n");
        let mut right = left.clone();
        for i in 1..8600 {
            if i == 18 {
                right.push_str(&order(99999));
            }
            left.push_str(&order(i));
            right.push_str(&order(i));
        }
        left.push_str("</orders>\r\n");
        right.push_str("</orders>\r\n");
        (left, right)
    }

    /// Three frames of the view; the texts of the last with where they are.
    fn draw(ctx: &egui::Context, state: &mut State) -> Vec<(egui::Rect, String)> {
        draw_with(ctx, state, &mut true, false)
    }

    /// [`draw`] with *Scroll together* as `together` (DIFF-46).
    fn draw_with(
        ctx: &egui::Context,
        state: &mut State,
        together: &mut bool,
        wrap: bool,
    ) -> Vec<(egui::Rect, String)> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
        let mut texts = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let font = egui::FontId::monospace(13.0);
                show(
                    ui,
                    state,
                    Lang::En,
                    &FormatOptions::default(),
                    wrap,
                    &font,
                    together,
                );
            });
            out.textures_delta.clear();
            texts = out
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => Some((
                        t.galley.rect.translate(t.pos.to_vec2()),
                        t.galley.text().to_owned(),
                    )),
                    _ => None,
                })
                .collect();
        }
        texts
    }

    /// Whether `part` is drawn on the `left` or the right side, right of the list.
    fn on_side(texts: &[(egui::Rect, String)], left: bool, part: &str) -> bool {
        texts
            .iter()
            .any(|(r, t)| (r.center().x < 640.0) == left && r.left() > 304.0 && t.contains(part))
    }

    /// A new comparison of the same two documents starts with its trees and texts at the top,
    /// not where the one before was left: each view has ids of its own.
    #[test]
    fn a_new_comparison_starts_at_the_top() {
        let ctx = egui::Context::default();
        let (left, right) = one_order_more();
        let mut first = State::Shown(Box::new(compared(&left, &right)));
        draw(&ctx, &mut first);
        let State::Shown(c) = &mut first else {
            panic!()
        };
        c.step(1);
        let texts = draw(&ctx, &mut first);
        assert!(on_side(&texts, false, "id=\"99999\""), "{texts:?}");
        let mut again = State::Shown(Box::new(compared(&left, &right)));
        let texts = draw(&ctx, &mut again);
        for side in [true, false] {
            assert!(on_side(&texts, side, "id=\"1\""), "{side}: {texts:?}");
            assert!(!on_side(&texts, side, "id=\"99999\""), "{side}: {texts:?}");
        }
    }

    /// DIFF-9: a part that is only on one side brings the other side's tree and text to
    /// where it would go there, after the order before it.
    #[test]
    fn a_part_on_one_side_brings_the_other_to_its_place() {
        let ctx = egui::Context::default();
        let (left, right) = one_order_more();
        let mut state = State::Shown(Box::new(compared(&left, &right)));
        draw(&ctx, &mut state);
        let State::Shown(c) = &mut state else {
            panic!()
        };
        c.step(1);
        let texts = draw(&ctx, &mut state);
        assert!(on_side(&texts, false, "<order id=\"99999\">"), "{texts:?}");
        assert!(
            on_side(&texts, true, "<order id=\"17\">"),
            "the left text: {texts:?}"
        );
        assert!(
            on_side(&texts, true, "id=\"17\""),
            "the left tree: {texts:?}"
        );
        assert!(
            !on_side(&texts, true, "id=\"1\""),
            "still at the top: {texts:?}"
        );
        assert!(
            on_side(&texts, true, "This is not in this document"),
            "it still says so: {texts:?}"
        );
    }

    /// DIFF-46: the anchors of [`one_order_more`]. Order `i` starts on line `3i - 1` on both
    /// sides up to order 17 and three lines later on the right after it; while the right
    /// passes order 99999 the left stands still after order 17.
    #[test]
    fn anchors_hold_one_side_still_while_a_part_on_the_other_passes() {
        let (left, right) = one_order_more();
        let c = compared(&left, &right);
        let a = &c.anchors;
        for (l, r) in [
            (0.0, 0.0),
            (10.0, 10.0),
            (40.5, 40.5),
            (100.0, 103.0),
            (25000.0, 25003.0),
        ] {
            assert!(
                (a.across(Side::Left, l) - r).abs() < 0.01,
                "{l}: {}",
                a.across(Side::Left, l)
            );
            assert!(
                (a.across(Side::Right, r) - l).abs() < 0.01,
                "{r}: {}",
                a.across(Side::Right, r)
            );
        }
        // Order 99999 is on lines 53 to 55 on the right; the left waits where it would go,
        // at the start of order 18.
        for r in [53.0, 54.0, 55.5] {
            assert_eq!(a.across(Side::Right, r), 53.0, "{r}");
        }
        // Past the end of either side, the other is at its end.
        let lines = |d: &Document| d.line_count() as f64;
        assert_eq!(a.across(Side::Left, 1e9), lines(&c.right.doc));
        assert_eq!(a.across(Side::Right, 1e9), lines(&c.left.doc));
        // Two equal documents scroll line by line.
        let same = compared("<a>\r\n<b>é</b>\r\n</a>\r\n", "<a>\r\n<b>é</b>\r\n</a>\r\n");
        assert_eq!(same.anchors.across(Side::Left, 1.5), 1.5);
    }

    /// DIFF-46: scrolling one text scrolls the other to the same place, from either side,
    /// past the order only the right has; with *Scroll together* off neither follows.
    #[test]
    fn scrolling_one_side_scrolls_the_other() {
        let ctx = egui::Context::default();
        let (left, right) = one_order_more();
        let mut state = State::Shown(Box::new(compared(&left, &right)));
        let mut together = true;
        draw_with(&ctx, &mut state, &mut together, false);
        let scroll = |state: &mut State, side: Side, top: usize| {
            let State::Shown(c) = state else { panic!() };
            let open = if side == Side::Left {
                &mut c.left
            } else {
                &mut c.right
            };
            open.text.scroll.top = top;
            open.text.scroll.px = 0.0;
        };
        let tops = |state: &State| {
            let State::Shown(c) = state else { panic!() };
            (c.left.text.scroll.top, c.right.text.scroll.top)
        };
        scroll(&mut state, Side::Left, 500);
        let texts = draw_with(&ctx, &mut state, &mut together, false);
        assert_eq!(tops(&state), (500, 503));
        assert!(
            on_side(&texts, false, "<name>Größe 167</name>"),
            "{texts:?}"
        );
        scroll(&mut state, Side::Right, 1003);
        draw_with(&ctx, &mut state, &mut together, false);
        assert_eq!(tops(&state), (1000, 1003));
        // Inside the order only the right has, the left waits at order 18, where it would go.
        scroll(&mut state, Side::Right, 54);
        draw_with(&ctx, &mut state, &mut together, false);
        assert_eq!(tops(&state), (53, 54));

        together = false;
        scroll(&mut state, Side::Left, 2000);
        draw_with(&ctx, &mut state, &mut together, false);
        assert_eq!(tops(&state), (2000, 54));
        // Turned on again, the next scroll follows; the one made while it was off does not.
        together = true;
        draw_with(&ctx, &mut state, &mut together, false);
        assert_eq!(tops(&state), (2000, 54));
        scroll(&mut state, Side::Left, 3000);
        draw_with(&ctx, &mut state, &mut together, false);
        assert_eq!(tops(&state), (3000, 3003));
    }

    /// DIFF-46: choosing an element in one tree chooses its counterpart in the other, past
    /// the order only the right has.
    #[test]
    fn the_other_tree_follows() {
        let (left, right) = one_order_more();
        let mut c = compared(&left, &right);
        let order = |doc: &Document, n: usize| {
            let orders = doc.index.root_element().unwrap();
            doc.index.children(orders).nth(n).unwrap()
        };
        let start = |doc: &Document, id| doc.line_of(doc.index.node(id).start);
        // The left's 18th order, `id="18"`, is the right's 19th.
        c.left.select(order(&c.left.doc, 17));
        c.follow_tree(Side::Left);
        let found = c.right.selected.unwrap();
        assert_eq!(found, order(&c.right.doc, 18));
        assert_eq!(start(&c.right.doc, found), 56);
        c.right.select(order(&c.right.doc, 30));
        c.follow_tree(Side::Right);
        assert_eq!(c.left.selected, Some(order(&c.left.doc, 29)));
        // The order only the right has has none: the left keeps what it had.
        c.right.select(order(&c.right.doc, 17));
        c.follow_tree(Side::Right);
        assert_eq!(c.left.selected, Some(order(&c.left.doc, 29)));
    }

    /// DIFF-46: with word wrap, a side that reaches its end is kept from going past it a frame
    /// later; that does not pull back the side that was scrolled. The right has 60 orders
    /// more at its end, which the left waits at its end for.
    #[test]
    fn the_end_of_one_side_does_not_pull_the_other_back() {
        let ctx = egui::Context::default();
        let order = |i: usize| {
            format!("  <order id=\"{i}\">\r\n    <name>Größe {i}</name>\r\n  </order>\r\n")
        };
        let mut left = String::from("\u{feff}<orders>\r\n");
        for i in 1..300 {
            left.push_str(&order(i));
        }
        let mut right = left.clone();
        for i in 300..360 {
            right.push_str(&order(i));
        }
        left.push_str("</orders>\r\n");
        right.push_str("</orders>\r\n");
        let mut state = State::Shown(Box::new(compared(&left, &right)));
        let mut together = true;
        draw_with(&ctx, &mut state, &mut together, true);
        let State::Shown(c) = &mut state else {
            panic!()
        };
        // Order 320 on the right; the left waits after its last order.
        c.right.text.scroll.top = 958;
        draw_with(&ctx, &mut state, &mut together, true);
        let State::Shown(c) = &state else { panic!() };
        assert_eq!(c.right.text.scroll.top, 958);
        let left_lines = c.left.doc.line_count();
        assert!(
            c.left.text.scroll.top + 10 < left_lines,
            "kept inside its text: {} of {left_lines}",
            c.left.text.scroll.top
        );
        assert!(
            c.left.text.scroll.top > left_lines - 60,
            "at its end: {} of {left_lines}",
            c.left.text.scroll.top
        );
    }

    /// DIFF-47: the frame of two 100 MiB files, the left scrolling a line a frame, with
    /// *Scroll together* on and off. The right has one order more in the middle.
    /// `cargo test --release -p xml-atlas scroll_together_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "measures; needs fixtures/orders.xml"]
    #[allow(clippy::print_stdout)]
    fn scroll_together_cost() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/orders.xml");
        let left = std::fs::read(path).expect("fixtures/orders.xml");
        let mut right = left.clone();
        let middle = right.len() / 2;
        let at = middle
            + right[middle..]
                .windows(8)
                .position(|w| w == b"</order>")
                .unwrap()
            + 8;
        right.splice(at..at, "\n  <order id=\"Größe\"/>".bytes());
        let (left, right) = (Document::from_bytes(left), Document::from_bytes(right));
        let result = compare(&left, &right, &DiffOptions::default());
        let built = Built {
            left,
            right,
            result,
        };
        assert_eq!(built.result.differences.len(), 1);
        let mut state = State::Shown(Box::new(Compare::new(
            built,
            "a.xml".into(),
            "b.xml".into(),
            target(),
        )));
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
        let font = egui::FontId::monospace(13.0);
        let frame = |state: &mut State, together: &mut bool| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let t = std::time::Instant::now();
            let mut out = ctx.run_ui(input, |ui| {
                show(
                    ui,
                    state,
                    Lang::En,
                    &FormatOptions::default(),
                    false,
                    &font,
                    together,
                );
            });
            let took = t.elapsed();
            out.textures_delta.clear();
            took
        };
        for mut together in [false, true] {
            let State::Shown(c) = &mut state else {
                panic!()
            };
            c.left.text.scroll.top = c.left.doc.line_count() / 2 - 50;
            for _ in 0..5 {
                frame(&mut state, &mut together);
            }
            let mut times: Vec<std::time::Duration> = (0..100)
                .map(|_| {
                    let State::Shown(c) = &mut state else {
                        panic!()
                    };
                    c.left.text.scroll.top += 1;
                    frame(&mut state, &mut together)
                })
                .collect();
            times.sort();
            let State::Shown(c) = &state else { panic!() };
            println!(
                "together {together}: median {:?}, max {:?}; tops {} and {}",
                times[times.len() / 2],
                times[times.len() - 1],
                c.left.text.scroll.top,
                c.right.text.scroll.top,
            );
        }
    }
}
