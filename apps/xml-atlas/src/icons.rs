//! Row icons for the tree (`docs/spec/tree.md`, TREE-11).
//!
//! Drawn as small shapes rather than images, in the theme's syntax colours (D29), so
//! they follow the light and dark theme and stay sharp at any scale.

use egui::{
    Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2,
    vec2,
};
use xml_atlas_engine::tree::RowKind;

use crate::theme::Syntax;

/// Width taken by an icon, including the gap to the name.
pub const WIDTH: f32 = 16.0;

/// Side of the square an icon is drawn in.
const SIZE: f32 = 10.0;

/// Draws the icon for `kind` centred on `center`.
pub fn draw(painter: &Painter, center: Pos2, kind: RowKind, syntax: &Syntax) {
    let half = SIZE / 2.0;
    let square = Rect::from_center_size(center, vec2(SIZE, SIZE));
    let line = |a: Pos2, b: Pos2, color: Color32| {
        painter.line_segment([a, b], Stroke::new(1.2, color));
    };
    match kind {
        RowKind::Parent => {
            // Two stacked squares: an element with elements inside.
            let back = square.translate(vec2(2.0, -2.0)).shrink(1.0);
            let front = square.translate(vec2(-1.0, 1.0)).shrink(1.0);
            painter.rect_stroke(
                back,
                CornerRadius::same(2),
                Stroke::new(1.2, syntax.tag),
                StrokeKind::Inside,
            );
            painter.rect_filled(front, CornerRadius::same(2), syntax.tag);
        }
        RowKind::TextElement => {
            // A square with lines of text in it.
            painter.rect_stroke(
                square,
                CornerRadius::same(2),
                Stroke::new(1.2, syntax.tag),
                StrokeKind::Inside,
            );
            line(
                pos2(center.x - 2.5, center.y - 1.5),
                pos2(center.x + 2.5, center.y - 1.5),
                syntax.text,
            );
            line(
                pos2(center.x - 2.5, center.y + 1.5),
                pos2(center.x + 1.0, center.y + 1.5),
                syntax.text,
            );
        }
        RowKind::Empty => {
            painter.rect_stroke(
                square.shrink(1.0),
                CornerRadius::same(2),
                Stroke::new(1.2, syntax.tag.gamma_multiply(0.7)),
                StrokeKind::Inside,
            );
        }
        RowKind::Attribute => {
            // A diamond in the attribute colour.
            let d = half - 1.0;
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(center.x, center.y - d),
                    pos2(center.x + d, center.y),
                    pos2(center.x, center.y + d),
                    pos2(center.x - d, center.y),
                ],
                syntax.attribute_name,
                Stroke::NONE,
            ));
        }
        // The JSON values (DATA-6): a mark each, so that `"1"` and `1` are told apart.
        RowKind::Object => glyph(painter, center, "{}", syntax.tag),
        RowKind::Array => glyph(painter, center, "[]", syntax.tag),
        RowKind::String => glyph(painter, center, "\"\"", syntax.attribute_value),
        RowKind::Number => glyph(painter, center, "#", syntax.tag),
        RowKind::True => {
            painter.circle_filled(center, half - 1.5, syntax.punctuation);
        }
        RowKind::False => {
            painter.circle_stroke(center, half - 1.5, Stroke::new(1.2, syntax.punctuation));
        }
        RowKind::Null => line(
            pos2(center.x - half + 2.0, center.y),
            pos2(center.x + half - 2.0, center.y),
            syntax.punctuation,
        ),
        // The kinds TOML adds (DATA-7): a date or time is a clock, a table a frame with a
        // header, and an array of tables two of them.
        RowKind::DateTime => {
            painter.circle_stroke(center, half - 1.0, Stroke::new(1.2, syntax.tag));
            line(center, pos2(center.x, center.y - half + 3.0), syntax.tag);
            line(center, pos2(center.x + 2.5, center.y + 1.0), syntax.tag);
        }
        RowKind::Table => table_icon(painter, square, syntax.tag),
        RowKind::TableArray => {
            table_icon(
                painter,
                square.translate(vec2(2.0, -2.0)).shrink(0.5),
                syntax.tag,
            );
            table_icon(
                painter,
                square.translate(vec2(-1.0, 1.0)).shrink(0.5),
                syntax.tag,
            );
        }
        RowKind::Text => {
            // Three lines of text, without a frame.
            let c = syntax.text.gamma_multiply(0.8);
            line(
                pos2(center.x - half, center.y - 3.0),
                pos2(center.x + half, center.y - 3.0),
                c,
            );
            line(
                pos2(center.x - half, center.y),
                pos2(center.x + half - 2.0, center.y),
                c,
            );
            line(
                pos2(center.x - half, center.y + 3.0),
                pos2(center.x + half - 4.0, center.y + 3.0),
                c,
            );
        }
    }
}

/// A frame with a line under its top: a TOML table.
fn table_icon(painter: &Painter, rect: Rect, color: Color32) {
    painter.rect_stroke(
        rect,
        CornerRadius::same(1),
        Stroke::new(1.2, color),
        StrokeKind::Inside,
    );
    let y = rect.top() + 3.5;
    painter.line_segment(
        [pos2(rect.left(), y), pos2(rect.right(), y)],
        Stroke::new(1.2, color),
    );
}

/// A mark made of characters, centred.
fn glyph(painter: &Painter, center: Pos2, text: &str, color: Color32) {
    painter.text(
        center,
        Align2::CENTER_CENTER,
        text,
        FontId::monospace(11.0),
        color,
    );
}
