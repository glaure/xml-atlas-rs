//! The menu bar (WIN-14, D37): File, Edit, View, Navigate, Tools and Help. An entry that does
//! not apply stays in its place, greyed out, and says why on hover.
//!
//! What each menu holds is data (`menu_model.rs`, WIN-18): `menu_items` builds it, `show`
//! draws it with egui, and `run_menu_command` does what a chosen entry asks.

use std::borrow::Cow;

use egui::{KeyboardShortcut, RichText, Ui};
use xml_atlas_engine::command::Direction;
use xml_atlas_engine::command_data;
use xml_atlas_engine::find;
use xml_atlas_engine::xml::{NONE, NodeId, NodeKind, ROOT};
use xml_atlas_engine::{DocKind, Document};

use super::{Action, App, Open, Pane};
use crate::keys;
use crate::lang::Lang;
use crate::menu_keys::{MenuPick, flip};
use crate::menu_model::{Choice, Clip, Command, Item, Mark, Menu, Toggle, WhyNot};
use crate::settings::{Layout, Style, ThemeChoice};
use crate::settings_window::Section;
use crate::split_view::{self, Action as TextAction, Side as SplitSide};
use crate::tree::{self, TreeCommand};

impl App {
    pub(super) fn menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let lang = self.lang();
        // A menu does not stay open behind another window (#167).
        if !ctx.input(|i| i.focused) {
            egui::Popup::close_all(&ctx);
        }
        // A submenu has the keys: Left and Right are its own then.
        let mut sub = false;
        self.menu_keys.before(&ctx);
        egui::MenuBar::new().ui(ui, |ui| {
            let names = [
                lang.menu_file(),
                lang.menu_edit(),
                lang.menu_view(),
                lang.menu_navigate(),
                lang.menu_tools(),
                lang.menu_help(),
            ];
            let bar = Menu::ALL.map(|menu| {
                ui.menu_button(names[menu as usize], |ui| {
                    self.show_menu(ui, menu, &mut sub)
                })
                .response
            });
            self.menu_keys.bar(&ctx, &bar, sub);
        });
    }

    /// The system's menu bar (WIN-18): made at the first frame, as winit makes a menu of its
    /// own when the program starts; handed what the menus hold when that changes, and does
    /// what was chosen in it. Each frame builds the items and compares them with the last.
    pub(super) fn sync_native_menu(&mut self, ctx: &egui::Context) {
        use crate::native_menu::{Native, plan};
        let lang = self.lang();
        let menus: Vec<(Menu, Vec<Item>)> = Menu::ALL
            .into_iter()
            .map(|menu| (menu, self.menu_items(menu)))
            .collect();
        let native = self.native_menu.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Native::new(move || ctx.request_repaint())
        });
        let current = matches!(&self.native_shown, Some((l, m, _)) if *l == lang && *m == menus);
        if !current {
            let plan = plan(lang, &menus);
            native.set(&plan.shape);
            self.native_shown = Some((lang, menus, plan));
        }
        native.keep();
        for id in native.events() {
            let command = self
                .native_shown
                .as_ref()
                .and_then(|(_, _, plan)| plan.commands.get(id))
                .cloned();
            if let Some(command) = command {
                self.run_menu_command(ctx, command);
            }
        }
    }

    /// Draws one open menu and does what was chosen in it. Only an open menu is built.
    fn show_menu(&mut self, ui: &mut Ui, menu: Menu, sub: &mut bool) {
        let items = self.menu_items(menu);
        if let Some(command) = show(ui, self.lang(), &items, sub) {
            let ctx = ui.ctx().clone();
            self.run_menu_command(&ctx, command);
        }
    }

    /// What a menu holds now: its entries, their keys and whether they apply (WIN-18).
    pub(crate) fn menu_items(&self, menu: Menu) -> Vec<Item> {
        match menu {
            Menu::File => self.file_items(),
            Menu::Edit => self.edit_items(),
            Menu::View => self.view_items(),
            Menu::Navigate => self.navigate_items(),
            Menu::Tools => self.tools_items(),
            Menu::Help => self.help_items(),
        }
    }

    fn file_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let document = self.needs_document();
        let modified = self.docs.active().is_some_and(|o| o.doc.is_modified());
        let save_why = document.or((!modified).then_some(lang.why_no_changes()));
        let converted = self
            .docs
            .active()
            .is_some_and(|o| o.doc.encoding().is_some());
        let utf8_why = document.or((!converted).then_some(lang.why_already_utf8()));
        // A comparison's tab closes too.
        let no_tab = self.docs.is_empty().then_some(lang.why_no_document());
        vec![
            Item::entry(lang.menu_file_new(), Some(keys::NEW), None, Command::New),
            Item::entry(lang.menu_file_new_json(), None, None, Command::NewJson),
            Item::entry(lang.menu_file_new_toml(), None, None, Command::NewToml),
            Item::entry(lang.menu_file_open(), Some(keys::OPEN), None, Command::Open),
            self.recent_item(),
            Item::Separator,
            Item::entry(
                lang.menu_file_save(),
                Some(keys::SAVE),
                save_why,
                Command::Save,
            ),
            Item::entry(
                lang.menu_file_save_as(),
                Some(keys::SAVE_AS),
                document,
                Command::SaveAs,
            ),
            Item::entry(
                lang.menu_file_save_utf8(),
                None,
                utf8_why,
                Command::SaveAsUtf8,
            ),
            Item::Separator,
            Item::entry(
                lang.menu_file_close(),
                Some(keys::CLOSE),
                no_tab,
                Command::Close,
            ),
            Item::Separator,
            Item::entry(
                lang.menu_file_settings(),
                Some(keys::SETTINGS),
                None,
                Command::Settings,
            ),
            Item::Separator,
            Item::entry(lang.menu_file_quit(), Some(keys::QUIT), None, Command::Quit),
        ]
    }

    /// File > Open Recent (OPEN-12): newest first, the file name with its folder beside it.
    fn recent_item(&self) -> Item {
        let lang = self.lang();
        let why = self
            .settings
            .recent
            .is_empty()
            .then_some(lang.why_no_recent());
        let mut items: Vec<Item> = self
            .settings
            .recent
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let folder = path
                    .parent()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default();
                Item::Pick {
                    label: format!("{}  {}", i + 1, super::file_name(path)),
                    detail: Some(format!("   {}", super::shorten_left(&folder, 48))),
                    hover: Some(path.display().to_string()),
                    command: Command::OpenRecent(path.clone()),
                }
            })
            .collect();
        items.push(Item::Separator);
        items.push(Item::Pick {
            label: lang.menu_file_recent_clear().to_owned(),
            detail: None,
            hover: None,
            command: Command::ClearRecent,
        });
        Item::submenu(lang.menu_file_recent(), why, items)
    }

    fn edit_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let history = self.docs.active().map(|o| &o.doc.history);
        let undo = history
            .and_then(|h| h.undo_label())
            .map(|step| crate::engine_words::step_name(lang, step));
        let redo = history
            .and_then(|h| h.redo_label())
            .map(|step| crate::engine_words::step_name(lang, step));
        let undo_text = match &undo {
            Some(step) => Cow::Owned(lang.menu_edit_undo_step(step)),
            None => Cow::Borrowed(lang.menu_edit_undo()),
        };
        let redo_text = match &redo {
            Some(step) => Cow::Owned(lang.menu_edit_redo_step(step)),
            None => Cow::Borrowed(lang.menu_edit_redo()),
        };
        let mut items = vec![
            Item::entry(
                undo_text,
                Some(keys::UNDO),
                undo.is_none().then_some(lang.why_no_undo()),
                Command::Undo,
            ),
            Item::entry(
                redo_text,
                Some(keys::REDO),
                redo.is_none().then_some(lang.why_no_redo()),
                Command::Redo,
            ),
            Item::Separator,
        ];
        items.extend(self.clipboard_items());
        items.push(Item::Separator);
        items.extend(self.find_items());
        items.push(Item::Separator);
        items.push(self.element_item());
        items
    }

    /// Cut, Copy, Paste and Select All (TEXT-17, TEXT-18). They act in the text view: it gets
    /// the keyboard back, and egui hands it the same events the keys make, on the next frame.
    fn clipboard_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let sel = self.docs.active().and_then(|o| o.text.sel);
        let document = self.needs_document();
        let selection =
            document.or((!sel.is_some_and(|s| !s.is_empty())).then_some(lang.why_no_selection()));
        [
            (lang.menu_edit_cut(), keys::CUT, selection, Clip::Cut),
            (lang.menu_edit_copy(), keys::COPY, selection, Clip::Copy),
            (lang.menu_edit_paste(), keys::PASTE, document, Clip::Paste),
            (
                lang.menu_edit_select_all(),
                keys::SELECT_ALL,
                document,
                Clip::SelectAll,
            ),
        ]
        .into_iter()
        .map(|(label, key, why, clip)| Item::entry(label, Some(key), why, Command::Clip(clip)))
        .collect()
    }

    fn find_items(&self) -> Vec<Item> {
        let lang = self.lang();
        use crate::find_bar;
        let document = self.needs_document();
        let step = document.or((!self.find.has_query()).then_some(lang.why_no_query()));
        let selected = self.docs.active().is_some_and(|o| o.selected.is_some());
        let within = document.or((!selected).then_some(lang.why_no_element()));
        vec![
            Item::entry(
                lang.menu_edit_find(),
                Some(find_bar::OPEN),
                document,
                Command::Find,
            ),
            Item::entry(
                lang.menu_edit_find_next(),
                Some(find_bar::NEXT),
                step,
                Command::FindNext,
            ),
            Item::entry(
                lang.menu_edit_find_previous(),
                Some(find_bar::PREVIOUS),
                step,
                Command::FindPrevious,
            ),
            Item::hinted(
                lang.menu_edit_find_in_element(),
                Some(find_bar::OPEN_WITHIN),
                within,
                lang.menu_edit_find_in_element_hint(),
                Command::FindInElement,
            ),
            Item::entry(
                lang.menu_edit_replace(),
                Some(find_bar::OPEN_REPLACE),
                document,
                Command::Replace,
            ),
        ]
    }

    /// Edit > Value, in a JSON or TOML document: the tree's commands (DATA-14).
    fn value_item(&self, open: &Open) -> Item {
        let lang = self.lang();
        let why = self.needs_document();
        let Some(id) = self.selected_element() else {
            let why = why.or(Some(lang.why_no_value()));
            return Item::submenu(lang.menu_edit_value(), why, Vec::new());
        };
        let allowed = command_data::allowed(&open.doc, id);
        let not = |can: bool| (!can).then_some(lang.why_not_for_value());
        let items = [
            (
                lang.menu_value_edit(),
                // No key here: the system menu of macOS would take every Enter from the text.
                None,
                TreeCommand::EditValue,
                not(allowed.value),
            ),
            (
                lang.menu_element_rename(),
                Some(keys::EDIT),
                TreeCommand::Rename,
                not(allowed.name),
            ),
            (
                lang.menu_element_delete(),
                Some(keys::DELETE),
                TreeCommand::Delete,
                not(allowed.delete),
            ),
            (
                lang.menu_element_duplicate(),
                Some(keys::DUPLICATE),
                TreeCommand::Duplicate,
                not(allowed.duplicate),
            ),
            (
                lang.menu_element_move_up(),
                Some(keys::MOVE_UP),
                TreeCommand::Move(Direction::Up),
                not(allowed.up),
            ),
            (
                lang.menu_element_move_down(),
                Some(keys::MOVE_DOWN),
                TreeCommand::Move(Direction::Down),
                not(allowed.down),
            ),
        ];
        let items = items
            .into_iter()
            .map(|(label, key, command, why)| {
                Item::entry(label, key, why, Command::Element(command))
            })
            .collect();
        Item::submenu(lang.menu_edit_value(), why, items)
    }

    /// Edit > Element: the tree's edit commands (TREE-9) on the selected element.
    fn element_item(&self) -> Item {
        let lang = self.lang();
        if let Some(open) = self.docs.active().filter(|o| o.doc.kind.is_data()) {
            return self.value_item(open);
        }
        let why = self.needs_document().or(self
            .selected_element()
            .is_none()
            .then_some(lang.why_no_element()));
        let Some((open, id)) = self.docs.active().zip(self.selected_element()) else {
            return Item::submenu(lang.menu_edit_element(), why, Vec::new());
        };
        let root = Some(id) == open.doc.index.root_element();
        let inner = root.then_some(lang.why_root_stays());
        let sibling = |direction, why| {
            inner.or((!tree::has_sibling(&open.doc, id, direction)).then_some(why))
        };
        let items = [
            (
                lang.menu_element_rename(),
                keys::EDIT,
                TreeCommand::Rename,
                None,
            ),
            (
                lang.menu_element_delete(),
                keys::DELETE,
                TreeCommand::Delete,
                inner,
            ),
            (
                lang.menu_element_duplicate(),
                keys::DUPLICATE,
                TreeCommand::Duplicate,
                inner,
            ),
            (
                lang.menu_element_move_up(),
                keys::MOVE_UP,
                TreeCommand::Move(Direction::Up),
                sibling(Direction::Up, lang.why_nothing_before()),
            ),
            (
                lang.menu_element_move_down(),
                keys::MOVE_DOWN,
                TreeCommand::Move(Direction::Down),
                sibling(Direction::Down, lang.why_nothing_after()),
            ),
        ];
        let items = items
            .into_iter()
            .map(|(label, key, command, why)| {
                Item::entry(label, Some(key), why, Command::Element(command))
            })
            .collect();
        Item::submenu(lang.menu_edit_element(), why, items)
    }

    fn view_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let document = self.needs_document();
        let settings = &self.settings;
        let layout = Item::submenu(
            lang.menu_view_layout(),
            None,
            vec![
                Item::choice(
                    Choice::Layout(Layout::GridAbove),
                    lang.switch_grid_above(),
                    settings.layout == Layout::GridAbove,
                ),
                Item::choice(
                    Choice::Layout(Layout::TextAbove),
                    lang.switch_text_above(),
                    settings.layout == Layout::TextAbove,
                ),
                Item::Separator,
                Item::hinted(
                    lang.menu_view_reset_layout(),
                    None,
                    None,
                    lang.menu_view_reset_layout_hint(),
                    Command::ResetLayout,
                ),
            ],
        );
        let attributes = self.docs.active().is_none_or(|o| o.tree.options.attributes);
        let no_document = document.is_some().then_some(lang.why_no_document());
        let mut items = vec![layout, Item::Separator];
        items.extend(self.pane_items());
        items.extend([
            Item::Separator,
            Item::switch(
                Toggle::Attributes,
                lang.switch_attributes(),
                attributes,
                no_document,
                "",
            ),
            Item::switch(
                Toggle::ExpandOnClick,
                lang.switch_expand_on_click(),
                settings.expand_on_text_click,
                None,
                lang.switch_expand_on_click_hint(),
            ),
            Item::entry(
                lang.menu_view_collapse_tree(),
                None,
                document,
                Command::CollapseTree,
            ),
            Item::Separator,
            self.wrap_item(),
            self.formatted_item(),
            self.split_item(),
            Item::Separator,
            Item::switch(
                Toggle::Toolbar,
                lang.switch_toolbar(),
                settings.toolbar,
                None,
                "",
            ),
            Item::entry(lang.menu_view_font(), None, None, Command::Font),
            self.theme_item(),
        ]);
        items
    }

    /// View: the grid or the diagram in its place, and the cell pane.
    fn pane_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let settings = &self.settings;
        let mut diagram = Item::switch(
            Toggle::Diagram,
            lang.switch_diagram(),
            settings.diagram,
            None,
            lang.switch_diagram_hint(),
        );
        if let Item::Switch { key, .. } = &mut diagram {
            *key = Some(crate::diagram::TOGGLE);
        }
        // Neither of the tree and the text can go while the other is closed (WIN-19).
        let last = |this_one: bool| {
            (this_one && !(settings.tree && settings.text)).then_some(lang.why_last_view())
        };
        vec![
            Item::switch(
                Toggle::Tree,
                lang.view_name_tree(),
                settings.tree,
                last(settings.tree),
                "",
            ),
            Item::switch(
                Toggle::Text,
                lang.view_name_text(),
                settings.text,
                last(settings.text),
                "",
            ),
            Item::switch(
                Toggle::Grid,
                lang.switch_grid(),
                settings.grid,
                None,
                lang.switch_grid_hint(),
            ),
            diagram,
            Item::switch(
                Toggle::CellPane,
                lang.switch_cell_pane(),
                settings.cell_pane,
                (!settings.grid).then_some(lang.why_no_grid()),
                "",
            ),
            Item::switch(
                Toggle::ReferencePreview,
                lang.view_name_preview(),
                settings.reference_preview,
                (!settings.references).then_some(lang.switch_preview_why()),
                lang.switch_preview_hint(),
            ),
            Item::switch(
                Toggle::PreviewTree,
                lang.view_name_preview_tree(),
                settings.preview_tree,
                (!(settings.references && settings.reference_preview)).then_some(""),
                lang.switch_preview_tree_hint(),
            ),
            Item::switch(
                Toggle::Problems,
                lang.view_name_problems(),
                settings.problems,
                None,
                "",
            ),
        ]
    }

    fn wrap_item(&self) -> Item {
        let lang = self.lang();
        let setting = self.settings.word_wrap;
        let wrap = self.docs.active().map_or(setting, |o| o.wraps(setting));
        // A tab with a choice of its own (a minified file, TEXT-23) is named so: the entry
        // then switches that tab alone.
        let own = self.docs.active().is_some_and(|o| o.wrap.is_some());
        let label = if own {
            lang.switch_wrap_tab()
        } else {
            lang.switch_wrap()
        };
        let formatted = self
            .docs
            .active()
            .is_some_and(|o| o.formatted_view.is_some());
        let mut item = Item::switch(
            Toggle::Wrap,
            label,
            wrap,
            formatted.then_some(lang.why_wrap_formatted()),
            "",
        );
        if let Item::Switch { key, .. } = &mut item {
            *key = Some(keys::WORD_WRAP);
        }
        item
    }

    /// View > Formatted view (TEXT-24): on or off in the active tab; greyed out, saying why,
    /// for a document that is not well-formed and in comparisons and merges (TEXT-42, TEXT-43).
    fn formatted_item(&self) -> Item {
        let lang = self.lang();
        let why = match self.docs.active() {
            None => Some(lang.why_no_document()),
            Some(o) if o.formatted_view.is_some() => None,
            Some(_) if self.comparing() => Some(lang.why_no_formatted_here()),
            Some(o) => match o.why_no_formatted() {
                Some(true) => Some(lang.why_formatted_not_well_formed()),
                Some(false) => Some(lang.why_no_formatted_here()),
                None => None,
            },
        };
        let on = self
            .docs
            .active()
            .is_some_and(|o| o.formatted_view.is_some());
        Item::switch(
            Toggle::Formatted,
            lang.switch_formatted(),
            on,
            why,
            lang.switch_formatted_hint(),
        )
    }

    /// View > Split (TEXT-28): the four sides, greyed out with four views, and *Close view*
    /// while there are several.
    fn split_item(&self) -> Item {
        let lang = self.lang();
        let document = self.needs_document();
        let why = document.or_else(|| {
            let merging = self.docs.active().is_some_and(|o| o.merge.is_some());
            (self.comparing() || merging || self.in_comparison_tab())
                .then_some(lang.why_no_split_here())
        });
        let count = self.docs.active().map_or(1, |o| o.views.count());
        let full = (count >= split_view::MAX_VIEWS).then_some(lang.why_four_views());
        let mut items: Vec<Item> = SplitSide::ALL
            .into_iter()
            .map(|side| Item::entry(split_label(lang, side), None, full, Command::Split(side)))
            .collect();
        if count > 1 {
            items.push(Item::Separator);
            items.push(Item::entry(
                lang.menu_close_view(),
                None,
                None,
                Command::CloseView,
            ));
        }
        Item::submenu(lang.menu_view_split(), why, items)
    }

    /// View > Theme (WIN-2, WIN-9): the mode, the styles built in and each theme file.
    fn theme_item(&self) -> Item {
        let lang = self.lang();
        let settings = &self.settings;
        let mut items: Vec<Item> = [
            (ThemeChoice::System, lang.switch_theme_system()),
            (ThemeChoice::Light, lang.switch_theme_light()),
            (ThemeChoice::Dark, lang.switch_theme_dark()),
        ]
        .into_iter()
        .map(|(value, label)| Item::choice(Choice::Theme(value), label, settings.theme == value))
        .collect();
        // The styles (WIN-9): the built-in ones, then each theme file (WIN-10).
        items.push(Item::Separator);
        let files = self
            .theme_files
            .files()
            .iter()
            .map(|f| Style::File(f.name.clone()));
        for value in Style::BUILT_IN.into_iter().chain(files) {
            let label = match &value {
                Style::XmlAtlas => lang.theme_xml_atlas(),
                Style::Classic => lang.theme_classic(),
                Style::Native => lang.theme_native(),
                file => file.file_label().unwrap_or_default(),
            }
            .to_owned();
            let selected = settings.style == value;
            items.push(Item::choice(Choice::Style(value), label, selected));
        }
        items.push(Item::Separator);
        items.push(Item::entry(
            lang.theme_save_copy(),
            None,
            None,
            Command::SaveThemeCopy,
        ));
        items.push(Item::entry(
            lang.theme_open_folder(),
            None,
            None,
            Command::OpenThemesFolder,
        ));
        Item::submenu(lang.menu_view_theme(), None, items)
    }

    fn navigate_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let document = self.needs_document();
        let tabs = document.or((self.docs.len() < 2).then_some(lang.why_one_tab()));
        let mut items = self.drill_items();
        items.extend([
            Item::Separator,
            Item::entry(
                lang.menu_navigate_reference(),
                Some(keys::GO_TO_REFERENCE),
                self.no_reference_target(),
                Command::GoToReference,
            ),
            Item::entry(
                lang.menu_navigate_line(),
                Some(crate::goto_bar::OPEN),
                document,
                Command::GoToLine,
            ),
            Item::Separator,
            Item::entry(
                lang.menu_navigate_next_tab(),
                Some(keys::NEXT_TAB),
                tabs,
                Command::NextTab,
            ),
            Item::entry(
                lang.menu_navigate_previous_tab(),
                Some(keys::PREVIOUS_TAB),
                tabs,
                Command::PreviousTab,
            ),
            Item::Separator,
        ]);
        items.extend(self.bookmark_items());
        items
    }

    /// Drill Up and Drill Down (TREE-10).
    fn drill_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let document = self.needs_document();
        let at = self.docs.active().zip(self.selected_element());
        let up = document.or(match at {
            None => Some(lang.why_no_element()),
            Some((open, id)) => matches!(open.doc.index.node(id).parent, ROOT | NONE)
                .then_some(lang.why_no_parent()),
        });
        let down = document.or(match at {
            None => Some(lang.why_no_element()),
            Some((open, id)) => {
                let idx = &open.doc.index;
                (!idx
                    .children(id)
                    .any(|c| idx.node(c).kind == NodeKind::Element))
                .then_some(lang.why_no_children())
            }
        });
        vec![
            Item::entry(
                lang.menu_navigate_drill_up(),
                Some(keys::DRILL_UP),
                up,
                Command::DrillUp,
            ),
            Item::entry(
                lang.menu_navigate_drill_down(),
                Some(keys::DRILL_DOWN),
                down,
                Command::DrillDown,
            ),
        ]
    }

    /// The bookmarks (TREE-15).
    fn bookmark_items(&self) -> Vec<Item> {
        let lang = self.lang();
        use crate::bookmarks;
        let marks = self.docs.active().map_or(0, |o| o.doc.bookmarks.len());
        let document = self.needs_document();
        let marked = document.or((marks == 0).then_some(lang.why_no_marks()));
        type Entry = (&'static str, Option<KeyboardShortcut>, WhyNot, Mark);
        let entries: [Entry; 4] = [
            (
                lang.menu_navigate_bookmark_toggle(),
                Some(bookmarks::TOGGLE),
                document,
                Mark::Toggle,
            ),
            (
                lang.menu_navigate_bookmark_next(),
                Some(bookmarks::NEXT),
                marked,
                Mark::Next,
            ),
            (
                lang.menu_navigate_bookmark_last(),
                Some(bookmarks::PREVIOUS),
                marked,
                Mark::Previous,
            ),
            (
                lang.menu_navigate_bookmark_clear(),
                None,
                marked,
                Mark::Clear,
            ),
        ];
        entries
            .into_iter()
            .map(|(label, key, why, mark)| Item::entry(label, key, why, Command::Bookmark(mark)))
            .collect()
    }

    fn tools_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let document = self.needs_document();
        let xml = self.needs_xml();
        let compare = document;
        // Format and Compact change white space, which TOML's comments and blank lines
        // must keep (DATA-11).
        let format = document.or_else(|| {
            self.docs
                .active()
                .is_some_and(|o| o.doc.kind == DocKind::Toml)
                .then_some(self.lang().why_toml_no_format())
        });
        // The file's history needs a file; whether git has it is told in the window that
        // lists it (DIFF-12).
        let unsaved = compare.or_else(|| {
            let saved = self.docs.active().is_some_and(|o| o.doc.path.is_some());
            (!saved).then_some(lang.why_no_file())
        });
        let settings = &self.settings;
        let references = Item::submenu(
            lang.menu_tools_references(),
            None,
            vec![
                Item::switch(
                    Toggle::References,
                    lang.switch_references(),
                    settings.references,
                    None,
                    lang.switch_references_hint(),
                ),
                Item::Indented(vec![
                    Item::switch(
                        Toggle::ReferencePreview,
                        lang.switch_preview(),
                        settings.reference_preview,
                        (!settings.references).then_some(lang.switch_preview_why()),
                        lang.switch_preview_hint(),
                    ),
                    // Greyed out without a reason of its own, as before.
                    Item::switch(
                        Toggle::PreviewTree,
                        lang.switch_preview_tree(),
                        settings.preview_tree,
                        (!(settings.references && settings.reference_preview)).then_some(""),
                        lang.switch_preview_tree_hint(),
                    ),
                ]),
                Item::Separator,
                Item::hinted(
                    lang.menu_tools_rules_files(),
                    None,
                    None,
                    lang.menu_tools_rules_files_hint(),
                    Command::RulesFiles,
                ),
            ],
        );
        vec![
            Item::hinted(
                lang.menu_tools_xpath(),
                Some(crate::xpath_bar::OPEN),
                xml,
                lang.menu_tools_xpath_hint(),
                Command::XPath,
            ),
            Item::hinted(
                lang.menu_tools_compare(),
                None,
                compare,
                lang.menu_tools_compare_hint(),
                Command::Compare,
            ),
            // DIFF-43: the active tab with the one chosen beside it by Ctrl+click.
            Item::hinted(
                lang.menu_tools_compare_tabs(),
                Some(keys::COMPARE_TABS),
                self.why_not_compare_tabs(),
                lang.menu_tools_compare_tabs_hint(),
                Command::CompareTabs,
            ),
            Item::hinted(
                lang.menu_tools_compare_revision(),
                None,
                unsaved,
                lang.menu_tools_compare_revision_hint(),
                Command::CompareRevision,
            ),
            Item::hinted(
                lang.menu_tools_merge(),
                None,
                None,
                lang.menu_tools_merge_hint(),
                Command::Merge,
            ),
            Item::Separator,
            Item::entry(
                lang.menu_tools_format(),
                Some(keys::FORMAT),
                format,
                Command::Format,
            ),
            Item::entry(lang.menu_tools_compact(), None, format, Command::Compact),
            Item::entry(
                lang.menu_tools_format_options(),
                None,
                None,
                Command::FormatOptions,
            ),
            Item::Separator,
            references,
        ]
    }

    fn help_items(&self) -> Vec<Item> {
        let lang = self.lang();
        let why = self.updates.running().then_some(lang.why_check_running());
        vec![
            Item::entry(
                lang.menu_help_guide(),
                Some(keys::HELP),
                None,
                Command::Guide,
            ),
            Item::entry(lang.menu_help_updates(), None, why, Command::Updates),
            Item::entry(lang.menu_help_about(), None, None, Command::About),
        ]
    }

    /// Does what a chosen entry asks (WIN-18).
    pub(crate) fn run_menu_command(&mut self, ctx: &egui::Context, command: Command) {
        use crate::bookmarks;
        match command {
            Command::New => {
                self.new_document();
            }
            Command::NewJson => {
                self.add_document(Document::untitled_json());
            }
            Command::NewToml => {
                self.add_document(Document::untitled_toml());
            }
            Command::Open => {
                self.pick_file(ctx);
            }
            Command::OpenRecent(path) => {
                self.open_file(ctx, path);
            }
            Command::ClearRecent => {
                self.settings.recent.clear();
            }
            Command::Save => {
                self.save();
            }
            Command::SaveAs => {
                self.save_as();
            }
            Command::SaveAsUtf8 => {
                self.save_as_utf8(None);
            }
            Command::Close => {
                self.close_tab(ctx);
            }
            Command::Settings => {
                self.settings_window.open();
            }
            Command::Quit => {
                self.request(ctx, Action::Quit);
            }
            Command::Undo => {
                self.undo();
            }
            Command::Redo => {
                self.redo();
            }
            Command::Clip(clip) => {
                let command = match clip {
                    Clip::Cut => Some(egui::ViewportCommand::RequestCut),
                    Clip::Copy => Some(egui::ViewportCommand::RequestCopy),
                    Clip::Paste => Some(egui::ViewportCommand::RequestPaste),
                    Clip::SelectAll => None,
                };
                self.clipboard(ctx, command);
            }
            Command::Find => {
                self.find.open(self.docs.active_mut());
            }
            Command::FindNext | Command::FindPrevious => {
                let direction = if command == Command::FindNext {
                    find::Direction::Forward
                } else {
                    find::Direction::Backward
                };
                if let Some(open) = self.docs.active_mut() {
                    self.find.step(open, direction);
                }
            }
            Command::FindInElement => {
                if let Some(open) = self.docs.active_mut() {
                    self.find.open_within(open);
                }
            }
            Command::Replace => {
                self.find.open_replace();
            }
            Command::Element(command) => {
                self.element_command(command);
            }
            Command::ResetLayout => {
                self.settings.panes = Default::default();
            }
            Command::CollapseTree => {
                if let Some(open) = self.docs.active_mut() {
                    open.tree.collapse_all(&open.doc);
                }
            }
            Command::Split(side) => {
                if let Some(open) = self.docs.active_mut() {
                    open.split_text(side);
                }
            }
            Command::CloseView => {
                if let Some(open) = self.docs.active_mut() {
                    open.close_text_view();
                }
            }
            Command::Font => {
                self.font_dialog = Some(crate::fonts::FontDialog::new(&self.settings.text_font));
            }
            Command::SaveThemeCopy => {
                self.save_theme_copy();
            }
            Command::OpenThemesFolder => {
                self.open_themes_folder();
            }
            Command::Switch(toggle, on) => {
                self.switch(toggle, on);
            }
            Command::Choose(Choice::Layout(value)) => {
                self.settings.layout = value;
            }
            Command::Choose(Choice::Theme(value)) => {
                self.settings.theme = value;
            }
            Command::Choose(Choice::Style(value)) => {
                self.settings.style = value;
            }
            Command::DrillUp => {
                if let Some(open) = self.docs.active_mut() {
                    crate::nav::drill_up(open);
                }
            }
            Command::DrillDown => {
                if let Some(open) = self.docs.active_mut() {
                    crate::nav::drill_down(open);
                }
            }
            Command::GoToReference => {
                if let Some(open) = self.docs.active_mut() {
                    crate::ref_preview::go_to_target(open);
                }
            }
            Command::GoToLine => {
                self.goto.open();
            }
            Command::NextTab => {
                self.switch_tab(false);
            }
            Command::PreviousTab => {
                self.switch_tab(true);
            }
            Command::Bookmark(mark) => {
                if let Some(open) = self.docs.active_mut() {
                    match mark {
                        Mark::Toggle => bookmarks::toggle(open),
                        Mark::Next => bookmarks::step(open, true),
                        Mark::Previous => bookmarks::step(open, false),
                        Mark::Clear => bookmarks::clear(open),
                    }
                }
            }
            Command::XPath => {
                self.xpath.open();
            }
            Command::Compare => {
                self.compare_with(ctx);
            }
            Command::CompareTabs => {
                self.compare_chosen_tabs(ctx);
            }
            Command::CompareRevision => {
                self.compare_with_revision(ctx);
            }
            Command::Merge => {
                self.ask_for_merge();
            }
            Command::Format => {
                self.format_document();
            }
            Command::Compact => {
                self.compact_document();
            }
            Command::FormatOptions => {
                self.format_dialog = Some(self.settings.format);
            }
            Command::RulesFiles => {
                self.settings_window.show_section(Section::References);
            }
            Command::Guide => {
                self.help.guide = true;
            }
            Command::Updates => {
                self.check_for_updates_now(ctx);
            }
            Command::About => {
                self.help.about.open = true;
            }
        }
    }

    /// A switch of a menu is set to `on`.
    pub(super) fn switch(&mut self, toggle: Toggle, on: bool) {
        match toggle {
            Toggle::Tree => self.settings.show_tree(on),
            Toggle::Text => self.settings.show_text(on),
            Toggle::Problems => self.settings.problems = on,
            Toggle::Attributes => {
                // A view setting: for every tab.
                for open in self.docs.iter_mut() {
                    open.tree.set_attributes(on);
                }
                self.settings.tree_attributes = on;
            }
            Toggle::ExpandOnClick => self.settings.expand_on_text_click = on,
            Toggle::Grid => self.settings.show_grid(on),
            Toggle::Diagram => self.settings.show_diagram(on),
            Toggle::CellPane => self.settings.cell_pane = on,
            Toggle::Wrap => self.toggle_wrap(),
            Toggle::Formatted => self.toggle_formatted(),
            Toggle::Toolbar => self.settings.toolbar = on,
            Toggle::References => self.settings.references = on,
            Toggle::ReferencePreview => self.settings.reference_preview = on,
            Toggle::PreviewTree => self.settings.preview_tree = on,
        }
    }

    /// Runs `command` on the selected element as its tree row does. The tree shows the row
    /// and gets the arrow keys.
    fn element_command(&mut self, command: TreeCommand) {
        let Some(id) = self.selected_element() else {
            return;
        };
        if let Some(open) = self.docs.active_mut() {
            open.tree.reveal(&open.doc, id);
            open.keys = Pane::Tree;
            tree::run(open, xml_atlas_engine::tree::Row::Node(id), command);
        }
    }

    /// Why a command on the document shown cannot be used: there is none, or the tab is a
    /// comparison of two tabs, which has none of its own (DIFF-44).
    pub(super) fn needs_document(&self) -> WhyNot {
        if self.docs.is_empty() {
            Some(self.lang().why_no_document())
        } else if self.in_comparison_tab() {
            Some(self.lang().why_no_document_here())
        } else {
            None
        }
    }

    /// [`needs_document`](Self::needs_document), and an XML document: XPath and the comparison
    /// are for XML, not for JSON (DATA-12).
    pub(super) fn needs_xml(&self) -> WhyNot {
        self.needs_document().or_else(|| {
            self.docs
                .active()
                .is_some_and(|o| o.doc.kind != DocKind::Xml)
                .then_some(self.lang().why_xml_only())
        })
    }

    fn selected_element(&self) -> Option<NodeId> {
        self.docs.active().and_then(|o| o.selected)
    }

    /// Why Go to reference target (REF-3) cannot be tried. Whether the selection is a
    /// reference is told when it is chosen.
    fn no_reference_target(&self) -> WhyNot {
        let lang = self.lang();
        let Some(open) = self.docs.active() else {
            return Some(lang.why_no_document());
        };
        if open.selected.is_none() {
            Some(lang.why_no_element())
        } else if !self.settings.references {
            Some(lang.why_references_off())
        } else {
            open.rules().is_none().then_some(lang.why_no_rules())
        }
    }
}

/// What drawing the items found out.
#[derive(Default)]
struct Shown {
    chosen: Option<Command>,
    /// An entry of a list was chosen: the menu it is in closes once the submenu is drawn.
    close: bool,
}

/// Draws `items` in a menu with egui, and gives the command that was chosen. `has_keys` is set
/// while a submenu is open or its name has the keyboard.
pub(super) fn show(
    ui: &mut Ui,
    lang: Lang,
    items: &[Item],
    has_keys: &mut bool,
) -> Option<Command> {
    let mut shown = Shown::default();
    draw(ui, lang, items, has_keys, &mut shown);
    shown.chosen
}

fn draw(ui: &mut Ui, lang: Lang, items: &[Item], has_keys: &mut bool, shown: &mut Shown) {
    for item in items {
        match item {
            Item::Separator => {
                ui.separator();
            }
            Item::Entry {
                label,
                key,
                why,
                hint,
                command,
            } => {
                if hinted(ui, lang, label, key.as_ref(), *why, hint) {
                    shown.chosen = Some(command.clone());
                }
            }
            Item::Switch {
                toggle,
                label,
                key,
                on,
                why,
                hint,
            } => {
                let mut value = *on;
                let enabled = why.is_none();
                let check = match key {
                    Some(key) => {
                        let key = keys::text(ui.ctx(), lang, key);
                        ui.add_enabled(
                            enabled,
                            egui::Checkbox::new(
                                &mut value,
                                (
                                    label.as_ref(),
                                    egui::Atom::grow(),
                                    RichText::new(key).weak(),
                                ),
                            ),
                        )
                    }
                    None => {
                        ui.add_enabled(enabled, egui::Checkbox::new(&mut value, label.as_ref()))
                    }
                };
                // A reason that is empty greys the switch out and says nothing.
                let check = match why {
                    Some(why) if !why.is_empty() => check.on_disabled_hover_text(*why),
                    _ => check,
                };
                let check = if hint.is_empty() {
                    check
                } else {
                    check.on_hover_text(*hint)
                };
                if check.changed() | flip(&check, &mut value) {
                    shown.chosen = Some(Command::Switch(*toggle, value));
                }
            }
            Item::Choice {
                choice,
                label,
                selected,
            } => {
                let radio = ui.radio(*selected, label.as_ref());
                if radio.picked() && !*selected {
                    shown.chosen = Some(Command::Choose(choice.clone()));
                }
            }
            Item::Pick {
                label,
                detail,
                hover,
                command,
            } => {
                let response = match detail {
                    Some(detail) => ui.add(
                        egui::Button::new((RichText::new(label), RichText::new(detail).weak()))
                            .wrap_mode(egui::TextWrapMode::Extend),
                    ),
                    None => ui.button(label),
                };
                let response = match hover {
                    Some(hover) => response.on_hover_text(hover),
                    None => response,
                };
                if response.picked() {
                    shown.chosen = Some(command.clone());
                    shown.close = true;
                }
            }
            Item::Submenu { label, why, items } => {
                submenu(ui, label, *why, has_keys, |ui| {
                    draw(ui, lang, items, &mut false, shown);
                });
                if std::mem::take(&mut shown.close) {
                    ui.close();
                }
            }
            Item::Indented(items) => {
                ui.indent("menu-indent", |ui| draw(ui, lang, items, has_keys, shown));
            }
        }
    }
}

/// The name of a side of a split (TEXT-28).
fn split_label(lang: Lang, side: SplitSide) -> &'static str {
    match side {
        SplitSide::Up => lang.menu_split_up(),
        SplitSide::Down => lang.menu_split_down(),
        SplitSide::Left => lang.menu_split_left(),
        SplitSide::Right => lang.menu_split_right(),
    }
}

/// A menu entry, with its key. True when it was chosen; the menu closes then.
fn entry(
    ui: &mut Ui,
    lang: Lang,
    label: &str,
    shortcut: Option<&KeyboardShortcut>,
    why_not: WhyNot,
) -> bool {
    hinted(ui, lang, label, shortcut, why_not, "")
}

/// The text's right-click menu (TEXT-33): Cut, Copy, Paste and Select All, then *Split*
/// and, with several views, *Close view*.
pub(super) fn text_menu(ui: &mut Ui, lang: Lang, open: &Open) -> Option<TextAction> {
    let mut asked = None;
    let selection =
        (!open.text.sel.is_some_and(|s| !s.is_empty())).then_some(lang.why_no_selection());
    for (label, shortcut, why, command) in [
        (
            lang.menu_edit_cut(),
            keys::CUT,
            selection,
            Some(egui::ViewportCommand::RequestCut),
        ),
        (
            lang.menu_edit_copy(),
            keys::COPY,
            selection,
            Some(egui::ViewportCommand::RequestCopy),
        ),
        (
            lang.menu_edit_paste(),
            keys::PASTE,
            None,
            Some(egui::ViewportCommand::RequestPaste),
        ),
        (lang.menu_edit_select_all(), keys::SELECT_ALL, None, None),
    ] {
        if entry(ui, lang, label, Some(&shortcut), why) {
            asked = Some(TextAction::Clipboard(command));
        }
    }
    ui.separator();
    let mut sub = false;
    submenu(ui, lang.menu_view_split(), None, &mut sub, |ui| {
        if let Some(a) = split_entries(ui, lang, Some(open), false) {
            asked = Some(a);
        }
    });
    if open.views.count() > 1 && entry(ui, lang, lang.menu_close_view(), None, None) {
        asked = Some(TextAction::Close);
    }
    asked
}

/// Split Up, Down, Left and Right (TEXT-28), greyed out with four views; with `close`, also
/// *Close view* while there are several.
fn split_entries(ui: &mut Ui, lang: Lang, open: Option<&Open>, close: bool) -> Option<TextAction> {
    let count = open.map_or(1, |o| o.views.count());
    let full = (count >= split_view::MAX_VIEWS).then_some(lang.why_four_views());
    let mut asked = None;
    for side in SplitSide::ALL {
        if entry(ui, lang, split_label(lang, side), None, full) {
            asked = Some(TextAction::Split(side));
        }
    }
    if close && count > 1 {
        ui.separator();
        if entry(ui, lang, lang.menu_close_view(), None, None) {
            asked = Some(TextAction::Close);
        }
    }
    asked
}

/// [`entry`] with a hint on hover while it applies.
fn hinted(
    ui: &mut Ui,
    lang: Lang,
    label: &str,
    shortcut: Option<&KeyboardShortcut>,
    why_not: WhyNot,
    hint: &str,
) -> bool {
    let mut button = egui::Button::new(label);
    if let Some(shortcut) = shortcut {
        button = button.shortcut_text(keys::text(ui.ctx(), lang, shortcut));
    }
    let mut response = ui.add_enabled(why_not.is_none(), button);
    if !hint.is_empty() {
        response = response.on_hover_text(hint);
    }
    if let Some(why) = why_not {
        response = response.on_disabled_hover_text(why);
    }
    let chosen = response.picked();
    if chosen {
        ui.close();
    }
    chosen
}

/// A submenu. Sets `has_keys` while it is open or its name has the keyboard: Left and Right
/// are its own then.
fn submenu(
    ui: &mut Ui,
    label: &str,
    why_not: WhyNot,
    has_keys: &mut bool,
    content: impl FnOnce(&mut Ui),
) {
    ui.add_enabled_ui(why_not.is_none(), |ui| {
        let button = ui.menu_button(label, content);
        *has_keys |= button.response.has_focus() || button.inner.is_some();
        if let Some(why) = why_not {
            button.response.on_disabled_hover_text(why);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tab_name;
    use crate::lang::LanguageChoice;
    use crate::settings::Settings;
    use egui::{Event, Pos2, Rect};
    use xml_atlas_engine::Edit;
    use xml_atlas_engine::{DocKind, Document};

    const SRC: &str = "\u{feff}<r>\r\n  <a>Zoë</a>\r\n  <b><c/></b>\r\n</r>\r\n";

    /// The menu bar in a window of its own; only the menu is drawn, so no settings are
    /// written.
    struct Bar {
        ctx: egui::Context,
        app: App,
        /// Whether the tree is drawn under the menu too.
        tree: bool,
        /// Or the grid.
        grid: bool,
        /// Or the text views.
        text: bool,
        /// The texts of the last frame, with where they are.
        texts: Vec<(String, Rect)>,
    }

    impl Bar {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut app = App::new(&cc, Vec::new(), None);
            app.settings = Settings::default();
            Self {
                ctx,
                app,
                tree: false,
                grid: false,
                text: false,
                texts: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 900.0))),
                ..Default::default()
            };
            let app = &mut self.app;
            let (tree, grid, text, lang) = (self.tree, self.grid, self.text, app.lang());
            let mut out = self.ctx.run_ui(input, |ui| {
                egui::Panel::top("menu").show(ui, |ui| app.menu(ui));
                if let Some(open) = app.docs.active_mut().filter(|_| tree) {
                    egui::CentralPanel::default().show(ui, |ui| tree::show(ui, open, None, lang));
                }
                if let Some(open) = app.docs.active_mut().filter(|_| grid) {
                    open.scan_grid(ui.ctx());
                    egui::CentralPanel::default().show(ui, |ui| crate::grid::show(ui, open, lang));
                }
                if let Some(open) = app.docs.active_mut().filter(|_| text) {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let font = egui::FontId::monospace(13.0);
                        let menu = |ui: &mut Ui, open: &Open| text_menu(ui, lang, open);
                        let options = Default::default();
                        let _ = split_view::show(ui, open, &options, false, &font, menu);
                    });
                }
            });
            out.textures_delta.clear();
            self.texts.clear();
            for clipped in out.shapes {
                collect(clipped.shape, &mut self.texts);
            }
        }

        fn settle(&mut self) {
            for _ in 0..4 {
                self.frame(Vec::new());
            }
        }

        fn at(&self, text: &str) -> Pos2 {
            let found = self.texts.iter().find(|(t, _)| t == text);
            found
                .unwrap_or_else(|| panic!("no {text:?} in {:?}", self.names()))
                .1
                .center()
        }

        fn point_at(&mut self, text: &str) {
            let pos = self.at(text);
            self.frame(vec![Event::PointerMoved(pos)]);
            self.settle();
        }

        fn right_click(&mut self, text: &str) {
            let pos = self.at(text);
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(pos)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.settle();
        }

        fn click(&mut self, text: &str) {
            let pos = self.at(text);
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(pos)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.settle();
        }

        fn press(&mut self, key: egui::Key) {
            let event = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![event(true)]);
            self.frame(vec![event(false)]);
            // A menu opened from the keys is entered some frames later.
            for _ in 0..3 {
                self.settle();
            }
        }

        fn shows(&self, text: &str) -> bool {
            self.texts.iter().any(|(t, _)| t == text)
        }

        /// The text of the entry that has the keyboard.
        fn focused(&self) -> Option<&str> {
            let id = self.ctx.memory(|m| m.focused())?;
            let rect = self.ctx.read_response(id)?.rect;
            let inside = |r: &Rect| rect.contains(r.center());
            let found = self.texts.iter().find(|(_, r)| inside(r));
            found.map(|(t, _)| t.as_str())
        }

        fn names(&self) -> Vec<&str> {
            self.texts.iter().map(|(t, _)| t.as_str()).collect()
        }

        /// The texts below the bar, without the keys, from top to bottom.
        fn entries(&self) -> Vec<&str> {
            let bar = self.at("Help").y + 10.0;
            let mut entries: Vec<&(String, Rect)> = self
                .texts
                .iter()
                .filter(|(t, r)| r.center().y > bar && !is_key(t))
                .collect();
            entries.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
            entries.iter().map(|(t, _)| t.as_str()).collect()
        }
    }

    /// A key's text: with modifiers, however the platform names them, a `+` joins them,
    /// which no entry's name has; or it is a function key.
    fn is_key(text: &str) -> bool {
        let function = |t: &str| t.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
        text.contains('+') || function(text)
    }

    fn collect(shape: egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                out.push((t.galley.text().to_owned(), rect));
            }
            egui::Shape::Vec(shapes) => shapes.into_iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }

    fn with_document() -> Bar {
        let mut bar = Bar::new();
        bar.app
            .add_document(Document::from_bytes(SRC.as_bytes().to_vec()));
        bar.settle();
        bar
    }

    /// WIN-14: the six menus and their entries, in order, also without a document, when
    /// entries are greyed out and none vanishes.
    #[test]
    fn the_six_menus_hold_their_entries_with_or_without_a_document() {
        let expected: [(&str, &[&str]); 6] = [
            (
                "File",
                &[
                    "New",
                    "New JSON",
                    "New TOML",
                    "Open…",
                    "Open Recent",
                    "Save",
                    "Save As…",
                    "Save as UTF-8",
                    "Close",
                    "Settings…",
                    "Quit",
                ],
            ),
            (
                "Edit",
                &[
                    "Undo",
                    "Redo",
                    "Cut",
                    "Copy",
                    "Paste",
                    "Select All",
                    "Find…",
                    "Find next",
                    "Find previous",
                    "Find in element…",
                    "Replace…",
                    "Element",
                ],
            ),
            (
                "View",
                &[
                    "Layout",
                    "Tree",
                    "Text",
                    "Grid",
                    "Diagram",
                    "Cell pane beside the grid (experiment)",
                    "Preview",
                    "Preview tree",
                    "Problems",
                    "Attributes in the tree",
                    "Expand the tree on a click in the text",
                    "Collapse the tree",
                    "Word wrap",
                    "Formatted view",
                    "Split",
                    "Toolbar",
                    "Font…",
                    "Theme",
                ],
            ),
            (
                "Navigate",
                &[
                    "Drill Up",
                    "Drill Down",
                    "Go to reference target",
                    "Go to line…",
                    "Next tab",
                    "Previous tab",
                    "Toggle Bookmark",
                    "Next Bookmark",
                    "Last Bookmark",
                    "Clear all Bookmarks",
                ],
            ),
            (
                "Tools",
                &[
                    "XPath…",
                    "Compare with…",
                    "Compare tabs",
                    "Compare with revision…",
                    "Merge files…",
                    "Format",
                    "Compact",
                    "Format options…",
                    "References",
                ],
            ),
            (
                "Help",
                &["XML Atlas Help", "Check for updates now", "About XML Atlas"],
            ),
        ];
        // As macOS too, wherever the test runs: it names the keys differently.
        use egui::os::OperatingSystem;
        for (os, document) in [OperatingSystem::Nix, OperatingSystem::Mac]
            .into_iter()
            .flat_map(|os| [(os, false), (os, true)])
        {
            for (menu, entries) in &expected {
                let mut bar = if document {
                    with_document()
                } else {
                    Bar::new()
                };
                bar.ctx.set_os(os);
                bar.settle();
                bar.click(menu);
                // The checkboxes' keys sit in their own atoms and are left out too.
                assert_eq!(
                    bar.entries(),
                    *entries,
                    "{menu}, document: {document}, {os:?}"
                );
            }
        }
    }

    /// The submenus open from the pointer, and their commands act: Edit > Element on the
    /// selected element, References and Layout with what View held before.
    #[test]
    fn submenus_hold_their_entries_and_act() {
        let mut bar = with_document();
        let b = xml_atlas_engine::command::resolve(&bar.app.docs.active().unwrap().doc, "/r/b")
            .unwrap();
        bar.app.docs.active_mut().unwrap().select(b);
        bar.click("Edit");
        bar.point_at("Element");
        for entry in ["Rename", "Delete", "Duplicate", "Move up", "Move down"] {
            bar.at(entry);
        }
        bar.click("Move up");
        let source =
            |bar: &Bar| String::from_utf8(bar.app.docs.active().unwrap().doc.src.to_vec()).unwrap();
        let moved = source(&bar);
        assert!(
            moved.find("<b>").unwrap() < moved.find("<a>").unwrap(),
            "{moved}"
        );
        assert!(moved.starts_with("\u{feff}<r>\r\n"));
        assert_eq!(bar.app.docs.active().unwrap().keys, Pane::Tree);

        bar.click("Tools");
        bar.point_at("References");
        for entry in ["Resolve references", "Preview tree", "Rules files…"] {
            bar.at(entry);
        }
        bar.click("Rules files…");
        assert!(bar.app.settings_window.open && bar.app.settings_window.shows_references());

        bar.click("View");
        bar.point_at("Layout");
        for entry in ["Grid above text", "Text above grid", "Reset layout"] {
            bar.at(entry);
        }
        bar.click("Grid above text");
        assert_eq!(bar.app.settings.layout, Layout::GridAbove);
    }

    /// #167 with D37's submenus: the arrows enter a submenu and leave it again, and only
    /// outside it do Left and Right move along the bar.
    #[test]
    fn the_arrows_enter_and_leave_a_submenu() {
        use egui::Key;
        let mut bar = with_document();
        bar.click("Tools");
        // A pointer left on a name would reopen that menu.
        bar.frame(vec![Event::PointerGone]);
        for _ in 0..8 {
            if bar.focused() == Some("References") {
                break;
            }
            bar.press(Key::ArrowDown);
        }
        assert_eq!(bar.focused(), Some("References"));
        bar.press(Key::ArrowRight);
        assert!(bar.shows("Rules files…"), "{:?}", bar.names());
        assert!(!bar.shows("About XML Atlas"), "moved along the bar instead");
        bar.press(Key::ArrowLeft);
        assert_eq!(bar.focused(), Some("References"));
        assert!(
            !bar.shows("Rules files…") && bar.shows("Compact"),
            "{:?}",
            bar.names()
        );
        // From an entry that is no submenu: the next menu.
        bar.press(Key::ArrowUp);
        bar.press(Key::ArrowRight);
        assert!(bar.shows("About XML Atlas"), "{:?}", bar.names());
    }

    /// Edit > Element > Rename leaves the keyboard in the tree's name field, and Enter
    /// renames, also when the menu has a focus to give back after Alt: the field, drawn
    /// after the menu, asks last.
    #[test]
    fn rename_from_the_menu_keeps_its_field() {
        let mut bar = with_document();
        bar.tree = true;
        let doc = &bar.app.docs.active().unwrap().doc;
        let a = xml_atlas_engine::command::resolve(doc, "/r/a").unwrap();
        bar.app.docs.active_mut().unwrap().select(a);
        bar.settle();
        bar.click("Edit");
        bar.point_at("Element");
        // As if Alt had opened the menu while something else had the keyboard.
        bar.app
            .menu_keys
            .remember_focus(egui::Id::unique("elsewhere"));
        bar.click("Rename");
        bar.frame(vec![Event::Text("x".into())]);
        bar.press(egui::Key::Enter);
        let src = bar.app.docs.active().unwrap().doc.src.to_vec();
        let src = String::from_utf8(src).unwrap();
        assert!(src.contains("x>Zoë</") && !src.contains("<a>"), "{src}");
    }

    /// Every text drawn is whole and none lies over another (LANG-15).
    fn assert_nothing_cut(bar: &Bar, what: &str) {
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 900.0));
        for (i, (text, rect)) in bar.texts.iter().enumerate() {
            assert!(
                screen.contains_rect(*rect),
                "{what}: {text:?} at {rect:?} leaves the window"
            );
            for (other, their) in &bar.texts[i + 1..] {
                let shared = rect.intersect(*their);
                let overlap = shared.width() > 1.0 && shared.height() > 1.0;
                // An open submenu lies over its menu.
                let layered = what.contains('>');
                assert!(layered || !overlap, "{what}: {text:?} lies over {other:?}");
            }
        }
    }

    /// LANG-1, LANG-9, LANG-15: the menus in German, with German key names.
    #[test]
    fn the_menus_are_german_when_chosen() {
        let expected: [(&str, &[&str]); 6] = [
            ("Datei", &["Neu", "Öffnen…", "Speichern unter…", "Beenden"]),
            (
                "Bearbeiten",
                &["Rückgängig", "Alles auswählen", "Weitersuchen", "Element"],
            ),
            (
                "Ansicht",
                &["Anordnung", "Tabelle", "Zeilenumbruch", "Farbschema"],
            ),
            (
                "Navigieren",
                &[
                    "Ebene höher",
                    "Gehe zu Zeile…",
                    "Alle Lesezeichen entfernen",
                ],
            ),
            ("Extras", &["Formatieren", "Kompakt", "Verweise"]),
            ("Hilfe", &["Hilfe zu XML Atlas", "Über XML Atlas"]),
        ];
        for (menu, entries) in expected {
            let mut bar = with_document();
            bar.app.settings.language = LanguageChoice::German;
            bar.ctx.set_os(egui::os::OperatingSystem::Nix);
            bar.settle();
            bar.click(menu);
            for entry in entries {
                bar.at(entry);
            }
            for (text, _) in &bar.texts {
                assert!(!text.contains("Ctrl"), "{menu}: {text}");
            }
            assert_nothing_cut(&bar, menu);
            if menu == "Datei" {
                bar.at("Strg+Umschalt+S");
            }
        }
    }

    #[test]
    fn french_and_spanish_menus_fit() {
        for choice in [LanguageChoice::French, LanguageChoice::Spanish] {
            let lang = choice.language(None);
            for (menu, entry) in [
                (lang.menu_file(), lang.menu_file_new()),
                (lang.menu_edit(), lang.menu_edit_select_all()),
                (lang.menu_view(), lang.menu_view_layout()),
                (lang.menu_navigate(), lang.menu_navigate_drill_up()),
                (lang.menu_tools(), lang.menu_tools_format()),
                (lang.menu_help(), lang.menu_help_guide()),
            ] {
                let mut bar = with_document();
                bar.app.settings.language = choice;
                bar.settle();
                bar.click(menu);
                bar.at(entry);
                assert_nothing_cut(&bar, menu);
            }
        }
    }

    /// LANG-8: a new language applies at once and leaves the document, its changes and its
    /// undo history as they are.
    #[test]
    fn a_new_language_applies_at_once_and_changes_nothing_else() {
        let mut bar = with_document();
        let open = bar.app.docs.active_mut().unwrap();
        open.type_edit(
            Edit::new(xml_atlas_engine::StepName::Other("Type".into())).replace(3..3, " "),
        )
        .unwrap();
        let before = open.doc.src.to_vec();
        bar.settle();
        bar.at("File");
        bar.app.settings.language = LanguageChoice::German;
        bar.settle();
        bar.at("Datei");
        assert!(!bar.shows("File"));
        let open = bar.app.docs.active().unwrap();
        assert_eq!(open.doc.src.to_vec(), before);
        assert!(open.doc.is_modified());
        let step = open.doc.history.undo_label().map(ToString::to_string);
        assert_eq!(step.as_deref(), Some("Type"));
        // The step's own name is the engine's, still in English (D45, step 4).
        bar.click("Bearbeiten");
        bar.at("Rückgängig: Type");
    }

    /// LANG-1, LANG-9: the tree's and the grid's right-click menus in German.
    #[test]
    fn the_right_click_menus_are_german_when_chosen() {
        let open = |grid: bool| {
            let mut bar = with_document();
            bar.app.settings.language = LanguageChoice::German;
            bar.ctx.set_os(egui::os::OperatingSystem::Nix);
            (bar.tree, bar.grid) = (!grid, grid);
            bar.settle();
            bar
        };
        let mut tree = open(false);
        tree.right_click("a");
        for entry in [
            "Umbenennen",
            "Löschen",
            "Entf",
            "Strg+D",
            "Im Element suchen…",
            "Nach unten",
            "Alt+Umschalt+Pfeil runter",
            "Alles zuklappen",
        ] {
            tree.at(entry);
        }
        let mut grid = open(true);
        grid.right_click("#");
        for entry in [
            "Reihenfolge im Dokument",
            "Leere Spalten ausblenden",
            "Spalte einblenden",
        ] {
            grid.at(entry);
        }
    }

    /// TEXT-28, TEXT-32, TEXT-33: the text's right-click menu splits the view and closes it
    /// again, in English and in German; View > Split splits too.
    #[test]
    fn the_text_menu_splits_and_closes_views() {
        let count = |bar: &Bar| bar.app.docs.active().unwrap().views.count();
        let mut bar = with_document();
        bar.text = true;
        bar.ctx.set_os(egui::os::OperatingSystem::Nix);
        bar.settle();
        bar.right_click("  <a>Zoë</a>");
        for entry in ["Cut", "Copy", "Paste", "Select All", "Ctrl+A"] {
            bar.at(entry);
        }
        assert!(!bar.shows("Close view"), "one view has nothing to close");
        bar.point_at("Split");
        for entry in ["Split Up", "Split Left", "Split Right"] {
            bar.at(entry);
        }
        bar.click("Split Down");
        assert_eq!(count(&bar), 2);

        bar.click("View");
        bar.point_at("Split");
        bar.at("Close view");
        bar.click("Split Right");
        assert_eq!(count(&bar), 3);

        bar.app.settings.language = LanguageChoice::German;
        bar.settle();
        let line = bar
            .texts
            .iter()
            .filter(|(t, _)| t == "  <a>Zoë</a>")
            .count();
        assert_eq!(line, 3, "each view shows the line");
        bar.right_click("  <a>Zoë</a>");
        bar.point_at("Teilen");
        bar.at("Nach links teilen");
        bar.press(egui::Key::Escape);
        bar.right_click("  <a>Zoë</a>");
        bar.click("Ansicht schließen");
        assert_eq!(count(&bar), 2);
    }

    /// A menu opens when the button goes down (#167), and letting go on its name leaves it
    /// there: once on screen it is in every frame, however long the button was held. egui
    /// takes the release as the click that closes it, and a menu closed for one frame is
    /// laid out unseen again: it flickered.
    #[test]
    fn a_click_on_a_menu_does_not_make_it_flicker() {
        for held in [0, 1, 2, 3, 8] {
            let mut bar = Bar::new();
            bar.settle();
            let pos = bar.at("File");
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            bar.frame(vec![Event::PointerMoved(pos)]);
            let mut frames = vec![vec![button(true)]];
            frames.extend(std::iter::repeat_with(Vec::new).take(held));
            frames.push(vec![button(false)]);
            frames.extend(std::iter::repeat_with(Vec::new).take(6));
            let shown: Vec<bool> = frames
                .into_iter()
                .map(|events| {
                    bar.frame(events);
                    bar.shows("Save As…")
                })
                .collect();
            let first = shown.iter().position(|&s| s).expect("the menu opens");
            assert!(
                shown[first..].iter().all(|&s| s),
                "held for {held} frames: {shown:?}"
            );
        }
    }
    /// The names the items show at their own level: a group drawn one step in shows its
    /// items among the others, and a separator has none.
    fn names_of(items: &[Item]) -> Vec<String> {
        let mut out = Vec::new();
        for item in items {
            match item {
                Item::Indented(inner) => out.extend(names_of(inner)),
                other => out.extend(other.label().map(str::to_owned)),
            }
        }
        out
    }

    /// WIN-18: what the window's menus draw is what the data holds. In each language, with
    /// and without a document, each menu shows its items by name in the data's order, each
    /// with its key, and each submenu its own items. The system's menu on macOS is drawn
    /// from the same data.
    #[test]
    fn the_menus_draw_what_the_data_holds() {
        let languages = [
            LanguageChoice::English,
            LanguageChoice::German,
            LanguageChoice::French,
            LanguageChoice::Spanish,
            LanguageChoice::Japanese,
        ];
        for language in languages {
            for document in [false, true] {
                for menu in Menu::ALL {
                    let mut bar = if document {
                        with_document()
                    } else {
                        Bar::new()
                    };
                    bar.app.settings.language = language;
                    bar.settle();
                    let lang = bar.app.lang();
                    let names = [
                        lang.menu_file(),
                        lang.menu_edit(),
                        lang.menu_view(),
                        lang.menu_navigate(),
                        lang.menu_tools(),
                        lang.menu_help(),
                    ];
                    let what = format!(
                        "{language:?}, document {document}, {}",
                        names[menu as usize]
                    );
                    let items = bar.app.menu_items(menu);
                    bar.click(names[menu as usize]);
                    let below = bar.at(names[5]).y + 10.0;
                    let mut shown: Vec<&(String, Rect)> = bar
                        .texts
                        .iter()
                        .filter(|(t, r)| r.center().y > below && !is_key(t))
                        .collect();
                    shown.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
                    let shown: Vec<&str> = shown.iter().map(|(t, _)| t.as_str()).collect();
                    assert_eq!(shown, names_of(&items), "{what}");
                    // The keys are the data's.
                    for item in &items {
                        if let Some(key) = item.key() {
                            let text = keys::text(&bar.ctx, lang, &key);
                            assert!(bar.shows(&text), "{what}: {text} for {:?}", item.label());
                        }
                    }
                    // Each submenu holds its items, the next level too.
                    for sub in items.iter().filter(|i| matches!(i, Item::Submenu { .. })) {
                        let name = sub.label().unwrap();
                        let mut bar = if document {
                            with_document()
                        } else {
                            Bar::new()
                        };
                        bar.app.settings.language = language;
                        bar.settle();
                        bar.click(names[menu as usize]);
                        if matches!(sub, Item::Submenu { why: Some(_), .. }) {
                            continue;
                        }
                        bar.point_at(name);
                        for inner in names_of(sub.children()) {
                            assert!(
                                bar.shows(&inner),
                                "{what} > {name}: {inner:?} in {:?}",
                                bar.names()
                            );
                        }
                    }
                }
            }
        }
    }
    /// One frame of the items of Tools > References drawn in a window of their own, with the
    /// events; the command that was chosen is done, and where `label` is drawn is given.
    fn references_frame(
        ctx: &egui::Context,
        app: &mut App,
        events: Vec<Event>,
        label: &str,
    ) -> Option<Pos2> {
        let tools = app.menu_items(Menu::Tools);
        let items: Vec<Item> = tools
            .into_iter()
            .find(|i| matches!(i, Item::Submenu { .. }))
            .map(|i| i.children().to_vec())
            .expect("Tools has References");
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut chosen = None;
        let mut out = ctx.run_ui(input, |ui| {
            chosen = show(ui, Lang::En, &items, &mut false);
        });
        out.textures_delta.clear();
        let mut at = None;
        for clipped in &out.shapes {
            if let egui::Shape::Text(t) = &clipped.shape
                && t.galley.text() == label
            {
                at = Some(t.pos + t.galley.rect.center().to_vec2());
            }
        }
        if let Some(command) = chosen {
            app.run_menu_command(ctx, command);
        }
        at
    }

    /// REF-12: a click on Resolve references turns references on; until then a click on the
    /// preview's own switch under it does nothing.
    #[test]
    fn the_preview_switch_waits_for_resolve_references() {
        let mut bar = Bar::new();
        let ctx = bar.ctx.clone();
        let click = |app: &mut App, label: &str| {
            references_frame(&ctx, app, Vec::new(), label);
            let pos = references_frame(&ctx, app, Vec::new(), label).expect("the switch is drawn");
            for pressed in [true, false] {
                let button = Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                references_frame(&ctx, app, vec![Event::PointerMoved(pos), button], label);
            }
        };
        let settings = |bar: &Bar| bar.app.settings.clone();
        click(&mut bar.app, "Preview with references resolved");
        assert!(!settings(&bar).reference_preview);
        click(&mut bar.app, "Resolve references");
        assert!(settings(&bar).references && !settings(&bar).shows_preview());
        click(&mut bar.app, "Preview with references resolved");
        assert!(settings(&bar).shows_preview());
    }

    /// WIN-18: the data says how each switch and choice stands, and a command sets it.
    #[test]
    fn switches_and_choices_say_how_they_stand() {
        use crate::menu_model::{Choice, Command, Toggle};
        let mut bar = with_document();
        let state = |bar: &Bar, toggle: Toggle| {
            let items = bar.app.menu_items(Menu::View);
            items
                .iter()
                .chain(bar.app.menu_items(Menu::Tools).iter())
                .find_map(|i| match i {
                    Item::Switch { toggle: t, on, .. } if *t == toggle => Some(*on),
                    _ => None,
                })
        };
        let ctx = bar.ctx.clone();
        for on in [true, false] {
            bar.app
                .run_menu_command(&ctx, Command::Switch(Toggle::Toolbar, on));
            assert_eq!(state(&bar, Toggle::Toolbar), Some(on));
            bar.app
                .run_menu_command(&ctx, Command::Switch(Toggle::Grid, on));
            assert_eq!(state(&bar, Toggle::Grid), Some(on));
        }
        let styles = |bar: &Bar| -> Vec<(Style, bool)> {
            bar.app
                .menu_items(Menu::View)
                .iter()
                .filter(|i| matches!(i, Item::Submenu { .. }))
                .flat_map(|i| i.children().to_vec())
                .filter_map(|i| match i {
                    Item::Choice {
                        choice: Choice::Style(s),
                        selected,
                        ..
                    } => Some((s, selected)),
                    _ => None,
                })
                .collect()
        };
        for style in Style::BUILT_IN {
            bar.app
                .run_menu_command(&ctx, Command::Choose(Choice::Style(style.clone())));
            let now = styles(&bar);
            assert_eq!(now.len(), Style::BUILT_IN.len());
            // Exactly the chosen one is marked.
            assert_eq!(
                now.iter()
                    .filter(|(_, on)| *on)
                    .map(|(s, _)| s)
                    .collect::<Vec<_>>(),
                vec![&style]
            );
        }
    }
    /// `cargo test --release -p xml-atlas menu_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "measures"]
    #[allow(clippy::print_stdout)]
    fn menu_cost() {
        let median = |mut times: Vec<std::time::Duration>| {
            times.sort();
            times[times.len() / 2]
        };
        let mut bar = with_document();
        let frames = |bar: &mut Bar| {
            median(
                (0..200)
                    .map(|_| {
                        let started = std::time::Instant::now();
                        bar.frame(Vec::new());
                        started.elapsed()
                    })
                    .collect(),
            )
        };
        println!("frame, menus closed: {:?}", frames(&mut bar));
        for name in ["File", "View", "Tools"] {
            bar.click(name);
            println!("frame, {name} open: {:?}", frames(&mut bar));
            bar.click(name);
        }
    }

    /// Building the items of all six menus, which the system's menu on macOS does when
    /// something changes (WIN-18).
    #[test]
    #[ignore = "measures"]
    #[allow(clippy::print_stdout)]
    fn menu_items_cost() {
        let bar = with_document();
        let mut times: Vec<_> = (0..500)
            .map(|_| {
                let started = std::time::Instant::now();
                for menu in Menu::ALL {
                    std::hint::black_box(bar.app.menu_items(menu));
                }
                started.elapsed()
            })
            .collect();
        times.sort();
        println!("all six menus built: {:?}", times[times.len() / 2]);
    }

    /// The items of every menu of `bar`'s app, as the system's menu is made from them.
    fn all_menus(bar: &Bar) -> Vec<(Menu, Vec<Item>)> {
        Menu::ALL
            .into_iter()
            .map(|m| (m, bar.app.menu_items(m)))
            .collect()
    }

    /// Every entry and submenu of a shape, in order.
    fn walk(nodes: &[crate::native_menu::Node], out: &mut Vec<crate::native_menu::Node>) {
        for node in nodes {
            out.push(node.clone());
            if let crate::native_menu::Node::Submenu { items, .. } = node {
                walk(items, out);
            }
        }
    }

    fn nodes_of(shape: &crate::native_menu::Shape) -> Vec<crate::native_menu::Node> {
        let mut out = Vec::new();
        for top in shape {
            walk(&top.items, &mut out);
        }
        out
    }

    fn no_stray_separators(nodes: &[crate::native_menu::Node], what: &str) {
        use crate::native_menu::Node;
        assert!(
            !matches!(nodes.first(), Some(Node::Separator)),
            "{what}: starts with a separator"
        );
        assert!(
            !matches!(nodes.last(), Some(Node::Separator)),
            "{what}: ends with a separator"
        );
        for pair in nodes.windows(2) {
            assert!(
                !(pair[0] == Node::Separator && pair[1] == Node::Separator),
                "{what}: two separators"
            );
        }
        for node in nodes {
            if let Node::Submenu { text, items, .. } = node {
                no_stray_separators(items, text);
            }
        }
    }

    /// WIN-18: the bar has the application menu first, the six menus, Window and Help; About,
    /// Settings and Quit are in the application menu and no longer in Help and File.
    #[test]
    fn the_system_menu_has_the_six_menus_and_the_mac_ones() {
        use crate::native_menu::{Node, Role, Standard, plan};
        let bar = with_document();
        let plan = plan(bar.app.lang(), &all_menus(&bar));
        let titles: Vec<(&str, Role)> = plan
            .shape
            .iter()
            .map(|t| (t.text.as_str(), t.role))
            .collect();
        assert_eq!(
            titles,
            [
                ("XML Atlas", Role::Application),
                ("File", Role::Plain),
                ("Edit", Role::Plain),
                ("View", Role::Plain),
                ("Navigate", Role::Plain),
                ("Tools", Role::Plain),
                ("Window", Role::Window),
                ("Help", Role::Help),
            ]
        );
        let commands_in = |top: usize| -> Vec<&Command> {
            let mut nodes = Vec::new();
            walk(&plan.shape[top].items, &mut nodes);
            nodes
                .iter()
                .filter_map(|n| match n {
                    Node::Action { id, .. } => Some(&plan.commands[*id]),
                    _ => None,
                })
                .collect()
        };
        let application = commands_in(0);
        for command in [Command::About, Command::Settings, Command::Quit] {
            assert!(application.contains(&&command), "{command:?}");
            for top in 1..plan.shape.len() {
                assert!(
                    !commands_in(top).contains(&&command),
                    "{command:?} in {top}"
                );
            }
        }
        // The application menu: About, Settings, then the system's own, then Quit.
        let kinds: Vec<Option<Standard>> = plan.shape[0]
            .items
            .iter()
            .filter(|n| !matches!(n, Node::Separator))
            .map(|n| match n {
                Node::Standard { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            [
                None,
                None,
                Some(Standard::Services),
                Some(Standard::Hide),
                Some(Standard::HideOthers),
                Some(Standard::ShowAll),
                None,
            ]
        );
        for top in &plan.shape {
            no_stray_separators(&top.items, &top.text);
        }
    }

    /// The name, whether it applies and how it stands, of every item that is not a separator.
    fn described(items: &[Item], out: &mut Vec<(String, bool, Option<bool>)>) {
        for item in items {
            match item {
                Item::Entry { label, why, .. } => {
                    out.push((label.to_string(), why.is_none(), None))
                }
                Item::Switch { label, on, why, .. } => {
                    out.push((label.to_string(), why.is_none(), Some(*on)))
                }
                Item::Choice {
                    label, selected, ..
                } => out.push((label.to_string(), true, Some(*selected))),
                Item::Pick { label, detail, .. } => {
                    let text = match detail {
                        Some(d) => format!("{label}  {}", d.trim()),
                        None => label.clone(),
                    };
                    out.push((text, true, None))
                }
                Item::Submenu { label, why, items } => {
                    out.push((label.to_string(), why.is_none(), None));
                    described(items, out);
                }
                Item::Indented(items) => described(items, out),
                Item::Separator => {}
            }
        }
    }

    /// WIN-18: every entry of the data is in the system's menu with its name, whether it
    /// applies and how it stands, in each language, with and without a document.
    #[test]
    fn the_system_menu_holds_what_the_data_holds() {
        use crate::native_menu::{Node, plan};
        let languages = [
            LanguageChoice::English,
            LanguageChoice::German,
            LanguageChoice::French,
            LanguageChoice::Spanish,
            LanguageChoice::Japanese,
        ];
        for language in languages {
            for document in [false, true] {
                let mut bar = if document {
                    with_document()
                } else {
                    Bar::new()
                };
                bar.app.settings.language = language;
                let menus = all_menus(&bar);
                let plan = plan(bar.app.lang(), &menus);
                let mut expected = Vec::new();
                for (_, items) in &menus {
                    described(items, &mut expected);
                }
                let nodes = nodes_of(&plan.shape);
                let texts: Vec<(String, bool, Option<bool>)> = nodes
                    .iter()
                    .filter_map(|n| match n {
                        Node::Action {
                            text,
                            enabled,
                            checked,
                            ..
                        } => Some((text.clone(), *enabled, *checked)),
                        Node::Submenu { text, enabled, .. } => Some((text.clone(), *enabled, None)),
                        _ => None,
                    })
                    .collect();
                for want in &expected {
                    assert!(
                        texts.contains(want),
                        "{language:?}, document {document}: {want:?} is missing"
                    );
                }
                // Nothing but the system's own entries is added.
                let standard = nodes
                    .iter()
                    .filter(|n| matches!(n, Node::Standard { .. }))
                    .count();
                assert_eq!(standard, 7);
                assert_eq!(
                    texts.len(),
                    expected.len(),
                    "{language:?}, document {document}"
                );
            }
        }
    }

    /// WIN-18: a choice in the system's menu asks for the command of its entry, and a switch
    /// asks to be turned the other way; the plan then shows the new state.
    #[test]
    fn an_entry_chosen_in_the_system_menu_does_its_command() {
        use crate::menu_model::Toggle;
        use crate::native_menu::{Node, Plan, plan};
        let mut bar = with_document();
        let ctx = bar.ctx.clone();
        let id_of = |plan: &Plan, wanted: &Command| {
            plan.commands
                .iter()
                .position(|c| c == wanted)
                .unwrap_or_else(|| panic!("{wanted:?} is not in the plan"))
        };
        let checked = |plan: &Plan, id: usize| {
            nodes_of(&plan.shape).into_iter().find_map(|n| match n {
                Node::Action { id: i, checked, .. } if i == id => checked,
                _ => None,
            })
        };
        let toolbar = bar.app.settings.toolbar;
        let before = plan(bar.app.lang(), &all_menus(&bar));
        // The switch's own command is the one that turns it the other way.
        let id = id_of(&before, &Command::Switch(Toggle::Toolbar, !toolbar));
        assert_eq!(checked(&before, id), Some(toolbar));
        bar.app.run_menu_command(&ctx, before.commands[id].clone());
        assert_eq!(bar.app.settings.toolbar, !toolbar);
        let after = plan(bar.app.lang(), &all_menus(&bar));
        let id = id_of(&after, &Command::Switch(Toggle::Toolbar, toolbar));
        assert_eq!(checked(&after, id), Some(!toolbar));
        assert_ne!(before, after);
        // A choice marks the one chosen.
        let classic = Command::Choose(Choice::Style(Style::Classic));
        let id = id_of(&after, &classic);
        bar.app.run_menu_command(&ctx, after.commands[id].clone());
        let chosen = plan(bar.app.lang(), &all_menus(&bar));
        assert_eq!(checked(&chosen, id_of(&chosen, &classic)), Some(true));
        let native = Command::Choose(Choice::Style(Style::Native));
        assert_eq!(checked(&chosen, id_of(&chosen, &native)), Some(false));
    }

    /// WIN-18: the plan is the same while nothing changes, so the system's menu is not handed
    /// anything new, and it changes with the language.
    #[test]
    fn the_plan_stays_while_nothing_changes() {
        use crate::native_menu::plan;
        let mut bar = with_document();
        let first = plan(bar.app.lang(), &all_menus(&bar));
        assert_eq!(first, plan(bar.app.lang(), &all_menus(&bar)));
        bar.app.settings.language = LanguageChoice::German;
        let german = plan(bar.app.lang(), &all_menus(&bar));
        assert_ne!(first.shape, german.shape);
    }

    /// WIN-18: every key a menu shows is a key the system's menu parses.
    #[test]
    fn the_keys_of_the_menus_are_keys_the_system_parses() {
        use crate::native_menu::accelerator;
        use std::str::FromStr;
        let bar = with_document();
        let mut seen = 0;
        for (_, items) in all_menus(&bar) {
            let mut stack: Vec<&Item> = items.iter().collect();
            while let Some(item) = stack.pop() {
                stack.extend(item.children());
                if let Some(key) = item.key() {
                    let text = accelerator(&key);
                    assert!(
                        muda::accelerator::Accelerator::from_str(&text).is_ok(),
                        "{text} for {:?}",
                        item.label()
                    );
                    seen += 1;
                }
            }
        }
        assert!(seen > 30, "{seen} keys");
        assert_eq!(accelerator(&keys::NEW), "cmd+N");
        assert_eq!(accelerator(&keys::SAVE_AS), "cmd+shift+S");
        assert_eq!(accelerator(&keys::SETTINGS), "cmd+Comma");
        assert_eq!(accelerator(&keys::QUIT), "cmd+Q");
    }

    /// Where `muda` is not built (it is a dependency on macOS and a dev-dependency on Windows)
    /// the test above only checks that the keys are written.
    #[cfg(not(any(windows, target_os = "macos")))]
    mod muda {
        pub mod accelerator {
            pub struct Accelerator;
            impl std::str::FromStr for Accelerator {
                type Err = ();
                fn from_str(_: &str) -> Result<Self, ()> {
                    Ok(Accelerator)
                }
            }
        }
    }

    /// WIN-18: the app makes the system's menu once, hands it what the menus hold, shows it
    /// again only when that changed, and does the command of an entry chosen in it.
    ///
    /// Not on macOS: it looks into the stand-in for the system's menu, and the real one can
    /// only be made on the main thread, which a test does not run on.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_app_hands_the_menus_to_the_system_and_does_what_is_chosen() {
        use crate::menu_model::Toggle;
        let mut bar = with_document();
        let ctx = bar.ctx.clone();
        bar.app.sync_native_menu(&ctx);
        let shown = |bar: &Bar| bar.app.native_menu.as_ref().unwrap().shown.clone().unwrap();
        let first = shown(&bar);
        assert_eq!(first.len(), 8);
        bar.app.sync_native_menu(&ctx);
        assert_eq!(shown(&bar), first, "nothing changed");
        // An entry chosen in the system's menu: the app does its command and shows the result.
        let toolbar = bar.app.settings.toolbar;
        let id = bar
            .app
            .native_shown
            .as_ref()
            .unwrap()
            .2
            .commands
            .iter()
            .position(|c| *c == Command::Switch(Toggle::Toolbar, !toolbar))
            .unwrap();
        bar.app.native_menu.as_mut().unwrap().choose(id);
        bar.app.sync_native_menu(&ctx);
        assert_eq!(bar.app.settings.toolbar, !toolbar);
        bar.app.sync_native_menu(&ctx);
        assert_ne!(shown(&bar), first);
    }
    // WIN-19: the ✕ in the corner of every view.

    /// Runs one frame of the views (not the bars) with `events`, and says where each ✕ is.
    fn views_frame(bar: &mut Bar, events: Vec<Event>) -> Vec<Rect> {
        let input = egui::RawInput {
            events,
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 820.0))),
            ..Default::default()
        };
        let app = &mut bar.app;
        let mut out = bar.ctx.run_ui(input, |ui| app.views(ui));
        out.textures_delta.clear();
        let mut texts = Vec::new();
        for clipped in out.shapes {
            collect(clipped.shape, &mut texts);
        }
        texts
            .into_iter()
            .filter(|(t, _)| t == "✕")
            .map(|(_, r)| r)
            .collect()
    }

    fn settle_views(bar: &mut Bar) -> Vec<Rect> {
        let mut xs = Vec::new();
        for _ in 0..4 {
            xs = views_frame(bar, Vec::new());
        }
        xs
    }

    fn click_view(bar: &mut Bar, pos: Pos2) -> Vec<Rect> {
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        views_frame(bar, vec![Event::PointerMoved(pos)]);
        views_frame(bar, vec![button(true)]);
        views_frame(bar, vec![button(false)]);
        settle_views(bar)
    }

    /// The views a document shows are the tree, the text, the grid and its cell pane, each
    /// with a ✕; a click closes exactly its own view, and View brings it back.
    #[test]
    fn every_view_has_an_x_that_closes_it() {
        let shown = |s: &Settings| [s.tree, s.text, s.grid, s.cell_pane];
        let mut closed_by = Vec::new();
        let count = settle_views(&mut with_document()).len();
        assert_eq!(count, 4, "tree, text, grid and cell pane");
        for i in 0..count {
            let mut bar = with_document();
            let xs = settle_views(&mut bar);
            click_view(&mut bar, xs[i].center());
            let after = shown(&bar.app.settings);
            let gone: Vec<usize> = (0..4).filter(|&k| !after[k]).collect();
            assert_eq!(gone.len(), 1, "✕ {i} closed {gone:?}");
            closed_by.push(gone[0]);
            // The view is gone from the screen, and View shows it unchecked.
            // The grid's cell pane goes with the grid.
            let left = if gone[0] == 2 { 2 } else { 3 };
            assert_eq!(settle_views(&mut bar).len(), left);
        }
        closed_by.sort();
        assert_eq!(closed_by, [0, 1, 2, 3], "each view has one");
    }

    /// Checking the View entry brings a closed view back, and it is remembered.
    #[test]
    fn a_closed_view_comes_back_from_view() {
        use crate::menu_model::Toggle;
        let mut bar = with_document();
        let ctx = bar.ctx.clone();
        bar.app
            .run_menu_command(&ctx, Command::Switch(Toggle::Grid, false));
        assert_eq!(settle_views(&mut bar).len(), 2, "tree and text");
        bar.app
            .run_menu_command(&ctx, Command::Switch(Toggle::Grid, true));
        assert_eq!(settle_views(&mut bar).len(), 4);
        let text = bar.app.settings.to_text();
        bar.app
            .run_menu_command(&ctx, Command::Switch(Toggle::Problems, false));
        assert!(!Settings::from_text(&bar.app.settings.to_text()).problems);
        assert!(Settings::from_text(&text).problems);
    }

    /// The tree and the text cannot both be closed: the last one's ✕ and View entry are
    /// greyed out, with the reason.
    #[test]
    fn the_last_of_the_tree_and_the_text_stays() {
        use crate::menu_model::Toggle;
        let mut bar = with_document();
        let ctx = bar.ctx.clone();
        bar.app
            .run_menu_command(&ctx, Command::Switch(Toggle::Text, false));
        assert!(!bar.app.settings.text);
        // The tree's ✕ is the leftmost one; it does nothing now.
        let xs = settle_views(&mut bar);
        let tree = xs
            .iter()
            .min_by(|a, b| a.left().total_cmp(&b.left()))
            .unwrap();
        click_view(&mut bar, tree.center());
        assert!(bar.app.settings.tree, "the last of the two stays");
        // Nor can a command or a settings file close it.
        bar.app
            .run_menu_command(&ctx, Command::Switch(Toggle::Tree, false));
        assert!(bar.app.settings.tree);
        let both = Settings::from_text(
            "[view]
tree = false
text = false
",
        );
        assert!(
            both.tree && both.text,
            "a file that closes both is read as open"
        );
        // View greys out the entry and says why.
        let items = bar.app.menu_items(Menu::View);
        let tree_item = items
            .iter()
            .find(|i| {
                matches!(
                    i,
                    Item::Switch {
                        toggle: Toggle::Tree,
                        ..
                    }
                )
            })
            .unwrap();
        assert!(matches!(tree_item, Item::Switch { why: Some(_), .. }));
        // The grid takes the text's place, with the whole room.
        assert_eq!(xs.len(), 3, "tree, grid and cell pane");
    }

    /// The problems list closes, the status bar's error opens it again, and the other
    /// views are not disturbed.
    #[test]
    fn the_problems_list_has_an_x_and_comes_back() {
        let mut bar = Bar::new();
        bar.app
            .add_document(Document::from_bytes(b"<a><b></a>".to_vec()));
        bar.settle();
        let xs = settle_views(&mut bar);
        assert_eq!(xs.len(), 5, "tree, text, grid, cell pane and problems");
        // Text above grid: the list lies between them, so its ✕ is the third from the top
        // (after the tree's and the text's).
        let mut from_top = xs.clone();
        from_top.sort_by(|a, b| a.top().total_cmp(&b.top()));
        click_view(&mut bar, from_top[2].center());
        let s = &bar.app.settings;
        assert!(!s.problems);
        assert!(s.tree && s.text && s.grid && s.cell_pane, "the others stay");
        assert_eq!(settle_views(&mut bar).len(), 4);
    }

    /// Every text the views draw in one frame, after a few to settle.
    fn view_texts(bar: &mut Bar) -> Vec<String> {
        let app = &mut bar.app;
        let mut texts = Vec::new();
        for _ in 0..4 {
            let input = egui::RawInput {
                focused: true,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 820.0))),
                ..Default::default()
            };
            let mut out = bar.ctx.run_ui(input, |ui| app.views(ui));
            out.textures_delta.clear();
            texts.clear();
            let mut found = Vec::new();
            for clipped in out.shapes {
                collect(clipped.shape, &mut found);
            }
            texts.extend(found.into_iter().map(|(t, _)| t));
        }
        texts
    }

    /// A frame of the window with its keys, as [`App`] runs them: keys, then the views.
    /// Returns the texts drawn and where.
    fn window(bar: &mut Bar, events: Vec<Event>) -> Vec<(String, Rect)> {
        let input = egui::RawInput {
            events,
            focused: true,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 820.0))),
            ..Default::default()
        };
        let app = &mut bar.app;
        let mut out = bar.ctx.run_ui(input, |ui| {
            if let Some(open) = app.docs.active_mut() {
                crate::nav::handle(ui.ctx(), open);
            }
            app.views(ui);
        });
        out.textures_delta.clear();
        let mut found = Vec::new();
        for clipped in out.shapes {
            collect(clipped.shape, &mut found);
        }
        found
    }

    /// A key, then frames until the views have followed.
    fn press(bar: &mut Bar, key: egui::Key, modifiers: egui::Modifiers) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        window(bar, vec![event(true)]);
        window(bar, vec![event(false)]);
        window(bar, Vec::new());
    }

    fn type_text(bar: &mut Bar, text: &str) {
        window(bar, vec![Event::Text(text.into())]);
    }

    fn double_click(bar: &mut Bar, text: &str) {
        // Long enough after the last click not to count with it.
        for _ in 0..60 {
            window(bar, Vec::new());
        }
        let drawn = window(bar, Vec::new());
        // The first: the views draw the tree before the grid and the text.
        let pos = drawn
            .iter()
            .find(|(t, _)| t == text)
            .unwrap_or_else(|| panic!("no {text:?} in {drawn:?}"))
            .1
            .center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        window(bar, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false, true, false] {
            window(bar, vec![button(pressed)]);
        }
        window(bar, Vec::new());
    }

    fn source(bar: &Bar) -> String {
        String::from_utf8(bar.app.docs.active().unwrap().doc.src.to_vec()).unwrap()
    }

    /// Marks the tree row of the node whose text starts with `from`.
    fn mark_row(bar: &mut Bar, from: &str) {
        let at = source(bar).find(from).unwrap() as u64;
        let open = bar.app.docs.active_mut().unwrap();
        let id = (1..open.doc.index.len() as u32)
            .find(|&id| open.doc.index.node(id).start == at)
            .unwrap();
        open.select(id);
        open.tree.mark(xml_atlas_engine::tree::Row::Node(id));
        open.keys = Pane::Tree;
        window(bar, Vec::new());
    }

    /// DATA-14: in the tree of a JSON document Enter changes a value, F2 a key, and the keys
    /// of TREE-9 delete, duplicate and move; each is one undo step.
    #[test]
    fn json_is_edited_in_the_tree() {
        use egui::{Key, Modifiers};
        let src = "{\r\n  \"id\": 7,\r\n  \"gr\u{f6}\u{df}e\": [\r\n    \"a\",\r\n    \"b\"\r\n  ]\r\n}\r\n";
        let mut bar = json_bar(src);
        mark_row(&mut bar, "\"id\"");
        press(&mut bar, Key::Enter, Modifiers::NONE);
        type_text(&mut bar, "5");
        press(&mut bar, Key::Enter, Modifiers::NONE);
        assert_eq!(source(&bar), src.replace(": 7,", ": 75,"));
        press(&mut bar, Key::F2, Modifiers::NONE);
        type_text(&mut bar, "x");
        press(&mut bar, Key::Enter, Modifiers::NONE);
        assert!(source(&bar).contains("\"idx\": 75,"), "{}", source(&bar));
        // A name the object has already is refused, and said so.
        mark_row(&mut bar, "\"idx\"");
        let open = bar.app.docs.active_mut().unwrap();
        let id = open.selected.unwrap();
        open.data_command(
            crate::app::What::Rename,
            |d| xml_atlas_engine::command_data::rename(d, id, "gr\u{f6}\u{df}e"),
            None,
        );
        assert!(open.note.as_ref().is_some_and(|n| n.refused));
        assert!(source(&bar).contains("\"idx\""));
        mark_row(&mut bar, "\"a\"");
        press(&mut bar, Key::D, Modifiers::COMMAND);
        assert!(source(&bar).contains("\"a\",\r\n    \"a\",\r\n    \"b\""));
        press(&mut bar, Key::Delete, Modifiers::NONE);
        assert!(source(&bar).contains("\"a\",\r\n    \"b\""));
        // The selection went to what took the copy's place, and moves with it.
        press(&mut bar, Key::ArrowUp, Modifiers::ALT | Modifiers::SHIFT);
        assert!(source(&bar).contains("\"b\",\r\n    \"a\""));
        let open = bar.app.docs.active().unwrap();
        let selected = open.doc.index.node(open.selected.unwrap());
        assert_eq!(&open.doc.src[selected.span()], b"\"b\"");
        for _ in 0..5 {
            bar.app
                .docs
                .active_mut()
                .unwrap()
                .edit(|d| Ok(d.undo().is_some()))
                .unwrap();
        }
        assert_eq!(source(&bar), src);
    }

    /// DATA-14: a double-click on a value in the tree opens its field, and Escape leaves the
    /// text as it was.
    #[test]
    fn a_double_click_edits_a_value_and_escape_cancels() {
        use egui::{Key, Modifiers};
        let src = "name = 'Atlas' # kept\n";
        let mut bar = toml_bar(src);
        double_click(&mut bar, "'Atlas'");
        type_text(&mut bar, "!");
        press(&mut bar, Key::Escape, Modifiers::NONE);
        assert_eq!(source(&bar), src);
        double_click(&mut bar, "'Atlas'");
        type_text(&mut bar, "!");
        press(&mut bar, Key::Enter, Modifiers::NONE);
        assert_eq!(
            source(&bar),
            "name = 'Atlas!' # kept\n",
            "{:?}",
            bar.app
                .docs
                .active()
                .unwrap()
                .note
                .as_ref()
                .map(|n| &n.text)
        );
    }

    /// DATA-14: F2 or a double-click edits a cell of the grid; the grid stays, with the cell
    /// marked, and an absent cell says that there is nothing to edit.
    #[test]
    fn a_cell_of_a_toml_grid_is_edited() {
        use egui::{Key, Modifiers};
        let src = "[[p]]\r\nname = \"b\"\r\nn = 41\r\n\r\n[[p]]\r\nname = \"a\"\r\n";
        let mut bar = toml_bar(src);
        // Without the tree, which shows the same values.
        bar.app.settings.tree = false;
        mark_row(&mut bar, "[[p]]");
        let open = bar.app.docs.active_mut().unwrap();
        open.keys = Pane::Grid;
        let parent = open.selected;
        // The selected table is the marked row; Right marks its first cell.
        press(&mut bar, Key::ArrowRight, Modifiers::NONE);
        press(&mut bar, Key::F2, Modifiers::NONE);
        assert!(bar.app.docs.active().unwrap().data_edit.is_some());
        type_text(&mut bar, "c");
        press(&mut bar, Key::Enter, Modifiers::NONE);
        assert_eq!(source(&bar), src.replace("\"b\"", "\"bc\""));
        let open = bar.app.docs.active().unwrap();
        assert_eq!(open.selected, parent);
        assert_eq!(open.grid_cell, Some(0));
        assert!(open.data_edit.is_none());
        double_click(&mut bar, "41");
        type_text(&mut bar, "0");
        press(&mut bar, Key::Enter, Modifiers::NONE);
        assert!(source(&bar).contains("n = 410\r\n"), "{}", source(&bar));
        // The second table has no `n`.
        let open = bar.app.docs.active_mut().unwrap();
        crate::grid::key(open, crate::grid::GridKey::Down);
        open.grid_cell = Some(1);
        crate::grid::key(open, crate::grid::GridKey::Edit);
        assert!(open.data_edit.is_none());
        assert!(open.note.as_ref().is_some_and(|n| n.refused));
    }

    /// DATA-14: the Edit menu offers the value commands, greyed where they do not apply.
    #[test]
    fn the_edit_menu_of_a_toml_table_greys_what_it_cannot_do() {
        let mut bar = toml_bar("[server]\nport = 1\n");
        mark_row(&mut bar, "[server]");
        let lang = bar.app.lang();
        let Item::Submenu { label, items, .. } = bar.app.element_item() else {
            panic!("a submenu");
        };
        assert_eq!(label, lang.menu_edit_value());
        let on: Vec<bool> = items
            .iter()
            .map(|i| matches!(i, Item::Entry { why: None, .. }))
            .collect();
        // Edit value, Rename, Delete, Duplicate, Move up, Move down.
        assert_eq!(on, [false, true, true, false, false, false]);
    }

    fn json_bar(src: &str) -> Bar {
        let mut bar = Bar::new();
        let doc = Document::from_bytes_as(DocKind::Json, src.as_bytes().to_vec());
        bar.app.add_document(doc);
        bar.settle();
        bar
    }

    /// DATA-15: File > New JSON opens an empty object in a tab called `Untitled.json`, and
    /// XPath is greyed for it and the comparison is not (DATA-12, DATA-18).
    #[test]
    fn new_json_opens_an_untitled_json_tab() {
        let mut bar = Bar::new();
        let ctx = bar.ctx.clone();
        bar.app.run_menu_command(&ctx, Command::NewJson);
        bar.settle();
        let open = bar.app.docs.active().unwrap();
        assert_eq!(open.doc.kind, DocKind::Json);
        assert_eq!(
            tab_name(open, bar.app.lang()).as_deref(),
            Some("Untitled.json")
        );
        let tools = bar.app.tools_items();
        let greyed = tools
            .iter()
            .filter(|i| {
                matches!(i, Item::Entry { why: Some(w), .. } if *w == bar.app.lang().why_xml_only())
            })
            .count();
        // XPath only: the comparison works for JSON (DATA-18).
        assert_eq!(greyed, 1, "XPath is off for JSON");
    }

    fn toml_bar(src: &str) -> Bar {
        let mut bar = Bar::new();
        let doc = Document::from_bytes_as(DocKind::Toml, src.as_bytes().to_vec());
        bar.app.add_document(doc);
        bar.settle();
        bar
    }

    /// DATA-15: File > New TOML opens an empty document in a tab called `Untitled.toml`.
    #[test]
    fn new_toml_opens_an_untitled_toml_tab() {
        let mut bar = Bar::new();
        let ctx = bar.ctx.clone();
        bar.app.run_menu_command(&ctx, Command::NewToml);
        bar.settle();
        let open = bar.app.docs.active().unwrap();
        assert_eq!(open.doc.kind, DocKind::Toml);
        assert!(open.doc.index.error.is_none());
        assert_eq!(
            tab_name(open, bar.app.lang()).as_deref(),
            Some("Untitled.toml")
        );
    }

    /// DATA-7, DATA-11, DATA-12: a TOML document shows the file's layout in the tree, with
    /// the headers as rows; Format, Compact, XPath and the comparison are off, each with
    /// its reason.
    #[test]
    fn a_toml_document_shows_its_layout_and_greys_what_it_cannot_do() {
        let mut bar = toml_bar(
            "# the shop\ntitle = \"Atelier\"\n\n[server]\nport = 8080\nhosts = [\"a\", \"b\"]\n\n\
             [[products]]\nname = \"\u{e9}t\u{e9}\"\nwhen = 1979-05-27\n",
        );
        let texts = view_texts(&mut bar);
        for expected in [
            "title",
            "\"Atelier\"",
            "[server]",
            "[[products]]",
            "2 members",
        ] {
            assert!(
                texts.iter().any(|t| t == expected),
                "{expected:?} in {texts:?}"
            );
        }
        let tools = bar.app.tools_items();
        let why = |text: &str| {
            tools
                .iter()
                .filter(|i| matches!(i, Item::Entry { why: Some(w), .. } if *w == text))
                .count()
        };
        let lang = bar.app.lang();
        assert_eq!(why(lang.why_xml_only()), 1, "XPath");
        assert_eq!(why(lang.why_toml_no_format()), 2, "Format and Compact");
        // Compare with… is on (DATA-23).
        assert!(tools.iter().any(|i| matches!(
            i,
            Item::Entry { label, why: None, .. } if label == lang.menu_tools_compare()
        )));
    }

    /// DATA-9: selecting one `[[products]]` shows them all as rows, with that one in sight;
    /// the keys move the mark, and typing keeps the sort.
    #[test]
    fn selecting_a_toml_table_of_an_array_shows_the_grid_of_all() {
        use xml_atlas_engine::grid_json::{JsonColumn, JsonSort};
        let src = "[[products]]\r\nname = \"b\"\r\n\r\n[[products]]\r\nname = \"a\"\r\n\
                   [products.size]\r\ncm = 3\r\n";
        let mut bar = toml_bar(src);
        let second = {
            let doc = &bar.app.docs.active().unwrap().doc;
            doc.index.children(0).nth(1).unwrap()
        };
        bar.app.docs.active_mut().unwrap().select(second);
        assert_eq!(bar.app.docs.active().unwrap().grid_scroll_to, Some(1));
        let texts = view_texts(&mut bar);
        for expected in [
            "products", "2 rows", "name", "size", "\"a\"", "\"b\"", "1 member",
        ] {
            assert!(
                texts.iter().any(|t| t == expected),
                "{expected:?} in {texts:?}"
            );
        }
        let open = bar.app.docs.active_mut().unwrap();
        crate::grid::key(open, crate::grid::GridKey::Up);
        assert_eq!(open.focus, Some(open.json_grid.as_ref().unwrap().rows[0]));
        let by_name = JsonSort {
            column: JsonColumn::Member("name".into()),
            descending: false,
        };
        let grid = open.json_grid.as_mut().unwrap();
        grid.sort(&open.doc, Some(by_name.clone()));
        let at = src.find('3').unwrap();
        open.type_edit(
            xml_atlas_engine::Edit::new(xml_atlas_engine::StepName::Other("Type".into()))
                .replace(at..at + 1, "4"),
        )
        .unwrap();
        let grid = open.json_grid.as_ref().expect("a grid after typing");
        assert_eq!(grid.view().sort.as_ref(), Some(&by_name));
    }

    /// DATA-5: what is wrong with a TOML file is in the problems list, in the window's words,
    /// and the lines that are right are still rows.
    #[test]
    fn a_toml_error_is_worded_and_the_rest_is_shown() {
        let bar = toml_bar("a = 1\nb = \nc = 3\n[t]\nc = 4\nc = 5\n");
        let open = bar.app.docs.active().unwrap();
        let problems = open.doc.problems();
        assert_eq!(problems.len(), 2, "{problems:?}");
        let lang = bar.app.lang();
        assert_eq!(
            crate::engine_words::problem(lang, &problems[0].message),
            lang.problem_toml_expected_value()
        );
        assert_eq!(
            crate::engine_words::problem(lang, &problems[1].message),
            lang.problem_toml_duplicate_key()
        );
    }

    /// DATA-6: a JSON document shows its values in the tree, with their names and counts, and
    /// in the text, in the window's words.
    #[test]
    fn a_json_document_shows_its_tree_and_text() {
        let mut bar = json_bar(r#"{"id": 7, "tags": ["a", true], "name": "Atlas", "e": {}}"#);
        let texts = view_texts(&mut bar);
        for expected in ["id", "7", "tags", "2 items", "name", "\"Atlas\""] {
            assert!(
                texts.iter().any(|t| t == expected),
                "{expected:?} in {texts:?}"
            );
        }
        // The top value has no name, only its size.
        assert!(texts.iter().any(|t| t == "4 members"), "{texts:?}");
    }

    /// DATA-9: an array of objects shows as a table with a column for each key, a hatched
    /// cell where a key is missing, and the count of rows; selecting a nested value shows its
    /// own members.
    #[test]
    fn a_json_array_of_objects_shows_in_the_grid() {
        let mut bar = json_bar(
            r#"{"orders": [{"id": 1, "name": "a", "lines": [1, 2]}, {"id": 2, "extra": null}]}"#,
        );
        let orders = {
            let doc = &bar.app.docs.active().unwrap().doc;
            doc.index
                .children(xml_atlas_engine::tree::root(doc).unwrap())
                .next()
                .unwrap()
        };
        bar.app.docs.active_mut().unwrap().select(orders);
        let texts = view_texts(&mut bar);
        for expected in [
            "$.orders", "2 rows", "#", "id", "name", "lines", "extra", "\"a\"", "2 items",
        ] {
            assert!(
                texts.iter().any(|t| t == expected),
                "{expected:?} in {texts:?}"
            );
        }
        let open = bar.app.docs.active_mut().unwrap();
        assert!(open.grid.is_none());
        // Down marks the first row, and Enter on a cell that holds a container opens it.
        crate::grid::key(open, crate::grid::GridKey::Down);
        assert!(open.focus.is_some());
        let lines = open
            .json_grid
            .as_ref()
            .unwrap()
            .cells(&open.doc, open.focus.unwrap());
        let node = lines[2].node.unwrap();
        open.select(node);
        let texts = view_texts(&mut bar);
        assert!(texts.iter().any(|t| t == "$.orders[0].lines"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "2 rows"), "{texts:?}");
    }

    /// DATA-9: typing in the text builds the grid again and keeps its sort and hidden columns.
    #[test]
    fn typing_in_json_keeps_the_grids_sort() {
        use xml_atlas_engine::grid_json::{JsonColumn, JsonSort};
        let src = r#"[{"a": 2, "b": 1}, {"a": 1, "b": 2}]"#;
        let mut bar = json_bar(src);
        view_texts(&mut bar);
        let open = bar.app.docs.active_mut().unwrap();
        let grid = open.json_grid.as_mut().unwrap();
        grid.sort(
            &open.doc,
            Some(JsonSort {
                column: JsonColumn::Member("a".into()),
                descending: false,
            }),
        );
        grid.hide(&JsonColumn::Member("b".into()));
        let at = src.find('2').unwrap();
        open.type_edit(
            xml_atlas_engine::Edit::new(xml_atlas_engine::StepName::Other("Type".into()))
                .replace(at..at + 1, "5"),
        )
        .unwrap();
        let grid = open.json_grid.as_ref().unwrap();
        assert!(grid.view().sort.is_some());
        assert_eq!(grid.view().hidden, [JsonColumn::Member("b".into())]);
        let first = grid.cells(&open.doc, grid.rows[0]);
        assert_eq!(
            first[0].cell,
            xml_atlas_engine::grid_json::JsonCell::Scalar {
                text: "1".into(),
                kind: xml_atlas_engine::xml::NodeKind::Number,
            }
        );
    }

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/json");

    fn json_file_bar(name: &str) -> Bar {
        let mut bar = Bar::new();
        let doc = Document::open(format!("{FIXTURES}/{name}")).expect("a fixture");
        assert_eq!(doc.kind, DocKind::Json, "{name}");
        bar.app.add_document(doc);
        bar.settle();
        bar
    }

    /// Every JSON fixture opens, draws its views and answers a click on each of its first
    /// rows without a panic, with nothing of the XML-only views on screen (DATA-12).
    #[test]
    fn every_json_fixture_draws_and_selects() {
        let mut names: Vec<String> = std::fs::read_dir(FIXTURES)
            .expect("the fixtures")
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".json"))
            .collect();
        names.sort();
        assert!(names.len() >= 16, "{names:?}");
        for name in names {
            let mut bar = json_file_bar(&name);
            view_texts(&mut bar);
            let count = bar.app.docs.active().unwrap().doc.index.len().min(40) as u32;
            for id in 1..count {
                bar.app.docs.active_mut().unwrap().select(id);
                view_texts(&mut bar);
                let open = bar.app.docs.active().unwrap();
                assert_eq!(open.selected, Some(id), "{name} node {id}");
                assert!(open.grid.is_none(), "{name}: no grid for JSON");
            }
        }
    }

    /// Every TOML fixture opens with the problems its name promises, draws its views and
    /// answers a click on each of its first rows without a panic.
    #[test]
    fn every_toml_fixture_draws_and_selects() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/toml");
        let mut seen = 0;
        for entry in std::fs::read_dir(folder).expect("the fixtures") {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            let doc = Document::open(&path).expect("a fixture");
            assert_eq!(doc.kind, DocKind::Toml, "{name}");
            let problems = match name.as_str() {
                "errors.toml" => 5,
                "defined-twice.toml" => 2,
                _ => 0,
            };
            assert_eq!(doc.problems().len(), problems, "{name}");
            let mut bar = Bar::new();
            bar.app.add_document(doc);
            bar.settle();
            view_texts(&mut bar);
            let count = bar.app.docs.active().unwrap().doc.index.len().min(40) as u32;
            for id in 1..count {
                bar.app.docs.active_mut().unwrap().select(id);
                view_texts(&mut bar);
                let open = bar.app.docs.active().unwrap();
                assert!(open.json_grid.is_some(), "{name} node {id}");
            }
            seen += 1;
        }
        assert_eq!(seen, 10);
    }

    /// The text follows a click in the tree, and the tree a click in the text (TREE-5,
    /// TREE-6, DATA-8).
    #[test]
    fn the_tree_and_the_text_follow_each_other_in_json() {
        let src = "{\n  \"a\": 1,\n  \"list\": [\n    10,\n    20\n  ]\n}\n";
        let mut bar = json_bar(src);
        let at = |needle: &str| src.find(needle).unwrap() as u64;
        // Selecting the second item scrolls the text to it.
        let doc = &bar.app.docs.active().unwrap().doc;
        let item = (0..doc.index.len() as u32)
            .find(|&id| doc.index.node(id).start == at("20"))
            .unwrap();
        bar.app.docs.active_mut().unwrap().select(item);
        // The text view is asked to scroll to it; the next frame does.
        assert_eq!(
            bar.app.docs.active().unwrap().text.scroll_to,
            Some(at("20"))
        );
        view_texts(&mut bar);
        let open = bar.app.docs.active().unwrap();
        // The node under a byte of the text: the innermost value.
        assert_eq!(open.element_at(at("20")), Some(item));
        assert_eq!(
            open.element_at(at("10") + 1)
                .map(|id| open.doc.index.node(id).start),
            Some(at("10"))
        );
        let list = open.element_at(at("[")).unwrap();
        assert_eq!(
            open.doc.index.node(list).kind,
            xml_atlas_engine::xml::NodeKind::Array
        );
        // Between two items, the array holds the byte.
        assert_eq!(open.element_at(at("20") - 1), Some(list));
    }

    /// DATA-3, DATA-4: the problems list names what is wrong in the window's words, and a
    /// repeated key is a warning.
    #[test]
    fn json_problems_are_worded_in_the_windows_language() {
        let mut bar = json_file_bar("errors.json");
        let open = bar.app.docs.active().unwrap();
        let words: Vec<String> = open
            .problems
            .iter()
            .map(|p| crate::engine_words::problem(Lang::En, &p.message))
            .collect();
        assert!(words.len() >= 8, "{words:?}");
        assert!(
            words.iter().any(|w| w == "JSON has no comments"),
            "{words:?}"
        );
        assert!(
            words.iter().any(|w| w == "this is not a number of JSON"),
            "{words:?}"
        );
        let german = crate::engine_words::problem(Lang::De, &open.problems[0].message);
        assert_ne!(german, words[0]);
        bar = json_file_bar("duplicate-keys.json");
        let open = bar.app.docs.active().unwrap();
        let warnings: Vec<String> = open
            .problems
            .iter()
            .inspect(|p| assert_eq!(p.severity, xml_atlas_engine::problems::Severity::Warning))
            .map(|p| crate::engine_words::problem(Lang::En, &p.message))
            .collect();
        assert_eq!(
            warnings,
            [
                "The key \"x\" is used twice in the object",
                "The key \"a\" is used twice in the object",
                "The key \"k\" is used twice in the object"
            ]
        );
    }

    /// Typing in a JSON document reads it again whole; the open rows and the selection stay
    /// where they were in the text, and a broken text shows its error at once.
    #[test]
    fn typing_in_json_keeps_the_open_rows_and_the_selection() {
        let src = "{\n  \"a\": [1, 2],\n  \"b\": {\"c\": true}\n}\n";
        let mut bar = json_bar(src);
        let start_of = |bar: &Bar, key: &str| {
            let doc = &bar.app.docs.active().unwrap().doc;
            (0..doc.index.len() as u32)
                .find(|&id| {
                    let n = doc.index.node(id);
                    n.head_len > 0 && &doc.src[n.name_span()] == key.as_bytes()
                })
                .unwrap()
        };
        let b = start_of(&bar, "b");
        {
            let open = bar.app.docs.active_mut().unwrap();
            open.tree.expand(b);
            open.select(b);
        }
        assert!(view_texts(&mut bar).iter().any(|t| t == "c"));
        let typing = |text: &str, at: usize| {
            Edit::new(xml_atlas_engine::StepName::Typing).replace(at..at, text)
        };
        bar.app
            .docs
            .active_mut()
            .unwrap()
            .type_edit(typing("    ", 0))
            .unwrap();
        let texts = view_texts(&mut bar);
        assert!(texts.iter().any(|t| t == "c"), "still open: {texts:?}");
        let open = bar.app.docs.active().unwrap();
        let selected = open.selected.unwrap();
        assert_eq!(
            &open.doc.src[open.doc.index.node(selected).name_span()],
            b"b"
        );
        assert!(open.problems.is_empty());
        // A comma too many is an error at once, and the rows are still there.
        let at = open.doc.src.iter().position(|&b| b == b'2').unwrap() + 1;
        bar.app
            .docs
            .active_mut()
            .unwrap()
            .type_edit(typing(",", at))
            .unwrap();
        let texts = view_texts(&mut bar);
        assert!(texts.iter().any(|t| t == "c"), "{texts:?}");
        let open = bar.app.docs.active().unwrap();
        assert_eq!(open.problems.len(), 1);
        // Undo brings the text, the rows and the problems back.
        bar.app
            .docs
            .active_mut()
            .unwrap()
            .edit(|doc| Ok(doc.undo().is_some()))
            .unwrap();
        let open = bar.app.docs.active().unwrap();
        assert!(open.problems.is_empty());
        assert_eq!(open.doc.src.len(), src.len() + 4);
    }
}
