//! The formatted view (`docs/spec/text.md`, TEXT-24, TEXT-37 to TEXT-44; `docs/decisions.md`,
//! D52): in the text view's place, the document as Format would write it, from
//! `xml_atlas_engine::formatted`. It cannot be typed into. The cursor, the selection and every
//! mark stay bytes of the file, so tree, grid, Find, the problems list and the split views act
//! on it as on the file's text. Only the rows on screen are made each frame.

use std::ops::Range;

use egui::text::CCursor;
use egui::{
    Align2, Event, EventFilter, FontId, Galley, ImeEvent, Key, Rect, Sense, Stroke, Ui, pos2, vec2,
};
use xml_atlas_engine::formatted::{self, Formatted, Row};
use xml_atlas_engine::text::{self, LineColumns, Selection};
use xml_atlas_engine::{Document, FormatOptions};

use crate::app::{Note, Open};
use crate::highlight::{self, line_job};
use crate::problems_panel;
use crate::scroll::{self, BAR, RowScroll};
use crate::theme;

/// Rows up to this many bytes are laid out whole; of a longer one only the columns on
/// screen, as for a long line (TEXT-5).
const WHOLE_ROW_BYTES: usize = 4000;

/// Columns laid out beyond each side of the view on a long row.
const MARGIN_COLUMNS: usize = 64;

/// How far back from the view's left edge a long row's layout looks for a `<`, so that its
/// colours start right.
const BACK_TO_TAG_BYTES: usize = 512;

/// Rows kept above or below what the view scrolls to.
const CONTEXT_ROWS: usize = 3;

/// A tab is shown as this many spaces (TEXT-4).
const TAB_WIDTH: usize = text::TAB_WIDTH;

/// How many long stretches keep their columns.
const LONG_KEPT: usize = 64;

/// The formatted view of a tab (TEXT-24), for all its views.
#[derive(Debug, Default)]
pub struct FormattedView {
    /// The rows, made again when the document or the format options change.
    layout: Option<Formatted>,
    /// Something was typed: the notice says that the view cannot be edited (TEXT-38).
    pub refused: bool,
    /// Columns of the long stretches of the file on screen (TEXT-5).
    long: LongParts,
}

/// Columns of long stretches of the file, by their bytes, for one revision of it.
#[derive(Debug, Default)]
struct LongParts {
    revision: u64,
    parts: Vec<(Range<usize>, LineColumns)>,
}

/// Where a row's parts are: the columns its indent takes, and each stretch of the file on
/// it with the column it starts at.
#[derive(Clone, Debug)]
struct Parts {
    indent: usize,
    parts: Vec<(Range<usize>, usize)>,
    /// Columns of the whole row.
    total: usize,
}

impl FormattedView {
    /// The rows, when they are the document's as it is.
    pub fn rows(&self, doc: &Document) -> Option<&Formatted> {
        self.layout.as_ref().filter(|l| l.is_current(doc))
    }
}

impl Open {
    /// Turns the formatted view on (TEXT-24): every view keeps the text at its top, the
    /// cursor and the selection. Not in a compare or merge tab (TEXT-43), nor for a document
    /// that is not well-formed (TEXT-42). Returns whether it is on.
    pub fn show_formatted(&mut self, options: FormatOptions) -> bool {
        if self.formatted_view.is_some() {
            return true;
        }
        if self.read_only || self.merge.is_some() {
            return false;
        }
        // Typing may have left the index behind the text (D19).
        self.settle();
        let Ok(layout) = Formatted::new(&self.doc, options) else {
            return false;
        };
        let top = match self.formatted_left.take() {
            // Back where it was, when the file's text was not scrolled meanwhile: its top row
            // may start before that byte.
            Some((revision, scroll, top))
                if revision == self.doc.revision() && scroll == self.text.scroll =>
            {
                top
            }
            _ => self.text_top(),
        };
        self.text.scroll = RowScroll {
            top: layout.row_of(&self.doc, top),
            px: 0.0,
        };
        self.text.left = 0.0;
        self.text.goal = None;
        self.text.preedit = None;
        self.text.scroll_to = None;
        self.formatted_view = Some(FormattedView {
            layout: Some(layout),
            ..Default::default()
        });
        true
    }

    /// Turns the formatted view off: the file's text, at the same place.
    pub fn show_file_text(&mut self) {
        let Some(view) = self.formatted_view.take() else {
            return;
        };
        let top = match view.rows(&self.doc) {
            Some(rows) => rows
                .rows(&self.doc, self.text.scroll.top, 1)
                .first()
                .map_or(0, Row::start),
            None => self.text.followed_top(&self.doc),
        };
        self.place_text_top(top);
        self.formatted_left = Some((self.doc.revision(), self.text.scroll, top));
    }

    /// Why the formatted view cannot be shown in this tab, if it cannot: `true` for a
    /// document that is not well-formed, `false` for a compare or merge tab.
    pub fn why_no_formatted(&self) -> Option<bool> {
        if self.read_only || self.merge.is_some() {
            Some(false)
        } else if self.doc.index.error.is_some() {
            Some(true)
        } else {
            None
        }
    }

    /// Makes the rows again after the document or the format options changed, keeping the
    /// text at the top of the active view (TEXT-31). A document that is no longer
    /// well-formed goes back to the file's text, and the notice says why (TEXT-42).
    pub fn follow_formatted(&mut self, options: &FormatOptions) {
        let Some(view) = &self.formatted_view else {
            return;
        };
        if view
            .layout
            .as_ref()
            .is_some_and(|l| l.is_for(&self.doc, *options))
        {
            return;
        }
        let top = match view.rows(&self.doc) {
            // Only the options changed.
            Some(rows) => rows
                .rows(&self.doc, self.text.scroll.top, 1)
                .first()
                .map_or(0, Row::start),
            None => self.text.followed_top(&self.doc),
        };
        if self.doc.stale().is_some() {
            self.settle();
        }
        match Formatted::new(&self.doc, *options) {
            Ok(layout) => {
                self.text.scroll.top = layout.row_of(&self.doc, top);
                if let Some(view) = &mut self.formatted_view {
                    view.layout = Some(layout);
                }
            }
            Err(_) => {
                self.formatted_view = None;
                self.place_text_top(top);
                self.note = Some(Note::refused(self.lang.formatted_left()));
            }
        }
    }

    /// The first byte at the top of the active view, as it was last drawn.
    fn text_top(&self) -> usize {
        if self.text.revision == self.doc.revision() {
            return self.text.top_byte.min(self.doc.src.len());
        }
        let line = self.text.scroll.top.min(self.doc.line_count() - 1);
        self.doc.line_starts[line] as usize
    }

    /// Scrolls the file's text so that byte `top` is in the row at the top.
    fn place_text_top(&mut self, top: usize) {
        let line = self.doc.line_of(top as u64);
        self.text.left = 0.0;
        self.text.goal = None;
        if self.text.wrapped {
            let pos = self.text.wrap.row_of(&self.doc, top);
            self.text.scroll = RowScroll {
                top: pos.line,
                px: pos.row as f32 * self.text.row_h,
            };
        } else {
            self.text.scroll = RowScroll { top: line, px: 0.0 };
            if self.doc.line(line).len() > WHOLE_ROW_BYTES {
                // Along a long line: sideways to it.
                self.text.scroll_to = Some(top as u64);
            }
        }
    }
}

/// The formatted view of `open`, of its active view's state, in the text view's place.
/// Gives the response of the text, for its right-click menu (TEXT-33).
pub fn show(ui: &mut Ui, open: &mut Open, font: &FontId) -> egui::Response {
    ui.spacing_mut().item_spacing.y = 0.0;
    let row_h = ui.fonts_mut(|f| f.row_height(font)).ceil() + 1.0;
    let char_w = ui.fonts_mut(|f| f.glyph_width(font, '0'));
    let id = crate::text_view::focus_id(open.text.id);
    let area_rect = ui.available_rect_before_wrap();
    ui.allocate_rect(area_rect, Sense::hover());
    let Some(mut view) = open.formatted_view.take() else {
        return ui.interact(area_rect, id, Sense::hover());
    };
    let resp = match view.layout.take().filter(|l| l.is_current(&open.doc)) {
        Some(layout) => {
            let resp = draw(ui, open, &mut view, &layout, font, row_h, char_w, area_rect);
            view.layout = Some(layout);
            resp
        }
        None => ui.interact(area_rect, id, Sense::hover()),
    };
    open.formatted_view = Some(view);
    resp
}

/// Draws the rows on screen and follows the keys and the mouse.
#[allow(clippy::too_many_arguments)]
fn draw(
    ui: &mut Ui,
    open: &mut Open,
    view: &mut FormattedView,
    layout: &Formatted,
    font: &FontId,
    row_h: f32,
    char_w: f32,
    area_rect: Rect,
) -> egui::Response {
    let theme = theme::current(ui);
    let visuals = &theme.visuals;
    let id = crate::text_view::focus_id(open.text.id);
    if view.long.revision != open.doc.revision() {
        view.long = LongParts {
            revision: open.doc.revision(),
            parts: Vec::new(),
        };
    }
    let total = layout.len();
    let digits = total.max(1).to_string().len() as f32;
    let marker_w = if open.problems.is_empty() {
        0.0
    } else {
        char_w * 2.0
    };
    let gutter = digits * char_w + 16.0 + marker_w;
    let wide = open.text.width > (area_rect.width() - BAR) as f64;
    let text_rect = Rect::from_min_max(
        area_rect.min,
        pos2(
            area_rect.right() - BAR,
            area_rect.bottom() - if wide { BAR } else { 0.0 },
        ),
    );
    let resp = ui.interact(text_rect, id, Sense::click_and_drag());
    if std::mem::take(&mut open.text.focus) {
        resp.request_focus();
    }
    let focused = ui.memory(|m| m.has_focus(id));
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: false,
                },
            )
        });
        keys(ui, open, view, layout);
    }
    open.text.preedit = None;
    if let Some(sel) = &mut open.text.sel {
        sel.anchor = text::snap(&open.doc.src, sel.anchor);
        sel.head = text::snap(&open.doc.src, sel.head);
    }

    // Scrolling, by whole rows and the pixels of the top one (TEXT-8).
    let visible = ((text_rect.height() / row_h).floor() as usize).max(1);
    let max_top = RowScroll::max_top(total, visible);
    let s = &mut open.text.scroll;
    if s.top > max_top {
        s.to(max_top, max_top);
    }
    if s.px >= row_h {
        s.px = 0.0;
    }
    let jump = open.text.scroll_to.take();
    let cursor_row = open.text.sel.map(|s| layout.row_of(&open.doc, s.head));
    if let Some(at) = jump {
        let row = layout.row_of(&open.doc, at as usize);
        open.text
            .scroll
            .to(row.saturating_sub(CONTEXT_ROWS), max_top);
    } else if open.text.reveal
        && let Some(row) = cursor_row
    {
        let top = open.text.scroll.top;
        if row < top + 1 || row + 2 > top + visible {
            let to = if row < top + 1 {
                row.saturating_sub(CONTEXT_ROWS)
            } else {
                (row + CONTEXT_ROWS + 1).saturating_sub(visible)
            };
            open.text.scroll.to(to, max_top);
        }
    }
    if ui.rect_contains_pointer(area_rect) {
        let delta = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
        open.text.scroll.by(-delta.y, row_h, max_top);
        open.text.left -= delta.x as f64;
    }
    let v_bar = Rect::from_min_max(
        pos2(text_rect.right(), area_rect.top()),
        pos2(area_rect.right(), text_rect.bottom()),
    );
    scroll::vertical_bar(
        ui,
        v_bar,
        id.with("v-bar"),
        total,
        visible,
        &mut open.text.scroll,
    );
    let RowScroll { top, px } = open.text.scroll;
    open.text.rows = top..(top + visible).min(total);
    let text_view_w = text_rect.width() - gutter;
    if wide {
        scroll::horizontal_bar(
            ui,
            Rect::from_min_max(
                pos2(text_rect.left() + gutter, text_rect.bottom()),
                pos2(text_rect.right(), area_rect.bottom()),
            ),
            id.with("h-bar"),
            open.text.width - gutter as f64,
            text_view_w as f64,
            &mut open.text.left,
        );
    }
    let room = (open.text.width - (gutter + text_view_w) as f64).max(0.0);
    open.text.left = open.text.left.clamp(0.0, room);
    let left = open.text.left;
    let left_col = (left / char_w as f64) as usize;
    let view_columns = (text_view_w / char_w).ceil() as usize;

    let doc = &open.doc;
    let src = &doc.src[..];
    let rows = layout.rows(doc, top, visible + 2);
    open.text.top_byte = rows.first().map_or(0, Row::start);
    open.text.revision = doc.revision();
    open.text.row_h = row_h;
    let numbers = ui.painter_at(Rect::from_min_max(
        text_rect.min,
        pos2(text_rect.left() + gutter, text_rect.bottom()),
    ));
    let painter = ui.painter_at(Rect::from_min_max(
        pos2(text_rect.left() + gutter - 4.0, text_rect.top()),
        text_rect.max,
    ));
    let selected = open.selected.map(|id| {
        let n = doc.index.node(id);
        n.start as usize..n.end as usize
    });
    let mark = open.mark.clone().map(|m| m.start as usize..m.end as usize);
    let sel = open.text.sel;
    let pointer_pos = ui
        .input(|i| i.pointer.interact_pos())
        .filter(|p| text_rect.contains(*p) || resp.dragged());
    let bookmarks = doc.bookmarks.starts();
    let mark_stroke = Stroke::new(1.0, theme.marked_item_outline);
    let cursor_stroke = Stroke::new(2.0, visuals.text_cursor.stroke.color);
    // Dimmer than the file's line numbers, so that they are not taken for them (TEXT-39).
    let number_color = visuals.weak_text_color().gamma_multiply(0.6);
    let mut widest: f64 = 0.0;
    let mut caret_x = None;
    let mut under: Option<(usize, usize)> = None;
    for (i, row) in rows.iter().enumerate() {
        let n = top + i;
        let y = text_rect.top() - px + i as f32 * row_h;
        let rect = Rect::from_min_size(pos2(text_rect.left(), y), vec2(text_rect.width(), row_h));
        let parts = parts(layout, row, src, &mut view.long);
        let (line, from_col, first_byte) = laid_out(
            layout,
            row,
            &parts,
            src,
            &mut view.long,
            left_col,
            view_columns,
        );
        let state = highlight::state_at(&doc.index, src, first_byte);
        let (job, _) = line_job(&line, font, &theme.syntax, state);
        let galley = painter.layout_job(job);
        widest = widest.max(gutter as f64 + parts.total as f64 * char_w as f64 + 8.0);
        let origin = pos2(
            text_rect.left() + gutter - (left - from_col as f64 * char_w as f64) as f32,
            y,
        );
        let x = |col: usize| origin.x + col_x(&galley, col.saturating_sub(from_col));
        let col_of = |at: usize, long: &mut LongParts| parts.column(src, long, at);
        let span = |r: &Range<usize>, long: &mut LongParts| {
            if r.end <= row.start() || r.start > row.end() {
                return None;
            }
            let a = if r.start <= row.start() {
                parts.indent
            } else {
                col_of(r.start, long)
            };
            let b = if r.end >= row.end() {
                parts.total
            } else {
                col_of(r.end, long)
            };
            (a < b).then_some((a, b))
        };
        if let Some((a, b)) = selected.as_ref().and_then(|r| span(r, &mut view.long)) {
            let r = Rect::from_x_y_ranges(x(a) - 1.0..=x(b) + 1.0, rect.y_range());
            painter.rect_filled(r, 2.0, theme.selected_element);
        }
        if let Some((a, b)) = mark.as_ref().and_then(|r| span(r, &mut view.long)) {
            let r = Rect::from_x_y_ranges(x(a) - 1.0..=x(b) + 1.0, rect.y_range());
            painter.rect_filled(r, 2.0, theme.marked_item);
            painter.rect_stroke(r, 2.0, mark_stroke, egui::StrokeKind::Inside);
        }
        // The text selection; the whole row with its indent where it goes on from above.
        if let Some(r) = sel.filter(|s| !s.is_empty()).map(|s| s.range())
            && r.start <= row.end()
            && r.end >= row.start()
        {
            let a = if r.start <= row.start() {
                0
            } else {
                col_of(r.start, &mut view.long)
            };
            let mut right = x(col_of(r.end, &mut view.long));
            if r.end > row.end() {
                right = x(parts.total) + char_w * 0.6;
            }
            let r = Rect::from_x_y_ranges(x(a)..=right, rect.y_range());
            painter.rect_filled(r, 0.0, theme.text_selection);
        }
        let first = bookmarks.partition_point(|&s| s < row.start());
        if bookmarks
            .get(first)
            .is_some_and(|&s| s < row.end().max(row.start() + 1))
        {
            let ground = Rect::from_min_max(
                pos2(rect.left() + marker_w, rect.top()),
                pos2(rect.left() + gutter - 3.0, rect.bottom()),
            );
            numbers.rect_filled(
                ground,
                2.0,
                crate::bookmarks::color(visuals).gamma_multiply(0.45),
            );
        }
        numbers.text(
            pos2(rect.left() + gutter - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            (n + 1).to_string(),
            font.clone(),
            number_color,
        );
        let first = open
            .problems
            .partition_point(|p| (p.offset as usize) < row.start());
        let here: Vec<_> = open.problems[first..]
            .iter()
            .take_while(|p| p.offset as usize <= row.end())
            .collect();
        for p in &here {
            let color = problems_panel::color(visuals, p.severity);
            numbers.text(
                pos2(rect.left() + 2.0, rect.center().y),
                Align2::LEFT_CENTER,
                problems_panel::symbol(p.severity),
                font.clone(),
                color,
            );
            let at = x(col_of(p.offset as usize, &mut view.long));
            let end = x(parts.total).max(at + 8.0);
            squiggle(&painter, at, end, rect.bottom() - 2.0, color);
        }
        if cursor_row == Some(n)
            && let Some(s) = sel
        {
            let col = col_of(s.head, &mut view.long);
            let cx = x(col);
            caret_x = Some(col as f64 * char_w as f64);
            if focused {
                painter.line_segment(
                    [pos2(cx, rect.top()), pos2(cx, rect.bottom())],
                    cursor_stroke,
                );
            }
        }
        painter.galley(origin, galley.clone(), visuals.text_color());
        if !here.is_empty() {
            let text: Vec<String> = here
                .iter()
                .map(|p| crate::engine_words::problem(open.lang, &p.message))
                .collect();
            ui.interact(
                rect.intersect(text_rect),
                id.with(("problem", n)),
                Sense::hover(),
            )
            .on_hover_text(text.join("\n"));
        }
        if let Some(pos) = pointer_pos.filter(|p| rect.y_range().contains(p.y)) {
            let col = from_col + galley.cursor_from_pos(pos - origin).index.0;
            under = Some((parts.byte_at(src, &mut view.long, col), row.start()));
        }
    }
    open.text.width = widest;

    // Sideways: the cursor stays in view, and a jump shows what it went to (TEXT-5).
    let margin = char_w as f64 * 4.0;
    let view_w = text_view_w as f64;
    let mut to = left;
    if let Some(x) = caret_x.filter(|_| open.text.reveal) {
        if x - margin < left {
            to = (x - margin).max(0.0);
        } else if x + margin > left + view_w {
            to = x + margin - view_w;
        }
    }
    open.text.reveal = false;
    if let Some(at) = jump {
        let at = at as usize;
        let end = match &open.mark {
            Some(m) if m.start as usize == at => m.end as usize,
            _ => at,
        };
        let row = layout.row_of(&open.doc, at);
        if let Some(r) = layout.rows(&open.doc, row, 1).first() {
            let parts = parts(layout, r, &open.doc.src, &mut view.long);
            let a = parts.column(&open.doc.src, &mut view.long, at) as f64 * char_w as f64;
            let b = parts.column(&open.doc.src, &mut view.long, end.min(r.end())) as f64
                * char_w as f64;
            if a < left || b > left + view_w {
                to = (a - view_w / 3.0).max(0.0);
            }
        }
    }
    if to != left {
        open.text.left = to;
        ui.ctx().request_repaint();
    }
    if let Some((at, row_start)) = under {
        let pressed = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed());
        let keeps = ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary))
            && open.text.sel.is_some_and(|s| s.range().contains(&at));
        let shift = ui.input(|i| i.modifiers.shift);
        if pressed && keeps {
            resp.request_focus();
        } else if pressed || resp.double_clicked() || resp.triple_clicked() {
            mouse(ui, open, layout, &resp, at);
        } else if resp.dragged()
            && let Some(s) = open.text.sel
        {
            open.text.sel = Some(s.moved(at, true));
        }
        if resp.clicked()
            && !shift
            && let Some(element) = open.element_at(row_start as u64)
        {
            // A click selects the element of its row (TEXT-40, TEXT-7).
            open.select_in(element, open.text_click_expands);
            open.text.scroll_to = None;
        }
    }
    resp
}

/// A click puts the cursor, Shift+click extends the selection, a double-click selects a word
/// and a triple-click the row.
fn mouse(ui: &Ui, open: &mut Open, layout: &Formatted, resp: &egui::Response, at: usize) {
    let shift = ui.input(|i| i.modifiers.shift);
    let range = |r: Range<usize>| Selection {
        anchor: r.start,
        head: r.end,
    };
    let sel = if resp.triple_clicked() {
        let row = layout.row_of(&open.doc, at);
        match layout.rows(&open.doc, row, 1).first() {
            Some(r) => range(r.start()..r.end()),
            None => Selection::cursor(at),
        }
    } else if resp.double_clicked() {
        range(text::word_at(&open.doc.src, at))
    } else {
        match open.text.sel {
            Some(s) if shift => s.moved(at, true),
            _ => Selection::cursor(at),
        }
    };
    open.text.sel = Some(sel);
    open.text.goal = None;
    resp.request_focus();
}

/// The keys while the view has the keyboard: moving and selecting as in the text, Copy as
/// shown (TEXT-41), and anything that would type refused (TEXT-38).
fn keys(ui: &Ui, open: &mut Open, view: &mut FormattedView, layout: &Formatted) {
    let events = ui.input(|i| i.events.clone());
    let page = open.text.rows.len().saturating_sub(1).max(1) as isize;
    for event in events {
        let doc = &open.doc;
        let src = &doc.src[..];
        let sel = open
            .text
            .sel
            .unwrap_or_else(|| Selection::cursor(text::text_start(src)));
        match event {
            Event::Text(t) if !t.is_empty() => view.refused = true,
            Event::Paste(_) | Event::Cut => view.refused = true,
            Event::Ime(ImeEvent::Commit(t)) if !t.is_empty() => view.refused = true,
            Event::Copy if !sel.is_empty() => {
                ui.ctx().copy_text(layout.text(doc, sel.range()));
            }
            Event::Key {
                key: Key::A,
                pressed: true,
                modifiers,
                ..
            } if modifiers.command_only() => {
                open.text.goal = None;
                move_to(open, text::select_all(doc));
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let word = modifiers.command || modifiers.alt;
                let shift = modifiers.shift;
                let row = layout.row_of(doc, sel.head);
                let Some(r) = layout.rows(doc, row, 1).pop() else {
                    continue;
                };
                let here = parts(layout, &r, src, &mut view.long);
                let to = match key {
                    Key::ArrowLeft if !shift && !word && !sel.is_empty() => Some(sel.range().start),
                    Key::ArrowRight if !shift && !word && !sel.is_empty() => Some(sel.range().end),
                    Key::ArrowLeft if word => Some(text::prev_word(src, sel.head)),
                    Key::ArrowRight if word => Some(text::next_word(src, sel.head)),
                    Key::ArrowLeft => Some(match here.before(src, sel.head) {
                        Some(at) => at,
                        // At the start of a row: the end of the row above, or the
                        // character before it where it ends at this byte.
                        None if row > 0 => match layout.rows(doc, row - 1, 1).first() {
                            Some(above) if above.end() == sel.head => {
                                let p = parts(layout, above, src, &mut view.long);
                                p.before(src, sel.head).unwrap_or(sel.head)
                            }
                            Some(above) => above.end(),
                            None => sel.head,
                        },
                        None => sel.head,
                    }),
                    Key::ArrowRight => Some(match here.after(src, sel.head) {
                        Some(at) => at,
                        // At the end of a row: the start of the next, or the character
                        // after it where it starts at this byte.
                        None => match layout.rows(doc, row + 1, 1).first() {
                            Some(below) if below.start() == sel.head => {
                                let p = parts(layout, below, src, &mut view.long);
                                p.after(src, sel.head).unwrap_or(sel.head)
                            }
                            Some(below) => below.start(),
                            None => sel.head,
                        },
                    }),
                    Key::Home if modifiers.command => Some(text::text_start(src)),
                    Key::End if modifiers.command => Some(src.len()),
                    Key::Home => Some(r.start()),
                    Key::End => Some(r.end()),
                    _ => None,
                };
                let vertical = match key {
                    Key::ArrowUp if !modifiers.alt => Some(-1),
                    Key::ArrowDown if !modifiers.alt => Some(1),
                    Key::PageUp => Some(-page),
                    Key::PageDown => Some(page),
                    _ => None,
                };
                if let Some(at) = to {
                    open.text.goal = None;
                    move_to(open, sel.moved(at, shift));
                } else if let Some(by) = vertical {
                    let col = open
                        .text
                        .goal
                        .unwrap_or_else(|| here.column(src, &mut view.long, sel.head));
                    let target =
                        (row as isize + by).clamp(0, (layout.len() as isize - 1).max(0)) as usize;
                    let at = match layout.rows(doc, target, 1).first() {
                        Some(t) => {
                            parts(layout, t, src, &mut view.long).byte_at(src, &mut view.long, col)
                        }
                        None => sel.head,
                    };
                    open.text.goal = Some(col);
                    move_to(open, sel.moved(at, shift));
                } else if matches!(key, Key::Backspace | Key::Delete | Key::Enter)
                    || key == Key::Tab && !modifiers.any()
                {
                    view.refused = true;
                }
            }
            _ => {}
        }
    }
}

/// The cursor moved by a key: the view follows it.
fn move_to(open: &mut Open, sel: Selection) {
    open.text.sel = Some(sel);
    open.text.reveal = true;
}

/// Where the parts of `row` are.
fn parts(layout: &Formatted, row: &Row, src: &[u8], long: &mut LongParts) -> Parts {
    let unit = layout.indent_unit();
    let unit_cols = if unit == "\t" { TAB_WIDTH } else { unit.len() };
    let indent = row.depth * unit_cols;
    let mut col = indent;
    let mut parts = Vec::with_capacity(2);
    for seg in formatted::segments(row) {
        if seg.is_empty() && !parts.is_empty() {
            continue;
        }
        let w = long.columns(src, &seg, seg.end);
        parts.push((seg, col));
        col += w;
    }
    Parts {
        indent,
        parts,
        total: col,
    }
}

/// What of `row` is laid out, tabs as spaces: all of a short row; of a long one the columns
/// on screen and a margin, from a `<` so that the colours start right (TEXT-5). With the
/// column it starts at, and its first byte of the file.
fn laid_out(
    layout: &Formatted,
    row: &Row,
    parts: &Parts,
    src: &[u8],
    long: &mut LongParts,
    left_col: usize,
    view_columns: usize,
) -> (String, usize, usize) {
    let bytes: usize = parts.parts.iter().map(|(r, _)| r.len()).sum();
    let mut out = String::new();
    if bytes <= WHOLE_ROW_BYTES {
        out.push_str(&layout.indent(row));
        for (r, _) in &parts.parts {
            out.push_str(&text::decode(&src[r.clone()]));
        }
        return (out.replace('\t', &" ".repeat(TAB_WIDTH)), 0, row.start());
    }
    let want = left_col.saturating_sub(MARGIN_COLUMNS);
    // The part the view's left edge is in, and the byte there.
    let (mut i, mut from) = (0, row.start());
    let mut from_col = 0;
    if want > parts.indent {
        for (k, (r, c)) in parts.parts.iter().enumerate() {
            let w = long.columns(src, r, r.end);
            if want < c + w || k + 1 == parts.parts.len() {
                i = k;
                let (at, _) = long.at_column(src, r, want.saturating_sub(*c));
                let back = at.saturating_sub(BACK_TO_TAG_BYTES).max(r.start);
                from = match src[back..at].iter().rposition(|&b| b == b'<') {
                    Some(p) => back + p,
                    None => at,
                };
                from_col = c + long.columns(src, r, from);
                break;
            }
        }
    } else {
        out.push_str(&layout.indent(row));
    }
    let mut room = want.saturating_sub(from_col) + view_columns + 2 * MARGIN_COLUMNS;
    for (r, _) in &parts.parts[i..] {
        let start = from.max(r.start);
        let end = r.start + LineColumns::advance(&src[r.clone()], start - r.start, room);
        let piece = &src[start..end];
        out.push_str(&text::decode(piece));
        room = room.saturating_sub(long.columns(src, r, end) - long.columns(src, r, start));
        if room == 0 {
            break;
        }
    }
    (out.replace('\t', &" ".repeat(TAB_WIDTH)), from_col, from)
}

impl Parts {
    /// The display column of byte `at`: before the row, its first; past it, its end.
    fn column(&self, src: &[u8], long: &mut LongParts, at: usize) -> usize {
        for (r, c) in self.parts.iter().rev() {
            if at >= r.start {
                return c + long.columns(src, r, at.min(r.end));
            }
        }
        self.indent
    }

    /// The byte at display column `col`: in the indent, the row's first; past the end, its
    /// last. Past the middle of a tab counts as after it.
    fn byte_at(&self, src: &[u8], long: &mut LongParts, col: usize) -> usize {
        let Some((first, _)) = self.parts.first() else {
            return 0;
        };
        if col <= self.indent {
            return first.start;
        }
        for (r, c) in &self.parts {
            let w = long.columns(src, r, r.end);
            if col <= c + w {
                let (at, here) = long.at_column(src, r, col - c);
                // Inside a tab: its nearer side.
                if at < r.end && src[at] == b'\t' && col - c - here > TAB_WIDTH / 2 {
                    return at + 1;
                }
                return at;
            }
        }
        self.parts.last().map_or(0, |(r, _)| r.end)
    }

    /// The character boundary before `at` on the row, or `None` at its start.
    fn before(&self, src: &[u8], at: usize) -> Option<usize> {
        for (k, (r, _)) in self.parts.iter().enumerate().rev() {
            if at > r.start {
                return Some(text::prev_char(src, at.min(r.end)).max(r.start));
            }
            if at == r.start && k > 0 {
                // From the start of the tail, back over the gap to the end of the bytes.
                let prev = &self.parts[k - 1].0;
                return Some(text::prev_char(src, prev.end).max(prev.start));
            }
        }
        None
    }

    /// The character boundary after `at` on the row, or `None` at its end.
    fn after(&self, src: &[u8], at: usize) -> Option<usize> {
        for (r, _) in &self.parts {
            if at < r.start {
                return Some(r.start);
            }
            if at < r.end {
                return Some(text::next_char(src, at).min(r.end));
            }
        }
        None
    }
}

impl LongParts {
    /// Columns of `src[r.start..at]`: counted for a short stretch, kept for a long one.
    fn columns(&mut self, src: &[u8], r: &Range<usize>, at: usize) -> usize {
        if r.len() <= WHOLE_ROW_BYTES {
            return columns(&src[r.start..at]);
        }
        let cols = self.get(src, r);
        cols.column(&src[r.clone()], at - r.start)
    }

    /// The last character boundary in `r` at or before column `col` of it, and its column.
    fn at_column(&mut self, src: &[u8], r: &Range<usize>, col: usize) -> (usize, usize) {
        let line = &src[r.clone()];
        let (at, here) = if r.len() <= WHOLE_ROW_BYTES {
            let at = LineColumns::advance(line, 0, col);
            let here = columns(&line[..at]);
            // `advance` goes past a tab that `col` is inside of.
            if here > col {
                let back = text::prev_char(line, at);
                (back, columns(&line[..back]))
            } else {
                (at, here)
            }
        } else {
            self.get(src, r).at_column(line, col)
        };
        (r.start + at, here)
    }

    fn get(&mut self, src: &[u8], r: &Range<usize>) -> &LineColumns {
        let i = match self.parts.iter().position(|(k, _)| k == r) {
            Some(i) => i,
            None => {
                if self.parts.len() >= LONG_KEPT {
                    self.parts.clear();
                }
                self.parts
                    .push((r.clone(), LineColumns::new(&src[r.clone()])));
                self.parts.len() - 1
            }
        };
        &self.parts[i].1
    }
}

/// Display columns of `bytes`: a tab is [`TAB_WIDTH`], any other character one, and so is a
/// byte that is not UTF-8.
fn columns(bytes: &[u8]) -> usize {
    let tabs = bytes.iter().filter(|&&b| b == b'\t').count();
    let chars: usize = bytes
        .utf8_chunks()
        .map(|c| c.valid().chars().count() + c.invalid().len())
        .sum();
    chars + tabs * (TAB_WIDTH - 1)
}

/// The x offset of display column `col` in `galley`.
fn col_x(galley: &Galley, col: usize) -> f32 {
    galley.pos_from_cursor(CCursor::new(col)).left()
}

/// A wavy line under a problem.
fn squiggle(painter: &egui::Painter, x0: f32, x1: f32, y: f32, color: egui::Color32) {
    let mut points = Vec::new();
    let mut x = x0;
    let mut up = false;
    while x <= x1 {
        points.push(pos2(x, if up { y - 2.0 } else { y }));
        up = !up;
        x += 3.0;
    }
    painter.add(egui::Shape::line(points, Stroke::new(1.0, color)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Id, Modifiers, OutputCommand};

    /// Where `needle` first is in `hay`.
    fn find_in(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    /// A minified file: one line after the declaration, a byte order mark, CRLF, and
    /// non-ASCII names and text.
    fn minified() -> Open {
        let mut s = String::from("\u{feff}<?xml version=\"1.0\"?>\r\n<Bestellungen>");
        for i in 0..400 {
            s.push_str(&format!(
                "<Bestellung nr=\"{i}\"><Kunde>Söhne {i}</Kunde><数量>{i}</数量></Bestellung>"
            ));
        }
        s.push_str("</Bestellungen>\r\n");
        Open::new(
            Document::from_bytes(s.into_bytes()),
            Id::unique("formatted-test"),
        )
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// One frame of the views of `open`, with `events`; what it put on the clipboard.
    fn draw(ctx: &egui::Context, open: &mut Open, events: Vec<Event>) -> Vec<String> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 400.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let font = FontId::monospace(13.0);
            let _ = crate::split_view::show(
                ui,
                open,
                &FormatOptions::default(),
                true,
                &font,
                |_, _| None,
            );
        });
        out.textures_delta.clear();
        out.platform_output
            .commands
            .into_iter()
            .filter_map(|c| match c {
                OutputCommand::CopyText(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    /// The rows the view shows, and the first byte of the top one.
    fn top(open: &Open) -> usize {
        let rows = open
            .formatted_view
            .as_ref()
            .unwrap()
            .rows(&open.doc)
            .unwrap();
        rows.rows(&open.doc, open.text.scroll.top, 1)[0].start()
    }

    /// The element `<Bestellung nr="{n}">`.
    fn order(open: &Open, n: usize) -> xml_atlas_engine::xml::NodeId {
        let at = find_in(&open.doc.src, format!("nr=\"{n}\"").as_bytes()).unwrap();
        open.element_at(at as u64).unwrap()
    }

    #[test]
    fn it_shows_the_file_indented_and_goes_where_the_tree_points() {
        let ctx = egui::Context::default();
        let mut open = minified();
        let before = open.doc.src.clone();
        draw(&ctx, &mut open, vec![]);
        assert!(open.show_formatted(FormatOptions::default()));
        draw(&ctx, &mut open, vec![]);
        let rows = open
            .formatted_view
            .as_ref()
            .unwrap()
            .rows(&open.doc)
            .unwrap()
            .clone();
        // The declaration, the root, four rows for each order, the root's end tag.
        assert_eq!(rows.len(), 1 + 1 + 400 * 4 + 1);
        let id = order(&open, 300);
        open.select(id);
        draw(&ctx, &mut open, vec![]);
        let row = rows.row_of(&open.doc, open.doc.index.node(id).start as usize);
        assert!(
            open.text.rows.contains(&row),
            "{row} in {:?}",
            open.text.rows
        );
        // Off and on again: the same row at the top, and nothing changed.
        let at = top(&open);
        open.show_file_text();
        draw(&ctx, &mut open, vec![]);
        open.show_formatted(FormatOptions::default());
        draw(&ctx, &mut open, vec![]);
        assert_eq!(top(&open), at);
        assert_eq!(open.doc.src, before);
        assert!(!open.doc.is_modified());
    }

    #[test]
    fn typing_changes_nothing_and_says_so() {
        let ctx = egui::Context::default();
        let mut open = minified();
        let before = open.doc.src.clone();
        open.show_formatted(FormatOptions::default());
        open.text.sel = Some(Selection::cursor(60));
        open.text.focus = true;
        draw(&ctx, &mut open, vec![]);
        assert!(!open.formatted_view.as_ref().unwrap().refused);
        draw(
            &ctx,
            &mut open,
            vec![
                Event::Text("x".into()),
                key(Key::Backspace, Modifiers::NONE),
                key(Key::Enter, Modifiers::NONE),
                Event::Paste("y".into()),
                Event::Cut,
            ],
        );
        assert_eq!(open.doc.src, before);
        assert!(!open.doc.is_modified());
        assert!(open.formatted_view.as_ref().unwrap().refused);
    }

    #[test]
    fn copy_gives_the_rows_as_shown() {
        let ctx = egui::Context::default();
        let mut open = minified();
        open.show_formatted(FormatOptions::default());
        let id = order(&open, 7);
        let n = open.doc.index.node(id);
        open.text.sel = Some(Selection {
            anchor: n.start as usize,
            head: n.end as usize,
        });
        open.text.focus = true;
        draw(&ctx, &mut open, vec![]);
        let copied = draw(&ctx, &mut open, vec![Event::Copy]);
        assert_eq!(
            copied,
            [
                "    <Bestellung nr=\"7\">\r\n        <Kunde>Söhne 7</Kunde>\r\n        <数量>7</数量>\r\n    </Bestellung>"
            ]
        );
    }

    #[test]
    fn arrows_go_over_the_rows() {
        let ctx = egui::Context::default();
        let mut open = minified();
        open.show_formatted(FormatOptions::default());
        let id = order(&open, 0);
        let start = open.doc.index.node(id).start as usize;
        let src = open.doc.src.clone();
        let find = |s: &str| find_in(&src, s.as_bytes()).unwrap();
        open.text.sel = Some(Selection::cursor(start));
        open.text.focus = true;
        draw(&ctx, &mut open, vec![]);
        // Left from a row's start: into the row above, `<Bestellungen>`, which ends at the
        // same byte: before its `>`.
        draw(&ctx, &mut open, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
        assert_eq!(open.text.sel.unwrap().head, start - 1);
        open.text.sel = Some(Selection::cursor(find("<Kunde>") + 3));
        draw(&ctx, &mut open, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        // From column 11 of `        <Kunde>`, to column 11 of `        <数量>`: after `<数量`.
        assert_eq!(open.text.sel.unwrap().head, find("<数量>") + "<数量".len());
        draw(&ctx, &mut open, vec![key(Key::Home, Modifiers::NONE)]);
        assert_eq!(open.text.sel.unwrap().head, find("<数量>"));
        draw(&ctx, &mut open, vec![key(Key::ArrowLeft, Modifiers::NONE)]);
        assert_eq!(
            open.text.sel.unwrap().head,
            find("</Kunde>") + "</Kunde".len()
        );
        draw(&ctx, &mut open, vec![key(Key::ArrowRight, Modifiers::NONE)]);
        assert_eq!(open.text.sel.unwrap().head, find("<数量>"));
        draw(&ctx, &mut open, vec![key(Key::ArrowRight, Modifiers::NONE)]);
        assert_eq!(open.text.sel.unwrap().head, find("<数量>") + 1);
        draw(&ctx, &mut open, vec![key(Key::Home, Modifiers::NONE)]);
        let shift = Modifiers::SHIFT;
        draw(&ctx, &mut open, vec![key(Key::End, shift)]);
        let sel = open.text.sel.unwrap();
        assert_eq!(&src[sel.range()], "<数量>0</数量>".as_bytes());
    }

    #[test]
    fn not_well_formed_has_none_and_a_break_goes_back_to_the_text() {
        let ctx = egui::Context::default();
        let mut open = Open::new(
            Document::from_bytes(b"<r><a></r>".to_vec()),
            Id::unique("formatted-broken"),
        );
        assert!(!open.show_formatted(FormatOptions::default()));
        assert_eq!(open.why_no_formatted(), Some(true));
        let mut open = minified();
        assert!(open.show_formatted(FormatOptions::default()));
        draw(&ctx, &mut open, vec![]);
        // An edit that breaks it, as an undo or an agent may.
        let at = find_in(&open.doc.src, b"</Kunde>").unwrap();
        let edit = xml_atlas_engine::Edit::new(xml_atlas_engine::StepName::Replace)
            .replace(at..at + 2, b"x".to_vec());
        open.doc.apply(edit).unwrap();
        draw(&ctx, &mut open, vec![]);
        assert!(open.formatted_view.is_none());
        assert!(open.note.as_ref().is_some_and(|n| n.refused));
    }

    #[test]
    fn an_edit_keeps_the_text_at_the_top() {
        let ctx = egui::Context::default();
        let mut open = minified();
        open.show_formatted(FormatOptions::default());
        open.text.scroll.top = 800;
        draw(&ctx, &mut open, vec![]);
        let at = top(&open);
        // Three bytes added to a text before the top: the same text is at the top.
        let text = find_in(&open.doc.src, "Söhne 0".as_bytes()).unwrap();
        assert!(text < at);
        let edit = xml_atlas_engine::Edit::new(xml_atlas_engine::StepName::Replace)
            .replace(text..text, b"abc".to_vec());
        open.doc.apply(edit).unwrap();
        draw(&ctx, &mut open, vec![]);
        assert!(open.formatted_view.is_some());
        assert_eq!(top(&open), at + 3);
    }

    #[test]
    fn split_views_each_keep_their_row() {
        let ctx = egui::Context::default();
        let mut open = minified();
        open.show_formatted(FormatOptions::default());
        open.text.scroll.top = 500;
        draw(&ctx, &mut open, vec![]);
        open.split_text(crate::split_view::Side::Down);
        open.text.scroll.top = 20;
        for _ in 0..3 {
            draw(&ctx, &mut open, vec![]);
        }
        assert_eq!(open.text.scroll.top, 20);
        open.close_text_view();
        draw(&ctx, &mut open, vec![]);
        assert_eq!(open.text.scroll.top, 500, "the other view, where it was");
    }

    /// TEXT-44: the frame on the 100 MiB fixture and on a compacted copy of it, the file's
    /// text against the formatted view, scrolling a row a frame (1280 × 820).
    /// `cargo test --release -p xml-atlas formatted_frame_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "measures; needs fixtures/orders.xml"]
    #[allow(clippy::print_stdout)]
    fn formatted_frame_cost() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/orders.xml");
        let formatted = Document::from_bytes(std::fs::read(path).expect("fixtures/orders.xml"));
        let compact = formatted.compact(&FormatOptions::default()).unwrap();
        let docs = [
            ("fixture", formatted),
            ("compacted", Document::from_bytes(compact)),
        ];
        let ctx = egui::Context::default();
        for (name, doc) in docs {
            let mut open = Open::new(doc, Id::unique(name));
            for on in [false, true] {
                let t = std::time::Instant::now();
                if on {
                    assert!(open.show_formatted(FormatOptions::default()));
                }
                let switched = t.elapsed();
                open.text.scroll.top = 1_000_000;
                let wrap = open.wraps(false);
                let frame = |open: &mut Open| {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 820.0))),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(input, |ui| {
                        let font = FontId::monospace(13.0);
                        let _ = crate::split_view::show(
                            ui,
                            open,
                            &FormatOptions::default(),
                            wrap,
                            &font,
                            |_, _| None,
                        );
                    });
                    out.textures_delta.clear();
                };
                for _ in 0..5 {
                    frame(&mut open);
                }
                let mut times: Vec<_> = (0..100)
                    .map(|_| {
                        if on || !wrap {
                            open.text.scroll.top += 1;
                        } else {
                            open.text.scroll.px += 17.0;
                        }
                        let t = std::time::Instant::now();
                        frame(&mut open);
                        t.elapsed()
                    })
                    .collect();
                times.sort();
                println!(
                    "{name}, {}: turned on in {switched:?}; frame median {:?}, max {:?}",
                    if on {
                        "formatted view"
                    } else if wrap {
                        "text, wrapped"
                    } else {
                        "text"
                    },
                    times[50],
                    times[99]
                );
            }
        }
    }
}
