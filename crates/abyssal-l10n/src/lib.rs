// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Localization of game texts.
//! Rules: `docs/specs/texts.md`.
//!
//! Game texts are read from the install's text files (`<Text file=…/>`
//! entries), never copied into this repository. Abyssal's own strings live in
//! Fluent files in `i18n/` (used by the launcher).

pub mod fluent;
pub mod server_message;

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

/// A text among its [`Language`]'s.
#[derive(Debug, Clone, Copy)]
struct Variant {
    /// Where it stands in [`Language::all`], first and end.
    text: [u32; 2],
    is_override: bool,
    pack: u32,
}

/// The texts of one language: tens of thousands, most with one variant.
#[derive(Debug, Default)]
struct Language {
    /// One after another.
    all: String,
    variants: Vec<Variant>,
    /// By key in small letters: the first of its variants, and how many.
    keys: HashMap<Box<str>, [u32; 2]>,
}

impl Language {
    /// From files with their places in the priority order.
    fn build<'a>(files: impl IntoIterator<Item = (usize, &'a TextFile)>) -> Self {
        let mut out = Self::default();
        let mut found: Vec<(String, Variant)> = Vec::new();
        for (pack, file) in files {
            for entry in &file.entries {
                let from = out.all.len() as u32;
                out.all.push_str(&entry.text);
                let variant = Variant {
                    text: [from, out.all.len() as u32],
                    is_override: entry.is_override,
                    pack: pack as u32,
                };
                found.push((entry.key.to_lowercase(), variant));
            }
        }
        // Variants stay in the order of the files.
        found.sort_by(|a, b| a.0.cmp(&b.0));
        for of_key in found.chunk_by(|a, b| a.0 == b.0) {
            let place = [out.variants.len() as u32, of_key.len() as u32];
            out.keys.insert(of_key[0].0.as_str().into(), place);
            out.variants.extend(of_key.iter().map(|(_, v)| *v));
        }
        out.all.shrink_to_fit();
        out
    }

    /// The candidates for a key in small letters after the override rules;
    /// `None` for one that is not there.
    fn variants(&self, key: &str) -> Option<Vec<&str>> {
        let &[first, count] = self.keys.get(key)?;
        let all = &self.variants[first as usize..(first + count) as usize];
        let overrides = all.iter().filter(|v| v.is_override);
        let first_override_pack = overrides.map(|v| v.pack).min();
        let counts = |v: &&Variant| match first_override_pack {
            Some(pack) => v.is_override && v.pack == pack,
            None => true,
        };
        let text = |v: &Variant| &self.all[v.text[0] as usize..v.text[1] as usize];
        Some(all.iter().filter(counts).map(text).collect())
    }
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
    /// The selected language's name.
    language: Box<str>,
    selected: Arc<Language>,
    /// English beside another language.
    fallback: Option<Arc<Language>>,
    /// For keys with several variants: the variant long-lived texts use
    /// (index into [`Self::variants`]), picked once when the store is built.
    pinned: HashMap<Box<str>, u32>,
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
    fn new(name: &str, selected: Arc<Language>, fallback: Option<Arc<Language>>) -> Self {
        let mut out = Self {
            language: name.into(),
            selected,
            fallback,
            pinned: HashMap::default(),
        };
        // One random pick per key and language load (texts.md §3.2).
        let languages = [Some(&out.selected), out.fallback.as_ref()];
        let several = |l: &Arc<Language>| -> Vec<Box<str>> {
            let keys = l.keys.iter().filter(|(_, [_, count])| *count > 1);
            keys.map(|(k, _)| k.clone()).collect()
        };
        let mut keys: Vec<Box<str>> = languages.into_iter().flatten().flat_map(several).collect();
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            let n = out.variants(&key).len();
            if n > 1 {
                out.pinned.insert(key, fastrand::u32(..n as u32));
            }
        }
        out
    }

    fn variants(&self, key: &str) -> Vec<&str> {
        let key = lower(key);
        let fallback = || self.fallback.as_ref()?.variants(&key);
        let found = self.selected.variants(&key).or_else(fallback);
        found.unwrap_or_default()
    }
}

impl TextStore {
    /// Builds the store for `language` from text files sorted by priority:
    /// core package first, then regular packages from the top of the mod list.
    pub fn build<'a>(files: impl IntoIterator<Item = &'a TextFile>, language: &str) -> Self {
        let files: Vec<(usize, &TextFile)> = files.into_iter().enumerate().collect();
        let of = |language: &str| {
            let same = |f: &(usize, &TextFile)| f.1.language.eq_ignore_ascii_case(language);
            Arc::new(Language::build(files.iter().copied().filter(same)))
        };
        let english = language.eq_ignore_ascii_case(DEFAULT_LANGUAGE);
        let fallback = (!english).then(|| of(DEFAULT_LANGUAGE));
        Self(Arc::new(Texts::new(language, of(language), fallback)))
    }

    /// The language the texts are in, as the original names it (empty for an empty store).
    #[must_use]
    pub fn language(&self) -> &str {
        &self.0.language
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
        variants.get(n as usize).or(variants.first()).copied()
    }

    /// True if the selected language itself has `key` (no English fallback).
    pub fn has_in_selected(&self, key: &str) -> bool {
        self.0.selected.keys.contains_key(&*lower(key))
    }

    /// Every text of the selected language, one after another (what letters
    /// it needs).
    pub fn selected_texts(&self) -> &str {
        &self.0.selected.all
    }

    /// Number of distinct keys in the selected language.
    pub fn len(&self) -> usize {
        self.0.selected.keys.len()
    }

    /// True if the selected language has no keys.
    pub fn is_empty(&self) -> bool {
        self.0.selected.keys.is_empty()
    }
}

/// A [`TextFile`] made small: one language of thirteen is read, and the
/// others only wait for the player to choose them.
#[derive(Debug, Clone)]
pub struct PackedTexts {
    /// The file without its entries.
    file: TextFile,
    /// The entries, compressed.
    entries: Vec<u8>,
}

impl PackedTexts {
    /// Packs a file.
    pub fn new(file: TextFile) -> Self {
        use std::io::Write as _;
        let fast = flate2::Compression::fast();
        let mut out = flate2::write::DeflateEncoder::new(Vec::new(), fast);
        for e in &file.entries {
            for part in [&e.key, &e.text] {
                // Writing into memory does not fail.
                let _ = out.write_all(&(part.len() as u32).to_le_bytes());
                let _ = out.write_all(part.as_bytes());
            }
            let _ = out.write_all(&[u8::from(e.is_override)]);
        }
        let mut entries = out.finish().unwrap_or_default();
        entries.shrink_to_fit();
        let file = TextFile {
            entries: Vec::new(),
            ..file
        };
        Self { file, entries }
    }

    /// The file as it was.
    pub fn unpack(&self) -> TextFile {
        use std::io::Read as _;
        let mut bytes = Vec::new();
        let mut reader = flate2::read::DeflateDecoder::new(self.entries.as_slice());
        if let Err(e) = reader.read_to_end(&mut bytes) {
            tracing::error!("packed texts: {e}");
        }
        let mut rest = bytes.as_slice();
        let part = |rest: &mut &[u8]| -> Option<String> {
            let len = u32::from_le_bytes(*rest.split_off(..4)?.first_chunk()?);
            String::from_utf8(rest.split_off(..len as usize)?.to_vec()).ok()
        };
        let mut file = self.file.clone();
        while let (Some(key), Some(text)) = (part(&mut rest), part(&mut rest)) {
            let is_override = rest.split_off_first() == Some(&1);
            file.entries.push(TextEntry {
                key,
                text,
                is_override,
            });
        }
        file
    }
}

/// The text files of the enabled packages and the stores made from them.
/// Every window asks for the texts of the same language, so each language is
/// put together once.
#[derive(Debug, Default)]
pub struct TextLibrary {
    /// The files, sorted by priority ([`TextStore::build`]).
    files: Vec<PackedTexts>,
    built: Mutex<Built>,
}

/// What has been put together.
#[derive(Debug, Default)]
struct Built {
    english: Option<Arc<Language>>,
    /// By language in small letters.
    stores: BTreeMap<String, TextStore>,
}

impl TextLibrary {
    /// A library of `files`.
    pub fn new(files: Vec<PackedTexts>) -> Self {
        Self {
            files,
            built: Mutex::default(),
        }
    }

    /// The languages there are and their own names, by identifier as first
    /// written.
    pub fn languages(&self) -> Vec<(String, String)> {
        let mut out: BTreeMap<String, String> = BTreeMap::new();
        for PackedTexts { file, .. } in &self.files {
            if !out.keys().any(|k| same_letters(k, &file.language)) {
                out.insert(file.language.clone(), file.translated_name.clone());
            }
        }
        out.into_iter().collect()
    }

    fn language(&self, language: &str) -> Arc<Language> {
        let same = |f: &&PackedTexts| f.file.language.eq_ignore_ascii_case(language);
        let files = self.files.iter().enumerate();
        let files: Vec<(usize, TextFile)> = files
            .filter(|(_, f)| same(f))
            .map(|(pack, f)| (pack, f.unpack()))
            .collect();
        Arc::new(Language::build(files.iter().map(|(pack, f)| (*pack, f))))
    }

    /// The texts of a language.
    pub fn store(&self, language: &str) -> TextStore {
        // Held while a store is built, so that nobody builds it twice.
        let mut built = self.built.lock().unwrap_or_else(PoisonError::into_inner);
        let Built { english, stores } = &mut *built;
        let key = language.to_lowercase();
        let is_english = |k: &str| k.eq_ignore_ascii_case(DEFAULT_LANGUAGE);
        // One language is in use, and English beside it.
        stores.retain(|k, _| *k == key || is_english(k));
        if let Some(store) = stores.get(&key) {
            return store.clone();
        }
        let english = english.get_or_insert_with(|| self.language(DEFAULT_LANGUAGE));
        let english = Arc::clone(english);
        let texts = if is_english(language) {
            Texts::new(language, english, None)
        } else {
            Texts::new(language, self.language(language), Some(english))
        };
        let store = TextStore(Arc::new(texts));
        stores.insert(key, store.clone());
        store
    }
}

fn same_letters(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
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
        let library = TextLibrary::new(vec![PackedTexts::new(en), PackedTexts::new(ru)]);
        let (a, b) = (library.store("Russian"), library.store("russian"));
        assert!(Arc::ptr_eq(&a.0, &b.0));
        assert_eq!(a.get("Yes"), Some("Да"));
        assert_eq!(library.store("English").get("yes"), Some("Yes"));
        // English is there once.
        let english = library.store("English");
        assert!(Arc::ptr_eq(
            &english.0.selected,
            a.0.fallback.as_ref().unwrap()
        ));
        let same = |s: &str| (s.to_owned(), s.to_owned());
        assert_eq!(library.languages(), [same("English"), same("Russian")]);
    }

    #[test]
    fn packed_texts_come_back_as_they_were() {
        let f = file(
            r#"<infotexts language="Japanese" translatedname="日本語" nowhitespace="true">
                 <a>酸素\n"100"</a><B/><Override><c>x</c></Override>
               </infotexts>"#,
        );
        assert_eq!(f.entries.len(), 3);
        assert_eq!(PackedTexts::new(f.clone()).unpack(), f);
        let empty = file("<infotexts/>");
        assert_eq!(PackedTexts::new(empty.clone()).unpack(), empty);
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
