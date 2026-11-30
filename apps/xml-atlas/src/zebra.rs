//! A row of a list in a zebra view: every second row on a tinted ground, so that the eye keeps
//! to one row across a wide list. Used by the revision list and the compare view's list of
//! differences.

use egui::{Align2, Sense, TextStyle, Ui, pos2, vec2};

/// Draws row `index` of a list, `height` high and as wide as the list, with `label`. A row
/// of an odd index is tinted (the theme's stripe colour, so it follows light and dark), the
/// one under the pointer a little more, the `selected` one in the selection's colours.
/// Returns whether it was clicked.
///
/// The text is cut at the row's edge rather than wrapped, so rows keep one height and the list
/// can be virtualized.
pub fn row(ui: &mut Ui, index: usize, height: f32, label: &str, selected: bool) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let visuals = ui.visuals();
    let ground = if selected {
        Some(visuals.selection.bg_fill)
    } else if response.hovered() {
        Some(visuals.widgets.hovered.weak_bg_fill)
    } else if index % 2 == 1 {
        Some(visuals.faint_bg_color)
    } else {
        None
    };
    let color = if selected {
        visuals.selection.stroke.color
    } else {
        visuals.text_color()
    };
    if let Some(ground) = ground {
        ui.painter().rect_filled(rect, 0.0, ground);
    }
    let font = TextStyle::Body.resolve(ui.style());
    ui.painter().with_clip_rect(rect).text(
        pos2(rect.left() + 6.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        color,
    );
    response.clicked()
}
