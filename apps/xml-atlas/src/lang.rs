//! The language of the window's texts (`docs/spec/language.md`; `docs/decisions.md`, D45).
//! Each text is a method of [`Lang`], made by the build script from `lang/*.toml`; a text a
//! language lacks gives the English one. The language is passed along from the settings, so
//! that a test can draw in either.

/// A language the window's texts are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    En,
    De,
    Ja,
}

/// What Settings offers (LANG-6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LanguageChoice {
    /// The system's language, where we have it (LANG-7).
    System,
    #[default]
    English,
    German,
    Japanese,
}

impl Lang {
    /// A number the window writes in its own texts, with `places` after the decimal mark:
    /// a comma in German (LANG-17). Line numbers and a document's values never come here.
    pub fn decimal(self, number: f64, places: usize) -> String {
        let text = format!("{number:.places$}");
        match self {
            Lang::En => text,
            Lang::De => text.replace('.', ","),
            Lang::Ja => text,
        }
    }

    /// Whether `count` takes the form `one` (LANG-11).
    fn is_one(self, count: u64) -> bool {
        match self {
            Lang::En | Lang::De => count == 1,
            // Japanese has one form; its file gives `one` and `other` the same.
            Lang::Ja => false,
        }
    }
}

impl LanguageChoice {
    /// The language this choice gives on a system whose language is `system`, such as
    /// `de-AT`; `None` when it cannot be read.
    pub fn language(self, system: Option<&str>) -> Lang {
        match self {
            LanguageChoice::English => Lang::En,
            LanguageChoice::German => Lang::De,
            LanguageChoice::Japanese => Lang::Ja,
            LanguageChoice::System => {
                let first = system
                    .and_then(|s| s.split(['-', '_', '.']).next())
                    .unwrap_or_default();
                if first.eq_ignore_ascii_case("de") {
                    Lang::De
                } else if first.eq_ignore_ascii_case("ja") {
                    Lang::Ja
                } else {
                    Lang::En
                }
            }
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/texts.rs"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang_generate::{File, Generated, generate};

    const EN: &str = "save = \"Save\"\n\
                      go = \"Go to {line} of {name}\"\n\
                      braces = \"{{x}}\"\n\
                      rows = { one = \"one row of {name}\", other = \"{count} rows of {name}\" }\n";

    fn build(de: &str) -> Result<Generated, String> {
        let en = File {
            code: "en",
            source: EN,
        };
        generate(
            &en,
            &[File {
                code: "de",
                source: de,
            }],
        )
    }

    /// LANG-12: a text a language lacks, an empty one and a plural without a form it needs
    /// are shown in English, whole, and the build names them.
    #[test]
    fn what_a_language_lacks_is_english_and_named() {
        let made = build(
            "save = \"\"\nrows = { one = \"eine Zeile von {name}\" }\ngo = \"{name}: zu {line}\"\n",
        )
        .unwrap();
        assert_eq!(made.warnings.len(), 1);
        let warning = &made.warnings[0];
        assert!(
            warning.starts_with("de.toml lacks 3 text(s), shown in English: braces, rows, save"),
            "{warning}"
        );
        let code = made.code;
        assert!(code.contains("Lang::En | Lang::De => \"Save\""), "{code}");
        assert!(!code.contains("eine Zeile"), "half a plural: {code}");
        // A placeholder may stand elsewhere, and a brace meant as such is one.
        assert!(
            code.contains("Lang::De => format!(\"{name}: zu {line}\")"),
            "{code}"
        );
        assert!(code.contains("Lang::En | Lang::De => \"{x}\""), "{code}");
        // The parameters come in English's order, whatever German's is.
        assert!(
            code.contains("pub fn go(self, line: &str, name: &str)"),
            "{code}"
        );
    }

    /// LANG-13: the build fails, and says which file, which text and why.
    #[test]
    fn a_wrong_text_fails_the_build() {
        for (de, why) in [
            ("save = \"x", "de.toml cannot be read"),
            ("save = \"a\"\nsave = \"b\"", "de.toml cannot be read"),
            ("svae = \"Speichern\"", "`svae`: en.toml has no text"),
            ("go = \"Zu {zeile} von {name}\"", "`go`: its placeholders"),
            ("go = \"Zu {line}\"", "`go`: its placeholders"),
            ("save = \"{x}\"", "`save`: its placeholders"),
            ("save = \"{ x\"", "`save`: a `{` is not closed"),
            ("save = \"x }\"", "`save`: a `}` stands alone"),
            ("rows = \"Zeilen\"", "`rows`: it is a plural in only one"),
            (
                "save = { one = \"a\", other = \"b\" }",
                "`save`: it is a plural in only one",
            ),
            (
                "rows = { one = \"{name}\", other = \"{name}\", few = \"{name}\" }",
                "`rows`: en.toml has no form `few`",
            ),
            (
                "rows = { one = \"eine\", other = \"{count} von {name}\" }",
                "`rows`: its placeholders",
            ),
            ("Save = \"x\"", "`Save`: a name is lower case"),
            ("save = 3", "`save`: neither a text"),
        ] {
            let error = build(de).err().unwrap_or_else(|| panic!("{de:?} built"));
            assert!(error.starts_with("de.toml"), "{error}");
            assert!(error.contains(why), "{de:?}: {error}");
        }
        // Every form may leave out the number.
        build("rows = { one = \"eine von {name}\", other = \"viele von {name}\" }").unwrap();
    }

    #[test]
    fn plurals_take_one_for_exactly_one() {
        for (count, english, german) in [
            (0, "0 days ago", "vor 0 Tagen"),
            (1, "a day ago", "vor einem Tag"),
            (2, "2 days ago", "vor 2 Tagen"),
        ] {
            assert_eq!(Lang::En.settings_updates_days(count), english);
            assert_eq!(Lang::De.settings_updates_days(count), german);
        }
    }

    /// LANG-6, LANG-7: System is German for German of any country, else English.
    #[test]
    fn system_follows_a_german_system_only() {
        let system = |s| LanguageChoice::System.language(s);
        for german in ["de", "de-DE", "de-AT", "de_CH.UTF-8", "DE-de"] {
            assert_eq!(system(Some(german)), Lang::De, "{german}");
        }
        for other in ["en-US", "fr-FR", "den", "nds-DE", "C", ""] {
            assert_eq!(system(Some(other)), Lang::En, "{other}");
        }
        assert_eq!(system(None), Lang::En);
        assert_eq!(LanguageChoice::default(), LanguageChoice::English);
        assert_eq!(LanguageChoice::English.language(Some("de-DE")), Lang::En);
        assert_eq!(LanguageChoice::German.language(Some("en-US")), Lang::De);
    }

    /// LANG-15: the program's fonts have every character of the German texts and guide.
    #[test]
    fn the_fonts_have_every_german_character() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let source = include_str!("../lang/de.toml");
            let texts: toml::Table = source.parse().unwrap();
            let mut characters = std::collections::BTreeSet::new();
            let guide = include_str!("../assets/help.de.md");
            characters.extend(guide.chars().filter(|c| !c.is_control()));
            for value in texts.values() {
                characters.extend(value.to_string().chars().filter(|c| !c.is_control()));
            }
            for font in [
                egui::FontId::proportional(14.0),
                egui::FontId::monospace(14.0),
            ] {
                let missing: String = ui.fonts_mut(|f| {
                    characters
                        .iter()
                        .copied()
                        .filter(|&c| !f.has_glyph(&font, c))
                        .collect()
                });
                assert!(missing.is_empty(), "{font:?} lacks {missing:?}");
            }
        });
        out.textures_delta.clear();
    }

    /// LANG-19: every character of the Japanese texts and guide is one that a Japanese system
    /// font has; with such a font installed, the families draw all of them. Without one (a
    /// bare CI machine) only the first half can be checked.
    #[test]
    fn the_fonts_have_every_japanese_character() {
        let source = include_str!("../lang/ja.toml");
        let texts: toml::Table = source.parse().unwrap();
        let mut characters = std::collections::BTreeSet::new();
        characters.extend(
            include_str!("../assets/help.ja.md")
                .chars()
                .filter(|c| !c.is_control()),
        );
        for value in texts.values() {
            characters.extend(value.to_string().chars().filter(|c| !c.is_control()));
        }
        // Arrows and symbols are in no font of ours (LANG-15); Japanese uses words.
        let odd: String = characters
            .iter()
            .copied()
            .filter(|c| {
                let u = *c as u32;
                !(u < 0x2500
                    || (0x3000..=0x30ff).contains(&u)
                    || (0x4e00..=0x9fff).contains(&u)
                    || (0xff00..=0xffef).contains(&u)
                    || [0x2026, 0x2014, 0x2018, 0x2019, 0x201c, 0x201d].contains(&u))
            })
            .collect();
        assert!(
            odd.is_empty(),
            "characters no font can be counted on to have: {odd:?}"
        );

        let ctx = egui::Context::default();
        let mut font = crate::fonts::TextFont::default();
        crate::fonts::apply(&ctx, &mut font, Lang::Ja).unwrap();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let probe = egui::FontId::proportional(14.0);
            if !ui.fonts_mut(|f| f.has_glyph(&probe, '日')) {
                log::warn!("no Japanese font installed: glyphs not checked");
                return;
            }
            for font in [probe, egui::FontId::monospace(14.0)] {
                let missing: String = ui.fonts_mut(|f| {
                    characters
                        .iter()
                        .copied()
                        .filter(|&c| !f.has_glyph(&font, c))
                        .collect()
                });
                assert!(missing.is_empty(), "{font:?} lacks {missing:?}");
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn system_follows_a_japanese_system_too() {
        let system = |s| LanguageChoice::System.language(s);
        for japanese in ["ja", "ja-JP", "ja_JP.UTF-8"] {
            assert_eq!(system(Some(japanese)), Lang::Ja, "{japanese}");
        }
        assert_eq!(system(Some("jv-ID")), Lang::En);
        assert_eq!(LanguageChoice::Japanese.language(Some("en-US")), Lang::Ja);
        assert_eq!(
            Lang::Ja.settings_updates_days(1),
            Lang::Ja.settings_updates_days(2).replace('2', "1")
        );
    }
}
