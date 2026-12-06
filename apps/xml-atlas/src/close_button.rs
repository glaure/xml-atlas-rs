//! The ✕ in the corner of a view that closes it (`docs/spec/window.md`, WIN-19). A view is
//! closed by switching off the setting View shows for it, so the button only says that it
//! was clicked; the app does the rest.

use egui::{Align2, FontId, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};

use crate::lang::Lang;

/// The button's side, in points.
const SIZE: f32 = 16.0;
/// Room left of the view's right edge, so that a scroll bar does not lie under the button.
const BAR: f32 = 14.0;

/// Draws the ✕ in the top right corner of `ui`'s area, over what is drawn there, and says
/// whether it was clicked. Call it after the view is drawn. `refused` is why the view cannot
/// be closed: the button is then greyed out and says so on hover.
pub fn show(ui: &mut Ui, lang: Lang, view: &str, refused: Option<&str>) -> bool {
    let area = ui.max_rect();
    let rect = Rect::from_min_size(
        pos2(area.right() - BAR - SIZE, area.top() + 2.0),
        vec2(SIZE, SIZE),
    );
    corner(ui, rect, lang, view, refused)
}

/// The same at `rect`, for a view whose area is not `ui`'s.
pub fn corner(ui: &mut Ui, rect: Rect, lang: Lang, view: &str, refused: Option<&str>) -> bool {
    let label = lang.view_close(view);
    let id = ui.scope_id().with(("close-view", view));
    let sense = if refused.is_some() {
        Sense::hover()
    } else {
        Sense::click()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, refused.is_none(), &label));
    let visuals = ui.visuals();
    let color = match refused {
        Some(_) => visuals
            .widgets
            .noninteractive
            .fg_stroke
            .color
            .gamma_multiply(0.4),
        None if response.hovered() || response.has_focus() => visuals.strong_text_color(),
        None => visuals.weak_text_color(),
    };
    if refused.is_none() && (response.hovered() || response.has_focus()) {
        ui.painter()
            .rect_filled(rect, 3.0, visuals.widgets.hovered.weak_bg_fill);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "✕",
        FontId::proportional(11.0),
        color,
    );
    let hover = refused.map_or(label, str::to_owned);
    response.on_hover_text(hover).clicked()
}
