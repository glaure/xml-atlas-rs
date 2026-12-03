//! The error list below the text (`docs/spec/open.md`, OPEN-13). Clicking an entry goes to it.

use egui::{Color32, RichText, Ui, Visuals};
use xml_atlas_engine::problems::{Problem, Severity};

use crate::app::Open;

/// Height of the list before it scrolls, in entries.
const VISIBLE_ENTRIES: f32 = 5.0;

pub fn show(ui: &mut Ui, open: &mut Open) {
    let errors = count(&open.problems, Severity::Error);
    let warnings = count(&open.problems, Severity::Warning);
    let lang = open.lang;
    ui.horizontal(|ui| {
        ui.strong(lang.problems_title());
        let counts = lang.editor_summary(
            &lang.count_errors(errors as u64),
            &lang.count_warnings(warnings as u64),
        );
        ui.label(RichText::new(counts).weak());
    });
    let row_h = ui
        .text_style_height(&egui::TextStyle::Body)
        .max(ui.spacing().interact_size.y);
    let mut go = None;
    // Only the entries on screen are laid out: a broken file can have up to 1,000 (OPEN-10).
    egui::ScrollArea::vertical()
        .id_salt("problems")
        .max_height((row_h + ui.spacing().item_spacing.y) * VISIBLE_ENTRIES)
        .auto_shrink([false, true])
        .show_rows(ui, row_h, open.problems.len(), |ui, rows| {
            for i in rows {
                let p = &open.problems[i];
                let line = open.doc.line_of(p.offset);
                let column = open.doc.column_of(p.offset);
                let text = lang.problems_entry(
                    &(line + 1).to_string(),
                    &(column + 1).to_string(),
                    &crate::engine_words::problem(lang, &p.message),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(symbol(p.severity)).color(color(ui.visuals(), p.severity)),
                    );
                    if ui.link(text).clicked() {
                        go = Some(i);
                    }
                });
            }
        });
    if open.validation.more > 0 {
        ui.label(RichText::new(lang.problems_more_schema(open.validation.more as u64)).weak());
    }
    if let Some(i) = go {
        go_to(open, i);
    }
}

/// Selects the element at problem `i`, outlines the place and scrolls the text to it.
pub fn go_to(open: &mut Open, i: usize) {
    let Some(p) = open.problems.get(i) else {
        return;
    };
    let at = p.offset;
    let end = next_char_boundary(&open.doc.src, at as usize) as u64;
    if let Some(id) = open.element_at(at) {
        open.select(id);
    }
    open.mark = Some(at..end.max(at + 1));
    open.text.scroll_to = Some(at);
}

/// Marker drawn for a problem: `!` for a warning, `×` for an error.
pub fn symbol(severity: Severity) -> &'static str {
    match severity {
        Severity::Warning => "⚠",
        Severity::Error => "✖",
    }
}

pub fn color(visuals: &Visuals, severity: Severity) -> Color32 {
    match severity {
        Severity::Warning => visuals.warn_fg_color,
        Severity::Error => visuals.error_fg_color,
    }
}

fn count(problems: &[Problem], severity: Severity) -> usize {
    problems.iter().filter(|p| p.severity == severity).count()
}

/// The byte after the character that starts at `at`; one byte on if that is not UTF-8.
fn next_char_boundary(src: &[u8], at: usize) -> usize {
    let mut i = at + 1;
    while i < src.len() && i < at + 4 && src[i] & 0b1100_0000 == 0b1000_0000 {
        i += 1;
    }
    i.min(src.len())
}
