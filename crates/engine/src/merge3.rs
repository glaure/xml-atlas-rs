//! Merges two documents that were changed from one earlier version, the *base*, into a new
//! one (`docs/spec/diff.md`, DIFF-24 to DIFF-32; `docs/decisions.md`, D49).
//!
//! The result starts as *mine*. [`merge3`] walks the three trees together and lists every
//! change: those of one side, those both made alike, and the conflicts. [`ThreeWay::edit`]
//! then makes the edit for mine from the changes of *theirs* and the choices at the
//! conflicts, with the byte rules of a take ([`crate::merge`]). Nothing is written here.
//!
//! Without a base, [`merge2`] lists every difference between mine and theirs as a conflict:
//! nothing tells who changed what (DIFF-41).

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::ops::Range;

use xml_atlas_xml::{NodeId, NodeKind, ROOT, unescape};

use crate::command::{self, CommandError};
use crate::diff::{DiffOptions, Fingerprint, Item, Kind, Part, Place, Reader, pair_items_by};
use crate::merge::{self, MergeError};
use crate::{Document, Edit, StepName};

/// The attributes that say which record an element is, so that elements whose values differ
/// are never paired (DIFF-28).
const KEYS: [&[u8]; 2] = [b"xml:id", b"id"];

/// The positions of the base, mine and theirs in the arrays that hold one value for each.
const BASE: usize = 0;
const MINE: usize = 1;
const THEIRS: usize = 2;

/// One of the three documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Base,
    Mine,
    Theirs,
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Input::Base => "base",
            Input::Mine => "mine",
            Input::Theirs => "theirs",
        })
    }
}

/// Why there is no result. Nothing is changed.
#[derive(Debug, thiserror::Error)]
pub enum Merge3Error {
    #[error("The {0} document is not well-formed")]
    NotWellFormed(Input),
    /// A document is not the bytes that were merged.
    #[error("The documents have changed since they were merged")]
    Stale,
    #[error("The root elements do not have one name")]
    RootElement,
    #[error("The result would use the prefix {0} without declaring it")]
    UndeclaredPrefix(String),
    /// A safeguard: the result is checked before anyone gets it.
    #[error("The result would not be well-formed")]
    BadResult,
    #[error("Conflicts without a choice: {0}")]
    Unresolved(usize),
    #[error("Entry {0} does not offer this choice")]
    NotOffered(usize),
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error(transparent)]
    Take(#[from] MergeError),
}

/// How a conflict is resolved (DIFF-29, DIFF-30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The result keeps mine's bytes.
    Mine,
    Theirs,
    Base,
    /// For different additions at one place: both, in this order.
    BothMineFirst,
    BothTheirsFirst,
}

/// Why two changes cannot both be had (DIFF-27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// An attribute, text, comment or processing instruction both changed differently.
    Differs,
    /// An element both changed, whose pairing rests on its name alone: nothing in it is
    /// merged (DIFF-28).
    WholeElement,
    RemovedByMine,
    RemovedByTheirs,
    /// Different additions at one place.
    BothAdded,
    /// Theirs changed the XML declaration or the DOCTYPE (DIFF-31).
    Declaration,
    DocType,
    /// Without a base (DIFF-41): both have the part, and it differs.
    Unlike,
    OnlyInMine,
    OnlyInTheirs,
}

/// Whose change an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// In the result as it is in mine.
    Mine,
    /// Taken into the result.
    Theirs,
    /// Made by both into equal content: in the result once.
    Both,
    Conflict(Conflict),
}

/// One change, or one conflict.
#[derive(Debug)]
pub struct Entry {
    pub origin: Origin,
    /// What it is; `None` for several additions at one place, and for the declaration and
    /// the DOCTYPE.
    pub part: Option<Part>,
    /// Where, in XPath's words, as for a [`crate::diff::Difference`].
    pub path: String,
    /// The bytes of the part in each document, `None` where it is not there. For an
    /// attribute, the start tag of its element; for several additions, from the first to
    /// the last.
    pub base: Option<Range<usize>>,
    pub mine: Option<Range<usize>>,
    pub theirs: Option<Range<usize>>,
    action: Action,
}

impl Entry {
    /// What can be chosen: nothing for a change that is no conflict. In the order the window
    /// has the three files in, base, mine and theirs.
    pub fn choices(&self) -> &'static [Choice] {
        use Choice::*;
        match self.origin {
            Origin::Conflict(Conflict::BothAdded) => {
                &[Base, Mine, Theirs, BothMineFirst, BothTheirsFirst]
            }
            Origin::Conflict(Conflict::Declaration | Conflict::DocType) => &[Mine],
            Origin::Conflict(Conflict::Unlike | Conflict::OnlyInMine | Conflict::OnlyInTheirs) => {
                &[Mine, Theirs]
            }
            Origin::Conflict(_) => &[Base, Mine, Theirs],
            _ => &[],
        }
    }
}

impl fmt::Display for Entry {
    /// One line in English, as the CLI lists a conflict.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.origin {
            Origin::Mine => "changed by mine",
            Origin::Theirs => "changed by theirs",
            Origin::Both => "changed alike by both",
            Origin::Conflict(Conflict::Differs) => "changed by both",
            Origin::Conflict(Conflict::WholeElement) => {
                "changed by both, and only its name says that it is the same element"
            }
            Origin::Conflict(Conflict::RemovedByMine) => "removed by mine, changed by theirs",
            Origin::Conflict(Conflict::RemovedByTheirs) => "changed by mine, removed by theirs",
            Origin::Conflict(Conflict::BothAdded) => "both added something different here",
            Origin::Conflict(Conflict::Declaration) => "theirs changed the XML declaration",
            Origin::Conflict(Conflict::DocType) => "theirs changed the DOCTYPE",
            Origin::Conflict(Conflict::Unlike) => "mine and theirs differ",
            Origin::Conflict(Conflict::OnlyInMine) => "only in mine",
            Origin::Conflict(Conflict::OnlyInTheirs) => "only in theirs",
        };
        write!(f, "{}: {what}", self.path)
    }
}

/// A result, as [`ThreeWay::result`] makes it.
pub struct Merged {
    /// Not saved yet, with nothing to undo.
    pub document: Document,
    /// What made it from mine; `None` when it is mine as it is.
    pub edit: Option<Edit>,
}

/// The result of [`merge3`] or [`merge2`].
#[derive(Debug)]
pub struct ThreeWay {
    /// In the order of the documents.
    pub entries: Vec<Entry>,
    /// The elements of mine that something may be put into.
    parents: Vec<Parent>,
    fingerprints: [Fingerprint; 3],
}

impl ThreeWay {
    /// The conflicts, with their places in [`ThreeWay::entries`].
    pub fn conflicts(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| matches!(e.origin, Origin::Conflict(_)))
    }

    /// The edit that makes mine the result, with `choices` for the conflicts by their places
    /// in [`ThreeWay::entries`]; `None` when the result is mine as it is. As
    /// [`ThreeWay::result`], which makes the result too.
    pub fn edit(
        &self,
        base: &Document,
        mine: &Document,
        theirs: &Document,
        choices: &HashMap<usize, Choice>,
    ) -> Result<Option<Edit>, Merge3Error> {
        Ok(self.result(base, mine, theirs, choices)?.edit)
    }

    /// The result with `choices` for the conflicts: a document of its own that is not saved
    /// yet, with mine's encoding, and the edit that made it from mine. The documents are
    /// those that were merged; after [`merge2`], mine stands for the base. The result is checked to be well-formed and to declare the
    /// prefixes it uses (DIFF-32).
    pub fn result(
        &self,
        base: &Document,
        mine: &Document,
        theirs: &Document,
        choices: &HashMap<usize, Choice>,
    ) -> Result<Merged, Merge3Error> {
        let docs = [base, mine, theirs];
        for (doc, print) in docs.iter().zip(self.fingerprints) {
            if Fingerprint::of(&doc.src) != print {
                return Err(Merge3Error::Stale);
            }
        }
        for (&i, choice) in choices {
            if !self
                .entries
                .get(i)
                .is_some_and(|e| e.choices().contains(choice))
            {
                return Err(Merge3Error::NotOffered(i));
            }
        }
        let unresolved = self
            .conflicts()
            .filter(|(i, _)| !choices.contains_key(i))
            .count();
        if unresolved > 0 {
            return Err(Merge3Error::Unresolved(unresolved));
        }
        let ops = self.operations(choices);
        let mut document = mine.copy_unnamed();
        let mut edit = None;
        if !ops.is_empty() {
            let made = self.build(&docs, &ops)?;
            match document.apply(made.clone()) {
                Ok(()) => {
                    check_result(mine, &document)?;
                    edit = Some(made);
                }
                // Every choice leaves mine as it is.
                Err(crate::EditError::Empty) => {}
                Err(_) => return Err(Merge3Error::BadResult),
            }
            log::debug!("three-way merge: {} changes to mine", ops.len());
        }
        // It starts with nothing to undo, and with no file that holds it.
        document.history = crate::History::new();
        document.history.mark_unsaved();
        Ok(Merged { document, edit })
    }

    /// What is to be done to mine, in the order of the entries.
    fn operations(&self, choices: &HashMap<usize, Choice>) -> Vec<&Op> {
        let mut ops = Vec::new();
        for (i, entry) in self.entries.iter().enumerate() {
            match &entry.action {
                Action::Nothing => {}
                Action::Taken(taken) => ops.extend(taken),
                Action::Choose { theirs, base } => match choices.get(&i) {
                    Some(Choice::Theirs) => ops.extend(theirs),
                    Some(Choice::Base) => ops.extend(base),
                    _ => {}
                },
                Action::Added {
                    remove,
                    theirs,
                    after_mine,
                } => match choices.get(&i) {
                    Some(Choice::Theirs) => {
                        ops.extend(remove);
                        ops.extend(theirs);
                    }
                    Some(Choice::Base) => ops.extend(remove),
                    Some(Choice::BothTheirsFirst) => ops.extend(theirs),
                    Some(Choice::BothMineFirst) => ops.extend(after_mine),
                    _ => {}
                },
            }
        }
        ops
    }

    fn build(&self, docs: &[&Document; 3], ops: &[&Op]) -> Result<Edit, Merge3Error> {
        let mine = docs[MINE];
        // What goes, by parent: nothing is put after an item that is not there any more.
        let mut gone: HashMap<usize, BTreeSet<usize>> = HashMap::new();
        for op in ops {
            if let Op::Delete {
                parent, item: i, ..
            } = op
            {
                gone.entry(*parent).or_default().insert(*i);
            }
        }
        // For each parent that gets something, the last item that stays at or before each.
        let mut stays: HashMap<usize, Vec<Option<usize>>> = HashMap::new();
        let mut children: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
        let label = || StepName::Other(String::new());
        let mut parts = merge::Parts::new(StepName::Other("Three-way merge".into()));
        for op in ops {
            match op {
                Op::Delete { part, range, .. } => {
                    parts.add(merge::delete(mine, part, range)?.0, None);
                }
                Op::Replace {
                    part,
                    target,
                    from,
                    source,
                } => {
                    let s = docs[*from];
                    let edit = if *part == Part::Element {
                        merge::replace_element(mine, target, s, source)?
                    } else {
                        merge::replace(mine, s, part, target, source)?.0
                    };
                    parts.add(edit, None);
                }
                Op::Insert {
                    part,
                    from,
                    source,
                    parent,
                    after,
                    ..
                } => {
                    let items = &self.parents[*parent];
                    let stays = stays.entry(*parent).or_insert_with(|| {
                        let gone = gone.get(parent);
                        let mut last = None;
                        (0..items.ends.len())
                            .map(|i| {
                                if !gone.is_some_and(|g| g.contains(&i)) {
                                    last = Some(i);
                                }
                                last
                            })
                            .collect()
                    });
                    let after = after.and_then(|i| stays[i]);
                    let place = Place {
                        parent: items.node,
                        at: after.map_or(items.content_start, |i| items.ends[i]),
                    };
                    let s = docs[*from];
                    let (edit, open) = if *part == Part::Text {
                        let bytes = merge::normalized(mine, &s.src[source.clone()]);
                        merge::inline(mine, label(), &place, bytes)
                    } else {
                        let node = merge::node_at(s, source)?;
                        let kids = children
                            .entry(items.node)
                            .or_insert_with(|| mine.index.children(items.node).collect());
                        merge::lines_or_inline(mine, s, node, label(), &place, source, kids)
                    };
                    parts.add(edit, open);
                }
                Op::Attribute {
                    element,
                    name,
                    value,
                } => {
                    let edit = match value {
                        Some(v) => command::set_attribute(mine, *element, name, v)?,
                        None => command::remove_attribute(mine, *element, name)?,
                    };
                    parts.add(edit, None);
                }
            }
        }
        Ok(parts.finish(mine))
    }
}

/// Merges `mine` and `theirs`, both changed from `base` (DIFF-26 to DIFF-31). All three
/// have to be well-formed, and their root elements have to have one name.
pub fn merge3(
    base: &Document,
    mine: &Document,
    theirs: &Document,
) -> Result<ThreeWay, Merge3Error> {
    let docs = [base, mine, theirs];
    check_inputs(&docs, [Input::Base, Input::Mine, Input::Theirs])?;
    let options = DiffOptions::default();
    let readers = docs.map(|d| reader(d, &options));
    // Each document is read by one thread (D25).
    let (hashes, fingerprints) = std::thread::scope(|s| {
        let threads = [BASE, MINE, THEIRS].map(|k| {
            let reader = readers[k];
            s.spawn(move || read(reader))
        });
        let mut done = threads.map(|t| Some(t.join().expect("reading a document")));
        let mut take = |k: usize| done[k].take().expect("each once");
        let ((a, x), (b, y), (c, z)) = (take(BASE), take(MINE), take(THEIRS));
        ([a, b, c], [x, y, z])
    });
    let mut walk = Walk::new(readers, hashes, fingerprints);
    walk.prolog();
    walk.run();
    Ok(walk.out)
}

/// Merges `mine` and `theirs` without a base (DIFF-41): every difference is a conflict,
/// resolved with mine or theirs. The XML declaration and the DOCTYPE stay mine's, as the
/// comparison leaves them out (DIFF-2). [`ThreeWay::result`] takes mine for the base too.
pub fn merge2(mine: &Document, theirs: &Document) -> Result<ThreeWay, Merge3Error> {
    check_inputs(&[mine, theirs], [Input::Mine, Input::Theirs])?;
    let options = DiffOptions::default();
    let [m, t] = [mine, theirs].map(|d| reader(d, &options));
    let ((mine_hashes, mine_print), (theirs_hashes, theirs_print)) = std::thread::scope(|s| {
        let other = s.spawn(move || read(t));
        (read(m), other.join().expect("reading a document"))
    });
    // The walk with mine for the base finds what makes mine theirs, one change at a time.
    let mut walk = Walk::new(
        [m, m, t],
        [mine_hashes.clone(), mine_hashes, theirs_hashes],
        [mine_print, mine_print, theirs_print],
    );
    walk.run();
    let mut out = walk.out;
    for entry in &mut out.entries {
        // With mine for the base, every change is one of theirs.
        let Action::Taken(ops) = std::mem::replace(&mut entry.action, Action::Nothing) else {
            return Err(Merge3Error::BadResult);
        };
        entry.action = Action::Choose {
            theirs: ops,
            base: Vec::new(),
        };
        entry.base = None;
        entry.origin = Origin::Conflict(match (&entry.mine, &entry.theirs) {
            (_, None) => Conflict::OnlyInMine,
            (None, _) => Conflict::OnlyInTheirs,
            _ => Conflict::Unlike,
        });
    }
    Ok(out)
}

/// All are well-formed, with root elements of one name.
fn check_inputs<const N: usize>(
    docs: &[&Document; N],
    inputs: [Input; N],
) -> Result<(), Merge3Error> {
    for (doc, input) in docs.iter().zip(inputs) {
        if doc.index.error.is_some() {
            return Err(Merge3Error::NotWellFormed(input));
        }
    }
    let roots = docs.map(|d| d.index.root_element().map(|r| d.index.name(&d.src, r)));
    if roots[0].is_none() || roots.iter().any(|r| *r != roots[0]) {
        return Err(Merge3Error::RootElement);
    }
    Ok(())
}

fn reader<'a>(doc: &'a Document, options: &'a DiffOptions) -> Reader<'a> {
    Reader {
        src: &doc.src,
        index: &doc.index,
        options,
    }
}

/// What a walk needs of a document before it begins.
fn read(reader: Reader) -> (Vec<u64>, Fingerprint) {
    (reader.hashes(), Fingerprint::of(reader.src))
}

// --- what is to be done ----------------------------------------------------------------

/// What an entry does to mine.
#[derive(Debug)]
enum Action {
    Nothing,
    /// A change of theirs.
    Taken(Vec<Op>),
    /// What to do for theirs and for the base; mine's choice does nothing.
    Choose {
        theirs: Vec<Op>,
        base: Vec<Op>,
    },
    /// Different additions at one place: taking mine's out, theirs where mine's were (or
    /// before them), and theirs after mine's.
    Added {
        remove: Vec<Op>,
        theirs: Vec<Op>,
        after_mine: Vec<Op>,
    },
}

/// One change to mine's bytes. `from` is the document the new bytes come from.
#[derive(Clone, Debug)]
enum Op {
    /// `item` of `parent` goes.
    Delete {
        part: Part,
        range: Range<usize>,
        parent: usize,
        item: usize,
    },
    Replace {
        part: Part,
        target: Range<usize>,
        from: usize,
        source: Range<usize>,
    },
    /// Goes into `parent` after its item `after`, or at the start of its content.
    Insert {
        part: Part,
        from: usize,
        source: Range<usize>,
        parent: usize,
        after: Option<usize>,
    },
    Attribute {
        element: NodeId,
        name: String,
        value: Option<String>,
    },
}

/// An element of mine, or its document node, and where its items are.
#[derive(Debug)]
struct Parent {
    node: NodeId,
    content_start: usize,
    ends: Vec<usize>,
}

// --- the walk --------------------------------------------------------------------------

/// A part of a path: the segment and the one above it, so that a path is put together only
/// for what is listed.
struct Segment {
    above: Option<usize>,
    text: String,
}

enum Task {
    /// Three elements, or the three document nodes, to be walked together.
    Triple([NodeId; 3], Option<usize>),
    Emit(Box<Entry>),
}

/// The children of one element of one document.
struct Children {
    items: Vec<Item>,
    /// How many child elements have each name.
    names: HashMap<Vec<u8>, u32>,
    /// How many child elements of a name have each key attribute's value.
    keys: HashMap<(Vec<u8>, usize, Vec<u8>), u32>,
    /// For each item: its place among the children that its path names it by.
    steps: Vec<(String, u32)>,
    /// How many items are named by each step.
    step_counts: HashMap<String, u32>,
}

/// Which items of one side are paired with which of the base.
struct Pairing {
    /// For each item of the base, the side's.
    of_base: Vec<Option<usize>>,
    /// For each item of the side, the base's.
    to_base: Vec<Option<usize>>,
}

/// Additions of one side that stand together, and the boundaries between the base's items
/// that they may stand at.
struct Run {
    from: usize,
    to: usize,
    items: Vec<usize>,
}

struct Walk<'a> {
    readers: [Reader<'a>; 3],
    hashes: [Vec<u64>; 3],
    segments: Vec<Segment>,
    out: ThreeWay,
}

impl<'a> Walk<'a> {
    fn new(
        readers: [Reader<'a>; 3],
        hashes: [Vec<u64>; 3],
        fingerprints: [Fingerprint; 3],
    ) -> Self {
        Walk {
            readers,
            hashes,
            segments: Vec::new(),
            out: ThreeWay {
                entries: Vec::new(),
                parents: Vec::new(),
                fingerprints,
            },
        }
    }

    /// The XML declaration and the DOCTYPE are not compared: a change of theirs that mine
    /// has not too is shown, so that it is not lost without a word (DIFF-31).
    fn prolog(&mut self) {
        for (kind, conflict, path) in [
            (
                NodeKind::Declaration,
                Conflict::Declaration,
                "XML declaration",
            ),
            (NodeKind::DocType, Conflict::DocType, "DOCTYPE"),
        ] {
            let of = self.readers.map(|r| {
                r.index
                    .children(ROOT)
                    .find(|&c| r.index.node(c).kind == kind)
                    .map(|c| r.index.node(c).span())
            });
            let text = |k: usize| {
                of[k].clone().map(|range| {
                    String::from_utf8_lossy(&self.readers[k].src[range]).replace("\r\n", "\n")
                })
            };
            let (base, mine, theirs) = (text(BASE), text(MINE), text(THEIRS));
            if theirs != base && theirs != mine {
                let [base, mine, theirs] = of;
                self.out.entries.push(Entry {
                    origin: Origin::Conflict(conflict),
                    part: None,
                    path: path.to_owned(),
                    base,
                    mine,
                    theirs,
                    action: Action::Nothing,
                });
            }
        }
    }

    fn run(&mut self) {
        let mut stack = vec![Task::Triple([ROOT; 3], None)];
        while let Some(task) = stack.pop() {
            match task {
                Task::Emit(entry) => self.out.entries.push(*entry),
                Task::Triple(nodes, path) => {
                    let mut tasks = Vec::new();
                    self.triple(nodes, path, &mut tasks);
                    // The stack gives the last task first.
                    stack.extend(tasks.into_iter().rev());
                }
            }
        }
    }

    fn triple(&mut self, nodes: [NodeId; 3], path: Option<usize>, tasks: &mut Vec<Task>) {
        if nodes[BASE] != ROOT {
            self.attributes(nodes, path, tasks);
        }
        let children = [BASE, MINE, THEIRS].map(|k| self.children(k, nodes[k]));
        let [mine, theirs] =
            [MINE, THEIRS].map(|side| self.pairing(nodes[BASE] == ROOT, &children, side));
        let reader = self.readers[MINE];
        let parent = self.out.parents.len();
        self.out.parents.push(Parent {
            node: nodes[MINE],
            content_start: reader.content_start(nodes[MINE]),
            ends: children[MINE]
                .items
                .iter()
                .map(|i| reader.span(i).end)
                .collect(),
        });
        let level = Level {
            path,
            parent,
            children,
            mine,
            theirs,
        };
        self.level(&level, tasks);
    }

    /// The children of one element that take part, with what is counted over them.
    fn children(&self, k: usize, node: NodeId) -> Children {
        let reader = self.readers[k];
        let mut items = Vec::new();
        reader.items(node, &self.hashes[k], &mut items);
        let mut names = HashMap::new();
        let mut keys = HashMap::new();
        // Paths count every child element, comment and instruction, left out or not.
        let mut step_counts: HashMap<String, u32> = HashMap::new();
        let mut steps = Vec::with_capacity(items.len());
        for item in &items {
            let step = match item.kind {
                Kind::Element => {
                    let name = reader.index.name(reader.src, item.first).to_vec();
                    *names.entry(name.clone()).or_insert(0) += 1;
                    for (key, value) in key_values(&reader, item.first) {
                        *keys.entry((name.clone(), key, value)).or_insert(0) += 1;
                    }
                    String::from_utf8_lossy(&name).into_owned()
                }
                Kind::Text => "text()".to_owned(),
                Kind::Comment => "comment()".to_owned(),
                Kind::Pi => "processing-instruction()".to_owned(),
            };
            let count = step_counts.entry(step.clone()).or_insert(0);
            *count += 1;
            steps.push((step, *count));
        }
        Children {
            items,
            names,
            keys,
            steps,
            step_counts,
        }
    }

    /// Pairs the base's children with one side's, as the comparison does (DIFF-3), but never
    /// elements whose keys differ (DIFF-28).
    fn pairing(&self, document: bool, children: &[Children; 3], side: usize) -> Pairing {
        let (l, r) = (self.readers[BASE], self.readers[side]);
        let (li, ri) = (&children[BASE].items, &children[side].items);
        let pairs = if document {
            // The root elements are one another's, whatever stands around them.
            let root = |items: &[Item]| {
                items
                    .iter()
                    .position(|i| i.kind == Kind::Element)
                    .expect("checked: there is a root element")
            };
            let (a, b) = (root(li), root(ri));
            let any = |_: &Item, _: &Item| true;
            let mut pairs = pair_items_by(&l, &li[..a], &r, &ri[..b], any);
            pairs.push((a, b));
            let after = pair_items_by(&l, &li[a + 1..], &r, &ri[b + 1..], any);
            pairs.extend(after.into_iter().map(|(i, j)| (i + a + 1, j + b + 1)));
            pairs
        } else {
            pair_items_by(&l, li, &r, ri, |a, b| {
                a.kind != Kind::Element || !keys_differ(&l, a.first, &r, b.first)
            })
        };
        let mut pairing = Pairing {
            of_base: vec![None; li.len()],
            to_base: vec![None; ri.len()],
        };
        for (i, j) in pairs {
            pairing.of_base[i] = Some(j);
            pairing.to_base[j] = Some(i);
        }
        pairing
    }

    /// The entries of three elements' children: what became of each of the base's, and what
    /// each side added.
    fn level(&mut self, level: &Level, tasks: &mut Vec<Task>) {
        let n = level.children[BASE].items.len();
        let clusters = additions(&level.mine, &level.theirs, n);
        // For each item of theirs, the item of mine that is the same one.
        let mut counterpart: Vec<Option<usize>> = level
            .theirs
            .to_base
            .iter()
            .map(|b| b.and_then(|b| level.mine.of_base[b]))
            .collect();
        let matched: Vec<Matched> = clusters
            .into_iter()
            .map(|c| self.matched(level, c, &mut counterpart))
            .collect();
        // For each item of theirs, the last before it that mine has: it goes after that.
        let mut after = Vec::with_capacity(counterpart.len());
        let mut last = None;
        for c in &counterpart {
            after.push(last);
            last = c.or(last);
        }
        let mut matched = matched.into_iter().peekable();
        for i in 0..=n {
            while let Some(m) = matched.next_if(|m| m.at <= i) {
                self.added(level, m, &after, tasks);
            }
            if i < n {
                self.of_base(level, i, &after, tasks);
            }
        }
    }

    /// Which additions of a cluster both sides made alike: those are in the result once.
    fn matched(
        &self,
        level: &Level,
        cluster: Cluster,
        counterpart: &mut [Option<usize>],
    ) -> Matched {
        let mut theirs_left: HashMap<(u8, u64), std::collections::VecDeque<usize>> = HashMap::new();
        let key = |item: &Item| (item.kind as u8, item.hash);
        for &j in &cluster.theirs {
            theirs_left
                .entry(key(&level.children[THEIRS].items[j]))
                .or_default()
                .push_back(j);
        }
        let mut alike = Vec::new();
        let mut mine = Vec::new();
        let mut taken = BTreeSet::new();
        for &i in &cluster.mine {
            let item = &level.children[MINE].items[i];
            match theirs_left.get_mut(&key(item)).and_then(|q| q.pop_front()) {
                Some(j) => {
                    counterpart[j] = Some(i);
                    taken.insert(j);
                    alike.push((i, j));
                }
                None => mine.push(i),
            }
        }
        Matched {
            at: cluster.at,
            alike,
            mine,
            theirs: cluster
                .theirs
                .into_iter()
                .filter(|j| !taken.contains(j))
                .collect(),
        }
    }

    /// The entries of the additions at one place (DIFF-30).
    fn added(&self, level: &Level, m: Matched, after: &[Option<usize>], tasks: &mut Vec<Task>) {
        for &(i, j) in &m.alike {
            tasks.push(self.entry(
                level,
                Origin::Both,
                [None, Some(i), Some(j)],
                Action::Nothing,
            ));
        }
        let insert = |j: usize, after: Option<usize>| {
            let item = &level.children[THEIRS].items[j];
            Op::Insert {
                part: part_of(item.kind),
                from: THEIRS,
                source: self.readers[THEIRS].span(item),
                parent: level.parent,
                after,
            }
        };
        if m.theirs.is_empty() {
            for &i in &m.mine {
                tasks.push(self.entry(level, Origin::Mine, [None, Some(i), None], Action::Nothing));
            }
        } else if m.mine.is_empty() {
            for &j in &m.theirs {
                let action = Action::Taken(vec![insert(j, after[j])]);
                tasks.push(self.entry(level, Origin::Theirs, [None, None, Some(j)], action));
            }
        } else {
            let (first, last) = (m.mine[0], m.mine[m.mine.len() - 1]);
            let remove = m.mine.iter().map(|&i| self.delete(level, i)).collect();
            let before_mine = m.theirs.iter().map(|&j| insert(j, first.checked_sub(1)));
            let after_mine = m.theirs.iter().map(|&j| insert(j, Some(last)));
            let whole = |k: usize, items: &[usize]| {
                let reader = self.readers[k];
                let span = |i: usize| reader.span(&level.children[k].items[i]);
                span(items[0]).start..span(items[items.len() - 1]).end
            };
            tasks.push(Task::Emit(Box::new(Entry {
                origin: Origin::Conflict(Conflict::BothAdded),
                part: None,
                path: self.path(level.path, None),
                base: None,
                mine: Some(whole(MINE, &m.mine)),
                theirs: Some(whole(THEIRS, &m.theirs)),
                action: Action::Added {
                    remove,
                    theirs: before_mine.collect(),
                    after_mine: after_mine.collect(),
                },
            })));
        }
    }

    /// What became of the base's item `b`.
    fn of_base(&mut self, level: &Level, b: usize, after: &[Option<usize>], tasks: &mut Vec<Task>) {
        let (m, t) = (level.mine.of_base[b], level.theirs.of_base[b]);
        let base = &level.children[BASE].items[b];
        let changed = |k: usize, i: usize| level.children[k].items[i].hash != base.hash;
        let at = [Some(b), m, t];
        match (m, t) {
            (None, None) => {
                tasks.push(self.entry(level, Origin::Both, at, Action::Nothing));
            }
            (Some(m), None) => {
                let entry = if changed(MINE, m) {
                    let action = Action::Choose {
                        theirs: vec![self.delete(level, m)],
                        base: vec![self.replace(level, m, BASE, b)],
                    };
                    let origin = Origin::Conflict(Conflict::RemovedByTheirs);
                    self.entry(level, origin, at, action)
                } else {
                    let action = Action::Taken(vec![self.delete(level, m)]);
                    self.entry(level, Origin::Theirs, at, action)
                };
                tasks.push(entry);
            }
            (None, Some(t)) => {
                let entry = if changed(THEIRS, t) {
                    // It comes back where theirs has it.
                    let insert = |from: usize, i: usize| {
                        let item = &level.children[from].items[i];
                        Op::Insert {
                            part: part_of(item.kind),
                            from,
                            source: self.readers[from].span(item),
                            parent: level.parent,
                            after: after[t],
                        }
                    };
                    let action = Action::Choose {
                        theirs: vec![insert(THEIRS, t)],
                        base: vec![insert(BASE, b)],
                    };
                    let origin = Origin::Conflict(Conflict::RemovedByMine);
                    self.entry(level, origin, at, action)
                } else {
                    self.entry(level, Origin::Mine, at, Action::Nothing)
                };
                tasks.push(entry);
            }
            (Some(m), Some(t)) => {
                let (mine, theirs) = (
                    &level.children[MINE].items[m],
                    &level.children[THEIRS].items[t],
                );
                let (by_mine, by_theirs) = (changed(MINE, m), changed(THEIRS, t));
                if mine.hash == theirs.hash {
                    if by_mine {
                        tasks.push(self.entry(level, Origin::Both, at, Action::Nothing));
                    }
                } else if base.kind == Kind::Element {
                    let layout = by_theirs && self.text_into_layout(mine.first, theirs.first);
                    let whole = if by_mine && by_theirs && self.only_the_name(level, [b, m, t]) {
                        Some(Conflict::WholeElement)
                    } else if by_mine && layout {
                        Some(Conflict::Differs)
                    } else {
                        None
                    };
                    if let Some(conflict) = whole {
                        let action = Action::Choose {
                            theirs: vec![self.replace(level, m, THEIRS, t)],
                            base: vec![self.replace(level, m, BASE, b)],
                        };
                        let origin = Origin::Conflict(conflict);
                        tasks.push(self.entry(level, origin, at, action));
                    } else if layout {
                        let action = Action::Taken(vec![self.replace(level, m, THEIRS, t)]);
                        tasks.push(self.entry(level, Origin::Theirs, at, action));
                    } else {
                        let segment = self.segments.len();
                        self.segments.push(Segment {
                            above: level.path,
                            text: step(&level.children[BASE], b),
                        });
                        let nodes = [base.first, mine.first, theirs.first];
                        tasks.push(Task::Triple(nodes, Some(segment)));
                    }
                } else {
                    let (origin, action) = match (by_mine, by_theirs) {
                        (_, false) => (Origin::Mine, Action::Nothing),
                        (false, true) => (
                            Origin::Theirs,
                            Action::Taken(vec![self.replace(level, m, THEIRS, t)]),
                        ),
                        (true, true) => (
                            Origin::Conflict(Conflict::Differs),
                            Action::Choose {
                                theirs: vec![self.replace(level, m, THEIRS, t)],
                                base: vec![self.replace(level, m, BASE, b)],
                            },
                        ),
                    };
                    tasks.push(self.entry(level, origin, at, action));
                }
            }
        }
    }

    /// Whether theirs puts text into content of mine that has none, only elements or
    /// whitespace: the whitespace that lays mine out would become part of the text, so the
    /// element is not merged piece by piece (DIFF-25).
    fn text_into_layout(&self, mine: NodeId, theirs: NodeId) -> bool {
        let has_text = |k: usize, element: NodeId| {
            let mut items = Vec::new();
            self.readers[k].items(element, &self.hashes[k], &mut items);
            items.iter().any(|i| i.kind == Kind::Text)
        };
        let n = self.readers[MINE].index.node(mine);
        // Something stands between the tags: an end tag alone is `</name>`.
        let content = (n.end - n.start) as usize > n.head_len as usize + n.name_len as usize + 3;
        has_text(THEIRS, theirs) && !has_text(MINE, mine) && content
    }

    /// Whether nothing but the name says that three elements are one (DIFF-28): they share
    /// no key, and one of their parents has another child of that name.
    fn only_the_name(&self, level: &Level, at: [usize; 3]) -> bool {
        let of = |k: usize| {
            let item = &level.children[k].items[at[k]];
            let name = self.readers[k]
                .index
                .name(self.readers[k].src, item.first)
                .to_vec();
            (item.first, name)
        };
        let [(base, name), (mine, _), (theirs, _)] = [of(BASE), of(MINE), of(THEIRS)];
        let values = |k: usize, node: NodeId| -> Vec<(usize, Vec<u8>)> {
            key_values(&self.readers[k], node)
                // A value that two siblings have says nothing about which is which.
                .filter(|(key, value)| {
                    level.children[k]
                        .keys
                        .get(&(name.clone(), *key, value.clone()))
                        == Some(&1)
                })
                .collect()
        };
        let (m, t) = (values(MINE, mine), values(THEIRS, theirs));
        let shared = values(BASE, base)
            .iter()
            .any(|v| m.contains(v) && t.contains(v));
        !shared
            && level
                .children
                .iter()
                .any(|c| c.names.get(&name).is_some_and(|&n| n > 1))
    }

    /// The entries of three elements' attributes that differ.
    fn attributes(&self, nodes: [NodeId; 3], path: Option<usize>, tasks: &mut Vec<Task>) {
        let of = [BASE, MINE, THEIRS].map(|k| {
            let r = self.readers[k];
            r.index.attributes(r.src, nodes[k])
        });
        let heads = [BASE, MINE, THEIRS].map(|k| {
            let n = self.readers[k].index.node(nodes[k]);
            n.start as usize..n.start as usize + n.head_len as usize
        });
        // The base's, then what mine added, then what theirs added, each in its order.
        let mut names: Vec<&str> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (name, _) in of.iter().flatten() {
            if seen.insert(name.as_str()) {
                names.push(name);
            }
        }
        let maps = of.each_ref().map(|list| {
            list.iter()
                .map(|(n, v)| (n.as_str(), v.as_str()))
                .collect::<HashMap<_, _>>()
        });
        for name in names {
            let [base, mine, theirs] = maps.each_ref().map(|m| m.get(name).copied());
            let set = |value: Option<&str>| Op::Attribute {
                element: nodes[MINE],
                name: name.to_owned(),
                value: value.map(str::to_owned),
            };
            let (origin, action) = if mine == theirs {
                if mine == base {
                    continue;
                }
                (Origin::Both, Action::Nothing)
            } else if theirs == base {
                (Origin::Mine, Action::Nothing)
            } else if mine == base {
                (Origin::Theirs, Action::Taken(vec![set(theirs)]))
            } else {
                let action = Action::Choose {
                    theirs: vec![set(theirs)],
                    base: vec![set(base)],
                };
                (Origin::Conflict(Conflict::Differs), action)
            };
            let head = |k: usize, there: bool| there.then(|| heads[k].clone());
            tasks.push(Task::Emit(Box::new(Entry {
                origin,
                part: Some(Part::Attribute(name.to_owned())),
                path: self.path(path, Some(&format!("@{name}"))),
                base: head(BASE, base.is_some()),
                mine: head(MINE, mine.is_some()),
                theirs: head(THEIRS, theirs.is_some()),
                action,
            })));
        }
    }

    /// An entry for an item, `at` its places in the base, mine and theirs.
    fn entry(&self, level: &Level, origin: Origin, at: [Option<usize>; 3], action: Action) -> Task {
        let span = |k: usize| at[k].map(|i| self.readers[k].span(&level.children[k].items[i]));
        // Named as the first document that has it has it.
        let (k, i) = [BASE, MINE, THEIRS]
            .into_iter()
            .find_map(|k| at[k].map(|i| (k, i)))
            .expect("it is somewhere");
        Task::Emit(Box::new(Entry {
            origin,
            part: Some(part_of(level.children[k].items[i].kind)),
            path: self.path(level.path, Some(&step(&level.children[k], i))),
            base: span(BASE),
            mine: span(MINE),
            theirs: span(THEIRS),
            action,
        }))
    }

    fn delete(&self, level: &Level, m: usize) -> Op {
        let item = &level.children[MINE].items[m];
        Op::Delete {
            part: part_of(item.kind),
            range: self.readers[MINE].span(item),
            parent: level.parent,
            item: m,
        }
    }

    /// Mine's item `m` becomes item `i` of document `from`.
    fn replace(&self, level: &Level, m: usize, from: usize, i: usize) -> Op {
        let item = &level.children[MINE].items[m];
        Op::Replace {
            part: part_of(item.kind),
            target: self.readers[MINE].span(item),
            from,
            source: self.readers[from].span(&level.children[from].items[i]),
        }
    }

    /// The path of the element at `segment`, with `last` below it.
    fn path(&self, mut segment: Option<usize>, last: Option<&str>) -> String {
        let mut parts: Vec<&str> = last.into_iter().collect();
        while let Some(i) = segment {
            parts.push(&self.segments[i].text);
            segment = self.segments[i].above;
        }
        parts.reverse();
        format!("/{}", parts.join("/"))
    }
}

/// Three elements being walked together.
struct Level {
    path: Option<usize>,
    /// Mine's, in [`ThreeWay::parents`].
    parent: usize,
    children: [Children; 3],
    mine: Pairing,
    theirs: Pairing,
}

/// Additions of the two sides that share a place.
struct Cluster {
    /// The boundary of the base's items it is listed at.
    at: usize,
    mine: Vec<usize>,
    theirs: Vec<usize>,
}

/// A cluster with what both added alike set apart.
struct Matched {
    at: usize,
    alike: Vec<(usize, usize)>,
    mine: Vec<usize>,
    theirs: Vec<usize>,
}

/// The additions of both sides, those that may stand at one place together. A side's
/// additions between two items it shares with the base may stand at any boundary between
/// those two, as it may have removed what lay between.
fn additions(mine: &Pairing, theirs: &Pairing, base_len: usize) -> Vec<Cluster> {
    let mut runs: Vec<(usize, Run)> = Vec::new();
    for (side, pairing) in [(MINE, mine), (THEIRS, theirs)] {
        let mut from = 0;
        let mut items = Vec::new();
        for (j, b) in pairing.to_base.iter().enumerate() {
            match b {
                None => items.push(j),
                Some(b) => {
                    if !items.is_empty() {
                        let run = Run {
                            from,
                            to: *b,
                            items: std::mem::take(&mut items),
                        };
                        runs.push((side, run));
                    }
                    from = b + 1;
                }
            }
        }
        if !items.is_empty() {
            runs.push((
                side,
                Run {
                    from,
                    to: base_len,
                    items,
                },
            ));
        }
    }
    // Mine first among equals, and each side's in its own order.
    runs.sort_by_key(|(side, r)| (r.from, r.to, *side));
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut end = 0;
    for (side, run) in runs {
        let joins = !clusters.is_empty() && run.from <= end;
        if !joins {
            clusters.push(Cluster {
                at: run.from,
                mine: Vec::new(),
                theirs: Vec::new(),
            });
            end = run.to;
        }
        end = end.max(run.to);
        let cluster = clusters.last_mut().expect("just pushed");
        if side == MINE {
            cluster.mine.extend(run.items);
        } else {
            cluster.theirs.extend(run.items);
        }
    }
    clusters
}

/// The step of a path that names item `i` of `children`.
fn step(children: &Children, i: usize) -> String {
    let (name, position) = &children.steps[i];
    if children.step_counts[name] > 1 {
        format!("{name}[{position}]")
    } else {
        name.clone()
    }
}

/// An element's key attributes, each with its place in [`KEYS`] and its value.
fn key_values<'s>(
    reader: &Reader<'s>,
    element: NodeId,
) -> impl Iterator<Item = (usize, Vec<u8>)> + use<'s> {
    reader
        .index
        .attribute_pairs(reader.src, element)
        .filter_map(|(name, value)| {
            let key = KEYS.iter().position(|k| *k == name)?;
            Some((key, unescape(value).into_owned().into_bytes()))
        })
}

/// Whether both have one of the key attributes, with other values.
fn keys_differ(l: &Reader, a: NodeId, r: &Reader, b: NodeId) -> bool {
    let theirs: Vec<_> = key_values(r, b).collect();
    key_values(l, a).any(|(key, value)| theirs.iter().any(|(k, v)| *k == key && *v != value))
}

fn part_of(kind: Kind) -> Part {
    match kind {
        Kind::Element => Part::Element,
        Kind::Text => Part::Text,
        Kind::Comment => Part::Comment,
        Kind::Pi => Part::ProcessingInstruction,
    }
}

/// The result is well-formed and declares every prefix it uses that mine declared where
/// mine used it (DIFF-32).
fn check_result(mine: &Document, result: &Document) -> Result<(), Merge3Error> {
    if result.index.error.is_some() {
        return Err(Merge3Error::BadResult);
    }
    let before = undeclared(mine);
    match undeclared(result).into_iter().find(|p| !before.contains(p)) {
        Some(prefix) => Err(Merge3Error::UndeclaredPrefix(prefix)),
        None => Ok(()),
    }
}

/// The prefixes that names use without a declaration on their element or above it.
fn undeclared(doc: &Document) -> BTreeSet<String> {
    let index = &doc.index;
    let mut out = BTreeSet::new();
    // The declarations in force, each with where its element ends.
    let mut scopes: Vec<(u64, Vec<u8>)> = Vec::new();
    for id in 0..index.len() as NodeId {
        let n = index.node(id);
        if n.kind != NodeKind::Element {
            continue;
        }
        while scopes.last().is_some_and(|(end, _)| n.start >= *end) {
            scopes.pop();
        }
        for name in index.attribute_names(&doc.src, id) {
            if let Some(prefix) = name.strip_prefix(b"xmlns:") {
                scopes.push((n.end, prefix.to_vec()));
            }
        }
        let names =
            std::iter::once(index.name(&doc.src, id)).chain(index.attribute_names(&doc.src, id));
        for name in names {
            let Some(colon) = name.iter().position(|&b| b == b':') else {
                continue;
            };
            let prefix = &name[..colon];
            if prefix != b"xml" && prefix != b"xmlns" && !scopes.iter().any(|(_, p)| p == prefix) {
                out.insert(String::from_utf8_lossy(prefix).into_owned());
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "merge3_tests.rs"]
mod tests;
