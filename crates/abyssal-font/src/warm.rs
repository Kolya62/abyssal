// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Font warm-up (`docs/adr/0027-interface-hitches.md`): the faces and sizes
//! the GUI uses are rasterised on a background thread ahead of their first
//! use, so opening an interface does not stop a frame to rasterise a face
//! (a static face rasterises every glyph it has when it is opened).
//!
//! The thread rasterises exactly what opening the face on first use would
//! (static faces: every glyph, in the face's order), plus, for dynamic
//! faces, the characters of the language's texts in ascending order. The
//! atlas keeps a gap around every glyph, so where a glyph lands never
//! changes the image.

use abyssal_core::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::raster::{FontError, PreparedFont, RasterFont};
use crate::select::{FaceSpec, ResolvedFont};

/// Faces warmed up in the background, shared by every text renderer that
/// is given it.
#[derive(Debug, Default)]
pub struct FontWarmup {
    /// Finished faces. Locked once per face when it is finished and when a
    /// renderer opens a face (rare); never per glyph or per frame.
    ready: Mutex<HashMap<FaceSpec, PreparedFont>>,
    /// The faces, in warm-up order.
    order: Vec<FaceSpec>,
    /// Faces finished (ready or failed).
    finished: AtomicUsize,
}

/// Characters a dynamic face gets ahead of use at most (besides ASCII): the
/// most frequent ones of the language's texts. A CJK language's texts use
/// thousands of characters; warming all of them would fill dozens of atlas
/// pages per face.
pub const DYNAMIC_WARM_CHARS: usize = 1500;

impl FontWarmup {
    /// The faces of `fonts` (main faces and fallbacks), deduplicated, in a
    /// fixed order: sorted by file, then size.
    pub fn faces_of<'a>(fonts: impl IntoIterator<Item = &'a ResolvedFont>) -> Vec<FaceSpec> {
        let mut faces: Vec<FaceSpec> = fonts
            .into_iter()
            .flat_map(|f| [&f.main, &f.cjk, &f.japanese, &f.cyrillic])
            .flatten()
            .cloned()
            .collect();
        faces.sort_by(|a, b| (&a.file, a.px, a.dynamic).cmp(&(&b.file, b.px, b.dynamic)));
        faces.dedup();
        faces
    }

    /// The characters dynamic faces get ahead of use: printable ASCII and
    /// the [`DYNAMIC_WARM_CHARS`] most frequent printable characters of
    /// `texts` (and their upper case), ascending, without repeats.
    pub fn charset<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<char> {
        let mut counts: HashMap<char, u64> = HashMap::default();
        for t in texts {
            for c in t.chars().filter(|c| !c.is_control() && !c.is_ascii()) {
                *counts.entry(c).or_default() += 1;
            }
        }
        let mut ranked: Vec<(char, u64)> = counts.into_iter().collect();
        // Ties by character, so the set never depends on hash order.
        ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        ranked.truncate(DYNAMIC_WARM_CHARS);
        let mut chars: Vec<char> = (' '..='~').collect();
        chars.extend(ranked.into_iter().map(|(c, _)| c));
        let upper: Vec<char> = chars.iter().flat_map(|c| c.to_uppercase()).collect();
        chars.extend(upper);
        chars.sort_unstable();
        chars.dedup();
        chars
    }

    /// Starts warming `faces` on a background thread; dynamic faces get
    /// `chars`. Returns at once.
    pub fn start(faces: Vec<FaceSpec>, chars: Vec<char>) -> Arc<Self> {
        let warmup = Arc::new(Self {
            ready: Mutex::new(HashMap::default()),
            order: faces,
            finished: AtomicUsize::new(0),
        });
        let shared = Arc::clone(&warmup);
        let spawned = std::thread::Builder::new()
            .name("font warm-up".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let library = match freetype::Library::init() {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::warn!("font warm-up: FreeType: {e}");
                        return;
                    }
                };
                let mut done = 0;
                for spec in &shared.order {
                    // Nobody else holds the warm-up any more: stop.
                    if Arc::strong_count(&shared) == 1 {
                        return;
                    }
                    match prepare(&library, spec, &chars) {
                        Ok(p) => {
                            if let Ok(mut ready) = shared.ready.lock() {
                                ready.insert(spec.clone(), p);
                                done += 1;
                            }
                        }
                        Err(e) => tracing::warn!("font warm-up {}: {e}", spec.file.display()),
                    }
                    shared.finished.fetch_add(1, Ordering::Release);
                }
                tracing::info!(
                    "font warm-up: {done} faces in {:.0} ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            });
        if let Err(e) = spawned {
            tracing::warn!("font warm-up thread: {e}");
        }
        warmup
    }

    /// The faces this warm-up covers, in order.
    pub fn faces(&self) -> &[FaceSpec] {
        &self.order
    }

    /// Takes the prepared face for `spec`, once it is ready. Whoever draws
    /// with it keeps it, so there is only one copy of its pages.
    pub fn take(&self, spec: &FaceSpec) -> Option<PreparedFont> {
        self.ready.lock().ok()?.remove(spec)
    }

    /// No prepared face waits to be taken.
    pub fn all_taken(&self) -> bool {
        self.ready.lock().is_ok_and(|ready| ready.is_empty())
    }

    /// True once every face is ready (or failed).
    pub fn is_done(&self) -> bool {
        self.finished.load(Ordering::Acquire) >= self.order.len()
    }

    /// Waits until every face is ready (tests and measurements).
    pub fn wait(&self) {
        while !self.is_done() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

/// Rasterises one face as opening it on first use would, plus `chars` for a
/// dynamic face.
pub fn prepare(
    library: &freetype::Library,
    spec: &FaceSpec,
    chars: &[char],
) -> Result<PreparedFont, FontError> {
    let mut font = RasterFont::open(library, spec)?;
    if spec.dynamic {
        font.warm(chars)?;
    }
    Ok(font.prepared())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_charset_covers_the_language_texts_and_ascii() {
        let texts = ["Реактор включён", "Насос: 100%", "ёлка"];
        let chars = FontWarmup::charset(texts);
        for t in texts {
            for c in t.chars() {
                assert!(chars.contains(&c), "{c:?} missing");
                for u in c.to_uppercase() {
                    assert!(chars.contains(&u), "upper case of {c:?} missing");
                }
            }
        }
        assert!((' '..='~').all(|c| chars.contains(&c)), "ASCII");
        let mut sorted = chars.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(chars, sorted, "ascending, no repeats");
    }

    #[test]
    fn a_large_charset_keeps_the_most_frequent_characters() {
        // More distinct characters than the cap; the frequent ones stay.
        let rare: String = (0x4E00..0x4E00 + 2 * DYNAMIC_WARM_CHARS as u32)
            .filter_map(char::from_u32)
            .collect();
        let frequent = "漢字".repeat(50);
        let chars = FontWarmup::charset([rare.as_str(), frequent.as_str()]);
        assert!(chars.contains(&'漢') && chars.contains(&'字'));
        let non_ascii = chars.iter().filter(|c| !c.is_ascii()).count();
        assert!(non_ascii <= DYNAMIC_WARM_CHARS, "{non_ascii}");
        assert_eq!(
            chars,
            FontWarmup::charset([frequent.as_str(), rare.as_str()]),
            "independent of text order"
        );
    }

    #[test]
    fn faces_are_deduplicated_in_a_fixed_order() {
        let spec = |f: &str, px| FaceSpec {
            file: f.into(),
            px,
            dynamic: false,
            icons: None,
        };
        let a = ResolvedFont {
            main: Some(spec("b.ttf", 14)),
            claims: Default::default(),
            force_uppercase: false,
            cjk: Some(spec("cjk.otf", 14)),
            japanese: None,
            cyrillic: None,
        };
        let b = ResolvedFont {
            main: Some(spec("a.ttf", 20)),
            cjk: Some(spec("cjk.otf", 14)),
            ..a.clone()
        };
        let faces = FontWarmup::faces_of([&a, &b]);
        assert_eq!(
            faces,
            vec![spec("a.ttf", 20), spec("b.ttf", 14), spec("cjk.otf", 14)]
        );
        assert_eq!(faces, FontWarmup::faces_of([&b, &a]));
    }

    /// A warmed-up face is the face a first use opens: same glyphs, same
    /// atlas pixels (static faces), and every glyph of the language's texts.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn a_warmed_face_matches_a_first_use_and_covers_the_texts() {
        let root = std::path::PathBuf::from(
            std::env::var_os("ABYSSAL_GAME_DIR").expect("set ABYSSAL_GAME_DIR"),
        );
        let spec = FaceSpec {
            file: root.join("Content/Fonts/Exo2-SemiBold.otf"),
            px: 17,
            dynamic: false,
            icons: None,
        };
        let library = freetype::Library::init().expect("freetype");
        let first_use = RasterFont::open(&library, &spec).expect("open");
        let warmup = FontWarmup::start(vec![spec.clone()], FontWarmup::charset(["Привет"]));
        warmup.wait();
        let prepared = warmup.take(&spec).expect("warmed");
        assert!(warmup.take(&spec).is_none(), "one copy");
        for c in "Реактор: ВКЛ 0123 abc".chars() {
            assert!(prepared.knows(c), "{c:?}");
        }
        let warmed = RasterFont::from_prepared(&library, prepared).expect("adopt");
        assert_eq!(warmed.pages.len(), first_use.pages.len());
        for (a, b) in warmed.pages.iter().zip(&first_use.pages) {
            assert!(a.rgba() == b.rgba(), "identical atlas pages");
        }
        let dynamic = FaceSpec {
            file: root.join("Content/Fonts/NotoSans/NotoSansCJKsc-Medium.otf"),
            px: 14,
            dynamic: true,
            icons: None,
        };
        let p = prepare(&library, &dynamic, &FontWarmup::charset(["漢字テスト"])).expect("cjk");
        for c in "漢字テストAz".chars() {
            assert!(p.knows(c), "{c:?}");
        }
    }
}
