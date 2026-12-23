// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Localization of game texts.
//! Rules: `docs/specs/texts.md`.
//!
//! Game texts are read from the install's text files (`<Text file=…/>`
//! entries), never copied into this repository. Abyssal's own strings live in
//! Fluent files in `i18n/` (used by the launcher).

pub mod fluent;

use abyssal_core::collections::HashMap;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use abyssal_xml::{Element, values};

/// Language used when a key is missing in the selected language.
pub const DEFAULT_LANGUAGE: &str = "English";

/// One entry of a text file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEntry {
    /// Key as written (compared ignoring case).
    pub key: String,
    /// Text after the original's unescaping.
    pub text: String,
    /// True if the entry came from an `<Override>` element.
    pub is_override: bool,
}

/// The contents of one text file ("pack").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextFile {
    /// Language identifier (compared ignoring case), `English` if missing.
    pub language: String,
    /// Native language name; the language identifier if not given.
    pub translated_name: String,
    /// `nowhitespace` attribute (read but unused by the original).
    pub no_whitespace: bool,
    /// Entries in file order.
    pub entries: Vec<TextEntry>,
}

impl TextFile {
    /// Reads a text file from its root element. The root name is not checked;
    /// if the root is `<Override>`, every entry is an override.
    pub fn from_element(root: &Element) -> Self {
        let language = root
            .attr("language")
            .filter(|l| !l.trim().is_empty())
            .unwrap_or(DEFAULT_LANGUAGE)
            .to_owned();
        let mut entries = Vec::new();
        collect_entries(root, root.is("override"), &mut entries);
        Self {
            translated_name: root
                .attr("translatedname")
                .map_or_else(|| language.clone(), str::to_owned),
            language,
            no_whitespace: root
                .attr("nowhitespace")
                .is_some_and(|v| values::parse_bool(v).unwrap_or(false)),
            entries,
        }
    }
}

/// Adds the direct children of `parent` as entries; `<Override>` children
/// (at any depth) contribute their own children as override entries.
fn collect_entries(parent: &Element, is_override: bool, out: &mut Vec<TextEntry>) {
    for child in &parent.children {
        if child.is("override") {
            collect_entries(child, true, out);
        } else {
            out.push(TextEntry {
                key: child.name.clone(),
                text: unescape(&child.inner_text()),
                is_override,
            });
        }
    }
}

/// The original's extra unescaping, applied in this order over the whole
/// string after XML parsing: `\n` → newline, `&amp;`, `&lt;`, `&gt;`,
/// `&quot;`, `&apos;`.
pub fn unescape(text: &str) -> String {
    text.replace("\\n", "\n")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Summary of one available language.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LanguageInfo {
    /// Native name, from the first file of the language.
    pub translated_name: String,
    /// Number of text files.
    pub files: usize,
    /// Number of distinct keys.
    pub keys: usize,
}

/// Lists languages and their sizes, keyed by identifier as first written.
pub fn languages<'a>(
    files: impl IntoIterator<Item = &'a TextFile>,
) -> BTreeMap<String, LanguageInfo> {
    let mut infos: BTreeMap<String, (LanguageInfo, abyssal_core::collections::HashSet<String>)> =
        BTreeMap::new();
    let mut ids: HashMap<String, String> = HashMap::default();
    for file in files {
        let id = ids
            .entry(file.language.to_lowercase())
            .or_insert_with(|| file.language.clone())
            .clone();
        let (info, keys) = infos.entry(id).or_insert_with(|| {
            (
                LanguageInfo {
                    translated_name: file.translated_name.clone(),
                    ..LanguageInfo::default()
                },
                abyssal_core::collections::HashSet::default(),
            )
        });
        info.files += 1;
        keys.extend(file.entries.iter().map(|e| e.key.to_lowercase()));
    }
    infos
        .into_iter()
        .map(|(id, (mut info, keys))| {
            info.keys = keys.len();
            (id, info)
        })
        .collect()
}

#[derive(Debug, Clone)]
struct Variant {
    text: String,
    is_override: bool,
    pack: usize,
}

/// Texts of one language, with lookup and fallback to English.
///
/// Every entry is kept: several entries with the same key are random variants.
/// If any of them is an override, only the overrides from the first pack
/// (highest priority) that has one are used.
///
/// A copy shares the texts: a language has tens of thousands of them.
#[derive(Debug, Default, Clone)]
pub struct TextStore(Arc<Texts>);

#[derive(Debug, Default)]
struct Texts {
    selected: HashMap<String, Vec<Variant>>,
    fallback: HashMap<String, Vec<Variant>>,
    /// For keys with several variants: the variant long-lived texts use
    /// (index into [`Self::variants`]), picked once when the store is built.
    pinned: HashMap<String, usize>,
}

/// `key` in small letters; most are asked for that way.
fn lower(key: &str) -> Cow<'_, str> {
    if key.bytes().all(|b| b.is_ascii() && !b.is_ascii_uppercase()) {
        Cow::Borrowed(key)
    } else {
        Cow::Owned(key.to_lowercase())
    }
}

impl Texts {
    fn variants(&self, key: &str) -> Vec<&str> {
        let key = lower(key);
        let found = self
            .selected
            .get(&*key)
            .or_else(|| self.fallback.get(&*key));
        let Some(variants) = found else {
            return Vec::new();
        };
        let first_override_pack = variants
            .iter()
            .filter(|v| v.is_override)
            .map(|v| v.pack)
            .min();
        variants
            .iter()
            .filter(|v| match first_override_pack {
                Some(pack) => v.is_override && v.pack == pack,
                None => true,
            })
            .map(|v| v.text.as_str())
            .collect()
    }
}

impl TextStore {
    /// Builds the store for `language` from text files sorted by priority:
    /// core package first, then regular packages from the top of the mod list.
    pub fn build<'a>(files: impl IntoIterator<Item = &'a TextFile>, language: &str) -> Self {
        let mut store = Texts::default();
        for (pack, file) in files.into_iter().enumerate() {
            let target = if file.language.eq_ignore_ascii_case(language) {
                &mut store.selected
            } else if file.language.eq_ignore_ascii_case(DEFAULT_LANGUAGE) {
                &mut store.fallback
            } else {
                continue;
            };
            for entry in &file.entries {
                target
                    .entry(entry.key.to_lowercase())
                    .or_default()
                    .push(Variant {
                        text: entry.text.clone(),
                        is_override: entry.is_override,
                        pack,
                    });
            }
        }
        if language.eq_ignore_ascii_case(DEFAULT_LANGUAGE) {
            store.fallback.clear();
        }
        // One random pick per key and language load (texts.md §3.2).
        let mut keys: Vec<&String> = store.selected.keys().chain(store.fallback.keys()).collect();
        keys.sort_unstable();
        keys.dedup();
        let pinned = keys
            .into_iter()
            .filter_map(|k| {
                let n = store.variants(k).len();
                (n > 1).then(|| (k.clone(), fastrand::usize(..n)))
            })
            .collect();
        store.pinned = pinned;
        Self(Arc::new(store))
    }

    /// The candidate texts for `key` after override rules, in the selected
    /// language, else in English. Empty if neither has the key.
    pub fn variants(&self, key: &str) -> Vec<&str> {
        self.0.variants(key)
    }

    /// One text for `key`, picked at random among its variants (as the
    /// original does), or `None` if the key is missing in both languages.
    pub fn get(&self, key: &str) -> Option<&str> {
        let variants = self.variants(key);
        match variants.len() {
            0 => None,
            n => variants.get(fastrand::usize(..n)).copied(),
        }
    }

    /// The text for `key` as a long-lived text sees it (texts.md §3.2): the
    /// random pick among the variants is made once per language load, so
    /// names, descriptions and other texts that the interface resolves again
    /// every frame do not flicker between variants. `None` if the key is
    /// missing in both languages.
    pub fn get_pinned(&self, key: &str) -> Option<&str> {
        let variants = self.variants(key);
        let n = self.0.pinned.get(&*lower(key)).copied().unwrap_or(0);
        variants.get(n).or(variants.first()).copied()
    }

    /// True if the selected language itself has `key` (no English fallback).
    pub fn has_in_selected(&self, key: &str) -> bool {
        self.0.selected.contains_key(&*lower(key))
    }

    /// Number of distinct keys in the selected language.
    pub fn len(&self) -> usize {
        self.0.selected.len()
    }

    /// True if the selected language has no keys.
    pub fn is_empty(&self) -> bool {
        self.0.selected.is_empty()
    }
}

/// The text files of the enabled packages and the stores made from them.
/// Every window asks for the texts of the same language, so each language is
/// put together once.
#[derive(Debug, Default)]
pub struct TextLibrary {
    /// The files, sorted by priority ([`TextStore::build`]).
    pub files: Vec<TextFile>,
    built: Mutex<BTreeMap<String, TextStore>>,
}

impl TextLibrary {
    /// A library of `files`.
    pub fn new(files: Vec<TextFile>) -> Self {
        Self {
            files,
            built: Mutex::default(),
        }
    }

    /// The texts of a language.
    pub fn store(&self, language: &str) -> TextStore {
        // Held while a store is built, so that nobody builds it twice.
        let mut built = self.built.lock().unwrap_or_else(PoisonError::into_inner);
        let key = language.to_lowercase();
        // One language is in use, and English beside it.
        built.retain(|k, _| *k == key || k.eq_ignore_ascii_case(DEFAULT_LANGUAGE));
        let store = built
            .entry(key)
            .or_insert_with(|| TextStore::build(&self.files, language));
        store.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn file(xml: &str) -> TextFile {
        TextFile::from_element(&Document::parse(xml).unwrap().root)
    }

    #[test]
    fn reads_entries_with_inner_text_and_unescaping() {
        let f = file(
            r#"<infotexts language="Russian" translatedname="Русский">
                 <a>Line\nnext &amp;amp;lt;b&gt;</a>
                 <b>x <i>y</i> z</b>
               </infotexts>"#,
        );
        assert_eq!(f.entries[0].text, "Line\nnext <b>");
        assert_eq!(f.entries[1].text, "x y z");
        let defaults = file("<infotexts><k>v</k></infotexts>");
        assert_eq!(defaults.language, "English");
        assert_eq!(defaults.translated_name, "English");
    }

    #[test]
    fn a_library_puts_each_language_together_once() {
        let en = file(r#"<infotexts language="English"><yes>Yes</yes></infotexts>"#);
        let ru = file(r#"<infotexts language="Russian"><yes>Да</yes></infotexts>"#);
        let library = TextLibrary::new(vec![en, ru]);
        let (a, b) = (library.store("Russian"), library.store("russian"));
        assert!(Arc::ptr_eq(&a.0, &b.0));
        assert_eq!(a.get("Yes"), Some("Да"));
        assert_eq!(library.store("English").get("yes"), Some("Yes"));
    }

    #[test]
    fn falls_back_to_english() {
        let en = file(r#"<infotexts language="English"><Yes>Yes</Yes><No>No</No></infotexts>"#);
        let ru = file(r#"<infotexts language="russian"><yes>Да</yes></infotexts>"#);
        let store = TextStore::build([&en, &ru], "Russian");
        assert_eq!(store.get("YES"), Some("Да"));
        assert_eq!(store.get("no"), Some("No"));
        assert!(!store.has_in_selected("no"));
        assert_eq!(store.get("missing"), None);
    }

    #[test]
    fn duplicates_are_variants_and_overrides_win() {
        let core = file(r#"<infotexts language="English"><tip>a</tip><tip>b</tip></infotexts>"#);
        let modded = file(r#"<infotexts language="English"><tip>c</tip></infotexts>"#);
        let store = TextStore::build([&core, &modded], "English");
        assert_eq!(store.variants("tip"), ["a", "b", "c"]);

        let top = file(
            r#"<infotexts language="English"><Override><tip>top</tip></Override></infotexts>"#,
        );
        let lower = file(r#"<Override language="English"><tip>lower</tip></Override>"#);
        let store = TextStore::build([&core, &top, &lower], "English");
        assert_eq!(store.variants("tip"), ["top"]);
        assert_eq!(store.get("tip"), Some("top"));
    }

    #[test]
    fn pinned_variant_is_stable() {
        // The same key twice in one file, as vanilla Russian does with
        // `entityname.divingsuitlocker`.
        let ru = file(
            r#"<infotexts language="Russian"><name.locker>a</name.locker><Name.Locker>b</Name.Locker><one>x</one></infotexts>"#,
        );
        let store = TextStore::build([&ru], "Russian");
        let first = store.get_pinned("name.locker").unwrap();
        assert!(first == "a" || first == "b");
        for _ in 0..64 {
            assert_eq!(store.get_pinned("NAME.LOCKER"), Some(first));
        }
        assert_eq!(store.get_pinned("one"), Some("x"));
        assert_eq!(store.get_pinned("missing"), None);
        // English fallback keys are pinned too.
        let en = file(r#"<infotexts language="English"><t>1</t><t>2</t></infotexts>"#);
        let store = TextStore::build([&en, &ru], "Russian");
        let t = store.get_pinned("t").unwrap();
        assert!((0..64).all(|_| store.get_pinned("t") == Some(t)));
    }

    #[test]
    fn languages_summary() {
        let en = file(r#"<infotexts language="English"><a/><A/></infotexts>"#);
        let en2 = file(r#"<infotexts language="english"><b/></infotexts>"#);
        let langs = languages([&en, &en2]);
        assert_eq!(langs.len(), 1);
        assert_eq!(langs["English"].files, 2);
        assert_eq!(langs["English"].keys, 2);
    }
}
