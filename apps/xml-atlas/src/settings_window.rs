//! File > Settings… (`docs/spec/window.md`, WIN-11 and WIN-15; `docs/decisions.md`, D31
//! and D50).
//!
//! Every remembered setting (WIN-3), in sections, one shown at a time, with a search across
//! all of them. Each setting is a block: its section and name, what it does, and its control,
//! with a bar at its left while it is not at its default. A change applies and is saved at
//! once, as the View menu's options are; there is no OK or Cancel. The app applies what a
//! change means beyond the setting itself (the tree's attribute rows, the font) after the
//! window is drawn, so the window only edits [`Settings`].

use crate::lang::Lang;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Align2, Context, Key, Margin, Rect, RichText, Sense, Shape, Ui, Vec2, vec2};
use xml_atlas_engine::FormatOptions;

use crate::lang::LanguageChoice;
use crate::rules_files::RulesFiles;
use crate::settings::{Layout, Settings, Style, ThemeChoice};
use crate::theme::Theme;
use crate::theme_preview::choice;
use crate::validation::SchemaFiles;

/// Width of the list of sections on the left.
const SECTIONS_WIDTH: f32 = 150.0;
/// The window's id; each opening adds a number, so it opens at its first size and place.
const WINDOW_ID: &str = "settings-window";
/// The window's share of the main window, when it opens.
const SHARE: f32 = 0.8;
/// The least size of the window, where the screen has room for it.
const MIN_SIZE: Vec2 = vec2(520.0, 320.0);
/// Space inside a setting's block; the left leaves room for the bar of a changed setting.
const BLOCK_MARGIN: Margin = Margin {
    left: 10,
    right: 8,
    top: 6,
    bottom: 8,
};
/// Width of the bar of a changed setting.
const CHANGED_BAR: f32 = 2.0;
/// Rounding of a block's background under the pointer.
const BLOCK_ROUNDING: f32 = 3.0;

/// A part of the Settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Appearance,
    Localization,
    Views,
    References,
    Schemas,
    Format,
    Updates,
    Agents,
}

/// One setting as the window shows it: a block with a name, a description and a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    Theme,
    Style,
    Font,
    Toolbar,
    Language,
    Layout,
    TreeAttributes,
    ExpandOnClick,
    Tree,
    Text,
    Grid,
    CellPane,
    Diagram,
    WordWrap,
    Problems,
    References,
    Preview,
    PreviewTree,
    RulesFiles,
    SchemaValidate,
    SchemaFiles,
    SchemaWeb,
    Indent,
    MaxAttributes,
    RemoveComments,
    TrimText,
    UpdateCheck,
    Agents,
}

/// What the window asks the app to do, beyond changing a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Open the font dialog (TEXT-25).
    ChooseFont,
    /// Ask for a newer version now (PKG-7).
    CheckForUpdates,
}

/// What Settings > References and Settings > Schemas show: the rules files, the schemas
/// (`None` in tests that need none), and the document they may be for.
pub struct RulesList<'a> {
    pub files: &'a mut RulesFiles,
    pub schemas: Option<&'a mut SchemaFiles>,
    pub document: Option<&'a std::path::Path>,
}

/// Whether the window is open, the section shown and what is searched for.
#[derive(Default)]
pub struct SettingsWindow {
    pub open: bool,
    section: Section,
    /// Opened since the last frame: it takes its first size and the search field the keys.
    fresh: bool,
    /// How many times it was opened, for its id.
    opened: u32,
    /// The search field's text.
    query: String,
    /// A section clicked in the list while searching: its group is scrolled to.
    scroll_to: Option<Section>,
}

/// What a block draws for its setting.
struct Block<'a, 'b> {
    lang: Lang,
    settings: &'a mut Settings,
    rules: &'a mut RulesList<'b>,
    checking: bool,
    request: Option<Request>,
}

impl Section {
    /// Every section, in the order the window lists them.
    pub const ALL: [Section; 8] = [
        Section::Appearance,
        Section::Localization,
        Section::Views,
        Section::References,
        Section::Schemas,
        Section::Format,
        Section::Updates,
        Section::Agents,
    ];

    fn title(self, lang: Lang) -> &'static str {
        match self {
            Section::Appearance => lang.settings_appearance(),
            Section::Localization => lang.settings_localization(),
            Section::Views => lang.settings_views(),
            Section::References => lang.settings_references(),
            Section::Schemas => lang.settings_schemas(),
            Section::Format => lang.settings_format(),
            Section::Updates => lang.settings_updates(),
            Section::Agents => lang.settings_agents(),
        }
    }

    /// Puts this section's settings back to their defaults, and leaves the others.
    pub fn reset(self, settings: &mut Settings) {
        let d = Settings::default();
        match self {
            Section::Appearance => {
                settings.theme = d.theme;
                settings.style = d.style;
                settings.text_font = d.text_font;
                settings.toolbar = d.toolbar;
            }
            Section::Localization => settings.language = d.language,
            Section::Views => {
                settings.panes = d.panes;
                settings.layout = d.layout;
                settings.tree_attributes = d.tree_attributes;
                settings.expand_on_text_click = d.expand_on_text_click;
                settings.grid = d.grid;
                settings.cell_pane = d.cell_pane;
                settings.tree = d.tree;
                settings.text = d.text;
                settings.problems = d.problems;
                settings.diagram = d.diagram;
                settings.grid_behind_diagram = d.grid_behind_diagram;
                settings.word_wrap = d.word_wrap;
            }
            // The switches only: the files and their list are the user's.
            Section::References => {
                settings.references = d.references;
                settings.reference_preview = d.reference_preview;
                settings.preview_tree = d.preview_tree;
            }
            // The switch only: the list is the user's.
            Section::Schemas => settings.schemas = d.schemas,
            Section::Format => settings.format = d.format,
            // When it last asked, and what it told, are not settings to reset.
            Section::Updates => settings.update_check = d.update_check,
            Section::Agents => settings.agents = d.agents,
        }
    }

    /// Its settings, in the order the window shows them.
    fn settings(self) -> impl Iterator<Item = Setting> {
        Setting::ALL
            .into_iter()
            .filter(move |s| s.section() == self)
    }
}

impl Setting {
    /// Every setting, by section, in the order the window shows them.
    pub const ALL: [Setting; 28] = [
        Setting::Theme,
        Setting::Style,
        Setting::Font,
        Setting::Toolbar,
        Setting::Language,
        Setting::Layout,
        Setting::TreeAttributes,
        Setting::ExpandOnClick,
        Setting::Tree,
        Setting::Text,
        Setting::Grid,
        Setting::CellPane,
        Setting::Diagram,
        Setting::WordWrap,
        Setting::Problems,
        Setting::References,
        Setting::Preview,
        Setting::PreviewTree,
        Setting::RulesFiles,
        Setting::SchemaValidate,
        Setting::SchemaFiles,
        Setting::SchemaWeb,
        Setting::Indent,
        Setting::MaxAttributes,
        Setting::RemoveComments,
        Setting::TrimText,
        Setting::UpdateCheck,
        Setting::Agents,
    ];

    pub fn section(self) -> Section {
        use Setting::*;
        match self {
            Theme | Style | Font | Toolbar => Section::Appearance,
            Language => Section::Localization,
            Layout | TreeAttributes | ExpandOnClick | Tree | Text | Grid | CellPane | Diagram
            | WordWrap | Problems => Section::Views,
            References | Preview | PreviewTree | RulesFiles => Section::References,
            SchemaValidate | SchemaFiles | SchemaWeb => Section::Schemas,
            Indent | MaxAttributes | RemoveComments | TrimText => Section::Format,
            UpdateCheck => Section::Updates,
            Agents => Section::Agents,
        }
    }

    fn name(self, lang: Lang) -> &'static str {
        match self {
            Setting::Theme => lang.theme_heading(),
            Setting::Style => lang.theme_style(),
            Setting::Font => lang.settings_font(),
            Setting::Toolbar => lang.switch_toolbar(),
            Setting::Language => lang.settings_language(),
            Setting::Layout => lang.settings_views_layout(),
            Setting::TreeAttributes => lang.switch_attributes(),
            Setting::ExpandOnClick => lang.switch_expand_on_click(),
            Setting::Grid => lang.switch_grid(),
            Setting::CellPane => lang.switch_cell_pane(),
            Setting::Tree => lang.view_name_tree(),
            Setting::Text => lang.view_name_text(),
            Setting::Problems => lang.view_name_problems(),
            Setting::Diagram => lang.switch_diagram(),
            Setting::WordWrap => lang.switch_wrap_all(),
            Setting::References => lang.switch_references(),
            Setting::Preview => lang.switch_preview(),
            Setting::PreviewTree => lang.switch_preview_tree(),
            Setting::RulesFiles => lang.settings_rules_files(),
            Setting::SchemaValidate => lang.settings_schema_validate(),
            Setting::SchemaFiles => lang.settings_schema_files(),
            Setting::SchemaWeb => lang.settings_schema_web(),
            Setting::Indent => lang.settings_format_indent(),
            Setting::MaxAttributes => lang.settings_format_attributes(),
            Setting::RemoveComments => lang.settings_format_remove_comments(),
            Setting::TrimText => lang.settings_format_trim_text(),
            Setting::UpdateCheck => lang.settings_updates_daily(),
            Setting::Agents => lang.settings_agents_allow(),
        }
    }

    /// What it does: under its name, or a check box's label.
    fn about(self, lang: Lang) -> &'static str {
        match self {
            Setting::Theme => lang.setting_about_theme(),
            Setting::Style => lang.setting_about_style(),
            Setting::Font => lang.setting_about_font(),
            Setting::Toolbar => lang.setting_about_toolbar(),
            Setting::Language => lang.setting_about_language(),
            Setting::Layout => lang.setting_about_layout(),
            Setting::TreeAttributes => lang.setting_about_tree_attributes(),
            Setting::ExpandOnClick => lang.setting_about_expand_on_click(),
            Setting::Grid => lang.setting_about_grid(),
            Setting::CellPane => lang.setting_about_cell_pane(),
            Setting::Tree => lang.setting_about_tree(),
            Setting::Text => lang.setting_about_text(),
            Setting::Problems => lang.setting_about_problems(),
            Setting::Diagram => lang.setting_about_diagram(),
            Setting::WordWrap => lang.setting_about_word_wrap(),
            Setting::References => lang.switch_references_hint(),
            Setting::Preview => lang.switch_preview_hint(),
            Setting::PreviewTree => lang.switch_preview_tree_hint(),
            Setting::RulesFiles => lang.rules_note(),
            Setting::SchemaValidate => lang.setting_about_schema_validate(),
            Setting::SchemaFiles => lang.setting_about_schema_files(),
            Setting::SchemaWeb => lang.setting_about_schema_web(),
            Setting::Indent => lang.setting_about_indent(),
            Setting::MaxAttributes => lang.setting_about_max_attributes(),
            Setting::RemoveComments => lang.setting_about_remove_comments(),
            Setting::TrimText => lang.setting_about_trim_text(),
            Setting::UpdateCheck => lang.settings_updates_note(),
            Setting::Agents => lang.settings_agents_note(),
        }
    }

    /// Whether its description is a line of its own; a check box has it as its label, and
    /// the list of rules files says it itself.
    fn about_alone(self) -> bool {
        use Setting::*;
        matches!(
            self,
            Theme
                | Style
                | Font
                | Language
                | Layout
                | Indent
                | MaxAttributes
                | SchemaFiles
                | SchemaWeb
        )
    }

    /// Whether every word of `words` (in lower case) is in its section, name or description.
    fn matches(self, lang: Lang, words: &[String]) -> bool {
        let text = format!(
            "{} {} {}",
            self.section().title(lang),
            self.name(lang),
            self.about(lang)
        )
        .to_lowercase();
        words.iter().all(|w| text.contains(w.as_str()))
    }

    /// Whether `s` has it other than `default` has it. The rules files are the user's own,
    /// not a setting with a default.
    pub fn changed(self, s: &Settings, default: &Settings) -> bool {
        let d = default;
        match self {
            Setting::Theme => s.theme != d.theme,
            Setting::Style => s.style != d.style,
            Setting::Font => s.text_font != d.text_font,
            Setting::Toolbar => s.toolbar != d.toolbar,
            Setting::Language => s.language != d.language,
            Setting::Layout => s.layout != d.layout,
            Setting::TreeAttributes => s.tree_attributes != d.tree_attributes,
            Setting::ExpandOnClick => s.expand_on_text_click != d.expand_on_text_click,
            Setting::Grid => s.grid != d.grid,
            Setting::CellPane => s.cell_pane != d.cell_pane,
            Setting::Tree => s.tree != d.tree,
            Setting::Text => s.text != d.text,
            Setting::Problems => s.problems != d.problems,
            Setting::Diagram => s.diagram != d.diagram,
            Setting::WordWrap => s.word_wrap != d.word_wrap,
            Setting::References => s.references != d.references,
            Setting::Preview => s.reference_preview != d.reference_preview,
            Setting::PreviewTree => s.preview_tree != d.preview_tree,
            Setting::RulesFiles | Setting::SchemaFiles | Setting::SchemaWeb => false,
            Setting::SchemaValidate => s.schemas != d.schemas,
            Setting::Indent => {
                (s.format.tabs, s.format.indent_size) != (d.format.tabs, d.format.indent_size)
            }
            Setting::MaxAttributes => s.format.max_attributes != d.format.max_attributes,
            Setting::RemoveComments => s.format.remove_comments != d.format.remove_comments,
            Setting::TrimText => s.format.trim_text != d.format.trim_text,
            Setting::UpdateCheck => s.update_check != d.update_check,
            Setting::Agents => s.agents != d.agents,
        }
    }

    /// Puts it back to its default, as *Reset setting* does. The grid and the diagram share
    /// a place, so each is switched as View switches it.
    pub fn reset(self, s: &mut Settings) {
        let d = Settings::default();
        match self {
            Setting::Theme => s.theme = d.theme,
            Setting::Style => s.style = d.style.clone(),
            Setting::Font => s.text_font = d.text_font,
            Setting::Toolbar => s.toolbar = d.toolbar,
            Setting::Language => s.language = d.language,
            Setting::Layout => s.layout = d.layout,
            Setting::TreeAttributes => s.tree_attributes = d.tree_attributes,
            Setting::ExpandOnClick => s.expand_on_text_click = d.expand_on_text_click,
            Setting::Grid => s.show_grid(d.grid),
            Setting::CellPane => s.cell_pane = d.cell_pane,
            Setting::Tree => s.show_tree(d.tree),
            Setting::Text => s.show_text(d.text),
            Setting::Problems => s.problems = d.problems,
            Setting::Diagram => s.show_diagram(d.diagram),
            Setting::WordWrap => s.word_wrap = d.word_wrap,
            Setting::References => s.references = d.references,
            Setting::Preview => s.reference_preview = d.reference_preview,
            Setting::PreviewTree => s.preview_tree = d.preview_tree,
            Setting::RulesFiles | Setting::SchemaFiles | Setting::SchemaWeb => {}
            Setting::SchemaValidate => s.schemas = d.schemas,
            Setting::Indent => {
                s.format.tabs = d.format.tabs;
                s.format.indent_size = d.format.indent_size;
            }
            Setting::MaxAttributes => s.format.max_attributes = d.format.max_attributes,
            Setting::RemoveComments => s.format.remove_comments = d.format.remove_comments,
            Setting::TrimText => s.format.trim_text = d.format.trim_text,
            Setting::UpdateCheck => s.update_check = d.update_check,
            Setting::Agents => s.agents = d.agents,
        }
    }
}

impl SettingsWindow {
    /// Opens the window, at its first size and with the search field empty.
    pub fn open(&mut self) {
        if !self.open {
            self.open = true;
            self.fresh = true;
        }
    }

    /// Opens the window on `section`, as Tools > References > Rules files… does.
    pub fn show_section(&mut self, section: Section) {
        self.open();
        self.section = section;
        self.query.clear();
    }

    /// Whether the list of rules files is in view.
    pub fn shows_references(&self) -> bool {
        self.open && self.section == Section::References && self.query.trim().is_empty()
    }

    fn id(&self) -> egui::Id {
        egui::Id::unique((WINDOW_ID, self.opened))
    }

    /// Shows the window while it is open; changes go straight into `settings`. `checking`: an
    /// update check is under way.
    pub fn show(
        &mut self,
        ctx: &Context,
        settings: &mut Settings,
        mut rules: RulesList<'_>,
        checking: bool,
        lang: Lang,
    ) -> Option<Request> {
        let fresh = std::mem::take(&mut self.fresh);
        if fresh {
            self.opened = self.opened.wrapping_add(1);
            self.query.clear();
        }
        let screen = ctx.content_rect();
        let least = MIN_SIZE.min(screen.size());
        let size = (screen.size() * SHARE).max(least);
        let mut open = self.open;
        let mut block = Block {
            lang,
            settings,
            rules: &mut rules,
            checking,
            request: None,
        };
        egui::Window::new(lang.settings_title())
            .id(self.id())
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(size)
            .min_size(least)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(screen.center())
            .show(ctx, |ui| self.contents(ui, fresh, &mut block));
        self.open = open;
        block.request
    }

    fn contents(&mut self, ui: &mut Ui, fresh: bool, block: &mut Block<'_, '_>) {
        let lang = block.lang;
        // A right click on a name or description is the block's, for *Reset setting*.
        ui.style_mut().interaction.selectable_labels = false;
        let search = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text(lang.settings_search())
                .desired_width(f32::INFINITY),
        );
        if fresh {
            search.request_focus();
        }
        if (search.has_focus() || search.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.query.clear();
        }
        ui.add_space(6.0);
        let words: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let found: Option<Vec<Setting>> = (!words.is_empty()).then(|| {
            Setting::ALL
                .into_iter()
                .filter(|s| s.matches(lang, &words))
                .collect()
        });
        let shown = |section: Section| match &found {
            None => true,
            Some(found) => found.iter().any(|s| s.section() == section),
        };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(SECTIONS_WIDTH);
                for section in Section::ALL.into_iter().filter(|&s| shown(s)) {
                    let marked = found.is_none() && section == self.section;
                    let mut title = RichText::new(section.title(lang));
                    if marked {
                        title = title.strong();
                    }
                    if ui.selectable_label(marked, title).clicked() {
                        if found.is_some() {
                            self.scroll_to = Some(section);
                        } else {
                            self.section = section;
                        }
                    }
                }
            });
            ui.separator();
            let salt = match found {
                Some(_) => "search",
                None => self.section.title(Lang::En),
            };
            // Vertical first: a scroll area lays out as the row it is in would.
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("settings-section", salt))
                    .auto_shrink(false)
                    .show(ui, |ui| match &found {
                        None => {
                            ui.heading(self.section.title(lang));
                            ui.add_space(6.0);
                            for setting in self.section.settings() {
                                block.show(ui, setting);
                            }
                            ui.add_space(12.0);
                            if ui.button(lang.settings_reset()).clicked() {
                                self.section.reset(block.settings);
                            }
                        }
                        Some(found) if found.is_empty() => {
                            ui.label(RichText::new(lang.settings_no_match()).weak());
                        }
                        Some(found) => {
                            let scroll_to = self.scroll_to.take();
                            for section in Section::ALL.into_iter().filter(|&s| shown(s)) {
                                let heading = ui.heading(section.title(lang));
                                if scroll_to == Some(section) {
                                    heading.scroll_to_me(Some(Align::TOP));
                                }
                                ui.add_space(6.0);
                                for &setting in found.iter().filter(|s| s.section() == section) {
                                    block.show(ui, setting);
                                }
                                ui.add_space(12.0);
                            }
                        }
                    });
            });
        });
    }
}

impl Block<'_, '_> {
    /// One setting's block: the section and its name, what it does, its control. Under the
    /// pointer it has a faint background; not at its default, a bar at its left and *Reset
    /// setting* on a right click.
    fn show(&mut self, ui: &mut Ui, setting: Setting) {
        let lang = self.lang;
        let id = ui.scope_id().with(("setting", setting));
        let default = Settings::default();
        // The click target lies under the controls, so they keep their clicks; it is where
        // the block was in the last frame.
        if let Some(last) = ui.data(|d| d.get_temp::<Rect>(id)) {
            let target = ui.interact(last, id, Sense::click());
            target.context_menu(|ui| {
                let changed = setting.changed(self.settings, &default);
                let reset = ui
                    .add_enabled(changed, egui::Button::new(lang.settings_reset_one()))
                    .on_disabled_hover_text(lang.why_at_default());
                if reset.clicked() {
                    setting.reset(self.settings);
                    ui.close();
                }
            });
        }
        let background = ui.painter().add(Shape::Noop);
        let frame = egui::Frame::new()
            .inner_margin(BLOCK_MARGIN)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(title(ui, lang, setting));
                if setting.about_alone() {
                    ui.label(RichText::new(setting.about(lang)).weak());
                }
                ui.add_space(2.0);
                self.control(ui, setting);
            });
        let rect = frame.response.rect;
        ui.data_mut(|d| d.insert_temp(id, rect));
        if ui.rect_contains_pointer(rect) {
            let fill = ui.visuals().faint_bg_color;
            ui.painter()
                .set(background, Shape::rect_filled(rect, BLOCK_ROUNDING, fill));
        }
        if setting.changed(self.settings, &default) {
            let bar = Rect::from_min_size(rect.min, vec2(CHANGED_BAR, rect.height()));
            let color = crate::theme::current(ui).active_view;
            ui.painter().rect_filled(bar, 0.0, color);
        }
    }

    /// A setting's control.
    fn control(&mut self, ui: &mut Ui, setting: Setting) {
        let lang = self.lang;
        let about = setting.about(lang);
        let s = &mut *self.settings;
        match setting {
            Setting::Theme => theme_choices(ui, lang, s),
            Setting::Style => style_choices(ui, lang, s),
            Setting::Font => {
                ui.horizontal(|ui| {
                    let f = &s.text_font;
                    let family = f.family.as_deref().unwrap_or(lang.settings_font_built_in());
                    ui.label(lang.settings_font_summary(family, &f.size.to_string()));
                    if ui.button(lang.settings_font_choose()).clicked() {
                        self.request = Some(Request::ChooseFont);
                    }
                });
            }
            Setting::Toolbar => {
                ui.checkbox(&mut s.toolbar, about);
            }
            Setting::Language => language_choice(ui, lang, s),
            Setting::Layout => {
                let name = |layout| match layout {
                    Layout::GridAbove => lang.switch_grid_above(),
                    Layout::TextAbove => lang.switch_text_above(),
                };
                egui::ComboBox::from_id_salt("settings-layout")
                    .selected_text(name(s.layout))
                    .show_ui(ui, |ui| {
                        for layout in [Layout::GridAbove, Layout::TextAbove] {
                            ui.selectable_value(&mut s.layout, layout, name(layout));
                        }
                    });
            }
            Setting::TreeAttributes => {
                ui.checkbox(&mut s.tree_attributes, about);
            }
            Setting::ExpandOnClick => {
                ui.checkbox(&mut s.expand_on_text_click, about);
            }
            Setting::Grid => {
                let mut grid = s.grid;
                if ui.checkbox(&mut grid, about).changed() {
                    s.show_grid(grid);
                }
            }
            Setting::Tree => {
                // The last of tree and text cannot be closed (WIN-19).
                let mut tree = s.tree;
                let last = s.tree && !s.text;
                if ui
                    .add_enabled(!last, egui::Checkbox::new(&mut tree, about))
                    .on_disabled_hover_text(lang.why_last_view())
                    .changed()
                {
                    s.show_tree(tree);
                }
            }
            Setting::Text => {
                let mut text = s.text;
                let last = s.text && !s.tree;
                if ui
                    .add_enabled(!last, egui::Checkbox::new(&mut text, about))
                    .on_disabled_hover_text(lang.why_last_view())
                    .changed()
                {
                    s.show_text(text);
                }
            }
            Setting::Problems => {
                ui.checkbox(&mut s.problems, about);
            }
            Setting::CellPane => {
                ui.add_enabled(s.grid, egui::Checkbox::new(&mut s.cell_pane, about))
                    .on_disabled_hover_text(lang.why_no_grid());
            }
            Setting::Diagram => {
                let mut diagram = s.diagram;
                if ui.checkbox(&mut diagram, about).changed() {
                    s.show_diagram(diagram);
                }
            }
            Setting::WordWrap => {
                ui.checkbox(&mut s.word_wrap, about);
            }
            Setting::References => {
                ui.checkbox(&mut s.references, about);
            }
            Setting::Preview => {
                let on = s.references;
                ui.add_enabled(on, egui::Checkbox::new(&mut s.reference_preview, about))
                    .on_disabled_hover_text(lang.switch_preview_why());
            }
            Setting::PreviewTree => {
                let on = s.references && s.reference_preview;
                ui.add_enabled(on, egui::Checkbox::new(&mut s.preview_tree, about))
                    .on_disabled_hover_text(lang.switch_preview_why());
            }
            Setting::RulesFiles => {
                let rules = &mut *self.rules;
                rules.files.show(ui, lang, rules.document);
            }
            Setting::SchemaValidate => {
                ui.checkbox(&mut s.schemas, about);
            }
            Setting::SchemaFiles => {
                let rules = &mut *self.rules;
                if let Some(schemas) = rules.schemas.as_deref_mut() {
                    schemas.show_files(ui, lang, rules.document);
                }
            }
            Setting::SchemaWeb => {
                if let Some(schemas) = self.rules.schemas.as_deref_mut() {
                    schemas.show_web(ui, lang);
                }
            }
            Setting::Indent => {
                let f = &mut s.format;
                ui.horizontal(|ui| {
                    ui.radio_value(&mut f.tabs, false, lang.settings_format_spaces());
                    ui.add_enabled(
                        !f.tabs,
                        egui::DragValue::new(&mut f.indent_size).range(0..=16),
                    );
                    ui.radio_value(&mut f.tabs, true, lang.settings_format_tabs());
                });
            }
            Setting::MaxAttributes => {
                ui.add(egui::DragValue::new(&mut s.format.max_attributes).range(0..=99));
            }
            Setting::RemoveComments => {
                ui.checkbox(&mut s.format.remove_comments, about);
            }
            Setting::TrimText => {
                ui.checkbox(&mut s.format.trim_text, about);
            }
            Setting::UpdateCheck => {
                ui.checkbox(&mut s.update_check, about);
                ui.horizontal(|ui| {
                    let last = crate::update::ago(lang, s.update_last, crate::update::now());
                    ui.label(lang.settings_updates_last(&last));
                    if self.checking {
                        ui.spinner();
                    } else if ui.button(lang.settings_updates_check_now()).clicked() {
                        self.request = Some(Request::CheckForUpdates);
                    }
                });
            }
            Setting::Agents => {
                ui.checkbox(&mut s.agents, about);
            }
        }
    }
}

/// A block's first line: the section, and the name in the strong colour.
fn title(ui: &Ui, lang: Lang, setting: Setting) -> LayoutJob {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let visuals = ui.visuals();
    let mut job = LayoutJob::default();
    let section = format!("{}: ", setting.section().title(lang));
    let plain = TextFormat::simple(font.clone(), visuals.text_color());
    job.append(&section, 0.0, plain);
    let strong = TextFormat::simple(font, visuals.strong_text_color());
    job.append(setting.name(lang), 0.0, strong);
    job.wrap.max_width = ui.available_width();
    job
}

/// The Format settings (FMT-10 to FMT-13), as Tools > Format options… shows them.
pub fn format_options(ui: &mut Ui, lang: Lang, edit: &mut FormatOptions) {
    egui::Grid::new("format-options-grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label(lang.settings_format_indent());
            ui.horizontal(|ui| {
                ui.radio_value(&mut edit.tabs, false, lang.settings_format_spaces());
                ui.add_enabled(
                    !edit.tabs,
                    egui::DragValue::new(&mut edit.indent_size).range(0..=16),
                );
                ui.radio_value(&mut edit.tabs, true, lang.settings_format_tabs());
            });
            ui.end_row();
            ui.label(lang.settings_format_attributes());
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut edit.max_attributes).range(0..=99));
                ui.label(RichText::new(lang.settings_format_attributes_hint()).weak());
            });
            ui.end_row();
            ui.label(lang.settings_format_also());
            ui.vertical(|ui| {
                ui.checkbox(
                    &mut edit.remove_comments,
                    lang.settings_format_remove_comments(),
                );
                ui.checkbox(&mut edit.trim_text, lang.settings_format_trim_text());
                ui.label(RichText::new(lang.settings_format_content_note()).weak());
            });
            ui.end_row();
        });
}

/// The language (LANG-6): each language is named in itself.
fn language_choice(ui: &mut Ui, lang: Lang, s: &mut Settings) {
    let choices = [
        (LanguageChoice::System, lang.settings_language_system()),
        (LanguageChoice::English, "English"),
        (LanguageChoice::German, "Deutsch"),
        (LanguageChoice::French, "Français"),
        (LanguageChoice::Spanish, "Español"),
        (LanguageChoice::Japanese, "日本語"),
    ];
    let current = choices
        .iter()
        .find(|(value, _)| *value == s.language)
        .map_or("", |(_, name)| name);
    egui::ComboBox::from_id_salt("settings-language")
        .selected_text(current)
        .show_ui(ui, |ui| {
            for (value, name) in choices {
                ui.selectable_value(&mut s.language, value, name);
            }
        });
}

/// The theme mode, each choice under an example of how it looks (WIN-12), in the chosen
/// style.
fn theme_choices(ui: &mut Ui, lang: Lang, s: &mut Settings) {
    let styles = crate::theme::styles(ui.ctx());
    let fallback = (
        std::sync::Arc::new(Theme::light()),
        std::sync::Arc::new(Theme::dark()),
    );
    let (light, dark) = styles
        .iter()
        .find(|(style, ..)| *style == s.style)
        .map_or(fallback, |(_, l, d)| (l.clone(), d.clone()));
    ui.horizontal_top(|ui| {
        let theme = &mut s.theme;
        let system = lang.switch_theme_system();
        choice(
            ui,
            lang,
            theme,
            ThemeChoice::System,
            system,
            &[&light, &dark],
        );
        let light_name = lang.switch_theme_light();
        choice(ui, lang, theme, ThemeChoice::Light, light_name, &[&light]);
        let dark_name = lang.switch_theme_dark();
        choice(ui, lang, theme, ThemeChoice::Dark, dark_name, &[&dark]);
    });
}

/// The styles, each under an example in the variant the mode shows: both halves for Follow
/// system (WIN-9, WIN-12). Built-in ones first, then each theme file.
fn style_choices(ui: &mut Ui, lang: Lang, s: &mut Settings) {
    let styles = crate::theme::styles(ui.ctx());
    let mode = s.theme;
    ui.horizontal_wrapped(|ui| {
        for (style, light, dark) in styles.iter() {
            let label = match style {
                Style::XmlAtlas => lang.theme_xml_atlas(),
                Style::Classic => lang.theme_classic(),
                Style::Native => lang.theme_native(),
                file => file.file_label().unwrap_or_default(),
            };
            let themes: &[&Theme] = match mode {
                ThemeChoice::System => &[light, dark],
                ThemeChoice::Light => &[light],
                ThemeChoice::Dark => &[dark],
            };
            choice(ui, lang, &mut s.style, style.clone(), label, themes);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use xml_atlas_engine::find::FindOptions;

    use super::*;

    /// Every setting but the window's size, the recent files, the find options and what the
    /// update check remembers is in a section, and every section resets something, so
    /// resetting all sections gives the defaults.
    #[test]
    fn every_setting_has_a_section() {
        let changed = all_changed();
        let mut reset = changed.clone();
        for section in Section::ALL {
            let before = reset.clone();
            section.reset(&mut reset);
            assert_ne!(before, reset, "{section:?} resets nothing");
        }
        let expected = Settings {
            window: changed.window,
            update_last: changed.update_last,
            update_shown: changed.update_shown,
            find: changed.find,
            recent: changed.recent.clone(),
            // A switch of the compare view, remembered as Find's are (DIFF-46).
            compare_scroll_together: changed.compare_scroll_together,
            ..Settings::default()
        };
        assert_eq!(reset, expected);
    }

    /// Settings with every field other than its default. Naming every field without `..`
    /// makes a new setting fail to compile here until it is given a section.
    fn all_changed() -> Settings {
        Settings {
            language: LanguageChoice::German,
            format: FormatOptions {
                indent_size: 2,
                tabs: true,
                max_attributes: 0,
                remove_comments: true,
                trim_text: true,
            },
            layout: Layout::GridAbove,
            theme: ThemeChoice::Dark,
            style: Style::Classic,
            tree_attributes: false,
            expand_on_text_click: false,
            grid: false,
            cell_pane: false,
            tree: false,
            text: true,
            problems: false,
            diagram: true,
            grid_behind_diagram: true,
            word_wrap: true,
            toolbar: false,
            references: true,
            reference_preview: true,
            preview_tree: true,
            text_font: crate::fonts::TextFont {
                family: Some("Größe Mono".into()),
                face: crate::fonts::Face::Bold,
                size: 15,
                file: Some((PathBuf::from("C:\\Fonts\\Größe.ttf"), 1)),
            },
            agents: true,
            schemas: false,
            compare_scroll_together: false,
            update_check: false,
            update_last: Some(1_800_000_000),
            update_shown: Some(crate::update::Version(1, 2, 0)),
            find: FindOptions {
                match_case: true,
                whole_word: true,
            },
            recent: vec![PathBuf::from("/home/me/Größe.xml")],
            window: crate::sizes::Window {
                maximized: true,
                ..Default::default()
            },
            panes: {
                let mut panes = crate::sizes::Panes::default();
                assert!(panes.read("tree", "0.3"));
                panes
            },
        }
    }

    /// WIN-15: every setting but the lists of files is marked when it differs from its default,
    /// and *Reset setting* puts back that one alone; *Reset to defaults* leaves none of its
    /// section's marked.
    #[test]
    fn each_setting_resets_on_its_own() {
        let d = Settings::default();
        let changed = all_changed();
        for setting in Setting::ALL {
            assert!(!setting.changed(&d, &d), "{setting:?}");
            let lists = [
                Setting::RulesFiles,
                Setting::SchemaFiles,
                Setting::SchemaWeb,
            ];
            if lists.contains(&setting) {
                assert!(!setting.changed(&changed, &d));
                continue;
            }
            // The tree and the text are never both closed (WIN-19), so one stays at its
            // default here: the text.
            if setting == Setting::Text {
                assert!(!setting.changed(&changed, &d));
                continue;
            }
            assert!(setting.changed(&changed, &d), "{setting:?}");
            let mut one = changed.clone();
            setting.reset(&mut one);
            assert!(!setting.changed(&one, &d), "{setting:?}");
            // The others keep their values; the grid and the diagram share a place.
            for other in Setting::ALL {
                let shared = [Setting::Grid, Setting::Diagram];
                if other != setting && !(shared.contains(&setting) && shared.contains(&other)) {
                    assert_eq!(
                        other.changed(&one, &d),
                        other.changed(&changed, &d),
                        "{setting:?} changed {other:?}"
                    );
                }
            }
        }
        for section in Section::ALL {
            let mut reset = changed.clone();
            section.reset(&mut reset);
            for setting in section.settings() {
                assert!(!setting.changed(&reset, &d), "{section:?}: {setting:?}");
            }
        }
    }

    /// The texts the window drew in a frame, with their places and clips.
    type Texts = Vec<(String, egui::Rect, egui::Rect)>;

    /// Draws the window for a frame of `events` at the program's own window size, in `lang`.
    fn frame(
        ctx: &Context,
        window: &mut SettingsWindow,
        settings: &mut Settings,
        lang: Lang,
        events: Vec<egui::Event>,
    ) -> Texts {
        let mut files = RulesFiles::default();
        let mut schemas = SchemaFiles::new(None);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 820.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            window.show(
                ui.ctx(),
                settings,
                no_rules(&mut files, &mut schemas),
                false,
                lang,
            );
        });
        out.textures_delta.clear();
        let mut texts = Vec::new();
        for clipped in out.shapes {
            collect(clipped.shape, clipped.clip_rect, &mut texts);
        }
        texts
    }

    fn text_at(texts: &Texts, text: &str) -> egui::Pos2 {
        texts
            .iter()
            .find(|(t, ..)| t == text)
            .unwrap_or_else(|| panic!("{text:?} is not shown"))
            .1
            .center()
    }

    /// A click at `pos`: the pointer moves there, then presses and lets go, a frame each.
    fn click(
        ctx: &Context,
        window: &mut SettingsWindow,
        settings: &mut Settings,
        pos: egui::Pos2,
        button: egui::PointerButton,
    ) {
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        };
        for event in [egui::Event::PointerMoved(pos), press(true), press(false)] {
            frame(ctx, window, settings, Lang::En, vec![event]);
        }
    }

    fn type_text(text: &str) -> Vec<egui::Event> {
        vec![egui::Event::Text(text.into())]
    }

    fn key(key: Key) -> Vec<egui::Event> {
        [true, false]
            .map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            })
            .into()
    }

    /// WIN-15's acceptance test: `wrap` lists Word wrap in every tab under Views, and the
    /// list shows Views only; Escape brings back the section from before; `zzz` finds
    /// nothing. The search field has the keys as soon as the window opens.
    #[test]
    fn the_search_filters_the_settings() {
        let ctx = Context::default();
        let mut window = SettingsWindow::default();
        window.show_section(Section::Format);
        let mut settings = Settings::default();
        frame(&ctx, &mut window, &mut settings, Lang::En, vec![]);
        // It opens at about 80% of the main window, in its middle.
        let rect = ctx.memory(|m| m.area_rect(window.id())).unwrap();
        let screen = egui::vec2(1280.0, 820.0);
        assert!((rect.width() - screen.x * SHARE).abs() < 40.0, "{rect:?}");
        assert!((rect.height() - screen.y * SHARE).abs() < 60.0, "{rect:?}");
        assert!(
            (rect.center() - (screen / 2.0).to_pos2()).length() < 40.0,
            "{rect:?}"
        );
        let texts = frame(
            &ctx,
            &mut window,
            &mut settings,
            Lang::En,
            type_text("Wrap"),
        );
        let has = |texts: &Texts, text: &str| texts.iter().any(|(t, ..)| t == text);
        let texts2 = frame(&ctx, &mut window, &mut settings, Lang::En, vec![]);
        for texts in [&texts, &texts2] {
            assert!(has(texts, "Views: Word wrap in every tab"), "{texts:?}");
            assert!(has(texts, "Views"));
            assert!(!has(texts, "Format") && !has(texts, "Appearance"));
            assert!(!has(texts, "Reset to defaults"));
        }
        frame(&ctx, &mut window, &mut settings, Lang::En, key(Key::Escape));
        let texts = frame(&ctx, &mut window, &mut settings, Lang::En, vec![]);
        assert!(has(&texts, "Format: Indent") && has(&texts, "Appearance"));
        assert!(!has(&texts, "Views: Word wrap in every tab"));
        window.query = "zzz".into();
        let texts = frame(&ctx, &mut window, &mut settings, Lang::En, vec![]);
        assert!(has(&texts, "No settings found"));
        assert_eq!(settings, Settings::default());
    }

    /// In the language shown: German finds it as Zeilenumbruch, and a word of its
    /// description counts as well as its name.
    #[test]
    fn the_search_reads_the_language_shown() {
        let words =
            |q: &str| -> Vec<String> { q.split_whitespace().map(str::to_lowercase).collect() };
        let found = |lang, q: &str| -> Vec<Setting> {
            Setting::ALL
                .into_iter()
                .filter(|s| s.matches(lang, &words(q)))
                .collect()
        };
        assert!(found(Lang::De, "Zeilenumbruch").contains(&Setting::WordWrap));
        assert!(!found(Lang::De, "wrap").contains(&Setting::WordWrap));
        assert!(found(Lang::En, "minified").contains(&Setting::WordWrap));
        assert_eq!(found(Lang::En, "minified views"), vec![Setting::WordWrap]);
        let both = vec!["minified".to_string(), "format".to_string()];
        assert!(!Setting::WordWrap.matches(Lang::En, &both));
        assert!(found(Lang::Ja, "折り返し").contains(&Setting::WordWrap));
    }

    /// WIN-15's acceptance test: a changed setting has a bar at its left, and *Reset
    /// setting* in its right-click menu puts it back; here the diagram, and the grid with it.
    #[test]
    fn a_right_click_resets_one_setting() {
        let ctx = Context::default();
        let mut window = SettingsWindow::default();
        window.show_section(Section::Views);
        let mut settings = Settings::default();
        settings.show_diagram(true);
        settings.word_wrap = true;
        let bars = |ctx: &Context, window: &mut SettingsWindow, settings: &mut Settings| {
            let mut files = RulesFiles::default();
            let mut schemas = SchemaFiles::new(None);
            let mut out = ctx.run_ui(Default::default(), |ui| {
                window.show(
                    ui.ctx(),
                    settings,
                    no_rules(&mut files, &mut schemas),
                    false,
                    Lang::En,
                );
            });
            out.textures_delta.clear();
            // The window fades in, so its colours are not yet the theme's.
            out.shapes
                .iter()
                .filter(
                    |c| matches!(&c.shape, egui::Shape::Rect(r) if r.rect.width() == CHANGED_BAR),
                )
                .count()
        };
        bars(&ctx, &mut window, &mut settings);
        // The diagram, the grid it replaced, and word wrap.
        assert_eq!(bars(&ctx, &mut window, &mut settings), 3);
        let texts = frame(&ctx, &mut window, &mut settings, Lang::En, vec![]);
        let title = text_at(&texts, "Views: Diagram");
        click(
            &ctx,
            &mut window,
            &mut settings,
            title,
            egui::PointerButton::Secondary,
        );
        let texts = frame(&ctx, &mut window, &mut settings, Lang::En, vec![]);
        let reset = text_at(&texts, "Reset setting");
        click(
            &ctx,
            &mut window,
            &mut settings,
            reset,
            egui::PointerButton::Primary,
        );
        assert!(!settings.diagram && settings.grid && settings.word_wrap);
        assert_eq!(bars(&ctx, &mut window, &mut settings), 1);
    }

    /// With the theme examples, Appearance still fits: whole in the program's own window
    /// size, and inside a small screen, where it scrolls.
    #[test]
    fn appearance_fits_the_screen() {
        for (size, whole) in [
            (egui::vec2(1280.0, 820.0), true),
            (egui::vec2(800.0, 420.0), false),
        ] {
            let ctx = Context::default();
            let mut window = SettingsWindow {
                open: true,
                ..Default::default()
            };
            let mut settings = Settings::default();
            let mut files = RulesFiles::default();
            let mut schemas = SchemaFiles::new(None);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut reset_shown = false;
            // A window learns its size in its first frames.
            for _ in 0..4 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    window.show(
                        ui.ctx(),
                        &mut settings,
                        no_rules(&mut files, &mut schemas),
                        false,
                        Lang::En,
                    );
                });
                out.textures_delta.clear();
                // The last widget: not painted at all when scrolled out, or clipped.
                reset_shown = out.shapes.iter().any(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Reset to defaults" => s
                        .clip_rect
                        .contains_rect(t.galley.rect.translate(t.pos.to_vec2())),
                    _ => false,
                });
            }
            let rect = ctx
                .memory(|m| m.area_rect(window.id()))
                .expect("the window was drawn");
            assert!(
                screen.expand(1.0).contains_rect(rect),
                "{rect:?} in {screen:?}"
            );
            assert_eq!(reset_shown, whole, "in {screen:?}");
        }
    }

    /// No rules files and, without a configuration folder, no schemas.
    fn no_rules<'a>(files: &'a mut RulesFiles, schemas: &'a mut SchemaFiles) -> RulesList<'a> {
        RulesList {
            files,
            schemas: Some(schemas),
            document: None,
        }
    }

    /// Drawing every section changes no setting and closes nothing.
    #[test]
    fn drawing_the_window_changes_nothing() {
        let ctx = Context::default();
        let mut window = SettingsWindow {
            open: true,
            ..Default::default()
        };
        let mut settings = Settings::default();
        let mut files = RulesFiles::default();
        let mut schemas = SchemaFiles::new(None);
        for section in Section::ALL {
            window.section = section;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                assert_eq!(
                    window.show(
                        ui.ctx(),
                        &mut settings,
                        no_rules(&mut files, &mut schemas),
                        false,
                        crate::lang::Lang::En
                    ),
                    None
                );
            });
            out.textures_delta.clear();
            assert!(window.open);
        }
        assert_eq!(settings, Settings::default());
    }

    /// No part of Settings but the theme examples is narrower.
    const EXAMPLE_WIDTH: f32 = 110.0;

    /// LANG-15: every section of Settings in German, in the program's own window size, with
    /// a rules file in the list: nothing is cut off or lies over another text.
    #[test]
    fn every_section_fits_in_translation() {
        for lang in [Lang::De, Lang::Fr, Lang::Es] {
            assert_sections_fit(lang);
        }
    }

    fn assert_sections_fit(lang: Lang) {
        let config =
            std::env::temp_dir().join(format!("xml-atlas-{lang:?}-{}", std::process::id()));
        let folder = xml_atlas_engine::rules_folder::RulesFolder::new(&config);
        let name = folder.create().unwrap();
        folder
            .set_use_for(&name, "Bestellungen-Größe*.xml")
            .unwrap();
        for section in Section::ALL {
            let ctx = Context::default();
            ctx.set_os(egui::os::OperatingSystem::Nix);
            let mut window = SettingsWindow {
                open: true,
                section,
                ..Default::default()
            };
            let mut settings = Settings {
                references: true,
                update_last: Some(1_800_000_000),
                ..Settings::default()
            };
            let mut files = RulesFiles::new(Some(&config));
            let mut schemas = SchemaFiles::new(None);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
            let mut texts = Vec::new();
            for _ in 0..6 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    window.show(
                        ui.ctx(),
                        &mut settings,
                        no_rules(&mut files, &mut schemas),
                        false,
                        lang,
                    );
                });
                out.textures_delta.clear();
                texts.clear();
                for clipped in out.shapes {
                    collect(clipped.shape, clipped.clip_rect, &mut texts);
                }
            }
            let title = section.title(lang);
            assert!(texts.iter().any(|(t, ..)| t == title), "{title}");
            // LANG-6: the language is chosen in its own section, and nowhere else.
            assert_eq!(
                texts
                    .iter()
                    .any(|(t, ..)| t.ends_with("Language / Sprache")),
                section == Section::Localization,
                "{title}"
            );
            for (text, rect, clip) in &texts {
                // The two halves of Follow system's example cut its texts, in English too.
                if section == Section::Appearance && clip.width() < EXAMPLE_WIDTH {
                    continue;
                }
                // Sideways: a long section scrolls downwards, as in English.
                assert!(
                    clip.left() - 1.0 <= rect.left() && rect.right() <= clip.right() + 1.0,
                    "{title}: {text:?} is cut: {rect:?} in {clip:?}"
                );
            }
            // The theme examples are pictures with small texts of their own.
            if section != Section::Appearance {
                for (i, (a, rect, _)) in texts.iter().enumerate() {
                    for (b, other, _) in &texts[i + 1..] {
                        let shared = rect.intersect(*other);
                        assert!(
                            shared.width() <= 1.0 || shared.height() <= 1.0,
                            "{title}: {a:?} lies over {b:?}"
                        );
                    }
                }
            }
        }
        std::fs::remove_dir_all(&config).unwrap();
    }

    fn collect(
        shape: egui::Shape,
        clip: egui::Rect,
        out: &mut Vec<(String, egui::Rect, egui::Rect)>,
    ) {
        match shape {
            egui::Shape::Text(t) => {
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                out.push((t.galley.text().to_owned(), rect, clip));
            }
            egui::Shape::Vec(shapes) => shapes.into_iter().for_each(|s| collect(s, clip, out)),
            _ => {}
        }
    }
}
