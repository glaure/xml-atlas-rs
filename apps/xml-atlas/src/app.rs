//! Window layout, file loading and selection state.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use egui::{Key, KeyboardShortcut, Modifiers, RichText, ThemePreference, Ui};
use xml_atlas_engine::command::CommandError;
use xml_atlas_engine::command_data::DataEdit;
use xml_atlas_engine::diff::Side;
use xml_atlas_engine::rules_folder::Unusable;
use xml_atlas_engine::xml::{NodeId, NodeKind, ROOT};
use xml_atlas_engine::{
    DiskChange, DocKind, Document, Edit, EditError, FormatError, FormatOptions,
    REPARSE_INLINE_BYTES, Reparsed, SaveError, StepName, Unencodable,
};

use crate::close_button;
use crate::disk_watch::DiskWatch;
use crate::installer::{self, Installer};
use crate::keys;
use crate::lang::Lang;
use crate::menu_model::Toggle;
use crate::merge_view;
use crate::settings::{Layout, Settings, Style, ThemeChoice};
use crate::sizes::Split;
use crate::tabs::Tabs;
use crate::tool_icons::{self, Tool};
use crate::update::{self, Notice};
use crate::{problems_panel, tree};
use xml_atlas_engine::grid::Grid;
use xml_atlas_engine::problems::{Message, Problem, Severity};
use xml_atlas_engine::references::{self, Rules};
use xml_atlas_engine::rules_folder::Library;

mod menus;

/// The rules a tab uses, with their file, or that file and why it cannot be used.
pub type TabRules = Result<(PathBuf, Arc<Rules>), (PathBuf, Unusable)>;

/// What the file dialogs offer as XML.
const XML_FILES: [&str; 8] = [
    "xml", "xsd", "xsl", "xslt", "svg", "config", "csproj", "plist",
];

/// What the file dialogs offer as JSON (DATA-1).
const JSON_FILES: [&str; 4] = ["json", "geojson", "jsonld", "webmanifest"];

/// The same for TOML. A dialog filters by ending, so `lock` is how `Cargo.lock` is offered.
const TOML_FILES: [&str; 2] = ["toml", "lock"];

/// Time a frame spends looking at a long grid's rows for columns (GRID-3).
const GRID_SCAN_TIME: Duration = Duration::from_millis(6);

/// Children of the grid's element looked at between checks of [`GRID_SCAN_TIME`], per thread
/// that looks ([`xml_atlas_engine::grid::scan_threads`]): about half a millisecond on one
/// thread, 1 to 2 ms on eight at 300 MiB.
const GRID_SCAN_CHILDREN: usize = 4096;

pub struct App {
    /// The open documents, one tab each (OPEN-5).
    docs: Tabs<Open>,
    /// Gives each document its own [`Open::id`].
    next_id: u64,
    /// The window title last set.
    title: String,
    /// Settings remembered between sessions (WIN-3), and what was last written to disk.
    settings: Settings,
    saved: Settings,
    /// The system's language, such as `de-DE`, as read at the start (LANG-7).
    system_language: Option<String>,
    /// Follows the window's size for the settings (WIN-3).
    window: crate::sizes::Tracker,
    /// The panes as last shown, to notice Reset layout whenever it comes.
    shown_panes: crate::sizes::Panes,
    /// X11 ignores a maximize asked for before the window shows; it is asked again then.
    maximize: Option<u8>,
    /// The desktop's light or dark preference as it arrives (WIN-2); `None` until known.
    desktop_theme: Option<egui::Theme>,
    desktop_theme_rx: Option<Receiver<crate::system_theme::Desktop>>,
    /// The system's accent colour for Native (WIN-16): from the registry on Windows and from
    /// AppKit on macOS, at start and when the window gets the focus back; from the settings
    /// portal on Linux.
    accent: Option<egui::Color32>,
    /// The system's UI font for Native (WIN-17) once it has been found; looked up on a thread
    /// the first time Native is in use, and kept for the run.
    ui_font: Option<crate::fonts::UiFont>,
    ui_font_rx: Option<Receiver<Option<crate::fonts::UiFont>>>,
    /// Whether the lookup was started, so a system without the font is asked once.
    ui_font_looked: bool,
    /// Whether egui has the UI font now.
    ui_font_applied: bool,
    /// The theme last handed to egui, so it is set only when it changes.
    applied_theme: Option<ThemePreference>,
    /// The style handed to egui last, with the version of its file when it is one (WIN-9)
    /// and the accent colour (WIN-16).
    applied_style: Option<(Style, u64, Option<egui::Color32>)>,
    /// The theme files (WIN-10).
    theme_files: crate::theme_files::ThemeFiles,
    /// Their generation and the accent colour handed to egui last for the examples in
    /// Settings (WIN-12).
    applied_styles: Option<(u64, Option<egui::Color32>)>,
    /// Whether the window had the focus last frame: getting it back reads the theme files
    /// again (WIN-10).
    was_focused: bool,
    /// An action waiting for the answer to "save changes?" about the tab shown (OPEN-11).
    confirm: Option<Action>,
    /// Set once the user agreed to close, so the close request is not asked about again.
    quitting: bool,
    /// Alt tapped on its own opens the menu bar for the keyboard (#167).
    menu_keys: crate::menu_keys::MenuKeys,
    /// The system's menu bar on macOS (WIN-18), made at the first frame, and what it shows.
    native_menu: Option<crate::native_menu::Native>,
    native_shown: Option<crate::native_menu::Shown>,
    find: crate::find_bar::FindBar,
    /// Tools > XPath… (D35).
    xpath: crate::xpath_bar::XPathBar,
    goto: crate::goto_bar::GoToBar,
    /// Files being opened, in the order asked for.
    loading: Vec<Loading>,
    /// Files the system asks to open while the app runs: from Finder on macOS (D26).
    opened: Option<Receiver<PathBuf>>,
    /// The help windows (WIN-4).
    help: crate::help::Help,
    /// View > Font… while it is open (TEXT-25).
    font_dialog: Option<crate::fonts::FontDialog>,
    /// The compare view, in the place of the tab's own views while it is there (DIFF-8).
    compare: Option<crate::compare_view::State>,
    /// The tab chosen with Ctrl+click beside the active one, to compare with it (DIFF-42).
    chosen: Option<egui::Id>,
    /// The window that asks for the files of a merge (DIFF-35).
    merge_dialog: Option<MergeDialog>,
    /// The file dialog open for a row of the merge window, waited for on a thread.
    merge_picking: Option<(usize, Receiver<Option<PathBuf>>)>,
    /// A merge being read on a thread.
    merge_loading: Option<MergeLoading>,
    /// Set while the program is another's merge tool, which waits for it to end (DIFF-39).
    merge_tool: Option<MergeTool>,
    /// The window that lists the file's revisions (DIFF-12).
    revisions: Option<(crate::revision_picker::Picker, crate::compare_view::Target)>,
    /// File > Settings… (WIN-11).
    settings_window: crate::settings_window::SettingsWindow,
    /// The rules files in the configuration folder (REF-13).
    rules_files: crate::rules_files::RulesFiles,
    /// The schemas of Settings > Schemas (XSD-2).
    pub(crate) schema_files: crate::validation::SchemaFiles,
    /// The update check under way (PKG-7, D30).
    updates: update::Checker,
    /// What the last update check found, in the status bar until it is closed.
    update_notice: Option<Notice>,
    /// The newer version on its way to the system's installer (PKG-8, D43).
    installer: Installer,
    /// Agents' calls, while Settings > Allow AI agents (MCP) is on (D28).
    agent: Option<xml_atlas_mcp::bridge::Listener>,
    message: Option<String>,
    /// A note about the last command, shown in the status bar until the next one.
    notice: Option<Note>,
    /// The Format options dialog, with the values being edited.
    format_dialog: Option<FormatOptions>,
    /// Wakes the window when the file of an open document changes on disk (OPEN-14).
    disk_watch: DiskWatch,
    /// Saving the tab shown was refused because its text does not fit the file's encoding;
    /// the dialog offers Save as UTF-8 (OPEN-8).
    unencodable: Option<(PathBuf, Unencodable)>,
}

/// The answers of the "save changes?" dialog.
enum Answer {
    Save,
    Discard,
    Cancel,
}

/// Something that closes documents, and so may lose unsaved changes (OPEN-11).
#[derive(Clone, Debug)]
enum Action {
    /// Close the tab of the document with this [`Open::id`].
    Close(egui::Id),
    Quit,
}

/// Three files being read and merged, with their names.
/// What the window that asks for the files of a merge holds.
#[derive(Default)]
struct MergeDialog {
    /// Base, mine and theirs.
    files: [PathField; 3],
    /// Why the files that are there could not be merged.
    error: Option<String>,
    /// Where the result is to be saved, when that was said at the start.
    output: Option<PathBuf>,
}

/// A path that can be typed, or chosen in the system's dialog.
#[derive(Default)]
struct PathField {
    text: String,
    /// The path the text was made from. A file's name need not be Unicode, and then the
    /// text does not say it.
    from: Option<PathBuf>,
}

impl PathField {
    fn set(&mut self, path: PathBuf) {
        self.text = path.display().to_string();
        self.from = Some(path);
    }

    /// The path meant, `None` for an empty field. Spaces around a typed or pasted path are
    /// not part of it.
    fn path(&self) -> Option<PathBuf> {
        match &self.from {
            Some(from) if from.display().to_string() == self.text => Some(from.clone()),
            _ => Some(self.text.trim())
                .filter(|t| !t.is_empty())
                .map(PathBuf::from),
        }
    }
}

impl MergeDialog {
    fn new(files: merge_view::Files) -> Self {
        let mut dialog = Self::default();
        for (field, path) in dialog.files.iter_mut().zip(files) {
            if let Some(path) = path {
                field.set(path);
            }
        }
        dialog
    }
}

/// What a merge tool's window owes the program that waits for it.
struct MergeTool {
    output: PathBuf,
    saved: crate::command_line::Saved,
}

type MergeLoading = (
    Receiver<Result<merge_view::Loaded, merge_view::LoadError>>,
    merge_view::Files,
    Option<PathBuf>,
);

struct Loading {
    path: PathBuf,
    rx: Receiver<std::io::Result<Document>>,
    /// The document with this [`Open::id`] is read again (OPEN-14), rather than a new tab.
    reload: Option<egui::Id>,
}

/// A document plus everything the views remember about it.
pub struct Open {
    /// The window's language, for what a command says in the status bar; the app sets it
    /// every frame.
    pub lang: Lang,
    pub doc: Document,
    /// The tab's number for agents (D28); 0 until the tab is added.
    pub number: u64,
    /// An agent opened it, and the user has not saved it since: the agent may save it only
    /// inside its folders (D54). A tab the user opened, the agent may save in place.
    pub opened_by_agent: bool,
    /// Tells this document's views apart from another tab's, so that each keeps its own
    /// scroll positions.
    pub id: egui::Id,
    /// While quitting: Don't save was answered for this document.
    discard: bool,
    /// The file changed on disk and the notice about it waits for an answer (OPEN-14).
    pub disk: Option<DiskChange>,
    /// Element shown in the grid and selected in the tree.
    pub selected: Option<NodeId>,
    /// Node the grid and tree mark: a grid row, or the selection.
    pub focus: Option<NodeId>,
    /// Source bytes of what was clicked inside the selection (a grid row or cell, a tree text
    /// or attribute row). The text view draws it as a second highlight (TEXT-11).
    pub mark: Option<Range<u64>>,
    /// The compare view's text is read only (DIFF-11): typing, cutting and pasting do nothing.
    pub read_only: bool,
    /// The three-way merge whose result this tab is (DIFF-36): its view stands in the
    /// place of the tab's own.
    pub merge: Option<Box<merge_view::MergeView>>,
    /// The comparison of two tabs that this tab is (DIFF-44): it has no document of its own,
    /// and its view stands in the place of the tab's.
    pub pair: Option<Box<crate::compare_view::State>>,
    /// The parts that differ from the other document, in document order, tinted and signed
    /// in the text view (DIFF-10); empty outside the compare view.
    pub diff_marks: Vec<crate::compare_view::Mark>,
    /// The element Find keeps to (TEXT-26), while the Find bar is open; it stays when a match
    /// selects another element, and follows edits as the selection does.
    pub find_within: Option<NodeId>,
    /// The tree asked for the Find bar, to find in `find_within`.
    pub find_requested: bool,
    /// Whether the text's ✕ may close it: not while the tree is closed (WIN-19).
    pub text_closable: bool,
    /// The text's ✕ was clicked (WIN-19); the app closes the text.
    pub close_text_asked: bool,
    /// The last XPath query on this document and what it gave (D35).
    pub xpath: Option<crate::xpath_bar::Results>,
    /// The structure diagram (D36): its boxes, what is collapsed, zoom and position.
    pub diagram: crate::diagram::Diagram,
    pub tree: tree::TreeState,
    pub grid: Option<Grid>,
    /// The grid of a JSON document's selected value (DATA-9); `grid` is for XML.
    pub json_grid: Option<xml_atlas_engine::grid_json::JsonGrid>,
    /// The cells of the grid's rows on screen, kept from frame to frame (GRID-9).
    pub grid_cells: xml_atlas_engine::grid_cells::Cells,
    /// Warnings and errors, in document order (OPEN-13), with the references that find
    /// nothing (REF-4).
    pub problems: Vec<Problem>,
    /// References are resolved in this tab (REF-12), as the setting says.
    resolve_references: bool,
    /// The rules files and the path the rules below were taken for, to see a change.
    references_from: Option<(Arc<Library>, Option<PathBuf>)>,
    /// The reference rules for this file (REF-13), or why they could not be read; `None`
    /// while references are off or no file is for it.
    pub references: Option<TabRules>,
    /// The text of their file, and its check for the preview's header (REF-16).
    pub rules_text: Option<Arc<str>>,
    pub rules_status: crate::rules_status::RulesStatus,
    /// The preview asked to edit this rules file; the app takes it.
    pub edit_rules: Option<PathBuf>,
    /// References that find nothing, as of the last check.
    reference_problems: Vec<Problem>,
    /// Validation against the document's XML Schema (XSD-3): its worker, problems and status.
    pub validation: crate::validation::Validation,
    /// When to check the references again: typing waits for a pause.
    pub(crate) references_due: Option<Instant>,
    /// The reference preview of the selected element (REF-5), kept until it changes.
    pub reference_preview: Option<crate::ref_preview::Cached>,
    /// The sections chosen for `nearest` contexts in this tab (REF-9).
    pub reference_choices: Vec<crate::ref_preview::StoredChoice>,
    /// Expand repeats in the preview (REF-11), switched in the pane; `None` until then: as
    /// the rules file says.
    pub expand_repeats: Option<bool>,
    /// The sections around the selected element, and the element and revision they are for.
    pub reference_sections: Option<(NodeId, u64, Vec<references::Sections>)>,
    /// Where the arrow keys go: the tree or the grid, whichever was clicked last.
    pub keys: Pane,
    /// Grid row to scroll into view on the next frame.
    pub grid_scroll_to: Option<usize>,
    /// Scroll the marked cell (or, with none, the row's start) into view sideways on the
    /// next frame: Left or Right moved it.
    pub grid_reveal_cell: bool,
    /// The marked grid cell of the marked row: an index into the grid's columns. `None`
    /// marks the whole row.
    pub grid_cell: Option<usize>,
    /// The grid cell being edited (GRID-10).
    pub grid_edit: Option<crate::grid::CellEditor>,
    /// The cell being edited in the grid of a JSON or TOML document.
    pub data_edit: Option<crate::json_grid::CellEditor>,
    /// What the last edit command did, or why it could not; the app shows it.
    pub note: Option<Note>,
    /// What the pane beside the grid shows for the clicked cell (GRID-16).
    pub cell_pane: Option<crate::cell_pane::CellPane>,
    /// A click in the text expands the tree to the clicked element (TREE-12); from the
    /// settings, every frame.
    pub text_click_expands: bool,
    /// The document being read again on a worker thread after typing broke it (D19).
    reparse: Option<Receiver<Reparsed>>,
    /// Columns of the long lines the text view shows (TEXT-5).
    pub text_long: crate::text_view::LongLines,
    /// The active text view's own state (TEXT-29, TEXT-30): its cursor, scroll position and
    /// rows. Commands that act on the text act on it.
    pub text: crate::split_view::TextPane,
    /// The other text views of a split, and how they are laid out (TEXT-28).
    pub views: crate::split_view::Views,
    /// Word wrap for this tab alone, over the setting: a minified file opens wrapped
    /// (TEXT-23).
    pub wrap: Option<bool>,
    /// The file is minified, and the notice that says so waits for Format or Dismiss
    /// (TEXT-23).
    pub minified_notice: bool,
    /// The formatted view, while it is on (TEXT-24): for all the tab's views.
    pub formatted_view: Option<crate::formatted_view::FormattedView>,
    /// When the formatted view was last turned off: the revision, where the text was
    /// scrolled, and the byte at the formatted view's top, to go back to it (TEXT-40).
    pub formatted_left: Option<(u64, crate::scroll::RowScroll, usize)>,
}

/// How a structured edit moves elements among their siblings, so that the selection and
/// the expanded tree rows follow them. Positions are as [`xml_atlas_engine::xml::Index::element_position`]
/// gives them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shift {
    /// No element moves (rename, set text or attribute).
    None,
    /// Two siblings swap places (move up or down).
    Swap(Vec<u32>, Vec<u32>),
    /// A new element at this position (duplicate); it becomes the selection.
    Insert(Vec<u32>),
    /// The element at this position is gone (delete); the next one takes its place.
    Remove(Vec<u32>),
}

impl Shift {
    /// Where the element at `p` is after the edit; `None` when it is gone.
    pub fn remap(&self, p: &[u32]) -> Option<Vec<u32>> {
        let mut out = p.to_vec();
        match self {
            Shift::None => {}
            Shift::Swap(a, b) => {
                if p.starts_with(a) {
                    out[a.len() - 1] = b[b.len() - 1];
                } else if p.starts_with(b) {
                    out[b.len() - 1] = a[a.len() - 1];
                }
            }
            Shift::Insert(at) => {
                if let Some(k) = sibling_level(at, p)
                    && p[k] >= at[k]
                {
                    out[k] += 1;
                }
            }
            Shift::Remove(at) => {
                if p.starts_with(at) {
                    return None;
                }
                if let Some(k) = sibling_level(at, p)
                    && p[k] > at[k]
                {
                    out[k] -= 1;
                }
            }
        }
        Some(out)
    }
}

/// The level at which `p` is at or under a sibling of `at`: they share `at`'s parent.
fn sibling_level(at: &[u32], p: &[u32]) -> Option<usize> {
    let k = at.len().checked_sub(1)?;
    (p.len() > k && p[..k] == at[..k]).then_some(k)
}

/// A line for the status bar about the last command.
#[derive(Clone, Debug)]
pub struct Note {
    pub text: String,
    /// The command was refused: drawn as a warning.
    pub refused: bool,
}

/// A structured edit, as a refusal names it.
#[derive(Clone, Copy, Debug)]
pub enum What {
    EditCell,
    /// A value of a JSON or TOML document.
    ChangeValue,
    RemoveAttribute,
    DeleteText,
    Delete,
    Duplicate,
    Move,
    Rename,
}

impl What {
    /// "Cannot rename", before the reason.
    fn cannot(self, lang: Lang) -> &'static str {
        match self {
            What::EditCell => lang.status_cannot_edit_cell(),
            What::ChangeValue => lang.status_cannot_change_value(),
            What::RemoveAttribute => lang.status_cannot_remove_attribute(),
            What::DeleteText => lang.status_cannot_delete_text(),
            What::Delete => lang.status_cannot_delete(),
            What::Duplicate => lang.status_cannot_duplicate(),
            What::Move => lang.status_cannot_move(),
            What::Rename => lang.status_cannot_rename(),
        }
    }
}

impl Note {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            refused: false,
        }
    }

    pub fn refused(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            refused: true,
        }
    }
}

/// A view that takes arrow keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pane {
    #[default]
    Tree,
    Grid,
}

impl App {
    /// `paths` came on the command line; `opened` brings more while the app runs (D26).
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Vec<PathBuf>,
        opened: Option<Receiver<PathBuf>>,
    ) -> Self {
        stop_at_the_edge(&cc.egui_ctx);
        no_animations(&cc.egui_ctx);
        let settings = Settings::load();
        let mut find = crate::find_bar::FindBar::default();
        find.set_options(settings.find);
        let mut app = Self {
            system_language: sys_locale::get_locale(),
            docs: Tabs::default(),
            next_id: 0,
            title: String::new(),
            window: crate::sizes::Tracker::new(std::time::Instant::now()),
            shown_panes: settings.panes,
            maximize: settings.window.maximized.then_some(0),
            settings: settings.clone(),
            saved: settings,
            desktop_theme: None,
            desktop_theme_rx: crate::system_theme::watch(cc.egui_ctx.clone()),
            accent: crate::system_theme::system_accent(),
            ui_font: None,
            ui_font_rx: None,
            ui_font_looked: false,
            ui_font_applied: false,
            applied_theme: None,
            applied_style: None,
            theme_files: crate::theme_files::ThemeFiles::new(crate::theme_files::folder()),
            applied_styles: None,
            was_focused: true,
            confirm: None,
            quitting: false,
            find,
            menu_keys: Default::default(),
            native_menu: None,
            native_shown: None,
            xpath: Default::default(),
            goto: Default::default(),
            loading: Vec::new(),
            opened,
            help: Default::default(),
            font_dialog: None,
            compare: None,
            chosen: None,
            merge_dialog: None,
            merge_picking: None,
            merge_loading: None,
            merge_tool: None,
            revisions: None,
            settings_window: Default::default(),
            schema_files: crate::validation::SchemaFiles::new(
                crate::settings::path().as_deref().and_then(Path::parent),
            ),
            rules_files: crate::rules_files::RulesFiles::new(
                crate::settings::path().as_deref().and_then(Path::parent),
            ),
            updates: Default::default(),
            update_notice: None,
            installer: Default::default(),
            agent: None,
            message: None,
            notice: None,
            format_dialog: None,
            unencodable: None,
            disk_watch: DiskWatch::start(cc.egui_ctx.clone()),
        };
        let lang = app.lang();
        if let Err(e) = crate::fonts::apply(&cc.egui_ctx, &mut app.settings.text_font, lang, None) {
            // Logs are in English (LANG-3).
            log::warn!("{}; the text view uses the built-in font", e.text(Lang::En));
            app.settings.text_font.family = None;
        }
        for path in paths {
            app.open_file(&cc.egui_ctx, path);
        }
        #[cfg(target_os = "macos")]
        crate::macos_open::wake(&cc.egui_ctx);
        app.open_requested(&cc.egui_ctx);
        app
    }

    /// Merges as another program's merge tool, `xml-atlas --merge` (DIFF-34, DIFF-39).
    pub fn run_merge_tool(&mut self, ctx: &egui::Context, tool: crate::command_line::MergeTool) {
        // What the system asks to open is not for this window: on macOS that can be the
        // command line's own paths.
        self.opened = None;
        self.merge_tool = Some(MergeTool {
            output: tool.output.clone(),
            saved: tool.saved,
        });
        self.start_merge(ctx, tool.files, Some(tool.output));
    }

    /// Opens the files the system asked for since the last frame, each in its own tab.
    fn open_requested(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = self
            .opened
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for path in paths {
            self.open_file(ctx, path);
        }
    }

    /// Opens `path` in a new tab, or shows its tab when it is open already (OPEN-5).
    fn open_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        let same = |p: &Path| same_file(p, &path);
        if let Some(i) = self
            .docs
            .position(|o| o.doc.path.as_deref().is_some_and(same))
        {
            self.docs.select(i);
            self.settings.add_recent(&path);
            self.message = None;
            let note = self.lang().status_open_already(&file_name(&path));
            self.notice = Some(Note::info(note));
            return;
        }
        if self.loading.iter().any(|l| same(&l.path)) {
            return;
        }
        self.start_loading(ctx, path, None);
    }

    fn start_loading(&mut self, ctx: &egui::Context, path: PathBuf, reload: Option<egui::Id>) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let p = path.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Document::open(&p));
            ctx.request_repaint();
        });
        self.loading.push(Loading { path, rx, reload });
        self.message = None;
        self.notice = None;
    }

    /// Adds the files that finished loading in tabs, in the order they finished (OPEN-2,
    /// OPEN-5).
    fn poll_loading(&mut self) {
        let mut i = 0;
        while i < self.loading.len() {
            let result = match self.loading[i].rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
                Err(TryRecvError::Disconnected) => {
                    Err(std::io::Error::other(self.lang().status_loading_stopped()))
                }
            };
            let loading = self.loading.remove(i);
            match loading.reload {
                Some(id) => self.reloaded(id, &loading.path, result),
                None => self.loaded(loading.path, result),
            }
        }
    }

    /// Notes which documents' files changed on disk since they were read or saved (OPEN-14):
    /// when the watch saw a change, and when a tab came or went. A file being read again is
    /// not looked at.
    fn check_disk(&mut self) {
        let paths = self
            .docs
            .iter()
            .filter_map(|o| o.doc.path.clone())
            .chain(self.rules_files.watched().iter().cloned())
            .collect();
        let new_list = self.disk_watch.watch(paths);
        if !(self.disk_watch.take_changed() || new_list) {
            return;
        }
        self.rules_files.refresh();
        for open in self.docs.iter_mut() {
            if !self.loading.iter().any(|l| l.reload == Some(open.id)) {
                open.disk = open.doc.disk_change();
            }
        }
    }

    /// Reads the file of the tab shown again, in the background (OPEN-14).
    fn reload(&mut self, ctx: &egui::Context) {
        let Some(open) = self.docs.active_mut() else {
            return;
        };
        let Some(path) = open.doc.path.clone() else {
            return;
        };
        open.disk = None;
        let id = open.id;
        self.start_loading(ctx, path, Some(id));
    }

    /// The document with `id` takes the contents its file has now. The selection and the
    /// expanded rows stay where they were, as far as the elements are still there.
    fn reloaded(&mut self, id: egui::Id, path: &Path, result: std::io::Result<Document>) {
        let lang = self.lang();
        let Some(i) = self.docs.position(|o| o.id == id) else {
            return;
        };
        match result {
            Ok(fresh) => {
                if let Some(open) = self.docs.get_mut(i) {
                    let _ = open.edit(|doc| {
                        doc.reload_from(fresh);
                        Ok(true)
                    });
                    // It may have changed again while it was being read.
                    open.disk = open.doc.disk_change();
                }
                self.notice = Some(Note::info(lang.status_reloaded(&file_name(path))));
            }
            Err(e) => {
                let path = path.display().to_string();
                self.message = Some(lang.status_cannot_reload(&path, &e.to_string()));
            }
        }
    }

    fn loaded(&mut self, path: PathBuf, result: std::io::Result<Document>) {
        let lang = self.lang();
        let cannot = |e: &std::io::Error| {
            lang.status_cannot_open(&path.display().to_string(), &e.to_string())
        };
        match result {
            Ok(doc) => {
                self.add_document(doc);
                self.settings.add_recent(&path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // A file that is gone leaves the recent list (OPEN-12).
                let listed = self.settings.recent.len();
                self.settings.recent.retain(|p| p != &path);
                let message = cannot(&e);
                self.message = Some(if self.settings.recent.len() < listed {
                    lang.status_removed_recent(&message)
                } else {
                    message
                });
            }
            Err(e) => self.message = Some(cannot(&e)),
        }
    }

    /// Shows `doc` in a new tab.
    fn add_document(&mut self, doc: Document) {
        let rules = self.rules_in_use();
        crate::agent::add_tab(
            &mut self.docs,
            &mut self.next_id,
            self.settings.tree_attributes,
            rules.as_ref(),
            doc,
        );
    }

    /// The rules files while references are on (REF-12).
    fn rules_in_use(&self) -> Option<Arc<Library>> {
        self.settings
            .references
            .then(|| self.rules_files.library().cloned().unwrap_or_default())
    }

    /// Lets agents in while Settings > Allow AI agents (MCP) is on, and runs their calls on the
    /// tabs (D28).
    fn serve_agents(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        // Not in a merge tool's window: it would take the agents from the window that is
        // open already, and take its way in with it when it closes (DIFF-39).
        let wanted = self.settings.agents && self.merge_tool.is_none();
        if wanted != self.agent.is_some() {
            self.agent = None;
            if wanted {
                let started = xml_atlas_mcp::bridge::endpoint_file()
                    .ok_or_else(|| lang.status_no_settings_folder().to_string())
                    .and_then(|file| {
                        let ctx = ctx.clone();
                        xml_atlas_mcp::bridge::Listener::start(file, move || ctx.request_repaint())
                            .map_err(|e| e.to_string())
                    });
                match started {
                    Ok(listener) => self.agent = Some(listener),
                    Err(e) => {
                        self.message = Some(lang.status_cannot_agents(&e));
                        self.settings.agents = false;
                    }
                }
            }
        }
        let Some(agent) = &self.agent else {
            return;
        };
        let calls: Vec<_> = agent.requests.try_iter().collect();
        for request in calls {
            // Typing may have left an index behind its text (TEXT-22).
            for open in self.docs.iter_mut() {
                open.settle();
            }
            let mut docs = crate::agent::WindowDocs {
                docs: &mut self.docs,
                next_id: &mut self.next_id,
                tree_attributes: self.settings.tree_attributes,
                references: self
                    .settings
                    .references
                    .then(|| self.rules_files.library().cloned().unwrap_or_default()),
            };
            let result = xml_atlas_mcp::call(
                &mut docs,
                &request.tool,
                &request.arguments,
                &request.folders,
            );
            let changes = xml_atlas_mcp::tools()
                .iter()
                .any(|t| t.name == request.tool && !t.read_only);
            let target = request.arguments.get("path").and_then(|p| p.as_str());
            let what = match target {
                Some(p) => format!("{} {p}", request.tool),
                None => request.tool.clone(),
            };
            match &result {
                Ok(_) if changes => self.notice = Some(Note::info(format!("Agent: {what}"))),
                Ok(_) => {}
                Err(e) => self.notice = Some(Note::refused(format!("Agent: {what}: {e}"))),
            }
            request.answer(result.map_err(|e| e.to_string()));
        }
    }

    /// Light, dark, or the desktop's preference (WIN-2), and the light style (WIN-8). On Linux the desktop's preference comes
    /// from the settings portal; elsewhere egui follows the system by itself.
    fn apply_theme(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.desktop_theme_rx {
            while let Ok(said) = rx.try_recv() {
                match said {
                    crate::system_theme::Desktop::Theme(theme) => self.desktop_theme = Some(theme),
                    crate::system_theme::Desktop::Accent(accent) => self.accent = accent,
                }
            }
        }
        let wanted = match (self.settings.theme, self.desktop_theme) {
            (ThemeChoice::Light, _) => ThemePreference::Light,
            (ThemeChoice::Dark, _) => ThemePreference::Dark,
            (ThemeChoice::System, Some(theme)) => theme.into(),
            (ThemeChoice::System, None) => ThemePreference::System,
        };
        // Getting the focus back reads the theme files (WIN-10) and the accent colour
        // (WIN-16) again, on Windows and macOS.
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        if focused && !self.was_focused {
            self.theme_files.refresh();
            if cfg!(any(windows, target_os = "macos")) {
                self.accent = crate::system_theme::system_accent();
            }
        }
        self.was_focused = focused;
        self.install_style(ctx);
        self.sync_ui_font(ctx);
        if self.applied_theme != Some(wanted) {
            ctx.set_theme(wanted);
            self.applied_theme = Some(wanted);
        }
    }

    /// The system's UI font, in use only with the style Native (WIN-17).
    fn ui_font(&self) -> Option<&crate::fonts::UiFont> {
        let native = matches!(self.settings.style, Style::Native);
        self.ui_font.as_ref().filter(|_| native)
    }

    /// Native's UI font (WIN-17): looked up on a thread the first time Native is in use, and
    /// handed to egui when it is there and when the style stops being Native. Per frame it
    /// compares two flags.
    fn sync_ui_font(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let native = matches!(self.settings.style, Style::Native);
        if native && !self.ui_font_looked {
            self.ui_font_looked = true;
            self.ui_font_rx = crate::fonts::find_ui_font_later(ctx.clone());
        }
        if let Some(rx) = &self.ui_font_rx {
            match rx.try_recv() {
                Ok(found) => {
                    self.ui_font = found;
                    self.ui_font_rx = None;
                }
                Err(TryRecvError::Disconnected) => self.ui_font_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let wanted = self.ui_font().is_some();
        if wanted != self.ui_font_applied {
            self.ui_font_applied = wanted;
            // Egui takes whole font definitions, so the text font and the script font are
            // handed over again with it; the file the text font was found in is known.
            let mut font = self.settings.text_font.clone();
            if let Err(e) = crate::fonts::apply(ctx, &mut font, self.lang(), self.ui_font()) {
                log::warn!("{}; egui's fonts stay", e.text(Lang::En));
            }
        }
    }

    /// Hands the chosen style's themes to egui when the style, its file or the accent colour
    /// changed, and every style to the examples in Settings when the files or the accent
    /// changed (WIN-9, WIN-10, WIN-12, WIN-16). A chosen file that is gone gives XML Atlas.
    fn install_style(&mut self, ctx: &egui::Context) {
        use crate::theme::Theme;
        let accent = self.accent;
        let generation = self.theme_files.generation();
        if self.applied_styles != Some((generation, accent)) {
            let mut styles = vec![];
            for style in Style::BUILT_IN {
                if let Some((light, dark)) = Theme::built_in_style(&style, accent) {
                    styles.push((style, Arc::new(light), Arc::new(dark)));
                }
            }
            for f in self.theme_files.files() {
                let style = Style::File(f.name.clone());
                styles.push((style, f.light.clone(), f.dark.clone()));
            }
            crate::theme::install_styles(ctx, Arc::new(styles));
            self.applied_styles = Some((generation, accent));
        }
        let version = match &self.settings.style {
            Style::File(name) => match self.theme_files.get(name) {
                Some(f) => f.version,
                None => {
                    log::warn!("the theme {name} is gone: XML Atlas instead");
                    self.settings.style = Style::XmlAtlas;
                    0
                }
            },
            _ => 0,
        };
        // Compared in place: nothing is allocated in a frame where nothing changed.
        if self.applied_style.as_ref().is_some_and(|(style, v, a)| {
            *style == self.settings.style && *v == version && *a == accent
        }) {
            return;
        }
        let wanted = (self.settings.style.clone(), version, accent);
        let (light, dark) = match &self.settings.style {
            Style::File(name) => {
                let Some(f) = self.theme_files.get(name) else {
                    return;
                };
                // Read anew or chosen: the first line left out, on the status bar too.
                if let Some(p) = f.problems.first() {
                    let lang = self.lang();
                    let text =
                        lang.status_theme_problem(&f.name, &p.line.to_string(), &p.part, &p.text);
                    self.notice = Some(Note::refused(text));
                }
                ((*f.light).clone(), (*f.dark).clone())
            }
            built_in => Theme::built_in_style(built_in, accent)
                .unwrap_or_else(|| (Theme::light(), Theme::dark())),
        };
        crate::theme::install(ctx, light, dark);
        self.applied_style = Some(wanted);
    }

    /// View > Theme > Save a copy of this theme (WIN-10): the shown style as a file, chosen,
    /// and the folder shown.
    pub(crate) fn save_theme_copy(&mut self) {
        let lang = self.lang();
        let label = match &self.settings.style {
            Style::XmlAtlas => lang.theme_xml_atlas().to_owned(),
            Style::Classic => lang.theme_classic().to_owned(),
            Style::Native => lang.theme_native().to_owned(),
            Style::File(_) => self
                .settings
                .style
                .file_label()
                .unwrap_or_default()
                .to_owned(),
        };
        let (light, dark) = match &self.settings.style {
            Style::File(name) => match self.theme_files.get(name) {
                Some(f) => ((*f.light).clone(), (*f.dark).clone()),
                None => (crate::theme::Theme::light(), crate::theme::Theme::dark()),
            },
            built_in => crate::theme::Theme::built_in_style(built_in, self.accent)
                .unwrap_or_else(|| (crate::theme::Theme::light(), crate::theme::Theme::dark())),
        };
        // A file name may not hold these on every system.
        let label: String = label
            .chars()
            .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
            .collect();
        match self.theme_files.save_copy(&label, &light, &dark) {
            Ok(name) => {
                self.notice = Some(Note::info(lang.status_theme_saved(&name)));
                self.settings.style = Style::File(name);
                self.open_themes_folder();
            }
            Err(e) => self.message = Some(lang.status_cannot_save_theme(&e.to_string())),
        }
    }

    /// View > Theme > Open the themes folder (WIN-10), made first if there is none.
    pub(crate) fn open_themes_folder(&mut self) {
        let lang = self.lang();
        let Some(dir) = self.theme_files.dir().map(Path::to_path_buf) else {
            return;
        };
        if let Err(e) =
            std::fs::create_dir_all(&dir).and_then(|()| crate::rules_files::show_folder(&dir))
        {
            self.message = Some(lang.status_cannot_open_themes(&e.to_string()));
        }
    }

    /// Writes the settings when they changed since they were last written (WIN-3).
    /// Notes the window's size for the settings (WIN-3).
    fn follow_window(&mut self, ctx: &egui::Context) {
        if let Some(frames) = self.maximize {
            // The window shows after the first frame.
            if frames == 0 {
                self.maximize = Some(1);
                ctx.request_repaint();
            } else {
                self.maximize = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            }
        }
        let now = std::time::Instant::now();
        let seen = crate::sizes::Seen::now(ctx);
        if let Some(wait) = self.window.observe(seen, &mut self.settings.window, now) {
            ctx.request_repaint_after(wait);
        }
    }

    /// The language the window's texts are in (LANG-6).
    fn lang(&self) -> Lang {
        self.settings
            .language
            .language(self.system_language.as_deref())
    }

    fn save_settings(&mut self) {
        self.settings.find = self.find.options();
        if self.settings == self.saved {
            return;
        }
        match self.settings.save() {
            Ok(()) => self.saved = self.settings.clone(),
            Err(e) => {
                log::warn!("cannot save settings: {e}");
                // Do not try again every frame.
                self.saved = self.settings.clone();
            }
        }
    }

    /// Runs `action`, or first shows the document it would lose changes in and asks whether
    /// to save them (OPEN-11). Quitting asks about each modified document in turn.
    fn request(&mut self, ctx: &egui::Context, action: Action) {
        let ask = match &action {
            Action::Close(id) => self
                .docs
                .position(|o| o.id == *id)
                .filter(|&i| self.docs.get(i).is_some_and(|o| o.doc.is_modified())),
            Action::Quit => self.docs.position(|o| o.doc.is_modified() && !o.discard),
        };
        match ask {
            Some(i) => {
                self.docs.select(i);
                self.confirm = Some(action);
            }
            None => self.perform(ctx, action),
        }
    }

    fn perform(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Close(id) => {
                if let Some(i) = self.docs.position(|o| o.id == id) {
                    self.docs.close(i);
                    self.notice = None;
                }
                self.close_lost_comparisons();
            }
            Action::Quit => {
                // The rules editor asks about its changes first (REF-15).
                if !self.rules_files.may_quit() {
                    return;
                }
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// The "save changes?" dialog about the tab shown. Save goes on only if saving worked.
    fn confirm_dialog(&mut self, ui: &mut Ui) {
        let Some(action) = self.confirm.clone() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let lang = self.lang();
        let name = self
            .docs
            .active()
            .and_then(|o| tab_name(o, lang))
            .unwrap_or_else(|| lang.unsaved_the_document().into());
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("save-changes")).show(&ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(lang.unsaved_title());
            ui.label(lang.unsaved_question(&name));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(lang.unsaved_save()).clicked() {
                    answer = Some(Answer::Save);
                }
                if ui.button(lang.unsaved_discard()).clicked() {
                    answer = Some(Answer::Discard);
                }
                if ui.button(lang.dialog_cancel()).clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(Answer::Cancel);
        }
        let Some(answer) = answer else { return };
        self.confirm = None;
        match (answer, action) {
            (Answer::Save, action) => {
                if self.save() {
                    self.request(&ctx, action);
                } else {
                    self.cancel_quit();
                }
            }
            (Answer::Discard, Action::Close(id)) => self.perform(&ctx, Action::Close(id)),
            (Answer::Discard, Action::Quit) => {
                if let Some(open) = self.docs.active_mut() {
                    open.discard = true;
                }
                self.request(&ctx, Action::Quit);
            }
            (Answer::Cancel, _) => self.cancel_quit(),
        }
    }

    /// Saving was refused because the text does not fit the file's encoding (OPEN-8): says
    /// what and where, and offers to show it or to save as UTF-8 instead.
    fn encoding_dialog(&mut self, ui: &mut Ui) {
        let Some((path, error)) = self.unencodable.clone() else {
            return;
        };
        let ctx = ui.ctx().clone();
        let Some(open) = self.docs.active() else {
            self.unencodable = None;
            return;
        };
        let lang = self.lang();
        let text = match &error {
            Unencodable::Char {
                offset,
                ch,
                encoding,
            } => {
                let line = open.doc.line_of(*offset as u64);
                let column = xml_atlas_engine::text::column(&open.doc, *offset) + 1;
                lang.encoding_char(
                    &ch.to_string(),
                    &(line + 1).to_string(),
                    &column.to_string(),
                    encoding,
                )
            }
            Unencodable::Lossy { encoding } => lang.encoding_lossy(encoding, "\u{FFFD}"),
        };
        let (mut show, mut utf8, mut cancel) = (false, false, false);
        let modal = egui::Modal::new(egui::Id::unique("unencodable")).show(&ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(lang.encoding_title());
            ui.label(text);
            ui.label(lang.encoding_note());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                utf8 = ui.button(lang.encoding_save_utf8()).clicked();
                if matches!(error, Unencodable::Char { .. }) {
                    show = ui.button(lang.encoding_show()).clicked();
                }
                cancel = ui.button(lang.dialog_cancel()).clicked();
            });
        });
        if utf8 {
            self.unencodable = None;
            self.save_as_utf8(Some(path));
        } else if show {
            self.unencodable = None;
            if let (Some(open), Unencodable::Char { offset, ch, .. }) =
                (self.docs.active_mut(), error)
            {
                open.text.sel = Some(xml_atlas_engine::text::Selection {
                    anchor: offset,
                    head: offset + ch.len_utf8(),
                });
                open.text.scroll_to = Some(offset as u64);
                open.text.reveal = true;
                open.text.focus = true;
            }
        } else if cancel || modal.should_close() {
            self.unencodable = None;
        }
    }

    /// File > Save as UTF-8 (OPEN-8): the document is saved in UTF-8 from now on, its
    /// declaration changed to say so, to `path` or to its own file.
    fn save_as_utf8(&mut self, path: Option<PathBuf>) {
        let Some(open) = self.docs.active_mut() else {
            return;
        };
        if let Err(e) = open.edit(|doc| Ok(doc.convert_to_utf8())) {
            let why = crate::engine_words::edit_error(self.lang(), &e);
            let message = self.lang().status_cannot_utf8(&why);
            self.message = Some(message);
            return;
        }
        let path = path.or_else(|| open.doc.path.clone());
        match path {
            Some(p) => {
                if self.save_to(p) {
                    let note = self.lang().status_saved_utf8();
                    self.notice = Some(Note::info(note));
                }
            }
            None => {
                self.save();
            }
        }
    }

    /// Quitting stopped: a later quit asks about every modified document again.
    fn cancel_quit(&mut self) {
        self.installer.quit_cancelled();
        for open in self.docs.iter_mut() {
            open.discard = false;
        }
    }

    /// Closes the tab shown, asking first if it has unsaved changes.
    fn close_tab(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.docs.active().map(|o| o.id) {
            self.request(ctx, Action::Close(id));
        }
    }

    /// The tabs, one per document (OPEN-5): click shows one, × or a middle click closes it.
    /// Ctrl+click chooses a second tab beside the active one, and the right-click menu
    /// compares with another tab (DIFF-42, DIFF-43).
    fn tab_bar(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        let mut show = None;
        let mut close = None;
        let mut choose = None;
        let mut compare = None;
        let names: Vec<(egui::Id, String, bool)> = self
            .docs
            .iter()
            .map(|o| {
                let name = tab_name(o, lang).unwrap_or_else(|| lang.tabs_untitled().into());
                (o.id, name, comparable(o))
            })
            .collect();
        egui::ScrollArea::horizontal()
            .id_salt("tabs")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, open) in self.docs.iter().enumerate() {
                        let path = open.doc.path.as_deref();
                        let mut name =
                            tab_name(open, lang).unwrap_or_else(|| lang.tabs_untitled().into());
                        if open.doc.is_modified() {
                            name.push_str(" *");
                        }
                        let active = i == self.docs.active_index();
                        let mut hover = path.map(|p| p.display().to_string()).unwrap_or_default();
                        let name = match open.disk {
                            Some(change) => {
                                hover.push_str(&format!("\n{}", disk_text(lang, change)));
                                RichText::new(name).color(ui.visuals().warn_fg_color)
                            }
                            None => RichText::new(name),
                        };
                        let tab = ui.selectable_label(active, name).on_hover_text(hover);
                        if self.chosen == Some(open.id) && !active {
                            // Chosen beside the active one: framed, not filled (DIFF-42).
                            let stroke = ui.visuals().selection.stroke;
                            ui.painter().rect_stroke(
                                tab.rect,
                                ui.visuals().widgets.inactive.corner_radius,
                                stroke,
                                egui::StrokeKind::Inside,
                            );
                        }
                        if tab.clicked() {
                            if ui.input(|i| i.modifiers.command) {
                                choose = Some(open.id);
                            } else {
                                show = Some(i);
                            }
                        }
                        let this = (open.id, comparable(open));
                        tab.context_menu(|ui| {
                            let why = (!this.1).then_some(lang.why_not_comparable_tab());
                            ui.add_enabled_ui(why.is_none(), |ui| {
                                ui.menu_button(lang.tab_compare_with(), |ui| {
                                    let others: Vec<_> = names
                                        .iter()
                                        .filter(|(id, _, ok)| *ok && *id != this.0)
                                        .collect();
                                    if others.is_empty() {
                                        ui.label(RichText::new(lang.why_no_other_tab()).weak());
                                    }
                                    for (id, name, _) in others {
                                        if ui.button(name).clicked() {
                                            compare = Some((this.0, *id));
                                        }
                                    }
                                });
                            })
                            .response
                            .on_disabled_hover_text(why.unwrap_or_default());
                        });
                        if tab.middle_clicked() {
                            close = Some(open.id);
                        }
                        let x = ui
                            .add(egui::Button::new(RichText::new("×").weak()).frame(false))
                            .on_hover_text(keys::tip(
                                ui.ctx(),
                                lang,
                                lang.tool_close_tab(),
                                &keys::CLOSE,
                            ));
                        if x.clicked() {
                            close = Some(open.id);
                        }
                        ui.separator();
                    }
                });
            });
        if let Some(i) = show {
            // A plain click chooses one tab (DIFF-42).
            self.chosen = None;
            if i != self.docs.active_index() {
                self.docs.select(i);
                self.notice = None;
            }
        }
        if let Some(id) = choose {
            self.choose_tab(id);
        }
        if let Some((left, right)) = compare {
            self.compare_tabs(ui.ctx(), left, right);
        }
        if let Some(id) = close {
            self.request(ui.ctx(), Action::Close(id));
        }
    }

    /// Ctrl+click on tab `id` (DIFF-42): chooses it beside the active one, which stays
    /// active, or takes it out again; at most two are chosen, so it replaces the one chosen
    /// before. A comparison or a merge is not chosen, and nor is the active tab.
    pub(crate) fn choose_tab(&mut self, id: egui::Id) {
        let can = self
            .docs
            .iter()
            .find(|o| o.id == id)
            .is_some_and(comparable);
        if !can || self.docs.active().is_some_and(|o| o.id == id) {
            return;
        }
        self.chosen = if self.chosen == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    /// Ctrl+W closes the tab shown; Ctrl+Tab and Ctrl+Page Down show the next tab,
    /// Ctrl+Shift+Tab and Ctrl+Page Up the one before (OPEN-5).
    /// The next tab, or the previous one.
    fn switch_tab(&mut self, back: bool) {
        self.docs.cycle(back);
        self.notice = None;
    }

    fn tab_shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key)))
        };
        if keys::consume(ctx, &keys::COMPARE_TABS) {
            self.compare_chosen_tabs(ctx);
        }
        // Back first: Ctrl+Tab would match Ctrl+Shift+Tab too.
        if keys::consume(ctx, &keys::CLOSE) {
            self.close_tab(ctx);
        } else if keys::consume(ctx, &keys::PREVIOUS_TAB) || pressed(Key::PageUp) {
            self.switch_tab(true);
        } else if keys::consume(ctx, &keys::NEXT_TAB) || pressed(Key::PageDown) {
            self.switch_tab(false);
        }
    }

    /// The window title: the file of the tab shown.
    fn update_title(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        let title = match self.docs.active().and_then(|o| tab_name(o, lang)) {
            Some(name) => format!("{name} — XML Atlas"),
            None => "XML Atlas".to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn pick_file(&mut self, ctx: &egui::Context) {
        if let Some(paths) = open_dialog(self.lang()).pick_files() {
            for path in paths {
                self.open_file(ctx, path);
            }
        }
    }

    /// Tools > Compare with…: asks for the second file and compares it with the active
    /// document as it is now (DIFF-8).
    fn compare_with(&mut self, ctx: &egui::Context) {
        if self.docs.is_empty() {
            return;
        }
        let Some(path) = open_dialog(self.lang()).pick_file() else {
            return;
        };
        self.compare_file(ctx, path);
    }

    /// Compares the active document, on the left, with the file at `path`.
    fn compare_file(&mut self, ctx: &egui::Context, path: PathBuf) {
        let Some(open) = self.docs.active() else {
            return;
        };
        let name = open.doc.path.as_deref().map(file_name).unwrap_or_default();
        use crate::compare_view::{Input, start};
        let right = (file_name(&path), Input::File(path));
        self.compare = Some(start(
            ctx,
            (name, Input::Bytes(Arc::clone(&open.doc.src), open.doc.kind)),
            right,
            target_of(open, Side::Left),
            None,
        ));
    }

    /// The two tabs *Compare tabs* compares: the active one, on the left, and the one chosen
    /// beside it (DIFF-42, DIFF-43).
    fn tabs_to_compare(&self) -> Option<(egui::Id, egui::Id)> {
        let active = self.docs.active()?;
        let chosen = self.chosen?;
        let other = self.docs.iter().find(|o| o.id == chosen)?;
        (chosen != active.id
            && comparable(active)
            && comparable(other)
            && active.doc.kind == other.doc.kind)
            .then_some((active.id, chosen))
    }

    /// Why *Compare tabs* cannot be used now (DIFF-43); `None` when it can.
    pub(crate) fn why_not_compare_tabs(&self) -> Option<&'static str> {
        let lang = self.lang();
        if self.docs.active().is_some_and(|o| !comparable(o)) {
            Some(lang.why_not_comparable_tab())
        } else if self.docs.active().zip(self.chosen).is_some_and(|(a, id)| {
            self.docs
                .iter()
                .any(|o| o.id == id && o.doc.kind != a.doc.kind)
        }) {
            Some(lang.why_kinds_differ())
        } else if self.tabs_to_compare().is_none() {
            Some(lang.why_choose_two_tabs())
        } else {
            None
        }
    }

    /// *Compare tabs*: the active tab with the one chosen beside it.
    pub(crate) fn compare_chosen_tabs(&mut self, ctx: &egui::Context) {
        if let Some((left, right)) = self.tabs_to_compare() {
            self.compare_tabs(ctx, left, right);
        }
    }

    /// Compares tab `left` with tab `right`, each as its text is now, in a tab of its own
    /// that follows both (DIFF-44). The comparison of the two that is there already is
    /// shown instead.
    pub(crate) fn compare_tabs(&mut self, ctx: &egui::Context, left: egui::Id, right: egui::Id) {
        self.chosen = None;
        let same = |o: &Open| {
            o.pair.as_ref().is_some_and(|p| {
                let tabs = p.tabs();
                tabs.contains(&left) && tabs.contains(&right)
            })
        };
        if let Some(i) = self.docs.position(same) {
            self.docs.select(i);
            return;
        }
        let find = |id| {
            self.docs
                .iter()
                .find(|o| o.id == id)
                .filter(|o| comparable(o))
        };
        let (Some(l), Some(r)) = (find(left), find(right)) else {
            return;
        };
        let lang = self.lang();
        let name = |o: &Open| tab_name(o, lang).unwrap_or_else(|| lang.tabs_untitled().into());
        use crate::compare_view::{Input, start};
        let state = start(
            ctx,
            (name(l), Input::Bytes(Arc::clone(&l.doc.src), l.doc.kind)),
            (name(r), Input::Bytes(Arc::clone(&r.doc.src), r.doc.kind)),
            target_of(l, Side::Left),
            Some(target_of(r, Side::Right)),
        );
        self.next_id += 1;
        let id = egui::Id::unique(("comparison", self.next_id));
        let mut open = Open::new(Document::from_bytes(Vec::new()), id);
        open.number = self.next_id;
        open.read_only = true;
        open.pair = Some(Box::new(state));
        self.docs.push(open);
        self.notice = None;
    }

    /// Closes each comparison of two tabs that lost one of them (DIFF-44), and forgets a
    /// chosen tab that is gone.
    fn close_lost_comparisons(&mut self) {
        let there =
            |docs: &crate::tabs::Tabs<Open>, id: egui::Id| docs.position(|o| o.id == id).is_some();
        while let Some(i) = self.docs.position(|o| {
            o.pair
                .as_ref()
                .is_some_and(|p| p.tabs().into_iter().any(|t| !there(&self.docs, t)))
        }) {
            self.docs.close(i);
        }
        if self.chosen.is_some_and(|c| !there(&self.docs, c)) {
            self.chosen = None;
        }
    }

    /// Whether the tab shown is a comparison of two tabs (DIFF-44).
    pub(crate) fn in_comparison_tab(&self) -> bool {
        self.docs.active().is_some_and(|o| o.pair.is_some())
    }

    /// Tools > Compare with revision…: lists the file's commits to choose from (DIFF-12).
    fn compare_with_revision(&mut self, ctx: &egui::Context) {
        let Some(open) = self.docs.active() else {
            return;
        };
        let Some(path) = open.doc.path.as_deref() else {
            return;
        };
        let picker = crate::revision_picker::Picker::open(
            ctx,
            path,
            file_name(path),
            Arc::clone(&open.doc.src),
        );
        // The document goes on the right (DIFF-12), with the text it has now.
        self.revisions = Some((picker, target_of(open, Side::Right)));
    }

    /// The revision window, and the compare view it starts.
    fn revision_window(&mut self, ctx: &egui::Context) {
        use crate::revision_picker::Request;
        let lang = self.lang();
        let Some((picker, target)) = &mut self.revisions else {
            return;
        };
        match picker.show(ctx, lang) {
            Request::None => {}
            Request::Close => self.revisions = None,
            Request::Compare(choice) => {
                let (left, right) = *choice;
                let target = *target;
                self.revisions = None;
                // The view shows on its tab, which may not be the active one any more.
                if let Some(i) = self.docs.position(|o| o.id == target.tab) {
                    self.docs.select(i);
                    self.compare = Some(crate::compare_view::start(ctx, left, right, target, None));
                }
            }
        }
    }

    /// Whether the merge view stands in the place of the active tab's views (DIFF-36).
    fn merging(&self) -> bool {
        self.docs.active().is_some_and(|o| o.merge.is_some())
    }

    /// Tools > Merge files…: asks for the files, with the active tab's file as
    /// mine (DIFF-35).
    fn ask_for_merge(&mut self) {
        let mine = self.docs.active().and_then(|o| o.doc.path.clone());
        self.merge_dialog = Some(MergeDialog::new([None, mine, None]));
    }

    /// The window of [`App::ask_for_merge`].
    fn merge_window(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        self.poll_merge_file();
        let picking = self.merge_picking.is_some();
        let Some(dialog) = &mut self.merge_dialog else {
            return;
        };
        let (mut start, mut cancel, mut pick) = (false, false, None);
        let modal = egui::Modal::new(egui::Id::unique("three-way-merge")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.heading(lang.merge3_title());
            ui.label(lang.merge3_intro());
            ui.add_space(6.0);
            let rows = [
                (lang.merge3_file_base(), lang.merge3_file_base_hint()),
                (lang.merge3_file_mine(), lang.merge3_file_mine_hint()),
                (lang.merge3_file_theirs(), lang.merge3_file_theirs_hint()),
            ];
            let mut entered = false;
            for (row, ((label, hint), field)) in rows.into_iter().zip(&mut dialog.files).enumerate()
            {
                ui.horizontal(|ui| {
                    // One system dialog at a time. The buttons are one width, so that the
                    // paths stand below one another.
                    let size = egui::vec2(90.0, ui.spacing().interact_size.y);
                    let button = ui.add_enabled_ui(!picking, |ui| {
                        ui.add_sized(size, egui::Button::new(label))
                    });
                    if button.inner.on_hover_text(hint).clicked() {
                        pick = Some(row);
                    }
                    let empty = if row == 0 {
                        lang.merge3_no_base()
                    } else {
                        lang.merge3_no_file()
                    };
                    let edit = egui::TextEdit::singleline(&mut field.text)
                        .hint_text(empty)
                        .desired_width(ui.available_width());
                    let response = ui.add(edit);
                    if response.changed() {
                        dialog.error = None;
                    }
                    entered |=
                        response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    // A long path is whole on hover.
                    if !field.text.is_empty() {
                        response.on_hover_text(field.text.as_str());
                    }
                });
            }
            if let Some(error) = &dialog.error {
                ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = dialog.files[1..].iter().all(|f| f.path().is_some());
                let ready = ready && !picking;
                start = ui
                    .add_enabled(ready, egui::Button::new(lang.merge3_start()))
                    .on_disabled_hover_text(lang.merge3_choose_two())
                    .clicked()
                    || (entered && ready);
                cancel = ui.button(lang.dialog_cancel()).clicked();
            });
        });
        if start {
            let files = dialog.files.each_ref().map(PathField::path);
            let output = dialog.output.take();
            self.merge_dialog = None;
            self.start_merge(ctx, files, output);
        } else if cancel || modal.should_close() {
            self.merge_dialog = None;
            // What a system dialog that is still open gives is not wanted any more.
            self.merge_picking = None;
        } else if let Some(row) = pick {
            self.merge_picking = Some((row, pick_file_on_a_thread(ctx, lang)));
        }
    }

    /// Puts the file chosen in the system's dialog into its row of the merge window.
    fn poll_merge_file(&mut self) {
        let Some((row, rx)) = &self.merge_picking else {
            return;
        };
        let (row, picked) = match rx.try_recv() {
            Ok(picked) => (*row, picked),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (*row, None),
        };
        self.merge_picking = None;
        if let (Some(dialog), Some(path)) = (&mut self.merge_dialog, picked) {
            dialog.files[row].set(path);
            dialog.error = None;
        }
    }

    /// Reads and merges the files on a thread; [`App::poll_merge`] shows the result.
    fn start_merge(
        &mut self,
        ctx: &egui::Context,
        files: merge_view::Files,
        output: Option<PathBuf>,
    ) {
        self.message = None;
        self.merge_loading = Some((merge_view::load(ctx, files.clone()), files, output));
    }

    /// A merge that has been read becomes a new tab, or the window that asked for the
    /// files and the status bar say why not.
    fn poll_merge(&mut self) {
        let Some((rx, files, output)) = &self.merge_loading else {
            return;
        };
        let loaded = match rx.try_recv() {
            Ok(loaded) => loaded,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(merge_view::LoadError::Merge(
                xml_atlas_engine::merge3::Merge3Error::BadResult,
            )),
        };
        let (files, output) = (files.clone(), output.clone());
        self.merge_loading = None;
        let lang = self.lang();
        let made = loaded.and_then(|l| {
            merge_view::MergeView::new(l, files.clone()).map_err(merge_view::LoadError::Merge)
        });
        match made {
            Ok((mut view, result)) => {
                view.output = output;
                self.add_document(result);
                if let Some(open) = self.docs.active_mut() {
                    open.merge = Some(Box::new(view));
                    merge_view::highlight_nothing(open);
                }
                self.message = None;
            }
            Err(e) => {
                let why = match e {
                    merge_view::LoadError::Open(path, e) => {
                        format!("{}: {e}", path.display())
                    }
                    merge_view::LoadError::Merge(e) => crate::engine_words::merge3_error(lang, &e),
                };
                let why = lang.merge3_cannot(&why);
                self.message = Some(why.clone());
                // The window comes back with the paths, so that one can be corrected,
                // unless it has been opened again meanwhile.
                self.merge_dialog.get_or_insert_with(|| {
                    let mut dialog = MergeDialog::new(files);
                    dialog.error = Some(why);
                    dialog.output = output;
                    dialog
                });
            }
        }
    }

    /// Draws the merge view when the active tab is the result of a merge, and does what was
    /// asked of it. `false` when the tab's own views are to be drawn.
    fn merge_views(&mut self, ui: &mut Ui) -> bool {
        let lang = self.lang();
        let font = self.settings.text_font.font_id();
        let wrap = self.settings.word_wrap;
        let format = self.settings.format;
        let Some(open) = self.docs.active_mut() else {
            return false;
        };
        // Taken out, so that the view and its result can both be changed.
        let Some(mut view) = open.merge.take() else {
            return false;
        };
        let ctx = ui.ctx().clone();
        view.sync(&ctx, open);
        merge_view::keys(&ctx, &mut view, open);
        let request = merge_view::show(ui, &mut view, open, lang, &format, wrap, &font);
        open.merge = Some(view);
        if request == merge_view::Request::Save {
            self.save();
        }
        true
    }

    /// The keys of the active tab's views: the diagram, Find, XPath, Go to line, and moving
    /// and editing in tree and grid. While the compare view stands in their place (DIFF-8)
    /// they do nothing, so that none changes what cannot be seen, as Delete would.
    fn view_shortcuts(&mut self, ctx: &egui::Context) {
        if self.comparing() || self.merging() || self.in_comparison_tab() {
            return;
        }
        // Before Ctrl+D (Duplicate), which would match it too.
        if !self.docs.is_empty() && ctx.input_mut(|i| i.consume_shortcut(&crate::diagram::TOGGLE)) {
            self.settings.show_diagram(!self.settings.diagram);
        }
        // Before Find's: F3 steps through the XPath results while their bar is open, and
        // through a diagram box's elements while the find bar is closed.
        self.xpath.shortcuts(ctx, self.docs.active_mut());
        if self.settings.diagram
            && !self.find.visible
            && let Some(open) = self.docs.active_mut()
        {
            crate::diagram::shortcuts(ctx, open);
        }
        self.find.shortcuts(ctx, self.docs.active_mut());
        self.goto.shortcuts(ctx, !self.docs.is_empty());
        if self.confirm.is_none()
            && let Some(open) = self.docs.active_mut()
        {
            // A hidden grid takes no keys: they go to the tree.
            let grid_shown = self.settings.grid;
            if !grid_shown && open.keys == Pane::Grid {
                open.keys = Pane::Tree;
            }
            // So does a closed tree (WIN-19): the grid, if it is shown.
            if !self.settings.tree && open.keys == Pane::Tree && grid_shown {
                open.keys = Pane::Grid;
            }
            crate::nav::handle(ctx, open);
        }
    }

    /// Whether the compare view stands in the place of the active tab's views (DIFF-8).
    fn comparing(&self) -> bool {
        let tab = self.compare.as_ref().map(|s| s.tab());
        tab.is_some() && self.docs.active().map(|o| o.id) == tab
    }

    /// Draws the compare view when the active tab has one, and does what was asked of it.
    /// `false` when the tab's own views are to be drawn.
    fn compare_views(&mut self, ui: &mut Ui) -> bool {
        use crate::compare_view as cv;
        let ctx = ui.ctx().clone();
        // A comparison closes with its tab, or with either of its two tabs.
        if let Some(tab) = self.compare.as_ref().map(|s| s.tab())
            && self.docs.position(|o| o.id == tab).is_none()
        {
            self.compare = None;
        }
        self.close_lost_comparisons();
        let lang = self.lang();
        let font = self.settings.text_font.font_id();
        let (format, wrap) = (self.settings.format, self.settings.word_wrap);
        // A copy, since the closure cannot borrow `self`: written back below (DIFF-46).
        let mut together = self.settings.compare_scroll_together;
        let mut show = |state: &mut cv::State, docs: &crate::tabs::Tabs<Open>| {
            follow_tabs(&ctx, state, docs);
            cv::show(ui, state, lang, &format, wrap, &font, &mut together)
        };
        // Asked here: the menu or a tab click may have changed the tab this frame.
        let i = self.docs.active_index();
        let request = if let Some(mut state) = self.docs.get_mut(i).and_then(|o| o.pair.take()) {
            let request = show(&mut state, &self.docs);
            if let Some(open) = self.docs.get_mut(i) {
                open.pair = Some(state);
            }
            if request == cv::Request::Close
                && let Some(id) = self.docs.get(i).map(|o| o.id)
            {
                self.request(&ctx, Action::Close(id));
                return true;
            }
            request
        } else if self.comparing()
            && let Some(state) = &mut self.compare
        {
            let request = show(state, &self.docs);
            if request == cv::Request::Close {
                self.compare = None;
            }
            request
        } else {
            return false;
        };
        self.settings.compare_scroll_together = together;
        match request {
            cv::Request::None | cv::Request::Close => {}
            cv::Request::Take(into) => self.take_difference(false, into),
            cv::Request::TakeAll(into) => self.take_difference(true, into),
        }
        true
    }

    /// Take from the other side, or Take all, of the compare view shown (DIFF-15 to
    /// DIFF-20): the engine's edit, applied to the target's tab as one undo step.
    fn take_difference(&mut self, all: bool, into: Side) {
        let i = self.docs.active_index();
        if let Some(mut state) = self.docs.get_mut(i).and_then(|o| o.pair.take()) {
            self.take_into_tab(&mut state, all, into);
            if let Some(open) = self.docs.get_mut(i) {
                open.pair = Some(state);
            }
        } else if self.comparing()
            && let Some(mut state) = self.compare.take()
        {
            self.take_into_tab(&mut state, all, into);
            self.compare = Some(state);
        }
    }

    /// [`App::take_difference`] with the comparison `state`, taken out of where it is kept:
    /// into the tab on side `into`, when that side is one (DIFF-45).
    fn take_into_tab(&mut self, state: &mut crate::compare_view::State, all: bool, into: Side) {
        use crate::compare_view::State;
        let lang = self.lang();
        let State::Shown(c) = state else {
            return;
        };
        let Some(target) = c.target_on(into) else {
            return;
        };
        let tab = target.tab;
        let Some(open) = self
            .docs
            .position(|o| o.id == tab)
            .and_then(|i| self.docs.get_mut(i))
        else {
            return;
        };
        open.settle();
        // The tab changed since it was compared: the view compares again first.
        if open.doc.revision() != target.revision {
            return;
        }
        let refused = |why: &str| Note::refused(lang.status_refused(lang.cannot_take(), why));
        let edit = match c.take(all, into) {
            Ok(edit) => edit,
            Err(e) => {
                self.notice = Some(refused(&crate::engine_words::merge_error(lang, &e)));
                return;
            }
        };
        let step = crate::engine_words::step_name(lang, edit.label());
        match open.edit(|doc| doc.apply(edit).map(|()| true)) {
            Ok(_) => {
                open.cursor_to_change();
                c.taken(all, into);
                self.notice = Some(Note::info(step));
            }
            Err(e) => self.notice = Some(refused(&crate::engine_words::edit_error(lang, &e))),
        }
    }

    fn format_document(&mut self) {
        if self.in_comparison_tab() {
            return;
        }
        // TOML has neither (DATA-11).
        if self
            .docs
            .active()
            .is_some_and(|o| o.doc.kind == DocKind::Toml)
        {
            return;
        }
        // Typing may have left the index behind the text: read it first (D19).
        if let Some(open) = self.docs.active_mut() {
            open.settle();
        }
        let Some(open) = self.docs.active() else {
            return;
        };
        let chosen = open.doc.format_options(self.settings.format);
        let lang = self.lang();
        self.replace_with(
            StepName::Format,
            open.doc.format(&chosen.options),
            |options| {
                let summary = crate::engine_words::format_summary(lang, &options);
                let done = lang.status_formatted(&summary);
                if chosen.from_document.is_empty() {
                    done
                } else {
                    lang.status_from_comment(&done, &chosen.from_document.join(", "))
                }
            },
            chosen.options,
        );
        if let Some(open) = self.docs.active_mut() {
            open.formatted();
        }
    }

    /// View > Formatted view, and the buttons of the notices (TEXT-24): on or off in the
    /// active tab, its views at the same place. The keyboard goes back to the text.
    pub(crate) fn toggle_formatted(&mut self) {
        let format = self.settings.format;
        if self.comparing() || self.in_comparison_tab() {
            return;
        }
        if let Some(open) = self.docs.active_mut() {
            if open.formatted_view.is_some() {
                open.show_file_text();
            } else {
                open.show_formatted(format);
            }
            open.text.focus = true;
        }
    }

    /// View > Word wrap and Alt+Z (TEXT-13): for a tab with a choice of its own (a minified
    /// file, TEXT-23) only that tab, else the setting for every tab.
    fn toggle_wrap(&mut self) {
        // Word wrap does not apply in the formatted view (TEXT-37).
        if self
            .docs
            .active()
            .is_some_and(|o| o.formatted_view.is_some())
        {
            return;
        }
        let setting = self.settings.word_wrap;
        match self.docs.active_mut() {
            Some(open) if open.wrap.is_some() => open.wrap = Some(!open.wraps(setting)),
            _ => self.settings.word_wrap = !setting,
        }
    }

    /// Tools > Compact (FMT-14): the document on one line.
    fn compact_document(&mut self) {
        // TOML has neither (DATA-11).
        if self
            .docs
            .active()
            .is_some_and(|o| o.doc.kind == DocKind::Toml)
        {
            return;
        }
        // Typing may have left the index behind the text: read it first (D19).
        if let Some(open) = self.docs.active_mut() {
            open.settle();
        }
        let Some(open) = self.docs.active() else {
            return;
        };
        let options = self.settings.format;
        let result = open.doc.compact(&options);
        let lang = self.lang();
        self.replace_with(
            StepName::Compact,
            result,
            |o| {
                let mut s = lang.status_compacted().to_string();
                if o.remove_comments {
                    s = lang.status_comments_removed(&s);
                }
                if o.trim_text {
                    s = lang.status_text_trimmed(&s);
                }
                s
            },
            options,
        );
    }

    /// Replaces the document with the result of Format or Compact, as one undo step called
    /// `label` (FMT-9).
    fn replace_with(
        &mut self,
        step: StepName,
        result: Result<Vec<u8>, FormatError>,
        notice: impl FnOnce(FormatOptions) -> String,
        options: FormatOptions,
    ) {
        let lang = self.lang();
        let Some(open) = self.docs.active_mut() else {
            return;
        };
        match result {
            Ok(out) => {
                let edit = Edit::whole(step.clone(), open.doc.src.len(), out);
                match open.edit(|doc| doc.apply(edit).map(|()| true)) {
                    Ok(_) => self.notice = Some(Note::info(notice(options))),
                    // Already formatted: the edit changes nothing.
                    Err(EditError::Empty) => self.notice = Some(Note::info(notice(options))),
                    Err(e) => {
                        let step = crate::engine_words::step_name(lang, &step);
                        let why = crate::engine_words::edit_error(lang, &e);
                        self.message = Some(lang.status_cannot_step(&step, &why));
                    }
                }
            }
            Err(e) => {
                let why = crate::engine_words::format_error(lang, &e);
                self.message = Some(lang.status_cannot_format(&why));
            }
        }
    }

    /// Edit > Undo.
    fn undo(&mut self) {
        let lang = self.lang();
        let Some(open) = self.docs.active_mut() else {
            return;
        };
        let mut label = None;
        if let Ok(true) = open.edit(|doc| {
            label = doc.undo();
            Ok(label.is_some())
        }) {
            open.cursor_to_change();
            self.notice = label.map(|step| {
                let step = crate::engine_words::step_name(lang, &step);
                Note::info(lang.status_undid(&step))
            });
        }
    }

    /// Edit > Redo.
    fn redo(&mut self) {
        let lang = self.lang();
        let Some(open) = self.docs.active_mut() else {
            return;
        };
        let mut label = None;
        if let Ok(true) = open.edit(|doc| {
            label = doc.redo();
            Ok(label.is_some())
        }) {
            open.cursor_to_change();
            self.notice = label.map(|step| {
                let step = crate::engine_words::step_name(lang, &step);
                Note::info(lang.status_redid(&step))
            });
        }
    }

    /// Tools > Format options: indent and attribute wrapping for this session.
    fn format_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        let Some(mut edit) = self.format_dialog else {
            return;
        };
        let overrides = self
            .docs
            .active()
            .map(|o| o.doc.format_options(edit).from_document)
            .unwrap_or_default();
        let mut close = None;
        let modal = egui::Modal::new(egui::Id::unique("format-options")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(lang.format_title());
            ui.add_space(6.0);
            crate::settings_window::format_options(ui, lang, &mut edit);
            if !overrides.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(lang.format_overrides(&overrides.join(", ")))
                        .color(ui.visuals().warn_fg_color),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(lang.dialog_ok()).clicked() {
                    close = Some(true);
                }
                if ui.button(lang.dialog_cancel()).clicked() {
                    close = Some(false);
                }
                if ui.button(lang.format_defaults()).clicked() {
                    edit = FormatOptions::default();
                }
            });
        });
        if modal.should_close() && close.is_none() {
            close = Some(false);
        }
        match close {
            Some(true) => {
                self.settings.format = edit;
                self.format_dialog = None;
            }
            Some(false) => self.format_dialog = None,
            None => self.format_dialog = Some(edit),
        }
    }

    /// Saves the document. False if there is none, the user cancelled, or writing failed.
    fn save(&mut self) -> bool {
        // A comparison of two tabs has no document to save (DIFF-44).
        if self.in_comparison_tab() {
            return false;
        }
        // Said before a file is asked for.
        if self.refuse_merge_save(None) {
            return false;
        }
        let Some(open) = self.docs.active_mut() else {
            return false;
        };
        let output = open.merge.as_ref().and_then(|m| m.output.clone());
        let path = match open.doc.path.clone().or(output) {
            Some(p) => p,
            None => match save_dialog(suggested_save(open).as_deref()).save_file() {
                Some(p) => p,
                None => return false,
            },
        };
        self.save_to(path)
    }

    /// Whether the tab shown is the result of a merge that may not be saved: not while a
    /// conflict is open (DIFF-38), and never over its base or theirs (DIFF-24). Says why
    /// in the status bar.
    fn refuse_merge_save(&mut self, path: Option<&Path>) -> bool {
        let lang = self.lang();
        let Some(view) = self.docs.active().and_then(|o| o.merge.as_deref()) else {
            return false;
        };
        let why = view.why_not_save(lang).or_else(|| {
            let path = path.filter(|p| view.is_protected(p))?;
            Some(lang.merge3_not_over_input(&path.display().to_string()))
        });
        let refused = why.is_some();
        if let Some(why) = why {
            self.message = Some(lang.status_cannot_save_result(&why));
        }
        refused
    }

    /// File > Save As: the document under a name chosen now, which it keeps.
    fn save_as(&mut self) -> bool {
        let Some(open) = self.docs.active().filter(|o| o.pair.is_none()) else {
            return false;
        };
        match save_dialog(suggested_save(open).as_deref()).save_file() {
            Some(path) => self.save_to(path),
            None => false,
        }
    }

    /// Writes the tab shown to `path`. False if writing failed.
    fn save_to(&mut self, path: PathBuf) -> bool {
        // Every way to save comes through here.
        if self.in_comparison_tab() || self.refuse_merge_save(Some(&path)) {
            return false;
        }
        let Some(open) = self.docs.active_mut() else {
            return false;
        };
        match open.doc.save(&path) {
            Ok(()) => {
                open.disk = None;
                // The user chose this file by saving it (D54).
                open.opened_by_agent = false;
                if let Some(tool) = &self.merge_tool
                    && open.merge.is_some()
                    && same_file(&path, &tool.output)
                {
                    tool.saved.set();
                }
                self.settings.add_recent(&path);
                self.message = None;
                true
            }
            Err(SaveError::Encoding(e)) => {
                self.unencodable = Some((path, e));
                false
            }
            Err(e) => {
                let path = path.display().to_string();
                let message = self.lang().status_cannot_save(&path, &e.to_string());
                self.message = Some(message);
                false
            }
        }
    }

    /// The notice above the views when the file of the tab shown changed on disk (OPEN-14):
    /// read it again, write the open document over it or under another name, or keep the
    /// open document without saving.
    fn disk_bar(&mut self, ui: &mut Ui) {
        let Some(open) = self.docs.active() else {
            return;
        };
        let Some(change) = open.disk else {
            return;
        };
        let modified = open.doc.is_modified();
        let name = open.doc.path.as_deref().map(file_name).unwrap_or_default();
        let ctx = ui.ctx().clone();
        let lang = self.lang();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("⚠ {name} {}.", disk_text(lang, change)),
            );
            if change == DiskChange::Changed {
                let (label, tip) = if modified {
                    (lang.disk_reload_discard(), lang.disk_reload_discard_tip())
                } else {
                    (lang.disk_reload(), lang.disk_reload_tip())
                };
                if ui.button(label).on_hover_text(tip).clicked() {
                    self.reload(&ctx);
                }
            }
            if ui
                .button(lang.disk_save())
                .on_hover_text(lang.disk_save_tip())
                .clicked()
            {
                self.save();
            }
            if ui.button(lang.disk_save_as()).clicked() {
                self.save_as();
            }
            if ui
                .button(lang.disk_keep())
                .on_hover_text(lang.disk_keep_tip())
                .clicked()
                && let Some(open) = self.docs.active_mut()
            {
                open.doc.keep_over_disk();
                open.disk = None;
            }
        });
    }

    /// The notice above the views for a minified file (TEXT-23): it is shown wrapped, and
    /// Format spreads it over lines.
    fn minified_bar(&mut self, ui: &mut Ui) {
        let Some(open) = self.docs.active() else {
            return;
        };
        let name = open.doc.path.as_deref().map(file_name).unwrap_or_default();
        let broken = open.problems.iter().any(|p| p.severity == Severity::Error);
        let lang = self.lang();
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("ℹ {}", lang.minified_notice(&name)));
            if !broken
                && ui
                    .button(lang.minified_format())
                    .on_hover_text(lang.minified_format_tip())
                    .clicked()
            {
                self.format_document();
            }
            if !broken
                && ui
                    .button(lang.minified_show_formatted())
                    .on_hover_text(lang.minified_show_formatted_tip())
                    .clicked()
            {
                self.toggle_formatted();
            }
            if ui.button(lang.minified_dismiss()).clicked()
                && let Some(open) = self.docs.active_mut()
            {
                open.minified_notice = false;
            }
        });
    }

    /// The notice above the views while the formatted view is on (TEXT-24): the file's text
    /// is not changed; after a key that would type, that the view cannot be edited (TEXT-38).
    fn formatted_bar(&mut self, ui: &mut Ui) {
        let Some(open) = self.docs.active() else {
            return;
        };
        let refused = open.formatted_view.as_ref().is_some_and(|v| v.refused);
        let lang = self.lang();
        ui.horizontal_wrapped(|ui| {
            let text = if refused {
                lang.formatted_refused()
            } else {
                lang.formatted_notice()
            };
            ui.label(format!("ℹ {text}"));
            if ui.button(lang.formatted_show_text()).clicked() {
                self.toggle_formatted();
            }
            if refused
                && ui
                    .button(lang.minified_format())
                    .on_hover_text(lang.formatted_format_tip())
                    .clicked()
            {
                self.toggle_formatted();
                self.format_document();
            }
        });
    }

    /// Cut, Copy, Paste (`command`) or, without one, Select All, in the text view: it gets
    /// the keyboard back, and egui hands it the same events the keys make, on the next frame.
    fn clipboard(&mut self, ctx: &egui::Context, command: Option<egui::ViewportCommand>) {
        let Some(open) = self.docs.active_mut() else {
            return;
        };
        open.text.focus = true;
        match command {
            Some(command) => ctx.send_viewport_cmd(command),
            None => {
                open.text.sel = Some(xml_atlas_engine::text::select_all(&open.doc));
                open.text.goal = None;
                open.doc.history.seal();
            }
        }
    }

    /// File > Settings… (WIN-11). The window changes the settings; what a change means beyond
    /// the setting is applied here.
    /// The rules editor (REF-15), before the keys that act on the document.
    fn rules_editor(&mut self, ctx: &egui::Context) {
        let asked = self.docs.active_mut().and_then(|o| o.edit_rules.take());
        if let Some(path) = asked {
            self.rules_files.edit(&path);
        }
        self.rules_files
            .show_editor(ctx, self.lang(), self.docs.active());
        if self.rules_files.take_quit() {
            self.request(ctx, Action::Quit);
        } else if self.rules_files.take_quit_cancelled() {
            self.cancel_quit();
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        if !self.settings_window.open {
            return;
        }
        let before = self.settings.clone();
        let rules = crate::settings_window::RulesList {
            files: &mut self.rules_files,
            schemas: Some(&mut self.schema_files),
            document: self.docs.active().and_then(|o| o.doc.path.as_deref()),
        };
        let request =
            self.settings_window
                .show(ctx, &mut self.settings, rules, self.updates.running(), lang);
        if self.settings.tree_attributes != before.tree_attributes {
            // A view setting: for every tab, as View > Attributes in the tree does.
            for open in self.docs.iter_mut() {
                open.tree.set_attributes(self.settings.tree_attributes);
            }
        }
        let language_changed =
            before.language.language(self.system_language.as_deref()) != self.lang();
        if self.settings.text_font != before.text_font || language_changed {
            // Reset to defaults changes the font here, the font dialog applies its own; a
            // language with other characters needs its font behind the others (LANG-19).
            let mut font = self.settings.text_font.clone();
            match crate::fonts::apply(ctx, &mut font, self.lang(), self.ui_font()) {
                Ok(()) => self.settings.text_font = font,
                Err(e) => {
                    let lang = self.lang();
                    self.message = Some(lang.status_cannot_font(&e.text(lang)));
                    self.settings.text_font = before.text_font;
                }
            }
        }
        match request {
            Some(crate::settings_window::Request::ChooseFont) => {
                self.font_dialog = Some(crate::fonts::FontDialog::new(&self.settings.text_font));
            }
            Some(crate::settings_window::Request::CheckForUpdates) => {
                self.check_for_updates_now(ctx);
            }
            None => {}
        }
    }

    /// The update check (PKG-7, D30): takes its answer when it has come, and starts the daily
    /// check when it is due. Called every frame; it costs a look at the clock.
    fn check_for_updates(&mut self, ctx: &egui::Context) {
        if let Some(page) = self.installer.poll() {
            ctx.open_url(egui::OpenUrl::new_tab(page));
        }
        if let Some((asked, answer)) = self.updates.poll() {
            let current =
                update::Version::parse(update::CURRENT).unwrap_or(update::Version(0, 0, 0));
            let notice = update::notice(
                asked,
                answer,
                current,
                self.settings.update_shown,
                update::Install::detect(),
            );
            if let Some(Notice::Newer(r, _)) = &notice {
                // Told once: the next start does not tell again.
                self.settings.update_shown = Some(r.version);
            }
            if notice.is_some() {
                self.installer.offer(match &notice {
                    Some(Notice::Newer(r, update::Install::Download)) => Some(r),
                    _ => None,
                });
                self.update_notice = notice;
            }
        }
        let now = update::now();
        // A merge tool's window is soon closed, and another program waits for that: it
        // does not look by itself (DIFF-39).
        if self.merge_tool.is_none()
            && !self.updates.running()
            && update::due(self.settings.update_check, self.settings.update_last, now)
        {
            // Noted when asking, so a check that fails waits a day too.
            self.settings.update_last = Some(now);
            self.updates.start(ctx.clone(), false);
        }
    }

    /// Help > Check for updates now, *Check now* in Settings and About's button: asks at once, also when the
    /// daily check is off, and says what it found.
    fn check_for_updates_now(&mut self, ctx: &egui::Context) {
        self.settings.update_last = Some(update::now());
        self.update_notice = None;
        self.updates.start(ctx.clone(), true);
    }

    /// View > Font… (TEXT-25): the text view takes the font chosen with OK.
    fn font_dialog(&mut self, ctx: &egui::Context) {
        let lang = self.lang();
        let Some(dialog) = &mut self.font_dialog else {
            return;
        };
        match dialog.show(ctx, lang) {
            None => {}
            Some(crate::fonts::Answer::Cancel) => self.font_dialog = None,
            Some(crate::fonts::Answer::Use(mut font)) => {
                self.font_dialog = None;
                match crate::fonts::apply(ctx, &mut font, lang, self.ui_font()) {
                    Ok(()) => self.settings.text_font = font,
                    Err(e) => {
                        self.message = Some(lang.status_cannot_font(&e.text(lang)));
                    }
                }
            }
        }
    }

    /// File > New (OPEN-22): an untitled document in a new tab.
    fn new_document(&mut self) {
        self.add_document(Document::untitled());
        self.message = None;
    }

    /// The toolbar under the menu (WIN-5): the commands used most, as in XML Marker's (XM-58).
    fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let lang = self.lang();
        let active = self.docs.active().filter(|o| o.pair.is_none());
        let open = active.is_some();
        let modified = active.is_some_and(|o| o.doc.is_modified());
        let why_not_compare = self.why_not_compare_tabs();
        let selected = active
            .and_then(|o| o.text.sel)
            .is_some_and(|s| !s.is_empty());
        let history = active.map(|o| &o.doc.history);
        let undo = history.is_some_and(|h| h.undo_label().is_some());
        let redo = history.is_some_and(|h| h.redo_label().is_some());
        ui.horizontal(|ui| {
            if tool_icons::button(
                ui,
                true,
                Tool::New,
                &keys::tip(&ctx, lang, lang.tool_new(), &keys::NEW),
            ) {
                self.new_document();
            }
            if tool_icons::button(
                ui,
                true,
                Tool::Open,
                &keys::tip(&ctx, lang, lang.tool_open(), &keys::OPEN),
            ) {
                self.pick_file(&ctx);
            }
            if tool_icons::button(
                ui,
                modified,
                Tool::Save,
                &keys::tip(&ctx, lang, lang.tool_save(), &keys::SAVE),
            ) {
                self.save();
            }
            ui.separator();
            if tool_icons::button(
                ui,
                selected,
                Tool::Cut,
                &keys::tip(&ctx, lang, lang.tool_cut(), &keys::CUT),
            ) {
                self.clipboard(&ctx, Some(egui::ViewportCommand::RequestCut));
            }
            if tool_icons::button(
                ui,
                selected,
                Tool::Copy,
                &keys::tip(&ctx, lang, lang.tool_copy(), &keys::COPY),
            ) {
                self.clipboard(&ctx, Some(egui::ViewportCommand::RequestCopy));
            }
            if tool_icons::button(
                ui,
                open,
                Tool::Paste,
                &keys::tip(&ctx, lang, lang.tool_paste(), &keys::PASTE),
            ) {
                self.clipboard(&ctx, Some(egui::ViewportCommand::RequestPaste));
            }
            ui.separator();
            if tool_icons::button(
                ui,
                undo,
                Tool::Undo,
                &keys::tip(&ctx, lang, lang.tool_undo(), &keys::UNDO),
            ) {
                self.undo();
            }
            if tool_icons::button(
                ui,
                redo,
                Tool::Redo,
                &keys::tip(&ctx, lang, lang.tool_redo(), &keys::REDO),
            ) {
                self.redo();
            }
            if tool_icons::button(
                ui,
                open,
                Tool::Find,
                &keys::tip(&ctx, lang, lang.tool_find(), &crate::find_bar::OPEN),
            ) {
                self.find.open(self.docs.active_mut());
            }
            if tool_icons::button(
                ui,
                open,
                Tool::XPath,
                &keys::tip(&ctx, lang, lang.tool_xpath(), &crate::xpath_bar::OPEN),
            ) {
                self.xpath.open();
            }
            ui.separator();
            if tool_icons::button(
                ui,
                open,
                Tool::DrillUp,
                &keys::tip(&ctx, lang, lang.tool_drill_up(), &keys::DRILL_UP),
            ) && let Some(open) = self.docs.active_mut()
            {
                crate::nav::drill_up(open);
            }
            if tool_icons::button(
                ui,
                open,
                Tool::DrillDown,
                &keys::tip(&ctx, lang, lang.tool_drill_down(), &keys::DRILL_DOWN),
            ) && let Some(open) = self.docs.active_mut()
            {
                crate::nav::drill_down(open);
            }
            if tool_icons::button(
                ui,
                open,
                Tool::Format,
                &keys::tip(&ctx, lang, lang.tool_format(), &keys::FORMAT),
            ) {
                self.format_document();
            }
            ui.separator();
            if tool_icons::button(
                ui,
                open,
                Tool::Diagram,
                &keys::tip(&ctx, lang, lang.tool_diagram(), &crate::diagram::TOGGLE),
            ) {
                self.settings.show_diagram(!self.settings.diagram);
            }
            // DIFF-43: the active tab with the one chosen beside it.
            let tip = keys::tip(&ctx, lang, lang.tool_compare_tabs(), &keys::COMPARE_TABS);
            if tool_icons::button_why(ui, why_not_compare, Tool::CompareTabs, &tip) {
                self.compare_chosen_tabs(&ctx);
            }
            let expand = self.settings.expand_on_text_click;
            let tip = if expand {
                lang.tool_expand_on()
            } else {
                lang.tool_expand_off()
            };
            if tool_icons::toggle(ui, true, Tool::FollowText, expand, tip) {
                self.settings.expand_on_text_click = !expand;
            }
        });
    }

    /// The status bar: the file and the last command on the left, the update notice (PKG-7)
    /// on the right.
    fn status_bar(&mut self, ui: &mut Ui) {
        if self.update_notice.is_none() && !self.installer.is_active() {
            self.status_text(ui);
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            self.update_notice(ui);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                // It has what the notice leaves, and is cut off there.
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                self.status_text(ui);
            });
        });
    }

    /// The update notice, right to left: its close button, the installer's, then its text.
    fn update_notice(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        let close = ui
            .small_button("×")
            .on_hover_text(lang.update_close())
            .clicked();
        let request = self.installer.show(ui, self.update_notice.as_ref(), lang);
        if close {
            self.update_notice = None;
            self.installer.dismiss();
        } else if let Some(request) = request {
            self.install_request(ui.ctx(), request);
        }
    }

    /// A click on the installer's part of the notice (PKG-8).
    fn install_request(&mut self, ctx: &egui::Context, request: installer::Request) {
        match request {
            installer::Request::Start => self.installer.start(ctx),
            installer::Request::Cancel => self.installer.cancel(),
            installer::Request::CloseAndInstall => {
                self.installer.close_and_install();
                self.request(ctx, Action::Quit);
            }
        }
    }

    fn status_text(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        let mut choose_schema = false;
        ui.horizontal(|ui| {
            if let Some(l) = self.loading.first() {
                ui.spinner();
                let path = l.path.display().to_string();
                ui.label(if l.reload.is_some() {
                    lang.status_reloading(&path)
                } else {
                    lang.status_opening(&path)
                });
                return;
            }
            if let Some(m) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, m);
                return;
            }
            let Some(open) = self.docs.active_mut() else {
                let key = keys::text(ui.ctx(), lang, &keys::OPEN);
                ui.label(lang.status_empty(&key));
                return;
            };
            // A comparison of two tabs has no file of its own to describe (DIFF-44).
            let pair = open.pair.is_some();
            if pair {
                ui.label(tab_name(open, lang).unwrap_or_default());
            }
            let s = open.doc.stats();
            let name = open.doc.path.as_deref().map(file_name).unwrap_or_default();
            // The file's encoding, when it is not UTF-8 (OPEN-8).
            let encoding = open
                .doc
                .encoding()
                .map(|e| format!("  ·  {}", e.label))
                .unwrap_or_default();
            let name = if open.doc.is_modified() {
                lang.status_modified(&name)
            } else {
                name
            };
            let size = lang.decimal(s.bytes as f64 / 1048576.0, 1);
            let time = lang.decimal(s.timings.total().as_secs_f64() * 1000.0, 0);
            if !pair {
                let (kind, count) = match open.doc.kind {
                    DocKind::Xml => (String::new(), lang.status_elements(s.elements)),
                    DocKind::Json | DocKind::Toml => (
                        format!("  ·  {}", open.doc.kind),
                        lang.status_values(s.elements),
                    ),
                };
                ui.label(format!(
                    "{name}{encoding}{kind}  ·  {size} MiB  ·  {}  ·  {count}  ·  {}",
                    lang.status_lines(s.lines),
                    lang.status_opened_in(&time),
                ));
            }
            if self.agent.as_ref().is_some_and(|a| a.connected() > 0) {
                let connected = format!("  ·  {}", lang.status_agent_connected());
                ui.label(RichText::new(connected).strong());
            }
            if let Some(n) = &self.notice {
                let text = RichText::new(format!("  ·  {}", n.text));
                ui.label(if n.refused {
                    text.color(ui.visuals().warn_fg_color)
                } else {
                    text.weak()
                });
            }
            if pair {
                return;
            }
            if let Some(i) = open
                .problems
                .iter()
                .position(|p| p.severity == Severity::Error)
            {
                let p = &open.problems[i];
                let message = crate::engine_words::problem(lang, &p.message);
                let text = format!("  {} {message}", problems_panel::symbol(p.severity));
                let text =
                    RichText::new(text).color(problems_panel::color(ui.visuals(), p.severity));
                if ui
                    .link(text)
                    .on_hover_text(lang.status_go_to_error())
                    .clicked()
                {
                    problems_panel::go_to(open, i);
                    // A closed list opens again (WIN-19).
                    self.settings.problems = true;
                }
            }
            if open.doc.kind == DocKind::Xml && validation_status(ui, open, lang) {
                choose_schema = true;
            }
        });
        if choose_schema {
            self.settings_window
                .show_section(crate::settings_window::Section::Schemas);
        }
    }
}

/// What the status bar says of the tab's validation (XSD-6); `true` when it was clicked to
/// choose a schema.
fn validation_status(ui: &mut Ui, open: &mut Open, lang: Lang) -> bool {
    use crate::validation::Status;
    let text = match &open.validation.status {
        Status::Off => return false,
        Status::NoSchema => lang.status_schema_none().to_owned(),
        Status::Validating => lang.status_schema_validating().to_owned(),
        Status::Valid(names) => lang.status_schema_valid(names),
        Status::Errors(n) => lang.status_schema_errors(*n as u64),
        Status::NotWellFormed => lang.status_schema_not_well_formed().to_owned(),
    };
    ui.label(RichText::new("  ·  ").weak());
    match &open.validation.status {
        Status::NoSchema => ui
            .link(RichText::new(text).weak())
            .on_hover_text(lang.status_schema_choose())
            .clicked(),
        Status::Errors(_) => {
            let first = open.problems.iter().position(|p| {
                matches!(
                    p.message,
                    Message::Schema(_) | Message::SchemaUnusable { .. }
                )
            });
            let color = ui.visuals().error_fg_color;
            if ui
                .link(RichText::new(text).color(color))
                .on_hover_text(lang.status_schema_first())
                .clicked()
                && let Some(i) = first
            {
                problems_panel::go_to(open, i);
            }
            false
        }
        Status::Validating => {
            ui.spinner();
            ui.label(RichText::new(text).weak());
            false
        }
        _ => {
            ui.label(RichText::new(text).weak());
            false
        }
    }
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.window
            .finish(&mut self.settings.window, std::time::Instant::now());
        self.save_settings();
        // On macOS, quitting from the system's menu ends the process from inside the
        // window's loop, with 0: `main` is not come back to (DIFF-39).
        if cfg!(target_os = "macos") && self.merge_tool.as_ref().is_some_and(|t| !t.saved.get()) {
            std::process::exit(1);
        }
        // Last: it replaces this program (PKG-8).
        self.installer.on_exit(self.quitting);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let lang = self.lang();
        let ctx = ui.ctx().clone();
        self.poll_loading();
        for open in self.docs.iter_mut() {
            open.lang = lang;
        }
        self.check_disk();
        self.apply_theme(&ctx);
        self.check_for_updates(&ctx);
        self.follow_window(&ctx);
        self.save_settings();

        // Every file dropped opens, each in its own tab.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for path in dropped {
            self.open_file(&ctx, path);
        }
        self.open_requested(&ctx);
        self.serve_agents(&ctx);
        if keys::consume(&ctx, &keys::OPEN) {
            self.pick_file(&ctx);
        }
        if keys::consume(&ctx, &keys::NEW) {
            self.new_document();
        }
        if ctx.input_mut(|i| {
            let pressed = i.consume_shortcut(&keys::WORD_WRAP);
            if pressed {
                // On Linux the key also comes as the letter, which would be typed.
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(t) if t.eq_ignore_ascii_case("z")));
            }
            pressed
        }) {
            // View > Word wrap (TEXT-13).
            self.toggle_wrap();
        }
        // The window's close button: hold the close until the user has answered.
        if ctx.input(|i| i.viewport().close_requested())
            && !self.quitting
            && (self.rules_files.has_unsaved() || self.docs.iter().any(|o| o.doc.is_modified()))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm.is_none() {
                self.request(&ctx, Action::Quit);
            }
        }
        if self.confirm.is_none() {
            self.tab_shortcuts(&ctx);
        }
        self.confirm_dialog(ui);
        self.encoding_dialog(ui);
        self.format_dialog(&ctx);
        if keys::consume(&ctx, &keys::HELP) {
            self.help.guide = true;
        }
        crate::help::show(&ctx, &mut self.help, lang);
        let checking = self.updates.running();
        if let Some(crate::about::Request::CheckForUpdates) =
            self.help.about.show(&ctx, lang, checking)
        {
            self.check_for_updates_now(&ctx);
        }
        self.font_dialog(&ctx);
        self.revision_window(&ctx);
        self.merge_window(&ctx);
        self.poll_merge();
        if keys::consume(&ctx, &keys::SETTINGS) {
            self.settings_window.open();
        }
        self.settings_window(&ctx);
        self.rules_editor(&ctx);
        // Ctrl+Shift+S first: Ctrl+S would match it too.
        if keys::consume(&ctx, &keys::SAVE_AS) {
            self.save_as();
        } else if keys::consume(&ctx, &keys::SAVE) {
            self.save();
        }
        // A focused text field (Find) has its own undo.
        if !ctx.text_edit_focused() && self.confirm.is_none() {
            // Redo first: Ctrl+Z would match Ctrl+Shift+Z too.
            if keys::consume(&ctx, &keys::REDO_ALSO) || keys::consume(&ctx, &keys::REDO) {
                self.redo();
            } else if keys::consume(&ctx, &keys::UNDO) {
                self.undo();
            } else if !self.docs.is_empty() && keys::consume(&ctx, &keys::FORMAT) {
                self.format_document();
            }
        }
        if self.confirm.is_none() && keys::consume(&ctx, &keys::QUIT) {
            self.request(&ctx, Action::Quit);
        }

        // Typing broke the text of a document: read it again after a pause (D19).
        for open in self.docs.iter_mut() {
            open.reparse_when_due(&ctx);
        }
        if let Some(open) = self.docs.active_mut() {
            open.scan_grid(&ctx);
        }
        self.view_shortcuts(&ctx);

        // On macOS the menus are the system's, at the top of the screen (WIN-18).
        if cfg!(target_os = "macos") {
            self.sync_native_menu(&ctx);
        } else {
            egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        }
        if self.settings.toolbar {
            egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        }
        if !self.docs.is_empty() {
            egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
        }
        if self.docs.active().is_some_and(|o| o.disk.is_some()) {
            egui::Panel::top("disk").show(ui, |ui| self.disk_bar(ui));
        }
        if self
            .docs
            .active()
            .is_some_and(|o| o.formatted_view.is_some())
        {
            egui::Panel::top("formatted").show(ui, |ui| self.formatted_bar(ui));
        } else if self.docs.active().is_some_and(|o| o.minified_notice) {
            egui::Panel::top("minified").show(ui, |ui| self.minified_bar(ui));
        }
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        self.update_title(&ctx);
        // After the menu and Settings, where it is switched, and before the views.
        let needed = self.settings.references
            || self.settings_window.shows_references()
            || self.rules_files.is_editing();
        self.rules_files.update(&ctx, needed);
        if ctx.input(|i| i.viewport().close_requested()) {
            self.rules_files.flush();
        }
        let library = self.rules_in_use();
        // References and schemas are for XML (DATA-12).
        for open in self.docs.iter_mut() {
            let xml = open.doc.kind == DocKind::Xml;
            open.set_references(library.as_ref().filter(|_| xml));
        }
        let schemas = self.settings.schemas.then_some(&self.schema_files.list);
        let active = self.docs.active().map(|o| o.id);
        for open in self.docs.iter_mut() {
            let shown = Some(open.id) == active;
            if open.doc.kind == DocKind::Xml
                && open.validation.update(&ctx, &open.doc, schemas, shown)
            {
                open.update_problems();
            }
        }

        self.views(ui);
    }
}

impl App {
    /// The views of the active tab, or the compare or merge view, below the bars.
    fn views(&mut self, ui: &mut Ui) {
        let lang = self.lang();
        let ctx = ui.ctx().clone();
        if self.compare_views(ui) || self.merge_views(ui) {
            return;
        }
        let Some(open) = self.docs.active_mut() else {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    let key = keys::text(ui.ctx(), self.lang(), &keys::OPEN);
                    ui.heading(self.lang().welcome_drop(&key));
                });
            });
            return;
        };

        // The font chosen in View > Font… for tree, grid and cell pane too (TEXT-25).
        let view_font = self.settings.text_font.view_font_id();
        let theme = crate::theme::current(ui);
        // Reset layout, here or in Settings: what egui holds for this session goes too.
        crate::sizes::follow_reset(&ctx, &mut self.shown_panes, self.settings.panes);
        let frame = theme.view_frame(ui.style(), false);
        let (show_tree, show_text) = (self.settings.tree, self.settings.text);
        let last = Some(lang.why_last_view());
        let mut close: Option<Toggle> = None;
        let panes = &mut self.settings.panes;
        if show_tree {
            panes.show(ui, Split::Tree, Some(frame), |ui, _| {
                let id = open.id;
                crate::fonts::use_in_views(ui, view_font.as_ref());
                ui.push_id(id, |ui| tree::show(ui, open, view_font.as_ref(), lang));
                let refused = if show_text { None } else { last };
                if close_button::show(ui, lang, lang.view_name_tree(), refused) {
                    close = Some(Toggle::Tree);
                }
            });
        }
        open.text_closable = show_tree;
        if std::mem::take(&mut open.find_requested) {
            self.find.open_within(open);
        }
        let layout = self.settings.layout;
        let format = self.settings.format;
        let cell_pane = self.settings.cell_pane;
        // A JSON document has the tree and the text; the rest is for XML (DATA-12, DATA-9).
        let json = open.doc.kind.is_data();
        let reference_preview = self.settings.shows_preview() && !json;
        let preview_tree = self.settings.shows_preview_tree() && !json;
        let show_diagram = self.settings.diagram && !json;
        let show_grid = self.settings.grid;
        let show_problems = self.settings.problems;
        let wrap = open.wraps(self.settings.word_wrap);
        let expand_on_click = self.settings.expand_on_text_click;
        let text_font = self.settings.text_font.font_id();
        let mut clipboard = None;
        let mut clear_xpath = false;
        // With the text closed the grid or the diagram takes its place (WIN-19).
        let in_text_place = !show_text;
        egui::CentralPanel::default().show(ui, |ui| {
            let panes = &mut self.settings.panes;
            if show_diagram && !in_text_place {
                // In the grid's place (D36), with a height of its own per layout.
                let split = match layout {
                    Layout::GridAbove => Split::DiagramAbove,
                    Layout::TextAbove => Split::DiagramBelow,
                };
                let frame = theme.view_frame(ui.style(), false);
                panes.show(ui, split, Some(frame), |ui, _| {
                    diagram_view(ui, open, view_font.as_ref(), lang, &mut close);
                });
            }
            if show_grid && !in_text_place {
                // Each layout has its own panel, so each remembers its own height.
                let split = match layout {
                    Layout::GridAbove => Split::GridAbove,
                    Layout::TextAbove => Split::GridBelow,
                };
                let frame = theme.view_frame(ui.style(), false);
                panes.show(ui, split, Some(frame), |ui, panes| {
                    let at = GridAt {
                        cell_pane,
                        font: view_font.as_ref(),
                        lang,
                    };
                    grid_views(ui, open, panes, &theme, at, &mut close);
                });
            }
            if show_problems && !open.problems.is_empty() {
                panes.show(ui, Split::Problems, None, |ui, _| {
                    ui.push_id(open.id, |ui| problems_panel::show(ui, open));
                    if close_button::show(ui, lang, lang.view_name_problems(), None) {
                        close = Some(Toggle::Problems);
                    }
                });
            }
            if self.xpath.visible && !json && crate::xpath_bar::has_results(open) {
                // The views' background, as tree and text have: a list to click in.
                let frame = theme.view_frame(ui.style(), false);
                panes.show(ui, Split::XPathResults, Some(frame), |ui, _| {
                    ui.push_id(open.id, |ui| crate::xpath_bar::show_results(ui, open));
                    if close_button::show(ui, lang, lang.view_name_xpath_results(), None) {
                        clear_xpath = true;
                    }
                });
            }
            if self.find.visible {
                egui::Panel::top("find").show(ui, |ui| self.find.show(ui, open, lang));
            }
            if self.xpath.visible && !json {
                egui::Panel::top("xpath").show(ui, |ui| self.xpath.show(ui, open, lang));
            }
            if self.goto.visible {
                egui::Panel::top("goto").show(ui, |ui| self.goto.show(ui, open, lang));
            }
            if preview_tree {
                // Added first, so it is the rightmost: main tree | text | preview | its tree.
                let frame = theme.view_frame(ui.style(), false);
                panes.show(ui, Split::PreviewTree, Some(frame), |ui, _| {
                    crate::fonts::use_in_views(ui, view_font.as_ref());
                    ui.push_id(open.id, |ui| {
                        crate::ref_preview::show_tree(ui, open, view_font.as_ref())
                    });
                    if close_button::show(ui, lang, lang.view_name_preview_tree(), None) {
                        close = Some(Toggle::PreviewTree);
                    }
                });
            }
            if reference_preview {
                let frame = theme.view_frame(ui.style(), false);
                panes.show(ui, Split::Preview, Some(frame), |ui, _| {
                    ui.push_id(open.id, |ui| crate::ref_preview::show(ui, open, &text_font));
                    if close_button::show(ui, lang, lang.view_name_preview(), None) {
                        close = Some(Toggle::ReferencePreview);
                    }
                });
            }
            let frame = if show_text {
                theme.view_frame(ui.style(), true)
            } else {
                egui::Frame::NONE
            };
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                if show_text {
                    ui.push_id(open.id, |ui| {
                        open.text_click_expands = expand_on_click;
                        let menu = |ui: &mut Ui, open: &Open| menus::text_menu(ui, lang, open);
                        clipboard =
                            crate::split_view::show(ui, open, &format, wrap, &text_font, menu);
                    });
                    if std::mem::take(&mut open.close_text_asked) {
                        close = Some(Toggle::Text);
                    }
                } else if show_diagram {
                    diagram_view(ui, open, view_font.as_ref(), lang, &mut close);
                } else if show_grid {
                    let at = GridAt {
                        cell_pane,
                        font: view_font.as_ref(),
                        lang,
                    };
                    grid_views(ui, open, &mut self.settings.panes, &theme, at, &mut close);
                }
            });
        });
        if clear_xpath {
            open.xpath = None;
        }
        if let Some(note) = open.note.take() {
            self.notice = Some(note);
        }
        if let Some(command) = clipboard {
            self.clipboard(&ctx, command);
        }
        if let Some(toggle) = close {
            self.switch(toggle, false);
        }
    }
}

/// What the grid's views need besides the document.
#[derive(Clone, Copy)]
struct GridAt<'a> {
    cell_pane: bool,
    font: Option<&'a egui::FontId>,
    lang: Lang,
}

/// The grid and its cell pane, each with its ✕ (WIN-19).
fn grid_views(
    ui: &mut Ui,
    open: &mut Open,
    panes: &mut crate::sizes::Panes,
    theme: &crate::theme::Theme,
    at: GridAt,
    close: &mut Option<Toggle>,
) {
    let GridAt {
        cell_pane,
        font,
        lang,
    } = at;
    crate::fonts::use_in_views(ui, font);
    ui.push_id(open.id, |ui| {
        if cell_pane {
            let frame = theme.view_frame(ui.style(), false);
            panes.show(ui, Split::CellPane, Some(frame), |ui, _| {
                ui.push_id("cell-pane", |ui| crate::cell_pane::show(ui, open));
                if close_button::show(ui, lang, lang.view_name_cell_pane(), None) {
                    *close = Some(Toggle::CellPane);
                }
            });
        }
        egui::CentralPanel::default()
            .frame(theme.view_frame(ui.style(), true))
            .show(ui, |ui| {
                crate::grid::show(ui, open, lang);
                if close_button::show(ui, lang, lang.view_name_grid(), None) {
                    *close = Some(Toggle::Grid);
                }
            });
    });
}

/// The structure diagram with its ✕ (WIN-19).
fn diagram_view(
    ui: &mut Ui,
    open: &mut Open,
    font: Option<&egui::FontId>,
    lang: Lang,
    close: &mut Option<Toggle>,
) {
    crate::fonts::use_in_views(ui, font);
    ui.push_id(open.id, |ui| crate::diagram::show(ui, open, lang));
    if close_button::show(ui, lang, lang.view_name_diagram(), None) {
        *close = Some(Toggle::Diagram);
    }
}

impl Open {
    /// A tab for `doc`, with nothing selected yet.
    pub fn new(doc: Document, id: egui::Id) -> Self {
        let started = std::time::Instant::now();
        let minified = doc.is_minified();
        log::debug!("minified check: {minified} in {:?}", started.elapsed());
        let mut open = Open {
            lang: Lang::En,
            tree: tree::TreeState::new(&doc),
            number: 0,
            opened_by_agent: false,
            doc,
            id,
            discard: false,
            disk: None,
            selected: None,
            focus: None,
            mark: None,
            read_only: false,
            merge: None,
            pair: None,
            diff_marks: Vec::new(),
            find_within: None,
            find_requested: false,
            text_closable: true,
            close_text_asked: false,
            xpath: None,
            diagram: Default::default(),
            grid: None,
            json_grid: None,
            grid_cells: Default::default(),
            problems: Vec::new(),
            resolve_references: false,
            references_from: None,
            references: None,
            rules_text: None,
            rules_status: Default::default(),
            edit_rules: None,
            reference_problems: Vec::new(),
            validation: Default::default(),
            references_due: None,
            reference_preview: None,
            reference_choices: Vec::new(),
            expand_repeats: None,
            reference_sections: None,
            keys: Pane::Tree,
            grid_scroll_to: None,
            grid_reveal_cell: false,
            grid_cell: None,
            grid_edit: None,
            data_edit: None,
            note: None,
            cell_pane: None,
            text_click_expands: true,
            text_long: Default::default(),
            text: crate::split_view::TextPane::new(id),
            views: Default::default(),
            reparse: None,
            wrap: minified.then_some(true),
            minified_notice: minified,
            formatted_view: None,
            formatted_left: None,
        };
        open.update_problems();
        open
    }

    /// Whether references are resolved in this tab (REF-12).
    pub fn resolves_references(&self) -> bool {
        self.resolve_references
    }

    /// Takes the rules for this tab from `library`; `None` while references are off
    /// (REF-12). Cheap when neither it nor the path changed. Off, what came from the rules
    /// goes: the problems, the preview and the sections chosen in it.
    pub fn set_references(&mut self, library: Option<&Arc<Library>>) {
        let same = match (library, &self.references_from) {
            (None, None) => true,
            (Some(new), Some((from, path))) => Arc::ptr_eq(new, from) && *path == self.doc.path,
            _ => false,
        };
        if same {
            return;
        }
        self.references_from = library.map(|l| (Arc::clone(l), self.doc.path.clone()));
        let entry = library.and_then(|l| l.for_document(self.doc.path.as_deref()));
        // Before the rules are compared: a misspelt key changes the text and not the rules.
        let text = entry.and_then(|entry| entry.text.clone());
        // Kept when it is the same: the header compares the pointer each frame.
        if text != self.rules_text {
            self.rules_text = text;
        }
        if self.rules_text.is_none() {
            self.rules_status = Default::default();
        }
        let rules = entry.map(|entry| match &entry.rules {
            Ok(rules) => Ok((entry.path.clone(), Arc::clone(rules))),
            Err(e) => Err((entry.path.clone(), e.clone())),
        });
        let on = library.is_some();
        if on == self.resolve_references && rules == self.references {
            return;
        }
        let file = |rules: &Option<TabRules>| match rules {
            Some(Ok((file, _)) | Err((file, _))) => Some(file.clone()),
            None => None,
        };
        // Sections chosen under one file's rules mean nothing under another's.
        if !on || file(&rules) != file(&self.references) {
            self.reference_choices.clear();
            self.expand_repeats = None;
        }
        self.resolve_references = on;
        self.references = rules;
        self.reference_preview = None;
        self.reference_sections = None;
        self.check_references();
    }

    /// The rules, when there are any and they could be read.
    pub fn rules(&self) -> Option<&Arc<Rules>> {
        match &self.references {
            Some(Ok((_, rules))) => Some(rules),
            _ => None,
        }
    }

    /// Checks the references again (REF-4) and rebuilds the problems list. Waits while the
    /// index lags behind typing (D19).
    pub(crate) fn check_references(&mut self) {
        if self.doc.stale().is_some() {
            self.references_due = Some(Instant::now() + xml_atlas_engine::REPARSE_PAUSE);
            return;
        }
        self.references_due = None;
        self.reference_problems = match self.rules() {
            Some(rules) => {
                let t = Instant::now();
                let p = references::problems(&self.doc, rules);
                log::debug!("references checked in {:?}", t.elapsed());
                p
            }
            None => Vec::new(),
        };
        self.update_problems();
    }

    /// The problems list: the document's own, and the references that find nothing.
    fn update_problems(&mut self) {
        let mut all = self.doc.problems();
        all.extend(self.reference_problems.iter().cloned());
        all.extend(self.validation.problems.iter().cloned());
        all.sort_by_key(|p| p.offset);
        self.problems = all;
    }

    /// Whether this tab wraps lines: its own choice when it has one, else the `setting`.
    pub fn wraps(&self, setting: bool) -> bool {
        self.wrap.unwrap_or(setting)
    }

    /// After Format (TEXT-23): a file that is no longer minified loses its notice and wraps
    /// as the setting says.
    pub fn formatted(&mut self) {
        if (self.wrap.is_some() || self.minified_notice) && !self.doc.is_minified() {
            self.wrap = None;
            self.minified_notice = false;
        }
    }

    /// Runs `change` on the document and, when it reports a change, rebuilds the views around
    /// the same elements: the selection and the expanded tree rows are found again by their
    /// position among their element siblings (FMT-8).
    pub fn edit(
        &mut self,
        change: impl FnOnce(&mut Document) -> Result<bool, EditError>,
    ) -> Result<bool, EditError> {
        self.edit_with(change, &Shift::None)
    }

    /// Runs a structured edit (EDIT-5 to EDIT-10) as one undo step and notes what it did.
    /// `what` names the command in a refusal; `shift` says how it moves elements, so that
    /// the selection and the expanded rows follow.
    pub fn command(
        &mut self,
        what: What,
        make: impl FnOnce(&Document) -> Result<Option<Edit>, CommandError>,
        shift: Shift,
    ) {
        // Typing may have left the index behind the text: read it first (D19).
        self.settle();
        let lang = self.lang;
        let refused = |why: &str| Note::refused(lang.status_refused(what.cannot(lang), why));
        if let Some(e) = &self.doc.index.error {
            let why = crate::engine_words::parse_error(lang, e);
            self.note = Some(refused(&lang.status_not_well_formed(&why)));
            return;
        }
        let edit = match make(&self.doc) {
            Ok(Some(edit)) => edit,
            Ok(None) => return,
            Err(e) => {
                self.note = Some(refused(&crate::engine_words::command_error(lang, &e)));
                return;
            }
        };
        let label = crate::engine_words::step_name(lang, edit.label());
        self.note = Some(
            match self.edit_with(|doc| doc.apply(edit).map(|()| true), &shift) {
                Ok(_) => Note::info(label),
                Err(EditError::Empty) => {
                    // Two equal siblings swapped: the bytes stay, but the selection moves as
                    // asked, so that pressing the key again goes on moving.
                    if let Shift::Swap(_, to) = &shift
                        && let Some(id) = self.doc.index.element_at_position(to)
                    {
                        self.select(id);
                    }
                    Note::info(lang.status_nothing_to_change(&label))
                }
                Err(e) => refused(&crate::engine_words::edit_error(lang, &e)),
            },
        );
    }

    /// Runs a structured edit of a JSON or TOML document (DATA-14) as one undo step and
    /// notes what it did. `cell` is the grid column it came from: the grid then stays and
    /// marks the value; else what the edit worked on becomes the selection.
    pub fn data_command(
        &mut self,
        what: What,
        make: impl FnOnce(&Document) -> Result<Option<DataEdit>, CommandError>,
        cell: Option<usize>,
    ) {
        self.settle();
        let lang = self.lang;
        let refused = |why: &str| Note::refused(lang.status_refused(what.cannot(lang), why));
        if let Some(e) = &self.doc.index.error {
            let why = crate::engine_words::parse_error(lang, e);
            self.note = Some(refused(&lang.status_not_well_formed(&why)));
            return;
        }
        let change = match make(&self.doc) {
            Ok(Some(change)) => change,
            Ok(None) => return,
            Err(e) => {
                self.note = Some(refused(&crate::engine_words::command_error(lang, &e)));
                return;
            }
        };
        let label = crate::engine_words::step_name(lang, change.edit.label());
        let edit = change.edit.clone();
        let note = match self.edit_json(|doc| doc.apply(edit).map(|()| true), Some(&change)) {
            Ok(_) => Note::info(label),
            // Two equal values swapped: the bytes stay, but the selection moves as asked.
            Err(EditError::Empty) => Note::info(lang.status_nothing_to_change(&label)),
            Err(e) => {
                self.note = Some(refused(&crate::engine_words::edit_error(lang, &e)));
                return;
            }
        };
        self.note = Some(note);
        let at = self.element_at(change.select as u64);
        let Some(id) = at.or_else(|| xml_atlas_engine::tree::root(&self.doc)) else {
            return;
        };
        match cell {
            Some(column) => {
                self.focus(id);
                self.grid_cell = Some(column);
                self.grid_scroll_to = self
                    .json_grid
                    .as_ref()
                    .and_then(|g| g.rows.iter().position(|&r| g.holds(&self.doc, r, id)));
            }
            None => {
                self.select(id);
                self.tree.mark(xml_atlas_engine::tree::Row::Node(id));
            }
        }
    }

    /// [`Open::edit`], with positions moved by `shift`. When nothing is at the selection's
    /// position any more (it was deleted), the selection goes to the element after it, else
    /// the one before, else its parent. A marked grid row and cell stay marked.
    fn edit_with(
        &mut self,
        change: impl FnOnce(&mut Document) -> Result<bool, EditError>,
        shift: &Shift,
    ) -> Result<bool, EditError> {
        if self.doc.kind.is_data() {
            return self.edit_json(change, None);
        }
        let idx = &self.doc.index;
        let selected = self.selected.map(|id| {
            let p = idx.element_position(id);
            match shift {
                Shift::Insert(at) => at.clone(),
                _ => shift.remap(&p).unwrap_or(p),
            }
        });
        let focus = self
            .focus
            .filter(|&f| Some(f) != self.selected)
            .map(|id| idx.element_position(id))
            .filter(|p| !p.is_empty())
            .and_then(|p| shift.remap(&p));
        let find_within = self
            .find_within
            .and_then(|id| shift.remap(&idx.element_position(id)));
        let choices: Vec<_> = self
            .reference_choices
            .iter()
            .filter_map(|c| c.remap(shift))
            .collect();
        let column = self
            .grid
            .as_ref()
            .zip(self.grid_cell)
            .and_then(|(g, c)| g.columns.get(c).cloned());
        // The sort and hidden columns stay when the grid shows the same element again.
        let view = self
            .grid
            .as_ref()
            .map(|g| (g.path.clone(), g.view().clone()));
        // A move replaces both elements in the text, so their marks are found again by
        // position (TREE-15); other changes move the marks with the text.
        let marked: Option<Vec<Vec<u32>>> = matches!(shift, Shift::Swap(..)).then(|| {
            self.doc
                .bookmarks
                .elements(idx)
                .filter_map(|id| shift.remap(&idx.element_position(id)))
                .collect()
        });
        let expanded: Vec<Vec<u32>> = self
            .tree
            .expanded_ids()
            .filter_map(|id| shift.remap(&idx.element_position(id)))
            .collect();
        if !change(&mut self.doc)? {
            return Ok(false);
        }
        self.views.follow(&self.doc);
        if let Some(marked) = marked {
            let idx = &self.doc.index;
            self.doc.bookmarks.set(
                marked
                    .iter()
                    .filter_map(|p| idx.element_at_position(p))
                    .map(|id| idx.node(id).start as usize),
            );
        }
        let attributes = self.tree.options.attributes;
        self.tree = tree::TreeState::new(&self.doc);
        self.tree.set_attributes(attributes);
        let idx = &self.doc.index;
        let found: Vec<NodeId> = expanded
            .iter()
            .filter_map(|p| idx.element_at_position(p))
            .collect();
        for id in found {
            self.tree.expand(id);
        }
        // Gone when the element was deleted.
        self.find_within = find_within.and_then(|p| idx.element_at_position(&p));
        self.reference_choices = choices;
        self.check_references();
        self.focus = None;
        self.mark = None;
        let selected = selected
            .and_then(|p| nearest_element(&self.doc, p))
            .or_else(|| self.doc.index.root_element());
        match selected {
            Some(id) => self.select(id),
            None => {
                self.selected = None;
                self.grid = None;
            }
        }
        if let (Some(grid), Some((path, view))) = (&mut self.grid, view)
            && grid.path == path
        {
            grid.set_view(&self.doc, view);
        }
        let focus = match focus {
            Some(p) => self.doc.index.element_at_position(&p),
            // The grid shows the selection itself as its one row (GRID-5).
            None => self.selected.filter(|_| column.is_some()),
        };
        if let Some(id) = focus {
            self.focus(id);
            if let Some(grid) = &self.grid {
                self.grid_scroll_to = grid.rows.iter().position(|&r| r == id);
                self.grid_cell = column.and_then(|c| grid.columns.iter().position(|g| *g == c));
            }
        }
        Ok(true)
    }

    /// [`Open::edit_with`] for a JSON document, which is read again whole after a change
    /// (DATA-17): the tree's open rows and the selection are found again by where they start
    /// in the text, moved by what the change inserted or removed before them.
    /// After a structured edit, `command` says where each place went.
    fn edit_json(
        &mut self,
        change: impl FnOnce(&mut Document) -> Result<bool, EditError>,
        command: Option<&DataEdit>,
    ) -> Result<bool, EditError> {
        let idx = &self.doc.index;
        let expanded: Vec<u64> = self
            .tree
            .expanded_ids()
            .map(|id| idx.node(id).start)
            .collect();
        let selected = self.selected.map(|id| idx.node(id).start);
        if !change(&mut self.doc)? {
            return Ok(false);
        }
        self.views.follow(&self.doc);
        let moved = |start: u64| match self.doc.last_change() {
            _ if command.is_some() => {
                command.map_or(start, |c| c.position_after(start as usize) as u64)
            }
            Some(c) if start >= (c.at + c.removed) as u64 => {
                start + c.inserted as u64 - c.removed as u64
            }
            _ => start,
        };
        let attributes = self.tree.options.attributes;
        self.tree = tree::TreeState::new(&self.doc);
        self.tree.set_attributes(attributes);
        for start in expanded.into_iter().map(moved) {
            if let Some(id) = self.element_at(start)
                && self.doc.index.node(id).start == start
            {
                self.tree.expand(id);
            }
        }
        let selected = selected
            .and_then(|start| self.element_at(moved(start)))
            .or_else(|| xml_atlas_engine::tree::root(&self.doc));
        self.selected = selected;
        self.focus = selected;
        self.mark = None;
        self.grid = None;
        self.grid_edit = None;
        self.data_edit = None;
        self.grid_cell = None;
        match selected {
            Some(id) => self.select_data_grid(id),
            None => self.json_grid = None,
        }
        if let Some(id) = selected {
            self.tree.mark(xml_atlas_engine::tree::Row::Node(id));
        }
        self.reference_problems.clear();
        self.update_problems();
        Ok(true)
    }

    /// Applies what a key typed, cut or pasted in the text view (D19). The index changes only
    /// around it, and tree, grid and problems list follow the replaced nodes instead of being
    /// built again, so a key costs what the change touches, not the size of the file. The
    /// selection stays; when its element was replaced, it goes to the element that starts
    /// where it started.
    pub fn type_edit(&mut self, edit: Edit) -> Result<(), EditError> {
        if self.doc.kind.is_data() {
            return self
                .edit_json(|doc| doc.apply_typed(edit).map(|()| true), None)
                .map(|_| ());
        }
        let selected_start = self.selected.map(|id| self.doc.index.node(id).start);
        let within_start = self.find_within.map(|id| self.doc.index.node(id).start);
        let choices = crate::ref_preview::chosen(self);
        self.doc.apply_typed(edit)?;
        self.views.follow(&self.doc);
        let Some(ns) = self.doc.node_splice() else {
            // Not expected for a typed change; build the views again.
            self.refresh(|_| true);
            return Ok(());
        };
        self.tree.follow(&self.doc, &ns);
        let choices: Vec<_> = choices
            .iter()
            .filter_map(|c| {
                Some(references::Choice {
                    scope: ns.map(c.scope)?,
                    chosen: ns.map(c.chosen)?,
                })
            })
            .collect();
        crate::ref_preview::store(self, &choices);
        let moved = |start: u64| match self.doc.last_change() {
            Some(c) if start >= (c.at + c.removed) as u64 => {
                start + c.inserted as u64 - c.removed as u64
            }
            _ => start,
        };
        self.find_within = self
            .find_within
            .and_then(|id| ns.map(id))
            .or_else(|| within_start.and_then(|s| self.element_at(moved(s))));
        let selected = self
            .selected
            .and_then(|id| ns.map(id))
            .or_else(|| selected_start.and_then(|s| self.element_at(moved(s))))
            .or_else(|| self.doc.index.root_element());
        self.selected = selected;
        self.focus = selected;
        self.mark = None;
        if let Some(id) = selected
            && self.tree.selected().is_none()
        {
            self.tree.mark(xml_atlas_engine::tree::Row::Node(id));
        }
        let followed = match &mut self.grid {
            Some(grid) => grid.follow(&self.doc, &ns),
            None => true,
        };
        if !followed {
            let view = self.grid.as_ref().map(|g| g.view().clone());
            self.grid = selected.map(|id| {
                let mut grid = Grid::start(&self.doc, id);
                if let Some(view) = view {
                    grid.set_view(&self.doc, view);
                }
                grid
            });
            self.grid_cell = None;
        }
        self.grid_edit = None;
        self.data_edit = None;
        // Checking every reference per key costs too much on a large file: after a pause.
        self.reference_problems.clear();
        self.update_problems();
        if self.rules().is_some() {
            self.references_due = Some(Instant::now() + xml_atlas_engine::REPARSE_PAUSE);
        }
        Ok(())
    }

    /// Reads the document again when typing broke it and the pause is over (TEXT-22, D19):
    /// on this thread up to [`REPARSE_INLINE_BYTES`], else on a worker thread with a copy of
    /// the source. Call once per frame for every open document.
    pub fn reparse_when_due(&mut self, ctx: &egui::Context) {
        if let Some(due) = self.references_due {
            let now = Instant::now();
            if now >= due {
                self.check_references();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        if let Some(rx) = &self.reparse {
            match rx.try_recv() {
                Ok(done) => {
                    self.reparse = None;
                    let t = Instant::now();
                    self.refresh(|doc| doc.finish_reparse(done));
                    log::debug!("worker result taken in: {:?}", t.elapsed());
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.reparse = None,
            }
        }
        let Some(wait) = self.doc.reparse_wait(Instant::now()) else {
            return;
        };
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
        } else if self.doc.src.len() <= REPARSE_INLINE_BYTES {
            let t = Instant::now();
            self.refresh(Document::reparse);
            log::debug!("read again on the UI thread: {:?}", t.elapsed());
        } else if let Some(job) = {
            let t = Instant::now();
            let job = self.doc.reparse_job();
            log::debug!(
                "read again on a worker thread; copying the text: {:?}",
                t.elapsed()
            );
            job
        } {
            let (tx, rx) = channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                // The document may have been closed meanwhile; then nobody listens.
                let _ = tx.send(job.run());
                ctx.request_repaint();
            });
            self.reparse = Some(rx);
        }
    }

    /// Looks at more of the grid's rows for columns (GRID-3), for at most [`GRID_SCAN_TIME`]
    /// a frame, until all have been. Call once per frame for the document shown.
    pub fn scan_grid(&mut self, ctx: &egui::Context) {
        if let Some(grid) = &mut self.json_grid {
            let t = Instant::now();
            while !grid.scan(&self.doc, GRID_SCAN_CHILDREN) {
                if t.elapsed() >= GRID_SCAN_TIME {
                    ctx.request_repaint();
                    return;
                }
            }
            return;
        }
        let Some(grid) = &mut self.grid else { return };
        if grid.scanned() {
            return;
        }
        let t = Instant::now();
        let children = GRID_SCAN_CHILDREN * xml_atlas_engine::grid::scan_threads();
        while !grid.scan(&self.doc, children) {
            if t.elapsed() >= GRID_SCAN_TIME {
                ctx.request_repaint();
                return;
            }
        }
        log::debug!("grid columns: last step {:?}", t.elapsed());
    }

    /// Reads the document again now if typing left the index behind, before a command that
    /// works from the index.
    pub fn settle(&mut self) {
        self.reparse = None;
        self.refresh(Document::reparse);
    }

    /// Rebuilds tree, grid and problems when `change` changed the index but not the text,
    /// keeping what is selected and expanded; nothing scrolls.
    pub(crate) fn refresh(&mut self, change: impl FnOnce(&mut Document) -> bool) {
        let text_scroll = self.text.scroll_to;
        if let Ok(true) = self.edit(|doc| Ok(change(doc))) {
            self.text.scroll_to = text_scroll;
            self.tree.keep_scroll();
        }
    }

    /// After undo or redo, the text cursor goes where the change was, behind what it put back
    /// (TEXT-20). Only when the text has a cursor already.
    pub fn cursor_to_change(&mut self) {
        if self.text.sel.is_none() {
            return;
        }
        if let Some(c) = self.doc.last_change() {
            self.text.sel = Some(xml_atlas_engine::text::Selection::cursor(c.at + c.inserted));
            self.text.goal = None;
            self.text.reveal = true;
            self.text.scroll_to = None;
        }
    }

    /// Makes `id` the selected element: grid shows its children, tree reveals it, text scrolls.
    pub fn select(&mut self, id: NodeId) {
        self.select_in(id, true);
    }

    /// As [`Self::select`]; with `expand` off the tree does not open up to `id` but selects the
    /// closest ancestor that is visible (TREE-12).
    pub fn select_in(&mut self, id: NodeId, expand: bool) {
        let id = self.element_or_parent(id);
        self.selected = Some(id);
        self.focus = Some(id);
        self.mark = None;
        if self.doc.kind.is_data() {
            self.select_data_grid(id);
        } else {
            self.grid = Some(Grid::start(&self.doc, id));
        }
        self.grid_cell = None;
        self.grid_edit = None;
        self.data_edit = None;
        if expand {
            self.tree.reveal(&self.doc, id);
        } else {
            self.tree.select_visible(&self.doc, id);
        }
        self.text.scroll_to = Some(self.doc.index.node(id).start);
    }

    /// The grid of `id` in a JSON or TOML document. The sort and hidden columns stay when it
    /// shows the same value again. One table of an array of tables is a row among the others,
    /// and the grid scrolls to it (DATA-9).
    fn select_data_grid(&mut self, id: NodeId) {
        let before = self
            .json_grid
            .as_ref()
            .map(|g| (g.parent, g.path.clone(), g.view().clone()));
        let mut grid = xml_atlas_engine::grid_json::JsonGrid::start(&self.doc, id);
        let mut moved = true;
        if let Some((parent, path, view)) = before
            && grid.path == path
        {
            grid.set_view(&self.doc, view);
            moved = parent != id;
        }
        if moved {
            self.grid_scroll_to = grid.rows.iter().position(|&r| r == id);
        }
        self.json_grid = Some(grid);
    }

    /// Marks `id` in the grid and tree and highlights it in the text view, without changing the
    /// grid.
    pub fn focus(&mut self, id: NodeId) {
        self.focus = Some(id);
        let n = self.doc.index.node(id);
        self.mark = (self.selected != Some(id)).then_some(n.start..n.end);
        self.text.scroll_to = Some(n.start);
    }

    /// Highlights the `index`th attribute of `element` in the text view.
    pub fn mark_attribute(&mut self, element: NodeId, index: u32) {
        let spans = self.doc.index.attribute_spans(&self.doc.src, element);
        if let Some(span) = spans.get(index as usize) {
            self.mark = Some(span.start as u64..span.end as u64);
            self.text.scroll_to = Some(span.start as u64);
        }
    }

    /// Highlights the text that the index keeps inside `element` (D11), like a text node.
    pub fn mark_text(&mut self, element: NodeId) {
        if let Some(span) = self.doc.index.folded_span(&self.doc.src, element) {
            self.focus = Some(element);
            self.mark = Some(span.start as u64..span.end as u64);
            self.text.scroll_to = Some(span.start as u64);
        }
    }

    pub fn element_or_parent(&self, mut id: NodeId) -> NodeId {
        while id != ROOT {
            let kind = self.doc.index.node(id).kind;
            if kind == NodeKind::Element || kind.is_value() {
                break;
            }
            id = self.doc.index.node(id).parent;
        }
        id
    }

    /// Deepest element whose span contains `offset`.
    pub fn element_at(&self, offset: u64) -> Option<NodeId> {
        let idx = &self.doc.index;
        let mut cur = ROOT;
        'descend: loop {
            for c in idx.children(cur) {
                let n = idx.node(c);
                if (n.kind == NodeKind::Element || n.kind.is_value())
                    && n.start <= offset
                    && offset < n.end
                {
                    cur = c;
                    continue 'descend;
                }
                if n.start > offset {
                    break;
                }
            }
            break;
        }
        (cur != ROOT).then_some(cur)
    }
}

/// The element at `position`, else the one before it among its siblings, else the nearest
/// ancestor that is still there. After a delete the element at the position is the one that
/// followed the deleted one.
fn nearest_element(doc: &Document, mut position: Vec<u32>) -> Option<NodeId> {
    let idx = &doc.index;
    while let Some(&last) = position.last() {
        if let Some(id) = idx.element_at_position(&position) {
            return Some(id);
        }
        if last > 0 {
            *position.last_mut().expect("not empty") = last - 1;
            if let Some(id) = idx.element_at_position(&position) {
                return Some(id);
            }
        }
        position.pop();
    }
    None
}

/// `s` cut from the left to at most `max` characters, with `…` where it was cut: the end of
/// a folder path says more than its start.
fn shorten_left(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        return s.to_string();
    }
    let tail: String = s.chars().skip(count - (max - 1)).collect();
    format!("…{tail}")
}

/// `open` as the document of a comparison, on `side`, with the text it has now.
fn target_of(open: &Open, side: Side) -> crate::compare_view::Target {
    crate::compare_view::Target {
        tab: open.id,
        side,
        revision: open.doc.revision(),
    }
}

/// Whether two paths name the same file: equal, or equal once links and `..` are resolved.
pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || std::fs::canonicalize(a)
            .ok()
            .zip(std::fs::canonicalize(b).ok())
            .is_some_and(|(a, b)| a == b)
}

/// What happened to the file, after its name.
fn disk_text(lang: Lang, change: DiskChange) -> &'static str {
    match change {
        DiskChange::Changed => lang.disk_changed(),
        DiskChange::Removed => lang.disk_removed(),
    }
}

/// The file the system's save dialog starts with: the document's own, and for the result
/// of a merge that has none yet, where it was to go, else mine, which it is made from
/// (DIFF-38). Replacing a file there is asked about by the system.
fn suggested_save(open: &Open) -> Option<PathBuf> {
    let merge = || {
        let view = open.merge.as_deref()?;
        view.output.as_deref().or(view.mine())
    };
    let path = open.doc.path.as_deref().or_else(merge)?;
    // A relative path says nothing to a dialog about where.
    Some(std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// The system's save dialog, in `suggested`'s folder and with its name.
fn save_dialog(suggested: Option<&Path>) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new();
    if let Some(dir) = suggested.and_then(Path::parent) {
        dialog = dialog.set_directory(dir);
    }
    if let Some(name) = suggested.and_then(Path::file_name) {
        dialog = dialog.set_file_name(name.to_string_lossy());
    }
    dialog
}

/// What a tab is called: its file's name, or for the result of a merge that has none yet,
/// whose it is. `None` for a document that is untitled.
pub(crate) fn tab_name(open: &Open, lang: Lang) -> Option<String> {
    if let Some((left, right)) = open.pair.as_ref().and_then(|p| p.names()) {
        return Some(format!("{left} ↔ {right}"));
    }
    match (&open.doc.path, &open.merge) {
        (Some(path), _) => Some(file_name(path)),
        (None, Some(merge)) => Some(lang.merge3_tab(&merge.name(1))),
        (None, None) if open.doc.kind == DocKind::Json => Some("Untitled.json".into()),
        (None, None) if open.doc.kind == DocKind::Toml => Some("Untitled.toml".into()),
        (None, None) => None,
    }
}

/// An id no view has had before in this run, for the documents of a comparison's or a
/// merge's sides: egui keeps their trees' scrolling and their panes' sizes under it, which a
/// new view must not take over from one before it, nor two merge tabs share.
pub(crate) fn fresh_id(name: &str) -> egui::Id {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    egui::Id::unique((name, n))
}

/// Whether `open` can be one side of a comparison of two tabs: a document's own tab, read
/// (DIFF-43). Not a comparison or a merge.
pub(crate) fn comparable(open: &Open) -> bool {
    open.pair.is_none() && open.merge.is_none()
}

/// Reads a comparison's result when it is there, follows the tabs it compares, and steps
/// through it with F8 and Shift+F8 (DIFF-9, DIFF-19, DIFF-44).
fn follow_tabs(
    ctx: &egui::Context,
    state: &mut crate::compare_view::State,
    docs: &crate::tabs::Tabs<Open>,
) {
    use crate::compare_view as cv;
    state.poll(ctx);
    if let cv::State::Shown(c) = state {
        c.follow(ctx, |id| docs.iter().find(|o| o.id == id).map(|o| &o.doc));
        // Shift+F8 first: F8 would match it too (DIFF-9, DIFF-14).
        if keys::consume(ctx, &cv::PREVIOUS) {
            c.step(-1);
        } else if keys::consume(ctx, &cv::NEXT) {
            c.step(1);
        }
    }
}

/// Opens the system's dialog for an XML file without waiting for it here: the window goes
/// on drawing and answering the system, which else calls it not responding (as GNOME does
/// when a dialog comes through its portal). The dialog is asked for on this thread, as
/// macOS wants it, and waited for on another.
fn pick_file_on_a_thread(ctx: &egui::Context, lang: Lang) -> Receiver<Option<PathBuf>> {
    let mut dialog = rfd::AsyncFileDialog::new();
    for (name, endings) in file_filters(lang) {
        dialog = dialog.add_filter(name, &endings);
    }
    let picked = dialog.pick_file();
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let file = pollster::block_on(picked);
        let _ = tx.send(file.map(|f| f.path().to_path_buf()));
        ctx.request_repaint();
    });
    rx
}

/// The system's dialog to open a document.
fn open_dialog(lang: Lang) -> rfd::FileDialog {
    let mut dialog = rfd::FileDialog::new();
    for (name, endings) in file_filters(lang) {
        dialog = dialog.add_filter(name, &endings);
    }
    dialog
}

/// What a dialog that opens a document offers to show. The first is the one it starts with:
/// every kind of document the app reads.
fn file_filters(lang: Lang) -> [(String, Vec<&'static str>); 5] {
    let supported = [&XML_FILES[..], &JSON_FILES, &TOML_FILES].concat();
    [
        (lang.files_supported().to_string(), supported),
        ("XML".to_string(), XML_FILES.to_vec()),
        ("JSON".to_string(), JSON_FILES.to_vec()),
        ("TOML".to_string(), TOML_FILES.to_vec()),
        (lang.files_all().to_string(), vec!["*"]),
    ]
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Scroll areas stop at the edge instead of springing back from past it.
///
/// The tree and the grid scroll past the end when they show one of the last rows, and egui
/// springs back with an `f32` offset. Past 2^23 points (the tree of a 300 MiB file) an `f32`
/// moves in whole points, so the spring never gets closer than one point to the edge and
/// asks for a new frame forever: a core stays busy (docs/benchmarks.md, Windows).
fn stop_at_the_edge(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| style.spacing.scroll.kinetic.rubber_band = false);
}

/// Changes show at once, without egui's animations.
///
/// The grid's scroll areas belong to the element shown, so every new selection starts with
/// hidden scroll bars that egui faded in over about 15 frames: 220 ms of frames after every
/// tree key, click or Page Down, at any file size (docs/benchmarks.md, Windows). Expanding
/// sections and menus open at once too.
fn no_animations(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| style.animation_time = 0.0);
}

/// A toolbar button: `icon`, with `tip` when the pointer rests on it, also while disabled.
#[cfg(test)]
mod tests {
    use super::*;

    /// A minified file opens wrapped in its own tab, with the notice (TEXT-23); after Format
    /// both go, and the tab wraps as the setting says. Other files follow the setting.
    #[test]
    fn minified_file_opens_wrapped_until_formatted() {
        let items = "<a x=\"ü\">Grüße</a>".repeat(400);
        let src = format!("\u{feff}<r>{items}</r>\r\n");
        let mut open = Open::new(
            Document::from_bytes(src.into_bytes()),
            egui::Id::unique("min"),
        );
        assert!(open.minified_notice);
        assert!(open.wraps(false));
        let out = open.doc.format(&FormatOptions::default()).unwrap();
        open.edit(|doc| {
            doc.apply(Edit::whole(
                xml_atlas_engine::StepName::Format,
                doc.src.len(),
                out,
            ))
            .map(|()| true)
        })
        .unwrap();
        open.formatted();
        assert!(!open.minified_notice);
        assert!(!open.wraps(false));
        assert!(open.wraps(true));
        // The byte order mark and CRLF are kept by Format.
        assert!(open.doc.src.starts_with("\u{feff}<r>\r\n".as_bytes()));

        let plain = Open::new(
            Document::from_bytes(b"<r>\n<a/>\n</r>\n".to_vec()),
            egui::Id::unique("plain"),
        );
        assert!(!plain.minified_notice);
        assert!(!plain.wraps(false));
    }

    /// A scroll bar that appears, as on every new selection in the grid, is there at once and
    /// asks for no further frames.
    #[test]
    fn scroll_bars_appear_without_animation() {
        let ctx = egui::Context::default();
        no_animations(&ctx);
        // (shown, delay before the next frame) for a bar that should be `show`n.
        let frame = |show: bool| {
            let mut shown = 0.0;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                shown = ui
                    .ctx()
                    .animate_bool_responsive(ui.scope_id().with("bar"), show);
            });
            // No renderer here takes the font atlas.
            out.textures_delta.clear();
            (
                shown,
                out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        // Hidden first, as in a new grid; a new context also asks for a second frame.
        frame(false);
        frame(false);
        let (shown, delay) = frame(true);
        assert_eq!(shown, 1.0);
        assert!(!delay.is_zero(), "asked for another frame");
    }

    /// A list as tall as the tree of a 300 MiB file (633,000 orders), scrolled past its end
    /// as revealing one of the last rows does, stops at the end in the same frame. Left past
    /// it, egui's spring back may never arrive (see [`stop_at_the_edge`]); whether it does
    /// depends on rounding, so the test checks for the overscroll itself.
    #[test]
    fn scrolling_past_the_end_of_a_tall_list_stops_at_the_end() {
        let ctx = egui::Context::default();
        stop_at_the_edge(&ctx);
        let rows = 633_000;
        let row_h = 21.0;
        // (offset, largest valid offset) after a frame.
        let frame = |offset: Option<f32>| {
            let mut result = (0.0, 0.0);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                // Rows touch, as in the tree.
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut area = egui::ScrollArea::vertical().auto_shrink(false);
                if let Some(o) = offset {
                    area = area.vertical_scroll_offset(o);
                }
                let shown = area.show_rows(ui, row_h, rows, |ui, range| {
                    for _ in range {
                        ui.allocate_exact_size(egui::vec2(100.0, row_h), egui::Sense::hover());
                    }
                });
                let max = shown.content_size.y - shown.inner_rect.height();
                result = (shown.state.unclamped_offset().y, max);
            });
            // No renderer here takes the font atlas.
            out.textures_delta.clear();
            result
        };
        // The first frame learns the size; the second scrolls past the end.
        frame(None);
        let (offset, max) = frame(Some((rows - 3) as f32 * row_h));
        assert!(
            max > 2f32.powi(23),
            "not tall enough to need whole points: {max}"
        );
        assert!(
            offset <= max,
            "scrolled {} points past the end",
            offset - max
        );
    }

    /// The cell pane beside the grid (GRID-16) showing an element as deep as those in AUTOSAR
    /// files fits the width it is given. An egui side panel is never narrower than its
    /// content: the pane's path line made it as wide as the path, the grid beside it was
    /// squeezed to a few pixels, and the border could not be dragged back. Reported with an
    /// `.arxml` file.
    #[test]
    fn a_deep_path_fits_the_cell_pane() {
        let names: Vec<String> = (0..14).map(|i| format!("ÄR-PACKAGE-ELEMENT-{i}")).collect();
        let mut src = String::from("\u{feff}<?xml version=\"1.0\"?>\r\n");
        for n in &names {
            src.push_str(&format!("<{n}>\r\n"));
        }
        src.push_str("<FIBEX-ELEMENT-REF DEST=\"CAN-FRAME\">/Frame/Grüße</FIBEX-ELEMENT-REF>\r\n");
        for n in names.iter().rev() {
            src.push_str(&format!("</{n}>\r\n"));
        }
        let doc = Document::from_bytes(src.into_bytes());
        let deepest = (0..doc.index.len() as NodeId)
            .rev()
            .find(|&id| doc.index.node(id).kind == NodeKind::Element)
            .unwrap();
        let mut open = Open::new(doc, egui::Id::unique("deep"));
        // A leaf is the grid's one row (GRID-5); marked, the pane shows it with its path.
        open.select(deepest);
        assert!(open.grid.as_ref().unwrap().path.len() > 300);

        let ctx = egui::Context::default();
        let width = 300.0;
        let mut used = 0.0;
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.allocate_ui(egui::vec2(width, 400.0), |ui| {
                    crate::cell_pane::show(ui, &mut open);
                    used = ui.min_rect().width();
                });
            });
            // No renderer here takes the font atlas.
            out.textures_delta.clear();
        }
        assert!(
            open.cell_pane.is_some(),
            "the pane did not show the marked row"
        );
        assert!(
            used <= width,
            "the pane's content needs {used} points of the {width} it has"
        );
    }

    /// TREE-12: a click in the text with expansion off leaves the tree closed and selects the
    /// closest element it shows; the grid still follows the clicked element. With expansion on
    /// the tree opens up to it. Non-ASCII text and CRLF, as real files have.
    #[test]
    fn a_text_click_expands_the_tree_only_when_asked() {
        let src = "<r>\r\n  <a>\r\n    <b>Grüße</b>\r\n  </a>\r\n</r>\r\n";
        let doc = Document::from_bytes(src.as_bytes().to_vec());
        let at = src.find("<b>").unwrap() as u64;
        let mut open = Open::new(doc, egui::Id::unique("text-click"));
        let b = open.element_at(at).unwrap();
        let a = open.doc.index.node(b).parent;
        open.tree.collapse_all(&open.doc);

        open.select_in(b, false);
        assert_eq!(open.selected, Some(b), "the grid follows the click");
        assert_eq!(
            open.tree.selected(),
            Some(xml_atlas_engine::tree::Row::Node(a))
        );
        assert!(!open.tree.is_expanded(a), "nothing was opened");

        open.select_in(b, true);
        assert_eq!(
            open.tree.selected(),
            Some(xml_atlas_engine::tree::Row::Node(b))
        );
        assert!(open.tree.is_expanded(a));
    }

    #[test]
    fn shifts_follow_the_moved_elements() {
        let swap = Shift::Swap(vec![0, 2], vec![0, 3]);
        assert_eq!(swap.remap(&[0, 2]), Some(vec![0, 3]));
        assert_eq!(swap.remap(&[0, 3, 1]), Some(vec![0, 2, 1]));
        assert_eq!(swap.remap(&[0, 4]), Some(vec![0, 4]));
        assert_eq!(swap.remap(&[0]), Some(vec![0]));
        let insert = Shift::Insert(vec![0, 2]);
        assert_eq!(insert.remap(&[0, 1]), Some(vec![0, 1]));
        assert_eq!(insert.remap(&[0, 2, 5]), Some(vec![0, 3, 5]));
        assert_eq!(insert.remap(&[1, 3]), Some(vec![1, 3]));
        let remove = Shift::Remove(vec![0, 2]);
        assert_eq!(remove.remap(&[0, 2]), None);
        assert_eq!(remove.remap(&[0, 2, 0]), None);
        assert_eq!(remove.remap(&[0, 3, 1]), Some(vec![0, 2, 1]));
        assert_eq!(remove.remap(&[0, 1]), Some(vec![0, 1]));
        assert_eq!(remove.remap(&[0]), Some(vec![0]));
    }

    #[test]
    fn nearest_element_falls_back_to_the_previous_sibling_then_the_parent() {
        let doc = Document::from_bytes("<r><a/><b><c/></b></r>".as_bytes().to_vec());
        let name = |p: Vec<u32>| {
            let id = nearest_element(&doc, p).unwrap();
            String::from_utf8_lossy(doc.index.name(&doc.src, id)).into_owned()
        };
        assert_eq!(name(vec![0, 1]), "b");
        assert_eq!(name(vec![0, 2]), "b");
        assert_eq!(name(vec![0, 1, 1]), "c");
        assert_eq!(name(vec![0, 0, 0]), "a");
        assert_eq!(name(vec![0, 5]), "r");
    }

    /// A library with one file, on, for `use_for`.
    fn library_of(rules: &str, use_for: &str) -> Arc<Library> {
        Arc::new(Library {
            entries: vec![xml_atlas_engine::rules_folder::Entry {
                name: "rules.json".into(),
                path: "rules.json".into(),
                on: true,
                use_for: use_for.into(),
                rules: Rules::parse(rules).map(Arc::new).map_err(Into::into),
                text: Some(rules.into()),
            }],
            error: None,
        })
    }

    /// REF-12: a file opens without its rules. Turned on, its references are checked and F12
    /// works; turned off, all that goes again, and typing does not bring it back.
    #[test]
    fn references_resolve_only_while_switched_on() {
        let dir = std::env::temp_dir().join(format!("xml-atlas-ref-12-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let library = library_of(
            r#"{"includes": [{"element": "Include", "attribute": "src"}],
                "contexts": {"Shared": {"path": "/Doc/Shared"}}}"#,
            "größe.xml",
        );
        let src = "\u{feff}<Doc>\r\n<Shared><Größe/></Shared>\r\n\
                   <Include src=\"Shared:Größe\"/>\r\n<Include src=\"Shared:Fehlt\"/>\r\n</Doc>";
        let file = dir.join("größe.xml");
        std::fs::write(&file, src).unwrap();
        let mut open = Open::new(Document::open(&file).unwrap(), egui::Id::unique("ref-12"));
        let include = |open: &Open| {
            (0..open.doc.index.len() as NodeId)
                .find(|&id| {
                    open.doc.index.node(id).kind == NodeKind::Element
                        && open.doc.index.name(&open.doc.src, id) == b"Include"
                })
                .unwrap()
        };

        assert!(open.references.is_none() && open.problems.is_empty());
        let site = include(&open);
        open.select(site);
        crate::ref_preview::go_to_target(&mut open);
        let note = open.note.take().unwrap();
        assert!(note.refused && note.text.contains("References are off"));
        assert_eq!(open.selected, Some(site));

        open.set_references(Some(&library));
        assert!(open.rules().is_some());
        assert_eq!(open.problems.len(), 1);
        crate::ref_preview::go_to_target(&mut open);
        let target = open.selected.unwrap();
        assert_eq!(
            open.doc.index.path(&open.doc.src, target),
            "/Doc/Shared/Größe"
        );

        open.set_references(None);
        assert!(open.references.is_none() && open.problems.is_empty());
        assert!(open.reference_preview.is_none());
        let at = src.find("</Doc>").unwrap();
        open.type_edit(
            Edit::new(xml_atlas_engine::StepName::Other("Type".into())).replace(at..at, " "),
        )
        .unwrap();
        assert!(open.references_due.is_none() && open.problems.is_empty());
        open.settle();
        assert!(open.problems.is_empty());

        // Changed rules are taken at once; for another document's, none are (REF-13).
        open.set_references(Some(&library));
        assert_eq!(open.problems.len(), 1);
        let changed = library_of(r#"{"includes": []}"#, "größe.xml");
        open.set_references(Some(&changed));
        assert!(open.rules().is_some_and(|r| r.is_empty()));
        assert!(open.problems.is_empty());
        open.set_references(Some(&library));
        assert_eq!(open.problems.len(), 1);
        open.set_references(Some(&library_of("{}", "other.xml")));
        assert!(open.references.is_none() && open.problems.is_empty());
        assert!(open.resolves_references());
        // A rules file beside the document is no longer used (D41).
        std::fs::write(dir.join("xml-atlas-references.json"), "{}").unwrap();
        open.set_references(Some(&Arc::default()));
        assert!(open.references.is_none());
        // Saved under another name, the rules follow it.
        open.set_references(Some(&library));
        open.doc.path = Some(dir.join("other.xml"));
        open.set_references(Some(&library));
        assert!(open.references.is_none() && open.problems.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// OPEN-5: a file already open is found again under another spelling of its path.
    #[test]
    fn same_file_sees_through_dot_dot() {
        let dir = std::env::temp_dir().join(format!("xml-atlas-same-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file = dir.join("größe.xml");
        std::fs::write(&file, "<a/>").unwrap();
        let other = dir.join("sub").join("..").join("größe.xml");
        assert!(same_file(&file, &other));
        assert!(!same_file(&file, &dir.join("sub")));
        // A file that does not exist is only the same as its own path.
        let gone = dir.join("gone.xml");
        assert!(same_file(&gone, &gone));
        assert!(!same_file(&gone, &file));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// OPEN-11, REF-15: quitting given up at the rules editor's question forgets "Don't save"
    /// for the documents, so the next quit asks again about what was typed since.
    #[test]
    fn cancel_at_the_rules_question_stops_the_whole_quit() {
        let dir = std::env::temp_dir().join(format!("xml-atlas-quit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rules = dir.join("Größe.json");
        std::fs::write(&rules, "{}").unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.new_document();
        app.docs
            .active_mut()
            .unwrap()
            .type_edit(
                Edit::new(xml_atlas_engine::StepName::Other("Type".into())).replace(0..0, " "),
            )
            .unwrap();
        app.rules_files.edit(&rules);
        app.rules_files.set_editor_text("{ }");
        app.installer = Installer::ready_for_test();

        app.install_request(&ctx, installer::Request::CloseAndInstall);
        assert!(app.installer.will_install());
        assert!(app.confirm.take().is_some(), "asks about the document");
        // Don't save: on to the rules editor, which asks.
        app.docs.active_mut().unwrap().discard = true;
        app.request(&ctx, Action::Quit);
        assert!(!app.quitting);
        let escape = egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        // Cancel there.
        for events in [vec![], vec![], vec![escape], vec![]] {
            let input = egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 700.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |_| app.rules_editor(&ctx));
            out.textures_delta.clear();
        }
        assert!(
            !app.installer.will_install(),
            "a later quit installs nothing (PKG-8)"
        );
        app.rules_files.set_editor_text("{}");
        assert!(!app.rules_files.has_unsaved());
        app.request(&ctx, Action::Quit);
        assert!(!app.quitting, "quit and lost the document's changes");
        assert!(app.confirm.is_some(), "asks about the document again");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// PKG-7, PKG-8: the status text gives way to the notice and its button, never under them.
    #[test]
    fn the_status_text_stays_clear_of_the_update_notice() {
        let offered = Installer::offered_for_test;
        let ready = Installer::ready_for_test;
        use crate::lang::LanguageChoice::{English, German};
        let installers = [Installer::default, offered, ready];
        for (language, installer) in installers.iter().flat_map(|i| [(English, i), (German, i)]) {
            for width in [700.0, 900.0, 1280.0] {
                let ctx = egui::Context::default();
                let cc = eframe::CreationContext::_new_kittest(ctx.clone());
                let mut app = App::new(&cc, Vec::new(), None);
                app.settings = Settings {
                    language,
                    ..Default::default()
                };
                let mut doc = Document::untitled();
                let name = "Bestellungen-Größe-und-Lieferungen-2026.xml";
                doc.path = Some(std::env::temp_dir().join(name));
                app.add_document(doc);
                let release = update::Release {
                    version: update::Version(1, 4, 0),
                    url: update::RELEASES.into(),
                    files: Vec::new(),
                };
                app.update_notice = Some(Notice::Newer(release, update::Install::Download));
                app.installer = installer();
                let mut texts = Vec::new();
                // A panel has its size from the second frame on.
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 300.0),
                        )),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(input, |ui| {
                        egui::Panel::bottom("status").show(ui, |ui| app.status_bar(ui));
                    });
                    out.textures_delta.clear();
                    texts = out
                        .shapes
                        .into_iter()
                        .filter_map(|s| match s.shape {
                            egui::Shape::Text(t) => Some(t.galley.rect.translate(t.pos.to_vec2())),
                            _ => None,
                        })
                        .collect();
                }
                texts.sort_by(|a, b| a.left().total_cmp(&b.left()));
                assert!(texts.len() >= 3, "{texts:?}");
                for pair in texts.windows(2) {
                    assert!(
                        pair[0].right() <= pair[1].left(),
                        "{language:?} {width}: {pair:?}"
                    );
                }
            }
        }
    }

    /// The status bar of an app set to German, as the texts it draws.
    fn german_status(app: &mut App, ctx: &egui::Context) -> Vec<String> {
        let mut texts = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 300.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Panel::bottom("status").show(ui, |ui| app.status_bar(ui));
            });
            out.textures_delta.clear();
            texts = out
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => {
                        let right = t.pos.x + t.galley.rect.right();
                        assert!(right <= 1280.0, "{:?} ends at {right}", t.galley.text());
                        Some(t.galley.text().to_owned())
                    }
                    _ => None,
                })
                .collect();
        }
        texts
    }

    /// LANG-1 and LANG-17: the status bar and what the commands put in it, in German, for a
    /// file with a byte order mark, CRLF line endings and non-ASCII text.
    #[test]
    fn the_status_bar_is_german() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings {
            language: crate::lang::LanguageChoice::German,
            ..Default::default()
        };
        let shows = |texts: &[String], part: &str| texts.iter().any(|t| t.contains(part));
        let texts = german_status(&mut app, &ctx);
        assert!(shows(&texts, "oder auf das Fenster ziehen"), "{texts:?}");

        let src = "\u{feff}<r>\r\n  <a>Größe</a>\r\n</r>\r\n";
        app.add_document(Document::from_bytes(src.as_bytes().to_vec()));
        app.docs.active_mut().unwrap().lang = app.lang();
        app.format_document();
        let texts = german_status(&mut app, &ctx);
        for part in [
            "0,0 MiB",
            "Zeilen",
            "2 Elemente",
            "geöffnet in",
            "Formatiert: ",
        ] {
            assert!(shows(&texts, part), "{part}: {texts:?}");
        }

        app.docs
            .active_mut()
            .unwrap()
            .type_edit(
                Edit::new(xml_atlas_engine::StepName::Other("Type".into())).replace(3..3, " "),
            )
            .unwrap();
        app.undo();
        app.redo();
        let texts = german_status(&mut app, &ctx);
        assert!(shows(&texts, "(geändert)"), "{texts:?}");
        assert!(shows(&texts, "Wiederholt: Type"), "{texts:?}");

        let gone = std::env::temp_dir().join("xml-atlas-nicht-da-Größe.xml");
        let error = std::io::Error::from(std::io::ErrorKind::NotFound);
        app.loaded(gone, Err(error));
        let texts = german_status(&mut app, &ctx);
        assert!(shows(&texts, "konnte nicht geöffnet werden: "), "{texts:?}");
    }

    /// What element commands and bookmarks say takes the tab's language.
    #[test]
    fn commands_report_in_the_tabs_language() {
        let doc = Document::from_bytes("\u{feff}<r>\r\n  <a>Größe</a>\r\n</r>".as_bytes().to_vec());
        let mut open = Open::new(doc, egui::Id::unique("german-notes"));
        open.lang = Lang::De;
        let note = |open: &mut Open| open.note.take().unwrap().text;
        let root = xml_atlas_engine::command::resolve(&open.doc, "/r").unwrap();
        open.select(root);
        crate::bookmarks::toggle(&mut open);
        assert_eq!(note(&mut open), "Lesezeichen gesetzt (1 insgesamt)");
        crate::bookmarks::clear(&mut open);
        assert_eq!(note(&mut open), "1 Lesezeichen entfernt");
        open.command(
            What::Rename,
            |d| xml_atlas_engine::command::rename(d, root, "a b").map(Some),
            Shift::None,
        );
        let text = note(&mut open);
        // The reason is the engine's, in English until its messages are translated.
        assert!(text.starts_with("Umbenennen nicht möglich: "), "{text}");
        let end = open.doc.src.len();
        open.type_edit(
            Edit::new(xml_atlas_engine::StepName::Other("Type".into())).replace(end - 4..end, ""),
        )
        .unwrap();
        open.command(What::Delete, |_| Ok(None), Shift::None);
        let text = note(&mut open);
        assert!(
            text.starts_with("Löschen nicht möglich: das Dokument ist nicht wohlgeformt ("),
            "{text}"
        );
    }

    /// Draws what `show` draws until it has its size, in the program's own window size, and
    /// checks that nothing is cut off or lies over another text. Gives the texts. With
    /// `front`, the title of a dialog that lies over another window, only that dialog's.
    fn whole_in_the_window(
        app: &mut App,
        front: Option<&str>,
        show: fn(&mut App, &mut Ui),
    ) -> Vec<String> {
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
        let mut texts = Vec::new();
        for _ in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| show(app, ui));
            out.textures_delta.clear();
            texts = out
                .shapes
                .into_iter()
                .filter_map(|s| match s.shape {
                    egui::Shape::Text(t) => {
                        let rect = t.galley.rect.translate(t.pos.to_vec2());
                        Some((t.galley.text().to_owned(), rect, s.clip_rect))
                    }
                    _ => None,
                })
                .collect();
        }
        if let Some(title) = front {
            // Drawn last, so its texts come after all of the other window's.
            let first = texts.iter().position(|(t, ..)| t == title);
            texts.drain(..first.unwrap_or_else(|| panic!("no {title}: {texts:?}")));
        }
        for (i, (text, rect, clip)) in texts.iter().enumerate() {
            let shown = clip.intersect(screen).expand(1.0);
            // Sideways: the rules editor's text and check scroll downwards.
            assert!(
                shown.left() <= rect.left() && rect.right() <= shown.right(),
                "{text:?} is cut: {rect:?} in {shown:?}"
            );
            for (other, o, _) in &texts[i + 1..] {
                let shared = rect.intersect(*o);
                assert!(
                    shared.width() <= 1.0 || shared.height() <= 1.0,
                    "{text:?} lies over {other:?}"
                );
            }
        }
        texts.into_iter().map(|(text, ..)| text).collect()
    }

    /// LANG-1 and LANG-15: every dialog in German, each alone.
    #[test]
    fn the_dialogs_are_german_and_whole() {
        let dir = std::env::temp_dir().join(format!("xml-atlas-dialogs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings {
            language: crate::lang::LanguageChoice::German,
            ..Default::default()
        };
        let src = "\u{feff}<r>\r\n  <a>Größe €</a>\r\n</r>\r\n";
        let mut doc = Document::from_bytes(src.as_bytes().to_vec());
        doc.path = Some(dir.join("Bestellungen-Größe-und-Lieferungen-2026.xml"));
        app.add_document(doc);
        let check = |texts: Vec<String>, wanted: &[&str]| {
            for part in wanted {
                assert!(texts.iter().any(|t| t.contains(part)), "{part}: {texts:?}");
            }
        };

        app.confirm = Some(Action::Quit);
        check(
            whole_in_the_window(&mut app, None, |app, ui| app.confirm_dialog(ui)),
            &[
                "Nicht gespeicherte Änderungen",
                "Änderungen an Bestellungen-Größe",
                "Speichern",
                "Nicht speichern",
                "Abbrechen",
            ],
        );
        app.confirm = None;

        let error = Unencodable::Char {
            offset: src.find('€').unwrap(),
            ch: '€',
            encoding: "ISO-8859-1".into(),
        };
        app.unencodable = Some((dir.join("a.xml"), error));
        check(
            whole_in_the_window(&mut app, None, |app, ui| app.encoding_dialog(ui)),
            &[
                "Speichern in dieser Kodierung nicht möglich",
                "in Zeile 2",
                "Als UTF-8 speichern",
                "Anzeigen",
                "Abbrechen",
            ],
        );
        app.unencodable = Some((
            dir.join("a.xml"),
            Unencodable::Lossy {
                encoding: "UTF-16".into(),
            },
        ));
        check(
            whole_in_the_window(&mut app, None, |app, ui| app.encoding_dialog(ui)),
            &["ungültig sind"],
        );
        app.unencodable = None;

        app.format_dialog = Some(FormatOptions::default());
        check(
            whole_in_the_window(&mut app, None, |app, ui| {
                app.format_dialog(&ui.ctx().clone())
            }),
            &["Formatierungsoptionen", "OK", "Abbrechen", "Standardwerte"],
        );
        app.format_dialog = None;

        app.font_dialog = Some(crate::fonts::FontDialog::new(&app.settings.text_font));
        check(
            whole_in_the_window(&mut app, None, |app, ui| app.font_dialog(&ui.ctx().clone())),
            &[
                "Schriftart",
                "Hack (integriert)",
                "Fett kursiv",
                "Größe",
                "Vorschau",
                "Standard",
            ],
        );
        app.font_dialog = None;

        let rules = dir.join("Größe.json");
        std::fs::write(&rules, "{}").unwrap();
        app.rules_files.edit(&rules);
        app.rules_files.set_editor_text("{\"nein\": 1}");
        // Changed behind its back, so that the editor offers what to do.
        std::fs::write(&rules, "{ \"anders\": true }").unwrap();
        app.rules_files.refresh();
        check(
            whole_in_the_window(&mut app, None, |app, ui| {
                app.rules_editor(&ui.ctx().clone())
            }),
            &[
                "Regeln bearbeiten",
                "Speichern",
                "Zurücksetzen",
                "Einfügen",
                "Schließen",
                "Die Datei wurde auf dem Datenträger geändert.",
                "Überschreiben",
                "Neu laden und meine Änderungen verwerfen",
                "Fehler",
                "Zeile 1, Spalte",
            ],
        );
        assert!(!app.rules_files.may_quit());
        let title = "Nicht gespeicherte Regeln";
        check(
            whole_in_the_window(&mut app, Some(title), |app, ui| {
                app.rules_editor(&ui.ctx().clone())
            }),
            &[title, "Regeln speichern", "Nicht speichern", "Abbrechen"],
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// LANG-1 and LANG-15: the notices above the views, the tab of a new file, the grid with
    /// its attributes and cell pane, the problems list and the reference preview in German.
    #[test]
    fn the_panes_and_notices_are_german_and_whole() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings {
            language: crate::lang::LanguageChoice::German,
            ..Default::default()
        };
        let check = |texts: Vec<String>, wanted: &[&str]| {
            for part in wanted {
                assert!(texts.iter().any(|t| t.contains(part)), "{part}: {texts:?}");
            }
        };

        app.new_document();
        check(
            whole_in_the_window(&mut app, None, |app, ui| app.tab_bar(ui)),
            &["unbenannt"],
        );

        // One long line, so the file counts as minified.
        let src = format!(
            "\u{feff}<r a=\"Größe\">{}</r>",
            "<o><n>ü</n></o>".repeat(400)
        );
        let mut doc = Document::from_bytes(src.into_bytes());
        doc.path = Some(std::env::temp_dir().join("Bestellungen-Größe-und-Lieferungen.xml"));
        app.add_document(doc);
        let open = app.docs.active_mut().unwrap();
        open.lang = Lang::De;
        open.disk = Some(DiskChange::Changed);
        check(
            whole_in_the_window(&mut app, None, |app, ui| app.minified_bar(ui)),
            &["ist minifiziert", "Formatieren", "Ausblenden"],
        );
        check(
            whole_in_the_window(&mut app, None, |app, ui| app.disk_bar(ui)),
            &[
                "wurde auf dem Datenträger geändert.",
                "Neu laden",
                "Speichern unter…",
                "Behalten",
            ],
        );
        app.docs.active_mut().unwrap().disk = Some(DiskChange::Removed);
        check(
            whole_in_the_window(&mut app, None, |app, ui| app.disk_bar(ui)),
            &["gelöscht oder verschoben."],
        );

        let open = app.docs.active_mut().unwrap();
        let root = xml_atlas_engine::command::resolve(&open.doc, "/r").unwrap();
        open.select(root);
        check(
            whole_in_the_window(&mut app, None, |app, ui| {
                ui.set_max_width(960.0);
                let open = app.docs.active_mut().unwrap();
                crate::grid::show(ui, open, Lang::De);
            }),
            &["400 Zeilen", "1 Attribut", "Element"],
        );
        check(
            whole_in_the_window(&mut app, None, |app, ui| {
                ui.set_max_width(320.0);
                crate::cell_pane::show(ui, app.docs.active_mut().unwrap());
            }),
            &["Eine Zeile oder Zelle"],
        );
        check(
            whole_in_the_window(&mut app, None, |app, ui| {
                ui.set_max_width(420.0);
                let font = egui::FontId::monospace(13.0);
                crate::ref_preview::show(ui, app.docs.active_mut().unwrap(), &font);
            }),
            &["Keine Verweisregeln für diese Datei", "Regeln legen fest"],
        );

        let mut broken = Document::from_bytes("<r>\r\n<Größe>\r\n</r>".as_bytes().to_vec());
        broken.path = None;
        app.add_document(broken);
        app.docs.active_mut().unwrap().lang = Lang::De;
        check(
            whole_in_the_window(&mut app, None, |app, ui| {
                ui.set_max_width(960.0);
                crate::problems_panel::show(ui, app.docs.active_mut().unwrap());
            }),
            &["Probleme", "Fehler, 0 Warnungen", "Zeile "],
        );
    }

    /// LANG-2 and LANG-5: what real commands, Undo and Redo say names the step in German,
    /// the kept step follows a change of language, and the bytes do not depend on it.
    #[test]
    fn steps_are_named_in_the_windows_language() {
        use crate::lang::LanguageChoice::{English, German};
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings {
            language: German,
            ..Default::default()
        };
        let src = "\u{feff}<r>\r\n  <Größe a=\"ü\">x</Größe>\r\n</r>\r\n";
        app.add_document(Document::from_bytes(src.as_bytes().to_vec()));
        let open = app.docs.active_mut().unwrap();
        open.lang = Lang::De;
        let element = xml_atlas_engine::command::resolve(&open.doc, "/r/Größe").unwrap();
        open.command(
            What::Rename,
            |d| xml_atlas_engine::command::rename(d, element, "Länge").map(Some),
            Shift::None,
        );
        let said = open.note.take().unwrap().text;
        assert_eq!(said, "<Größe> in <Länge> umbenennen");
        let renamed = open.doc.src.to_vec();

        app.undo();
        assert_eq!(
            app.notice.as_ref().unwrap().text,
            "Rückgängig gemacht: <Größe> in <Länge> umbenennen"
        );
        assert_eq!(*app.docs.active().unwrap().doc.src, src.as_bytes());
        // The history keeps the step, not its words.
        app.settings.language = English;
        app.redo();
        assert_eq!(
            app.notice.as_ref().unwrap().text,
            "Redid Rename <Größe> to <Länge>"
        );
        assert_eq!(*app.docs.active().unwrap().doc.src, renamed);

        app.settings.language = German;
        app.format_document();
        let said = &app.notice.as_ref().unwrap().text;
        assert!(said.starts_with("Formatiert: Einrückung "), "{said}");
        app.undo();
        assert_eq!(
            app.notice.as_ref().unwrap().text,
            "Rückgängig gemacht: Formatieren"
        );
    }

    /// LANG-2 and LANG-5: what the window refuses is said in German, with the document's
    /// names, and leaves its bytes.
    #[test]
    fn refusals_are_said_in_the_windows_language() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings {
            language: crate::lang::LanguageChoice::German,
            ..Default::default()
        };
        let src = "\u{feff}<r>\r\n  <Größe a=\"ü\"><Maß/></Größe>\r\n</r>\r\n";
        app.add_document(Document::from_bytes(src.as_bytes().to_vec()));
        let open = app.docs.active_mut().unwrap();
        open.lang = Lang::De;
        let element = xml_atlas_engine::command::resolve(&open.doc, "/r/Größe").unwrap();
        open.command(
            What::Rename,
            |d| xml_atlas_engine::command::rename(d, element, "ß ö").map(Some),
            Shift::None,
        );
        assert_eq!(
            open.note.take().unwrap().text,
            "Umbenennen nicht möglich: „ß ö“ ist kein gültiger XML-Name"
        );
        assert_eq!(*open.doc.src, src.as_bytes());

        // A broken document refuses every command, and cannot be formatted.
        let end = src.find("</Größe>").unwrap();
        open.type_edit(Edit::new(StepName::Typing).replace(end..end, "<x>"))
            .unwrap();
        open.settle();
        let broken = open.doc.src.to_vec();
        open.command(What::Delete, |_| unreachable!(), Shift::None);
        let said = open.note.take().unwrap().text;
        assert!(
            said.starts_with("Löschen nicht möglich: das Dokument ist nicht wohlgeformt ("),
            "{said}"
        );
        assert!(said.contains("(bei Byte "), "{said}");
        app.format_document();
        let said = app.message.clone().unwrap();
        assert!(
            said.starts_with("Formatieren nicht möglich: das Dokument ist nicht wohlgeformt: "),
            "{said}"
        );
        assert_eq!(*app.docs.active().unwrap().doc.src, broken);
    }

    /// LANG-5: the same edits, Format, Compact and Save write the same bytes in every
    /// language, and keep the names in the document's settings comment (FMT-15).
    #[test]
    fn saved_bytes_are_the_same_in_every_language() {
        use crate::lang::LanguageChoice::{English, French, German, Japanese, Spanish};
        let src = "\u{feff}<!--Indentation Settings\r\nXML Marker: Indent Size = 3\r\n-->\r\n\
                   <r><!-- Maß -->\r\n<Größe a=\"ü\"  b='1.5'> 1,000 </Größe><leer></leer></r>\r\n";
        let dir = std::env::temp_dir().join(format!("xml-atlas-lang-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let written = |language: crate::lang::LanguageChoice| {
            let ctx = egui::Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut app = App::new(&cc, Vec::new(), None);
            app.settings = Settings {
                language,
                ..Default::default()
            };
            app.add_document(Document::from_bytes(src.as_bytes().to_vec()));
            let lang = app.lang();
            app.docs.active_mut().unwrap().lang = lang;
            let file = dir.join("doc.xml");
            let mut saved = Vec::new();
            let mut save = |app: &mut App| {
                assert!(app.save_to(file.clone()), "{:?}", app.message);
                saved.push(std::fs::read(&file).unwrap());
            };

            let open = app.docs.active_mut().unwrap();
            let element = xml_atlas_engine::command::resolve(&open.doc, "/r/Größe").unwrap();
            open.command(
                What::Rename,
                |d| xml_atlas_engine::command::rename(d, element, "Länge").map(Some),
                Shift::None,
            );
            save(&mut app);
            app.format_document();
            save(&mut app);
            app.compact_document();
            save(&mut app);
            app.undo();
            save(&mut app);
            saved
        };
        let english = written(English);
        assert_eq!(
            english[0],
            src.replace("Größe", "Länge").as_bytes(),
            "only the names change"
        );
        // Format and Compact did something, and Undo took the second back.
        assert_ne!(english[1], english[0]);
        assert_ne!(english[2], english[1]);
        assert_eq!(english[3], english[1]);
        assert!(String::from_utf8_lossy(&english[1]).contains("XML Marker: Indent Size = 3"));
        assert_eq!(written(German), english);
        assert_eq!(written(Japanese), english);
        assert_eq!(written(French), english);
        assert_eq!(written(Spanish), english);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An app that compares its one tab, holding `src`, with a file that holds `other`;
    /// drawn until the comparison is shown.
    fn comparing_app(name: &str, src: &str, other: &str) -> (egui::Context, App, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("xml-atlas-take-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Quelle.xml");
        std::fs::write(&path, other).unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings::default();
        app.add_document(Document::from_bytes(src.as_bytes().to_vec()));
        app.compare_file(&ctx, path);
        settle_comparison(&ctx, &mut app);
        (ctx, app, dir)
    }

    /// One frame of the compare view and the keys of the views it covers, without the rest
    /// of the window, which would write the settings. The texts it drew, with where they are.
    fn compare_frame(
        ctx: &egui::Context,
        app: &mut App,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        let input = egui::RawInput {
            events,
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            app.view_shortcuts(ui.ctx());
            app.compare_views(ui);
        });
        out.textures_delta.clear();
        drawn_texts(out.shapes)
    }

    fn drawn_texts(shapes: Vec<egui::epaint::ClippedShape>) -> Vec<(String, egui::Rect)> {
        shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => None,
            })
            .collect()
    }

    /// Draws until the view has compared the tab's text as it is now.
    fn settle_comparison(ctx: &egui::Context, app: &mut App) -> Vec<(String, egui::Rect)> {
        use crate::compare_view::State;
        let mut calm = 0;
        for _ in 0..1000 {
            let texts = compare_frame(ctx, app, Vec::new());
            let revision = app.docs.active().map(|o| o.doc.revision());
            let current = matches!(&app.compare, Some(State::Shown(c))
                if Some(c.target.revision) == revision);
            let busy = texts.iter().any(|(t, _)| t == "Comparing again…");
            calm = if current && !busy { calm + 1 } else { 0 };
            if calm == 3 {
                return texts;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the comparison did not settle");
    }

    fn click_text(ctx: &egui::Context, app: &mut App, text: &str) {
        let texts = settle_comparison(ctx, app);
        let found = texts.iter().find(|(t, _)| t == text);
        let pos = found
            .unwrap_or_else(|| panic!("no {text:?} in {texts:?}"))
            .1
            .center();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        compare_frame(ctx, app, vec![egui::Event::PointerMoved(pos)]);
        compare_frame(ctx, app, vec![button(true)]);
        compare_frame(ctx, app, vec![button(false)]);
    }

    fn shown(app: &App) -> &crate::compare_view::Compare {
        match &app.compare {
            Some(crate::compare_view::State::Shown(c)) => c,
            _ => panic!("no comparison shown"),
        }
    }

    /// DIFF-15, DIFF-18, DIFF-19: the buttons take into the tab, with every other byte as it
    /// was; the view compares again and goes to the next difference; Undo takes the last
    /// take back and the view follows; the other file is not written.
    #[test]
    fn the_buttons_take_into_the_tab_and_the_view_follows() {
        let src = "\u{feff}<r id=\"1\">\r\n  <t>Größe</t>\r\n  <u/>\r\n  <v>x</v>\r\n</r>\r\n";
        let other = "<r id='2'><t>Maß</t><v>x</v></r>";
        let (ctx, mut app, dir) = comparing_app("buttons", src, other);
        let bytes = |app: &App| app.docs.active().unwrap().doc.src.to_vec();
        assert_eq!(shown(&app).result.differences.len(), 3);
        let texts = settle_comparison(&ctx, &mut app);
        let has = |part: &str| texts.iter().any(|(t, _)| t.contains(part));
        assert!(
            has("(this document)") && has("Quelle.xml (only read)"),
            "{texts:?}"
        );

        // Nothing is chosen: the button does nothing.
        click_text(&ctx, &mut app, "Take from Quelle.xml");
        assert_eq!(bytes(&app), src.as_bytes());

        // The attribute: its value only, in the document's own quotes.
        let Some(crate::compare_view::State::Shown(c)) = &mut app.compare else {
            panic!()
        };
        c.step(1);
        click_text(&ctx, &mut app, "Take from Quelle.xml");
        let first = src.replace("id=\"1\"", "id=\"2\"");
        assert_eq!(bytes(&app), first.as_bytes());
        assert_eq!(app.notice.as_ref().unwrap().text, "Take id of <r>");
        settle_comparison(&ctx, &mut app);
        assert_eq!(shown(&app).result.differences.len(), 2);
        // The next one is chosen.
        assert_eq!(shown(&app).selected, Some(0));

        click_text(&ctx, &mut app, "Take from Quelle.xml");
        let second = first.replace("Größe", "Maß");
        assert_eq!(bytes(&app), second.as_bytes());
        settle_comparison(&ctx, &mut app);
        assert_eq!(shown(&app).result.differences.len(), 1);

        // Undo takes the last one back, and the view follows the tab.
        app.undo();
        assert_eq!(bytes(&app), first.as_bytes());
        settle_comparison(&ctx, &mut app);
        assert_eq!(shown(&app).result.differences.len(), 2);

        // Take all is one step.
        click_text(&ctx, &mut app, "Take all");
        settle_comparison(&ctx, &mut app);
        assert!(shown(&app).result.is_equal());
        let all = second.replace("\r\n  <u/>", "");
        assert_eq!(bytes(&app), all.as_bytes());
        app.undo();
        assert_eq!(bytes(&app), first.as_bytes());
        assert_eq!(
            std::fs::read(dir.join("Quelle.xml")).unwrap(),
            other.as_bytes()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-15, DIFF-20: a tab whose file is not UTF-8 holds UTF-8 text, and a take changes
    /// that text; a take that is refused says why and changes nothing.
    #[test]
    fn a_take_works_on_a_latin_1_tab_and_a_refusal_gives_its_reason() {
        let latin1 =
            b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<r><t>Gr\xF6\xDFe</t></r>\n";
        let (ctx, mut app, dir) = comparing_app("latin1", "<r/>", "<r><t>Maß</t></r>");
        app.docs.close(0);
        app.add_document(Document::from_bytes(latin1.to_vec()));
        app.compare_file(&ctx, dir.join("Quelle.xml"));
        let before = app.docs.active().unwrap().doc.src.to_vec();
        click_text(&ctx, &mut app, "Take all");
        let after = String::from_utf8(app.docs.active().unwrap().doc.src.to_vec()).unwrap();
        assert_eq!(
            after,
            String::from_utf8(before).unwrap().replace("Größe", "Maß")
        );

        std::fs::write(dir.join("Quelle.xml"), "<s/>").unwrap();
        app.compare_file(&ctx, dir.join("Quelle.xml"));
        click_text(&ctx, &mut app, "Take all");
        assert_eq!(
            app.notice.as_ref().unwrap().text,
            "Cannot take: The root elements differ, and a document has only one"
        );
        assert_eq!(
            app.docs.active().unwrap().doc.src.to_vec(),
            after.as_bytes()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-8, DIFF-19: the comparison belongs to its tab. Another tab shows its own views
    /// and nothing can be taken into it; the tab's keys do nothing while the comparison
    /// covers its views; closing the tab closes the comparison.
    #[test]
    fn the_comparison_belongs_to_its_tab() {
        let src = "<r><a/><b/></r>";
        let (ctx, mut app, dir) = comparing_app("tab", src, "<r><a/></r>");
        let open = app.docs.active_mut().unwrap();
        let a = xml_atlas_engine::command::resolve(&open.doc, "/r/a").unwrap();
        open.select(a);
        open.keys = Pane::Tree;
        let delete = |pressed| egui::Event::Key {
            key: Key::Delete,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let press = |ctx: &egui::Context, app: &mut App| {
            compare_frame(ctx, app, vec![delete(true)]);
            compare_frame(ctx, app, vec![delete(false)]);
        };
        press(&ctx, &mut app);
        assert_eq!(app.docs.active().unwrap().doc.src.to_vec(), src.as_bytes());
        // Without the comparison the same key deletes, so the check above can fail.
        let compare = app.compare.take();
        press(&ctx, &mut app);
        assert_eq!(app.docs.active().unwrap().doc.src.to_vec(), b"<r><b/></r>");
        app.compare = compare;

        app.add_document(Document::from_bytes(b"<r/>".to_vec()));
        assert!(!app.comparing());
        app.take_difference(true, Side::Left);
        assert_eq!(app.docs.active().unwrap().doc.src.to_vec(), b"<r/>");

        app.docs.select(0);
        assert!(app.comparing());
        app.docs.close(0);
        compare_frame(&ctx, &mut app, Vec::new());
        assert!(app.compare.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DATA-21: the compare view of two JSON documents draws the difference list with its
    /// paths, and the trees and texts of both sides, with nothing missing in a narrow window.
    #[test]
    fn the_compare_view_draws_json() {
        use crate::compare_view::{Input, State, Target, show, start};
        let ctx = egui::Context::default();
        let bytes = |text: &str| Input::Bytes(Arc::new(text.as_bytes().to_vec()), DocKind::Json);
        let mut state = start(
            &ctx,
            (
                "a.json".into(),
                bytes(r#"{"list": [{"id": 1}, {"id": 2}], "gone": true}"#),
            ),
            (
                "b.json".into(),
                bytes(r#"{"list": [{"id": 1}, {"id": 9}], "new": null}"#),
            ),
            Target {
                tab: egui::Id::unique("tab"),
                side: Side::Left,
                revision: 0,
            },
            None,
        );
        for _ in 0..500 {
            state.poll(&ctx);
            if matches!(state, State::Shown(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let State::Shown(c) = &mut state else {
            panic!("not compared");
        };
        c.step(1);
        for width in [1280.0, 700.0] {
            let mut texts = Vec::new();
            for _ in 0..4 {
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 700.0));
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let font = egui::FontId::monospace(13.0);
                    show(
                        ui,
                        &mut state,
                        Lang::En,
                        &FormatOptions::default(),
                        false,
                        &font,
                        &mut true,
                    );
                });
                out.textures_delta.clear();
                texts = drawn_texts(out.shapes);
            }
            for expected in ["$.list[1].id", "$.gone", "$.new", "list", "gone", "new"] {
                assert!(
                    texts.iter().any(|(t, _)| t.contains(expected)),
                    "{expected:?} at {width} in {:?}",
                    texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>()
                );
            }
        }
    }

    /// DIFF-22, LANG-15: in German the buttons are German, a long name is shortened, and the
    /// bar cuts nothing off, in a window 900 wide too.
    #[test]
    fn the_compare_bar_in_german_stays_in_the_window() {
        use crate::compare_view::{Input, State, Target, show, start};
        let ctx = egui::Context::default();
        let long = "ein-sehr-langer-Dateiname-mit-Größe-und-Maß-2026.xml";
        let bytes = |text: &str| Input::Bytes(Arc::new(text.as_bytes().to_vec()), DocKind::Xml);
        let mut state = start(
            &ctx,
            ("a.xml".into(), bytes("<r a='1'/>")),
            (long.into(), bytes("<r a='2'/>")),
            Target {
                tab: egui::Id::unique("tab"),
                side: Side::Left,
                revision: 0,
            },
            None,
        );
        for _ in 0..500 {
            state.poll(&ctx);
            if matches!(state, State::Shown(_)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for width in [1280.0, 900.0] {
            let mut texts = Vec::new();
            for _ in 0..4 {
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 700.0));
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let font = egui::FontId::monospace(13.0);
                    let format = FormatOptions::default();
                    show(ui, &mut state, Lang::De, &format, false, &font, &mut true);
                });
                out.textures_delta.clear();
                texts = drawn_texts(out.shapes);
            }
            let bar: Vec<_> = texts.iter().filter(|(_, r)| r.top() < 60.0).collect();
            for part in [
                "Aus ein-sehr-langer-Dateiname-mit-Gr… übernehmen",
                "Alle übernehmen",
                "Vergleich schließen",
                "Verarbeitungsanweisungen ignorieren",
            ] {
                assert!(
                    bar.iter().any(|(t, _)| t == part),
                    "{width} {part}: {bar:?}"
                );
            }
            for (i, (text, rect)) in bar.iter().enumerate() {
                assert!(
                    rect.left() >= -1.0 && rect.right() <= width + 1.0,
                    "{width}: {text:?} leaves the window: {rect:?}"
                );
                for (other, o) in bar.iter().skip(i + 1) {
                    assert!(
                        !rect.shrink(1.0).intersects(o.shrink(1.0)),
                        "{width}: {text:?} overlaps {other:?}"
                    );
                }
            }
        }
    }

    /// One frame of what a merge draws: its dialog, or the merge view with the keys of the
    /// views it covers.
    fn merge_frame(
        ctx: &egui::Context,
        app: &mut App,
        width: f32,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        let input = egui::RawInput {
            events,
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 820.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            app.merge_window(ui.ctx());
            app.poll_merge();
            app.view_shortcuts(ui.ctx());
            app.merge_views(ui);
        });
        out.textures_delta.clear();
        drawn_texts(out.shapes)
    }

    /// Draws until nothing is being read or made.
    fn settle_merge(ctx: &egui::Context, app: &mut App) -> Vec<(String, egui::Rect)> {
        let mut calm = 0;
        for _ in 0..2000 {
            let texts = merge_frame(ctx, app, 1280.0, Vec::new());
            let busy = app.merge_loading.is_some()
                || app
                    .docs
                    .active()
                    .and_then(|o| o.merge.as_ref())
                    .is_some_and(|m| m.busy());
            calm = if busy { 0 } else { calm + 1 };
            if calm == 4 {
                return texts;
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        panic!("the merge did not settle");
    }

    fn click_in_merge(ctx: &egui::Context, app: &mut App, text: &str) {
        let texts = settle_merge(ctx, app);
        let found = texts.iter().find(|(t, _)| t == text);
        let pos = found
            .unwrap_or_else(|| panic!("no {text:?} in {texts:?}"))
            .1
            .center();
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        merge_frame(ctx, app, 1280.0, vec![egui::Event::PointerMoved(pos)]);
        merge_frame(ctx, app, 1280.0, vec![button(true)]);
        merge_frame(ctx, app, 1280.0, vec![button(false)]);
        settle_merge(ctx, app);
    }

    /// An app that merges three files with these contents, and the folder they are in.
    fn merging_app(name: &str, contents: [&str; 3]) -> (egui::Context, App, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("xml-atlas-merge-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files = ["basis.xml", "meine.xml", "andere.xml"].map(|n| dir.join(n));
        for (path, content) in files.iter().zip(contents) {
            std::fs::write(path, content).unwrap();
        }
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings::default();
        app.start_merge(&ctx, files.map(Some), None);
        settle_merge(&ctx, &mut app);
        (ctx, app, dir)
    }

    const MERGE_BASE: &str = "<r>\n  <name>Größe</name>\n  <port>1</port>\n</r>\n";
    const MERGE_MINE: &str =
        "\u{feff}<r>\r\n    <name>Länge</name>\r\n    <port>1</port>\r\n</r>\r\n";
    const MERGE_THEIRS: &str = "<r>\n  <name>Weite</name>\n  <port>2</port>\n  <maß/>\n</r>\n";

    fn result_bytes(app: &App) -> String {
        String::from_utf8(app.docs.active().unwrap().doc.src.to_vec()).unwrap()
    }

    fn view(app: &App) -> &merge_view::MergeView {
        app.docs.active().unwrap().merge.as_deref().unwrap()
    }

    /// Mine with theirs' changes that are no conflict, and `name` at the conflict.
    fn merged_with(name: &str) -> String {
        MERGE_MINE
            .replace("Länge", name)
            .replace("<port>1<", "<port>2<")
            .replace("</port>\r\n", "</port>\r\n    <maß/>\r\n")
    }

    /// DIFF-35 to DIFF-38, DIFF-24: the merge is a tab that cannot be changed or saved
    /// while a conflict is open; a choice makes the result again; Save result writes the
    /// output and never an input; the result is mine with theirs' parts.
    #[test]
    fn a_merge_is_resolved_and_saved() {
        let contents = [MERGE_BASE, MERGE_MINE, MERGE_THEIRS];
        let (ctx, mut app, dir) = merging_app("resolve", contents);
        assert_eq!(
            tab_name(app.docs.active().unwrap(), Lang::En).as_deref(),
            Some("Merge of meine.xml")
        );
        assert_eq!(result_bytes(&app), merged_with("Länge"));
        let texts = settle_merge(&ctx, &mut app);
        let has = |part: &str| texts.iter().any(|(t, _)| t.contains(part));
        for part in [
            "1 conflict left",
            "! /r/name/text(): changed by both",
            "+ /r/port/text(): changed by theirs",
            "+ /r/maß: changed by theirs",
            "Mine: meine.xml",
            "Theirs: andere.xml",
            "Result (read only until it is ready)",
        ] {
            assert!(has(part), "{part}: {texts:?}");
        }

        // Nothing changes the result or saves it while the conflict is open.
        let open = app.docs.active_mut().unwrap();
        assert!(open.read_only && open.doc.read_only());
        let typed = Edit::new(StepName::Typing).replace(0..0, " ");
        assert!(matches!(open.type_edit(typed), Err(EditError::ReadOnly)));
        app.format_document();
        app.compact_document();
        assert_eq!(result_bytes(&app), merged_with("Länge"));
        let out = dir.join("ergebnis.xml");
        assert!(!app.save_to(out.clone()) && !app.save());
        assert_eq!(
            app.message.as_deref(),
            Some("Cannot save the result: Resolve the conflict first (1 left)")
        );
        click_in_merge(&ctx, &mut app, "Save result");
        assert!(!out.exists());
        // Agents do not see the tab.
        let mut number = 7;
        let docs = crate::agent::WindowDocs {
            docs: &mut app.docs,
            next_id: &mut number,
            tree_attributes: false,
            references: None,
        };
        assert!(xml_atlas_mcp::Documents::ids(&docs).is_empty());

        // The next conflict, and the base's part under it.
        click_in_merge(&ctx, &mut app, ">");
        let texts = settle_merge(&ctx, &mut app);
        let has = |part: &str| texts.iter().any(|(t, _)| t.contains(part));
        assert!(has("Base: basis.xml") && has("Resolve with:"), "{texts:?}");
        click_in_merge(&ctx, &mut app, "Theirs");
        assert_eq!(result_bytes(&app), merged_with("Weite"));
        click_in_merge(&ctx, &mut app, "Base");
        assert_eq!(result_bytes(&app), merged_with("Größe"));
        let open = app.docs.active().unwrap();
        assert!(!open.read_only && !open.doc.read_only() && open.doc.is_modified());

        // The save dialog starts with mine; never over the base or theirs.
        let suggested = |app: &App| suggested_save(app.docs.active().unwrap());
        assert_eq!(suggested(&app), Some(dir.join("meine.xml")));
        for input in ["basis.xml", "andere.xml"] {
            assert!(!app.save_to(dir.join(input)));
            let said = app.message.clone().unwrap();
            assert!(said.contains("which stay as they are"), "{said}");
        }
        let output = Some(out.clone());
        app.docs
            .active_mut()
            .unwrap()
            .merge
            .as_mut()
            .unwrap()
            .output = output;
        click_in_merge(&ctx, &mut app, "Save result");
        assert_eq!(std::fs::read_to_string(&out).unwrap(), merged_with("Größe"));
        assert!(!app.docs.active().unwrap().doc.is_modified());

        // A choice changed after saving: not saved, and Save goes to the same file.
        click_in_merge(&ctx, &mut app, "Mine");
        let open = app.docs.active().unwrap();
        assert!(open.doc.is_modified() && open.doc.path.is_none());
        assert!(app.save());
        assert_eq!(std::fs::read_to_string(&out).unwrap(), merged_with("Länge"));
        for (name, content) in ["basis.xml", "meine.xml", "andere.xml"]
            .iter()
            .zip(contents)
        {
            assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), content);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-24, DIFF-38: the result may replace mine, also by another spelling of its
    /// path. A choice changed afterwards is made from mine as it was merged, and saved
    /// there again; a tab that had mine open is told that its file changed.
    #[test]
    fn the_result_may_replace_mine() {
        let contents = [MERGE_BASE, MERGE_MINE, MERGE_THEIRS];
        let (ctx, mut app, dir) = merging_app("over-mine", contents);
        let mine = dir.join("meine.xml");
        let merge_tab = app.docs.active().unwrap().id;
        app.loaded(mine.clone(), Document::open(&mine));
        let mine_tab = app.docs.active().unwrap().id;
        let at = |app: &App, id| app.docs.position(|o| o.id == id).unwrap();
        let i = at(&app, merge_tab);
        app.docs.select(i);

        click_in_merge(&ctx, &mut app, ">");
        click_in_merge(&ctx, &mut app, "Theirs");
        std::fs::create_dir(dir.join("sub")).unwrap();
        let other_spelling = dir.join("sub").join("..").join("meine.xml");
        assert!(app.save_to(other_spelling), "{:?}", app.message);
        assert_eq!(
            std::fs::read_to_string(&mine).unwrap(),
            merged_with("Weite")
        );

        click_in_merge(&ctx, &mut app, "Base");
        assert_eq!(result_bytes(&app), merged_with("Größe"));
        assert!(app.save());
        assert_eq!(
            std::fs::read_to_string(&mine).unwrap(),
            merged_with("Größe")
        );

        let old = app.docs.get_mut(at(&app, mine_tab)).unwrap();
        assert_eq!(old.doc.disk_change(), Some(DiskChange::Changed));
        assert_eq!(String::from_utf8_lossy(&old.doc.src), MERGE_MINE);
        for (name, content) in [("basis.xml", MERGE_BASE), ("andere.xml", MERGE_THEIRS)] {
            assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), content);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-37: an edit by hand fixes the choices, and undoing it frees them.
    #[test]
    fn a_hand_edit_fixes_the_choices() {
        let (ctx, mut app, dir) = merging_app("hand", [MERGE_BASE, MERGE_MINE, MERGE_THEIRS]);
        click_in_merge(&ctx, &mut app, ">");
        click_in_merge(&ctx, &mut app, "Theirs");
        let at = result_bytes(&app).find("Weite").unwrap();
        let typed = Edit::new(StepName::Typing).replace(at..at, "Sehr ");
        app.docs.active_mut().unwrap().type_edit(typed).unwrap();
        let by_hand = merged_with("Sehr Weite");
        click_in_merge(&ctx, &mut app, "Mine");
        assert_eq!(result_bytes(&app), by_hand);
        let texts = settle_merge(&ctx, &mut app);
        assert!(
            texts.iter().any(|(t, _)| t.contains("edited by hand")),
            "{texts:?}"
        );
        app.undo();
        assert_eq!(result_bytes(&app), merged_with("Weite"));
        // Nothing before the result as it was made can be undone.
        app.undo();
        assert_eq!(result_bytes(&app), merged_with("Weite"));
        click_in_merge(&ctx, &mut app, "Mine");
        assert_eq!(result_bytes(&app), merged_with("Länge"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-36, DIFF-38: F8 goes through the list; the arrows go to open conflicts only;
    /// closing asks, and its Save is refused while a conflict is open.
    #[test]
    fn a_merge_is_stepped_through_and_closing_asks() {
        let (ctx, mut app, dir) = merging_app("step", [MERGE_BASE, MERGE_MINE, MERGE_THEIRS]);
        let key = |pressed| egui::Event::Key {
            key: Key::F8,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for want in [0, 1, 2, 0] {
            merge_frame(&ctx, &mut app, 1280.0, vec![key(true)]);
            merge_frame(&ctx, &mut app, 1280.0, vec![key(false)]);
            assert_eq!(view(&app).selected, Some(want));
        }
        click_in_merge(&ctx, &mut app, ">");
        assert_eq!(
            view(&app).selected,
            Some(0),
            "the one conflict, round again"
        );

        let id = app.docs.active().unwrap().id;
        app.request(&ctx, Action::Close(id));
        assert!(app.confirm.is_some());
        assert!(!app.save());
        assert_eq!(app.docs.iter().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-36: base, mine and theirs are all shown; no whole document is highlighted;
    /// choosing an entry highlights its part in each text that has it and in the result.
    #[test]
    fn three_files_are_shown_and_an_entry_is_highlighted_in_each() {
        let (ctx, mut app, dir) = merging_app("panes", [MERGE_BASE, MERGE_MINE, MERGE_THEIRS]);
        let texts = settle_merge(&ctx, &mut app);
        let left = |name: &str| {
            let found = texts.iter().find(|(t, _)| t == name);
            found
                .unwrap_or_else(|| panic!("{name}: {texts:?}"))
                .1
                .left()
        };
        assert!(left("Base: basis.xml") < left("Mine: meine.xml"));
        assert!(left("Mine: meine.xml") < left("Theirs: andere.xml"));
        // The base's own words are on screen before anything is chosen.
        assert!(texts.iter().any(|(t, _)| t.contains("Größe")), "{texts:?}");
        let highlighted = |app: &App| {
            let open = app.docs.active().unwrap();
            let sides = &open.merge.as_ref().unwrap().sides;
            let text = |o: &Open| {
                assert!(o.selected.is_none(), "a whole element is highlighted");
                o.mark.clone().map(|m| {
                    String::from_utf8_lossy(&o.doc.src[m.start as usize..m.end as usize])
                        .into_owned()
                })
            };
            let side = |k: usize| text(sides[k].as_ref().unwrap());
            [side(0), side(1), side(2), text(open)]
        };
        assert_eq!(highlighted(&app), [None, None, None, None]);
        let all = |parts: [&str; 4]| parts.map(|p| Some(p.to_owned()));
        click_in_merge(&ctx, &mut app, ">");
        assert_eq!(highlighted(&app), all(["Größe", "Länge", "Weite", "Länge"]));
        // The choices stand in the order of the panes.
        let shown = settle_merge(&ctx, &mut app);
        let at = |name: &str| {
            let found = shown.iter().find(|(t, _)| t == name);
            found
                .unwrap_or_else(|| panic!("{name}: {shown:?}"))
                .1
                .left()
        };
        assert!(
            at("Base") < at("Mine") && at("Mine") < at("Theirs"),
            "{shown:?}"
        );
        // After a choice the result is new, and shows the same entry.
        click_in_merge(&ctx, &mut app, "Theirs");
        assert_eq!(highlighted(&app), all(["Größe", "Länge", "Weite", "Weite"]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-35: a file chosen in the system's dialog, which is waited for on a thread, is
    /// shown in its row; while the dialog is open the merge cannot be started, and what it
    /// gives after Cancel is dropped.
    #[test]
    fn a_chosen_file_is_shown_in_its_row() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings::default();
        app.ask_for_merge();
        let (tx, rx) = channel();
        app.merge_picking = Some((0, rx));
        let mut texts = Vec::new();
        for _ in 0..4 {
            texts = merge_frame(&ctx, &mut app, 1280.0, Vec::new());
        }
        let shows = |texts: &[(String, egui::Rect)], part: &str| {
            texts.iter().any(|(t, _)| t.contains(part))
        };
        assert!(!shows(&texts, "Grundlage"), "{texts:?}");
        tx.send(Some(PathBuf::from("/tmp/Grundlage.xml"))).unwrap();
        for _ in 0..4 {
            texts = merge_frame(&ctx, &mut app, 1280.0, Vec::new());
        }
        assert!(shows(&texts, "Grundlage.xml"), "{texts:?}");
        assert!(app.merge_picking.is_none());
    }

    /// DIFF-35, DIFF-41: without a base the window that asks for the files starts a merge of
    /// two; every difference is open, two files are shown, the rest can be resolved at
    /// once, and a single choice still changed.
    #[test]
    fn two_files_are_merged_without_a_base() {
        let contents = [MERGE_BASE, MERGE_MINE, MERGE_THEIRS];
        let (ctx, mut app, dir) = merging_app("two", contents);

        // A base that was chosen is taken out again; two files are enough to start.
        let files = [None, Some("meine.xml"), Some("andere.xml")];
        app.merge_dialog = Some(MergeDialog::new(files.map(|n| n.map(|n| dir.join(n)))));
        let texts = settle_merge(&ctx, &mut app);
        assert!(
            texts.iter().any(|(t, _)| t == "No file chosen (optional)"),
            "{texts:?}"
        );
        click_in_merge(&ctx, &mut app, "Merge");
        assert!(app.merge_dialog.is_none());
        let texts = settle_merge(&ctx, &mut app);
        let has = |part: &str| texts.iter().any(|(t, _)| t.contains(part));
        for part in [
            "3 conflicts left",
            "! /r/name/text(): mine and theirs differ",
            "! /r/port/text(): mine and theirs differ",
            "! /r/maß: only in theirs",
            "Mine: meine.xml",
            "Theirs: andere.xml",
        ] {
            assert!(has(part), "{part}: {texts:?}");
        }
        assert!(!has("Base: "), "{texts:?}");
        assert!(view(&app).two_way() && view(&app).sides[0].is_none());
        assert_eq!(result_bytes(&app), MERGE_MINE);
        assert!(app.docs.active().unwrap().doc.read_only());
        assert!(!app.save_to(dir.join("ergebnis.xml")));

        // One by hand, the rest at once: the one chosen stays.
        click_in_merge(&ctx, &mut app, ">");
        let shown = settle_merge(&ctx, &mut app);
        assert!(!shown.iter().any(|(t, _)| t == "Base"), "{shown:?}");
        click_in_merge(&ctx, &mut app, "Mine");
        click_in_merge(&ctx, &mut app, "All theirs");
        assert_eq!(view(&app).unresolved(), 0);
        let expected = merged_with("Länge");
        assert_eq!(result_bytes(&app), expected);
        click_in_merge(&ctx, &mut app, "Theirs");
        assert_eq!(result_bytes(&app), merged_with("Weite"));

        // Theirs is not saved over.
        assert!(!app.save_to(dir.join("andere.xml")));
        let out = dir.join("ergebnis.xml");
        assert!(app.save_to(out.clone()));
        assert_eq!(std::fs::read_to_string(out).unwrap(), merged_with("Weite"));
        assert_eq!(
            std::fs::read_to_string(dir.join("meine.xml")).unwrap(),
            MERGE_MINE
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-35: the paths can be typed and corrected. Spaces around one are not part of
    /// it; a wrong one brings the window back with what was typed; Enter starts the merge.
    #[test]
    fn paths_are_typed_and_corrected() {
        let (ctx, mut app, dir) = merging_app("typed", ["<r/>", "<r><a/></r>", "<r><b/></r>"]);
        let tabs = app.docs.iter().count();
        app.merge_dialog = Some(MergeDialog::default());
        let type_into = |ctx: &egui::Context, app: &mut App, field: &str, text: &str| {
            click_in_merge(ctx, app, field);
            merge_frame(ctx, app, 1280.0, vec![egui::Event::Text(text.to_owned())]);
        };
        let wrong = dir.join("meinä.xml").display().to_string();
        type_into(&ctx, &mut app, "No file chosen", &format!("  {wrong} "));
        // Mine's field is not empty any more: the one left with the hint is theirs.
        let theirs = dir.join("andere.xml").display().to_string();
        type_into(&ctx, &mut app, "No file chosen", &theirs);
        click_in_merge(&ctx, &mut app, "Merge");
        assert_eq!(app.docs.iter().count(), tabs);
        let dialog = app.merge_dialog.as_ref().expect("the window is back");
        assert_eq!(dialog.files[1].text, wrong);
        assert_eq!(dialog.files[2].text, theirs);
        assert!(dialog.error.as_deref().unwrap().contains("meinä.xml"));

        // The name is corrected where it stands, and Enter starts.
        let shown = settle_merge(&ctx, &mut app);
        // A long path runs out of its field, so the click is just right of the button, in
        // the field however long the temporary folder's name is.
        let found = shown
            .iter()
            .find(|(t, _)| t == "Mine…")
            .expect("the button");
        let inside = egui::pos2(found.1.right() + 80.0, found.1.center().y);
        let button = |pressed| egui::Event::PointerButton {
            pos: inside,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        merge_frame(
            &ctx,
            &mut app,
            1280.0,
            vec![egui::Event::PointerMoved(inside)],
        );
        merge_frame(&ctx, &mut app, 1280.0, vec![button(true)]);
        merge_frame(&ctx, &mut app, 1280.0, vec![button(false)]);
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        merge_frame(&ctx, &mut app, 1280.0, vec![key(Key::End)]);
        for _ in 0.."ä.xml".chars().count() {
            merge_frame(&ctx, &mut app, 1280.0, vec![key(Key::Backspace)]);
        }
        let rest = egui::Event::Text("e.xml".to_owned());
        merge_frame(&ctx, &mut app, 1280.0, vec![rest]);
        assert!(app.merge_dialog.as_ref().unwrap().error.is_none());
        merge_frame(&ctx, &mut app, 1280.0, vec![key(Key::Enter)]);
        settle_merge(&ctx, &mut app);
        assert!(app.merge_dialog.is_none(), "{:?}", app.message);
        assert_eq!(app.docs.iter().count(), tabs + 1);
        assert_eq!(view(&app).name(1), "meine.xml");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A field gives back the very path it was filled with until its text is changed.
    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_unicode_survives_its_field() {
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/\xff.xml ".to_vec()));
        let mut field = PathField::default();
        field.set(path.clone());
        assert_eq!(field.path(), Some(path));
        field.text = " \t ".into();
        assert_eq!(field.path(), None);
    }

    /// A merge tool's window for files with these contents, as `xml-atlas --merge` starts
    /// it, and the folder they are in. The output holds what git leaves there.
    fn merge_tool_app(
        name: &str,
        contents: [&str; 3],
    ) -> (egui::Context, App, PathBuf, crate::command_line::Saved) {
        let dir =
            std::env::temp_dir().join(format!("xml-atlas-tool-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files = ["basis.xml", "meine.xml", "andere.xml"].map(|n| dir.join(n));
        for (path, content) in files.iter().zip(contents) {
            std::fs::write(path, content).unwrap();
        }
        std::fs::write(dir.join("Maße.xml"), "<<<<<<< HEAD\n<r/>\n>>>>>>> other\n").unwrap();
        let mut args = vec![std::ffi::OsString::from("--merge")];
        args.extend(files.map(Into::into));
        args.extend(["-o".into(), dir.join("Maße.xml").into()]);
        let Ok(crate::command_line::Start::Merge(tool)) = crate::command_line::parse(args) else {
            panic!("no merge");
        };
        let saved = tool.saved.clone();
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Nix);
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings::default();
        app.run_merge_tool(&ctx, tool);
        settle_merge(&ctx, &mut app);
        (ctx, app, dir, saved)
    }

    /// DIFF-38, DIFF-39: Save result writes the output the command line named, with no
    /// dialog, and only a result saved there counts as saved.
    #[test]
    fn a_merge_tool_counts_only_a_result_saved_to_its_output() {
        let contents = [MERGE_BASE, MERGE_MINE, MERGE_THEIRS];
        let (ctx, mut app, dir, saved) = merge_tool_app("save", contents);
        let out = dir.join("Maße.xml");
        let markers = std::fs::read_to_string(&out).unwrap();
        assert_eq!(
            suggested_save(app.docs.active().unwrap()),
            Some(out.clone())
        );
        // With the conflict open nothing is written.
        assert!(!app.save());
        assert!(!saved.get());
        assert_eq!(std::fs::read_to_string(&out).unwrap(), markers);

        click_in_merge(&ctx, &mut app, ">");
        click_in_merge(&ctx, &mut app, "Theirs");
        // Saved elsewhere: git's file is as it was, so the merge is not done.
        let merge_tab = app.docs.active().unwrap().id;
        let elsewhere = dir.join("woanders.xml");
        app.new_document();
        assert!(app.save_to(elsewhere.clone()));
        // Another document written over the output is not the merge's result either.
        assert!(app.save_to(out.clone()));
        assert!(!saved.get());
        let i = app.docs.position(|o| o.id == merge_tab).unwrap();
        app.docs.select(i);

        click_in_merge(&ctx, &mut app, "Save result");
        assert!(saved.get(), "{:?}", app.message);
        assert_eq!(std::fs::read_to_string(&out).unwrap(), merged_with("Weite"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-34: where git has no base it gives an empty file, and the two others are
    /// merged without one.
    #[test]
    fn a_merge_tool_without_a_base_merges_two_files() {
        let (ctx, mut app, dir, saved) = merge_tool_app("added", ["", MERGE_MINE, MERGE_THEIRS]);
        assert!(view(&app).two_way(), "{:?}", app.message);
        click_in_merge(&ctx, &mut app, "All mine");
        click_in_merge(&ctx, &mut app, "Save result");
        assert!(saved.get());
        assert_eq!(
            std::fs::read_to_string(dir.join("Maße.xml")).unwrap(),
            MERGE_MINE
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-35, DIFF-39: files that cannot be merged bring up the window with their paths,
    /// and a merge started from there still has the output. Cancelled, it is gone: a
    /// merge asked for later writes nowhere unasked.
    #[test]
    fn a_merge_tool_keeps_its_output_over_a_refusal() {
        let contents = [MERGE_BASE, "<r>", MERGE_THEIRS];
        let (ctx, mut app, dir, saved) = merge_tool_app("refused", contents);
        assert!(app.docs.is_empty() && !saved.get());
        std::fs::write(dir.join("meine.xml"), MERGE_MINE).unwrap();
        click_in_merge(&ctx, &mut app, "Merge");
        assert_eq!(view(&app).output, Some(dir.join("Maße.xml")));

        let (ctx, mut app, other, _) = merge_tool_app("cancelled", contents);
        click_in_merge(&ctx, &mut app, "Cancel");
        app.ask_for_merge();
        assert_eq!(app.merge_dialog.as_ref().unwrap().output, None);
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    /// DIFF-39: a merge tool's window leaves the agents to the window that is open
    /// already, and does not look for a newer version by itself.
    #[test]
    fn a_merge_tool_window_stays_out_of_the_way() {
        let contents = [MERGE_BASE, MERGE_MINE, MERGE_THEIRS];
        let (ctx, mut app, dir, _) = merge_tool_app("quiet", contents);
        app.settings.agents = true;
        app.settings.update_check = true;
        app.settings.update_last = None;
        app.serve_agents(&ctx);
        app.check_for_updates(&ctx);
        assert!(app.agent.is_none());
        // The setting is the user's and stays.
        assert!(app.settings.agents);
        assert!(!app.updates.running() && app.settings.update_last.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-32, DIFF-35: files that cannot be merged open no tab and say why; the window
    /// that asks for them waits for mine and theirs.
    #[test]
    fn what_cannot_be_merged_says_why() {
        let contents = [MERGE_BASE, MERGE_MINE, "<r><a></r>"];
        let (ctx, mut app, dir) = merging_app("refused", contents);
        assert!(app.docs.is_empty());
        assert_eq!(
            app.message.as_deref(),
            Some("Cannot merge: The theirs document is not well-formed")
        );
        let missing = dir.join("fehlt.xml");
        let files = [missing, dir.join("meine.xml"), dir.join("andere.xml")];
        app.start_merge(&ctx, files.map(Some), None);
        settle_merge(&ctx, &mut app);
        let said = app.message.clone().unwrap();
        assert!(said.starts_with("Cannot merge: ") && said.contains("fehlt.xml"));
        assert!(app.docs.is_empty());

        // The window is back with the paths and says why.
        let texts = settle_merge(&ctx, &mut app);
        let shows = |part: &str| texts.iter().any(|(t, _)| t.contains(part));
        assert!(shows("Cannot merge: ") && shows("andere.xml"), "{texts:?}");
        click_in_merge(&ctx, &mut app, "Cancel");
        assert!(app.merge_dialog.is_none());

        app.ask_for_merge();
        click_in_merge(&ctx, &mut app, "Merge");
        assert!(app.merge_dialog.is_some() && app.merge_loading.is_none());
        click_in_merge(&ctx, &mut app, "Cancel");
        assert!(app.merge_dialog.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// LANG-15, DIFF-41: in German the bar of a merge of two files, which has the two
    /// buttons for all conflicts, stays in the window at 900 wide.
    #[test]
    fn the_two_file_bar_in_german_stays_in_the_window() {
        let contents = ["<r/>", "<r><meins/></r>", "<r><deins/></r>"];
        let (ctx, mut app, dir) = merging_app("german-two", contents);
        app.settings.language = crate::lang::LanguageChoice::German;
        let [_, mine, theirs] = ["basis.xml", "meine.xml", "andere.xml"].map(|n| dir.join(n));
        app.start_merge(&ctx, [None, Some(mine), Some(theirs)], None);
        settle_merge(&ctx, &mut app);
        let mut texts = Vec::new();
        for _ in 0..5 {
            texts = merge_frame(&ctx, &mut app, 900.0, Vec::new());
        }
        for part in ["Ergebnis speichern", "Alle: meine", "Alle: andere"] {
            let found = texts.iter().find(|(t, _)| t == part);
            let (_, rect) = found.unwrap_or_else(|| panic!("{part}: {texts:?}"));
            assert!(rect.right() <= 900.0, "{part}: {rect:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// LANG-15: in German, with the conflict that has the most choices, the bar and the
    /// window that asks for the files cut nothing off, at 1280 and 900 wide.
    #[test]
    fn the_merge_view_in_german_stays_in_the_window() {
        let contents = ["<r><a/></r>", "<r><a/><meins/></r>", "<r><a/><deins/></r>"];
        let (ctx, mut app, dir) = merging_app("german", contents);
        app.settings.language = crate::lang::LanguageChoice::German;
        click_in_merge(&ctx, &mut app, ">");
        for width in [1280.0, 900.0] {
            let mut texts = Vec::new();
            for _ in 0..5 {
                texts = merge_frame(&ctx, &mut app, width, Vec::new());
            }
            let bar: Vec<_> = texts.iter().filter(|(_, r)| r.top() < 70.0).collect();
            for part in [
                "Noch 1 Konflikt",
                "Ergebnis speichern",
                "Lösen mit:",
                "Beide, meine zuerst",
                "Beide, andere zuerst",
            ] {
                assert!(
                    bar.iter().any(|(t, _)| t == part),
                    "{width} {part}: {bar:?}"
                );
            }
            for (i, (text, rect)) in bar.iter().enumerate() {
                assert!(
                    rect.left() >= -1.0 && rect.right() <= width + 1.0,
                    "{width}: {text:?} leaves the window: {rect:?}"
                );
                for (other, o) in bar.iter().skip(i + 1) {
                    assert!(
                        !rect.shrink(1.0).intersects(o.shrink(1.0)),
                        "{width}: {text:?} overlaps {other:?}"
                    );
                }
            }
        }
        app.ask_for_merge();
        let mut texts = Vec::new();
        for _ in 0..5 {
            texts = merge_frame(&ctx, &mut app, 900.0, Vec::new());
        }
        for part in ["Basis…", "Meine…", "Andere…", "Zusammenführen", "Abbrechen"] {
            let found = texts.iter().find(|(t, _)| t == part);
            let rect = found.unwrap_or_else(|| panic!("{part}: {texts:?}")).1;
            assert!(rect.left() >= 0.0 && rect.right() <= 900.0, "{part}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An app with two tabs: `Größe.xml`, with non-ASCII text, a byte order mark and CRLF,
    /// and `b.xml`, laid out otherwise and differing from it in one attribute. The first is
    /// shown.
    fn two_tabs() -> (egui::Context, App, egui::Id, egui::Id) {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings = Settings::default();
        let dir = std::env::temp_dir();
        for (name, src) in [
            (
                "Größe.xml",
                "\u{feff}<r a=\"1\">\r\n  <t>Größe</t>\r\n</r>\r\n",
            ),
            ("b.xml", "<r a='2'><t>Größe</t></r>"),
        ] {
            let mut doc = Document::from_bytes(src.as_bytes().to_vec());
            doc.path = Some(dir.join(name));
            app.add_document(doc);
        }
        let ids: Vec<_> = app.docs.iter().map(|o| o.id).collect();
        app.docs.select(0);
        (ctx, app, ids[0], ids[1])
    }

    /// One frame of the menu, the toolbar, the tabs and a comparison's view, with their
    /// keys, and `modifiers` held down; without the rest of the window, which would write
    /// the settings. The texts it drew, with where they are.
    fn tabs_frame(
        ctx: &egui::Context,
        app: &mut App,
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
    ) -> Vec<(String, egui::Rect)> {
        // Held keys come as an event of their own, before the others.
        let events = std::iter::once(egui::Event::ModifiersChanged(modifiers))
            .chain(events)
            .collect();
        let input = egui::RawInput {
            events,
            focused: true,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::Panel::top("menu").show(ui, |ui| app.menu(ui));
            egui::Panel::top("toolbar").show(ui, |ui| app.toolbar(ui));
            egui::Panel::top("tabs").show(ui, |ui| app.tab_bar(ui));
            app.tab_shortcuts(ui.ctx());
            app.view_shortcuts(ui.ctx());
            app.compare_views(ui);
        });
        out.textures_delta.clear();
        drawn_texts(out.shapes)
    }

    /// Clicks the last text drawn that is `text`, with `button` and `modifiers` held.
    fn click_in_tabs(
        ctx: &egui::Context,
        app: &mut App,
        text: &str,
        button: egui::PointerButton,
        modifiers: egui::Modifiers,
    ) {
        let texts = tabs_frame(ctx, app, Vec::new(), modifiers);
        let found = texts.iter().rev().find(|(t, _)| t == text);
        let pos = found
            .unwrap_or_else(|| panic!("no {text:?} in {texts:?}"))
            .1
            .center();
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        };
        tabs_frame(ctx, app, vec![egui::Event::PointerMoved(pos)], modifiers);
        tabs_frame(ctx, app, vec![press(true)], modifiers);
        tabs_frame(ctx, app, vec![press(false)], modifiers);
    }

    /// The comparison of two tabs shown, once it has compared both tabs as they are now.
    fn settled_pair(ctx: &egui::Context, app: &mut App) -> Vec<(String, egui::Rect)> {
        use crate::compare_view::State;
        let mut calm = 0;
        for _ in 0..1000 {
            let texts = tabs_frame(ctx, app, Vec::new(), egui::Modifiers::NONE);
            let revision = |id| {
                app.docs
                    .iter()
                    .find(|o| o.id == id)
                    .map(|o| o.doc.revision())
            };
            let current = match app.docs.active().and_then(|o| o.pair.as_deref()) {
                Some(State::Shown(c)) => [Some(c.target), c.also]
                    .into_iter()
                    .flatten()
                    .all(|t| revision(t.tab) == Some(t.revision)),
                _ => false,
            };
            let busy = texts.iter().any(|(t, _)| t == "Comparing again…");
            calm = if current && !busy { calm + 1 } else { 0 };
            if calm == 3 {
                return texts;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the comparison did not settle");
    }

    fn pair(app: &App) -> &crate::compare_view::Compare {
        match app.docs.active().and_then(|o| o.pair.as_deref()) {
            Some(crate::compare_view::State::Shown(c)) => c,
            _ => panic!("no comparison of two tabs shown"),
        }
    }

    /// DIFF-42 to DIFF-44: Ctrl+click on a second tab chooses it, the toolbar's button is on
    /// then, and Ctrl+Shift+M compares the two in a tab of its own; both documents keep
    /// their tabs, and an edit in either compares again.
    #[test]
    fn two_chosen_tabs_compare_in_a_tab_of_their_own() {
        let (ctx, mut app, a, b) = two_tabs();
        tabs_frame(&ctx, &mut app, Vec::new(), egui::Modifiers::NONE);
        assert_eq!(
            app.why_not_compare_tabs(),
            Some(app.lang().why_choose_two_tabs())
        );
        click_in_tabs(
            &ctx,
            &mut app,
            "b.xml",
            egui::PointerButton::Primary,
            egui::Modifiers::COMMAND,
        );
        assert_eq!(app.chosen, Some(b), "Ctrl+click chooses the tab");
        assert_eq!(
            app.docs.active().map(|o| o.id),
            Some(a),
            "the active tab stays"
        );
        assert_eq!(app.why_not_compare_tabs(), None);

        let key = egui::Event::Key {
            key: Key::M,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        };
        tabs_frame(
            &ctx,
            &mut app,
            vec![key],
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        );
        let texts = settled_pair(&ctx, &mut app);
        assert_eq!(app.docs.len(), 3, "both documents keep their tabs");
        assert_eq!(app.chosen, None);
        let active = app.docs.active().unwrap();
        assert_eq!(
            tab_name(active, Lang::En).as_deref(),
            Some("Größe.xml ↔ b.xml")
        );
        assert!(
            texts.iter().any(|(t, _)| t == "Größe.xml ↔ b.xml"),
            "{texts:?}"
        );
        assert_eq!(pair(&app).result.differences.len(), 1);

        // An edit in the right tab compares again: now the two are the same.
        let right = app.docs.position(|o| o.id == b).unwrap();
        let open = app.docs.get_mut(right).unwrap();
        let root = xml_atlas_engine::command::resolve(&open.doc, "/r").unwrap();
        let edit = xml_atlas_engine::command::set_attribute(&open.doc, root, "a", "1").unwrap();
        open.edit(|doc| doc.apply(edit).map(|()| true)).unwrap();
        settled_pair(&ctx, &mut app);
        assert_eq!(
            pair(&app).result.differences.len(),
            0,
            "the right tab was followed"
        );
        // And in the left one: a difference again.
        let left = app.docs.position(|o| o.id == a).unwrap();
        let open = app.docs.get_mut(left).unwrap();
        let root = xml_atlas_engine::command::resolve(&open.doc, "/r").unwrap();
        let edit = xml_atlas_engine::command::set_attribute(&open.doc, root, "a", "Größe").unwrap();
        open.edit(|doc| doc.apply(edit).map(|()| true)).unwrap();
        settled_pair(&ctx, &mut app);
        assert_eq!(
            pair(&app).result.differences.len(),
            1,
            "the left tab was followed"
        );
    }

    /// DIFF-43: the tab's right-click menu compares with another tab, with no Ctrl+click;
    /// asking again for the same two goes to the comparison that is there; closing one of the
    /// two closes it.
    #[test]
    fn the_tab_menu_compares_and_a_closed_tab_closes_the_comparison() {
        let (ctx, mut app, a, b) = two_tabs();
        click_in_tabs(
            &ctx,
            &mut app,
            "Größe.xml",
            egui::PointerButton::Secondary,
            egui::Modifiers::NONE,
        );
        click_in_tabs(
            &ctx,
            &mut app,
            "Compare with",
            egui::PointerButton::Primary,
            egui::Modifiers::NONE,
        );
        click_in_tabs(
            &ctx,
            &mut app,
            "b.xml",
            egui::PointerButton::Primary,
            egui::Modifiers::NONE,
        );
        settled_pair(&ctx, &mut app);
        assert_eq!(app.docs.len(), 3);
        let comparison = app.docs.active().unwrap().id;
        assert_eq!(pair(&app).tabs().collect::<Vec<_>>(), vec![a, b]);

        // The same two again, the other way round, from the menu: no second comparison.
        app.docs.select(1);
        app.chosen = Some(a);
        click_in_tabs(
            &ctx,
            &mut app,
            "Tools",
            egui::PointerButton::Primary,
            egui::Modifiers::NONE,
        );
        click_in_tabs(
            &ctx,
            &mut app,
            "Compare tabs",
            egui::PointerButton::Primary,
            egui::Modifiers::NONE,
        );
        assert_eq!(app.docs.len(), 3);
        assert_eq!(app.docs.active().map(|o| o.id), Some(comparison));

        app.request(&ctx, Action::Close(b));
        assert_eq!(app.docs.len(), 1, "the comparison closed with its tab");
        assert_eq!(app.docs.active().map(|o| o.id), Some(a));
    }

    /// DIFF-43, DIFF-44: a comparison has no document of its own. It cannot be chosen or
    /// compared, the document's commands are off in it, saving does nothing, and agents do
    /// not see it. A take into the left tab leaves the right one as it was.
    #[test]
    fn a_comparison_tab_is_no_document() {
        let (ctx, mut app, a, b) = two_tabs();
        app.compare_tabs(&ctx, a, b);
        settled_pair(&ctx, &mut app);
        let comparison = app.docs.active().unwrap().id;
        assert!(app.in_comparison_tab());
        assert_eq!(
            app.needs_document(),
            Some(app.lang().why_no_document_here())
        );
        assert_eq!(
            app.why_not_compare_tabs(),
            Some(app.lang().why_not_comparable_tab())
        );
        assert!(!app.save());
        assert!(!app.save_as());
        app.docs.select(0);
        app.choose_tab(comparison);
        assert_eq!(app.chosen, None, "a comparison is not chosen");
        let mut next_id = app.next_id;
        let docs = crate::agent::WindowDocs {
            docs: &mut app.docs,
            next_id: &mut next_id,
            tree_attributes: true,
            references: None,
        };
        use xml_atlas_mcp::Documents;
        assert_eq!(docs.ids().len(), 2, "agents see the two documents only");

        let i = app.docs.position(|o| o.id == comparison).unwrap();
        app.docs.select(i);
        let right_before = app.docs.get(1).unwrap().doc.src.clone();
        let c = match app.docs.get_mut(i).and_then(|o| o.pair.as_deref_mut()) {
            Some(crate::compare_view::State::Shown(c)) => c,
            _ => panic!("not shown"),
        };
        c.select(0);
        app.take_difference(false, Side::Left);
        let left = &app.docs.get(0).unwrap().doc;
        assert!(left.is_modified(), "the take went into the left tab");
        assert_eq!(
            app.docs.get(1).unwrap().doc.src,
            right_before,
            "the right tab is as it was"
        );
        assert!(String::from_utf8_lossy(&left.src).starts_with("\u{feff}<r a=\"2\">\r\n"));
    }

    /// Two merge tabs keep their sides apart: each side has ids of its own, under which egui
    /// keeps its tree's scrolling, so scrolling one does not scroll the other.
    #[test]
    fn two_merges_have_sides_of_their_own() {
        let contents = [MERGE_BASE, MERGE_MINE, MERGE_THEIRS];
        let (ctx, mut app, dir) = merging_app("own-ids", contents);
        let files = ["basis.xml", "meine.xml", "andere.xml"].map(|n| Some(dir.join(n)));
        app.start_merge(&ctx, files, None);
        settle_merge(&ctx, &mut app);
        let ids = |app: &App, i: usize| -> Vec<egui::Id> {
            let merge = app.docs.get(i).unwrap().merge.as_deref().unwrap();
            merge.sides.iter().flatten().map(|o| o.id).collect()
        };
        assert_eq!(app.docs.len(), 2);
        let (first, second) = (ids(&app, 0), ids(&app, 1));
        assert_eq!(first.len(), 3);
        assert!(
            first.iter().all(|id| !second.contains(id)),
            "{first:?} {second:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// DIFF-44: the status bar of a comparison of two tabs names the two, and says nothing of
    /// the empty document the tab holds in place of one: no size, lines or schema.
    #[test]
    fn a_comparison_tab_has_no_file_in_the_status_bar() {
        let (ctx, mut app, a, b) = two_tabs();
        app.compare_tabs(&ctx, a, b);
        settled_pair(&ctx, &mut app);
        let mut texts = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 300.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Panel::bottom("status").show(ui, |ui| app.status_bar(ui));
            });
            out.textures_delta.clear();
            texts = drawn_texts(out.shapes);
        }
        let all: String = texts.into_iter().map(|(t, _)| t).collect();
        assert!(all.contains("Größe.xml ↔ b.xml"), "{all}");
        for absent in ["MiB", "line", "element", "schema"] {
            assert!(!all.contains(absent), "{absent}: {all}");
        }
    }

    /// DIFF-45: a comparison of two tabs takes both ways. *Take from Größe.xml* changes the
    /// right tab only, as one undo step there, which its own Undo takes back; *Take all from
    /// b.xml* changes the left one. Each side is named by its tab alone, and nothing is
    /// written to disk.
    #[test]
    fn two_tabs_take_both_ways() {
        let (ctx, mut app, a, b) = two_tabs();
        let bytes = |app: &App, id| {
            app.docs
                .iter()
                .find(|o| o.id == id)
                .unwrap()
                .doc
                .src
                .to_vec()
        };
        let (left_before, right_before) = (bytes(&app, a), bytes(&app, b));
        app.compare_tabs(&ctx, a, b);
        let texts = settled_pair(&ctx, &mut app);
        let has = |t: &str| texts.iter().any(|(x, _)| x == t);
        for label in [
            "Take from b.xml",
            "Take all from b.xml",
            "Take from Größe.xml",
            "Take all from Größe.xml",
            "Größe.xml",
            "b.xml",
        ] {
            assert!(has(label), "{label}: {texts:?}");
        }
        assert!(
            !texts
                .iter()
                .any(|(t, _)| t.contains("(this document)") || t.contains("(only read)"))
        );

        pair_mut(&mut app).select(0);
        click_in_tabs(
            &ctx,
            &mut app,
            "Take from Größe.xml",
            egui::PointerButton::Primary,
            egui::Modifiers::NONE,
        );
        settled_pair(&ctx, &mut app);
        assert_eq!(bytes(&app, a), left_before, "the left tab is as it was");
        assert_eq!(
            bytes(&app, b),
            b"<r a='1'><t>Gr\xc3\xb6\xc3\x9fe</t></r>".to_vec()
        );
        assert_eq!(pair(&app).result.differences.len(), 0);
        let right = app.docs.position(|o| o.id == b).unwrap();
        assert!(app.docs.get(right).unwrap().doc.is_modified());

        // Undo in the right tab takes it back, and the comparison follows.
        let comparison = app.docs.active_index();
        app.docs.select(right);
        app.undo();
        assert_eq!(bytes(&app, b), right_before);
        app.docs.select(comparison);
        settled_pair(&ctx, &mut app);
        assert_eq!(pair(&app).result.differences.len(), 1);

        click_in_tabs(
            &ctx,
            &mut app,
            "Take all from b.xml",
            egui::PointerButton::Primary,
            egui::Modifiers::NONE,
        );
        settled_pair(&ctx, &mut app);
        assert_eq!(bytes(&app, b), right_before, "the right tab is as it was");
        assert_eq!(
            String::from_utf8(bytes(&app, a)).unwrap(),
            "\u{feff}<r a=\"2\">\r\n  <t>Größe</t>\r\n</r>\r\n",
            "every other byte of the left tab as it was"
        );
        assert_eq!(pair(&app).result.differences.len(), 0);
        let left = app.docs.position(|o| o.id == a).unwrap();
        assert!(
            app.docs.get(left).unwrap().doc.is_modified(),
            "not saved: only the tab changed"
        );
    }

    fn pair_mut(app: &mut App) -> &mut crate::compare_view::Compare {
        match app.docs.active_mut().and_then(|o| o.pair.as_deref_mut()) {
            Some(crate::compare_view::State::Shown(c)) => c,
            _ => panic!("no comparison of two tabs shown"),
        }
    }

    /// WIN-9, WIN-10: a chosen theme file is shown, its first line left out is on the status
    /// bar, a changed file is shown again once read, and a gone one gives XML Atlas.
    #[test]
    fn a_theme_file_is_shown_and_followed() {
        use crate::theme::Theme;
        let dir = std::env::temp_dir().join(format!("xml-atlas-app-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Größe.toml");
        std::fs::write(
            &file,
            "[light]\r\ntag = \"#123456\"\r\ncomment = \"nonsense\"\r\n",
        )
        .unwrap();
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.theme_files = crate::theme_files::ThemeFiles::new(Some(dir.clone()));
        app.settings.style = Style::File("Größe.toml".into());
        let tag = |ctx: &egui::Context| {
            ctx.set_theme(egui::ThemePreference::Light);
            let mut tag = None;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                tag = Some(crate::theme::current(ui).syntax.tag)
            });
            out.textures_delta.clear();
            tag.unwrap()
        };
        app.install_style(&ctx);
        assert_eq!(tag(&ctx), egui::Color32::from_rgb(0x12, 0x34, 0x56));
        let notice = app
            .notice
            .as_ref()
            .map(|n| n.text.clone())
            .unwrap_or_default();
        assert!(
            notice.contains("Größe.toml") && notice.contains("comment"),
            "{notice}"
        );
        // Every style is there for the examples in Settings.
        let styles = crate::theme::styles(&ctx);
        assert_eq!(styles.len(), Style::BUILT_IN.len() + 1);
        assert_eq!(styles[3].0, Style::File("Größe.toml".into()));

        // Changed while the window was in the background: read when it gets the focus back.
        let focus = |ctx: &egui::Context, app: &mut App, focused: bool| {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .focused = Some(focused);
            let mut out = ctx.run_ui(input, |ui| app.apply_theme(ui.ctx()));
            out.textures_delta.clear();
        };
        focus(&ctx, &mut app, false);
        std::fs::write(&file, "[light]\ntag = \"#654321\"\n").unwrap();
        focus(&ctx, &mut app, false);
        assert_eq!(
            tag(&ctx),
            egui::Color32::from_rgb(0x12, 0x34, 0x56),
            "not yet"
        );
        focus(&ctx, &mut app, true);
        assert_eq!(tag(&ctx), egui::Color32::from_rgb(0x65, 0x43, 0x21));

        std::fs::remove_file(&file).unwrap();
        app.theme_files.refresh();
        app.install_style(&ctx);
        assert_eq!(app.settings.style, Style::XmlAtlas);
        assert_eq!(tag(&ctx), Theme::light().syntax.tag);
        assert_eq!(crate::theme::styles(&ctx).len(), Style::BUILT_IN.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// WIN-17: Native uses the system's UI font once it is found, no other style does, and
    /// the text view's font stays.
    #[test]
    fn native_uses_the_system_ui_font() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        // Hack, a monospaced font, stands for the system's: `i` and `M` are as wide as each other.
        app.ui_font = crate::fonts::UiFont::new(
            "Hack".into(),
            epaint_default_fonts::HACK_REGULAR.to_vec(),
            0,
        );
        app.ui_font_looked = true;
        let widths = |ctx: &egui::Context| {
            let mut out = (0.0, 0.0);
            let mut pass = ctx.run_ui(Default::default(), |ui| {
                let id = egui::FontId::proportional(14.0);
                out = ui.fonts_mut(|f| (f.glyph_width(&id, 'i'), f.glyph_width(&id, 'M')));
            });
            pass.textures_delta.clear();
            out
        };
        let (i, m) = widths(&ctx);
        assert!(m > i * 1.2);

        app.settings.style = Style::XmlAtlas;
        app.sync_ui_font(&ctx);
        assert!(!app.ui_font_applied, "only Native has the font");

        app.settings.style = Style::Native;
        app.sync_ui_font(&ctx);
        assert!(app.ui_font_applied);
        let (i, m) = widths(&ctx);
        assert_eq!(i, m);

        app.settings.style = Style::Classic;
        app.sync_ui_font(&ctx);
        assert!(!app.ui_font_applied);
        let (i, m) = widths(&ctx);
        assert!(m > i * 1.2, "another style takes the font away at once");
    }

    /// WIN-17: a system without the font keeps egui's, and asks once.
    #[test]
    fn a_missing_ui_font_keeps_eguis() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings.style = Style::Native;
        let (tx, rx) = std::sync::mpsc::channel();
        app.ui_font_looked = true;
        app.ui_font_rx = Some(rx);
        tx.send(None).unwrap();
        app.sync_ui_font(&ctx);
        assert!(app.ui_font_rx.is_none() && app.ui_font.is_none());
        assert!(!app.ui_font_applied);
        app.sync_ui_font(&ctx);
        assert!(app.ui_font_rx.is_none(), "not asked again");
    }

    /// WIN-16: with Native chosen, a new accent colour from the system fills the selection,
    /// made readable; the examples in Settings follow it too.
    #[test]
    fn native_follows_the_accent_colour() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, Vec::new(), None);
        app.settings.style = Style::Native;
        let selection = |ctx: &egui::Context| {
            ctx.set_theme(egui::ThemePreference::Light);
            let mut fill = None;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                fill = Some(crate::theme::current(ui).visuals.selection.bg_fill)
            });
            out.textures_delta.clear();
            fill.unwrap()
        };
        for accent in [
            egui::Color32::from_rgb(0xe0, 0x1b, 0x24),
            egui::Color32::from_rgb(0xff, 0xd7, 0x00),
        ] {
            app.accent = Some(accent);
            app.install_style(&ctx);
            let (fill, _) = crate::native::selection_of(accent);
            assert_eq!(selection(&ctx), fill);
            let styles = crate::theme::styles(&ctx);
            let native = styles.iter().find(|(s, ..)| *s == Style::Native).unwrap();
            assert_eq!(native.1.visuals.selection.bg_fill, fill);
        }
    }

    /// DATA-15: the filter a dialog starts with shows every kind of document, and each
    /// filter of a kind holds endings that open as that kind.
    #[test]
    fn the_first_filter_shows_every_kind_of_document() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx);
        let app = App::new(&cc, Vec::new(), None);
        let filters = file_filters(app.lang());
        let (supported, first) = &filters[0];
        assert_eq!(supported, app.lang().files_supported());
        for ending in ["xml", "xsd", "json", "geojson", "toml", "lock"] {
            assert!(first.contains(&ending), "{ending}");
        }
        let name = |ending| match ending {
            "lock" => "Cargo.lock".to_string(),
            ending => format!("a.{ending}"),
        };
        for (filter, endings) in &filters[1..4] {
            for ending in endings {
                let kind = DocKind::of_path(Path::new(&name(ending)));
                assert_eq!(&kind.to_string(), filter, "{ending}");
                assert!(first.contains(ending), "{ending}");
            }
        }
        assert_eq!(filters[4].1, ["*"]);
    }
}
