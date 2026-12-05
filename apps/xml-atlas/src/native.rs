//! *Native*, a style that looks like the system it runs on (`docs/spec/window.md`, WIN-16):
//! Windows 11, macOS, Breeze on KDE and Adwaita on every other Linux desktop, each with a
//! light and a dark palette and a shape.
//!
//! The colours are our own choice, made by looking at each system and its published design
//! guidelines; nothing of the systems' is copied (D29). The system's accent colour fills the
//! selection, made lighter or darker until the text on it can be read.

use egui::{Color32, Stroke, Visuals};

use crate::theme::{Shape, Syntax, Theme, contrast};

/// How much of the selection colour tints the text selection over the view at most, and at
/// least; less when the syntax colours would not keep [`SYNTAX_ON_SELECTION`] on it.
const TEXT_SELECTION_SHARE: (f32, f32) = (0.3, 0.08);
/// The contrast the syntax colours keep on the text selection, as for large text (WIN-7).
const SYNTAX_ON_SELECTION: f64 = 3.0;

/// The system Native looks like (WIN-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Windows11,
    MacOs,
    /// KDE's look.
    Breeze,
    /// GNOME's look, and that of every other Linux desktop.
    Adwaita,
}

/// The colours of one variant of a look.
struct Palette {
    /// Menus, toolbars, status bar, dialogs.
    chrome: Color32,
    /// Tree, grid, cell pane and text.
    view: Color32,
    /// Every other row.
    stripes: Color32,
    /// Text fields and scroll bar tracks.
    field: Color32,
    separator: Color32,
    button: Color32,
    button_hover: Color32,
    button_active: Color32,
    text: Color32,
    weak_text: Color32,
    /// The selection without an accent colour from the system.
    accent: Color32,
    link: Color32,
}

impl Look {
    /// The look of the system this runs on, decided at start.
    pub fn of_system() -> Self {
        if cfg!(windows) {
            Look::Windows11
        } else if cfg!(target_os = "macos") {
            Look::MacOs
        } else {
            Self::of_desktop(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref())
        }
    }

    /// Breeze when `XDG_CURRENT_DESKTOP`, a list split by `:`, names KDE; else Adwaita.
    fn of_desktop(desktop: Option<&str>) -> Self {
        let kde =
            desktop.is_some_and(|d| d.split(':').any(|p| p.trim().eq_ignore_ascii_case("kde")));
        if kde { Look::Breeze } else { Look::Adwaita }
    }

    /// Corner rounding and spacing.
    fn shape(self) -> Shape {
        let (corner_radius, window_corner_radius, item_spacing, button_padding) = match self {
            Look::Windows11 => (4, 8, [8, 4], [8, 3]),
            Look::MacOs => (5, 10, [8, 4], [7, 2]),
            Look::Breeze => (3, 5, [6, 4], [6, 3]),
            Look::Adwaita => (6, 12, [8, 4], [9, 3]),
        };
        Shape {
            corner_radius,
            window_corner_radius,
            item_spacing,
            button_padding,
        }
    }

    fn palette(self, dark: bool) -> Palette {
        let rgb = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
        let p = |c: [u32; 12]| Palette {
            chrome: rgb(c[0]),
            view: rgb(c[1]),
            stripes: rgb(c[2]),
            field: rgb(c[3]),
            separator: rgb(c[4]),
            button: rgb(c[5]),
            button_hover: rgb(c[6]),
            button_active: rgb(c[7]),
            text: rgb(c[8]),
            weak_text: rgb(c[9]),
            accent: rgb(c[10]),
            link: rgb(c[11]),
        };
        // chrome, view, stripes, field, separator, button, hover, active, text, weak text,
        // accent, link
        p(match (self, dark) {
            (Look::Windows11, false) => [
                0xf3f3f3, 0xfbfbfb, 0xf3f3f3, 0xffffff, 0xd1d1d1, 0xe6e6e6, 0xdcdcdc, 0xcccccc,
                0x1b1b1b, 0x5f5f5f, 0x005fb8, 0x005fb8,
            ],
            (Look::Windows11, true) => [
                0x202020, 0x272727, 0x2d2d2d, 0x1c1c1c, 0x454545, 0x373737, 0x404040, 0x4b4b4b,
                0xf3f3f3, 0xababab, 0x60cdff, 0x99d9ff,
            ],
            (Look::MacOs, false) => [
                0xececec, 0xffffff, 0xf4f5f5, 0xffffff, 0xcfcfcf, 0xe3e3e3, 0xd8d8d8, 0xc8c8c8,
                0x1d1d1f, 0x6e6e73, 0x007aff, 0x0062cc,
            ],
            (Look::MacOs, true) => [
                0x2a2a2c, 0x1e1e1e, 0x262628, 0x1c1c1e, 0x3d3d3f, 0x3a3a3c, 0x48484a, 0x555557,
                0xebebf0, 0x98989d, 0x0a84ff, 0x4aa3ff,
            ],
            (Look::Breeze, false) => [
                0xeff0f1, 0xfcfcfc, 0xf4f5f6, 0xffffff, 0xbcbebf, 0xe3e5e7, 0xd7dadd, 0xc5c9cc,
                0x232629, 0x62666a, 0x3daee9, 0x1d6fa8,
            ],
            (Look::Breeze, true) => [
                0x2a2e32, 0x1b1e20, 0x232629, 0x141618, 0x4d5257, 0x31363b, 0x3b4045, 0x464c52,
                0xfcfcfc, 0xa1a9b1, 0x3daee9, 0x4fb5f0,
            ],
            (Look::Adwaita, false) => [
                0xebebed, 0xfafafb, 0xf1f1f3, 0xffffff, 0xd3d3d8, 0xdfdfe2, 0xd5d5d9, 0xc5c5ca,
                0x1e1e20, 0x5c5c62, 0x3584e4, 0x1b5fb5,
            ],
            (Look::Adwaita, true) => [
                0x2e2e32, 0x222226, 0x29292d, 0x1d1d20, 0x48484e, 0x3a3a3f, 0x45454a, 0x515157,
                0xf2f2f4, 0xa6a6ac, 0x78aeed, 0x8cbcf2,
            ],
        })
    }
}

/// The theme of `look` in light or `dark`, its selection in the system's `accent` or, without
/// one, in the look's own blue (WIN-16).
pub fn theme(look: Look, dark: bool, accent: Option<Color32>) -> Theme {
    let p = look.palette(dark);
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = p.chrome;
    v.window_fill = p.chrome;
    v.window_stroke.color = p.separator;
    v.faint_bg_color = p.stripes;
    v.extreme_bg_color = p.field;
    v.hyperlink_color = p.link;
    v.weak_text_color = Some(p.weak_text);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.chrome;
    w.noninteractive.weak_bg_fill = p.chrome;
    w.noninteractive.bg_stroke.color = p.separator;
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.fg_stroke.color = p.text;
    for (state, fill) in [
        (&mut w.inactive, p.button),
        (&mut w.hovered, p.button_hover),
        (&mut w.open, p.button_hover),
        (&mut w.active, p.button_active),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
    }
    let (fill, text) = selection_of(accent.unwrap_or(p.accent));
    v.selection.bg_fill = fill;
    v.selection.stroke.color = text;
    let syntax = syntax(dark);
    let mut theme = Theme::from_visuals(v, syntax.clone());
    theme.view_background = p.view;
    theme.text_selection = text_selection(fill, p.view, &syntax);
    theme.with_shape(look.shape())
}

/// The selection's `fill` over the `view`, as much as the syntax colours stay readable on it.
fn text_selection(fill: Color32, view: Color32, syntax: &Syntax) -> Color32 {
    let (most, least) = TEXT_SELECTION_SHARE;
    let colours = [
        syntax.text,
        syntax.tag,
        syntax.attribute_name,
        syntax.attribute_value,
        syntax.comment,
        syntax.punctuation,
    ];
    let mut share = most;
    loop {
        let tint = view.lerp_to_gamma(fill, share);
        if share <= least
            || colours
                .iter()
                .all(|c| contrast(*c, tint) >= SYNTAX_ON_SELECTION)
        {
            return tint;
        }
        share -= 0.01;
    }
}

/// `accent` as a selection: the accent, opaque, with black or white text on it, whichever
/// reads better. One of the two always has 4.5:1 (WIN-7): where they read equally, at a
/// luminance of about 0.18, each has 4.58:1; so the accent need not be changed.
pub fn selection_of(accent: Color32) -> (Color32, Color32) {
    let fill = Color32::from_rgb(accent.r(), accent.g(), accent.b());
    (fill, better_text(fill))
}

/// Black or white, whichever reads better on `fill`.
fn better_text(fill: Color32) -> Color32 {
    if contrast(Color32::BLACK, fill) >= contrast(Color32::WHITE, fill) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// The syntax colours (TEXT-2) on Native's views: those of the other styles, with the dark
/// ones' comment and punctuation lighter so that they pass WIN-7 on every dark view.
fn syntax(dark: bool) -> Syntax {
    let rgb = Color32::from_rgb;
    if dark {
        Syntax {
            text: rgb(0xd4, 0xd4, 0xd4),
            tag: rgb(0x6c, 0xae, 0xe6),
            attribute_name: rgb(0x9c, 0xdc, 0xfe),
            attribute_value: rgb(0xce, 0x91, 0x78),
            comment: rgb(0x7c, 0xab, 0x66),
            punctuation: rgb(0x9a, 0x9a, 0x9a),
        }
    } else {
        Syntax {
            text: rgb(0x1f, 0x1f, 0x1f),
            tag: rgb(0x00, 0x00, 0xb0),
            attribute_name: rgb(0xa0, 0x30, 0x00),
            attribute_value: rgb(0x00, 0x70, 0x30),
            comment: rgb(0x66, 0x66, 0x66),
            punctuation: rgb(0x5a, 0x5a, 0x5a),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::TEXT_CONTRAST;

    const LOOKS: [Look; 4] = [Look::Windows11, Look::MacOs, Look::Breeze, Look::Adwaita];

    /// WIN-16: KDE gives Breeze, every other desktop Adwaita.
    #[test]
    fn the_desktop_picks_the_look() {
        for (desktop, look) in [
            (Some("KDE"), Look::Breeze),
            (Some("kde"), Look::Breeze),
            (Some("X-Generic:KDE"), Look::Breeze),
            (Some("GNOME"), Look::Adwaita),
            (Some("ubuntu:GNOME"), Look::Adwaita),
            (Some("X-Cinnamon"), Look::Adwaita),
            (Some("KDEish"), Look::Adwaita),
            (Some(""), Look::Adwaita),
            (None, Look::Adwaita),
        ] {
            assert_eq!(Look::of_desktop(desktop), look, "{desktop:?}");
        }
        let here = if cfg!(windows) {
            Some(Look::Windows11)
        } else if cfg!(target_os = "macos") {
            Some(Look::MacOs)
        } else {
            None
        };
        if let Some(here) = here {
            assert_eq!(Look::of_system(), here);
        }
    }

    /// WIN-16: whatever the accent, the selection's text has 4.5:1 with the accent as it is:
    /// every grey, and every colour on a coarse grid.
    #[test]
    fn every_accent_gives_a_readable_selection() {
        let steps = (0..=255u8).step_by(15).chain([255]);
        let grid = steps.clone().flat_map(|r| {
            let steps = steps.clone();
            steps
                .clone()
                .flat_map(move |g| steps.clone().map(move |b| Color32::from_rgb(r, g, b)))
        });
        let greys = (0..=255u8).map(Color32::from_gray);
        let half = Color32::from_rgba_unmultiplied(0x30, 0x90, 0x30, 0x40);
        for accent in grid.chain(greys).chain([half]) {
            let (fill, text) = selection_of(accent);
            assert_eq!(fill.a(), 255);
            let c = contrast(text, fill);
            assert!(c >= TEXT_CONTRAST, "{accent:?}: {c:.2}");
            assert!(text == Color32::BLACK || text == Color32::WHITE);
        }
        let blue = Color32::from_rgb(0x00, 0x5f, 0xb8);
        assert_eq!(selection_of(blue), (blue, Color32::WHITE));
        let yellow = Color32::from_rgb(0xff, 0xd7, 0x00);
        assert_eq!(selection_of(yellow), (yellow, Color32::BLACK));
    }

    /// WIN-16: every look in light and dark, with its own blue and with accents a user may
    /// choose, passes WIN-7's contrast check with no exemption; the syntax colours can be read
    /// on the text selection too.
    #[test]
    fn every_native_theme_has_enough_contrast() {
        let accents = [
            None,
            Some(Color32::from_rgb(0xff, 0xd7, 0x00)),
            Some(Color32::from_rgb(0x00, 0x20, 0x60)),
            Some(Color32::from_rgb(0xe0, 0x1b, 0x24)),
        ];
        let mut failed = Vec::new();
        for look in LOOKS {
            for dark in [false, true] {
                for accent in accents {
                    let t = theme(look, dark, accent);
                    let v = &t.visuals;
                    let s = &t.syntax;
                    let mut checks = vec![
                        ("text on view", v.text_color(), t.view_background, 4.5),
                        ("text on chrome", v.text_color(), v.panel_fill, 4.5),
                        (
                            "weak text on view",
                            v.weak_text_color(),
                            t.view_background,
                            3.0,
                        ),
                        (
                            "weak text on chrome",
                            v.weak_text_color(),
                            v.panel_fill,
                            3.0,
                        ),
                        (
                            "selected text",
                            v.selection.stroke.color,
                            v.selection.bg_fill,
                            4.5,
                        ),
                        ("link on view", v.hyperlink_color, t.view_background, 4.5),
                    ];
                    for (name, c) in [
                        ("code", s.text),
                        ("tag", s.tag),
                        ("attribute name", s.attribute_name),
                        ("attribute value", s.attribute_value),
                        ("comment", s.comment),
                        ("punctuation", s.punctuation),
                    ] {
                        checks.push((name, c, t.view_background, 4.5));
                        checks.push((name, c, t.text_selection, 3.0));
                    }
                    for (what, fg, bg, least) in checks {
                        let c = contrast(fg, bg);
                        if c < least {
                            failed.push(format!("{look:?} dark {dark} {accent:?}: {what} {c:.2}"));
                        }
                    }
                }
            }
        }
        assert!(failed.is_empty(), "too faint: {failed:#?}");
    }

    /// WIN-16: each look has its own shape, in its light and dark theme alike, and its
    /// corners are in the visuals.
    #[test]
    fn each_look_has_its_shape() {
        for look in LOOKS {
            let (light, dark) = (theme(look, false, None), theme(look, true, None));
            assert_eq!(light.shape, look.shape());
            assert_eq!(dark.shape, light.shape);
            assert_ne!(light.shape, Shape::egui(), "{look:?}");
            let radius = light.visuals.widgets.inactive.corner_radius.nw;
            assert_eq!(radius, look.shape().corner_radius);
            assert!(!light.visuals.dark_mode && dark.visuals.dark_mode);
        }
    }

    /// WIN-16: what Native adds: reading Windows' accent colour, at start and when the window
    /// gets the focus back, and building both of Native's themes when it changes.
    /// `cargo test --release -p xml-atlas native_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "measures"]
    #[allow(clippy::print_stdout)]
    fn native_cost() {
        let median = |f: &dyn Fn()| {
            let mut times: Vec<_> = (0..200)
                .map(|_| {
                    let t = std::time::Instant::now();
                    f();
                    t.elapsed()
                })
                .collect();
            times.sort();
            times[times.len() / 2]
        };
        let accent = crate::system_theme::windows_accent();
        println!("accent {accent:?}");
        let read = median(&|| {
            std::hint::black_box(crate::system_theme::windows_accent());
        });
        let build = median(&|| {
            std::hint::black_box(Theme::built_in_style(
                &crate::settings::Style::Native,
                accent,
            ));
        });
        println!("reading the accent: median {read:?}; building Native: median {build:?}");
    }
}
