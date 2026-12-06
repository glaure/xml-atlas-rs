//! Split view (`docs/spec/text.md`, TEXT-28 to TEXT-36; `docs/decisions.md`, D44): up to
//! four text views of one document, in rows and columns inside each other.
//!
//! The active view's state is [`Open::text`], where every command that acts on the text
//! finds it (TEXT-30); the others wait in [`Views`] and are swapped in only while they are
//! drawn. A waiting view remembers its top line by the byte it starts with and follows the
//! edits made meanwhile, so that it keeps showing the same text (TEXT-31). With one view
//! nothing is swapped and the text view draws as it always has (TEXT-36).

use std::ops::Range;

use egui::{CursorIcon, FontId, Id, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use xml_atlas_engine::formatted::Formatted;
use xml_atlas_engine::text::{self, Selection};
use xml_atlas_engine::{Document, FormatOptions, edit::Splice};

use crate::app::Open;
use crate::scroll::{BAR, RowScroll};

/// A tab shows its text in at most this many views (TEXT-28).
pub const MAX_VIEWS: usize = 4;

/// A view keeps at least this many rows and columns of text while a border is dragged.
const MIN_ROWS: f32 = 3.0;
const MIN_COLUMNS: f32 = 20.0;

/// The border between two views, which can be dragged.
const BORDER: f32 = 5.0;

/// The line across the top of the active view's header (TEXT-30).
const ACTIVE_LINE: f32 = 2.0;

/// Room around the name in a view's header, above and below.
const HEADER_PAD: f32 = 3.0;

/// The side a split puts the new view on (TEXT-28).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Up,
    Down,
    Left,
    Right,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Up, Side::Down, Side::Left, Side::Right];
}

/// What the text's right-click menu asked for (TEXT-33).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Cut, Copy, Paste (the command egui is asked for) or Select All (`None`).
    Clipboard(Option<egui::ViewportCommand>),
    Split(Side),
    Close,
}

/// One text view's own state (TEXT-29).
#[derive(Clone, Debug)]
pub struct TextPane {
    /// What the view's widgets are keyed by: the tab's id for the first view, so that a tab
    /// that never splits keeps the ids it always had.
    pub id: Id,
    /// Names the view in the layout.
    key: u32,
    /// The text cursor and selection (TEXT-16); `None` until the text is clicked.
    pub sel: Option<Selection>,
    /// The display column Up and Down keep, from where they started.
    pub goal: Option<usize>,
    /// Scroll the cursor into view on the next frame.
    pub reveal: bool,
    /// Give the view the keyboard on the next frame: an Edit menu command acts there.
    pub focus: bool,
    /// Text an input method is composing at the cursor; shown, not yet in the document
    /// (TEXT-19).
    pub preedit: Option<crate::text_view::Preedit>,
    /// Where the view jumps on the next frame: a byte of the source. Its line, or with word
    /// wrap its row, goes near the top, and a long line scrolls sideways to it.
    pub scroll_to: Option<u64>,
    /// Lines the view showed last frame; rows with word wrap, for Page Up and Down.
    pub rows: Range<usize>,
    /// How far the view is scrolled down, by whole lines (D16, TEXT-8).
    pub scroll: RowScroll,
    /// How far the view is scrolled sideways, in pixels; `f64`, as a line of 100 MiB is about
    /// 800 million pixels wide (TEXT-5).
    pub left: f64,
    /// The widest line the view drew last frame, gutter included.
    pub width: f64,
    /// Where the lines break into rows with word wrap (TEXT-13), at this view's width.
    pub wrap: xml_atlas_engine::wrap::Wrap,
    /// Whether the view wrapped lines last frame.
    pub wrapped: bool,
    /// While the view waits: the first byte of its top line, and the document revision that
    /// byte and the cursor are for. While it is drawn, the first byte on its top row.
    pub(crate) top_byte: usize,
    pub(crate) revision: u64,
    /// The height of its rows when it was last drawn.
    pub(crate) row_h: f32,
}

/// The text views of a tab other than the active one, and how all of them are laid out.
#[derive(Debug, Default)]
pub struct Views {
    layout: Node,
    waiting: Vec<TextPane>,
    last_key: u32,
}

/// Where the views are: one view, or a space split in two.
#[derive(Clone, Debug, PartialEq)]
enum Node {
    View(u32),
    Split {
        /// The two halves side by side, else one above the other.
        across: bool,
        /// The left or upper half, and the right or lower one.
        first: Box<Node>,
        second: Box<Node>,
        /// The first half's share of the space.
        share: f32,
    },
}

impl Default for Node {
    fn default() -> Self {
        Node::View(0)
    }
}

impl TextPane {
    /// The first view of the tab with id `id`, nothing scrolled or selected.
    pub fn new(id: Id) -> Self {
        Self {
            id,
            key: 0,
            sel: None,
            goal: None,
            reveal: false,
            focus: false,
            preedit: None,
            scroll_to: None,
            rows: 0..0,
            scroll: RowScroll::default(),
            left: 0.0,
            width: 0.0,
            wrap: Default::default(),
            wrapped: false,
            top_byte: 0,
            revision: 0,
            row_h: 0.0,
        }
    }

    /// Puts the view aside: notes the byte its top line starts with, or in the formatted
    /// view (TEXT-24) its top row.
    fn wait(&mut self, doc: &Document, shown: Option<&Formatted>) {
        self.top_byte = match shown {
            Some(rows) => rows
                .rows(doc, self.scroll.top, 1)
                .first()
                .map_or(0, |r| r.start()),
            None => {
                let line = self.scroll.top.min(doc.line_count().saturating_sub(1));
                doc.line_starts.get(line).map_or(0, |&s| s as usize)
            }
        };
        self.revision = doc.revision();
    }

    /// Takes the view up again: its top line, or row in the formatted view, is the one that
    /// starts with the byte noted, after the edits made meanwhile.
    fn resume(&mut self, doc: &Document, shown: Option<&Formatted>) {
        self.follow(doc);
        self.scroll.top = match shown {
            Some(rows) => rows.row_of(doc, self.top_byte),
            None => doc.line_of(self.top_byte as u64),
        };
    }

    /// The byte noted at the top of the view, after the document's last change.
    pub(crate) fn followed_top(&self, doc: &Document) -> usize {
        let mut at = self.top_byte;
        if self.revision + 1 == doc.revision()
            && let Some(c) = doc.last_change()
        {
            at = moved(at, c);
        }
        text::snap(&doc.src, at.min(doc.src.len()))
    }

    /// Moves what the view keeps in bytes over the document's last change; after more than
    /// one change, which a waiting view should not miss, only keeps them inside the text.
    fn follow(&mut self, doc: &Document) {
        if self.revision == doc.revision() {
            return;
        }
        let change = doc
            .last_change()
            .filter(|_| self.revision + 1 == doc.revision());
        let map = |at: usize| {
            let at = match change {
                Some(c) => moved(at, c),
                None => at,
            };
            text::snap(&doc.src, at)
        };
        self.top_byte = map(self.top_byte);
        if let Some(s) = &mut self.sel {
            s.anchor = map(s.anchor);
            s.head = map(s.head);
        }
        self.scroll_to = self.scroll_to.map(|at| map(at as usize) as u64);
        self.goal = None;
        self.revision = doc.revision();
    }
}

impl Views {
    /// How many views the tab has.
    pub fn count(&self) -> usize {
        1 + self.waiting.len()
    }

    /// Splits the view `active` and makes the new view on `side` active (TEXT-28): it starts
    /// where `active` is (TEXT-29). Nothing happens with [`MAX_VIEWS`] already.
    pub fn split(
        &mut self,
        active: &mut TextPane,
        side: Side,
        tab: Id,
        doc: &Document,
        shown: Option<&Formatted>,
    ) {
        if self.count() >= MAX_VIEWS {
            return;
        }
        self.last_key += 1;
        let key = self.last_key;
        let mut new = active.clone();
        new.key = key;
        new.id = tab.with(("text-view", key));
        new.preedit = None;
        new.scroll_to = None;
        new.focus = true;
        let (across, new_first) = match side {
            Side::Up => (false, true),
            Side::Down => (false, false),
            Side::Left => (true, true),
            Side::Right => (true, false),
        };
        let (old, added) = (Node::View(active.key), Node::View(key));
        let (first, second) = if new_first {
            (added, old)
        } else {
            (old, added)
        };
        if let Some(node) = self.layout.find(active.key) {
            *node = Node::Split {
                across,
                first: Box::new(first),
                second: Box::new(second),
                share: 0.5,
            };
        }
        let mut old = std::mem::replace(active, new);
        old.focus = false;
        old.wait(doc, shown);
        self.waiting.push(old);
    }

    /// Closes view `key` (TEXT-32); its room goes to the other half of the split that made it.
    /// When it was `active`, a view in that half becomes active and gets the keyboard. The
    /// last view stays.
    pub fn close(
        &mut self,
        active: &mut TextPane,
        key: u32,
        doc: &Document,
        shown: Option<&Formatted>,
    ) {
        if self.count() == 1 {
            return;
        }
        let Some(heir) = self.layout.remove(key) else {
            return;
        };
        if key == active.key {
            if let Some(i) = self.waiting.iter().position(|p| p.key == heir) {
                let mut next = self.waiting.swap_remove(i);
                next.resume(doc, shown);
                next.focus = true;
                *active = next;
            }
        } else {
            self.waiting.retain(|p| p.key != key);
        }
    }

    /// Makes view `key` the active one (TEXT-30).
    fn activate(
        &mut self,
        active: &mut TextPane,
        key: u32,
        doc: &Document,
        shown: Option<&Formatted>,
    ) {
        if let Some(i) = self.waiting.iter().position(|p| p.key == key) {
            active.wait(doc, shown);
            std::mem::swap(active, &mut self.waiting[i]);
            active.resume(doc, shown);
        }
    }

    /// The waiting views follow a change to the document (TEXT-31); call after each.
    pub fn follow(&mut self, doc: &Document) {
        for pane in &mut self.waiting {
            pane.follow(doc);
        }
    }
}

/// The text views of `open` (TEXT-28): each in its part of the space, the borders between
/// them, the active one marked, and a ✕ on each while there are several. `menu` fills the
/// text's right-click menu; what it or a ✕ asked for is done here, except Cut, Copy, Paste
/// (the command) and Select All (`None`), which are handed back.
pub fn show(
    ui: &mut Ui,
    open: &mut Open,
    format: &FormatOptions,
    wrap: bool,
    font: &FontId,
    mut menu: impl FnMut(&mut Ui, &Open) -> Option<Action>,
) -> Option<Option<egui::ViewportCommand>> {
    let mut action = None;
    let row_h = ui.fonts_mut(|f| f.row_height(font)).ceil() + 1.0;
    // The formatted view's rows follow the document before any view uses them (TEXT-24).
    open.follow_formatted(format);
    if open.views.count() == 1 {
        let resp = crate::text_view::show(ui, open, format, wrap, font);
        resp.context_menu(|ui| action = menu(ui, open));
        // The split button in the text's top right corner, beside the scroll bar.
        let button = Rect::from_min_size(
            pos2(resp.rect.right() - row_h - 2.0, resp.rect.top() + 2.0),
            vec2(row_h, row_h),
        );
        if let Some(side) = split_button(ui, button, open.id, open.lang) {
            action = Some(Action::Split(side));
        }
        // The text's own ✕, left of it (WIN-19): the last view closes the whole text.
        let x = button.translate(vec2(-row_h - 2.0, 0.0));
        let lang = open.lang;
        let refused = (!open.text_closable).then(|| lang.why_last_view());
        if crate::close_button::corner(ui, x, lang, lang.view_name_text(), refused) {
            open.close_text_asked = true;
        }
        return act(open, action);
    }
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let char_w = ui.fonts_mut(|f| f.glyph_width(font, '0'));
    let digits = open.doc.line_count().to_string().len() as f32;
    let header_h = row_h + 2.0 * HEADER_PAD;
    let min = vec2(
        (digits + MIN_COLUMNS) * char_w + 16.0 + BAR,
        header_h + MIN_ROWS * row_h + BAR,
    );
    let mut leaves = Vec::new();
    let mut layout = std::mem::take(&mut open.views.layout);
    place(ui, &mut layout, area, min, open.id, &mut leaves);
    open.views.layout = layout;

    // A press in a view makes it active before it is drawn, so that what the press does
    // (a cursor, a right-click menu) is the active view's. Not through a menu over it.
    let pressed = ui.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.press_origin())
            .flatten()
    });
    if let Some(at) = pressed.filter(|&p| ui.ctx().layer_id_at(p) == Some(ui.layer_id()))
        && let Some(&(key, _)) = leaves.iter().find(|(_, r)| r.contains(at))
    {
        let shown = open.formatted_view.as_ref().and_then(|v| v.rows(&open.doc));
        open.views.activate(&mut open.text, key, &open.doc, shown);
    }

    let theme = crate::theme::current(ui);
    let mut close = None;
    let active_key = open.text.key;
    let mut name =
        crate::app::tab_name(open, open.lang).unwrap_or_else(|| open.lang.tabs_untitled().into());
    if open.doc.is_modified() {
        name.push_str(" *");
    }
    for &(key, rect) in &leaves {
        let active = key == active_key;
        let (head, body) = rect.split_top_bottom_at_y(rect.top() + header_h);
        if !active {
            // Another view is drawn in the active one's place, and then put back.
            let shown = open.formatted_view.as_ref().and_then(|v| v.rows(&open.doc));
            open.views.activate(&mut open.text, key, &open.doc, shown);
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt(("text-view", key)));
        let resp = crate::text_view::show(&mut child, open, format, wrap, font);
        resp.context_menu(|ui| {
            if let Some(a) = menu(ui, open) {
                action = Some(a);
            }
        });
        if !active {
            open.views.activate(
                &mut open.text,
                active_key,
                &open.doc,
                open.formatted_view.as_ref().and_then(|v| v.rows(&open.doc)),
            );
        }
        // The header (TEXT-30, TEXT-32): the name, its ✕, the split button; the active
        // view's on the text's ground with a line along its top, the others on the window's.
        let visuals = ui.visuals();
        let (fill, color) = if active {
            (theme.view_background, visuals.strong_text_color())
        } else {
            (visuals.panel_fill, visuals.weak_text_color())
        };
        let painter = ui.painter_at(head);
        painter.rect_filled(head, 0.0, fill);
        if active {
            let line = Rect::from_min_size(head.min, vec2(head.width(), ACTIVE_LINE));
            painter.rect_filled(line, 0.0, theme.active_view);
        }
        let text_font = egui::TextStyle::Body.resolve(ui.style());
        let shown = painter.text(
            pos2(head.left() + 8.0, head.center().y),
            egui::Align2::LEFT_CENTER,
            &name,
            text_font,
            color,
        );
        let x_rect = Rect::from_center_size(
            pos2(shown.right() + 6.0 + row_h / 2.0, head.center().y),
            vec2(row_h, row_h),
        );
        let x = ui.put(x_rect, egui::Button::new("✕").small().frame(false));
        if x.on_hover_text(open.lang.menu_close_view()).clicked() {
            close = Some(key);
        }
        let button = Rect::from_center_size(
            pos2(head.right() - BAR - row_h / 2.0, head.center().y),
            vec2(row_h, row_h),
        );
        if let Some(side) = split_button(ui, button, open.id.with(("split", key)), open.lang) {
            action = Some(Action::Split(side));
        }
    }
    if let Some(key) = close {
        let shown = open.formatted_view.as_ref().and_then(|v| v.rows(&open.doc));
        open.views.close(&mut open.text, key, &open.doc, shown);
    }
    act(open, action)
}

/// The split button (TEXT-28), as in other editors: a frame halved, from left to right, or
/// from top to bottom while Alt is held. A click splits right, Alt+click down.
fn split_button(ui: &Ui, rect: Rect, id: Id, lang: crate::lang::Lang) -> Option<Side> {
    let resp = ui.interact(rect, id.with("split-button"), Sense::click());
    let down = ui.input(|i| i.modifiers.alt);
    let visuals = ui.visuals();
    let color = if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 2.0, visuals.widgets.hovered.weak_bg_fill);
        visuals.strong_text_color()
    } else {
        visuals.weak_text_color()
    };
    let stroke = egui::Stroke::new(1.0, color);
    let frame = rect.shrink(rect.width() * 0.22);
    let painter = ui.painter();
    painter.rect_stroke(frame, 1.0, stroke, egui::StrokeKind::Inside);
    let c = frame.center();
    let half = if down {
        [pos2(frame.left(), c.y), pos2(frame.right(), c.y)]
    } else {
        [pos2(c.x, frame.top()), pos2(c.x, frame.bottom())]
    };
    painter.line_segment(half, stroke);
    let alt = crate::keys::alt_name(ui.ctx(), lang);
    let resp = resp.on_hover_text(lang.split_button_tip(alt));
    resp.clicked()
        .then_some(if down { Side::Down } else { Side::Right })
}

/// Does what the right-click menu asked for in the active view; Cut, Copy, Paste and Select
/// All go back to the caller.
fn act(open: &mut Open, action: Option<Action>) -> Option<Option<egui::ViewportCommand>> {
    match action? {
        Action::Clipboard(command) => return Some(command),
        Action::Split(side) => open.split_text(side),
        Action::Close => open.close_text_view(),
    }
    None
}

impl Open {
    /// Splits the active text view (TEXT-28).
    pub fn split_text(&mut self, side: Side) {
        let tab = self.id;
        let shown = self.formatted_view.as_ref().and_then(|v| v.rows(&self.doc));
        self.views
            .split(&mut self.text, side, tab, &self.doc, shown);
    }

    /// Closes the active text view (TEXT-32).
    pub fn close_text_view(&mut self) {
        let key = self.text.key;
        let shown = self.formatted_view.as_ref().and_then(|v| v.rows(&self.doc));
        self.views.close(&mut self.text, key, &self.doc, shown);
    }
}

/// Lays out `node` in `rect`, each view at least `min`: lets the borders between halves be
/// dragged and lists where each view goes.
fn place(ui: &Ui, node: &mut Node, rect: Rect, min: Vec2, tab: Id, out: &mut Vec<(u32, Rect)>) {
    let Node::Split {
        across,
        first,
        second,
        share,
    } = node
    else {
        if let Node::View(key) = node {
            out.push((*key, rect));
        }
        return;
    };
    let across = *across;
    let (start, len) = if across {
        (rect.left(), rect.width())
    } else {
        (rect.top(), rect.height())
    };
    let room = (len - BORDER).max(0.0);
    let low = first.min_len(across, min);
    let high = room - second.min_len(across, min);
    let keep = |at: f32| {
        if low <= high {
            at.clamp(low, high)
        } else {
            room / 2.0
        }
    };
    let mut at = keep(*share * room);
    let span = |from: f32, to: f32| {
        if across {
            Rect::from_x_y_ranges(from..=to, rect.y_range())
        } else {
            Rect::from_x_y_ranges(rect.x_range(), from..=to)
        }
    };
    let id = tab.with(("split-border", first.first_view(), second.first_view()));
    let border = ui.interact(span(start + at, start + at + BORDER), id, Sense::drag());
    if border.hovered() || border.dragged() {
        ui.ctx().set_cursor_icon(if across {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::ResizeVertical
        });
    }
    if border.dragged() {
        let d = border.drag_delta();
        at = keep(at + if across { d.x } else { d.y });
        if room > 0.0 {
            *share = at / room;
        }
    }
    let middle = span(start + at, start + at + BORDER).center();
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    let line = if across {
        [pos2(middle.x, rect.top()), pos2(middle.x, rect.bottom())]
    } else {
        [pos2(rect.left(), middle.y), pos2(rect.right(), middle.y)]
    };
    ui.painter().line_segment(line, stroke);
    place(ui, first, span(start, start + at), min, tab, out);
    place(
        ui,
        second,
        span(start + at + BORDER, start + len),
        min,
        tab,
        out,
    );
}

/// Where byte `at` is after `c`: before the change it stays; after it, also where text came
/// in, it moves with the text that follows; inside what was replaced it goes to the end of
/// what came in.
fn moved(at: usize, c: Splice) -> usize {
    if at < c.at {
        at
    } else if at >= c.at + c.removed {
        at - c.removed + c.inserted
    } else {
        c.at + c.inserted
    }
}

impl Node {
    /// The view `key`, to put a split in its place.
    fn find(&mut self, key: u32) -> Option<&mut Node> {
        match self {
            Node::View(k) => (*k == key).then_some(self),
            Node::Split { first, second, .. } => match first.find(key) {
                Some(n) => Some(n),
                None => second.find(key),
            },
        }
    }

    /// Takes view `key` out: the split it is half of becomes its other half. Gives the first
    /// view of that half, which takes the room.
    fn remove(&mut self, key: u32) -> Option<u32> {
        let Node::Split { first, second, .. } = self else {
            return None;
        };
        let keep = if **first == Node::View(key) {
            Some(std::mem::take(&mut **second))
        } else if **second == Node::View(key) {
            Some(std::mem::take(&mut **first))
        } else {
            None
        };
        match keep {
            Some(keep) => {
                let heir = keep.first_view();
                *self = keep;
                Some(heir)
            }
            None => first.remove(key).or_else(|| second.remove(key)),
        }
    }

    /// The first view in it, from the left and top.
    fn first_view(&self) -> u32 {
        match self {
            Node::View(k) => *k,
            Node::Split { first, .. } => first.first_view(),
        }
    }

    /// How long it must be at least along the width (`across`) or the height, with each view
    /// at least `min`.
    fn min_len(&self, across: bool, min: Vec2) -> f32 {
        match self {
            Node::View(_) if across => min.x,
            Node::View(_) => min.y,
            Node::Split {
                across: a,
                first,
                second,
                ..
            } => {
                let (f, s) = (first.min_len(across, min), second.min_len(across, min));
                if *a == across {
                    f + BORDER + s
                } else {
                    f.max(s)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2};

    /// A document of `n` `a` elements, one per line, after a byte order mark, with CRLF.
    fn lines(n: usize) -> Open {
        let body = "  <a>Grüße</a>\r\n".repeat(n);
        let src = format!("\u{feff}<r>\r\n{body}</r>\r\n");
        Open::new(
            Document::from_bytes(src.into_bytes()),
            Id::unique("split-test"),
        )
    }

    fn typed(open: &mut Open, edit: Option<text::TextEdit>) {
        let edit = edit.expect("an edit");
        open.type_edit(edit.edit).expect("typed");
        open.text.sel = Some(edit.selection);
    }

    /// Draws the views of `open` in a window of `screen`, with `events` and `modifiers`
    /// held; gives where each ✕ is.
    fn draw_with(
        ctx: &egui::Context,
        screen: Rect,
        open: &mut Open,
        events: Vec<Event>,
        modifiers: Modifiers,
    ) -> Vec<Rect> {
        let mut events = events;
        events.insert(0, Event::ModifiersChanged(modifiers));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let font = FontId::monospace(13.0);
            let _ = show(ui, open, &FormatOptions::default(), false, &font, |_, _| {
                None
            });
        });
        // No renderer here takes the font atlas.
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|c| match c.shape {
                egui::Shape::Text(t) if t.galley.text() == "✕" => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .collect()
    }

    fn draw(ctx: &egui::Context, screen: Rect, open: &mut Open, events: Vec<Event>) -> Vec<Rect> {
        draw_with(ctx, screen, open, events, Modifiers::NONE)
    }

    /// Clicks at `at` with `modifiers` held, over three frames.
    fn click_at(
        ctx: &egui::Context,
        screen: Rect,
        open: &mut Open,
        at: Pos2,
        modifiers: Modifiers,
    ) {
        let click = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        };
        draw_with(ctx, screen, open, vec![Event::PointerMoved(at)], modifiers);
        draw_with(ctx, screen, open, vec![click(true)], modifiers);
        draw_with(ctx, screen, open, vec![click(false)], modifiers);
    }

    fn press(at: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn up_to_four_views_and_back_to_one() {
        let mut open = lines(10);
        assert_eq!(open.views.count(), 1);
        for side in [Side::Down, Side::Right, Side::Up] {
            open.split_text(side);
        }
        assert_eq!(open.views.count(), 4);
        open.split_text(Side::Left);
        assert_eq!(open.views.count(), 4, "a fifth view is refused");
        for _ in 0..5 {
            open.close_text_view();
        }
        assert_eq!(open.views.count(), 1, "the last view stays");
        assert_eq!(open.views.layout, Node::View(open.text.key));
    }

    #[test]
    fn the_side_is_where_the_new_view_goes() {
        for (side, across, new_first) in [
            (Side::Up, false, true),
            (Side::Down, false, false),
            (Side::Left, true, true),
            (Side::Right, true, false),
        ] {
            let mut open = lines(3);
            open.split_text(side);
            let new = open.text.key;
            let Node::Split {
                across: a, first, ..
            } = &open.views.layout
            else {
                panic!("split");
            };
            assert_eq!(*a, across, "{side:?}");
            assert_eq!(**first == Node::View(new), new_first, "{side:?}");
        }
    }

    #[test]
    fn a_new_view_starts_where_the_split_one_is() {
        let mut open = lines(200);
        open.text.scroll.top = 50;
        open.text.sel = Some(Selection::cursor(open.doc.line_starts[60] as usize));
        open.split_text(Side::Down);
        assert_ne!(open.text.key, 0, "the new view is active");
        assert_eq!(open.text.scroll.top, 50);
        assert_eq!(
            open.text.sel,
            Some(Selection::cursor(open.doc.line_starts[60] as usize))
        );
        assert!(open.text.focus, "it gets the keyboard");
        assert_ne!(open.text.id, open.id);
        assert_eq!(
            open.views.waiting[0].id, open.id,
            "the first view keeps its ids"
        );
    }

    #[test]
    fn a_waiting_view_keeps_its_text_when_lines_are_added_above() {
        let mut open = lines(200);
        open.text.scroll.top = 100;
        let cursor = open.doc.line_starts[120] as usize + 4;
        open.text.sel = Some(Selection::cursor(cursor));
        open.split_text(Side::Down);
        open.text.scroll.top = 0;
        // A new line typed at line 10 of the other view.
        let at = open.doc.line_starts[10] as usize;
        let newline = text::insert(&open.doc, Selection::cursor(at), "\n");
        typed(&mut open, newline);
        let new = open.text.key;
        open.views.activate(
            &mut open.text,
            0,
            &open.doc,
            open.formatted_view.as_ref().and_then(|v| v.rows(&open.doc)),
        );
        assert_eq!(open.text.scroll.top, 101, "the same text at the top");
        assert_eq!(
            open.text.sel,
            Some(Selection::cursor(cursor + 2)),
            "the cursor on the same text, past the CRLF"
        );
        // And back: the view typed in is where it was.
        open.views.activate(
            &mut open.text,
            new,
            &open.doc,
            open.formatted_view.as_ref().and_then(|v| v.rows(&open.doc)),
        );
        assert_eq!(open.text.scroll.top, 0);
    }

    #[test]
    fn a_cut_shows_in_both_views_and_undo_brings_it_back() {
        let mut open = lines(5);
        let before = open.doc.src.to_vec();
        let start = open.doc.line_starts[2] as usize + "  <a>".len();
        let end = start + "Grüße".len();
        // The first view's cursor after the word, the second view cuts it.
        open.text.sel = Some(Selection::cursor(end));
        open.split_text(Side::Right);
        let sel = Selection {
            anchor: start,
            head: end,
        };
        let (_, cut) = text::cut(&open.doc, sel).expect("a cut");
        typed(&mut open, Some(cut));
        assert_eq!(open.views.waiting[0].sel, Some(Selection::cursor(start)));
        let undone = open.edit(|doc| Ok(doc.undo().is_some()));
        assert_eq!(undone, Ok(true));
        assert_eq!(*open.doc.src, before[..], "byte for byte as before");
        assert_eq!(open.views.waiting[0].sel, Some(Selection::cursor(end)));
    }

    #[test]
    fn closing_the_active_view_gives_the_room_and_the_keys_to_its_other_half() {
        let mut open = lines(5);
        open.split_text(Side::Right);
        let right = open.text.key;
        open.split_text(Side::Down);
        let lower_right = open.text.key;
        open.text.focus = false;
        // The upper right view is active; closing it leaves the lower right one.
        open.views.activate(
            &mut open.text,
            right,
            &open.doc,
            open.formatted_view.as_ref().and_then(|v| v.rows(&open.doc)),
        );
        open.close_text_view();
        assert_eq!(open.text.key, lower_right);
        assert!(open.text.focus);
        assert_eq!(open.views.count(), 2);
        let Node::Split { second, .. } = &open.views.layout else {
            panic!("split");
        };
        assert_eq!(**second, Node::View(lower_right));
    }

    #[test]
    fn a_click_makes_a_view_active() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        let mut open = lines(100);
        open.split_text(Side::Down);
        let lower = open.text.key;
        draw(&ctx, screen, &mut open, vec![]);
        // In the upper view, on its text.
        let at = pos2(100.0, 40.0);
        draw(
            &ctx,
            screen,
            &mut open,
            vec![
                Event::PointerMoved(at),
                press(at, PointerButton::Primary, true),
            ],
        );
        assert_eq!(open.text.key, 0, "the upper view is active");
        assert!(
            open.text.sel.is_some(),
            "with a cursor where it was clicked"
        );
        assert!(open.views.waiting.iter().any(|p| p.key == lower));
        // Scrolling the lower view moves only it.
        let below = pos2(100.0, 300.0);
        draw(
            &ctx,
            screen,
            &mut open,
            vec![
                press(at, PointerButton::Primary, false),
                Event::PointerMoved(below),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: vec2(0.0, -10.0),
                    modifiers: Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                },
            ],
        );
        for _ in 0..10 {
            draw(&ctx, screen, &mut open, vec![]);
        }
        assert_eq!(open.text.scroll.top, 0, "the active view stays");
        let lower_top = open.views.waiting[0].scroll.top;
        assert!(lower_top > 0, "the lower view scrolled: {lower_top}");
    }

    #[test]
    fn the_x_in_its_header_closes_a_view() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        let mut open = lines(100);
        // With one view the ✕ is the text's own (WIN-19): it asks to close the text.
        let xs = draw(&ctx, screen, &mut open, vec![]);
        assert_eq!(xs.len(), 1, "one view, the text's ✕");
        click_at(&ctx, screen, &mut open, xs[0].center(), Modifiers::NONE);
        assert!(std::mem::take(&mut open.close_text_asked));
        open.text_closable = false;
        let xs = draw(&ctx, screen, &mut open, vec![]);
        click_at(&ctx, screen, &mut open, xs[0].center(), Modifiers::NONE);
        assert!(
            !open.close_text_asked,
            "greyed out while the tree is closed"
        );
        open.text_closable = true;
        open.split_text(Side::Right);
        let xs = draw(&ctx, screen, &mut open, vec![]);
        assert_eq!(xs.len(), 2, "a ✕ in each header");
        // The left view's.
        let left = open.views.waiting[0].key;
        let x = xs
            .iter()
            .min_by(|a, b| a.left().total_cmp(&b.left()))
            .unwrap();
        click_at(&ctx, screen, &mut open, x.center(), Modifiers::NONE);
        assert_eq!(open.views.count(), 1);
        assert_ne!(open.text.key, left, "the left view is gone");
    }

    #[test]
    fn the_split_button_splits_right_and_with_alt_down() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        let mut open = lines(100);
        draw(&ctx, screen, &mut open, vec![]);
        // The fonts are there after the first frame.
        let row_h = ctx
            .fonts_mut(|f| f.row_height(&FontId::monospace(13.0)))
            .ceil()
            + 1.0;
        // One view: in the text's top right corner, left of the scroll bar.
        let corner = pos2(600.0 - BAR - 2.0 - row_h / 2.0, 2.0 + row_h / 2.0);
        click_at(&ctx, screen, &mut open, corner, Modifiers::NONE);
        assert_eq!(open.views.count(), 2);
        assert!(matches!(
            open.views.layout,
            Node::Split { across: true, .. }
        ));
        // The right view's button, in its header, with Alt: below it.
        let header = pos2(600.0 - BAR - row_h / 2.0, 6.0);
        click_at(&ctx, screen, &mut open, header, Modifiers::ALT);
        assert_eq!(open.views.count(), 3);
        let Node::Split { second, .. } = &open.views.layout else {
            panic!("split");
        };
        assert!(
            matches!(**second, Node::Split { across: false, .. }),
            "{second:?}"
        );
    }

    #[test]
    fn a_right_click_inside_the_selection_keeps_it() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0));
        let mut open = lines(3);
        draw(&ctx, screen, &mut open, vec![]);
        let all = text::select_all(&open.doc);
        open.text.sel = Some(all);
        let at = pos2(100.0, 25.0);
        let right = |pressed| press(at, PointerButton::Secondary, pressed);
        draw(
            &ctx,
            screen,
            &mut open,
            vec![Event::PointerMoved(at), right(true)],
        );
        draw(&ctx, screen, &mut open, vec![right(false)]);
        assert_eq!(open.text.sel, Some(all));
        // Outside a selection it puts the cursor, as a left click does.
        let line = open.doc.line_starts[1] as usize;
        open.text.sel = Some(Selection::cursor(line));
        draw(&ctx, screen, &mut open, vec![right(true)]);
        draw(&ctx, screen, &mut open, vec![right(false)]);
        let sel = open.text.sel.expect("a cursor");
        assert!(sel.is_empty() && sel.head != line, "{sel:?}");
    }

    #[test]
    fn a_byte_moves_with_the_text_around_a_change() {
        let c = Splice {
            at: 10,
            removed: 4,
            inserted: 1,
        };
        assert_eq!(moved(5, c), 5);
        assert_eq!(moved(10, c), 11);
        assert_eq!(moved(12, c), 11);
        assert_eq!(moved(14, c), 11);
        assert_eq!(moved(20, c), 17);
        let typed = Splice {
            at: 10,
            removed: 0,
            inserted: 2,
        };
        assert_eq!(moved(9, typed), 9);
        assert_eq!(moved(10, typed), 12, "past what came in at it");
    }

    /// TEXT-36: the frame with one to four views of the 100 MiB fixture, each at another
    /// place, the active one scrolling. `cargo test --release -p xml-atlas frame_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "measures; needs fixtures/orders.xml"]
    #[allow(clippy::print_stdout)]
    fn frame_cost() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/orders.xml");
        let doc = Document::from_bytes(std::fs::read(path).expect("fixtures/orders.xml"));
        let mut open = Open::new(doc, Id::unique("frame-cost"));
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 820.0));
        let lines = open.doc.line_count();
        for views in 1..=MAX_VIEWS {
            if views > 1 {
                open.split_text(Side::ALL[views % 4]);
            }
            // Each view somewhere else in the file.
            open.text.scroll.top = lines / (views + 1);
            for _ in 0..5 {
                draw(&ctx, screen, &mut open, vec![]);
            }
            let mut times: Vec<std::time::Duration> = (0..100)
                .map(|_| {
                    // The active view scrolls a line a frame: lines laid out anew.
                    open.text.scroll.top += 1;
                    let t = std::time::Instant::now();
                    draw(&ctx, screen, &mut open, vec![]);
                    t.elapsed()
                })
                .collect();
            times.sort();
            println!(
                "{views} view(s): median {:?}, max {:?}",
                times[times.len() / 2],
                times[times.len() - 1]
            );
        }
    }
}
