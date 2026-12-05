//! Damaged input never panics or hangs: every corpus file, cut short, with bytes changed or
//! flipped, and typed into, goes through what the views and commands do with a document.
//!
//! XPath expressions, cut short and with characters replaced, are evaluated on a corpus
//! file, as the user types them into the XPath bar.
//!
//! A file that is not XML, or not quite, is a problem to report, never a crash: XML Atlas
//! opens files from anywhere, and the user types through broken states on the way to a good
//! one. Every case runs under `catch_unwind`, so one run lists every case that panics; a
//! case that takes too long fails the run, named. Each failure is reported as the file, the
//! damage and the panic, enough to write a named regression test for it.
//!
//! The damage is systematic, not random: every cut, every byte replaced by each of a few
//! bytes the parser treats specially, every bit flipped. So a failure repeats on every run.
//!
//! There are about 70 000 cases, half a minute on one core in a debug build. A normal run
//! takes every [`STRIDE`]th case, still every kind of damage at every place in every file;
//! `XML_ATLAS_HOSTILE=full` runs them all, which a change to the parser or the index should:
//!
//! ```sh
//! XML_ATLAS_HOSTILE=full cargo test -p xml-atlas-engine --test hostile
//! ```

use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use xml_atlas_engine::xml::{NodeId, NodeKind};
use xml_atlas_engine::{Document, Edit, FormatOptions, StepName, command, grid, tree, xpath};

/// Bytes the scanner treats specially, and some that are not valid UTF-8.
const SPECIAL: &[u8] = b"<>&;\"'/=?![]-\0\xFF\xC3\xFE";

/// Characters a user types on the way to a good document.
const TYPED: &[&str] = &[
    "<", ">", "&", "\"", "/", "=", "!", "?", "]", "-", "é", "\n", "<!--",
];

/// A normal run takes every this many cases.
const STRIDE: usize = 4;

/// The whole sweep must finish in this time, or it has hung.
const DEADLINE: Duration = Duration::from_secs(300);

/// At most this many failures are listed.
const SHOWN: usize = 20;

const OPTIONS: FormatOptions = FormatOptions {
    indent_size: 2,
    tabs: false,
    max_attributes: 0,
    remove_comments: false,
    trim_text: false,
};

const QUERIES: &[&str] = &[
    "//*",
    "count(//@*)",
    "string(/*)",
    "//text()[1]",
    "/*/*[last()]/@*",
];

/// Expressions that reach every part of the XPath parser, damaged like the files.
const EXPRESSIONS: &[&str] = &[
    "/catalog/book[@id='b1' and position() < 2]/title/text()",
    "sum(//price) div count(//price) - -1 * 2 mod 3",
    "//x:item[contains(., \"é\")] | ancestor-or-self::node()[last()]",
    "substring-before(concat(name(/*), 'a'), \"b\")[1] != 1.5e0",
    "(//*)[(1 + 2) >= 3 or not(true())]/following-sibling::*/@*",
];

/// The characters an expression is damaged with.
const EXPRESSION_SPECIAL: &[char] = &[
    '(', ')', '[', ']', '\'', '"', '/', ':', '@', '*', '.', '|', '$', 'é',
];

#[test]
fn damaged_files_never_panic_or_hang() {
    let stride = match std::env::var("XML_ATLAS_HOSTILE").as_deref() {
        Ok("full") => 1,
        Ok("") | Err(_) => STRIDE,
        Ok(other) => panic!("XML_ATLAS_HOSTILE={other:?}: unset for a normal run, or \"full\""),
    };
    let cases = cases().into_iter().step_by(stride).collect();
    let failures = sweep(cases);
    assert!(
        failures.is_empty(),
        "{} damaged inputs panic:\n{}",
        failures.len(),
        failures
            .iter()
            .take(SHOWN)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

// ---------------------------------------------------------------------------------------------
// The cases

/// One damaged input: what to call it, and what to do.
struct Case {
    name: String,
    run: Damage,
}

enum Damage {
    /// Open these bytes as a file.
    Open(Vec<u8>),
    /// Open these bytes, then type `text` over `range`.
    Type(Vec<u8>, std::ops::Range<usize>, &'static str),
    /// Evaluate this XPath expression on these bytes.
    Query(Arc<Document>, String),
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    for (file, bytes) in corpus() {
        for cut in 0..bytes.len() {
            out.push(Case {
                name: format!("{file} cut to {cut} bytes"),
                run: Damage::Open(bytes[..cut].to_vec()),
            });
        }
        for at in 0..bytes.len() {
            for &b in SPECIAL {
                if bytes[at] != b {
                    let mut v = bytes.clone();
                    v[at] = b;
                    out.push(Case {
                        name: format!("{file} with byte {at} set to {b:#04x}"),
                        run: Damage::Open(v),
                    });
                }
            }
            for bit in 0..8 {
                let mut v = bytes.clone();
                v[at] ^= 1 << bit;
                out.push(Case {
                    name: format!("{file} with bit {bit} of byte {at} flipped"),
                    run: Damage::Open(v),
                });
            }
        }
        if file == "namespaces.xml" {
            out.extend(expressions(Arc::new(Document::from_bytes(bytes.clone()))));
        }
        // Typing goes through the incremental index, which opening does not.
        let doc = Document::from_bytes(bytes.clone());
        let src = doc.src.to_vec();
        for at in (0..=src.len()).filter(|&at| at == src.len() || is_boundary(&src, at)) {
            for &t in TYPED {
                out.push(Case {
                    name: format!("{file} with {t:?} typed at byte {at}"),
                    run: Damage::Type(bytes.clone(), at..at, t),
                });
            }
            if let Some(end) = (at + 1..=src.len()).find(|&e| is_boundary(&src, e)) {
                out.push(Case {
                    name: format!("{file} with bytes {at}..{end} deleted"),
                    run: Damage::Type(bytes.clone(), at..end, ""),
                });
            }
        }
    }
    out
}

fn expressions(doc: Arc<Document>) -> Vec<Case> {
    let mut out = Vec::new();
    let mut push = |name: String, expr: String| {
        out.push(Case {
            name,
            run: Damage::Query(doc.clone(), expr),
        })
    };
    for expr in EXPRESSIONS {
        let at: Vec<usize> = expr.char_indices().map(|(i, _)| i).collect();
        for &i in &at {
            push(format!("{expr:?} cut at {i}"), expr[..i].to_string());
            for &c in EXPRESSION_SPECIAL {
                let mut e = expr.to_string();
                let end = i + e[i..].chars().next().map_or(0, char::len_utf8);
                e.replace_range(i..end, c.encode_utf8(&mut [0; 4]));
                push(format!("{expr:?} with {c:?} at {i}"), e);
            }
        }
    }
    out
}

fn corpus() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("the corpus folder")
        .map(|e| e.expect("a corpus entry").path())
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&p).expect("a corpus file"))
        })
        .collect()
}

fn is_boundary(src: &[u8], at: usize) -> bool {
    src.get(at).is_none_or(|&b| (b as i8) >= -0x40)
}

// ---------------------------------------------------------------------------------------------
// Running them

/// Runs the cases on every core, and returns the ones that panic. Fails the test with the
/// cases that were running when the deadline passes.
fn sweep(cases: Vec<Case>) -> Vec<String> {
    thread_local! {
        static LAST_PANIC: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    let quiet = panic::take_hook();
    panic::set_hook(Box::new(|info| {
        LAST_PANIC.with(|p| *p.borrow_mut() = info.to_string());
    }));

    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let cases = Arc::new(cases);
    let next = Arc::new(AtomicUsize::new(0));
    let running: Arc<Vec<Mutex<String>>> =
        Arc::new((0..threads).map(|_| Mutex::new(String::new())).collect());
    let (done, finished) = mpsc::channel();
    for t in 0..threads {
        let (cases, next, running, done) =
            (cases.clone(), next.clone(), running.clone(), done.clone());
        std::thread::spawn(move || {
            let mut failures = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(case) = cases.get(i) else { break };
                *running[t].lock().unwrap() = case.name.clone();
                if panic::catch_unwind(AssertUnwindSafe(|| run(&case.run))).is_err() {
                    let why = LAST_PANIC.with(|p| p.borrow().clone());
                    failures.push((i, format!("  {}: {why}", case.name)));
                }
            }
            running[t].lock().unwrap().clear();
            let _ = done.send(failures);
        });
    }
    drop(done);

    let deadline = Instant::now() + DEADLINE;
    let mut failures = Vec::new();
    let mut hung = false;
    for _ in 0..threads {
        match finished.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(f) => failures.extend(f),
            Err(_) => {
                hung = true;
                break;
            }
        }
    }
    panic::set_hook(quiet);
    if hung {
        let names: Vec<String> = running
            .iter()
            .map(|r| r.lock().unwrap_or_else(|e| e.into_inner()).clone())
            .filter(|n| !n.is_empty())
            .collect();
        panic!("hung for {DEADLINE:?} on: {}", names.join("; "));
    }
    // In the order of the cases, so the list is the same on every run.
    failures.sort_unstable_by_key(|&(i, _)| i);
    failures.into_iter().map(|(_, f)| f).collect()
}

fn run(damage: &Damage) {
    match damage {
        Damage::Open(bytes) => use_it(&mut Document::from_bytes(bytes.clone())),
        Damage::Query(doc, expr) => {
            let _ = xpath::evaluate(doc, expr);
        }
        Damage::Type(bytes, range, text) => {
            let mut doc = Document::from_bytes(bytes.clone());
            let edit = Edit::new(StepName::Other("Type".into())).replace(range.clone(), *text);
            if doc.apply_typed(edit).is_ok() {
                // As the window shows it while the index lags behind the text, then after.
                use_it(&mut doc);
                doc.reparse();
                use_it(&mut doc);
            }
        }
    }
}

/// What the window, the CLI and the agents do with a document: every node through the
/// index, the tree, the grid of every element, the text by lines, problems, Format and
/// Compact, XPath, and the commands on the root element, each undone.
fn use_it(doc: &mut Document) {
    let _ = doc.stats();
    let _ = doc.problems();
    let _ = doc.is_minified();
    for n in 0..doc.line_count() {
        let _ = doc.line(n);
    }
    let _ = doc.format(&OPTIONS);
    let _ = doc.compact(&OPTIONS);
    for q in QUERIES {
        let _ = xpath::evaluate(doc, q);
    }

    let idx = doc.index.clone();
    let src = doc.src.clone();
    for id in 0..idx.len() as NodeId {
        let _ = idx.name(&src, id);
        let _ = idx.text(&src, id);
        let _ = idx.attributes(&src, id);
        let _ = idx.folded_span(&src, id);
        let _ = doc.node_lines(id);
        if idx.node(id).kind == NodeKind::Element {
            let _ = idx.element_text(&src, id);
            let path = idx.path(&src, id);
            let _ = command::resolve(doc, &path);
            let position = idx.element_position(id);
            let _ = idx.element_at_position(&position);
            let g = grid::Grid::build(doc, id);
            for &row in &g.rows {
                for column in &g.columns {
                    let _ = g.cell(doc, row, column);
                    let _ = g.detail(doc, row, Some(column));
                }
            }
        }
    }

    let options = tree::TreeOptions::default();
    let mut rows = Vec::new();
    tree::visible_rows(doc, &vec![true; idx.len()], options, &mut rows);
    for &row in &rows {
        let _ = tree::label(doc, row);
        let _ = tree::kind(doc, row);
    }

    if let Some(root) = idx.root_element() {
        let edits = [
            command::set_text(doc, root, "é<&>"),
            command::rename(doc, root, "renamed"),
            command::set_attribute(doc, root, "a", "\"'<"),
            command::duplicate(doc, root),
            command::delete(doc, root),
        ];
        for edit in edits.into_iter().flatten() {
            if doc.apply(edit).is_ok() {
                doc.reparse();
                let _ = doc.problems();
                doc.undo();
            }
        }
    }
}
