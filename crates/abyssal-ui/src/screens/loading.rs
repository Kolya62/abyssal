// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The full-screen loading screen: background, vignette, film grain,
//! status line with the percentage, loading tip, MapHUD decorations, the
//! random readout, the first-launch language picker and the close rule.
//! No intro videos (user decision, §10).
//! Rules: docs/specs/loading-screen.md.

use std::path::Path;
use std::sync::Arc;

use abyssal_core::perlin::noise01;
use abyssal_font::{FaceSpec, LineAlign, ResolvedFont, TextRenderer};

use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};

/// The fixed tick (s).
pub const STEP: f64 = 1.0 / 60.0;
/// Tip colour of a plain tip (§6.3).
pub const TIP_COLOR: Color = Color::rgba(228, 217, 167, 255);
/// The in-game state while loading: no percentage (§3.2).
pub const NO_PERCENTAGE: f32 = -1.0;
/// Startup milestones after content loading (§3.1).
pub const MILESTONES: [f32; 6] = [75.0, 80.0, 85.0, 90.0, 95.0, 100.0];

/// Hard-coded install files (§4.1, §5).
pub mod files {
    /// Default background.
    pub const BACKGROUND: &str = "Content/Map/LocationPortraits/MainMenu1.png";
    /// Vignette.
    pub const VIGNETTE: &str = "Content/UI/MainMenuVignette.png";
    /// Film grain.
    pub const NOISE: &str = "Content/UI/noise.png";
    /// Decorative sprite sheets.
    pub const MAP_HUD: &str = "Content/Map/MapHUD.png";
    /// The picker's cursor.
    pub const CURSOR: &str = "Content/UI/cursor.png";
    /// Picker font.
    pub const PICKER_FONT: &str = "Content/Fonts/NotoSans/NotoSans-Bold.ttf";
    /// Picker font for names with CJK characters.
    pub const PICKER_CJK_FONT: &str = "Content/Fonts/NotoSans/NotoSansCJKsc-Bold.otf";
}

// ---- progress (§3.1) ------------------------------------------------------

/// Maps per-package file progress to the startup percentage 1…70
/// (`// Matches original behaviour: startup percentage mapping`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StartupProgress {
    /// Enabled regular packages.
    pub regular: usize,
}

impl StartupProgress {
    /// N = 1 + regular packages.
    fn n(&self) -> f32 {
        1.0 + self.regular as f32
    }

    /// The core package's range of p.
    pub fn core_range(&self) -> (f32, f32) {
        (0.01, 0.01 + 0.99 / self.n())
    }

    /// The range of the `k`-th regular package to load (they load in
    /// reverse list order: `k` = 0 is the bottom of the mod list).
    pub fn regular_range(&self, k: usize) -> (f32, f32) {
        let start = self.core_range().1;
        let share = (1.0 - start) / self.regular.max(1) as f32;
        (start + share * k as f32, start + share * (k + 1) as f32)
    }

    /// Progress of one package after loading its file with index `i`
    /// (0-based) of `n` listed files: i / n (§3.1).
    pub fn file_fraction(i: usize, n: usize) -> f32 {
        if n == 0 { 1.0 } else { i as f32 / n as f32 }
    }

    /// The displayed state for overall progress p ∈ [0, 1].
    pub fn state(p: f32) -> f32 {
        1.0 + 69.0 * p
    }
}

/// The status line (§3.3): upper-cased, culture-invariant.
pub fn status_text(state: f32, loading: &str, press_any_key: &str) -> String {
    let text = if state >= 100.0 {
        press_any_key.to_owned()
    } else if state >= 0.0 {
        // Half away from zero, no group separator below 1000.
        format!("{loading} {} %", state.round() as i64)
    } else {
        loading.to_owned()
    };
    text.to_uppercase()
}

// ---- lifecycle (§2) --------------------------------------------------------

/// Tick pacing while the screen is open (§2.1): each tick resets the
/// accumulator and subtracts a step, so ticks need two steps of real time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LoadingClock {
    acc: f64,
    /// Total game time (s), advanced by one step per tick.
    pub total: f64,
}

impl LoadingClock {
    /// Advances by a frame of `dt` seconds; true if a tick ran (at most
    /// one per frame).
    pub fn frame(&mut self, dt: f64) -> bool {
        self.acc += dt.max(0.0);
        if self.acc >= STEP {
            self.acc = -STEP;
            self.total += STEP;
            true
        } else {
            false
        }
    }
}

/// Input seen by the close rule in a tick (§2.4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CloseInput {
    /// Any keyboard key is held (modifiers included).
    pub key_held: bool,
    /// The primary button was released this tick.
    pub clicked: bool,
    /// The window has focus.
    pub focused: bool,
}

/// Does the screen close this tick? (§2.4; the caller also keeps it open
/// while intro videos are active, `video-playback.md` §7.2.)
pub fn should_close(state: f32, wait_for_key: bool, input: CloseInput) -> bool {
    state >= 100.0 && (!wait_for_key || ((input.key_held || input.clicked) && input.focused))
}

// ---- background choice (§4.2) ---------------------------------------------

/// A location type as the background choice sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct PortraitSource<P> {
    /// `UsePortraitInRandomLoadingScreens` (default true).
    pub use_in_random: bool,
    /// Portraits.
    pub portraits: Vec<P>,
}

/// Picks the background of an in-game load: a random eligible location
/// type's portrait, overridden by the first mission with portraits;
/// `None` = the default image. `int(max)` is the unsynced `Int(max)`.
pub fn choose_background<P: Clone>(
    types: &[PortraitSource<P>],
    missions: &[Vec<P>],
    int: &mut dyn FnMut(i32) -> i32,
) -> Option<P> {
    let eligible: Vec<&PortraitSource<P>> = types.iter().filter(|t| t.use_in_random).collect();
    let mut chosen = None;
    if !eligible.is_empty() {
        let t = eligible[int(eligible.len() as i32).max(0) as usize % eligible.len()];
        let r = int(i32::MAX).max(0) as usize;
        if !t.portraits.is_empty() {
            chosen = Some(t.portraits[r % t.portraits.len()].clone());
        }
    }
    if let Some(m) = missions.iter().find(|m| !m.is_empty()) {
        let r = int(i32::MAX).max(0) as usize;
        chosen = Some(m[r % m.len()].clone());
    }
    chosen
}

// ---- decorations (§5.3–§5.4) ----------------------------------------------

/// A sprite sheet region of `MapHUD.png`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sheet {
    /// Source rectangle (x, y, w, h).
    pub source: [u32; 4],
    /// Columns.
    pub columns: u32,
    /// Rows.
    pub rows: u32,
}

/// The map decoration.
pub const MAP_SHEET: Sheet = Sheet {
    source: [0, 0, 2048, 640],
    columns: 6,
    rows: 5,
};
/// The graph decoration.
pub const GRAPH_SHEET: Sheet = Sheet {
    source: [1025, 1259, 1024, 732],
    columns: 4,
    rows: 10,
};

impl Sheet {
    /// Cell size (integer division).
    pub fn cell(&self) -> [u32; 2] {
        [self.source[2] / self.columns, self.source[3] / self.rows]
    }

    /// Frame for decoration noise `d`: trunc(frames × d), clamped.
    pub fn frame(&self, d: f64) -> u32 {
        let frames = self.columns * self.rows;
        ((f64::from(frames) * d).max(0.0) as u32).min(frames - 1)
    }

    /// Source rectangle of a frame (row-major).
    pub fn cell_rect(&self, frame: u32) -> [f32; 4] {
        let [w, h] = self.cell();
        let col = frame % self.columns;
        let row = frame / self.columns;
        [
            (self.source[0] + col * w) as f32,
            (self.source[1] + row * h) as f32,
            w as f32,
            h as f32,
        ]
    }
}

/// The decoration noise for total time `t` seconds.
pub fn decoration_noise(t: f64) -> f64 {
    noise01(t * 0.25, t * 0.5, 0.0)
}

/// The map quad at screen (w, h): top-right of the cell at (0.99 W, 0.01 H).
pub fn map_quad(w: f32, h: f32) -> [f32; 4] {
    let s = h / 1080.0;
    let [cw, ch] = MAP_SHEET.cell();
    let (cw, ch) = (cw as f32 * s, ch as f32 * s);
    [0.99 * w - cw, 0.01 * h, cw, ch]
}

/// The graph quad: origin (0, 128) — the map's cell height, an original
/// quirk (§5.3) — at (0.001 W, Y₂).
pub fn graph_quad(w: f32, h: f32, y2: f32) -> [f32; 4] {
    let s = h / 1080.0;
    let [cw, ch] = GRAPH_SHEET.cell();
    [0.001 * w, y2 - 128.0 * s, cw as f32 * s, ch as f32 * s]
}

/// Flips a source rectangle (texture coordinates only).
fn flip(src: [f32; 4], horizontal: bool, vertical: bool) -> [f32; 4] {
    let [mut x, mut y, mut w, mut h] = src;
    if horizontal {
        x += w;
        w = -w;
    }
    if vertical {
        y += h;
        h = -h;
    }
    [x, y, w, h]
}

/// The readout's next text (§5.4). `int(max)` is the unsynced `Int(max)`;
/// with no fixed strings the band shows random characters (ADR 0018).
pub fn readout_step(
    d: f64,
    current: &str,
    strings: &[String],
    int: &mut dyn FnMut(i32) -> i32,
) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let seed = |int: &mut dyn FnMut(i32) -> i32| -> String {
        (0..9)
            .map(|_| CHARS[(int(62).clamp(0, 61)) as usize] as char)
            .collect()
    };
    if d < 0.2 {
        if strings.is_empty() {
            seed(int)
        } else {
            strings[int(strings.len() as i32).max(0) as usize % strings.len()].clone()
        }
    } else if d < 0.3 {
        seed(int)
    } else if d < 0.5 {
        (0..4)
            .map(|_| format!("{:02}", int(100).clamp(0, 99)))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        current.to_owned()
    }
}

// ---- language picker (§7) --------------------------------------------------

/// The picker's entries: English first, then by identifier (ordinal).
pub fn picker_order(mut languages: Vec<(String, String)>) -> Vec<(String, String)> {
    languages.sort_by(|a, b| {
        (a.0 != "English")
            .cmp(&(b.0 != "English"))
            .then_with(|| a.0.cmp(&b.0))
    });
    languages
}

/// Top-left of entry `i` of `count` at screen (w, h).
pub fn picker_position(i: usize, count: usize, w: f32, h: f32) -> [f32; 2] {
    let step = 0.5 * h / count.max(1) as f32;
    [(0.05 * w).trunc(), (0.3 * h).trunc() + step * i as f32]
}

/// Picker font size: trunc(30 × H / 1080).
pub fn picker_font_px(h: f32) -> u32 {
    ((30.0 * h / 1080.0).trunc() as u32).max(1)
}

/// Strictly inside a box (exclusive edges).
pub fn strictly_inside(p: [f32; 2], origin: [f32; 2], size: [f32; 2]) -> bool {
    p[0] > origin[0] && p[1] > origin[1] && p[0] < origin[0] + size[0] && p[1] < origin[1] + size[1]
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c as u32,
            0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
    })
}

/// A hard-coded font file at a pixel size, used for every string.
fn file_font(root: &Path, file: &str, px: u32) -> ResolvedFont {
    let face = FaceSpec {
        file: root.join(file),
        px,
        dynamic: true,
        icons: None,
    };
    ResolvedFont {
        main: Some(face),
        claims: abyssal_font::Categories {
            cjk: true,
            japanese: true,
            cyrillic: true,
        },
        force_uppercase: false,
        cjk: None,
        japanese: None,
        cyrillic: None,
    }
}

// ---- the screen ------------------------------------------------------------

/// The language picker's state.
#[derive(Debug, Clone)]
struct Picker {
    entries: Vec<(String, String)>,
    boxes: Vec<[f32; 4]>,
}

/// Screen-space input for the picker and the close rule.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PointerState {
    /// Mouse position.
    pub mouse: [f32; 2],
    /// Primary button released this tick.
    pub clicked: bool,
}

/// The loading screen.
pub struct LoadingScreen {
    /// −1 (no percentage), 0…100.
    pub state: f32,
    /// Wait for a key at 100 % (§1).
    pub wait_for_key: bool,
    /// Game clock while open.
    pub clock: LoadingClock,
    root: Arc<Path>,
    size: (u32, u32),
    background: Option<(Arc<Path>, [f32; 2])>,
    vignette: Option<(Arc<Path>, [f32; 2])>,
    noise: Option<Arc<Path>>,
    map_hud: Option<Arc<Path>>,
    cursor: Option<(Arc<Path>, [f32; 2])>,
    large: Option<Arc<ResolvedFont>>,
    font: Option<Arc<ResolvedFont>>,
    loading_text: String,
    press_text: String,
    tip: Option<String>,
    readout: String,
    readout_strings: Vec<String>,
    picker: Option<Picker>,
    text: Option<TextRenderer>,
    rng: fastrand::Rng,
    /// Test hook: a fixed grain offset instead of a random one per frame.
    pub fixed_grain_offset: Option<[f32; 2]>,
    /// Test hook: freeze the total time.
    pub frozen_time: Option<f64>,
}

impl std::fmt::Debug for LoadingScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadingScreen")
            .field("state", &self.state)
            .field("tip", &self.tip)
            .finish_non_exhaustive()
    }
}

/// Size of an image file (header only), as floats.
fn image_size(path: &Path) -> Option<[f32; 2]> {
    image::image_dimensions(path)
        .ok()
        .map(|(w, h)| [w as f32, h as f32])
}

impl LoadingScreen {
    /// The startup screen: default background, waiting for a key. A
    /// missing image is reported once and skipped (§12).
    pub fn new(install_root: &Path, size: (u32, u32)) -> Self {
        let resolver = abyssal_platform::CaseInsensitiveResolver::new();
        let find = |rel: &str| -> Option<Arc<Path>> {
            let found = resolver.resolve(&install_root.join(rel)).map(|r| r.path);
            if found.is_none() {
                tracing::error!("loading screen: {rel} not found");
            }
            found.map(Arc::from)
        };
        let sized = |p: Option<Arc<Path>>| p.and_then(|p| image_size(&p).map(|s| (p, s)));
        let text = TextRenderer::new()
            .map_err(|e| tracing::warn!("loading screen text: {e}"))
            .ok();
        Self {
            state: 0.0,
            wait_for_key: true,
            clock: LoadingClock::default(),
            root: Arc::from(install_root),
            size,
            background: sized(find(files::BACKGROUND)),
            vignette: sized(find(files::VIGNETTE)),
            noise: find(files::NOISE),
            map_hud: find(files::MAP_HUD),
            cursor: sized(find(files::CURSOR)),
            large: None,
            font: None,
            loading_text: String::new(),
            press_text: String::new(),
            tip: None,
            readout: String::new(),
            readout_strings: Vec::new(),
            picker: None,
            text,
            rng: fastrand::Rng::new(),
            fixed_grain_offset: None,
            frozen_time: None,
        }
    }

    /// The window size changed.
    pub fn resize(&mut self, size: (u32, u32)) {
        self.size = size;
        if let Some(p) = &self.picker {
            let entries = p.entries.clone();
            self.show_picker(entries);
        }
    }

    /// Fonts became available (the first UI style loaded).
    pub fn set_fonts(&mut self, large: Option<Arc<ResolvedFont>>, font: Option<Arc<ResolvedFont>>) {
        self.large = large;
        self.font = font;
    }

    /// The status texts `loading` and `pressanykey` (empty if missing).
    pub fn set_status_texts(&mut self, loading: &str, press_any_key: &str) {
        self.loading_text = loading.to_owned();
        self.press_text = press_any_key.to_owned();
    }

    /// Offers tip variants; the first non-empty pick is frozen for this
    /// opening (§6.2).
    pub fn offer_tips(&mut self, variants: &[String]) {
        if self.tip.as_deref().is_some_and(|t| !t.is_empty()) || variants.is_empty() {
            return;
        }
        let pick = &variants[self.rng.usize(..variants.len())];
        if !pick.is_empty() {
            self.tip = Some(pick.clone());
        }
    }

    /// Re-picks the tip (a language was chosen in the picker).
    pub fn repick_tip(&mut self, variants: &[String]) {
        self.tip = None;
        self.offer_tips(variants);
    }

    /// The tip shown, if any.
    pub fn tip(&self) -> Option<&str> {
        self.tip.as_deref()
    }

    /// The readout's fixed strings (from the installed assembly, ADR 0018).
    pub fn set_readout_strings(&mut self, strings: Vec<String>) {
        self.readout_strings = strings;
    }

    /// Opens for an in-game load (§2.3): no percentage, a new tip and
    /// background.
    pub fn open_for_round(&mut self, wait_for_key: bool, background: Option<&Path>) {
        self.wait_for_key = wait_for_key;
        self.state = NO_PERCENTAGE;
        self.tip = None;
        self.background = match background {
            Some(p) => image_size(p).map(|s| (Arc::from(p), s)),
            None => self.background.take(),
        };
    }

    /// Shows the language picker with (identifier, translated name)
    /// entries.
    pub fn show_picker(&mut self, entries: Vec<(String, String)>) {
        let entries = picker_order(entries);
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let px = picker_font_px(h);
        let mut boxes = Vec::new();
        for (i, (_, name)) in entries.iter().enumerate() {
            let pos = picker_position(i, entries.len(), w, h);
            let font = self.picker_font(name, px);
            let size = self
                .text
                .as_mut()
                .and_then(|t| t.measure(&font, name).ok())
                .map_or([0.0; 2], |(w, h)| [w, h]);
            boxes.push([pos[0], pos[1], size[0], size[1]]);
        }
        self.picker = Some(Picker { entries, boxes });
    }

    /// Is the picker shown?
    pub fn picker_shown(&self) -> bool {
        self.picker.is_some()
    }

    fn picker_font(&self, name: &str, px: u32) -> ResolvedFont {
        let file = if has_cjk(name) {
            files::PICKER_CJK_FONT
        } else {
            files::PICKER_FONT
        };
        file_font(&self.root, file, px)
    }

    /// Picker input: a click on a hovered entry picks its language and
    /// closes the picker.
    pub fn picker_click(&mut self, pointer: PointerState) -> Option<String> {
        let picker = self.picker.as_ref()?;
        if !pointer.clicked {
            return None;
        }
        let i = picker
            .boxes
            .iter()
            .position(|b| strictly_inside(pointer.mouse, [b[0], b[1]], [b[2], b[3]]))?;
        let id = picker.entries[i].0.clone();
        self.picker = None;
        Some(id)
    }

    fn time(&self) -> f64 {
        self.frozen_time.unwrap_or(self.clock.total)
    }

    /// Draws a frame (§11) with the mouse at `mouse` (picker hover and
    /// cursor).
    pub fn draw(&mut self, list: &mut UiDrawList, mouse: [f32; 2]) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let t = self.time();
        list.clear = [0.0, 0.0, 0.0, 1.0];
        // Batch A: background, vignette, grain, texts or picker.
        let vignette_w = self
            .vignette
            .as_ref()
            .map_or(0.0, |(_, s)| s[0] * (w / s[0]).min(h / s[1]));
        if let Some((tex, [sw, sh])) = &self.background {
            let area_x = (vignette_w / 2.0).trunc();
            let area = [area_x, 0.0, w - area_x, h];
            let scale = (area[2] / sw).max(area[3] / sh) * 1.1;
            let pad = [sw * scale - area[2], sh * scale - area[3]];
            let tt = 0.02 * t;
            let nx = noise01(tt, tt, 0.0) as f32;
            let ny = noise01(tt, tt, 0.5) as f32;
            let c = [
                area[0] + area[2] / 2.0 + (nx - 0.5) * pad[0],
                area[1] + area[3] / 2.0 + (ny - 0.5) * pad[1],
            ];
            let (dw, dh) = (sw * scale, sh * scale);
            list.quad(
                TextureKey::File(tex.clone()),
                [c[0] - dw / 2.0, c[1] - dh / 2.0, dw, dh],
                None,
                [1.0; 4],
            );
        }
        if let Some((tex, s)) = &self.vignette {
            let scale = (w / s[0]).min(h / s[1]);
            list.quad(
                TextureKey::File(tex.clone()),
                [0.0, 0.0, s[0] * scale, s[1] * scale],
                None,
                [1.0; 4],
            );
        }
        self.draw_grain(list, t, w, h);
        let mut y2 = (0.75 * h).trunc();
        if let Some(picker) = self.picker.clone() {
            let px = picker_font_px(h);
            for ((_, name), b) in picker.entries.iter().zip(&picker.boxes) {
                let hovered = strictly_inside(mouse, [b[0], b[1]], [b[2], b[3]]);
                let f = if hovered { 1.0 } else { 0.6 };
                list.text(
                    Arc::new(self.picker_font(name, px)),
                    name.clone(),
                    [b[0], b[1]],
                    [f; 4],
                );
            }
        } else {
            y2 = self.draw_texts(list, w, h);
        }
        // The picker's own cursor (§7).
        if self.picker.is_some()
            && let Some((tex, s)) = &self.cursor
        {
            list.quad(
                TextureKey::File(tex.clone()),
                [mouse[0], mouse[1], s[0] * 0.5, s[1] * 0.5],
                None,
                [1.0; 4],
            );
        }
        // Batch B: additive decorations and the readout.
        let d = decoration_noise(t);
        list.additive(true);
        if let Some(tex) = &self.map_hud {
            if self.picker.is_none() {
                let src = flip(GRAPH_SHEET.cell_rect(GRAPH_SHEET.frame(d)), false, true);
                list.quad(
                    TextureKey::File(tex.clone()),
                    graph_quad(w, h, y2),
                    Some(src),
                    [1.0; 4],
                );
            }
            let src = flip(MAP_SHEET.cell_rect(MAP_SHEET.frame(d)), true, true);
            list.quad(
                TextureKey::File(tex.clone()),
                map_quad(w, h),
                Some(src),
                [1.0; 4],
            );
        }
        let mut int = |max: i32| self.rng.i32(0..max.max(1));
        self.readout = readout_step(d, &self.readout, &self.readout_strings, &mut int);
        if let Some(large) = &self.large
            && !self.readout.is_empty()
        {
            let f = (1.0 - d) as f32;
            list.cmds.push(DrawCmd::Text {
                font: Arc::clone(large),
                text: self.readout.clone(),
                origin: [0.95 * w, 0.06 * h],
                color: [f; 4],
                scale: 1.0,
                align: LineAlign::Right,
                colors: None,
            });
        }
        list.additive(false);
    }

    fn draw_grain(&mut self, list: &mut UiDrawList, t: f64, w: f32, h: f32) {
        let Some(tex) = &self.noise else { return };
        let tt = t * 0.02;
        let strength = noise01(tt, tt, 0.0) as f32;
        let scale = noise01(5.0 * tt, 2.0 * tt, 0.0) as f32 * 4.0;
        let offset = self
            .fixed_grain_offset
            .unwrap_or_else(|| [self.rng.f32() * 512.0, self.rng.f32() * 512.0]);
        let period = 512.0 * scale;
        if period < 1.0 {
            return;
        }
        let f = strength * 0.1;
        // Tiles start where (pixel + offset) is a multiple of the period.
        let start = [-(offset[0] % period), -(offset[1] % period)];
        let mut y = start[1];
        while y < h {
            let mut x = start[0];
            while x < w {
                list.quad(
                    TextureKey::File(tex.clone()),
                    [x, y, period, period],
                    None,
                    [f; 4],
                );
                x += period;
            }
            y += period;
        }
    }

    /// Status line and tip; returns Y₂ (the tip's start y).
    fn draw_texts(&mut self, list: &mut UiDrawList, w: f32, h: f32) -> f32 {
        let x = (0.05 * w).trunc();
        let mut y2 = (0.75 * h).trunc();
        if let Some(large) = self.large.clone() {
            let status = status_text(self.state, &self.loading_text, &self.press_text);
            let height = self
                .text
                .as_mut()
                .and_then(|t| t.measure(&large, &status).ok())
                .map_or(0.0, |(_, h)| h);
            list.text(large, status, [x, y2], [1.0; 4]);
            y2 += 1.2 * height;
        }
        let Some(font) = self.font.clone() else {
            return y2;
        };
        let Some(tip) = self.tip.clone().filter(|t| !t.is_empty()) else {
            return y2;
        };
        let rich = tip.contains('‖');
        let plain = if rich {
            crate::text::parse_rich(&tip).0
        } else {
            tip.clone()
        };
        let Some(text) = self.text.as_mut() else {
            return y2;
        };
        let spacing = text.measure(&font, &plain).map_or(0.0, |(_, h)| h);
        let wrapped = text
            .wrap(&font, &plain, 0.3 * w)
            .unwrap_or_else(|_| plain.clone());
        let color = if rich { Color::WHITE } else { TIP_COLOR }.to_f32();
        for (i, line) in wrapped.split('\n').enumerate() {
            let y = (y2 + i as f32 * spacing).trunc();
            list.text(Arc::clone(&font), line.to_owned(), [x, y], color);
        }
        y2
    }
}

#[cfg(test)]
mod tests;
