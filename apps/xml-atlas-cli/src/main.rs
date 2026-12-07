//! `xml-atlas-cli`: the engine's commands without a window.
#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod mcp;

use anyhow::Context;
use clap::{Args, Parser, Subcommand, ValueEnum};
use xml_atlas_engine::command::{self, CommandError};
use xml_atlas_engine::find::{self as find_text, Direction, FindOptions, Finder};
use xml_atlas_engine::problems::Severity;
use xml_atlas_engine::references::{self, Resolution, Rules};
use xml_atlas_engine::rules_folder::RulesFolder;
use xml_atlas_engine::schema::{self, SchemaList, Sources};
use xml_atlas_engine::structure::{MAX_PATHS, PathId, Structure};
use xml_atlas_engine::xpath::{self, Value};
use xml_atlas_engine::{Document, Edit, FormatOptions, truncate};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Open a file and print size, node counts, memory and timings.
    Stats {
        file: PathBuf,
        /// Open the file this many times and report the best and median timings.
        #[arg(long, default_value_t = 1)]
        repeat: u32,
    },
    /// Compare two files, or two versions of one file in git, by structure: layout
    /// (whitespace, attribute order, line endings, encoding) is not a difference. Prints one
    /// difference per line (`+` only in the second, `-` only in the first, `~` changed); exits
    /// with 1 when there are any.
    ///
    /// `diff A B` compares two files. `diff FILE` compares the file's HEAD with the file on
    /// disk; `diff --rev X FILE`, revision X with the file on disk; `diff --rev X --rev Y
    /// FILE`, the two revisions. Git is only read.
    Diff {
        /// Two files, or one file with git.
        #[arg(required = true, num_args = 1..=2)]
        files: Vec<PathBuf>,
        /// A git revision of the file: a commit, branch, tag or `HEAD~2`; once or twice.
        #[arg(long = "rev")]
        revs: Vec<String>,
        /// Leave comments out of the comparison.
        #[arg(long)]
        ignore_comments: bool,
        /// Leave processing instructions out of the comparison.
        #[arg(long)]
        ignore_processing_instructions: bool,
        /// Print at most this many differences.
        #[arg(long, default_value_t = xml_atlas_engine::diff::DEFAULT_MAX_DIFFERENCES)]
        limit: usize,
    },
    /// Take the differences of SOURCE into TARGET, by structure, and print the result; the
    /// files are not changed unless `-o` names one. Every difference is taken, or only those
    /// given with `--take`, numbered from 1 as `diff` lists them. Every other byte of TARGET
    /// stays as it was. Exits with 1 when it cannot merge, and says why.
    Merge {
        target: PathBuf,
        source: PathBuf,
        /// Take only this difference; repeat for several.
        #[arg(long = "take", value_name = "N")]
        take: Vec<usize>,
        /// Write the result to this file, atomically, instead of printing it.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Merge two files that were changed from one earlier version, by structure, and print
    /// the result: it starts as MINE, and takes what only THEIRS changed. The three files
    /// are not changed unless `-o` names one. Exit code 0: merged; 1: there are conflicts,
    /// which are listed, and nothing is printed or written; 2: the files cannot be merged.
    /// As git's merge driver: `xml-atlas-cli merge3 %O %A %B -o %A`.
    Merge3 {
        base: PathBuf,
        mine: PathBuf,
        theirs: PathBuf,
        /// Write the result to this file, atomically, instead of printing it.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Re-indent a file. A settings comment in the file ("Indentation Settings") overrides the
    /// options given here.
    Format {
        file: PathBuf,
        /// Spaces per level.
        #[arg(long, default_value_t = 4)]
        indent: usize,
        /// Indent with one tab per level.
        #[arg(long)]
        tabs: bool,
        /// Put each attribute on its own line when a start tag has more than this; 0 never.
        #[arg(long, default_value_t = 6)]
        max_attributes: usize,
        /// Use only the options given here, not the file's settings comment.
        #[arg(long)]
        ignore_document_settings: bool,
        #[command(flatten)]
        content: ContentArgs,
        /// Output file; defaults to stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Put a file on one line: the opposite of format.
    Compact {
        file: PathBuf,
        #[command(flatten)]
        content: ContentArgs,
        /// Output file; defaults to stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Set the text of an element that holds only text, e.g. `/orders/order[2]/customer`.
    SetText {
        #[command(flatten)]
        target: Target,
        text: String,
    },
    /// Set an attribute of an element, adding it if it is not there.
    SetAttribute {
        #[command(flatten)]
        target: Target,
        name: String,
        value: String,
    },
    /// Remove an attribute of an element.
    RemoveAttribute {
        #[command(flatten)]
        target: Target,
        name: String,
    },
    /// Rename an element (start and end tag).
    Rename {
        #[command(flatten)]
        target: Target,
        name: String,
    },
    /// Delete an element, with its lines when it stands on lines of its own.
    Delete {
        #[command(flatten)]
        target: Target,
    },
    /// Put a copy of an element right after it.
    Duplicate {
        #[command(flatten)]
        target: Target,
    },
    /// Swap an element with the previous or next element among its siblings.
    Move {
        #[command(flatten)]
        target: Target,
        direction: MoveDirection,
    },
    /// Check the references a rules file names (REF-4): count them and print those that find
    /// nothing.
    References {
        file: PathBuf,
        /// The rules file; by default the one that is on and for FILE in the
        /// configuration folder (Settings > References).
        #[arg(long, value_name = "PATH")]
        rules: Option<PathBuf>,
        /// Print at most this many references that find nothing; all are counted.
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Check the rules file itself, against FILE (REF-14); fails when it has an error.
        #[arg(long)]
        check: bool,
    },
    /// Print an element with its references resolved (REF-5), as XML Atlas previews it.
    Preview {
        file: PathBuf,
        /// The element, by path: `/root/child[2]`.
        path: String,
        /// The rules file; by default the one that is on and for FILE in the
        /// configuration folder (Settings > References).
        #[arg(long, value_name = "PATH")]
        rules: Option<PathBuf>,
        /// Take a `nearest` context from this section, by path (REF-9); may be given once per
        /// scope.
        #[arg(long, value_name = "PATH")]
        section: Vec<String>,
        /// Leave repeated elements as written, though the rules have a `repeat` (REF-11).
        #[arg(long)]
        no_repeat: bool,
    },
    /// Find text and print the lines that contain it.
    Find {
        file: PathBuf,
        query: String,
        #[arg(long)]
        match_case: bool,
        #[arg(long)]
        whole_word: bool,
        /// Only inside this element (its tags included), by path: `/root/child[2]`.
        #[arg(long, value_name = "PATH")]
        within: Option<String>,
        /// Print at most this many matches; all are counted.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Evaluate an XPath 1.0 expression (D35): print each node it selects with its line, path
    /// and value, or the number, string or boolean it gives.
    Xpath {
        file: PathBuf,
        expr: String,
        /// Print at most this many nodes; all are counted.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Validate against an XML Schema (XSD-10): print each error as FILE:LINE:COLUMN:
    /// message. Without --schema, the schemas come from File > Settings > Schemas, then from
    /// the document's xsi:schemaLocation or xsi:noNamespaceSchemaLocation. Nothing is fetched
    /// from the web. Exits with 0 when valid, 1 when not, 2 when it could not be validated.
    Validate {
        file: PathBuf,
        /// A schema to validate against, in place of the others; may be given more than once.
        #[arg(long = "schema", value_name = "XSD")]
        schemas: Vec<PathBuf>,
    },
    /// The document's structure (D36): one line per distinct path of element names, indented
    /// by depth, with how many elements have it, their attributes and whether they hold text.
    Structure { file: PathBuf },
    /// Replace every match of TEXT with WITH, as typed: in the whole file, or within one
    /// element. Refused when the result would not be well-formed.
    Replace {
        file: PathBuf,
        query: String,
        with: String,
        #[arg(long)]
        match_case: bool,
        #[arg(long)]
        whole_word: bool,
        /// Only inside this element (its tags included), by path: `/root/child[2]`.
        #[arg(long, value_name = "PATH")]
        within: Option<String>,
        /// Output file (may be the input file); defaults to stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Serve the tools to an AI agent over the Model Context Protocol, on standard input and
    /// output (D27). Add it to Claude Code with
    /// `claude mcp add xml-atlas -- xml-atlas-cli mcp --root "$PWD"`.
    Mcp {
        /// Work in the open XML Atlas window, on its tabs, instead of on files (D28). The
        /// window must allow it: Settings > Allow AI agents (MCP).
        #[arg(long)]
        window: bool,
        /// A folder the agent may read and write files in, with its subfolders; may be
        /// given more than once (D54). At least one `--root` or `--read-root` is needed.
        #[arg(long = "root", value_name = "DIR")]
        roots: Vec<PathBuf>,
        /// A folder the agent may only read files in, with its subfolders; may be given more
        /// than once.
        #[arg(long = "read-root", value_name = "DIR")]
        read_roots: Vec<PathBuf>,
    },
}

/// The element an edit command works on, and where the result goes.
#[derive(Args)]
struct Target {
    file: PathBuf,
    /// Path of the element, as the GUI shows it: `/root/child[2]/grandchild`. A step without
    /// `[n]` must match exactly one element.
    path: String,
    /// Output file (may be the input file); defaults to stdout.
    #[arg(short, long)]
    output: Option<PathBuf>,
}

#[derive(Clone, Copy, ValueEnum)]
enum MoveDirection {
    Up,
    Down,
}

fn main() -> anyhow::Result<()> {
    env_logger::init();
    match Cli::parse().command {
        Command::Stats { file, repeat } => stats(&file, repeat.max(1)),
        Command::Mcp {
            window,
            roots,
            read_roots,
        } => {
            let base = std::env::current_dir()?;
            let folders = xml_atlas_mcp::Folders::new(&roots, &read_roots, &base)
                // As for any wrong argument: the message on standard error, status 2.
                .unwrap_or_else(|why| {
                    use clap::CommandFactory;
                    Cli::command()
                        .error(clap::error::ErrorKind::MissingRequiredArgument, why)
                        .exit()
                });
            mcp::run(window, folders)
        }
        Command::Merge {
            target,
            source,
            take,
            output,
        } => merge(&target, &source, &take, output.as_deref()),
        Command::Merge3 {
            base,
            mine,
            theirs,
            output,
        } => {
            // Whatever goes wrong is 2: 1 says that there are conflicts (DIFF-33).
            if let Err(e) = merge3([&base, &mine, &theirs], output.as_deref()) {
                eprintln!("Error: {e:#}");
                std::process::exit(2);
            }
            Ok(())
        }
        Command::Diff {
            files,
            revs,
            ignore_comments,
            ignore_processing_instructions,
            limit,
        } => diff(
            &files,
            &revs,
            &xml_atlas_engine::diff::DiffOptions {
                ignore_comments,
                ignore_processing_instructions,
                max_differences: limit,
            },
        ),
        Command::Format {
            file,
            indent,
            tabs,
            max_attributes,
            ignore_document_settings,
            content,
            output,
        } => {
            let doc =
                Document::open(&file).with_context(|| format!("opening {}", file.display()))?;
            let base = FormatOptions {
                indent_size: indent,
                tabs,
                max_attributes,
                remove_comments: content.remove_comments,
                trim_text: content.trim_text,
            };
            let options = if ignore_document_settings {
                base
            } else {
                let chosen = doc.format_options(base);
                if !chosen.from_document.is_empty() {
                    eprintln!(
                        "using the file's settings comment for: {}",
                        chosen.from_document.join(", ")
                    );
                }
                chosen.options
            };
            eprintln!("format: {options}");
            write_output(output, &in_file_encoding(&doc, &doc.format(&options)?)?)
        }
        Command::Compact {
            file,
            content,
            output,
        } => {
            let doc =
                Document::open(&file).with_context(|| format!("opening {}", file.display()))?;
            let options = FormatOptions {
                remove_comments: content.remove_comments,
                trim_text: content.trim_text,
                ..FormatOptions::default()
            };
            write_output(output, &in_file_encoding(&doc, &doc.compact(&options)?)?)
        }
        Command::SetText { target, text } => edit(target, |d, id| command::set_text(d, id, &text)),
        Command::SetAttribute {
            target,
            name,
            value,
        } => edit(target, |d, id| command::set_attribute(d, id, &name, &value)),
        Command::RemoveAttribute { target, name } => {
            edit(target, |d, id| command::remove_attribute(d, id, &name))
        }
        Command::Rename { target, name } => edit(target, |d, id| command::rename(d, id, &name)),
        Command::Delete { target } => edit(target, command::delete),
        Command::Duplicate { target } => edit(target, command::duplicate),
        Command::Move { target, direction } => {
            let direction = match direction {
                MoveDirection::Up => command::Direction::Up,
                MoveDirection::Down => command::Direction::Down,
            };
            edit(target, |d, id| command::move_element(d, id, direction))
        }
        Command::References {
            file,
            rules,
            check: true,
            ..
        } => check_rules(&file, rules),
        Command::References {
            file, rules, limit, ..
        } => check_references(&file, rules, limit),
        Command::Preview {
            file,
            path,
            rules,
            section,
            no_repeat,
        } => preview(&file, &path, rules, &section, !no_repeat),
        Command::Find {
            file,
            query,
            match_case,
            whole_word,
            within,
            limit,
        } => find(
            &file,
            &query,
            FindOptions {
                match_case,
                whole_word,
            },
            within.as_deref(),
            limit,
        ),
        Command::Xpath { file, expr, limit } => xpath(&file, &expr, limit),
        Command::Structure { file } => structure(&file),
        Command::Validate { file, schemas } => {
            // 1 says the document is not valid: anything else that goes wrong is 2.
            match validate(&file, schemas) {
                Ok(code) => std::process::exit(code),
                Err(e) => {
                    eprintln!("Error: {e:#}");
                    std::process::exit(2);
                }
            }
        }
        Command::Replace {
            file,
            query,
            with,
            match_case,
            whole_word,
            within,
            output,
        } => replace(
            &file,
            &query,
            &with,
            FindOptions {
                match_case,
                whole_word,
            },
            within.as_deref(),
            output,
        ),
    }
}

/// Replace All (TEXT-14), the same as the GUI's.
fn replace(
    file: &PathBuf,
    query: &str,
    with: &str,
    options: FindOptions,
    within: Option<&str>,
    output: Option<PathBuf>,
) -> anyhow::Result<()> {
    let mut doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    let finder = Finder::new(query, options)?;
    let range = within_range(&doc, file, within)?;
    let was_broken = doc.index.error.is_some();
    match find_text::replace_all(&finder, &doc.src, range, with) {
        None => eprintln!("no matches"),
        Some((edit, count)) => {
            match doc.apply(edit) {
                Ok(()) => eprintln!("replaced {count}"),
                Err(xml_atlas_engine::EditError::Empty) => {
                    eprintln!("{count} matches, all already as given: nothing to change")
                }
                Err(e) => return Err(e.into()),
            }
            if let (false, Some(e)) = (was_broken, &doc.index.error) {
                anyhow::bail!("the replacement would leave the document not well-formed: {e}");
            }
        }
    }
    write_output(output, &doc.encoded()?)
}

/// Options of format and compact that change content, so both are off unless asked for.
#[derive(clap::Args)]
struct ContentArgs {
    /// Leave out comments (not the "Indentation Settings" comment, nor comments inside text).
    #[arg(long)]
    remove_comments: bool,
    /// Trim whitespace at the start and end of elements that hold only text.
    #[arg(long)]
    trim_text: bool,
}

/// Writes `bytes` to `output`, or to stdout.
/// Opens the target's file, runs one edit command on the element at its path and writes the
/// result. The same commands as the GUI's (EDIT-5 to EDIT-10).
fn edit(
    target: Target,
    command: impl FnOnce(&Document, xml_atlas_engine::xml::NodeId) -> Result<Edit, CommandError>,
) -> anyhow::Result<()> {
    let file = &target.file;
    let mut doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    if let Some(e) = &doc.index.error {
        anyhow::bail!("{} is not well-formed: {e}", file.display());
    }
    let id = command::resolve(&doc, &target.path)?;
    let edit = command(&doc, id)?;
    let label = edit.label().to_string();
    match doc.apply(edit) {
        Ok(()) => eprintln!("{label}"),
        Err(xml_atlas_engine::EditError::Empty) => eprintln!("{label}: nothing to change"),
        Err(e) => return Err(e.into()),
    }
    if let Some(e) = &doc.index.error {
        anyhow::bail!("the edit would leave the document not well-formed: {e}");
    }
    write_output(target.output, &doc.encoded()?)
}

/// `bytes`, a new text of `doc`, in the encoding of `doc`'s file (OPEN-8).
fn in_file_encoding(doc: &Document, bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    Ok(xml_atlas_engine::encoding::encode(bytes, doc.encoding())?.into_owned())
}

fn write_output(output: Option<PathBuf>, bytes: &[u8]) -> anyhow::Result<()> {
    match output {
        Some(path) => xml_atlas_engine::save_atomic(&path, bytes)
            .with_context(|| format!("writing {}", path.display()))?,
        None => std::io::Write::write_all(&mut std::io::stdout().lock(), bytes)?,
    }
    Ok(())
}

/// Characters of a matching line that are printed.
const FIND_LINE_CHARS: usize = 160;

/// Find (TEXT-12), in the whole file or within one element (TEXT-26), as the GUI's.
fn find(
    file: &PathBuf,
    query: &str,
    options: FindOptions,
    within: Option<&str>,
    limit: usize,
) -> anyhow::Result<()> {
    let doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    let finder = Finder::new(query, options)?;
    let range = within_range(&doc, file, within)?;
    let t = Instant::now();
    let mut count = 0usize;
    let mut from = range.start;
    while let Some(found) = finder.next_within(&doc.src, range.clone(), from, Direction::Forward) {
        if found.wrapped {
            break;
        }
        if count < limit {
            let n = doc.line_of(found.range.start as u64);
            let line = String::from_utf8_lossy(doc.line(n));
            println!("{:>8}: {}", n + 1, truncate(&line, FIND_LINE_CHARS));
        }
        count += 1;
        from = found.range.end.max(found.range.start + 1);
    }
    let noun = if count == 1 { "match" } else { "matches" };
    println!("{count} {noun} in {}", ms(t.elapsed()));
    Ok(())
}

/// How much of a node's value `xpath` prints.
const XPATH_VALUE_CHARS: usize = 80;

fn xpath(file: &Path, expr: &str, limit: usize) -> anyhow::Result<()> {
    let doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    let query = xpath::XPath::parse(expr)?;
    let t = Instant::now();
    let value = query.evaluate(
        &doc.src,
        &doc.index,
        &std::sync::atomic::AtomicBool::new(false),
    )?;
    let took = t.elapsed();
    match value {
        Value::Nodes(nodes) => {
            for n in nodes.iter().take(limit) {
                let line = doc.line_of(n.span(&doc.src, &doc.index).start as u64) + 1;
                let path = n.path(&doc.src, &doc.index);
                let value = n.value(&doc.src, &doc.index, XPATH_VALUE_CHARS);
                if value.is_empty() {
                    println!("{line:>8}: {path}");
                } else {
                    println!("{line:>8}: {path}  {value}");
                }
            }
            let noun = if nodes.len() == 1 { "node" } else { "nodes" };
            println!("{} {noun} in {}", nodes.len(), ms(took));
        }
        other => {
            println!("{}", other.to_text().unwrap_or_default());
            let kind = match other {
                Value::Number(_) => "a number",
                Value::String(_) => "a string",
                _ => "a boolean",
            };
            println!("{kind}, in {}", ms(took));
        }
    }
    Ok(())
}

/// `validate` (XSD-10): the exit status, 0 valid, 1 not valid, 2 not validated.
fn validate(file: &Path, schemas: Vec<PathBuf>) -> anyhow::Result<i32> {
    let doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    let list = match xml_atlas_mcp::bridge::settings_file() {
        Some(settings) => SchemaList::load(settings.parent().unwrap_or(Path::new(".")))?,
        None => SchemaList::default(),
    };
    let sources = if schemas.is_empty() {
        schema::sources(&doc, &list)
    } else {
        Sources::Listed(schemas)
    };
    if sources == Sources::None {
        anyhow::bail!(
            "no schema for {}: it names none, and none in File > Settings > Schemas is on and \
             for it; give one with --schema",
            file.display()
        );
    }
    let t = Instant::now();
    let (read, outcome) = schema::check(&doc, &sources, &list.web);
    let took = t.elapsed();
    let print = |p: &xml_atlas_engine::problems::Problem| {
        let line = doc.line_of(p.offset) + 1;
        let column = doc.column_of(p.offset) + 1;
        println!("{}:{line}:{column}: {}", file.display(), p.message);
    };
    read.problems.iter().for_each(print);
    match outcome {
        schema::Outcome::Checked { problems, more } => {
            problems.iter().for_each(print);
            let errors = problems.len() + more;
            let against = read.names.join(", ");
            if more > 0 {
                println!("... and {more} more");
            }
            if errors == 0 && read.problems.is_empty() {
                println!("valid against {against}, in {}", ms(took));
                Ok(0)
            } else {
                let noun = if errors == 1 { "error" } else { "errors" };
                println!("{errors} schema {noun} against {against}, in {}", ms(took));
                Ok(if errors == 0 { 2 } else { 1 })
            }
        }
        schema::Outcome::NotWellFormed => {
            for p in doc.problems() {
                print(&p);
            }
            println!("not validated: the document is not well-formed");
            Ok(2)
        }
        schema::Outcome::NoSchema | schema::Outcome::Stopped => {
            println!("not validated: no schema could be used");
            Ok(2)
        }
    }
}

fn structure(file: &Path) -> anyhow::Result<()> {
    let doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    let t = Instant::now();
    let s = Structure::walk(
        &doc.src,
        &doc.index,
        &std::sync::atomic::AtomicBool::new(false),
    )?;
    let took = t.elapsed();
    // Depth first: each path, then its children in the order they were met.
    let mut todo: Vec<PathId> = s.roots.iter().rev().copied().collect();
    while let Some(p) = todo.pop() {
        let info = &s.paths[p as usize];
        let mut line = format!(
            "{}{} \u{d7}{}",
            "  ".repeat(info.depth as usize - 1),
            String::from_utf8_lossy(&info.name),
            info.count
        );
        for a in &info.attributes {
            line.push_str(" @");
            line.push_str(&String::from_utf8_lossy(a));
        }
        if info.text {
            line.push_str(" (text)");
        }
        println!("{line}");
        todo.extend(info.children.iter().rev());
    }
    let noun = if s.paths.len() == 1 { "path" } else { "paths" };
    println!("{} {noun} in {}", s.paths.len(), ms(took));
    if s.capped {
        println!("stopped at {MAX_PATHS} paths: deeper elements are left out");
    }
    Ok(())
}

/// The rules for `file`, with their file.
fn load_rules(file: &Path, rules: Option<PathBuf>) -> anyhow::Result<(PathBuf, Rules)> {
    let path = rules_path(file, rules)?;
    let rules = Rules::read(&path).with_context(|| format!("reading {}", path.display()))?;
    Ok((path, rules))
}

/// The rules file for `file`: `rules`, or the one Settings > References uses for it
/// (REF-13). Tools > References > Resolve references does not count here (REF-12).
fn rules_path(file: &Path, rules: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    if let Some(path) = rules {
        return Ok(path);
    }
    let settings =
        xml_atlas_mcp::bridge::settings_file().context("there is no configuration folder")?;
    let folder = RulesFolder::new(settings.parent().unwrap_or(Path::new(".")));
    let library = folder.load();
    if let Some(e) = library.error {
        anyhow::bail!(e);
    }
    let entry = library.for_document(Some(file)).with_context(|| {
        format!(
            "no rules file in {} is on and for {}; switch one on in File > Settings > \
             References, or give one with --rules",
            folder.path().display(),
            file.display()
        )
    })?;
    Ok(entry.path.clone())
}

/// `references --check` (REF-14), the same check as the rules editor's.
fn check_rules(file: &Path, rules: Option<PathBuf>) -> anyhow::Result<()> {
    let path = rules_path(file, rules)?;
    let doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let report = references::check::check(&text, Some(&doc));
    for f in &report.findings {
        let kind = match f.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let (line, column) = (f.line, f.column);
        println!("{}:{line}:{column}: {kind}: {}", path.display(), f.message);
    }
    for c in &report.counts {
        println!("{:>8}  {}", c.places, c.rule);
    }
    let errors = report.errors();
    let warnings = report.findings.len() - errors;
    println!(
        "{errors} error(s), {warnings} warning(s) in {}",
        path.display()
    );
    anyhow::ensure!(errors == 0, "the rules have errors");
    Ok(())
}

/// References (REF-4), the same check as the GUI's problems list.
fn check_references(file: &Path, rules: Option<PathBuf>, limit: usize) -> anyhow::Result<()> {
    let doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    let (rules_path, rules) = load_rules(file, rules)?;
    let root = doc
        .index
        .root_element()
        .context("the document has no root element")?;
    let t = Instant::now();
    let refs = references::references(&doc, &rules, root);
    let (mut found, mut skipped, mut runtime, mut elsewhere, mut missing) = (0, 0, 0, 0, 0);
    for r in &refs {
        match references::resolve(&doc, &rules, r, r.site).resolution {
            Resolution::Nodes(_) | Resolution::Value(_) => found += 1,
            Resolution::Skipped => skipped += 1,
            Resolution::Runtime(_) => runtime += 1,
            Resolution::Elsewhere(_) => elsewhere += 1,
            Resolution::Unresolved(why) => {
                if missing < limit {
                    let line = doc.line_of(r.span.start as u64) + 1;
                    println!("{line:>8}: {:?} {why}", r.expr);
                }
                missing += 1;
            }
        }
    }
    println!(
        "{} references in {} (rules: {}): {found} found, {missing} find nothing, {runtime} \
         known only at run time, {elsewhere} resolved where imported, {skipped} skipped",
        refs.len(),
        ms(t.elapsed()),
        rules_path.display()
    );
    Ok(())
}

/// Preview (REF-5), the same text as the GUI's preview pane.
fn preview(
    file: &Path,
    path: &str,
    rules: Option<PathBuf>,
    sections: &[String],
    repeat: bool,
) -> anyhow::Result<()> {
    let doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
    let (_, rules) = load_rules(file, rules)?;
    let id = command::resolve(&doc, path)?;
    let mut choices = Vec::new();
    for s in sections {
        let section = command::resolve(&doc, s)?;
        choices.push(
            references::choice_for(&doc, &rules, section).with_context(|| {
                format!("{s} is not a section of a nearest context in the rules")
            })?,
        );
    }
    let mut p = references::preview_with(&doc, &rules, id, references::PREVIEW_LIMIT, &choices);
    // Expanded as the pane starts: where the rules have a `repeat` that is switched on.
    if let Some(rule) = rules.repeat().filter(|r| repeat && r.enabled) {
        p = xml_atlas_engine::repeat::expand(&p, rule, references::PREVIEW_LIMIT);
    }
    println!("{}", p.text);
    eprintln!(
        "{} references, {} not resolved{}",
        p.references,
        p.unresolved,
        if p.cut { ", cut" } else { "" }
    );
    Ok(())
}

/// The source bytes of the element at `within`, its tags included, or the whole file.
fn within_range(
    doc: &Document,
    file: &Path,
    within: Option<&str>,
) -> anyhow::Result<std::ops::Range<usize>> {
    match within {
        Some(path) => {
            if let Some(e) = &doc.index.error {
                anyhow::bail!("{} is not well-formed: {e}", file.display());
            }
            Ok(doc.index.node(command::resolve(doc, path)?).span())
        }
        None => Ok(0..doc.src.len()),
    }
}

/// Prints the differences of two files and exits with 1 when there are any (DIFF-6).
fn diff(
    files: &[PathBuf],
    revs: &[String],
    options: &xml_atlas_engine::diff::DiffOptions,
) -> anyhow::Result<()> {
    let ((left, left_label), (right, right_label)) = diff_sides(files, revs)?;
    xml_atlas_engine::diff::comparable(&left, &right)?;
    let started = Instant::now();
    let result = xml_atlas_engine::diff::compare(&left, &right, options);
    for (label, error) in [
        (&left_label, &result.left_error),
        (&right_label, &result.right_error),
    ] {
        if let Some(e) = error {
            eprintln!("{label}: not well-formed, compared as far as it goes: {e}");
        }
    }
    for d in &result.differences {
        println!("{d}");
    }
    log::info!("compared in {:?}", started.elapsed());
    if result.truncated {
        println!(
            "... more differences, not listed (--limit {})",
            options.max_differences
        );
    }
    if !result.is_equal() {
        std::process::exit(1);
    }
    Ok(())
}

/// Takes differences of `source` into `target` and prints the result, or writes it (DIFF-21).
fn merge(
    target: &Path,
    source: &Path,
    take: &[usize],
    output: Option<&Path>,
) -> anyhow::Result<()> {
    use std::io::Write as _;
    use xml_atlas_engine::diff::{DiffOptions, Side, compare};
    use xml_atlas_engine::merge;
    let open =
        |file: &Path| Document::open(file).with_context(|| format!("opening {}", file.display()));
    let (mut target_doc, source_doc) = (open(target)?, open(source)?);
    anyhow::ensure!(
        target_doc.kind == xml_atlas_engine::DocKind::Xml
            && source_doc.kind == xml_atlas_engine::DocKind::Xml,
        "merge is for XML files; JSON and TOML files can be compared with diff (DATA-22)"
    );
    // Every difference listed: a merge of some of them would be a merge of the wrong ones.
    let options = DiffOptions {
        max_differences: usize::MAX,
        ..DiffOptions::default()
    };
    let comparison = compare(&target_doc, &source_doc, &options);
    if !comparison.is_equal() {
        let edit = if take.is_empty() {
            merge::take_all(&target_doc, &source_doc, &comparison, Side::Left)
        } else {
            // Numbered from 1, as `diff` lists them.
            let indexes: Vec<usize> = take.iter().map(|n| n.wrapping_sub(1)).collect();
            merge::take_some(&target_doc, &source_doc, &comparison, Side::Left, &indexes)
        }
        .map_err(|e| match e {
            merge::MergeError::NoSuchDifference(i) => anyhow::anyhow!(
                "there is no difference {}: {} are listed",
                i.wrapping_add(1),
                comparison.differences.len()
            ),
            other => anyhow::Error::new(other),
        })?;
        target_doc.apply(edit)?;
    }
    let bytes = target_doc.encoded()?;
    match output {
        Some(path) => xml_atlas_engine::save_atomic(path, &bytes)
            .with_context(|| format!("writing {}", path.display()))?,
        None => std::io::stdout().write_all(&bytes)?,
    }
    Ok(())
}

/// Merges `mine` and `theirs`, changed from `base`, and prints the result, or writes it
/// (DIFF-33). With conflicts it lists them and exits with 1.
fn merge3(files: [&Path; 3], output: Option<&Path>) -> anyhow::Result<()> {
    use std::io::Write as _;
    use xml_atlas_engine::merge3;
    let open =
        |file: &Path| Document::open(file).with_context(|| format!("opening {}", file.display()));
    let [base, mine, theirs] = files;
    let (base, mut mine, theirs) = (open(base)?, open(mine)?, open(theirs)?);
    anyhow::ensure!(
        [&base, &mine, &theirs]
            .iter()
            .all(|d| d.kind == xml_atlas_engine::DocKind::Xml),
        "merge3 is for XML files (DATA-22)"
    );
    let started = Instant::now();
    let merged = merge3::merge3(&base, &mine, &theirs)?;
    log::info!("compared in {:?}", started.elapsed());
    let conflicts = merged.conflicts().count();
    if conflicts > 0 {
        for (_, conflict) in merged.conflicts() {
            eprintln!("conflict: {conflict}");
        }
        eprintln!("{conflicts} conflict(s); nothing was merged");
        std::process::exit(1);
    }
    if let Some(edit) = merged.edit(&base, &mine, &theirs, &Default::default())? {
        mine.apply(edit)?;
    }
    log::info!("merged in {:?}", started.elapsed());
    let bytes = mine.encoded()?;
    match output {
        Some(path) => xml_atlas_engine::save_atomic(path, &bytes)
            .with_context(|| format!("writing {}", path.display()))?,
        None => std::io::stdout().write_all(&bytes)?,
    }
    Ok(())
}

/// The two documents of a `diff`, each with a name for messages (DIFF-6, DIFF-13).
fn diff_sides(
    files: &[PathBuf],
    revs: &[String],
) -> anyhow::Result<((Document, String), (Document, String))> {
    use xml_atlas_engine::git;
    let open =
        |file: &Path| Document::open(file).with_context(|| format!("opening {}", file.display()));
    if revs.is_empty() && files.len() == 2 {
        let (a, b) = (&files[0], &files[1]);
        return Ok((
            (open(a)?, a.display().to_string()),
            (open(b)?, b.display().to_string()),
        ));
    }
    anyhow::ensure!(
        files.len() == 1 && revs.len() <= 2,
        "give two files, or one file with at most two --rev"
    );
    let file = &files[0];
    let in_git = git::locate(file).with_context(|| format!("{}", file.display()))?;
    let at = |rev: &str| -> anyhow::Result<(Document, String)> {
        let bytes = in_git
            .at(rev, None)
            .with_context(|| format!("{} at {rev}", in_git.path()))?;
        Ok((
            Document::from_bytes_as(xml_atlas_engine::DocKind::of_path(file), bytes),
            format!("{}@{rev}", file.display()),
        ))
    };
    let working =
        || -> anyhow::Result<(Document, String)> { Ok((open(file)?, file.display().to_string())) };
    Ok(match revs {
        [] => (at("HEAD")?, working()?),
        [rev] => (at(rev)?, working()?),
        [a, b] => (at(a)?, at(b)?),
        _ => unreachable!("checked above"),
    })
}

fn stats(file: &PathBuf, repeat: u32) -> anyhow::Result<()> {
    let mut runs = Vec::with_capacity(repeat as usize);
    let mut last = None;
    for _ in 0..repeat {
        // Drop the previous document first so peak memory reflects one copy.
        drop(last.take());
        let doc = Document::open(file).with_context(|| format!("opening {}", file.display()))?;
        runs.push(doc.timings);
        last = Some(doc);
    }
    let doc = last.expect("repeat >= 1");
    let s = doc.stats();
    println!("file          {}", file.display());
    println!("size          {}", mib(s.bytes));
    if let Some(enc) = doc.encoding() {
        println!("encoding      {} (converted to UTF-8)", enc.label);
    }
    println!("lines         {}", s.lines);
    println!(
        "nodes         {} ({} elements, max depth {})",
        s.nodes, s.elements, s.max_depth
    );
    println!("index memory  {}", mib(s.index_memory));
    if let Some(err) = &s.error {
        println!("parse error   {err}");
    }
    runs.sort_by_key(|t| t.total());
    let best = runs[0];
    let median = runs[runs.len() / 2];
    match best.together {
        Some(together) => println!(
            "open (best)   {:>9} total = read {} + decode {} + {} for index {} alongside lines {}",
            ms(best.total()),
            ms(best.read),
            ms(best.decode),
            ms(together),
            ms(best.index),
            ms(best.lines)
        ),
        None => println!(
            "open (best)   {:>9} total = read {} + decode {} + index {} + lines {}",
            ms(best.total()),
            ms(best.read),
            ms(best.decode),
            ms(best.index),
            ms(best.lines)
        ),
    }
    if repeat > 1 {
        println!("open (median) {:>9} over {repeat} runs", ms(median.total()));
    }
    let secs = best.index.as_secs_f64();
    if secs > 0.0 {
        println!(
            "index speed   {:.0} MiB/s",
            s.bytes as f64 / 1048576.0 / secs
        );
    }
    Ok(())
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / 1048576.0)
}

fn ms(d: Duration) -> String {
    format!("{:.1} ms", d.as_secs_f64() * 1000.0)
}
