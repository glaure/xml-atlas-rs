//! Validation against an XML Schema in the window (`docs/spec/schema.md`, XSD-3, XSD-4,
//! XSD-6; D51).
//!
//! Each tab has a worker thread that keeps its schemas, read once, and validates the texts it
//! is sent. A tab sends its text after each pause in changing it, whatever changed it (typing,
//! a command, undo, an agent, reading the file again), and takes back only the result for the
//! text it holds: the results of an older text are never shown. A newer text stops the run
//! under way. The text is shared, not copied (`Document::src` is an `Arc`).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime};

use xml_atlas_engine::Document;
use xml_atlas_engine::problems::Problem;
use xml_atlas_engine::schema::{self, Outcome, SchemaList, Schemas, Sources, WebAddress};

/// How often the schema files of the tab shown are looked at for a change (XSD-3).
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// What the status bar says of a tab's validation (XSD-6).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// *Validate against schemas* is off: nothing is said.
    #[default]
    Off,
    /// Neither Settings nor the document names a schema.
    NoSchema,
    /// A run is due or under way.
    Validating,
    /// Valid against the schemas named.
    Valid(String),
    /// This many schema errors, those listed and those only counted; or schemas that could
    /// not be used.
    Errors(usize),
    /// Not validated: the document is not well-formed.
    NotWellFormed,
}

/// One tab's validation.
#[derive(Default)]
pub struct Validation {
    pub status: Status,
    /// The schemas that cannot be used and the errors of the last run, for the problems
    /// list; empty while the text has changed since.
    pub problems: Vec<Problem>,
    /// Errors past [`schema::MAX_ERRORS`], counted only (XSD-4).
    pub more: usize,
    worker: Option<Worker>,
    /// The revision of the text the problems are for, or that was last sent.
    revision: Option<u64>,
    /// When to send the text: changing it waits for a pause.
    due: Option<Instant>,
    /// The list used for the last run, to see a change in Settings.
    list: Option<Arc<SchemaList>>,
    /// The run under way: the revision it validates and its stop switch.
    running: Option<(u64, Arc<AtomicBool>)>,
    /// The files the last run read, with their times of change then, and when they were
    /// last looked at.
    files: Vec<(PathBuf, Option<SystemTime>)>,
    watched: Option<Instant>,
}

/// The thread of one tab and its two ends.
struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

struct Job {
    src: Arc<Vec<u8>>,
    revision: u64,
    path: Option<PathBuf>,
    sources: Sources,
    web: Vec<WebAddress>,
    root: u64,
    stop: Arc<AtomicBool>,
}

struct Done {
    revision: u64,
    /// The schemas that cannot be used.
    unusable: Vec<Problem>,
    names: Vec<String>,
    outcome: Outcome,
    files: Vec<(PathBuf, Option<SystemTime>)>,
}

impl Validation {
    /// Call once per frame for each tab. `list` is `None` while *Validate against schemas*
    /// is off. Returns whether the problems changed, so the tab rebuilds its list.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        doc: &Document,
        list: Option<&Arc<SchemaList>>,
        shown: bool,
    ) -> bool {
        let Some(list) = list else {
            let changed = !self.problems.is_empty();
            *self = Self::default();
            return changed;
        };
        let mut changed = self.take_done(ctx, doc);
        let now = Instant::now();
        if self.revision != Some(doc.revision()) {
            if self.revision.is_some() {
                // The text changed: what was found is for another text, and the run waits
                // for a pause in changing it.
                self.stop();
                changed |= !self.problems.is_empty();
                self.problems.clear();
                self.more = 0;
                self.status = Status::Validating;
                self.due = Some(now + xml_atlas_engine::REPARSE_PAUSE);
            } else {
                self.due = Some(now);
            }
            self.revision = Some(doc.revision());
        }
        if !self.list.as_ref().is_some_and(|l| Arc::ptr_eq(l, list)) {
            self.list = Some(Arc::clone(list));
            self.due = Some(self.due.map_or(now, |d| d.min(now)));
        }
        if shown && self.running.is_none() && self.due.is_none() && self.files_changed(now) {
            self.due = Some(now);
        }
        if let Some(due) = self.due {
            if now < due || doc.stale().is_some() {
                let wait = due.saturating_duration_since(now);
                ctx.request_repaint_after(wait.max(Duration::from_millis(50)));
            } else {
                self.due = None;
                changed |= self.send(ctx, doc, list);
            }
        }
        changed
    }

    /// Whether the problems are not yet those of `doc`'s text: a run is due or under way.
    pub fn busy(&self, doc: &Document) -> bool {
        self.status != Status::Off
            && (self.due.is_some()
                || self.running.is_some()
                || self.revision != Some(doc.revision()))
    }

    /// Sends the text to the worker, or says there is no schema.
    fn send(&mut self, ctx: &egui::Context, doc: &Document, list: &SchemaList) -> bool {
        let sources = schema::sources(doc, list);
        if sources == Sources::None {
            self.stop();
            self.status = Status::NoSchema;
            self.files.clear();
            let changed = !self.problems.is_empty();
            self.problems.clear();
            self.more = 0;
            return changed;
        }
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let root = doc
            .index
            .root_element()
            .map_or(0, |r| doc.index.node(r).start);
        let job = Job {
            src: Arc::clone(&doc.src),
            revision: doc.revision(),
            path: doc.path.clone(),
            sources,
            web: list.web.clone(),
            root,
            stop: Arc::clone(&stop),
        };
        let worker = self
            .worker
            .get_or_insert_with(|| Worker::start(ctx.clone()));
        if let Err(e) = worker.jobs.send(job) {
            log::warn!("the validation thread has ended: {e}");
            self.worker = None;
            return false;
        }
        self.running = Some((doc.revision(), stop));
        self.status = Status::Validating;
        false
    }

    /// Takes what the worker found, when it is for the text the tab holds now.
    fn take_done(&mut self, ctx: &egui::Context, doc: &Document) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let mut latest = None;
        loop {
            match worker.done.try_recv() {
                Ok(done) => latest = Some(done),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.running = None;
                    break;
                }
            }
        }
        let Some(done) = latest else {
            if self.running.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return false;
        };
        if self
            .running
            .as_ref()
            .is_some_and(|(r, _)| *r == done.revision)
        {
            self.running = None;
        }
        if done.revision != doc.revision() || matches!(done.outcome, Outcome::Stopped) {
            return false;
        }
        self.files = done.files;
        self.watched = Some(Instant::now());
        let mut problems = done.unusable;
        let unusable = problems.len();
        self.more = 0;
        self.status = match done.outcome {
            Outcome::Checked {
                problems: found,
                more,
            } => {
                let errors = found.len() + more;
                problems.extend(found);
                self.more = more;
                if errors + unusable == 0 {
                    Status::Valid(done.names.join(", "))
                } else {
                    Status::Errors(errors + unusable)
                }
            }
            Outcome::NotWellFormed => Status::NotWellFormed,
            Outcome::NoSchema | Outcome::Stopped => Status::Errors(unusable),
        };
        problems.sort_by_key(|p| p.offset);
        self.problems = problems;
        true
    }

    /// Whether a schema file read changed on disk; looked at every [`WATCH_EVERY`].
    fn files_changed(&mut self, now: Instant) -> bool {
        if self.files.is_empty() || self.watched.is_some_and(|w| now < w + WATCH_EVERY) {
            return false;
        }
        self.watched = Some(now);
        self.files
            .iter()
            .any(|(path, time)| std::fs::metadata(path).and_then(|m| m.modified()).ok() != *time)
    }

    fn stop(&mut self) {
        if let Some((_, stop)) = self.running.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Validation {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Worker {
    /// A thread that validates what it is sent until the tab goes; it keeps the schemas it
    /// read for the next text (XSD-3).
    fn start(ctx: egui::Context) -> Self {
        let (jobs, rx) = channel::<Job>();
        let (tx, done) = channel();
        std::thread::spawn(move || {
            let mut kept: Option<(Sources, Vec<WebAddress>, Option<PathBuf>, Schemas)> = None;
            while let Ok(mut job) = rx.recv() {
                // Only the newest text counts.
                while let Ok(newer) = rx.try_recv() {
                    job = newer;
                }
                if job.stop.load(Ordering::Relaxed) {
                    continue;
                }
                let folder = job
                    .path
                    .as_deref()
                    .and_then(|p| p.parent())
                    .map(PathBuf::from);
                let reuse = kept.as_ref().is_some_and(|(s, w, f, schemas)| {
                    *s == job.sources && *w == job.web && *f == folder && !schemas.changed_on_disk()
                });
                if !reuse {
                    let t = Instant::now();
                    let schemas =
                        schema::compile(&job.sources, job.path.as_deref(), &job.web, job.root);
                    log::debug!("schemas read in {:?}", t.elapsed());
                    kept = Some((job.sources.clone(), job.web.clone(), folder, schemas));
                }
                let Some((_, _, _, schemas)) = &kept else {
                    continue;
                };
                let t = Instant::now();
                let outcome = schema::validate(schemas, &job.src, &job.stop);
                log::debug!("validated in {:?}", t.elapsed());
                let done = Done {
                    revision: job.revision,
                    unusable: schemas.problems.clone(),
                    names: schemas.names.clone(),
                    outcome,
                    files: schemas.files(),
                };
                if tx.send(done).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self { jobs, done }
    }
}

/// Settings > Schemas (XSD-2): the list in the configuration folder, as last read, and why
/// it could not be read or written.
pub struct SchemaFiles {
    config: Option<PathBuf>,
    pub list: Arc<SchemaList>,
    pub error: Option<String>,
    /// The list as Settings edits it, while a field is being typed in.
    draft: Option<SchemaList>,
}

impl SchemaFiles {
    /// Reads the list in `config`, the folder of the settings file; `None` when there is
    /// none, as in tests.
    pub fn new(config: Option<&std::path::Path>) -> Self {
        let mut files = Self {
            config: config.map(PathBuf::from),
            list: Arc::default(),
            error: None,
            draft: None,
        };
        files.reload();
        files
    }

    /// Reads the list again: another window may have changed it.
    pub fn reload(&mut self) {
        let Some(config) = &self.config else {
            return;
        };
        match SchemaList::load(config) {
            Ok(list) => {
                if list != *self.list {
                    self.list = Arc::new(list);
                }
                self.error = None;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Changes the list and writes it; the tabs validate again, as the list is new.
    pub fn change(&mut self, change: impl FnOnce(&mut SchemaList)) {
        self.reload();
        if self.error.is_some() {
            // An unreadable file is left as it is.
            return;
        }
        let mut list = (*self.list).clone();
        change(&mut list);
        if list == *self.list {
            return;
        }
        if let Some(config) = &self.config
            && let Err(e) = list.save(config)
        {
            self.error = Some(e.to_string());
            return;
        }
        self.list = Arc::new(list);
    }
}

impl SchemaFiles {
    /// Settings > Schemas, the list (XSD-2): each schema with its switch, where it is, *Use
    /// for* and *Remove*; then *Add…*. A change is written when it is made, *Use for* when
    /// its field is left.
    pub fn show_files(
        &mut self,
        ui: &mut egui::Ui,
        lang: crate::lang::Lang,
        document: Option<&std::path::Path>,
    ) {
        use egui::RichText;
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        let mut draft = self.draft.take().unwrap_or_else(|| (*self.list).clone());
        let mut commit = false;
        let mut remove = None;
        if draft.schemas.is_empty() {
            ui.label(RichText::new(lang.schema_none_listed()).weak());
        }
        for (i, listed) in draft.schemas.iter_mut().enumerate() {
            ui.push_id(("schema", i), |ui| {
                ui.horizontal(|ui| {
                    let name = listed
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    commit |= ui
                        .checkbox(&mut listed.on, RichText::new(name).strong())
                        .changed();
                    if !listed.path.is_file() {
                        ui.colored_label(ui.visuals().error_fg_color, lang.schema_not_found());
                    }
                    if ui.small_button(lang.schema_remove()).clicked() {
                        remove = Some(i);
                    }
                });
                ui.label(RichText::new(listed.path.display().to_string()).weak());
                ui.horizontal(|ui| {
                    ui.label(lang.rules_use_for());
                    let field = ui
                        .add(
                            egui::TextEdit::singleline(&mut listed.use_for)
                                .hint_text(lang.rules_use_for_empty()),
                        )
                        .on_hover_text(lang.rules_use_for_help());
                    commit |= field.lost_focus();
                });
                ui.add_space(4.0);
            });
        }
        if let Some(i) = remove {
            draft.schemas.remove(i);
            commit = true;
        }
        if ui.button(lang.schema_add()).clicked()
            && let Some(paths) = rfd::FileDialog::new()
                .add_filter(lang.schema_file_filter(), &["xsd"])
                .pick_files()
        {
            // For the document shown, which is most likely why it is added.
            let use_for = document
                .and_then(|d| d.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            for path in paths {
                draft.schemas.push(schema::ListedSchema {
                    path,
                    on: true,
                    use_for: use_for.clone(),
                });
            }
            commit = true;
        }
        self.keep(draft, commit);
    }

    /// Settings > Schemas, the web addresses (XSD-8): each line an address and the local
    /// folder or file it is read from.
    pub fn show_web(&mut self, ui: &mut egui::Ui, lang: crate::lang::Lang) {
        let mut draft = self.draft.take().unwrap_or_else(|| (*self.list).clone());
        let mut commit = false;
        let mut remove = None;
        for (i, line) in draft.web.iter_mut().enumerate() {
            ui.push_id(("web", i), |ui| {
                ui.horizontal(|ui| {
                    let address = ui.add(
                        egui::TextEdit::singleline(&mut line.prefix)
                            .hint_text(lang.schema_web_address())
                            .desired_width(220.0),
                    );
                    ui.label("→");
                    let mut local = line.local.display().to_string();
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut local)
                            .hint_text(lang.schema_web_local())
                            .desired_width(220.0),
                    );
                    if field.changed() {
                        line.local = PathBuf::from(local);
                    }
                    commit |= address.lost_focus() || field.lost_focus();
                    if ui.small_button(lang.schema_choose_local()).clicked()
                        && let Some(folder) = rfd::FileDialog::new().pick_folder()
                    {
                        line.local = folder;
                        commit = true;
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text(lang.schema_remove())
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            draft.web.remove(i);
            commit = true;
        }
        if ui.button(lang.schema_web_add()).clicked() {
            draft.web.push(WebAddress {
                prefix: String::new(),
                local: PathBuf::new(),
            });
        }
        self.keep(draft, commit);
    }

    /// Writes `draft` when `commit`, else keeps it for the next frame while it differs.
    fn keep(&mut self, draft: SchemaList, commit: bool) {
        if commit {
            self.change(|list| *list = draft);
        } else if draft != *self.list {
            self.draft = Some(draft);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xml_atlas_engine::problems::Message;
    use xml_atlas_engine::{Edit, StepName};

    const SCHEMA: &str = "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">\
        <xs:element name=\"Größe\" type=\"xs:positiveInteger\"/></xs:schema>";

    /// Updates once a frame until the problems change, as the window does.
    fn until_done(v: &mut Validation, ctx: &egui::Context, doc: &Document, list: &Arc<SchemaList>) {
        let t = Instant::now();
        while !v.update(ctx, doc, Some(list), true) {
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "no result: {:?}",
                v.status
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_tab_shows_only_the_errors_of_the_text_it_holds() {
        let dir = std::env::temp_dir().join(format!("xml-atlas-validation-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("größe.xsd"), SCHEMA).unwrap();
        let text = "\u{feff}<?xml version=\"1.0\"?>\r\n<Größe \
            xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
            xsi:noNamespaceSchemaLocation=\"größe.xsd\">-3</Größe>\r\n";
        let path = dir.join("b.xml");
        std::fs::write(&path, text).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let ctx = egui::Context::default();
        let list = Arc::new(SchemaList::default());
        let mut v = Validation::default();

        until_done(&mut v, &ctx, &doc, &list);
        assert_eq!(v.status, Status::Errors(1));
        assert!(matches!(v.problems[0].message, Message::Schema(_)));
        assert!(!v.busy(&doc));

        // Typing `3` for `-3`: the error goes at once, and the new result comes after a pause.
        let minus = text.find("-3").unwrap();
        doc.apply(Edit::new(StepName::Typing).replace(minus..minus + 1, ""))
            .unwrap();
        assert!(v.update(&ctx, &doc, Some(&list), true));
        assert!(v.problems.is_empty());
        assert_eq!(v.status, Status::Validating);
        assert!(v.busy(&doc));
        until_done(&mut v, &ctx, &doc, &list);
        assert_eq!(v.status, Status::Valid("größe.xsd".into()));

        // Switched off: nothing is said.
        v.update(&ctx, &doc, None, true);
        assert_eq!(v.status, Status::Off);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_document_without_a_schema_says_so() {
        let doc = Document::from_bytes(b"<r/>".to_vec());
        let ctx = egui::Context::default();
        let list = Arc::new(SchemaList::default());
        let mut v = Validation::default();
        v.update(&ctx, &doc, Some(&list), true);
        assert_eq!(v.status, Status::NoSchema);
    }
}
