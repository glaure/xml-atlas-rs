//! The grid view of a JSON document: the items of an array or the members of an object as
//! rows (`docs/spec/data.md`, DATA-9). It reads only the rows in sight, each frame.

use egui::{Color32, RichText, Ui};
use xml_atlas_engine::grid_json::{JsonCell, JsonColumn, JsonGrid, JsonSort, Shape};
use xml_atlas_engine::xml::{NodeId, NodeKind};

use crate::app::{Open, Pane};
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

/// What a click or key in the grid asks for.
enum Action {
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
    let cur = open.focus.and_then(|f| {
        let parent = open.doc.index.node(f).parent;
        grid.rows.iter().position(|&r| r == f || r == parent)
    });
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
        // Nothing is edited in the grid in step 1 (DATA-13).
        (GridKey::Edit, ..) => return,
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
        open.keys = Pane::Grid;
        run(open, action);
    }
}

fn run(open: &mut Open, action: Action) {
    match action {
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
            open.grid_scroll_to = grid
                .rows
                .iter()
                .position(|&r| focus.is_some_and(|f| f == r || open.doc.index.node(f).parent == r));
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
        ..
    } = open;
    let grid = json_grid.as_ref()?;
    let doc = &*doc;
    let mut action = None;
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
        let marked = focus.is_some_and(|f| f == id || doc.index.node(f).parent == id);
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
                draw_cell(ui, lang, &cell.cell);
                if marked && *grid_cell == Some(ci) {
                    outline(ui);
                    if reveal {
                        reveal_rect = Some(ui.max_rect());
                    }
                }
            });
            let target = cell.node.unwrap_or(id);
            if resp.double_clicked() && container.is_some() {
                cell_action = container.map(Action::Enter);
            } else if resp.clicked() || resp.secondary_clicked() {
                cell_action = Some(Action::Focus(target, Some(ci)));
            }
            resp.context_menu(|ui| {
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
