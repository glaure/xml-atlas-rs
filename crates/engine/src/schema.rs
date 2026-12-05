//! Validation against an XML Schema (`docs/spec/schema.md`, XSD-1 to XSD-12; D51).
//!
//! Which schemas apply to a document ([`sources`]), reading them ([`compile`]) and checking a
//! document's text against them ([`validate`]). The window, the CLI and the MCP tools call
//! these (`AGENTS.md` rule 4). The checking is the `xsd-schema` crate's: it reads the text
//! with a streaming reader of its own, so memory does not grow with the file. Nothing here
//! changes the document (XSD-7), and nothing is fetched from the network (XSD-8): the crate
//! has no way to, and an address is read only from the local copy the list maps it to.

use std::cell::RefCell;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use serde_json::{Value, json};
use xsd_schema::validation::{
    DriveWithError, SchemaValidator, ValidationError, ValidationEventHandler, ValidationFlags,
    ValidationSink, ValidationSubject, ValidationWarning, drive_quick_xml_with,
};
use xsd_schema::{LocationRequest, SchemaResolver, SchemaSet, SchemaSetBuilder};

use crate::Document;
use crate::problems::{Message, Problem, Severity};
use crate::rules_folder::{applies, resolved};

/// At most this many validation errors are listed (XSD-4); the rest are counted.
pub const MAX_ERRORS: usize = 1000;
/// The list of schemas and web addresses, in the configuration folder (XSD-2).
const LIST: &str = "schemas.json";
/// The namespace of `xsi:schemaLocation` and `xsi:noNamespaceSchemaLocation`.
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// The namespace of `vc:minVersion` on a schema (XSD-9).
const VERSIONING: &str = "http://www.w3.org/2007/XMLSchema-versioning";
/// Locations that would need the network (XSD-8).
const WEB_SCHEMES: [&str; 3] = ["http:", "https:", "ftp:"];

/// Settings > Schemas (XSD-2): the schemas, each where it is on disk, and the local copies of
/// web addresses. Kept in `schemas.json` beside the settings file, so that the CLI and the
/// MCP tools read the same list as the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SchemaList {
    pub schemas: Vec<ListedSchema>,
    pub web: Vec<WebAddress>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedSchema {
    pub path: PathBuf,
    pub on: bool,
    /// The documents it is for: patterns separated by `;`, as for rules files (REF-13).
    pub use_for: String,
}

/// A web address read from a local folder or file: `prefix` is the start of the address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebAddress {
    pub prefix: String,
    pub local: PathBuf,
}

/// Why `schemas.json` cannot be read or written.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    /// `error` is the operating system's message.
    #[error("{path}: {error}")]
    Io { path: PathBuf, error: String },
    #[error("{path} cannot be read, so it is left as it is: {reason}")]
    Invalid { path: PathBuf, reason: String },
}

/// Where a document's schemas come from (XSD-1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sources {
    /// No schema: the document is not validated.
    None,
    /// The first schema of Settings > Schemas that is on and for the document, or the
    /// schemas the CLI was given.
    Listed(Vec<PathBuf>),
    /// The locations the root element names, in its order.
    Named(Vec<Named>),
}

/// A location the root element names in `xsi:schemaLocation` or
/// `xsi:noNamespaceSchemaLocation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub namespace: Option<String>,
    pub location: String,
    /// The attribute that names it, for its problem (XSD-5).
    pub offset: u64,
}

/// Why a schema cannot be used (XSD-5). Its words are the English the CLI and the MCP tools
/// give; the window words each case in its own language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    NotFound,
    /// The operating system's message.
    Unreadable(String),
    /// The validator's message, with the line in the schema where it knows it.
    Invalid(String),
    /// An address on the web that no line of Settings > Schemas maps (XSD-8).
    NotFetched,
    /// A relative location in a document that has no folder yet.
    NoFolder,
}

/// The schemas for one document, read and ready to validate against. They can move to
/// another thread but not be shared: the validator keeps caches inside.
pub struct Schemas {
    /// What they were read for, to tell when to read them again.
    pub sources: Sources,
    set: Option<Box<SchemaSet>>,
    /// Schemas that cannot be used (XSD-5), as problems of the document.
    pub problems: Vec<Problem>,
    /// The file name of each schema read at the top, for the status bar (XSD-6).
    pub names: Vec<String>,
    /// Every file read, with its time of change then.
    files: Vec<(PathBuf, Option<SystemTime>)>,
    /// Read as XSD 1.1, so assertions are evaluated (XSD-9).
    xsd11: bool,
}

/// What a run found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The schema errors, at most [`MAX_ERRORS`], and how many more there are.
    Checked { problems: Vec<Problem>, more: usize },
    /// The document is not well-formed, so it was not validated (XSD-4).
    NotWellFormed,
    /// Asked to stop: a newer text is on its way (XSD-3).
    Stopped,
    /// No schema could be used.
    NoSchema,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::Unreadable(e) => write!(f, "cannot be read: {e}"),
            Self::Invalid(e) => write!(f, "is not a valid schema: {e}"),
            Self::NotFetched => f.write_str(
                "was not loaded: XML Atlas does not fetch schemas. Map the address to a local \
                 copy in Settings > Schemas",
            ),
            Self::NoFolder => {
                f.write_str("cannot be found: the document has not been saved, so it has no folder")
            }
        }
    }
}

impl SchemaList {
    /// The list's file in `config`, the folder of the settings file.
    pub fn file(config: &Path) -> PathBuf {
        config.join(LIST)
    }

    /// Reads the list; an empty one when there is no file yet.
    pub fn load(config: &Path) -> Result<Self, ListError> {
        let path = Self::file(config);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(io_error(&path, &e)),
        };
        let invalid = |reason: &str| ListError::Invalid {
            path: path.clone(),
            reason: reason.to_owned(),
        };
        let value: Value = serde_json::from_slice(&bytes).map_err(|e| invalid(&e.to_string()))?;
        let list = |key: &str| value.get(key).and_then(Value::as_array).cloned();
        let schemas = list("schemas")
            .unwrap_or_default()
            .iter()
            .map(|s| {
                Some(ListedSchema {
                    path: PathBuf::from(s.get("path")?.as_str()?),
                    on: s.get("on")?.as_bool()?,
                    use_for: s.get("use_for")?.as_str()?.to_owned(),
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| invalid("a schema in it lacks path, on or use_for"))?;
        let web = list("web")
            .unwrap_or_default()
            .iter()
            .map(|w| {
                Some(WebAddress {
                    prefix: w.get("address")?.as_str()?.to_owned(),
                    local: PathBuf::from(w.get("local")?.as_str()?),
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| invalid("a web address in it lacks address or local"))?;
        Ok(Self { schemas, web })
    }

    /// Writes the list, atomically.
    pub fn save(&self, config: &Path) -> Result<(), ListError> {
        let path = Self::file(config);
        let schemas: Vec<Value> = self
            .schemas
            .iter()
            .map(|s| json!({"path": s.path, "on": s.on, "use_for": s.use_for}))
            .collect();
        let web: Vec<Value> = self
            .web
            .iter()
            .map(|w| json!({"address": w.prefix, "local": w.local}))
            .collect();
        fs::create_dir_all(config).map_err(|e| io_error(config, &e))?;
        let text = format!("{:#}\n", json!({ "schemas": schemas, "web": web }));
        crate::save_atomic(&path, text.as_bytes()).map_err(|e| io_error(&path, &e))
    }

    /// The schema used for `document` (XSD-1): the first that is on and whose patterns name
    /// it. `None` for none.
    pub fn for_document(&self, document: Option<&Path>) -> Option<&ListedSchema> {
        let resolved = document.map(resolved);
        self.schemas
            .iter()
            .find(|s| s.on && applies(&s.use_for, resolved.as_deref()))
    }
}

/// Where `doc`'s schemas come from (XSD-1): the list first, then what the root element
/// names. Reads only the root element's start tag.
pub fn sources(doc: &Document, list: &SchemaList) -> Sources {
    if let Some(listed) = list.for_document(doc.path.as_deref()) {
        return Sources::Listed(vec![listed.path.clone()]);
    }
    let named = named(doc);
    if named.is_empty() {
        Sources::None
    } else {
        Sources::Named(named)
    }
}

/// Reads the schemas of `sources` for the document at `document` (`None` for one never
/// saved), with the local copies of web addresses in `web`. A schema that cannot be used is
/// a problem at `root`, the root element's start, or at the attribute that names it.
pub fn compile(
    sources: &Sources,
    document: Option<&Path>,
    web: &[WebAddress],
    root: u64,
) -> Schemas {
    let mut out = Schemas {
        sources: sources.clone(),
        set: None,
        problems: Vec::new(),
        names: Vec::new(),
        files: Vec::new(),
        xsd11: false,
    };
    let folder = document.and_then(Path::parent).map(resolved);
    // Each top-level schema: where it is read from, and where its problem goes.
    let mut tops: Vec<(String, PathBuf, u64)> = Vec::new();
    match sources {
        Sources::None => return out,
        Sources::Listed(paths) => {
            for path in paths {
                tops.push((path.display().to_string(), path.clone(), root));
            }
        }
        Sources::Named(named) => {
            for n in named {
                let local = if is_web(&n.location) {
                    match map_web(&n.location, web) {
                        Some(local) => local,
                        None => {
                            out.problems
                                .push(unusable(n.offset, &n.location, Fault::NotFetched));
                            continue;
                        }
                    }
                } else {
                    match local_path(&n.location, folder.as_deref()) {
                        Some(path) => path,
                        None => {
                            out.problems
                                .push(unusable(n.offset, &n.location, Fault::NoFolder));
                            continue;
                        }
                    }
                };
                tops.push((n.location.clone(), local, n.offset));
            }
        }
    }
    let mut readable = Vec::new();
    for (shown, path, offset) in tops {
        match fs::read(&path) {
            Ok(bytes) => readable.push((shown, path, offset, bytes)),
            Err(e) => {
                let fault = if e.kind() == io::ErrorKind::NotFound {
                    Fault::NotFound
                } else {
                    Fault::Unreadable(e.to_string())
                };
                out.files.push((path.clone(), None));
                out.problems.push(unusable(offset, &shown, fault));
            }
        }
    }
    if readable.is_empty() {
        return out;
    }
    let xsd11 = readable.iter().any(|(_, _, _, bytes)| asks_for_1_1(bytes));
    out.xsd11 = xsd11;
    // Addresses on the web that nothing maps: said plainly, rather than as the validator's
    // "could not be read" (XSD-8).
    let mut seen = Vec::new();
    let mut not_fetched = Vec::new();
    for (_, path, _, _) in &readable {
        web_directives(path, web, &mut seen, &mut not_fetched);
    }
    for location in &not_fetched {
        out.problems
            .push(unusable(readable[0].2, location, Fault::NotFetched));
    }
    let mut builder = if xsd11 {
        SchemaSetBuilder::xsd11()
    } else {
        SchemaSetBuilder::new()
    };
    let web_map = web.to_vec();
    builder.set_location_rewriter(move |request: &LocationRequest<'_>, _: &SchemaResolver| {
        map_web(request.location, &web_map).map(|p| p.to_string_lossy().into_owned())
    });
    for (shown, path, offset, _) in &readable {
        match builder.try_add(&path.to_string_lossy()) {
            Ok(_) => {
                out.names.push(file_name(path));
                out.files.push((path.clone(), modified(path)));
            }
            Err(e) => out
                .problems
                .push(unusable(*offset, shown, Fault::Invalid(e.to_string()))),
        }
    }
    if out.names.is_empty() {
        return out;
    }
    let first = readable[0].2;
    match builder.compile() {
        Ok(compiled) => {
            for failure in compiled.directive_failures() {
                let location = failure.schema_location().unwrap_or_default().to_owned();
                if !not_fetched.contains(&location) {
                    let why = Fault::Invalid(failure.error().to_string());
                    out.problems.push(unusable(first, &location, why));
                }
            }
            for doc in &compiled.schema_set.documents {
                let path = file_path(&doc.base_uri);
                if path.is_absolute() && !out.files.iter().any(|(p, _)| *p == path) {
                    let time = modified(&path);
                    out.files.push((path, time));
                }
            }
            out.set = Some(Box::new(compiled.into_schema_set()));
        }
        Err(e) => {
            out.names.clear();
            // An unmapped address is most likely why; the validator's words would repeat it.
            if not_fetched.is_empty() {
                let why = Fault::Invalid(e.to_string());
                out.problems.push(unusable(first, &readable[0].0, why));
            }
        }
    }
    out
}

/// The file a location the document names is read from: as it is when absolute, else in
/// the document's folder. `None` for an address on the web, and for a relative location in a
/// document that has no folder. The MCP tools check it against the folders an agent may read
/// (D54).
pub fn named_file(location: &str, document: Option<&Path>) -> Option<PathBuf> {
    if is_web(location) {
        return None;
    }
    let folder = document.and_then(Path::parent).map(resolved);
    local_path(location, folder.as_deref())
}

/// Reads the schemas `sources` gives for `doc` and validates it once: for the CLI and the MCP
/// tools. The window keeps the schemas between runs instead.
pub fn check(doc: &Document, sources: &Sources, web: &[WebAddress]) -> (Schemas, Outcome) {
    let root = doc
        .index
        .root_element()
        .map_or(0, |r| doc.index.node(r).start);
    let schemas = compile(sources, doc.path.as_deref(), web, root);
    let outcome = validate(&schemas, &doc.src, &AtomicBool::new(false));
    (schemas, outcome)
}

/// Validates `src`, a document's text in UTF-8, against `schemas` (XSD-3, XSD-4). Checks
/// `stop` at each element and gives up when it is set.
pub fn validate(schemas: &Schemas, src: &[u8], stop: &AtomicBool) -> Outcome {
    let Some(set) = &schemas.set else {
        return Outcome::NoSchema;
    };
    let shared = Rc::new(RefCell::new(Found::default()));
    let flags = if schemas.xsd11 {
        ValidationFlags::default() | ValidationFlags::PROCESS_ASSERTIONS
    } else {
        ValidationFlags::default()
    };
    let validator = SchemaValidator::new(set, flags);
    let mut runtime = validator.start_run(Sink(Rc::clone(&shared)));
    let mut handler = Spans {
        found: Rc::clone(&shared),
        stop,
    };
    let result = drive_quick_xml_with(src, &mut runtime, set, &mut handler);
    match result {
        Ok(_) => {
            if let Err(e) = runtime.end_validation() {
                shared.borrow_mut().error(e);
            }
        }
        Err(DriveWithError::Hook(Stop)) => return Outcome::Stopped,
        Err(DriveWithError::NotWellFormed(_)) => return Outcome::NotWellFormed,
        Err(e) => log::warn!("validation ended early: {e}"),
    }
    drop(runtime);
    let found = shared.take();
    let mut problems: Vec<Problem> = found
        .errors
        .into_iter()
        .map(|(at, attribute, severity, text)| Problem {
            severity,
            offset: attribute
                .and_then(|name| attribute_offset(src, at, &name))
                .unwrap_or(at) as u64,
            message: Message::Schema(text),
        })
        .collect();
    problems.sort_by_key(|p| p.offset);
    Outcome::Checked {
        problems,
        more: found.more,
    }
}

impl Schemas {
    /// Whether a file read changed on disk since, or one that was missing is there now
    /// (XSD-3).
    pub fn changed_on_disk(&self) -> bool {
        self.files
            .iter()
            .any(|(path, time)| modified(path) != *time)
    }

    /// Every file read, with its time of change then: for a window that looks for a change
    /// without reading the schemas again.
    pub fn files(&self) -> Vec<(PathBuf, Option<SystemTime>)> {
        self.files.clone()
    }

    /// Whether there is anything to validate against.
    pub fn usable(&self) -> bool {
        self.set.is_some()
    }
}

/// What the sink and the handler share during a run.
#[derive(Default)]
struct Found {
    /// The start of each element open now.
    open: Vec<usize>,
    /// Each error: its element's start, the attribute it is about, and its words.
    errors: Vec<(usize, Option<String>, Severity, String)>,
    more: usize,
}

struct Sink(Rc<RefCell<Found>>);

struct Spans<'a> {
    found: Rc<RefCell<Found>>,
    stop: &'a AtomicBool,
}

/// The handler's reason to end a run.
#[derive(Debug)]
struct Stop;

impl Found {
    fn error(&mut self, e: ValidationError) {
        let attribute = match e.subject() {
            Some(ValidationSubject::Attribute(name)) => Some(name.local_name().to_owned()),
            _ => None,
        };
        self.push(attribute, Severity::Error, e.message);
    }

    fn push(&mut self, attribute: Option<String>, severity: Severity, text: String) {
        if self.errors.len() >= MAX_ERRORS {
            self.more += 1;
            return;
        }
        let at = self.open.last().copied().unwrap_or(0);
        self.errors.push((at, attribute, severity, text));
    }
}

impl ValidationSink for Sink {
    fn on_error(&mut self, error: ValidationError) {
        self.0.borrow_mut().error(error);
    }

    fn on_warning(&mut self, warning: ValidationWarning) {
        // Warnings about the instance only: those about the schema have no subject.
        if warning.subject().is_some() {
            self.0
                .borrow_mut()
                .push(None, Severity::Warning, warning.message);
        }
    }
}

impl ValidationEventHandler for Spans<'_> {
    type Error = Stop;

    fn on_element_start_offset(&mut self, byte_pos: usize) -> Result<(), Stop> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Stop);
        }
        self.found.borrow_mut().open.push(byte_pos);
        Ok(())
    }

    fn on_element_end_offset(&mut self, _byte_pos: usize) -> Result<(), Stop> {
        self.found.borrow_mut().open.pop();
        Ok(())
    }
}

/// The locations the root element names, with the offset of the attribute of each.
fn named(doc: &Document) -> Vec<Named> {
    let index = &doc.index;
    let Some(root) = index.root_element() else {
        return Vec::new();
    };
    let src = &doc.src[..];
    let pairs: Vec<(&[u8], &[u8])> = index.attribute_pairs(src, root).collect();
    let spans = index.attribute_spans(src, root);
    let prefixes: Vec<&[u8]> = pairs
        .iter()
        .filter(|(_, value)| *value == XSI.as_bytes())
        .filter_map(|(name, _)| name.strip_prefix(b"xmlns:"))
        .collect();
    let mut out = Vec::new();
    for ((name, value), span) in pairs.iter().zip(&spans) {
        let Some((prefix, local)) = split_name(name) else {
            continue;
        };
        if !prefixes.contains(&prefix) {
            continue;
        }
        let value = xml_atlas_xml::unescape(value);
        let offset = span.start as u64;
        match local {
            b"noNamespaceSchemaLocation" => {
                if let Some(location) = value.split_whitespace().next() {
                    out.push(Named {
                        namespace: None,
                        location: location.to_owned(),
                        offset,
                    });
                }
            }
            b"schemaLocation" => {
                let words: Vec<&str> = value.split_whitespace().collect();
                for pair in words.as_chunks::<2>().0 {
                    out.push(Named {
                        namespace: Some(pair[0].to_owned()),
                        location: pair[1].to_owned(),
                        offset,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

fn split_name(name: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = name.iter().position(|&b| b == b':')?;
    Some((&name[..colon], &name[colon + 1..]))
}

/// Where in the start tag at `tag` the attribute with the local name `local` starts.
fn attribute_offset(src: &[u8], tag: usize, local: &str) -> Option<usize> {
    let ws = |b: u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n');
    let mut i = tag + 1;
    while i < src.len() && !ws(src[i]) && src[i] != b'>' && src[i] != b'/' {
        i += 1;
    }
    loop {
        while i < src.len() && ws(src[i]) {
            i += 1;
        }
        if i >= src.len() || src[i] == b'>' || src[i] == b'/' {
            return None;
        }
        let start = i;
        while i < src.len() && !ws(src[i]) && src[i] != b'=' {
            i += 1;
        }
        let name = &src[start..i];
        let name_local = split_name(name).map_or(name, |(_, l)| l);
        if name_local == local.as_bytes() {
            return Some(start);
        }
        let quote = src[i..].iter().position(|&b| b == b'"' || b == b'\'')? + i;
        let end = src[quote + 1..].iter().position(|&b| b == src[quote])? + quote + 1;
        i = end + 1;
    }
}

/// Whether a schema's root element says `vc:minVersion="1.1"` or more (XSD-9). Reads up to
/// the first start tag.
fn asks_for_1_1(bytes: &[u8]) -> bool {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_reader(bytes);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(tag) | Event::Empty(tag)) => {
                let attrs: Vec<(Vec<u8>, String)> = tag
                    .attributes()
                    .with_checks(false)
                    .flatten()
                    .map(|a| (a.key.as_ref().as_bytes().to_vec(), a.value.into_owned()))
                    .collect();
                let prefixes: Vec<&[u8]> = attrs
                    .iter()
                    .filter(|(_, v)| v == VERSIONING)
                    .filter_map(|(k, _)| k.strip_prefix(b"xmlns:"))
                    .collect();
                return attrs.iter().any(|(k, v)| {
                    split_name(k).is_some_and(|(p, l)| {
                        prefixes.contains(&p)
                            && l == b"minVersion"
                            && v.trim().parse::<f32>().is_ok_and(|n| n >= 1.1)
                    })
                });
            }
            Ok(Event::Eof) | Err(_) => return false,
            Ok(_) => {}
        }
    }
}

/// Follows the includes, imports, redefines and overrides of the schema at `path` through
/// local files, and collects the web addresses among them that no line of `web` maps.
fn web_directives(path: &Path, web: &[WebAddress], seen: &mut Vec<PathBuf>, out: &mut Vec<String>) {
    use quick_xml::events::Event;
    if seen.contains(&path.to_path_buf()) || seen.len() > 1000 {
        return;
    }
    seen.push(path.to_path_buf());
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let mut reader = quick_xml::Reader::from_reader(&bytes[..]);
    let mut buf = Vec::new();
    let mut next = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(tag) | Event::Empty(tag)) => {
                let local = tag.local_name();
                if !matches!(
                    local.as_ref(),
                    "include" | "import" | "redefine" | "override"
                ) {
                    continue;
                }
                let Some(location) = tag
                    .attributes()
                    .with_checks(false)
                    .flatten()
                    .find(|a| a.key.as_ref() == "schemaLocation")
                    .map(|a| a.value.trim().to_owned())
                else {
                    continue;
                };
                if is_web(&location) {
                    match map_web(&location, web) {
                        Some(local) => next.push(local),
                        None if !out.contains(&location) => out.push(location),
                        None => {}
                    }
                } else if let Some(folder) = path.parent() {
                    next.push(folder.join(file_path(&location)));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => {}
        }
        buf.clear();
    }
    for p in next {
        web_directives(&p, web, seen, out);
    }
}

fn is_web(location: &str) -> bool {
    let lower = location.trim_start().to_ascii_lowercase();
    WEB_SCHEMES.iter().any(|s| lower.starts_with(s))
}

/// The local copy of `location` that a line of `web` gives, the longest prefix first.
fn map_web(location: &str, web: &[WebAddress]) -> Option<PathBuf> {
    let line = web
        .iter()
        .filter(|w| !w.prefix.is_empty() && location.starts_with(&w.prefix))
        .max_by_key(|w| w.prefix.len())?;
    let rest = &location[line.prefix.len()..];
    if rest.is_empty() {
        return Some(line.local.clone());
    }
    Some(
        rest.split('/')
            .filter(|s| !s.is_empty())
            .fold(line.local.clone(), |p, s| p.join(s)),
    )
}

/// A location as a path: a `file:` URI's path, else the location itself.
/// A location that is not on the web, as a file: absolute, or in `folder`.
fn local_path(location: &str, folder: Option<&Path>) -> Option<PathBuf> {
    let path = file_path(location);
    if path.is_absolute() {
        Some(path)
    } else {
        folder.map(|f| f.join(path))
    }
}

fn file_path(location: &str) -> PathBuf {
    match location.strip_prefix("file://") {
        Some(rest) if cfg!(windows) => PathBuf::from(rest.trim_start_matches('/')),
        Some(rest) => PathBuf::from(rest),
        None => PathBuf::from(location),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn unusable(offset: u64, location: &str, why: Fault) -> Problem {
    Problem {
        severity: Severity::Error,
        offset,
        message: Message::SchemaUnusable {
            location: location.to_owned(),
            why,
        },
    }
}

fn io_error(path: &Path, e: &io::Error) -> ListError {
    ListError::Io {
        path: path.to_owned(),
        error: e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each `Bestellung` needs a `Kunde`, then a positive `数量`; `nr` is a number.
    const SCHEMA: &str = "\u{FEFF}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\
        <xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">\r\n\
        <xs:element name=\"Bestellungen\"><xs:complexType><xs:sequence>\r\n\
        <xs:element name=\"Bestellung\" maxOccurs=\"unbounded\"><xs:complexType>\r\n\
        <xs:sequence><xs:element name=\"Kunde\" type=\"xs:string\"/>\r\n\
        <xs:element name=\"数量\" type=\"xs:positiveInteger\"/></xs:sequence>\r\n\
        <xs:attribute name=\"nr\" type=\"xs:int\"/>\r\n\
        </xs:complexType></xs:element></xs:sequence></xs:complexType></xs:element>\r\n\
        </xs:schema>\r\n";

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("xml-atlas-schema-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn document(path: &Path, text: &str) -> Document {
        let mut doc = Document::from_bytes(text.as_bytes().to_vec());
        doc.path = Some(path.to_owned());
        doc
    }

    fn instance(location: &str, body: &str) -> String {
        format!(
            "\u{FEFF}<?xml version=\"1.0\"?>\r\n<Bestellungen \
             xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
             xsi:noNamespaceSchemaLocation=\"{location}\">\r\n{body}</Bestellungen>\r\n"
        )
    }

    fn run(doc: &Document, list: &SchemaList) -> (Schemas, Outcome) {
        check(doc, &sources(doc, list), &list.web)
    }

    fn at(doc: &Document, p: &Problem) -> (usize, String) {
        let line = doc.line_starts.partition_point(|&s| s <= p.offset);
        let start = p.offset as usize;
        let shown = String::from_utf8_lossy(&doc.src[start..(start + 12).min(doc.src.len())]);
        (line, shown.into_owned())
    }

    #[test]
    fn errors_are_at_the_element_and_attribute_they_are_about() {
        let t = Temp::new("errors");
        t.file("bestellungen.xsd", SCHEMA);
        let text = instance(
            "bestellungen.xsd",
            "  <Bestellung nr=\"eins\">\r\n    <数量>-3</数量>\r\n  </Bestellung>\r\n",
        );
        let doc = document(&t.file("bestellungen.xml", &text), &text);
        let (schemas, outcome) = run(&doc, &SchemaList::default());
        assert!(schemas.problems.is_empty(), "{:?}", schemas.problems);
        assert_eq!(schemas.names, ["bestellungen.xsd"]);
        let Outcome::Checked { problems, more: 0 } = outcome else {
            panic!("{outcome:?}");
        };
        let places: Vec<_> = problems.iter().map(|p| at(&doc, p)).collect();
        assert!(
            places.iter().any(|(l, s)| *l == 3 && s.starts_with("nr=")),
            "{places:?}"
        );
        assert!(
            places
                .iter()
                .any(|(l, s)| *l == 4 && s.starts_with("<数量")),
            "{places:?}"
        );
        assert!(
            problems
                .iter()
                .all(|p| matches!(p.message, Message::Schema(_))),
            "{problems:?}"
        );
    }

    #[test]
    fn a_valid_document_has_no_errors() {
        let t = Temp::new("valid");
        t.file("s/bestellungen.xsd", SCHEMA);
        let text = instance(
            "s/bestellungen.xsd",
            "<Bestellung nr=\"1\"><Kunde>Müller</Kunde><数量>3</数量></Bestellung>\r\n",
        );
        let doc = document(&t.file("b.xml", &text), &text);
        let (_, outcome) = run(&doc, &SchemaList::default());
        assert_eq!(
            outcome,
            Outcome::Checked {
                problems: Vec::new(),
                more: 0
            }
        );
    }

    #[test]
    fn the_list_comes_before_what_the_document_names() {
        let t = Temp::new("list");
        let schema = t.file("elsewhere/bestellungen.xsd", SCHEMA);
        let text = instance(
            "missing.xsd",
            "<Bestellung><Kunde/><数量>1</数量></Bestellung>",
        );
        let doc = document(&t.file("b.xml", &text), &text);
        let (schemas, _) = run(&doc, &SchemaList::default());
        assert!(matches!(
            &schemas.problems[0].message,
            Message::SchemaUnusable { location, why: Fault::NotFound } if location == "missing.xsd"
        ));
        let attribute = &doc.src[schemas.problems[0].offset as usize..];
        assert!(attribute.starts_with(b"xsi:noNamespaceSchemaLocation"));

        let list = SchemaList {
            schemas: vec![
                ListedSchema {
                    path: t.0.join("off.xsd"),
                    on: false,
                    use_for: "*.xml".into(),
                },
                ListedSchema {
                    path: schema.clone(),
                    on: true,
                    use_for: "b.xml".into(),
                },
            ],
            web: Vec::new(),
        };
        assert_eq!(sources(&doc, &list), Sources::Listed(vec![schema]));
        let (schemas, outcome) = run(&doc, &list);
        assert!(schemas.problems.is_empty());
        assert!(matches!(outcome, Outcome::Checked { ref problems, .. } if problems.is_empty()));
    }

    #[test]
    fn web_addresses_are_never_fetched_only_mapped() {
        let t = Temp::new("web");
        let address = "https://example.com/schemas/bestellungen.xsd";
        let text = instance(address, "<Bestellung><Kunde/><数量>0</数量></Bestellung>");
        let doc = document(&t.file("b.xml", &text), &text);
        let (schemas, outcome) = run(&doc, &SchemaList::default());
        assert_eq!(outcome, Outcome::NoSchema);
        assert!(matches!(
            &schemas.problems[0].message,
            Message::SchemaUnusable {
                why: Fault::NotFetched,
                ..
            }
        ));

        t.file("copies/bestellungen.xsd", SCHEMA);
        let list = SchemaList {
            schemas: Vec::new(),
            web: vec![WebAddress {
                prefix: "https://example.com/schemas/".into(),
                local: t.0.join("copies"),
            }],
        };
        let (schemas, outcome) = run(&doc, &list);
        assert!(schemas.problems.is_empty(), "{:?}", schemas.problems);
        let Outcome::Checked { problems, .. } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(problems.len(), 1, "{problems:?}"); // 0 is not positive
    }

    #[test]
    fn an_import_from_the_web_is_mapped_too() {
        let t = Temp::new("import");
        t.file(
            "copies/kunde.xsd",
            "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
             targetNamespace=\"urn:kunde\"><xs:element name=\"Name\" type=\"xs:string\"/>\
             </xs:schema>",
        );
        let main = "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
             xmlns:k=\"urn:kunde\"><xs:import namespace=\"urn:kunde\" \
             schemaLocation=\"https://example.com/kunde.xsd\"/>\
             <xs:element name=\"Bestellungen\"><xs:complexType><xs:sequence>\
             <xs:element ref=\"k:Name\"/></xs:sequence></xs:complexType></xs:element>\
             </xs:schema>";
        t.file("main.xsd", main);
        let text = instance("main.xsd", "<k:Name xmlns:k=\"urn:kunde\">Groß</k:Name>");
        let doc = document(&t.file("b.xml", &text), &text);
        let (schemas, _) = run(&doc, &SchemaList::default());
        assert!(
            schemas
                .problems
                .iter()
                .any(|p| matches!(&p.message, Message::SchemaUnusable { why: Fault::NotFetched, location } if location == "https://example.com/kunde.xsd")),
            "{:?}",
            schemas.problems
        );
        let list = SchemaList {
            schemas: Vec::new(),
            web: vec![WebAddress {
                prefix: "https://example.com/".into(),
                local: t.0.join("copies"),
            }],
        };
        let (schemas, outcome) = run(&doc, &list);
        assert!(schemas.problems.is_empty(), "{:?}", schemas.problems);
        assert!(
            matches!(outcome, Outcome::Checked { ref problems, .. } if problems.is_empty()),
            "{outcome:?}"
        );
    }

    #[test]
    fn a_broken_document_is_not_validated() {
        let t = Temp::new("broken");
        t.file("bestellungen.xsd", SCHEMA);
        let text = instance("bestellungen.xsd", "<Bestellung>");
        let doc = document(&t.file("b.xml", &text), &text);
        assert_eq!(run(&doc, &SchemaList::default()).1, Outcome::NotWellFormed);
    }

    #[test]
    fn a_run_stops_when_asked() {
        let t = Temp::new("stop");
        t.file("bestellungen.xsd", SCHEMA);
        let text = instance("bestellungen.xsd", "<Bestellung/>");
        let doc = document(&t.file("b.xml", &text), &text);
        let (schemas, _) = run(&doc, &SchemaList::default());
        assert_eq!(
            validate(&schemas, &doc.src, &AtomicBool::new(true)),
            Outcome::Stopped
        );
    }

    #[test]
    fn errors_past_the_limit_are_counted() {
        let t = Temp::new("limit");
        t.file("bestellungen.xsd", SCHEMA);
        let body =
            "<Bestellung nr=\"x\"><Kunde/><数量>1</数量></Bestellung>".repeat(MAX_ERRORS + 5);
        let text = instance("bestellungen.xsd", &body);
        let doc = document(&t.file("b.xml", &text), &text);
        let Outcome::Checked { problems, more } = run(&doc, &SchemaList::default()).1 else {
            panic!();
        };
        assert_eq!((problems.len(), more), (MAX_ERRORS, 5));
    }

    #[test]
    fn a_schema_asking_for_1_1_is_read_as_1_1() {
        let schema = "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
            xmlns:vc=\"http://www.w3.org/2007/XMLSchema-versioning\" vc:minVersion=\"1.1\">\
            <xs:element name=\"Bestellungen\"><xs:complexType><xs:sequence>\
            <xs:element name=\"Bestellung\" minOccurs=\"0\" maxOccurs=\"unbounded\"/>\
            </xs:sequence><xs:assert test=\"count(Bestellung) le 1\"/>\
            </xs:complexType></xs:element></xs:schema>";
        assert!(asks_for_1_1(schema.as_bytes()));
        assert!(!asks_for_1_1(SCHEMA.as_bytes()));
        let t = Temp::new("v11");
        t.file("s.xsd", schema);
        let text = instance("s.xsd", "<Bestellung/><Bestellung/>");
        let doc = document(&t.file("b.xml", &text), &text);
        let (schemas, outcome) = run(&doc, &SchemaList::default());
        assert!(schemas.problems.is_empty(), "{:?}", schemas.problems);
        assert!(
            matches!(outcome, Outcome::Checked { ref problems, .. } if problems.len() == 1),
            "{outcome:?}"
        );
    }

    #[test]
    fn the_list_is_kept_in_the_configuration_folder() {
        let t = Temp::new("keep");
        let config = t.0.join("config");
        assert_eq!(SchemaList::load(&config), Ok(SchemaList::default()));
        let list = SchemaList {
            schemas: vec![ListedSchema {
                path: t.0.join("Schemata/größe.xsd"),
                on: true,
                use_for: "*.xml; orders/*".into(),
            }],
            web: vec![WebAddress {
                prefix: "https://example.com/".into(),
                local: t.0.join("Kopien"),
            }],
        };
        list.save(&config).unwrap();
        assert_eq!(SchemaList::load(&config), Ok(list));
        fs::write(SchemaList::file(&config), "{\"schemas\": [{}]}").unwrap();
        assert!(matches!(
            SchemaList::load(&config),
            Err(ListError::Invalid { .. })
        ));
    }

    #[test]
    fn a_changed_schema_is_noticed() {
        let t = Temp::new("changed");
        let path = t.file("bestellungen.xsd", SCHEMA);
        let text = instance("bestellungen.xsd", "<Bestellung/>");
        let doc = document(&t.file("b.xml", &text), &text);
        let (schemas, _) = run(&doc, &SchemaList::default());
        assert!(!schemas.changed_on_disk());
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert!(schemas.changed_on_disk());
    }

    #[test]
    fn schemas_cross_threads() {
        fn sendable<T: Send>() {}
        sendable::<Schemas>();
    }
}
