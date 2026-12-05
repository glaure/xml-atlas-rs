//! Every colour the window uses, in one place (D29).
//!
//! A [`Theme`] holds egui's [`Visuals`] (panels, text, widgets, selection, links, warning and
//! error, corner rounding) and the colours the views paint themselves: the syntax colours of
//! the text (TEXT-2), the selected element and the marked item (TEXT-6, TEXT-11), the text
//! selection, the grid's hatching (GRID-13) and the views' background. The tree's icons
//! (TREE-11) use the syntax colours.
//!
//! A style (WIN-9) has a light and a dark theme: *XML Atlas*, the default, with greys that set
//! the views apart from the menus (WIN-8) and egui's dark; *Classic*, egui's own light and
//! dark as in 1.0; and each theme file (WIN-10), read and written by [`Theme::from_file`] and
//! [`Theme::to_file`].
//!
//! [`install`] hands a light and a dark theme to egui once; egui shows the one the mode picks
//! (WIN-2), and each view takes the shown one with [`current`] once a frame.

use std::sync::Arc;

use egui::{Color32, Context, Frame, Id, Stroke, Style, Ui, Visuals};

use crate::settings::Style as StyleChoice;

/// How much of the selection colour fills the selected element (TEXT-6).
const SELECTED_ELEMENT_ALPHA: f32 = 0.35;
/// How much of the selection colour fills the marked item inside it (TEXT-11).
const MARKED_ITEM_ALPHA: f32 = 0.7;
/// How much of the selection's text colour outlines the marked item.
const MARKED_ITEM_OUTLINE_ALPHA: f32 = 0.8;
/// How much of the weak text colour draws the hatching of absent cells (GRID-13).
const HATCH_ALPHA: f32 = 0.35;

/// The names of the colours in a theme file (WIN-10), in the order it is written.
pub const COLOUR_NAMES: [&str; 30] = [
    "panel",
    "view",
    "stripes",
    "field",
    "separator",
    "text",
    "weak_text",
    "button",
    "button_hover",
    "button_active",
    "selection",
    "selection_text",
    "link",
    "warning",
    "error",
    "code",
    "tag",
    "attribute_name",
    "attribute_value",
    "comment",
    "punctuation",
    "selected_element",
    "marked_item",
    "marked_item_outline",
    "text_selection",
    "hatch",
    "active_view",
    "added",
    "removed",
    "changed",
];
/// The colours that follow from others when a file leaves them out (WIN-10): the selection,
/// its text and the weak text.
const DERIVED: [&str; 6] = [
    "selected_element",
    "marked_item",
    "marked_item_outline",
    "text_selection",
    "active_view",
    "hatch",
];
/// The two parts of a theme file.
const PARTS: [&str; 2] = ["light", "dark"];
/// The part of a theme file with the shape (WIN-10, WIN-16).
const SHAPE_PART: &str = "shape";
/// The names in `[shape]`, in the order they are written.
pub const SHAPE_NAMES: [&str; 6] = [
    "corner_radius",
    "window_corner_radius",
    "item_spacing_x",
    "item_spacing_y",
    "button_padding_x",
    "button_padding_y",
];
/// The largest number in `[shape]`, in pixels.
const SHAPE_MAX: u8 = 24;
/// WCAG's minimum contrast for text (WIN-7), which the tests hold the themes to.
#[cfg(test)]
pub const TEXT_CONTRAST: f64 = 4.5;

/// The colours of the XML syntax in the text view (TEXT-2) and of the tree's icons (TREE-11).
#[derive(Clone, Debug, PartialEq)]
pub struct Syntax {
    pub text: Color32,
    pub tag: Color32,
    pub attribute_name: Color32,
    pub attribute_value: Color32,
    pub comment: Color32,
    pub punctuation: Color32,
}

/// Corner rounding and spacing, in whole pixels (WIN-10's `[shape]`, WIN-16); one for a
/// style's light and dark theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Buttons, fields and list rows.
    pub corner_radius: u8,
    /// Menus, dialogs and tooltips.
    pub window_corner_radius: u8,
    /// Between widgets.
    pub item_spacing: [u8; 2],
    /// Inside a button.
    pub button_padding: [u8; 2],
}

impl Shape {
    /// egui's own, which XML Atlas and Classic keep.
    pub fn egui() -> Self {
        let v = Visuals::light();
        let s = egui::Spacing::default();
        Self {
            corner_radius: v.widgets.inactive.corner_radius.nw,
            window_corner_radius: v.window_corner_radius.nw,
            item_spacing: [s.item_spacing.x as u8, s.item_spacing.y as u8],
            button_padding: [s.button_padding.x as u8, s.button_padding.y as u8],
        }
    }

    /// The number called `name` in `[shape]`.
    pub fn get(&self, name: &str) -> Option<u8> {
        Some(match name {
            "corner_radius" => self.corner_radius,
            "window_corner_radius" => self.window_corner_radius,
            "item_spacing_x" => self.item_spacing[0],
            "item_spacing_y" => self.item_spacing[1],
            "button_padding_x" => self.button_padding[0],
            "button_padding_y" => self.button_padding[1],
            _ => return None,
        })
    }

    /// Sets the number called `name`; `false` for a name that is not one.
    fn set(&mut self, name: &str, v: u8) -> bool {
        let slot = match name {
            "corner_radius" => &mut self.corner_radius,
            "window_corner_radius" => &mut self.window_corner_radius,
            "item_spacing_x" => &mut self.item_spacing[0],
            "item_spacing_y" => &mut self.item_spacing[1],
            "button_padding_x" => &mut self.button_padding[0],
            "button_padding_y" => &mut self.button_padding[1],
            _ => return false,
        };
        *slot = v;
        true
    }

    /// The spacing in egui's style; the corners are in the visuals ([`Theme::with_shape`]).
    fn apply(&self, style: &mut Style) {
        let [x, y] = self.item_spacing;
        style.spacing.item_spacing = egui::vec2(f32::from(x), f32::from(y));
        let [x, y] = self.button_padding;
        style.spacing.button_padding = egui::vec2(f32::from(x), f32::from(y));
    }
}

/// One light or dark set of every colour the window uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// egui's own: panels, text, widgets, selection, links, warning and error, rounding.
    pub visuals: Visuals,
    pub syntax: Syntax,
    /// Fill behind the selected element's extent in the text (TEXT-6).
    pub selected_element: Color32,
    /// Fill and outline of what was clicked in the grid or tree, inside it (TEXT-11).
    pub marked_item: Color32,
    pub marked_item_outline: Color32,
    /// Fill behind the selected text.
    pub text_selection: Color32,
    /// Lines over a grid cell whose row has no such attribute, child or text (GRID-13).
    pub hatch: Color32,
    /// Fill of the tree, grid, cell pane and text; the menus, toolbars and status bar have
    /// the visuals' `panel_fill`.
    pub view_background: Color32,
    /// The line across the top of the active text view, when the text is split (TEXT-30).
    pub active_view: Color32,
    /// The signs of a comparison (DIFF-10): what only the right document has, what only the
    /// left has, and what changed.
    pub added: Color32,
    pub removed: Color32,
    pub changed: Color32,
    /// Corner rounding and spacing, the same in a style's light and dark theme.
    pub shape: Shape,
}

/// A line of a theme file that is left out (WIN-10): its number from 1, the part it is in,
/// the line itself and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileProblem {
    pub line: usize,
    pub part: String,
    pub text: String,
    pub why: &'static str,
}

/// The greys of a softer light theme (WIN-8): chrome around the views, the views themselves,
/// and what sits on them.
struct LightShades {
    /// Menus, toolbars, status bar, dialogs.
    chrome: Color32,
    /// Tree, grid, cell pane and text.
    view: Color32,
    /// Every other grid row.
    stripes: Color32,
    /// Text fields and scroll bar tracks.
    field: Color32,
    /// Separators and panel borders.
    separator: Color32,
    /// Buttons at rest, under the pointer, and pressed.
    button: Color32,
    button_hover: Color32,
    button_active: Color32,
    /// Text in menus, labels and the tree.
    text: Color32,
}

impl Theme {
    /// Dark: egui's dark visuals and the syntax colours used since 0.1.
    pub fn dark() -> Self {
        Self::from_visuals(
            Visuals::dark(),
            Syntax {
                text: Color32::from_rgb(0xd4, 0xd4, 0xd4),
                tag: Color32::from_rgb(0x56, 0x9c, 0xd6),
                attribute_name: Color32::from_rgb(0x9c, 0xdc, 0xfe),
                attribute_value: Color32::from_rgb(0xce, 0x91, 0x78),
                comment: Color32::from_rgb(0x6a, 0x99, 0x55),
                punctuation: Color32::from_rgb(0x80, 0x80, 0x80),
            },
        )
    }

    /// Light as in 1.0 (WIN-8): egui's light visuals and the syntax colours used since 0.1.
    pub fn light_classic() -> Self {
        Self::from_visuals(
            Visuals::light(),
            Syntax {
                text: Color32::from_rgb(0x1f, 0x1f, 0x1f),
                tag: Color32::from_rgb(0x00, 0x00, 0xb0),
                attribute_name: Color32::from_rgb(0xa0, 0x30, 0x00),
                attribute_value: Color32::from_rgb(0x00, 0x70, 0x30),
                comment: Color32::from_rgb(0x70, 0x70, 0x70),
                punctuation: Color32::from_rgb(0x60, 0x60, 0x60),
            },
        )
    }

    /// Light, the default (WIN-8): menus and toolbars in a light grey, the views a little
    /// lighter, darker separators and text, so the views stand apart and the window glares less.
    pub fn light() -> Self {
        let gray = Color32::from_gray;
        Self::soft_light(LightShades {
            chrome: gray(232),
            view: gray(247),
            stripes: gray(240),
            field: gray(252),
            separator: gray(182),
            button: gray(218),
            button_hover: gray(206),
            button_active: gray(180),
            text: gray(45),
        })
    }

    /// The light and the dark theme of a built-in `style` (WIN-9), Native with the system's
    /// `accent` (WIN-16); `None` for a theme file.
    pub fn built_in_style(style: &StyleChoice, accent: Option<Color32>) -> Option<(Self, Self)> {
        match style {
            StyleChoice::XmlAtlas => Some((Self::light(), Self::dark())),
            StyleChoice::Classic => Some((Self::light_classic(), Self::dark())),
            StyleChoice::Native => {
                let look = crate::native::Look::of_system();
                let theme = |dark| crate::native::theme(look, dark, accent);
                Some((theme(false), theme(true)))
            }
            StyleChoice::File(_) => None,
        }
    }

    /// This theme with `shape`'s corners in its visuals and its spacing kept for [`install`].
    pub fn with_shape(mut self, shape: Shape) -> Self {
        let w = &mut self.visuals.widgets;
        let corner = egui::CornerRadius::same(shape.corner_radius);
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = corner;
        }
        let window = egui::CornerRadius::same(shape.window_corner_radius);
        self.visuals.window_corner_radius = window;
        self.visuals.menu_corner_radius = window;
        self.shape = shape;
        self
    }

    /// The default built-in theme for dark or light.
    pub fn built_in(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }

    /// A light theme with `shades` in place of egui's near-white greys, and the syntax colours
    /// of [`Theme::light_classic`].
    fn soft_light(shades: LightShades) -> Self {
        let mut v = Visuals::light();
        v.panel_fill = shades.chrome;
        v.window_fill = shades.chrome;
        v.window_stroke.color = shades.separator;
        v.faint_bg_color = shades.stripes;
        v.extreme_bg_color = shades.field;
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = shades.chrome;
        w.noninteractive.weak_bg_fill = shades.chrome;
        w.noninteractive.bg_stroke.color = shades.separator;
        w.noninteractive.fg_stroke = Stroke::new(1.0, shades.text);
        for (state, fill) in [
            (&mut w.inactive, shades.button),
            (&mut w.hovered, shades.button_hover),
            (&mut w.open, shades.button_hover),
            (&mut w.active, shades.button_active),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
        }
        let mut theme = Self::from_visuals(v, Self::light_classic().syntax);
        theme.view_background = shades.view;
        theme
    }

    /// The frame of a view's panel: `central` for a central panel, otherwise a side, top or
    /// bottom one, filled with the view background.
    pub fn view_frame(&self, style: &Style, central: bool) -> Frame {
        let frame = if central {
            Frame::central_panel(style)
        } else {
            Frame::side_top_panel(style)
        };
        frame.fill(self.view_background)
    }

    /// The view colours that follow from `visuals`' selection and weak text.
    pub(crate) fn from_visuals(visuals: Visuals, syntax: Syntax) -> Self {
        let selection = visuals.selection;
        Self {
            selected_element: selection.bg_fill.gamma_multiply(SELECTED_ELEMENT_ALPHA),
            marked_item: selection.bg_fill.gamma_multiply(MARKED_ITEM_ALPHA),
            marked_item_outline: selection
                .stroke
                .color
                .gamma_multiply(MARKED_ITEM_OUTLINE_ALPHA),
            text_selection: selection.bg_fill,
            hatch: visuals.weak_text_color().gamma_multiply(HATCH_ALPHA),
            view_background: visuals.panel_fill,
            active_view: selection.stroke.color,
            added: sign(visuals.dark_mode, (30, 140, 60), (90, 200, 120)),
            removed: sign(visuals.dark_mode, (200, 50, 50), (240, 110, 110)),
            changed: sign(visuals.dark_mode, (190, 130, 0), (230, 180, 60)),
            shape: Shape::egui(),
            visuals,
            syntax,
        }
    }

    /// The colour called `name` in a theme file (WIN-10).
    pub fn colour(&self, name: &str) -> Option<Color32> {
        let v = &self.visuals;
        let w = &v.widgets;
        let s = &self.syntax;
        Some(match name {
            "panel" => v.panel_fill,
            "view" => self.view_background,
            "stripes" => v.faint_bg_color,
            "field" => v.extreme_bg_color,
            "separator" => w.noninteractive.bg_stroke.color,
            "text" => v.text_color(),
            "weak_text" => v.weak_text_color(),
            "button" => w.inactive.bg_fill,
            "button_hover" => w.hovered.bg_fill,
            "button_active" => w.active.bg_fill,
            "selection" => v.selection.bg_fill,
            "selection_text" => v.selection.stroke.color,
            "link" => v.hyperlink_color,
            "warning" => v.warn_fg_color,
            "error" => v.error_fg_color,
            "code" => s.text,
            "tag" => s.tag,
            "attribute_name" => s.attribute_name,
            "attribute_value" => s.attribute_value,
            "comment" => s.comment,
            "punctuation" => s.punctuation,
            "selected_element" => self.selected_element,
            "marked_item" => self.marked_item,
            "marked_item_outline" => self.marked_item_outline,
            "text_selection" => self.text_selection,
            "hatch" => self.hatch,
            "active_view" => self.active_view,
            "added" => self.added,
            "removed" => self.removed,
            "changed" => self.changed,
            _ => return None,
        })
    }

    /// The colour called `name` as a file holds it: one that adds light (egui's stripes, with
    /// no alpha but some colour) as it looks on the view background, which `#rrggbbaa`
    /// cannot say otherwise.
    pub fn written_colour(&self, name: &str) -> Option<Color32> {
        let c = self.colour(name)?;
        Some(if c.a() == 0 && c != Color32::TRANSPARENT {
            over(c, self.view_background)
        } else {
            c
        })
    }

    /// Sets the colour called `name`, everywhere the window uses it; `false` for a name that
    /// is not one (WIN-10).
    pub fn set_colour(&mut self, name: &str, c: Color32) -> bool {
        let v = &mut self.visuals;
        let w = &mut v.widgets;
        let s = &mut self.syntax;
        match name {
            "panel" => {
                v.panel_fill = c;
                v.window_fill = c;
                w.noninteractive.bg_fill = c;
                w.noninteractive.weak_bg_fill = c;
            }
            "view" => self.view_background = c,
            "stripes" => v.faint_bg_color = c,
            "field" => v.extreme_bg_color = c,
            "separator" => {
                v.window_stroke.color = c;
                w.noninteractive.bg_stroke.color = c;
            }
            "text" => {
                v.override_text_color = None;
                w.noninteractive.fg_stroke.color = c;
            }
            "weak_text" => v.weak_text_color = Some(c),
            "button" => {
                w.inactive.bg_fill = c;
                w.inactive.weak_bg_fill = c;
            }
            "button_hover" => {
                for state in [&mut w.hovered, &mut w.open] {
                    state.bg_fill = c;
                    state.weak_bg_fill = c;
                }
            }
            "button_active" => {
                w.active.bg_fill = c;
                w.active.weak_bg_fill = c;
            }
            "selection" => v.selection.bg_fill = c,
            "selection_text" => v.selection.stroke.color = c,
            "link" => v.hyperlink_color = c,
            "warning" => v.warn_fg_color = c,
            "error" => v.error_fg_color = c,
            "code" => s.text = c,
            "tag" => s.tag = c,
            "attribute_name" => s.attribute_name = c,
            "attribute_value" => s.attribute_value = c,
            "comment" => s.comment = c,
            "punctuation" => s.punctuation = c,
            "selected_element" => self.selected_element = c,
            "marked_item" => self.marked_item = c,
            "marked_item_outline" => self.marked_item_outline = c,
            "text_selection" => self.text_selection = c,
            "hatch" => self.hatch = c,
            "active_view" => self.active_view = c,
            "added" => self.added = c,
            "removed" => self.removed = c,
            "changed" => self.changed = c,
            _ => return false,
        }
        true
    }

    /// `light` and `dark` as a theme file (WIN-10): every colour by name in each part.
    pub fn to_file(light: &Self, dark: &Self) -> String {
        let mut out = String::from(
            "# A theme for XML Atlas (WIN-10). Edit it in a text editor: the window reads it\n\
             # again when it gets the focus back. Colours are \"#rrggbb\" or \"#rrggbbaa\".\n\
             # A colour left out comes from the XML Atlas style. The help (F1) explains the names.\n",
        );
        for (part, theme) in PARTS.iter().zip([light, dark]) {
            out.push_str(&format!("\n[{part}]\n"));
            for name in COLOUR_NAMES {
                if let Some(c) = theme.written_colour(name) {
                    out.push_str(&format!("{name} = \"{}\"\n", hex(c)));
                }
            }
        }
        out.push_str(&format!(
            "\n# Pixels from 0 to {SHAPE_MAX}, for light and dark.\n[{SHAPE_PART}]\n"
        ));
        for name in SHAPE_NAMES {
            if let Some(v) = light.shape.get(name) {
                out.push_str(&format!("{name} = {v}\n"));
            }
        }
        out
    }

    /// The light and the dark theme of a theme file, and the lines left out (WIN-10). What
    /// the file does not set comes from the XML Atlas style; the colours that follow from the
    /// selection and the weak text follow the file's own.
    pub fn from_file(text: &str) -> (Self, Self, Vec<FileProblem>) {
        let mut parts = [
            (Self::light(), Vec::<&'static str>::new()),
            (Self::dark(), Vec::<&'static str>::new()),
        ];
        let mut problems = Vec::new();
        let mut part: Option<usize> = None;
        let mut part_name = String::new();
        let mut shape = Self::light().shape;
        // An editor may have written a byte order mark.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let read = if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']'))
            {
                part_name = name.trim().to_owned();
                part = PARTS.iter().position(|p| *p == part_name);
                (part.is_some() || part_name == SHAPE_PART)
                    .then_some(())
                    .ok_or("not a part: [light], [dark] or [shape]")
            } else if part_name == SHAPE_PART {
                read_number(line, &mut shape)
            } else {
                read_colour(line, part, &mut parts)
            };
            if let Err(why) = read {
                problems.push(FileProblem {
                    line: i + 1,
                    part: part_name.clone(),
                    text: line.to_owned(),
                    why,
                });
            }
        }
        let [(mut light, lg), (mut dark, dg)] = parts;
        for (theme, given) in [(&mut light, lg), (&mut dark, dg)] {
            let follows = Self::from_visuals(theme.visuals.clone(), theme.syntax.clone());
            for name in DERIVED {
                if !given.contains(&name)
                    && let Some(c) = follows.colour(name)
                {
                    theme.set_colour(name, c);
                }
            }
        }
        (light.with_shape(shape), dark.with_shape(shape), problems)
    }
}

/// Sets the colour of `line`, `name = "#rrggbb"`, in the theme of `part`, noting its name as
/// given; why not when it is not one.
fn read_colour(
    line: &str,
    part: Option<usize>,
    parts: &mut [(Theme, Vec<&'static str>); 2],
) -> Result<(), &'static str> {
    let (name, value) = line.split_once('=').ok_or("not name = \"#rrggbb\"")?;
    let p = part.ok_or("not in [light] or [dark]")?;
    let name = name.trim();
    // A comment after the value.
    let value = value.split_once(" #").map_or(value, |(v, _)| v).trim();
    let c = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .and_then(parse_hex)
        .ok_or("not a colour: \"#rrggbb\" or \"#rrggbbaa\"")?;
    let known = COLOUR_NAMES
        .iter()
        .find(|n| **n == name)
        .ok_or("not a colour's name")?;
    let (theme, given) = &mut parts[p];
    theme.set_colour(known, c);
    given.push(known);
    Ok(())
}

/// Sets the number of `line`, `name = 4`, in `shape`; why not when it is not one.
fn read_number(line: &str, shape: &mut Shape) -> Result<(), &'static str> {
    let (name, value) = line.split_once('=').ok_or("not name = number")?;
    let value = value.split_once('#').map_or(value, |(v, _)| v).trim();
    let v = value
        .parse::<u8>()
        .ok()
        .filter(|v| *v <= SHAPE_MAX)
        .ok_or("not a whole number from 0 to 24")?;
    shape
        .set(name.trim(), v)
        .then_some(())
        .ok_or("not a name of the shape")
}

/// WCAG's relative luminance of an opaque sRGB colour.
pub fn luminance(c: Color32) -> f64 {
    let channel = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// WCAG's contrast ratio of `fg` drawn on the opaque `bg`.
pub fn contrast(fg: Color32, bg: Color32) -> f64 {
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `fg` drawn over the opaque `bg`, blended as egui blends its premultiplied colours.
pub fn over(fg: Color32, bg: Color32) -> Color32 {
    let rest = 255 - u32::from(fg.a());
    let mix = |f: u8, b: u8| (u32::from(f) + u32::from(b) * rest / 255).min(255) as u8;
    Color32::from_rgb(
        mix(fg.r(), bg.r()),
        mix(fg.g(), bg.g()),
        mix(fg.b(), bg.b()),
    )
}

/// A sign's colour (DIFF-10): `light` on a light background, `dark` on a dark one.
fn sign(dark_mode: bool, light: (u8, u8, u8), dark: (u8, u8, u8)) -> Color32 {
    let (r, g, b) = if dark_mode { dark } else { light };
    Color32::from_rgb(r, g, b)
}

/// `c` as `#rrggbb`, or `#rrggbbaa` when it is not opaque.
fn hex(c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

/// The colour of `#rrggbb` or `#rrggbbaa`.
fn parse_hex(s: &str) -> Option<Color32> {
    let digits = s.strip_prefix('#')?;
    if !(digits.len() == 6 || digits.len() == 8) || !digits.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    let a = if digits.len() == 8 { byte(6)? } else { 255 };
    Some(Color32::from_rgba_unmultiplied(
        byte(0)?,
        byte(2)?,
        byte(4)?,
        a,
    ))
}

/// Hands `light` and `dark` to egui, which shows the one the mode picks (WIN-2). Called when
/// the themes change, not every frame.
pub fn install(ctx: &Context, light: Theme, dark: Theme) {
    ctx.set_visuals_of(egui::Theme::Light, light.visuals.clone());
    ctx.set_visuals_of(egui::Theme::Dark, dark.visuals.clone());
    ctx.style_mut_of(egui::Theme::Light, |s| light.shape.apply(s));
    ctx.style_mut_of(egui::Theme::Dark, |s| dark.shape.apply(s));
    ctx.data_mut(|d| {
        d.insert_temp(key(false), Arc::new(light));
        d.insert_temp(key(true), Arc::new(dark));
    });
}

/// Every style's light and dark theme, built-in and from files, for the examples in Settings
/// (WIN-12); handed to egui when they change.
pub type Styles = Arc<Vec<(StyleChoice, Arc<Theme>, Arc<Theme>)>>;

/// Hands `styles` to egui for [`styles`].
pub fn install_styles(ctx: &Context, styles: Styles) {
    ctx.data_mut(|d| d.insert_temp(styles_key(), styles));
}

/// The styles of [`install_styles`]; the built-in ones before it.
pub fn styles(ctx: &Context) -> Styles {
    ctx.data(|d| d.get_temp(styles_key())).unwrap_or_else(|| {
        Arc::new(
            StyleChoice::BUILT_IN
                .into_iter()
                .filter_map(|s| {
                    let (light, dark) = Theme::built_in_style(&s, None)?;
                    Some((s, Arc::new(light), Arc::new(dark)))
                })
                .collect(),
        )
    })
}

fn styles_key() -> Id {
    Id::unique("xml-atlas-styles")
}

/// The theme shown in `ui`: the installed one for its light or dark visuals, or the built-in
/// one before [`install`].
pub fn current(ui: &Ui) -> Arc<Theme> {
    let dark = ui.visuals().dark_mode;
    ui.data(|d| d.get_temp(key(dark)))
        .unwrap_or_else(|| Arc::new(Theme::built_in(dark)))
}

/// Where [`install`] keeps the light or dark theme in egui's memory.
fn key(dark: bool) -> Id {
    Id::unique(("xml-atlas-theme", dark))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG's minimum contrast for weak text (as for large text).
    const WEAK_CONTRAST: f64 = 3.0;

    /// Every colour of text in `theme` that is too faint on what it is drawn on, with its
    /// contrast.
    fn faint(theme: &Theme) -> Vec<(&'static str, f64)> {
        let v = &theme.visuals;
        let s = &theme.syntax;
        let view = theme.view_background;
        let checks = [
            ("text on view", v.text_color(), view, TEXT_CONTRAST),
            (
                "weak text on view",
                v.weak_text_color(),
                view,
                WEAK_CONTRAST,
            ),
            (
                "text on chrome",
                v.text_color(),
                v.panel_fill,
                TEXT_CONTRAST,
            ),
            (
                "weak text on chrome",
                v.weak_text_color(),
                v.panel_fill,
                WEAK_CONTRAST,
            ),
            (
                "selected text",
                v.selection.stroke.color,
                v.selection.bg_fill,
                TEXT_CONTRAST,
            ),
            ("syntax text", s.text, view, TEXT_CONTRAST),
            ("tag", s.tag, view, TEXT_CONTRAST),
            ("attribute name", s.attribute_name, view, TEXT_CONTRAST),
            ("attribute value", s.attribute_value, view, TEXT_CONTRAST),
            ("comment", s.comment, view, TEXT_CONTRAST),
            ("punctuation", s.punctuation, view, TEXT_CONTRAST),
        ];
        checks
            .into_iter()
            .map(|(name, fg, bg, least)| (name, contrast(fg, bg), least))
            .filter(|(_, c, least)| c < least)
            .map(|(name, c, _)| (name, c))
            .collect()
    }

    /// Colours kept as they were in 1.0 although they miss the contrast (owner, 2026-11-18,
    /// D29): Dark stays as it is, and Classic is 1.0's Light.
    const EXEMPT: [(&str, &str); 5] = [
        ("dark", "weak text on view"),
        ("dark", "weak text on chrome"),
        ("dark", "punctuation"),
        ("light classic", "weak text on view"),
        ("light classic", "weak text on chrome"),
    ];

    /// Text, syntax colours and the selection can be read on their backgrounds: 4.5:1, and
    /// 3:1 for weak text (WIN-7).
    #[test]
    fn themes_have_enough_contrast() {
        let themes = [
            ("dark", Theme::dark()),
            ("light", Theme::light()),
            ("light classic", Theme::light_classic()),
        ];
        let mut failed = Vec::new();
        for (name, theme) in &themes {
            for (what, c) in faint(theme) {
                if !EXEMPT.contains(&(*name, what)) {
                    failed.push(format!("{name}: {what} {c:.2}"));
                }
            }
        }
        assert!(failed.is_empty(), "too faint: {failed:#?}");
    }

    /// Dark and Classic are egui's visuals, so they look as in 1.0.
    #[test]
    fn built_in_themes_keep_eguis_visuals() {
        assert_eq!(Theme::dark().visuals, Visuals::dark());
        assert_eq!(Theme::light_classic().visuals, Visuals::light());
        assert!(Theme::built_in(true).visuals.dark_mode);
        assert!(!Theme::built_in(false).visuals.dark_mode);
    }

    /// Soft Light gives the views their own background, darker separators and darker text;
    /// Dark and Classic keep one background for everything, as in 1.0 (WIN-8).
    #[test]
    fn soft_light_sets_the_views_apart() {
        let soft = Theme::light();
        let classic = Theme::light_classic();
        assert!(!soft.visuals.dark_mode);
        assert_ne!(soft.view_background, soft.visuals.panel_fill);
        assert!(luminance(soft.view_background) > luminance(soft.visuals.panel_fill));
        assert!(
            luminance(soft.visuals.widgets.noninteractive.bg_stroke.color)
                < luminance(classic.visuals.widgets.noninteractive.bg_stroke.color)
        );
        assert!(luminance(soft.visuals.text_color()) < luminance(classic.visuals.text_color()));
        assert_eq!(
            Theme::built_in_style(&StyleChoice::XmlAtlas, None),
            Some((soft.clone(), Theme::dark()))
        );
        assert_eq!(
            Theme::built_in_style(&StyleChoice::Classic, None),
            Some((classic, Theme::dark()))
        );
        assert_eq!(StyleChoice::default(), StyleChoice::XmlAtlas);
        for theme in [Theme::dark(), Theme::light_classic()] {
            assert_eq!(theme.view_background, theme.visuals.panel_fill);
        }
    }

    /// The view colours are the ones the views computed themselves before D29.
    #[test]
    fn view_colours_are_as_before() {
        for (theme, v) in [
            (Theme::dark(), Visuals::dark()),
            (Theme::light_classic(), Visuals::light()),
        ] {
            assert_eq!(
                theme.selected_element,
                v.selection.bg_fill.gamma_multiply(0.35)
            );
            assert_eq!(theme.marked_item, v.selection.bg_fill.gamma_multiply(0.7));
            assert_eq!(
                theme.marked_item_outline,
                v.selection.stroke.color.gamma_multiply(0.8)
            );
            assert_eq!(theme.text_selection, v.selection.bg_fill);
            assert_eq!(theme.hatch, v.weak_text_color().gamma_multiply(0.35));
        }
    }

    /// Views find the installed theme for the mode egui shows, and the built-in one before.
    #[test]
    fn views_find_the_installed_theme() {
        let ctx = Context::default();
        let mut light = Theme::light();
        light.syntax.tag = Color32::from_rgb(1, 2, 3);
        let mut dark = Theme::dark();
        dark.syntax.tag = Color32::from_rgb(4, 5, 6);
        let mut seen = Vec::new();
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            ctx.set_theme(theme);
            let mut out = ctx.run_ui(Default::default(), |ui| seen.push(current(ui).syntax.tag));
            out.textures_delta.clear();
        }
        assert_eq!(seen, [Theme::light().syntax.tag, Theme::dark().syntax.tag]);

        install(&ctx, light, dark);
        seen.clear();
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            ctx.set_theme(theme);
            let mut out = ctx.run_ui(Default::default(), |ui| seen.push(current(ui).syntax.tag));
            out.textures_delta.clear();
        }
        assert_eq!(
            seen,
            [Color32::from_rgb(1, 2, 3), Color32::from_rgb(4, 5, 6)]
        );
    }

    /// WIN-10: every name of a theme file reads and sets its own colour, and changes the
    /// theme; a name that is not one does nothing.
    #[test]
    fn every_colour_has_a_name() {
        for (i, name) in COLOUR_NAMES.iter().enumerate() {
            let mut theme = Theme::light();
            let c = Color32::from_rgb(i as u8 + 1, 200 - i as u8, 77);
            assert_ne!(theme.colour(name), Some(c), "{name}");
            assert!(theme.set_colour(name, c), "{name}");
            assert_eq!(theme.colour(name), Some(c), "{name}");
            assert_ne!(theme, Theme::light(), "{name} changes nothing");
        }
        let mut theme = Theme::dark();
        assert!(!theme.set_colour("tags", Color32::RED));
        assert_eq!(theme.colour("tags"), None);
        assert_eq!(theme, Theme::dark());
    }

    /// WIN-10: what a file has wrong is left out and listed with its line, the rest counts;
    /// what it leaves out is XML Atlas's, and the colours that follow the selection follow
    /// the file's. A byte order mark and CRLF as an editor may write them.
    #[test]
    fn a_file_leaves_out_what_it_cannot_read() {
        let text = "\u{feff}# Größe\r\n\
                    tag = \"#123456\"\r\n\
                    [light]\r\n\
                    tag = \"#123456\" # blue-green\r\n\
                    selection = \"#ff000080\"\r\n\
                    comment = \"nonsense\"\r\n\
                    tags = \"#123456\"\r\n\
                    attribute_name\r\n\
                    [blue]\r\n\
                    code = \"#010203\"\r\n";
        let (light, dark, problems) = Theme::from_file(text);
        let lines: Vec<(usize, &str)> =
            problems.iter().map(|p| (p.line, p.part.as_str())).collect();
        assert_eq!(
            lines,
            [
                (2, ""),
                (6, "light"),
                (7, "light"),
                (8, "light"),
                (9, "blue"),
                (10, "blue")
            ]
        );
        assert_eq!(problems[1].text, "comment = \"nonsense\"");
        assert_eq!(light.syntax.tag, Color32::from_rgb(0x12, 0x34, 0x56));
        assert_eq!(light.syntax.comment, Theme::light().syntax.comment);
        assert_eq!(light.syntax.text, Theme::light().syntax.text);
        let red = Color32::from_rgba_unmultiplied(255, 0, 0, 0x80);
        assert_eq!(light.visuals.selection.bg_fill, red);
        assert_eq!(light.text_selection, red);
        assert_eq!(
            light.selected_element,
            red.gamma_multiply(SELECTED_ELEMENT_ALPHA)
        );
        assert_eq!(dark, Theme::dark(), "no [dark]: XML Atlas's");
    }

    /// WIN-10: the file written is TOML with every colour in both parts, and reads back
    /// without a line left out.
    #[test]
    fn a_written_file_is_toml_with_every_colour() {
        let text = Theme::to_file(&Theme::light(), &Theme::dark());
        let table: toml::Table = toml::from_str(&text).unwrap();
        for part in PARTS {
            let colours = table[part].as_table().unwrap();
            assert_eq!(colours.len(), COLOUR_NAMES.len(), "{part}");
        }
        let shape = table[SHAPE_PART].as_table().unwrap();
        assert_eq!(shape.len(), SHAPE_NAMES.len());
        let (light, dark, problems) = Theme::from_file(&text);
        assert!(problems.is_empty(), "{problems:?}");
        for (read, written) in [(&light, Theme::light()), (&dark, Theme::dark())] {
            for name in COLOUR_NAMES {
                assert_eq!(read.colour(name), written.written_colour(name), "{name}");
            }
        }
        assert_eq!(
            dark.colour("stripes"),
            Theme::dark().written_colour("stripes")
        );
    }

    /// WIN-10, WIN-16: a file's `[shape]` is Native's when saved from Native and reads back;
    /// a number out of range or a name that is not one is left out and listed, and what is
    /// left out is XML Atlas's, egui's own.
    #[test]
    fn a_file_has_a_shape() {
        let (light, dark) = Theme::built_in_style(&StyleChoice::Native, None).unwrap();
        let text = Theme::to_file(&light, &dark);
        let (read_light, read_dark, problems) = Theme::from_file(&text);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(read_light.shape, light.shape);
        assert_eq!(read_dark.shape, light.shape);
        assert_eq!(
            read_light.visuals.window_corner_radius,
            light.visuals.window_corner_radius
        );

        let text = "\u{feff}[shape]\r\n\
                    corner_radius = 0\r\n\
                    window_corner_radius = 99\r\n\
                    item_spacing_x = -1\r\n\
                    button_padding_y = 2 # wide\r\n\
                    rounding = 3\r\n";
        let (light, dark, problems) = Theme::from_file(text);
        let lines: Vec<usize> = problems.iter().map(|p| p.line).collect();
        assert_eq!(lines, [3, 4, 6]);
        assert!(problems.iter().all(|p| p.part == "shape"));
        let egui = Shape::egui();
        let want = Shape {
            corner_radius: 0,
            button_padding: [egui.button_padding[0], 2],
            ..egui
        };
        assert_eq!(light.shape, want);
        assert_eq!(dark.shape, want);
        assert_eq!(light.visuals.widgets.inactive.corner_radius.nw, 0);
        assert_eq!(Theme::from_file("").0.shape, Shape::egui());
        assert_eq!(Theme::light().shape, Shape::egui());
    }

    /// WIN-16: installing a theme hands its spacing to egui for light and dark.
    #[test]
    fn install_hands_the_spacing_to_egui() {
        let ctx = Context::default();
        let (light, dark) = Theme::built_in_style(&StyleChoice::Native, None).unwrap();
        let shape = light.shape;
        install(&ctx, light, dark);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let style = ctx.style_of(theme);
            let [x, y] = shape.item_spacing;
            assert_eq!(
                style.spacing.item_spacing,
                egui::vec2(f32::from(x), f32::from(y))
            );
            let [x, y] = shape.button_padding;
            assert_eq!(
                style.spacing.button_padding,
                egui::vec2(f32::from(x), f32::from(y))
            );
        }
        install(&ctx, Theme::light(), Theme::dark());
        assert_eq!(
            ctx.style_of(egui::Theme::Light).spacing,
            egui::Spacing::default()
        );
    }
}
