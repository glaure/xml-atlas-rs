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
    Fr,
    Es,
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
    French,
    Spanish,
    Japanese,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Plural {
    One,
    Many,
    Other,
}

impl Lang {
    /// A number the window writes in its own texts, with `places` after the decimal mark:
    /// a localized decimal mark (LANG-17). Line numbers and document values never come here.
    pub fn decimal(self, number: f64, places: usize) -> String {
        let text = format!("{number:.places$}");
        match self {
            Lang::En | Lang::Ja => text,
            Lang::De | Lang::Fr | Lang::Es => text.replace('.', ","),
        }
    }

    fn plural(self, count: u64) -> Plural {
        match (self, count) {
            (Lang::Fr, 0) | (Lang::Fr | Lang::Es | Lang::En | Lang::De, 1) => Plural::One,
            (Lang::Fr | Lang::Es, n) if n != 0 && n.is_multiple_of(1_000_000) => Plural::Many,
            _ => Plural::Other,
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
            LanguageChoice::French => Lang::Fr,
            LanguageChoice::Spanish => Lang::Es,
            LanguageChoice::Japanese => Lang::Ja,
            LanguageChoice::System => {
                let first = system
                    .and_then(|s| s.split(['-', '_', '.']).next())
                    .unwrap_or_default();
                if first.eq_ignore_ascii_case("de") {
                    Lang::De
                } else if first.eq_ignore_ascii_case("fr") {
                    Lang::Fr
                } else if first.eq_ignore_ascii_case("es") {
                    Lang::Es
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
                "`rows`: this language has no form `few`",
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

    #[test]
    fn french_and_spanish_counts_and_decimals() {
        use Plural::{Many, One, Other};
        for (n, fr, es) in [
            (0, One, Other),
            (1, One, One),
            (2, Other, Other),
            (1_000_000, Many, Many),
            (2_000_000, Many, Many),
            (2_000_001, Other, Other),
        ] {
            assert_eq!(Lang::Fr.plural(n), fr);
            assert_eq!(Lang::Es.plural(n), es);
        }
        for lang in [Lang::Fr, Lang::Es] {
            assert_eq!(lang.decimal(12.25, 2), "12,25");
        }
    }

    #[test]
    fn french_plural_is_wholly_english_if_many_is_missing() {
        let en = File {
            code: "en",
            source: EN,
        };
        let make = |forms| {
            generate(
                &en,
                &[File {
                    code: "fr",
                    source: forms,
                }],
            )
        };
        let missing =
            make("rows = { one = 'ligne de {name}', other = 'lignes de {name}' }").unwrap();
        assert!(missing.warnings[0].contains("rows"));
        assert!(
            missing
                .code
                .contains("Lang::En | Lang::Fr => if Lang::En.plural(count)")
        );
        let wrong = make("rows = { one = '{name}', other = '{name}', many = '{wrong}' }");
        assert!(wrong.err().unwrap().contains("its placeholders"));
        let complete = make("rows = { one = 'ligne de {name}', other = 'lignes de {name}', many = 'millions de lignes de {name}' }").unwrap();
        assert!(
            complete
                .code
                .contains("Plural::Many => format!(\"millions de lignes de {name}\")")
        );
    }

    /// LANG-6, LANG-7: System matches the primary language, independent of region.
    #[test]
    fn system_follows_supported_languages() {
        let system = |s| LanguageChoice::System.language(s);
        for german in ["de", "de-DE", "de-AT", "de_CH.UTF-8", "DE-de"] {
            assert_eq!(system(Some(german)), Lang::De, "{german}");
        }
        for (locale, lang) in [
            ("fr", Lang::Fr),
            ("FR_ca.UTF-8", Lang::Fr),
            ("es", Lang::Es),
            ("es-MX", Lang::Es),
        ] {
            assert_eq!(system(Some(locale)), lang);
        }
        for other in ["en-US", "it-IT", "den", "nds-DE", "C", ""] {
            assert_eq!(system(Some(other)), Lang::En, "{other}");
        }
        assert_eq!(system(None), Lang::En);
        assert_eq!(LanguageChoice::default(), LanguageChoice::English);
        assert_eq!(LanguageChoice::English.language(Some("de-DE")), Lang::En);
        assert_eq!(LanguageChoice::German.language(Some("en-US")), Lang::De);
        assert_eq!(LanguageChoice::French.language(Some("es-ES")), Lang::Fr);
        assert_eq!(LanguageChoice::Spanish.language(Some("fr-FR")), Lang::Es);
    }

    /// LANG-15: Latin-script translations need no system fonts.
    #[test]
    fn the_fonts_have_every_latin_character() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let mut characters = std::collections::BTreeSet::new();
            for (source, guide) in [
                (
                    include_str!("../lang/de.toml"),
                    include_str!("../assets/help.de.md"),
                ),
                (
                    include_str!("../lang/fr.toml"),
                    include_str!("../assets/help.fr.md"),
                ),
                (
                    include_str!("../lang/es.toml"),
                    include_str!("../assets/help.es.md"),
                ),
            ] {
                let texts: toml::Table = source.parse().unwrap();
                characters.extend(guide.chars().filter(|c| !c.is_control()));
                for value in texts.values() {
                    characters.extend(value.to_string().chars().filter(|c| !c.is_control()));
                }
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
        crate::fonts::apply(&ctx, &mut font, Lang::Ja, None).unwrap();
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

    /// The texts of a language's file, a plural's forms joined.
    fn texts(source: &str) -> std::collections::BTreeMap<String, String> {
        let table: toml::Table = source.parse().unwrap();
        table
            .into_iter()
            .map(|(name, value)| {
                let text = match value {
                    toml::Value::String(s) => s,
                    toml::Value::Table(forms) => forms
                        .values()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    other => panic!("{name}: {other}"),
                };
                (name, text)
            })
            .collect()
    }

    /// The words of a text in lower case. A hyphen and a key's underscore are part of one.
    fn words(text: &str) -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    /// LANG-3: a name, or an XPath function, that an English text has is in every
    /// translation of it.
    #[test]
    fn names_are_not_translated() {
        const NAMES: [&str; 12] = [
            "XML Atlas",
            "XML",
            "XPath",
            "UTF-8",
            "UTF-16",
            "Windows-1252",
            "JSON",
            "TOML",
            "MCP",
            "SVG",
            "GitHub",
            "Claude",
        ];
        let english = texts(include_str!("../lang/en.toml"));
        for source in [
            include_str!("../lang/de.toml"),
            include_str!("../lang/ja.toml"),
            include_str!("../lang/fr.toml"),
            include_str!("../lang/es.toml"),
        ] {
            let translated = texts(source);
            for (name, text) in &english {
                let Some(other) = translated.get(name) else {
                    continue;
                };
                let functions = text
                    .match_indices("()")
                    .map(|(end, _)| {
                        let start = text[..end]
                            .rfind(|c: char| !c.is_ascii_lowercase() && c != '-')
                            .map_or(0, |i| i + text[i..].chars().next().unwrap().len_utf8());
                        &text[start..end + 2]
                    })
                    .filter(|f| f.len() > 2);
                for kept in NAMES
                    .into_iter()
                    .filter(|n| text.contains(n))
                    .chain(functions)
                {
                    assert!(other.contains(kept), "{name} lacks {kept:?}: {other}");
                }
            }
        }
    }

    /// LANG-18: German never says *du*.
    #[test]
    fn german_never_says_du() {
        const DU: [&str; 18] = [
            "du", "dich", "dir", "dein", "deine", "deinen", "deinem", "deiner", "deines", "euch",
            "euer", "eure", "wähle", "klicke", "drücke", "öffne", "gib", "tippe",
        ];
        for (file, source) in [
            ("de.toml", include_str!("../lang/de.toml")),
            ("help.de.md", include_str!("../assets/help.de.md")),
        ] {
            for (number, line) in source.lines().enumerate() {
                let found = words(line).into_iter().find(|w| DU.contains(&w.as_str()));
                assert_eq!(found, None, "{file}:{}: {line}", number + 1);
            }
        }
    }

    /// LANG-18: a German text uses the glossary's word where the English one has the term.
    #[test]
    fn german_uses_the_glossarys_words() {
        // The English term as whole words, and the beginnings of German words, one of which
        // the German text has to contain. "Format" is also the German noun.
        const GLOSSARY: [(&[&str], &[&str]); 22] = [
            (&["element", "elements"], &["element"]),
            (&["attribute", "attributes"], &["attribut"]),
            (&["tree", "trees"], &["baum", "bäum"]),
            (&["grid"], &["tabelle"]),
            (&["text view"], &["textansicht"]),
            (&["diagram"], &["diagramm"]),
            (&["toolbar"], &["symbolleiste"]),
            (&["tab", "tabs"], &["tab"]),
            (&["pane", "panes"], &["bereich"]),
            (&["format", "formatted"], &["format"]),
            (&["compact", "compacted"], &["kompakt"]),
            (&["find"], &["such", "find", "fund"]),
            (&["replace", "replaced"], &["ersetz", "ersatz"]),
            (&["drill up"], &["ebene höher"]),
            (&["drill down"], &["ebene tiefer"]),
            (&["bookmark", "bookmarks"], &["lesezeichen"]),
            (&["reference", "references"], &["verweis"]),
            (&["rules file", "rules files"], &["regeldatei"]),
            (&["well-formed"], &["wohlgeformt"]),
            (&["undo"], &["rückgängig"]),
            (&["undid"], &["rückgängig"]),
            (&["redo", "redid"], &["wiederhol"]),
        ];
        // XML's character reference is a *Zeichenreferenz*, not a *Verweis*; references that
        // "find nothing" are *ohne Ziel*, which is not the command Find.
        const OTHER_SENSE: [&str; 2] = ["ill_unclosed_reference", "switch_references_hint"];
        let german = texts(include_str!("../lang/de.toml"));
        let mut wrong = Vec::new();
        for (name, text) in texts(include_str!("../lang/en.toml")) {
            if OTHER_SENSE.contains(&name.as_str()) {
                continue;
            }
            let Some(other) = german.get(&name) else {
                continue;
            };
            let english = format!(" {} ", words(&text).join(" "));
            let lower = other.to_lowercase();
            for (terms, wanted) in GLOSSARY {
                if terms.iter().any(|t| english.contains(&format!(" {t} ")))
                    && !wanted.iter().any(|w| lower.contains(w))
                {
                    wrong.push(format!("{name} lacks {wanted:?}: {text} => {other}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
