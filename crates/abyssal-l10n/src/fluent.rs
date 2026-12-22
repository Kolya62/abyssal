// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Abyssal's own strings (launcher, new settings, errors) from the Fluent
//! files in `i18n/`, embedded at build time. English is the fallback.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use unic_langid::LanguageIdentifier;

include!(concat!(env!("OUT_DIR"), "/i18n_data.rs"));

/// Code of the source language.
pub const SOURCE_CODE: &str = "en";

/// A supported UI language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Language {
    /// BCP 47 code (`"ru"`, `"zh-Hans"`).
    pub code: &'static str,
    /// The original game's identifier (`"Russian"`).
    pub original: &'static str,
    /// Name of the language in itself (`"Русский"`).
    pub native: &'static str,
}

/// All supported languages, English first.
pub fn languages() -> impl Iterator<Item = Language> {
    LANGUAGES
        .iter()
        .map(|(code, original, native, _)| Language {
            code,
            original,
            native,
        })
}

/// Finds a language by the original's identifier (ignoring case).
pub fn by_original(identifier: &str) -> Option<Language> {
    languages().find(|l| l.original.eq_ignore_ascii_case(identifier.trim()))
}

/// Maps a BCP 47 locale (`ru-RU`, `zh-Hant-TW`, `es-MX`, `pt_BR.UTF-8`) to a
/// supported language; `None` if the language is not one of ours.
pub fn from_locale(locale: &str) -> Option<Language> {
    let tag = locale
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .replace('_', "-")
        .to_ascii_lowercase();
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    let has = |s: &str| rest.contains(&s);
    let original = match primary {
        "en" => "English",
        "ru" => "Russian",
        "de" => "German",
        "fr" => "French",
        "pl" => "Polish",
        "tr" => "Turkish",
        "ja" => "Japanese",
        "ko" => "Korean",
        "pt" => "Brazilian Portuguese",
        "zh" if has("hant") || has("tw") || has("hk") || has("mo") => "Traditional Chinese",
        "zh" => "Simplified Chinese",
        "es" if rest.is_empty() || has("es") => "Castilian Spanish",
        "es" => "Latinamerican Spanish",
        _ => return None,
    };
    by_original(original)
}

/// The operating system's language if it is one of ours (`None`: the
/// first-launch language picker asks, `loading-screen.md` §7).
pub fn detected_system_language() -> Option<Language> {
    sys_locale::get_locales().find_map(|l| from_locale(&l))
}

/// The language of the operating system, or English if it is not supported.
pub fn system_language() -> Language {
    detected_system_language()
        .or_else(|| by_original("English"))
        .unwrap_or(Language {
            code: SOURCE_CODE,
            original: "English",
            native: "English",
        })
}

/// The language to use: the user's explicit choice (the original's
/// identifier) if it is supported, otherwise the system language.
pub fn effective_language(choice: Option<&str>) -> Language {
    choice.and_then(by_original).unwrap_or_else(system_language)
}

/// Translates message ids for one language, falling back to English.
pub struct Localizer {
    language: Language,
    bundles: Vec<FluentBundle<FluentResource>>,
}

impl std::fmt::Debug for Localizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Localizer")
            .field("language", &self.language)
            .finish_non_exhaustive()
    }
}

impl Localizer {
    /// Creates a localizer for the user's choice (the original's identifier,
    /// from the settings); `None` or an unknown language means the system
    /// language, and English if that is not supported.
    pub fn new(choice: Option<&str>) -> Self {
        let language = effective_language(choice);
        let mut bundles = vec![bundle(language.code)];
        if language.code != SOURCE_CODE {
            bundles.push(bundle(SOURCE_CODE));
        }
        Self { language, bundles }
    }

    /// The selected language.
    pub fn language(&self) -> Language {
        self.language
    }

    /// The text for `id`, or the id itself if no language has it.
    pub fn tr(&self, id: &str) -> String {
        self.format(id, None)
    }

    /// The text for `id` with arguments (`{ $name }` placeables).
    pub fn tr_args(&self, id: &str, args: &[(&str, &str)]) -> String {
        let mut fluent_args = FluentArgs::new();
        for (name, value) in args {
            fluent_args.set(*name, *value);
        }
        self.format(id, Some(&fluent_args))
    }

    fn format(&self, id: &str, args: Option<&FluentArgs<'_>>) -> String {
        for bundle in &self.bundles {
            if let Some(pattern) = bundle.get_message(id).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                let text = bundle.format_pattern(pattern, args, &mut errors);
                if !errors.is_empty() {
                    tracing::warn!("fluent message {id}: {errors:?}");
                }
                return text.into_owned();
            }
        }
        id.to_owned()
    }
}

/// Builds the bundle for one language code from the embedded sources.
fn bundle(code: &str) -> FluentBundle<FluentResource> {
    let langid: LanguageIdentifier = code.parse().unwrap_or_default();
    let mut bundle = FluentBundle::new(vec![langid]);
    // Unicode isolation marks show up as boxes in some fonts; our strings are
    // all left-to-right.
    bundle.set_use_isolating(false);
    let sources = LANGUAGES
        .iter()
        .find(|l| l.0 == code)
        .map_or(&[][..], |l| l.3);
    for source in sources {
        match FluentResource::try_new((*source).to_owned()) {
            Ok(resource) => {
                if let Err(errors) = bundle.add_resource(resource) {
                    tracing::warn!("fluent ({code}): {errors:?}");
                }
            }
            Err((resource, errors)) => {
                tracing::warn!("fluent syntax ({code}): {errors:?}");
                let _ = bundle.add_resource(resource);
            }
        }
    }
    bundle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_13_languages_are_embedded() {
        assert_eq!(languages().count(), 13);
        assert_eq!(by_original("russian").map(|l| l.native), Some("Русский"));
    }

    #[test]
    fn maps_locales() {
        let map = |l: &str| from_locale(l).map(|x| x.original);
        assert_eq!(map("ru-RU"), Some("Russian"));
        assert_eq!(map("ru_RU.UTF-8"), Some("Russian"));
        assert_eq!(map("zh-CN"), Some("Simplified Chinese"));
        assert_eq!(map("zh-Hant-TW"), Some("Traditional Chinese"));
        assert_eq!(map("zh-HK"), Some("Traditional Chinese"));
        assert_eq!(map("es-ES"), Some("Castilian Spanish"));
        assert_eq!(map("es"), Some("Castilian Spanish"));
        assert_eq!(map("es-MX"), Some("Latinamerican Spanish"));
        assert_eq!(map("pt-PT"), Some("Brazilian Portuguese"));
        assert_eq!(
            map("uk-UA"),
            None,
            "unsupported: caller falls back to English"
        );
        assert_eq!(effective_language(Some("German")).original, "German");
        assert_eq!(
            effective_language(Some("Klingon")).original,
            system_language().original
        );
    }

    #[test]
    fn translates_with_fallback() {
        let ru = Localizer::new(Some("Russian"));
        assert_eq!(ru.tr("install-not-found"), "Установка игры не найдена");
        assert_eq!(ru.tr("no-such-message"), "no-such-message");
        let unknown = Localizer::new(Some("Klingon"));
        assert_eq!(unknown.language(), system_language());
    }
    /// Every source of every language parses, and every message of the
    /// English console file formats in every language without errors
    /// (`debug-console.md` §16 item 10a).
    #[test]
    fn every_source_parses_and_console_messages_format() {
        for (code, _, _, sources) in LANGUAGES {
            for source in *sources {
                assert!(
                    FluentResource::try_new((*source).to_owned()).is_ok(),
                    "syntax error in a {code} file"
                );
            }
        }
        let english = LANGUAGES
            .iter()
            .find(|l| l.0 == SOURCE_CODE)
            .map(|l| l.3)
            .unwrap_or_default();
        let console = english
            .iter()
            .find(|s| s.contains("console-unknown-command"))
            .expect("en console.ftl");
        let ids: Vec<&str> = console
            .lines()
            .filter_map(|l| l.split_once(" = ").map(|(id, _)| id.trim()))
            .filter(|id| id.starts_with("console-"))
            .collect();
        assert!(ids.len() > 80, "{}", ids.len());
        let args = [
            ("line", "x"),
            ("name", "x"),
            ("command", "x"),
            ("text", "x"),
            ("max", "2"),
            ("item", "x"),
            ("args", "x"),
            ("value", "x"),
            ("default", "x"),
            ("location", "x"),
            ("paused", "true"),
            ("feature", "x"),
            ("on", "false"),
            ("key", "x"),
            ("existing", "x"),
            ("count", "1"),
            ("tags", "x"),
            ("links", "x"),
            ("error", "x"),
            ("path", "x"),
            ("fps", "1"),
            ("avg", "1"),
            ("set", "x"),
            ("percent", "1"),
            ("rate", "60"),
            ("amount", "1"),
            ("codec", "x"),
            ("frame", "1"),
            ("hull", "1"),
            ("prefab", "x"),
            ("pump", "1"),
            ("reason", "x"),
            ("talent", "x"),
        ];
        for lang in languages() {
            let l = Localizer::new(Some(lang.original));
            // Only this language's bundle: a missing message falls back.
            let own = &l.bundles[0];
            for id in &ids {
                let message = own.get_message(id);
                assert!(message.is_some(), "{id} missing in {}", lang.code);
                let text = l.tr_args(id, &args);
                assert!(
                    !text.contains('{') && !text.is_empty(),
                    "{id} ({}): {text}",
                    lang.code
                );
            }
        }
    }
}
