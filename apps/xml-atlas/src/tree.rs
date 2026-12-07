//! The tree view: draws the rows from [`xml_atlas_engine::tree`], only those on screen.

use crate::lang::Lang;
use std::ops::Range;

use egui::KeyboardShortcut;
use egui::{Align2, Color32, FontId, Key, Rect, Sense, Shape, Ui, pos2, vec2};
use xml_atlas_engine::Document;
use xml_atlas_engine::command::{self, Direction};
use xml_atlas_engine::command_data;
use xml_atlas_engine::diff::Change;
use xml_atlas_engine::references::{self, RefKind, Rules};
use xml_atlas_engine::tree::{self, Label, Row, RowKind, TreeOptions, ValueName, ValueShown};
use xml_atlas_engine::tree_rows::Rows;
use xml_atlas_engine::xml::{NONE, NodeId, NodeKind, NodeSplice, ROOT};

use crate::app::{Note, Open, Shift, What};
use crate::compare_view::Mark;
use crate::icons;
use crate::keys;
use crate::theme;

const INDENT: f32 = 14.0;

/// Rows kept above a row the tree jumps to, for context.
const CONTEXT_ROWS: usize = 5;

/// Keys the tree answers to (TREE-8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKey {
    Up,
    Down,
    /// Expands; on an expanded element, moves to its first row.
    Right,
    /// Collapses; on a collapsed or leaf row, moves to the parent element.
    Left,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Edits from the tree (TREE-9), on the marked row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeCommand {
    /// F2: rename the element in place.
    Rename,
    /// Enter, or a double-click: change a JSON or TOML value in place (DATA-14).
    EditValue,
    /// Delete: the element, comment or text; on an attribute row, the attribute.
    Delete,
    /// Ctrl+D.
    Duplicate,
    /// Alt+Shift+Up and Alt+Shift+Down.
    Move(Direction),
    /// Back to the tree as it opened (TREE-14); not an edit.
    CollapseAll,
    /// Ctrl+Shift+F: Find only inside the element (TEXT-26); not an edit.
    FindIn,
    /// F12: select what the reference finds (REF-3); not an edit.
    GoToReference,
}

/// An element being renamed in place. Enter saves, Escape or a click elsewhere cancels.
struct Rename {
    id: NodeId,
    /// The field changes the value, not the name (DATA-14).
    value: bool,
    name: String,
    /// Keyboard focus has been asked for.
    focused: bool,
}

pub struct TreeState {
    pub options: TreeOptions,
    expanded: Vec<bool>,
    rows: Vec<Row>,
    /// The row marked as selected. Usually the selected element, but an attribute or text
    /// row when that was clicked.
    selected: Option<Row>,
    dirty: bool,
    /// Row to show at the top on the next frame.
    scroll_to: Option<usize>,
    /// Rows on screen in the last frame.
    visible: Range<usize>,
    /// What the rows on screen show (TREE-7).
    kept: Rows,
    rename: Option<Rename>,
}

impl TreeState {
    pub fn new(doc: &Document) -> Self {
        let mut s = Self {
            options: TreeOptions::default(),
            expanded: vec![false; doc.index.len()],
            rows: Vec::new(),
            selected: None,
            dirty: true,
            scroll_to: None,
            visible: 0..0,
            kept: Rows::default(),
            rename: None,
        };
        if let Some(root) = tree::root(doc) {
            s.expanded[root as usize] = true;
        }
        s
    }

    /// The expanded elements.
    pub fn expanded_ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.expanded
            .iter()
            .enumerate()
            .filter(|(_, e)| **e)
            .map(|(id, _)| id as NodeId)
    }

    /// Expands `id`.
    pub fn expand(&mut self, id: NodeId) {
        if let Some(e) = self.expanded.get_mut(id as usize)
            && !*e
        {
            *e = true;
            self.dirty = true;
        }
    }

    /// Collapses every element except the root, as after opening (TREE-3, TREE-14), and
    /// scrolls to the top. The selection stays; the rows are made again on the next frame.
    pub fn collapse_all(&mut self, doc: &Document) {
        self.expanded.fill(false);
        if let Some(root) = tree::root(doc) {
            self.expanded[root as usize] = true;
        }
        self.dirty = true;
        self.scroll_to = Some(0);
    }

    /// Follows a change that replaced nodes (D19) instead of building the rows again: only
    /// the rows under the changed element are made again. The scroll stays.
    pub fn follow(&mut self, doc: &Document, ns: &NodeSplice) {
        tree::follow(doc, ns, &mut self.expanded, self.options, &mut self.rows);
        self.selected = self.selected.and_then(|r| r.follow(ns));
        if let Some(rename) = &mut self.rename {
            match ns.map(rename.id) {
                Some(id) => rename.id = id,
                None => self.rename = None,
            }
        }
        self.scroll_to = None;
    }

    /// Marks `row` as selected, without expanding or scrolling.
    pub fn mark(&mut self, row: Row) {
        self.selected = Some(row);
    }

    /// Expands every ancestor of `id`, marks it selected and scrolls to it.
    pub fn reveal(&mut self, doc: &Document, id: NodeId) {
        let mut p = doc.index.node(id).parent;
        while p != ROOT && p != NONE {
            if !self.expanded[p as usize] {
                self.expanded[p as usize] = true;
                self.dirty = true;
            }
            p = doc.index.node(p).parent;
        }
        self.selected = Some(Row::Node(id));
        self.rebuild(doc);
        self.scroll_to = self
            .rows
            .iter()
            .position(|&r| r == Row::Node(id))
            .map(|i| i.saturating_sub(CONTEXT_ROWS));
    }

    /// Selects `id` if it is visible, else the closest ancestor that is, without expanding
    /// anything, and scrolls to it. For a click in the text with automatic expansion off
    /// (TREE-12).
    pub fn select_visible(&mut self, doc: &Document, id: NodeId) {
        // The topmost collapsed ancestor is the one shown: everything above it is expanded.
        let mut shown = id;
        let mut p = doc.index.node(id).parent;
        while p != ROOT && p != NONE {
            if !self.expanded[p as usize] {
                shown = p;
            }
            p = doc.index.node(p).parent;
        }
        self.selected = Some(Row::Node(shown));
        self.rebuild(doc);
        self.scroll_to = self
            .rows
            .iter()
            .position(|&r| r == Row::Node(shown))
            .map(|i| i.saturating_sub(CONTEXT_ROWS));
    }

    /// Scrolls just enough to show `row`, if it is off screen.
    /// Leaves the tree scrolled where it is, after an edit re-selected the same element
    /// (TREE-12: typing does not move the tree).
    pub fn keep_scroll(&mut self) {
        self.scroll_to = None;
    }

    pub fn keep_visible(&mut self, row: Row) {
        let Some(i) = self.rows.iter().position(|&r| r == row) else {
            return;
        };
        let height = self.visible.len().max(1);
        if i < self.visible.start {
            self.scroll_to = Some(i);
        } else if i + 1 >= self.visible.end {
            // The last row in `visible` may be cut off, so treat it as off screen.
            self.scroll_to = Some((i + 2).saturating_sub(height));
        }
    }

    /// Applies `key`: expands or collapses, or returns the row to select.
    pub fn key(&mut self, doc: &Document, key: TreeKey) -> Option<Row> {
        self.rebuild(doc);
        let last = self.rows.len().checked_sub(1)?;
        let Some(cur) = self
            .selected
            .and_then(|s| self.rows.iter().position(|&r| r == s))
        else {
            return self.rows.first().copied();
        };
        let page = self.visible.len().saturating_sub(1).max(1);
        let row = self.rows[cur];
        let target = match key {
            TreeKey::Up => cur.saturating_sub(1),
            TreeKey::Down => (cur + 1).min(last),
            TreeKey::Home => 0,
            TreeKey::End => last,
            TreeKey::PageUp => cur.saturating_sub(page),
            TreeKey::PageDown => (cur + page).min(last),
            TreeKey::Right => match row {
                Row::Node(id) if tree::has_children(doc, row, self.options) => {
                    if !self.expanded[id as usize] {
                        self.set_expanded(doc, id, true);
                        return None;
                    }
                    (cur + 1).min(last)
                }
                _ => return None,
            },
            TreeKey::Left => {
                if let Row::Node(id) = row
                    && self.expanded[id as usize]
                    && tree::has_children(doc, row, self.options)
                {
                    self.set_expanded(doc, id, false);
                    return None;
                }
                let parent = match row {
                    Row::Node(id)
                        if doc.index.node(id).kind == NodeKind::Element
                            || doc.index.node(id).kind.is_value() =>
                    {
                        doc.index.node(id).parent
                    }
                    _ => row.element(doc),
                };
                if parent == ROOT || parent == NONE {
                    return None;
                }
                self.rows.iter().position(|&r| r == Row::Node(parent))?
            }
        };
        (target != cur).then(|| self.rows[target])
    }

    /// The marked row.
    #[cfg(test)]
    pub fn is_expanded(&self, id: NodeId) -> bool {
        self.expanded[id as usize]
    }

    pub fn selected(&self) -> Option<Row> {
        self.selected
    }

    /// Shows or hides attribute rows.
    pub fn set_attributes(&mut self, show: bool) {
        if self.options.attributes != show {
            self.options.attributes = show;
            // A hidden attribute row hands its mark to its element.
            if let (false, Some(Row::Attribute { element, .. })) = (show, self.selected) {
                self.selected = Some(Row::Node(element));
            }
            self.dirty = true;
        }
    }

    /// Expands `id` when it is collapsed, and collapses it when it is expanded.
    pub fn toggle(&mut self, doc: &Document, id: NodeId) {
        let on = !self.expanded[id as usize];
        self.set_expanded(doc, id, on);
    }

    /// Expands or collapses `id`, changing only the rows under it.
    fn set_expanded(&mut self, doc: &Document, id: NodeId, on: bool) {
        if self.dirty {
            // The rows are made again anyway.
            if let Some(e) = self.expanded.get_mut(id as usize) {
                *e = on;
            }
        } else {
            tree::set_expanded(
                doc,
                id,
                on,
                &mut self.expanded,
                self.options,
                &mut self.rows,
            );
        }
    }

    fn rebuild(&mut self, doc: &Document) {
        if self.dirty {
            tree::visible_rows(doc, &self.expanded, self.options, &mut self.rows);
            self.dirty = false;
        }
    }
}

/// A tree's context menu: draws the entries for a row of the document and returns the one
/// chosen.
pub type Menu<'a, C> = &'a dyn Fn(&mut Ui, &Document, Row) -> Option<C>;

/// What a click did in a tree's rows this frame; `C` is what its context menu offers.
/// What a tree is drawn with besides its rows.
#[derive(Clone, Copy)]
pub struct Overlay<'a> {
    /// An element shown as broken (TEXT-10); `NONE` for no one.
    pub stale: NodeId,
    /// The parts that differ from the other document, in document order, for the compare
    /// view (DIFF-10): their rows are tinted and signed.
    pub marks: &'a [Mark],
    /// The window's language, for the counts a JSON row shows (DATA-6).
    pub lang: Lang,
}

pub struct Clicks<C> {
    /// An element's arrow was clicked, or its row double-clicked.
    pub toggle: Option<NodeId>,
    /// A row was clicked, or right-clicked.
    pub clicked: Option<Row>,
    /// A command chosen from a row's context menu.
    pub chosen: Option<(Row, C)>,
    /// The rename editor was closed: saved (true) or cancelled.
    renamed: Option<bool>,
    /// A row with nothing to expand was double-clicked.
    double: Option<Row>,
}

/// Draws the tree; `font` is the one chosen in View > Font… (TEXT-25), if any.
pub fn show(ui: &mut Ui, open: &mut Open, font: Option<&FontId>, lang: Lang) {
    let stale = open.doc.stale().unwrap_or(NONE);
    let rules = open.rules().cloned();
    let menu = |ui: &mut Ui, doc: &Document, row| {
        if doc.kind.is_data() {
            data_menu(ui, lang, doc, row)
        } else {
            context_menu(ui, lang, doc, rules.as_deref(), row)
        }
    };
    let menu: Option<Menu<'_, TreeCommand>> = Some(&menu);
    let clicks = draw(
        ui,
        &open.doc,
        &mut open.tree,
        font,
        "tree",
        Overlay {
            stale,
            marks: &[],
            lang,
        },
        menu,
    );
    if clicks.toggle.is_some() || clicks.clicked.is_some() {
        open.keys = crate::app::Pane::Tree;
    }
    if let Some(id) = clicks.toggle {
        open.tree.toggle(&open.doc, id);
    }
    if let Some(row) = clicks.clicked {
        select_row(open, row);
    }
    if let Some(save) = clicks.renamed {
        finish_rename(open, save);
    }
    if let Some(row) = clicks.double
        && let Row::Node(id) = row
        && open.doc.kind.is_data()
        && command_data::has_value(&open.doc, id)
    {
        run(open, row, TreeCommand::EditValue);
    }
    if let Some((row, command)) = clicks.chosen {
        select_row(open, row);
        run(open, row, command);
    }
}

/// Draws the rows of `doc`'s tree in `state`, only those on screen, and returns what was
/// clicked. With `menu`, a right-click marks the row and opens that menu on it.
pub fn draw<C>(
    ui: &mut Ui,
    doc: &Document,
    state: &mut TreeState,
    font: Option<&FontId>,
    id_salt: &str,
    overlay: Overlay<'_>,
    menu: Option<Menu<'_, C>>,
) -> Clicks<C> {
    let Overlay { stale, marks, lang } = overlay;
    state.rebuild(doc);
    ui.spacing_mut().item_spacing.y = 0.0;
    let font = font.cloned().unwrap_or_else(|| FontId::proportional(13.0));
    let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 4.0;
    let mut area = egui::ScrollArea::both().id_salt(id_salt).auto_shrink(false);
    if let Some(top) = state.scroll_to.take() {
        area = area.vertical_scroll_offset(top as f32 * row_h);
    }
    let theme = theme::current(ui);
    let visuals = &theme.visuals;
    let mut clicks = Clicks {
        toggle: None,
        clicked: None,
        chosen: None,
        renamed: None,
        double: None,
    };
    let mut rename_shown = false;
    area.show_rows(ui, row_h, state.rows.len(), |ui, range| {
        state.visible = range.clone();
        let on_screen = &state.rows[range];
        let shown = state.kept.show(doc, state.options, on_screen);
        for (&row, shown) in on_screen.iter().zip(shown) {
            let (rect, resp) = ui
                .allocate_exact_size(vec2(ui.available_width().max(300.0), row_h), Sense::click());
            let painter = ui.painter();
            let selected = state.selected == Some(row);
            if selected {
                painter.rect_filled(rect, 2.0, visuals.selection.bg_fill);
            } else if resp.hovered() {
                painter.rect_filled(rect, 2.0, visuals.widgets.hovered.weak_bg_fill);
            }
            // What differs from the other document (DIFF-10): the row tinted.
            let differs = if marks.is_empty() {
                None
            } else {
                let attribute = match &shown.label {
                    Label::Attribute { name, .. } => Some(name.as_str()),
                    _ => None,
                };
                diff_of(marks, doc, row, attribute)
            };
            let diff_color = differs.map(|change| crate::text_view::diff_color(change, &theme));
            if let Some(color) = diff_color {
                painter.rect_filled(rect, 2.0, color.gamma_multiply(0.22));
            }
            // A bookmark (TREE-15): a bar at the row's left edge.
            if let Row::Node(id) = row
                && crate::bookmarks::is_marked(doc, id)
            {
                painter.rect_filled(
                    Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
                    1.0,
                    crate::bookmarks::color(visuals),
                );
            }
            let x = rect.left() + shown.depth as f32 * INDENT;
            let expandable = shown.expandable;
            if let (true, Row::Node(id)) = (expandable, row) {
                arrow(
                    painter,
                    pos2(x + INDENT * 0.5, rect.center().y),
                    state.expanded[id as usize],
                    visuals.weak_text_color(),
                );
            }
            // An element whose text typing broke shows its last good state (TEXT-10).
            let strong = if row == Row::Node(stale) {
                visuals.error_fg_color
            } else if selected {
                visuals.selection.stroke.color
            } else {
                visuals.text_color()
            };
            let weak = visuals.weak_text_color();
            icons::draw(
                painter,
                pos2(x + INDENT + 2.0 + icons::WIDTH / 2.0 - 2.0, rect.center().y),
                shown.kind,
                &theme.syntax,
            );
            let left = pos2(x + INDENT + 2.0 + icons::WIDTH, rect.center().y);
            let text = |pos, s: &str, color| {
                painter.text(pos, Align2::LEFT_CENTER, s, font.clone(), color)
            };
            let renaming = state.rename.as_mut().filter(|r| row == Row::Node(r.id));
            if let Some(rename) = renaming {
                rename_shown = true;
                // A value's field stands after its name, where the value was.
                let mut from = left.x;
                if rename.value
                    && let Label::Value { name, .. } = &shown.label
                {
                    let name = value_name(name);
                    if !name.is_empty() {
                        from = text(left, &name, strong).right() + 8.0;
                    }
                }
                let at = Rect::from_min_max(pos2(from - 2.0, rect.top()), rect.max);
                if let Some(save) = rename_editor(ui, at, rename) {
                    clicks.renamed = Some(save);
                }
                continue;
            }
            let end = match &shown.label {
                Label::Element { name, hint } => {
                    let r = text(left, name, strong);
                    match hint {
                        Some(hint) => text(pos2(r.right() + 8.0, left.y), hint, weak).right(),
                        None => r.right(),
                    }
                }
                Label::Attribute { name, value } => {
                    let r = text(left, name, strong);
                    text(
                        pos2(r.right() + 4.0, left.y),
                        &format!("= \"{value}\""),
                        weak,
                    )
                    .right()
                }
                Label::Text(s) => text(left, s, weak).right(),
                Label::Value { name, shown: what } => {
                    let name = value_name(name);
                    let at = if name.is_empty() {
                        left.x
                    } else {
                        text(left, &name, strong).right() + 8.0
                    };
                    let (words, color) = match what {
                        ValueShown::Members(n) => (lang.json_members(*n as u64), weak),
                        ValueShown::Items(n) => (lang.json_items(*n as u64), weak),
                        ValueShown::Text(t) => (t.clone(), value_color(shown.kind, &theme.syntax)),
                    };
                    text(pos2(at, left.y), &words, color).right()
                }
            };
            // The sign says it without the colour.
            if let (Some(change), Some(color)) = (differs, diff_color) {
                text(
                    pos2(end + 10.0, left.y),
                    crate::text_view::diff_sign(change),
                    color,
                );
            }
            if let Some(menu) = menu {
                // A right-click marks the row, then offers what can be done to it.
                if resp.secondary_clicked() {
                    clicks.clicked = Some(row);
                }
                resp.context_menu(|ui| {
                    if let Some(command) = menu(ui, doc, row) {
                        clicks.chosen = Some((row, command));
                    }
                });
            }
            if resp.clicked() {
                let on_arrow = resp
                    .interact_pointer_pos()
                    .is_some_and(|p| p.x < x + INDENT + 2.0);
                match row {
                    Row::Node(id) if expandable && on_arrow => clicks.toggle = Some(id),
                    _ => clicks.clicked = Some(row),
                }
            }
            if resp.double_clicked() {
                match row {
                    Row::Node(id) if expandable => clicks.toggle = Some(id),
                    _ => clicks.double = Some(row),
                }
            }
        }
    });
    if state.rename.is_some() && !rename_shown && clicks.renamed.is_none() {
        // The row scrolled out of view or was collapsed away: the rename is cancelled.
        state.rename = None;
    }
    clicks
}

/// Runs `command` on `row` (TREE-9). Each edit is one undo step; the selection follows a
/// moved element, goes to a copy, and after a delete to the element that took its place.
pub fn run(open: &mut Open, row: Row, command: TreeCommand) {
    if open.doc.kind.is_data() {
        return run_data(open, row, command);
    }
    let doc = &open.doc;
    let element = match row {
        Row::Node(id) if doc.index.node(id).kind == NodeKind::Element => Some(id),
        _ => None,
    };
    let position = element.map(|id| doc.index.element_position(id));
    match (command, row) {
        (TreeCommand::CollapseAll, _) => open.tree.collapse_all(&open.doc),
        // XML's values are edited in the grid.
        (TreeCommand::EditValue, _) => {}
        // The app opens the Find bar on the selection, which the click made this element.
        (TreeCommand::FindIn, _) => open.find_requested = element.is_some(),
        (TreeCommand::GoToReference, _) => crate::ref_preview::go_to_target(open),
        (TreeCommand::Rename, _) => match element {
            Some(id) => {
                let name = String::from_utf8_lossy(doc.index.name(&doc.src, id)).into_owned();
                open.tree.rename = Some(Rename {
                    id,
                    value: false,
                    name,
                    focused: false,
                });
            }
            None => open.note = Some(Note::refused(open.lang.status_only_rename())),
        },
        (TreeCommand::Delete, Row::Attribute { element, index }) => {
            let Some((name, _)) = doc
                .index
                .attributes(&doc.src, element)
                .into_iter()
                .nth(index as usize)
            else {
                return;
            };
            open.command(
                What::RemoveAttribute,
                |d| command::remove_attribute(d, element, &name).map(Some),
                Shift::None,
            );
        }
        (TreeCommand::Delete, Row::FoldedText(element)) => open.command(
            What::DeleteText,
            |d| command::set_text(d, element, "").map(Some),
            Shift::None,
        ),
        (TreeCommand::Delete, Row::Node(id)) => {
            let shift = position.map_or(Shift::None, Shift::Remove);
            open.command(What::Delete, |d| command::delete(d, id).map(Some), shift);
        }
        (TreeCommand::Duplicate | TreeCommand::Move(_), _) => {
            let (Some(id), Some(p)) = (element, position) else {
                open.note = Some(Note::refused(open.lang.status_only_move()));
                return;
            };
            let next = |p: &[u32], up: bool| {
                let mut q = p.to_vec();
                let last = q.last_mut().expect("an element has a position");
                *last = if up {
                    last.saturating_sub(1)
                } else {
                    *last + 1
                };
                q
            };
            match command {
                TreeCommand::Duplicate => open.command(
                    What::Duplicate,
                    |d| command::duplicate(d, id).map(Some),
                    Shift::Insert(next(&p, false)),
                ),
                TreeCommand::Move(direction) => {
                    let other = next(&p, direction == Direction::Up);
                    open.command(
                        What::Move,
                        |d| command::move_element(d, id, direction).map(Some),
                        Shift::Swap(p, other),
                    );
                }
                _ => unreachable!("matched above"),
            }
        }
    }
}

/// [`run`] for a JSON or TOML document (DATA-14).
fn run_data(open: &mut Open, row: Row, command: TreeCommand) {
    if command == TreeCommand::CollapseAll {
        return open.tree.collapse_all(&open.doc);
    }
    let Row::Node(id) = row else { return };
    match command {
        TreeCommand::Rename | TreeCommand::EditValue => {
            // An item of an array has no name: F2 changes its value.
            let value = command == TreeCommand::EditValue || !command_data::has_name(&open.doc, id);
            let (text, what) = if value {
                (command_data::value_text(&open.doc, id), What::ChangeValue)
            } else {
                (command_data::name_text(&open.doc, id), What::Rename)
            };
            match text {
                Ok(name) => {
                    open.tree.rename = Some(Rename {
                        id,
                        value,
                        name,
                        focused: false,
                    });
                }
                Err(e) => open.data_command(what, |_| Err(e), None),
            }
        }
        TreeCommand::Delete => open.data_command(
            What::Delete,
            |d| command_data::delete(d, id).map(Some),
            None,
        ),
        TreeCommand::Duplicate => open.data_command(
            What::Duplicate,
            |d| command_data::duplicate(d, id).map(Some),
            None,
        ),
        TreeCommand::Move(direction) => open.data_command(
            What::Move,
            |d| command_data::move_value(d, id, direction).map(Some),
            None,
        ),
        TreeCommand::CollapseAll | TreeCommand::FindIn | TreeCommand::GoToReference => {}
    }
}

/// The right-click menu of a row of a JSON or TOML tree.
fn data_menu(ui: &mut Ui, lang: Lang, doc: &Document, row: Row) -> Option<TreeCommand> {
    let Row::Node(id) = row else { return None };
    let allowed = command_data::allowed(doc, id);
    let mut chosen = None;
    let mut item =
        |ui: &mut Ui, enabled: bool, text: &str, shortcut: &KeyboardShortcut, command| {
            let shortcut = keys::text(ui.ctx(), lang, shortcut);
            let button = egui::Button::new(text).shortcut_text(shortcut);
            if ui.add_enabled(enabled, button).clicked() {
                chosen = Some(command);
            }
        };
    let value = allowed.value;
    item(
        ui,
        value,
        lang.tree_edit_value(),
        &keys::ENTER,
        TreeCommand::EditValue,
    );
    item(
        ui,
        allowed.name,
        lang.tree_rename(),
        &keys::EDIT,
        TreeCommand::Rename,
    );
    item(
        ui,
        allowed.delete,
        lang.tree_delete(),
        &keys::DELETE,
        TreeCommand::Delete,
    );
    item(
        ui,
        allowed.duplicate,
        lang.tree_duplicate(),
        &keys::DUPLICATE,
        TreeCommand::Duplicate,
    );
    ui.separator();
    item(
        ui,
        allowed.up,
        lang.tree_move_up(),
        &keys::MOVE_UP,
        TreeCommand::Move(Direction::Up),
    );
    item(
        ui,
        allowed.down,
        lang.tree_move_down(),
        &keys::MOVE_DOWN,
        TreeCommand::Move(Direction::Down),
    );
    ui.separator();
    if ui.button(lang.tree_collapse_all()).clicked() {
        chosen = Some(TreeCommand::CollapseAll);
    }
    chosen
}

fn value_name(name: &ValueName) -> String {
    match name {
        ValueName::Key(key) => key.clone(),
        ValueName::Item(item) => format!("[{item}]"),
        ValueName::Top => String::new(),
    }
}

/// The rename field, over the row's label. `Some(true)` when Enter saves it, `Some(false)`
/// when Escape or a click elsewhere closes it.
fn rename_editor(ui: &mut Ui, at: Rect, rename: &mut Rename) -> Option<bool> {
    let resp = ui.put(
        at,
        egui::TextEdit::singleline(&mut rename.name)
            .id_salt("tree-rename")
            .margin(vec2(2.0, 0.0)),
    );
    if !rename.focused {
        resp.request_focus();
        rename.focused = true;
    }
    resp.lost_focus()
        .then(|| ui.input(|i| i.key_pressed(Key::Enter)))
}

fn finish_rename(open: &mut Open, save: bool) {
    let Some(rename) = open.tree.rename.take() else {
        return;
    };
    if !save {
        return;
    }
    if open.doc.kind.is_data() {
        let Rename {
            id, value, name, ..
        } = rename;
        return if value {
            open.data_command(
                What::ChangeValue,
                |d| command_data::set_value(d, id, &name),
                None,
            );
        } else {
            open.data_command(What::Rename, |d| command_data::rename(d, id, &name), None);
        };
    }
    let unchanged = open.doc.index.name(&open.doc.src, rename.id) == rename.name.as_bytes();
    open.command(
        What::Rename,
        |d| {
            if unchanged {
                return Ok(None);
            }
            command::rename(d, rename.id, &rename.name).map(Some)
        },
        Shift::None,
    );
}

/// The right-click menu of a row. Returns the command chosen.
fn context_menu(
    ui: &mut Ui,
    lang: Lang,
    doc: &Document,
    rules: Option<&Rules>,
    row: Row,
) -> Option<TreeCommand> {
    let idx = &doc.index;
    let mut chosen = None;
    let mut item =
        |ui: &mut Ui, enabled: bool, text: &str, shortcut: &KeyboardShortcut, command| {
            let shortcut = keys::text(ui.ctx(), lang, shortcut);
            let button = egui::Button::new(text).shortcut_text(shortcut);
            if ui.add_enabled(enabled, button).clicked() {
                chosen = Some(command);
            }
        };
    // A reference first: where it goes is what a right-click on one is most often for.
    if rules.is_some_and(|r| is_reference(doc, r, row)) {
        item(
            ui,
            true,
            lang.tree_reference(),
            &keys::GO_TO_REFERENCE,
            TreeCommand::GoToReference,
        );
        ui.separator();
    }
    match row {
        Row::Node(id) if idx.node(id).kind == NodeKind::Element => {
            let inner = Some(id) != idx.root_element();
            item(
                ui,
                true,
                lang.tree_rename(),
                &keys::EDIT,
                TreeCommand::Rename,
            );
            item(
                ui,
                inner,
                lang.tree_delete(),
                &keys::DELETE,
                TreeCommand::Delete,
            );
            item(
                ui,
                inner,
                lang.tree_duplicate(),
                &keys::DUPLICATE,
                TreeCommand::Duplicate,
            );
            ui.separator();
            item(
                ui,
                true,
                lang.tree_find_in(),
                &crate::find_bar::OPEN_WITHIN,
                TreeCommand::FindIn,
            );
            ui.separator();
            let up = inner && has_sibling(doc, id, Direction::Up);
            let down = inner && has_sibling(doc, id, Direction::Down);
            item(
                ui,
                up,
                lang.tree_move_up(),
                &keys::MOVE_UP,
                TreeCommand::Move(Direction::Up),
            );
            item(
                ui,
                down,
                lang.tree_move_down(),
                &keys::MOVE_DOWN,
                TreeCommand::Move(Direction::Down),
            );
        }
        Row::Attribute { .. } => item(
            ui,
            true,
            lang.tree_delete_attribute(),
            &keys::DELETE,
            TreeCommand::Delete,
        ),
        Row::Node(_) | Row::FoldedText(_) => item(
            ui,
            true,
            lang.tree_delete(),
            &keys::DELETE,
            TreeCommand::Delete,
        ),
    }
    ui.separator();
    if ui.button(lang.tree_collapse_all()).clicked() {
        chosen = Some(TreeCommand::CollapseAll);
    }
    if chosen.is_some() {
        ui.close();
    }
    chosen
}

/// Whether `row` is a reference (REF-2): an include element, or an attribute row whose
/// value is one.
fn is_reference(doc: &Document, rules: &Rules, row: Row) -> bool {
    match row {
        Row::Node(id) => references::include_at(doc, rules, id).is_some(),
        Row::Attribute { element, index } => references::references(doc, rules, element)
            .iter()
            .any(|r| r.site == element && r.kind == RefKind::Attribute(index as usize)),
        Row::FoldedText(_) => false,
    }
}

/// Whether element `id` has an element sibling before or after it, so it can move there.
pub fn has_sibling(doc: &Document, id: NodeId, direction: Direction) -> bool {
    let idx = &doc.index;
    let is_element = |c: NodeId| idx.node(c).kind == NodeKind::Element;
    match direction {
        Direction::Up => idx
            .children(idx.node(id).parent)
            .take_while(|&c| c != id)
            .any(is_element),
        Direction::Down => {
            std::iter::successors(idx.next_sibling(id), |&c| idx.next_sibling(c)).any(is_element)
        }
    }
}

/// An element row selects the element. An attribute or text row selects its element for the
/// grid, highlights a text node in the text view, and stays marked in the tree.
pub fn select_row(open: &mut Open, row: Row) {
    open.select(row.element(&open.doc));
    match row {
        Row::Node(id) => open.focus(id),
        Row::Attribute { element, index } => open.mark_attribute(element, index),
        Row::FoldedText(element) => open.mark_text(element),
    }
    open.tree.selected = Some(row);
    open.tree.scroll_to = None;
}

/// The colour a JSON scalar is drawn in: the syntax colours of the theme (D29).
fn value_color(kind: RowKind, syntax: &theme::Syntax) -> Color32 {
    match kind {
        RowKind::String => syntax.attribute_value,
        RowKind::Number => syntax.tag,
        _ => syntax.punctuation,
    }
}

/// How a row differs from the other document, if it does (DIFF-10). An element is marked
/// when it lies inside a part that is only on one side; a text, when it overlaps a part; an
/// attribute, when a difference names it on this element. `marks` are in document order.
fn diff_of(marks: &[Mark], doc: &Document, row: Row, attribute: Option<&str>) -> Option<Change> {
    let overlapping = |a: u64, b: u64| {
        let first = marks.partition_point(|m| m.range.end <= a);
        marks[first..]
            .iter()
            .take_while(|m| m.range.start < b)
            .find(|m| m.attribute.is_none())
            .map(|m| m.change)
    };
    match row {
        Row::Node(id) => {
            let n = doc.index.node(id);
            if n.kind.is_value() {
                // A JSON value: marked as its part is; an object or an array that holds a
                // difference is marked as changed (DATA-21).
                let first = marks.partition_point(|m| m.range.end <= n.start);
                let within = marks[first..]
                    .iter()
                    .take_while(|m| m.range.start <= n.start)
                    .find(|m| m.attribute.is_none() && n.end <= m.range.end)
                    .map(|m| m.change);
                within.or_else(|| overlapping(n.start, n.end).map(|_| Change::Changed))
            } else if n.kind == NodeKind::Element {
                let first = marks.partition_point(|m| m.range.end <= n.start);
                marks[first..]
                    .iter()
                    .take_while(|m| m.range.start <= n.start)
                    .find(|m| m.attribute.is_none() && n.end <= m.range.end)
                    .map(|m| m.change)
            } else {
                overlapping(n.start, n.end)
            }
        }
        Row::FoldedText(element) => {
            let span = doc.index.folded_span(&doc.src, element)?;
            overlapping(span.start as u64, span.end as u64)
        }
        Row::Attribute { element, .. } => {
            let (name, n) = (attribute?, doc.index.node(element));
            let head = n.start..n.start + u64::from(n.head_len);
            let first = marks.partition_point(|m| m.range.end <= head.start);
            marks[first..]
                .iter()
                .take_while(|m| m.range.start < head.end)
                .find(|m| m.attribute.as_deref() == Some(name) && m.range == head)
                .map(|m| m.change)
        }
    }
}

fn arrow(painter: &egui::Painter, c: egui::Pos2, expanded: bool, color: Color32) {
    let s = 3.5;
    let pts = if expanded {
        vec![
            pos2(c.x - s, c.y - s * 0.6),
            pos2(c.x + s, c.y - s * 0.6),
            pos2(c.x, c.y + s * 0.8),
        ]
    } else {
        vec![
            pos2(c.x - s * 0.6, c.y - s),
            pos2(c.x + s * 0.8, c.y),
            pos2(c.x - s * 0.6, c.y + s),
        ]
    };
    painter.add(Shape::convex_polygon(pts, color, egui::Stroke::NONE));
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"<r a="1"><x><y/></x><z>t</z></r>"#;

    fn setup() -> (Document, TreeState) {
        let doc = Document::from_bytes(DOC.as_bytes().to_vec());
        let mut t = TreeState::new(&doc);
        t.rebuild(&doc);
        (doc, t)
    }

    fn name(doc: &Document, row: Row) -> String {
        match tree::label(doc, row) {
            tree::Label::Element { name, .. } => name,
            tree::Label::Attribute { name, .. } => format!("@{name}"),
            tree::Label::Text(t) => format!("'{t}'"),
            tree::Label::Value { .. } => unreachable!("an XML test"),
        }
    }

    /// Presses `key` and follows the selection, as the app does.
    fn press(doc: &Document, t: &mut TreeState, key: TreeKey) -> String {
        if let Some(row) = t.key(doc, key) {
            t.selected = Some(row);
        }
        t.rebuild(doc);
        t.selected.map(|r| name(doc, r)).unwrap_or_default()
    }

    /// TREE-12: with expansion off, a click on a hidden element selects its topmost collapsed
    /// ancestor and expands nothing; on a visible one it selects the element itself.
    #[test]
    fn select_visible_stops_at_the_collapsed_ancestor() {
        let (doc, mut t) = setup();
        let idx = &doc.index;
        let r = idx.children(ROOT).next().unwrap();
        let x = idx.children(r).next().unwrap();
        let y = idx.children(x).next().unwrap();
        assert_eq!(idx.node(y).parent, x);
        t.expanded[x as usize] = false;
        t.select_visible(&doc, y);
        assert_eq!(t.selected, Some(Row::Node(x)));
        assert!(!t.expanded[x as usize], "nothing is expanded");
        t.expanded[x as usize] = true;
        t.select_visible(&doc, y);
        assert_eq!(t.selected, Some(Row::Node(y)));
    }

    /// TREE-7 and AGENTS.md, rule 2: a frame in which nothing changed reads nothing from the
    /// document, however large the row's value is.
    #[test]
    fn an_idle_frame_works_out_no_row() {
        let big = "Größe ".repeat(10_000);
        let src = format!("\u{feff}<r a=\"{big}\" b=\"2\">\r\n<t>{big}</t></r>");
        let mut doc = Document::from_bytes(src.into_bytes());
        let mut state = TreeState::new(&doc);
        let ctx = egui::Context::default();
        let frame = |doc: &Document, state: &mut TreeState| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                draw::<()>(
                    ui,
                    doc,
                    state,
                    None,
                    "test",
                    Overlay {
                        stale: NONE,
                        marks: &[],
                        lang: Lang::default(),
                    },
                    None,
                );
            });
            out.textures_delta.clear();
            state.kept.worked_out()
        };
        for _ in 0..3 {
            frame(&doc, &mut state);
        }
        let settled = frame(&doc, &mut state);
        assert!(settled >= 4, "the rows on screen: {settled}");
        for _ in 0..10 {
            assert_eq!(frame(&doc, &mut state), settled);
        }
        let at = doc.src.len() - "</r>".len();
        doc.apply(
            xml_atlas_engine::Edit::new(xml_atlas_engine::StepName::Other("Type".into()))
                .replace(at..at, " "),
        )
        .unwrap();
        assert!(frame(&doc, &mut state) > settled, "after an edit");
    }

    #[test]
    fn arrows_walk_the_visible_rows() {
        let (doc, mut t) = setup();
        // Nothing selected yet: any key selects the first row.
        assert_eq!(press(&doc, &mut t, TreeKey::Down), "r");
        assert_eq!(press(&doc, &mut t, TreeKey::Down), "@a");
        assert_eq!(press(&doc, &mut t, TreeKey::Down), "x");
        assert_eq!(press(&doc, &mut t, TreeKey::End), "z");
        assert_eq!(press(&doc, &mut t, TreeKey::Down), "z");
        assert_eq!(press(&doc, &mut t, TreeKey::Home), "r");
        assert_eq!(press(&doc, &mut t, TreeKey::Up), "r");
    }

    #[test]
    fn right_expands_then_steps_in_and_left_collapses_then_steps_out() {
        let (doc, mut t) = setup();
        press(&doc, &mut t, TreeKey::Down);
        press(&doc, &mut t, TreeKey::Down);
        assert_eq!(press(&doc, &mut t, TreeKey::Down), "x");
        // Right on collapsed `x` expands it and stays; again steps to `y`.
        assert_eq!(press(&doc, &mut t, TreeKey::Right), "x");
        assert_eq!(press(&doc, &mut t, TreeKey::Right), "y");
        // `y` has nothing under it: Right does nothing, Left goes to the parent.
        assert_eq!(press(&doc, &mut t, TreeKey::Right), "y");
        assert_eq!(press(&doc, &mut t, TreeKey::Left), "x");
        // Left on expanded `x` collapses it and stays; again goes to `r`.
        assert_eq!(press(&doc, &mut t, TreeKey::Left), "x");
        assert_eq!(press(&doc, &mut t, TreeKey::Down), "z");
        assert_eq!(press(&doc, &mut t, TreeKey::Left), "r");
        // The root has no parent row.
        assert_eq!(press(&doc, &mut t, TreeKey::Left), "r");
    }

    #[test]
    fn left_from_attribute_and_text_rows_goes_to_their_element() {
        let (doc, mut t) = setup();
        press(&doc, &mut t, TreeKey::Down);
        assert_eq!(press(&doc, &mut t, TreeKey::Down), "@a");
        assert_eq!(press(&doc, &mut t, TreeKey::Left), "r");
        assert_eq!(press(&doc, &mut t, TreeKey::End), "z");
        press(&doc, &mut t, TreeKey::Right);
        assert_eq!(press(&doc, &mut t, TreeKey::Right), "'t'");
        assert_eq!(press(&doc, &mut t, TreeKey::Left), "z");
    }

    #[test]
    fn collapse_all_leaves_only_the_root_expanded() {
        let (doc, mut t) = setup();
        // Nothing selected yet: the first key selects the first row.
        press(&doc, &mut t, TreeKey::Down);
        press(&doc, &mut t, TreeKey::End);
        press(&doc, &mut t, TreeKey::Right);
        assert_eq!(press(&doc, &mut t, TreeKey::Right), "'t'");
        press(&doc, &mut t, TreeKey::Home);
        press(&doc, &mut t, TreeKey::Down);
        press(&doc, &mut t, TreeKey::Down);
        press(&doc, &mut t, TreeKey::Right);
        assert_eq!(press(&doc, &mut t, TreeKey::Right), "y");
        assert_eq!(t.rows.len(), 6);

        t.collapse_all(&doc);
        t.rebuild(&doc);
        let names: Vec<_> = t.rows.iter().map(|&r| name(&doc, r)).collect();
        assert_eq!(names, ["r", "@a", "x", "z"]);
        assert_eq!(
            t.expanded_ids().collect::<Vec<_>>(),
            [doc.index.root_element().unwrap()]
        );
        assert_eq!(t.scroll_to, Some(0));
        // The selection stays, though its row is hidden; a key starts again at the top.
        assert_eq!(name(&doc, t.selected.unwrap()), "y");
        assert_eq!(press(&doc, &mut t, TreeKey::Down), "r");
    }

    #[test]
    fn keep_visible_scrolls_only_when_needed() {
        let (doc, mut t) = setup();
        t.visible = 1..3;
        let rows = t.rows.clone();
        t.keep_visible(rows[1]);
        assert_eq!(t.scroll_to, None);
        t.keep_visible(rows[0]);
        assert_eq!(t.scroll_to, Some(0));
        t.scroll_to = None;
        // The last visible row may be cut off: scroll so the row is fully shown.
        t.keep_visible(rows[3]);
        assert_eq!(t.scroll_to, Some(3));
        assert_eq!(
            rows.len(),
            4,
            "{:?}",
            rows.iter().map(|&r| name(&doc, r)).collect::<Vec<_>>()
        );
    }

    /// DIFF-10: the rows that differ are told from the rest: an element inside an added part,
    /// the attribute that changed and not its neighbour, and a text that changed.
    #[test]
    fn rows_that_differ_are_found() {
        use xml_atlas_engine::diff::{DiffOptions, compare};
        let left = Document::from_bytes(
            b"<r a=\"1\" b=\"2\"><t>old</t><gone><in/></gone><same>s</same></r>".to_vec(),
        );
        let right = Document::from_bytes(
            b"<r a=\"9\" b=\"2\"><t>new</t><same>s</same><added><in/></added></r>".to_vec(),
        );
        let result = compare(&left, &right, &DiffOptions::default());
        let (lm, rm) = (
            crate::compare_view::marks(&result, true),
            crate::compare_view::marks(&result, false),
        );
        let element = |doc: &Document, name: &str| {
            doc.index
                .children(doc.index.root_element().unwrap())
                .find(|&c| doc.index.name(&doc.src, c) == name.as_bytes())
                .unwrap()
        };
        let r = |doc: &Document| doc.index.root_element().unwrap();
        // Left: attribute `a` changed, `b` did not; `t`'s text changed; `gone` and what is in
        // it are only here; `same` is not marked.
        let attr = |element, index| Row::Attribute { element, index };
        assert_eq!(
            diff_of(&lm, &left, attr(r(&left), 0), Some("a")),
            Some(Change::Changed)
        );
        assert_eq!(diff_of(&lm, &left, attr(r(&left), 1), Some("b")), None);
        assert_eq!(
            diff_of(&lm, &left, Row::FoldedText(element(&left, "t")), None),
            Some(Change::Changed)
        );
        let gone = element(&left, "gone");
        assert_eq!(
            diff_of(&lm, &left, Row::Node(gone), None),
            Some(Change::Removed)
        );
        let inside = left.index.children(gone).next().unwrap();
        assert_eq!(
            diff_of(&lm, &left, Row::Node(inside), None),
            Some(Change::Removed)
        );
        assert_eq!(
            diff_of(&lm, &left, Row::Node(element(&left, "same")), None),
            None
        );
        assert_eq!(diff_of(&lm, &left, Row::Node(r(&left)), None), None);
        // Right: `added` and what is in it.
        let added = element(&right, "added");
        assert_eq!(
            diff_of(&rm, &right, Row::Node(added), None),
            Some(Change::Added)
        );
        let inside = right.index.children(added).next().unwrap();
        assert_eq!(
            diff_of(&rm, &right, Row::Node(inside), None),
            Some(Change::Added)
        );
        assert_eq!(
            diff_of(&rm, &right, Row::Node(element(&right, "same")), None),
            None
        );
    }
}
