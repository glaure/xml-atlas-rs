//! The grid view of a JSON or TOML document: the items of an array or the members of an
//! object as rows (`docs/spec/data.md`, DATA-9). It reads only the rows in sight, each frame.

use egui::{Color32, Key, RichText, Ui, vec2};
use xml_atlas_engine::command_data;
use xml_atlas_engine::grid_json::{JsonCell, JsonColumn, JsonGrid, JsonSort, Shape};
use xml_atlas_engine::xml::{NodeId, NodeKind};

use crate::app::{Note, Open, Pane, What};
use crate::grid::{hatch, nested_text, outline, path_line};
use crate::keys;
use crate::lang::Lang;
use crate::table;

/// The table's column before the grid's own: the row number.
const LEAD: usize = 1;
const COLUMN_WIDTH: f32 = 140.0;
const COLUMN_MIN: f32 = 40.0;
/// Rows moved by Page Up and Page Down.
const PAGE_ROWS: usize = 20;

/// A cell being edited in place (DATA-14). Enter saves, Escape or a click elsewhere
/// cancels.
pub struct CellEditor {
    row: NodeId,
    column: usize,
    /// The value, or the key's member.
    node: NodeId,
    /// The field changes the key, not the value.
    rename: bool,
    text: String,
    /// Keyboard focus has been asked for.
    focused: bool,
}

/// What a click or key in the grid asks for.
enum Action {
    /// Start editing a cell of a row.
    Edit(NodeId, usize),
    /// The editor closed: save its text, or not.
    Close {
        save: bool,
    },
    /// Mark a row, and a cell of it, and highlight the value in the text.
    Focus(NodeId, Option<usize>),
    /// Make a value the selection; the grid shows its items or members.
    Enter(NodeId),
    Sort(Option<JsonSort>),
    Hide(JsonColumn),
    Show(Option<JsonColumn>),
}

/// The keys the grid answers to, as `crate::grid::GridKey`.
pub fn key(open: &mut Open, key: crate::grid::GridKey) {
    use crate::grid::GridKey;
    let Some(grid) = &open.json_grid else { return };
    let Some(last) = grid.rows.len().checked_sub(1) else {
        return;
    };
    let cur = open
        .focus
        .and_then(|f| grid.rows.iter().position(|&r| grid.holds(&open.doc, r, f)));
    let columns = grid.columns.len();
    let shown = |i: usize| !grid.is_hidden(&grid.columns[i]);
    match (key, cur, open.grid_cell) {
        (GridKey::Left, Some(_), cell) => {
            open.grid_cell = cell.and_then(|c| (0..c).rev().find(|&i| shown(i)));
            open.grid_reveal_cell = true;
            return;
        }
        (GridKey::Right, Some(_), cell) => {
            let from = cell.map_or(0, |c| c + 1);
            if let Some(next) = (from..columns).find(|&i| shown(i)) {
                open.grid_cell = Some(next);
                open.grid_reveal_cell = true;
            }
            return;
        }
        (GridKey::Left | GridKey::Right, None, _) => return,
        (GridKey::Edit, Some(c), Some(column)) => {
            return start_edit(open, grid.rows[c], column);
        }
        (GridKey::Edit, ..) => {
            open.note = Some(Note::refused(open.lang.status_mark_cell()));
            return;
        }
        (GridKey::Enter, Some(c), cell) => {
            let row = grid.rows[c];
            let shown = cell.map(|i| grid.cells(&open.doc, row)[i].node);
            let target = match shown {
                Some(node) => node,
                None => Some(row),
            };
            if let Some(id) = target
                && open.doc.index.node(id).kind.is_container()
                && id != grid.parent
            {
                open.select(id);
            }
            return;
        }
        (GridKey::Enter, None, _) => return,
        _ => {}
    }
    let target = match (cur, key) {
        (None, _) => 0,
        (Some(c), GridKey::Up) => c.saturating_sub(1),
        (Some(c), GridKey::Down) => (c + 1).min(last),
        (Some(_), GridKey::Home) => 0,
        (Some(_), GridKey::End) => last,
        (Some(c), GridKey::PageUp) => c.saturating_sub(PAGE_ROWS),
        (Some(c), GridKey::PageDown) => (c + PAGE_ROWS).min(last),
        _ => return,
    };
    let row = grid.rows[target];
    open.focus(row);
    open.grid_scroll_to = Some(target);
}

pub fn show(ui: &mut Ui, open: &mut Open, lang: Lang) {
    let Some(grid) = &open.json_grid else { return };
    let mut after = vec![lang.grid_rows(grid.rows.len() as u64)];
    match grid.view().hidden.len() {
        0 => {}
        n => after.push(lang.grid_columns_hidden(n as u64)),
    }
    path_line(ui, RichText::new(&grid.path).strong(), &after);
    let scroll = open.grid_scroll_to.take();
    let reveal = std::mem::take(&mut open.grid_reveal_cell);
    let parent = grid.parent;
    let action = ui.scope(|ui| {
        ui.style_mut().interaction.selectable_labels = false;
        egui::ScrollArea::horizontal()
            .id_salt(("json-grid-across", parent))
            .auto_shrink(false)
            .show(ui, |ui| table(ui, lang, open, scroll, reveal))
            .inner
    });
    if let Some(action) = action.inner {
        // Closing the editor is not a click into the grid.
        if !matches!(action, Action::Close { .. }) {
            open.keys = Pane::Grid;
        }
        run(open, action);
    }
}

/// Opens the editor on a cell, or says why the cell cannot be edited.
fn start_edit(open: &mut Open, row: NodeId, column: usize) {
    let Some(grid) = &open.json_grid else { return };
    if column >= grid.columns.len() {
        return;
    }
    let rename = grid.columns[column] == JsonColumn::Key;
    let Some(node) = grid.cells(&open.doc, row)[column].node else {
        open.note = Some(Note::refused(open.lang.grid_why_no_value()));
        return;
    };
    let (text, what) = if rename {
        (command_data::name_text(&open.doc, node), What::Rename)
    } else {
        (command_data::value_text(&open.doc, node), What::ChangeValue)
    };
    match text {
        Ok(text) => {
            open.focus(node);
            open.grid_cell = Some(column);
            open.data_edit = Some(CellEditor {
                row,
                column,
                node,
                rename,
                text,
                focused: false,
            });
        }
        Err(e) => open.data_command(what, |_| Err(e), Some(column)),
    }
}

fn close_edit(open: &mut Open, save: bool) {
    let Some(editor) = open.data_edit.take() else {
        return;
    };
    if !save {
        return;
    }
    let CellEditor {
        column,
        node,
        rename,
        text,
        ..
    } = editor;
    if rename {
        open.data_command(
            What::Rename,
            |d| command_data::rename(d, node, &text),
            Some(column),
        );
    } else {
        open.data_command(
            What::ChangeValue,
            |d| command_data::set_value(d, node, &text),
            Some(column),
        );
    }
}

/// The in-place editor. `Some(true)` when Enter saves it, `Some(false)` when Escape or a
/// click elsewhere closes it.
fn cell_editor(ui: &mut Ui, editor: &mut CellEditor) -> Option<bool> {
    let resp = ui.add(
        egui::TextEdit::singleline(&mut editor.text)
            .id_salt("data-cell-editor")
            .desired_width(f32::INFINITY)
            .margin(vec2(2.0, 0.0)),
    );
    if !editor.focused {
        resp.request_focus();
        editor.focused = true;
    }
    resp.lost_focus()
        .then(|| ui.input(|i| i.key_pressed(Key::Enter)))
}

fn run(open: &mut Open, action: Action) {
    match action {
        Action::Edit(row, column) => start_edit(open, row, column),
        Action::Close { save } => close_edit(open, save),
        Action::Focus(id, column) => {
            open.focus(id);
            open.grid_cell = column;
        }
        Action::Enter(id) => open.select(id),
        Action::Sort(sort) => {
            let Some(grid) = &mut open.json_grid else {
                return;
            };
            grid.sort(&open.doc, sort);
            let focus = open.focus;
            open.grid_scroll_to =
                focus.and_then(|f| grid.rows.iter().position(|&r| grid.holds(&open.doc, r, f)));
        }
        Action::Hide(column) => {
            if let Some(grid) = &mut open.json_grid {
                grid.hide(&column);
                let hidden = |i: usize| grid.columns.get(i).is_none_or(|c| grid.is_hidden(c));
                if open.grid_cell.is_some_and(hidden) {
                    open.grid_cell = None;
                }
            }
        }
        Action::Show(column) => {
            if let Some(grid) = &mut open.json_grid {
                match column {
                    Some(c) => grid.show(&c),
                    None => grid.show_all(),
                }
            }
        }
    }
}

fn column_name(lang: Lang, column: &JsonColumn) -> String {
    match column {
        JsonColumn::Key => lang.grid_column_key().to_string(),
        JsonColumn::Value => lang.grid_column_value().to_string(),
        JsonColumn::Member(key) => key.clone(),
    }
}

/// The colour of a scalar: the syntax colours of the theme, as in the tree (D29).
fn scalar_color(kind: NodeKind, syntax: &crate::theme::Syntax) -> Color32 {
    match kind {
        NodeKind::String => syntax.attribute_value,
        NodeKind::Number => syntax.tag,
        _ => syntax.punctuation,
    }
}

fn draw_cell(ui: &mut Ui, lang: Lang, cell: &JsonCell) {
    match cell {
        JsonCell::Absent => hatch(ui, ui.max_rect()),
        JsonCell::Text(text) => {
            ui.add(egui::Label::new(text).truncate());
        }
        JsonCell::Scalar { text, kind } => {
            let color = scalar_color(*kind, &crate::theme::current(ui).syntax);
            ui.add(egui::Label::new(RichText::new(text).color(color)).truncate());
        }
        JsonCell::Members(n) => {
            let words = lang.json_members(*n as u64);
            ui.add(egui::Label::new(nested_text(ui, words)).truncate());
        }
        JsonCell::Items(n) => {
            let words = lang.json_items(*n as u64);
            ui.add(egui::Label::new(nested_text(ui, words)).truncate());
        }
    }
}

/// The table. Returns what a click asked for.
fn table(
    ui: &mut Ui,
    lang: Lang,
    open: &mut Open,
    scroll: Option<usize>,
    reveal: bool,
) -> Option<Action> {
    let Open {
        json_grid,
        doc,
        focus,
        grid_cell,
        data_edit,
        ..
    } = open;
    let grid = json_grid.as_ref()?;
    let doc = &*doc;
    let mut action = None;
    let mut editor_shown = false;
    let shown: Vec<usize> = (0..grid.columns.len())
        .filter(|&i| !grid.is_hidden(&grid.columns[i]))
        .collect();
    let mut reveal_rect = None;
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    let digits = grid.rows.len().to_string().len() as f32;
    let number_width = digits
        * ui.fonts_mut(|f| f.glyph_width(&egui::TextStyle::Body.resolve(ui.style()), '0'))
        + 16.0;
    let mut columns = vec![table::Column::new(number_width, number_width)];
    columns.resize(
        LEAD + shown.len(),
        table::Column::new(COLUMN_WIDTH, COLUMN_MIN),
    );
    let revealed = grid_cell
        .filter(|_| reveal)
        .and_then(|ci| shown.iter().position(|&i| i == ci))
        .map(|at| LEAD + at);
    let body = table::Table::new(ui, ("json-grid", grid.parent), columns)
        .scroll_to_row(scroll)
        .keep_column(revealed)
        .header(row_h + 2.0, |row| {
            while let Some(column) = row.next_column() {
                let by = (column >= LEAD).then(|| &grid.columns[shown[column - LEAD]]);
                let mut text = match by {
                    Some(c) => column_name(lang, c),
                    None => "#".to_string(),
                };
                if let (Some(sort), Some(c)) = (&grid.view().sort, by)
                    && &sort.column == c
                {
                    text.push_str(if sort.descending { " ⏷" } else { " ⏶" });
                }
                let resp = row.col(|ui| {
                    ui.strong(text);
                });
                if let Some(a) = header_action(lang, grid, by, &resp) {
                    action = Some(a);
                }
            }
        });
    body.rows(row_h, grid.rows.len(), |row| {
        let i = row.index();
        let id = grid.rows[i];
        let marked = focus.is_some_and(|f| grid.holds(doc, id, f));
        row.set_selected(marked);
        let cells = grid.cells(doc, id);
        let mut cell_action = None;
        while let Some(column) = row.next_column() {
            if column < LEAD {
                row.col(|ui| {
                    ui.label(RichText::new(grid.number(i).to_string()).weak());
                    if reveal && marked && grid_cell.is_none() {
                        reveal_rect = Some(ui.max_rect());
                    }
                });
                continue;
            }
            let ci = shown[column - LEAD];
            let cell = &cells[ci];
            let container = cell
                .node
                .filter(|&n| doc.index.node(n).kind.is_container() && n != grid.parent);
            let resp = row.col(|ui| {
                if let Some(editor) = data_edit.as_mut().filter(|e| e.row == id && e.column == ci) {
                    editor_shown = true;
                    if let Some(save) = cell_editor(ui, editor) {
                        cell_action = Some(Action::Close { save });
                    }
                    return;
                }
                draw_cell(ui, lang, &cell.cell);
                if marked && *grid_cell == Some(ci) {
                    outline(ui);
                    if reveal {
                        reveal_rect = Some(ui.max_rect());
                    }
                }
            });
            let target = cell.node.unwrap_or(id);
            let editable = cell.node.is_some_and(|n| {
                if grid.columns[ci] == JsonColumn::Key {
                    command_data::has_name(doc, n)
                } else {
                    command_data::has_value(doc, n)
                }
            });
            if resp.double_clicked() && container.is_some() && grid.columns[ci] != JsonColumn::Key {
                cell_action = container.map(Action::Enter);
            } else if resp.double_clicked() && editable {
                cell_action = Some(Action::Edit(id, ci));
            } else if resp.clicked() || resp.secondary_clicked() {
                cell_action = Some(Action::Focus(target, Some(ci)));
            }
            resp.context_menu(|ui| {
                if editable {
                    let button = egui::Button::new(lang.grid_edit()).shortcut_text(keys::text(
                        ui.ctx(),
                        lang,
                        &keys::EDIT,
                    ));
                    if ui.add(button).clicked() {
                        cell_action = Some(Action::Edit(id, ci));
                    }
                }
                if let Some(c) = container {
                    let button = egui::Button::new(lang.grid_open()).shortcut_text(keys::text(
                        ui.ctx(),
                        lang,
                        &keys::ENTER,
                    ));
                    if ui.add(button).clicked() {
                        cell_action = Some(Action::Enter(c));
                    }
                }
            });
        }
        let Some(resp) = row.response() else { return };
        let row_container = doc.index.node(id).kind.is_container() && id != grid.parent;
        if resp.double_clicked() && row_container && !matches!(cell_action, Some(Action::Enter(_)))
        {
            action = Some(Action::Enter(id));
        } else if cell_action.is_some() {
            action = cell_action;
        } else if action.is_none() && resp.clicked() {
            action = Some(Action::Focus(id, None));
        }
    });
    if let Some(rect) = reveal_rect {
        ui.scroll_to_rect(rect, None);
    }
    // The edited row scrolled out of view: its editor is gone, so the edit is cancelled.
    if data_edit.is_some() && !editor_shown && action.is_none() {
        action = Some(Action::Close { save: false });
    }
    action
}

/// A click on a header sorts by it, again reverses; on `#` it restores document order. Its
/// menu sorts, hides and shows columns.
fn header_action(
    lang: Lang,
    grid: &JsonGrid,
    by: Option<&JsonColumn>,
    resp: &egui::Response,
) -> Option<Action> {
    let current = grid.view().sort.as_ref();
    let mut action = None;
    if resp.clicked() {
        action = Some(Action::Sort(by.map(|c| JsonSort {
            column: c.clone(),
            descending: current.is_some_and(|s| &s.column == c && !s.descending),
        })));
    }
    resp.context_menu(|ui| {
        if let Some(c) = by {
            for (label, descending) in [
                (lang.grid_sort_ascending(), false),
                (lang.grid_sort_descending(), true),
            ] {
                if ui.button(label).clicked() {
                    action = Some(Action::Sort(Some(JsonSort {
                        column: c.clone(),
                        descending,
                    })));
                }
            }
        }
        if ui
            .add_enabled(
                current.is_some(),
                egui::Button::new(lang.grid_document_order()),
            )
            .clicked()
        {
            action = Some(Action::Sort(None));
        }
        ui.separator();
        if let Some(c) = by
            && grid.shape == Shape::Items
            && ui.button(lang.grid_hide_column()).clicked()
        {
            action = Some(Action::Hide(c.clone()));
        }
        let hidden = &grid.view().hidden;
        ui.add_enabled_ui(!hidden.is_empty(), |ui| {
            ui.menu_button(lang.grid_show_column(), |ui| {
                for c in hidden {
                    if ui.button(column_name(lang, c)).clicked() {
                        action = Some(Action::Show(Some(c.clone())));
                    }
                }
                ui.separator();
                if ui.button(lang.grid_show_all()).clicked() {
                    action = Some(Action::Show(None));
                }
            });
        });
    });
    action
}
