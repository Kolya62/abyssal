// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the layout tests of small windows need of the install
//! (`ABYSSAL_GAME_DIR`): styles, fonts, and the texts of three languages with
//! Abyssal's own.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_core::collections::HashMap;
use abyssal_font::{StyleFile, collect_fonts};
use abyssal_l10n::fluent::Localizer;
use abyssal_l10n::{TextFile, TextStore};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::{InputEvent, MouseButton, StyleRegistry, StyleSource, Ui, UiEvent, UiResources};
use abyssal_xml::Document;

/// The languages every window is tried in.
pub const LANGUAGES: [&str; 3] = ["English", "Russian", "German"];
/// The window sizes.
pub const SCREENS: [(u32, u32); 2] = [(1920, 1080), (1280, 720)];

/// The words of one language; a missing one fails the test.
pub struct Texts {
    store: TextStore,
    own: Localizer,
}

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        self.game_opt(key)
            .unwrap_or_else(|| panic!("the install has no text {key:?}"))
    }
    fn game_opt(&self, key: &str) -> Option<String> {
        self.store.get(key).map(abyssal_l10n::unescape)
    }
    fn own(&self, key: &str, args: &[(&str, &str)]) -> String {
        let text = self.own.tr_args(key, args);
        assert_ne!(text, key, "Abyssal has no text {key:?}");
        text
    }
}

/// The install's looks and words.
pub struct Game {
    resources: UiResources,
    texts: Vec<TextFile>,
}

fn doc(path: &Path) -> Document {
    Document::parse_bytes(&std::fs::read(path).expect("a file")).expect("xml")
}

impl Game {
    /// Reads them.
    pub fn load() -> Self {
        let root = std::env::var_os("ABYSSAL_GAME_DIR").map(PathBuf::from);
        let root = root.expect("ABYSSAL_GAME_DIR");
        let resolve = |p: &str| Some(root.join(p)).filter(|p| p.exists());
        let styles: Vec<Document> = [
            "Content/UI/style.xml",
            "Content/UI/Server/PlayStyles.xml",
            "Content/UI/Social/Social.xml",
        ]
        .map(|f| doc(&root.join(f)))
        .into();
        let sources: Vec<StyleSource<'_>> = styles
            .iter()
            .map(|d| StyleSource {
                root: &d.root,
                priority: 0,
                resolve: &resolve,
            })
            .collect();
        let fonts: HashMap<_, _> = collect_fonts(&[StyleFile {
            root: &styles[0].root,
            priority: 0,
            resolve: &resolve,
        }]);
        let resources = UiResources {
            styles: Arc::new(StyleRegistry::build(&sources)),
            fonts: Arc::new(fonts),
            install_root: Arc::from(root.as_path()),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        };
        let mut texts = Vec::new();
        for language in LANGUAGES {
            let folder = std::fs::read_dir(root.join("Content/Texts").join(language));
            let files = folder.expect("texts").filter_map(|e| Some(e.ok()?.path()));
            let mut files: Vec<PathBuf> = files.collect();
            files.sort();
            texts.extend(files.iter().map(|f| TextFile::from_element(&doc(f).root)));
        }
        Self { resources, texts }
    }

    /// An empty screen in one language.
    pub fn screen(&self, language: &str, size: (u32, u32)) -> (Ui, Texts) {
        let (resources, texts) = self.words(language);
        (Ui::new(resources, size).expect("ui"), texts)
    }

    /// The looks and words of one language, for what makes its own screen.
    #[allow(dead_code)] // Not every test does.
    pub fn words(&self, language: &str) -> (UiResources, Texts) {
        let mut resources = self.resources.clone();
        resources.language = language.to_owned();
        let texts = Texts {
            store: TextStore::build(self.texts.iter(), language),
            own: Localizer::new(Some(language)),
        };
        (resources, texts)
    }
}

/// Clicks the text shown last (on top) with these words and returns what came of it.
#[allow(dead_code)] // Not every test clicks.
pub fn click(ui: &mut Ui, words: &str) -> Vec<UiEvent> {
    let found = ui.text_places().into_iter().rev().find(|t| t.0 == words);
    let (_, r) = found.unwrap_or_else(|| panic!("{words:?} is not shown"));
    let at = r.center().map(|v| v as f32);
    ui.input(&InputEvent::PointerMoved(at));
    let mut out = ui.update(0.016);
    for pressed in [true, false] {
        let button = MouseButton::Left;
        ui.input(&InputEvent::Button { button, pressed });
        out.extend(ui.update(0.016));
    }
    out
}
