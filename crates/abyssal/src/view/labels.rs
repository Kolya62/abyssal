// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! World-space text of `ItemLabel` items (signs, text displays): the
//! displayed text through localisation, the text block laid out in the
//! item's rect, scrolling, and the glyph quads drawn with the item (lit and
//! hidden like any item sprite). Glyphs are rasterised on the client thread
//! into atlas pages that the renderer uploads as generated textures.
//!
//! Rules: `docs/specs/misc-item-components.md` §6.1 (data), §6.2 (the
//! text and colour follow the simulation's label, changed by signals),
//! §6.3 (displayed text), §6.4 (layout and drawing), §6.5 (scrolling).

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_font::{FaceSpec, GlyphSource, LineAlign, ResolvedFont, TextRenderer};
use abyssal_l10n::TextStore;
use abyssal_render::world::WorldSprite;
use abyssal_render::world::characters::{CharacterSprite, GeneratedTexture};
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::{EntityId, EntityKind, Rect, Simulation, World};
use abyssal_xml::Element;

use super::items::{ItemFrame, area::Area};

/// Matches original behaviour: the nominal em of label text (px), the
/// real scale clamp, the minimum rect width for text writes and the depth
/// offset in front of the item's sprite (§6.4, §8).
const BASE_TEXT_SIZE: f32 = 12.0;
const SCALE_MIN: f32 = 0.1;
const SCALE_MAX: f32 = 10.0;
const MIN_WRITE_WIDTH: i32 = 5;
const DEPTH_OFFSET: f32 = 0.0001;

/// The texts that are replaced by game state (§6.3).
const SPECIAL_TAGS: [&str; 3] = [
    "[CurrentLocationName]",
    "[CurrentBiomeName]",
    "[CurrentSubName]",
];

/// The data of one `ItemLabel` (§6.1).
#[derive(Debug, Clone, PartialEq)]
pub struct LabelDef {
    /// `Text`.
    pub text: String,
    /// `IgnoreLocalization`.
    pub ignore_localization: bool,
    /// `TextColor`.
    pub color: [u8; 4],
    /// `TextScale` as stored.
    pub text_scale: f32,
    /// `Padding`: left, top, right, bottom (px before the item scale).
    pub padding: [f32; 4],
    /// `Scrollable`.
    pub scrollable: bool,
    /// `ScrollSpeed` (px/s).
    pub scroll_speed: f32,
}

impl LabelDef {
    /// Instance attributes over the prefab element's, over the defaults.
    pub fn read(instance: Option<&Element>, prefab: &Element) -> Self {
        let get = |name: &str| {
            instance
                .and_then(|e| e.attr(name))
                .or_else(|| prefab.attr(name))
        };
        let f = |name: &str, default: f32| {
            get(name)
                .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
                .unwrap_or(default)
        };
        let b = |name: &str, default: bool| {
            get(name).map_or(default, abyssal_xml::values::parse_serialized_bool)
        };
        Self {
            text: get("text").unwrap_or_default().to_owned(),
            ignore_localization: b("ignorelocalization", false),
            color: get("textcolor").map_or([0, 0, 0, 255], |v| {
                abyssal_xml::color::parse_color_or_white(v)
            }),
            text_scale: f("textscale", 1.0),
            padding: get("padding").map_or([0.0; 4], vec4),
            scrollable: b("scrollable", false),
            scroll_speed: f("scrollspeed", 20.0),
        }
    }

    /// The real text scale: `TextScale` × 12 ÷ font size, clamped (§6.4).
    pub fn real_scale(&self, font_px: f32) -> f32 {
        (self.text_scale * BASE_TEXT_SIZE / font_px.max(1.0)).clamp(SCALE_MIN, SCALE_MAX)
    }
}

fn vec4(value: &str) -> [f32; 4] {
    let parts: Vec<f32> = value
        .split(',')
        .map(|c| abyssal_xml::values::parse_f32(c.trim()).unwrap_or(0.0))
        .collect();
    match parts.as_slice() {
        [x, y, z] => [*x, *y, *z, 0.0],
        [x, y, z, w, ..] => [*x, *y, *z, *w],
        _ => [0.0; 4],
    }
}

/// The displayed text (§6.3): special tags from game state, else the text
/// itself when localisation is ignored, else the localised text of the tag
/// equal to the text, falling back to the text.
pub fn displayed(
    def: &LabelDef,
    lookup: &dyn Fn(&str) -> Option<String>,
    special: &dyn Fn(&str) -> String,
) -> String {
    if SPECIAL_TAGS.contains(&def.text.as_str()) {
        return special(&def.text);
    }
    if def.ignore_localization {
        return def.text.clone();
    }
    lookup(&def.text).unwrap_or_else(|| def.text.clone())
}

/// The text block of a label: the item rect with scaled padding and the
/// real text scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LabelBox {
    /// Rect width and height (world units).
    pub size: [f32; 2],
    /// Padding × item scale: left, top, right, bottom.
    pub padding: [f32; 4],
    /// Real text scale.
    pub scale: f32,
}

impl LabelBox {
    /// Width inside the padding (≥ 0).
    pub fn inner_width(&self) -> f32 {
        (self.size[0] - self.padding[0] - self.padding[2]).max(0.0)
    }

    fn inner_height(&self) -> f32 {
        (self.size[1] - self.padding[1] - self.padding[3]).max(0.0)
    }
}

/// A laid-out text: the string, its origin in the block (x, top; Y down)
/// and the per-line alignment around the origin's x.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The text as drawn (wrapped).
    pub text: String,
    /// Origin (block-local, Y down).
    pub origin: [f32; 2],
    /// Line alignment.
    pub align: LineAlign,
}

/// Lays out a label's text (§6.4): not scrollable → wrapped to the inner
/// width and centred; scrollable → one line, left-aligned, vertically
/// centred, shifted by `shift` (scroll offset + padding). No rounding to
/// whole pixels.
pub fn place(
    b: &LabelBox,
    text: &str,
    scrollable: bool,
    shift: f32,
    font: &mut dyn GlyphSource,
) -> Placed {
    let k = b.scale;
    let text = if scrollable || b.inner_width() <= 0.0 {
        text.to_owned()
    } else {
        abyssal_font::wrap(text, b.inner_width() / k, font)
    };
    let measured = if text.is_empty() {
        abyssal_font::measure(" ", font)
    } else {
        abyssal_font::measure(&text, font)
    };
    let y = b.padding[1] + b.inner_height() / 2.0 - measured.1 * k / 2.0;
    if scrollable {
        Placed {
            text,
            origin: [b.padding[0] + shift, y],
            align: LineAlign::Left,
        }
    } else {
        Placed {
            text,
            origin: [b.padding[0] + b.inner_width() / 2.0, y],
            align: LineAlign::Center,
        }
    }
}

/// Scrolling state of a label (§6.5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scroll {
    /// Scrolling text: leading spaces + displayed text (empty: no
    /// scrolling).
    chars: Vec<char>,
    /// Width of each character × the real scale.
    widths: Vec<f32>,
    /// Widest character (the scroll padding).
    pub padding: f32,
    /// Scroll offset (≤ 0).
    pub offset: f32,
    /// First visible character.
    pub index: usize,
    /// Area width.
    area: f32,
    /// The visible text.
    pub visible: String,
}

impl Scroll {
    /// Preparation: no scrolling when the text fits, else the scrolling
    /// text with ceil(area ÷ space width) leading spaces; the index is
    /// clamped to the displayed text's length.
    pub fn prepare(&mut self, text: &str, area: f32, scale: f32, font: &mut dyn GlyphSource) {
        let width = abyssal_font::measure(text, font).0 * scale;
        self.area = area;
        if width < area {
            self.chars.clear();
            self.widths.clear();
            self.padding = 0.0;
            self.offset = 0.0;
            self.index = 0;
            self.visible = text.to_owned();
            return;
        }
        let space = font.advance(' ') * scale;
        let lead = if space > 0.0 {
            (area / space).ceil() as usize
        } else {
            0
        };
        self.chars = std::iter::repeat_n(' ', lead).chain(text.chars()).collect();
        self.widths = self
            .chars
            .iter()
            .map(|&c| font.advance(c) * scale)
            .collect();
        self.padding = self.widths.iter().copied().fold(0.0, f32::max);
        self.index = self.index.min(text.chars().count());
        self.rebuild();
    }

    /// One update: the offset moves left by `dt × speed`, then the visible
    /// part is rebuilt.
    pub fn update(&mut self, dt: f32, speed: f32) {
        if self.chars.is_empty() {
            return;
        }
        self.offset -= dt * speed;
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let n = self.chars.len();
        if n == 0 {
            return;
        }
        if self.index >= n {
            self.index = 0;
        }
        if self.offset < -self.widths[self.index] {
            // The overshoot is dropped.
            self.index += 1;
            self.offset = 0.0;
            if self.index >= n {
                self.index = 0;
            }
        }
        let mut acc = 0.0;
        let mut visible = String::new();
        for k in 0..n {
            let i = (self.index + k) % n;
            let w = self.widths[i];
            if self.offset + acc + w + self.padding >= self.area {
                break;
            }
            acc += w;
            visible.push(self.chars[i]);
        }
        self.visible = visible;
    }

    /// The x shift of the drawn text: offset + padding while scrolling.
    pub fn shift(&self) -> f32 {
        if self.chars.is_empty() {
            0.0
        } else {
            self.offset + self.padding
        }
    }
}

/// One label in the world.
#[derive(Debug, Clone)]
struct Label {
    id: EntityId,
    sub: usize,
    rect: Rect,
    scale: f32,
    depth: f32,
    def: LabelDef,
    text: String,
    scroll: Scroll,
    prepared: bool,
    /// It stays where it was loaded.
    fixed: bool,
    /// The simulation label's version this text was made from.
    version: u64,
}

/// A glyph atlas page as a generated texture.
#[derive(Debug, Clone)]
struct Page {
    key: Arc<Path>,
    version: u64,
    rgba: Arc<Vec<u8>>,
}

/// The labels' sprites as last drawn.
#[derive(Debug)]
struct DrawnLabels {
    back: Vec<CharacterSprite>,
    front: Vec<CharacterSprite>,
    /// The textures the sprites' numbers mean.
    keys: Vec<Arc<Path>>,
    textures: Vec<GeneratedTexture>,
    /// Where the submarines were then.
    sub_offsets: Vec<[f32; 2]>,
    /// The labels near this were drawn; `None`: all.
    area: Option<Area>,
}

/// The labels of the view.
pub struct LabelViews {
    labels: Vec<Label>,
    font: Option<ResolvedFont>,
    text: Option<TextRenderer>,
    pages: HashMap<(FaceSpec, usize), Page>,
    /// Submarine positions at load.
    sub_positions: Vec<[f32; 2]>,
    /// This frame's submarine offsets (`WorldFrame::sub_offsets`).
    sub_offsets: Vec<[f32; 2]>,
    /// What the frame shows (left, top, width, height, drawn frame).
    view: Option<[f32; 4]>,
    /// The labels as last drawn, for the other frames of the tick.
    drawn: Option<DrawnLabels>,
    /// Submarine names (`[CurrentSubName]`).
    sub_names: Vec<String>,
    /// The game texts, for texts set at runtime (§6.3).
    texts: Option<TextStore>,
}

impl std::fmt::Debug for LabelViews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LabelViews")
            .field("labels", &self.labels.len())
            .finish_non_exhaustive()
    }
}

impl LabelViews {
    /// The labels of the loaded world with their displayed texts; `font`
    /// is the resolved `UnscaledSmallFont`.
    pub fn new(
        world: &World,
        prefabs: &MapPrefabs,
        texts: &TextStore,
        font: Option<ResolvedFont>,
    ) -> Self {
        let mut labels = Vec::new();
        for (sub_index, sub) in world.submarines.iter().enumerate() {
            for e in &sub.entities {
                let EntityKind::Item(item) = &e.kind else {
                    continue;
                };
                if !e.visible() {
                    continue;
                }
                let Some(prefab) = prefabs.items.get(item.prefab) else {
                    continue;
                };
                let Some(k) = prefab
                    .components
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case("itemlabel"))
                else {
                    continue;
                };
                let instance = item.components.get(k).and_then(Option::as_ref);
                let def = LabelDef::read(instance, &prefab.components[k].element);
                // A text write is ignored on rects narrower than 5 px.
                let text = if e.rect.w < MIN_WRITE_WIDTH {
                    String::new()
                } else {
                    displayed(
                        &def,
                        &|tag| texts.get(tag).map(abyssal_l10n::unescape),
                        &|tag| match tag {
                            "[CurrentSubName]" => sub.name.clone(),
                            // No level or location in the view.
                            _ => String::new(),
                        },
                    )
                };
                let depth = e
                    .sprite_depth
                    .or(prefab.sprite.as_ref().map(|s| s.depth))
                    .unwrap_or(0.5)
                    - DEPTH_OFFSET;
                labels.push(Label {
                    id: e.id,
                    sub: sub_index,
                    rect: e.rect,
                    scale: e.scale,
                    depth,
                    def,
                    text,
                    scroll: Scroll::default(),
                    prepared: false,
                    fixed: false,
                    version: 0,
                });
            }
        }
        let text = match TextRenderer::new() {
            Ok(t) => Some(t),
            Err(e) => {
                tracing::warn!("label text: {e}");
                None
            }
        };
        Self {
            labels,
            font,
            text,
            pages: HashMap::default(),
            sub_positions: world.submarines.iter().map(|s| s.position).collect(),
            sub_offsets: Vec::new(),
            view: None,
            drawn: None,
            sub_names: world.submarines.iter().map(|s| s.name.clone()).collect(),
            texts: None,
        }
    }

    /// Keeps the game texts for texts that signals set later (§6.2–§6.3).
    pub fn with_texts(mut self, texts: TextStore) -> Self {
        self.texts = Some(texts);
        self
    }

    /// Takes the simulation's text and colour of every label whose version
    /// changed (`set_text` / `set_text_color`, §6.2) and rebuilds its
    /// displayed text.
    pub fn sync(&mut self, sim: &Simulation) {
        for i in 0..self.labels.len() {
            let Some(state) = sim.item_label(self.labels[i].id) else {
                continue;
            };
            if state.version == self.labels[i].version {
                continue;
            }
            let sub_name = self
                .sub_names
                .get(self.labels[i].sub)
                .cloned()
                .unwrap_or_default();
            let texts = self.texts.as_ref();
            let l = &mut self.labels[i];
            l.version = state.version;
            l.def.color = state.color;
            if l.def.text != state.text {
                l.def.text = state.text;
                l.text = if l.rect.w < MIN_WRITE_WIDTH {
                    String::new()
                } else {
                    displayed(
                        &l.def,
                        &|tag| texts.and_then(|t| t.get(tag)).map(abyssal_l10n::unescape),
                        &|tag| match tag {
                            "[CurrentSubName]" => sub_name.clone(),
                            _ => String::new(),
                        },
                    )
                };
                l.scroll = Scroll::default();
                l.prepared = false;
            }
        }
    }

    fn font_px(&self, text: &str) -> Option<(FaceSpec, f32)> {
        let spec = self.font.as_ref()?.face_for(text)?.clone();
        let px = spec.px as f32;
        Some((spec, px))
    }

    /// What the next frames show (left, top, width, height, drawn frame).
    pub fn set_view(&mut self, view: [f32; 4]) {
        self.view = Some(view);
    }

    /// Draws each submarine's labels where that sub is drawn this frame
    /// (`offsets[k]`: how far sub `k` is drawn from where it was loaded).
    pub fn set_sub_offsets(&mut self, offsets: &[[f32; 2]]) {
        self.sub_offsets = offsets.to_vec();
    }

    /// One update of the scrolling labels (§6.5, Items stage).
    pub fn tick(&mut self, dt: f32) {
        for i in 0..self.labels.len() {
            if !self.labels[i].def.scrollable || self.labels[i].text.is_empty() {
                continue;
            }
            if !self.labels[i].prepared {
                self.prepare(i);
            }
            let l = &mut self.labels[i];
            l.scroll.update(dt, l.def.scroll_speed);
        }
    }

    fn prepare(&mut self, i: usize) {
        let Some(font) = self.font.clone() else {
            return;
        };
        let shown = TextRenderer::prepare(&font, &self.labels[i].text);
        let Some((spec, px)) = self.font_px(&shown) else {
            return;
        };
        let Some(renderer) = self.text.as_mut() else {
            return;
        };
        let Ok(face) = renderer.face(&spec) else {
            return;
        };
        let l = &mut self.labels[i];
        let b = label_box(l, px);
        l.scroll.prepare(&shown, b.inner_width(), b.scale, face);
        l.prepared = true;
    }

    /// Makes the sprites of the labels near the view, if they are not still
    /// right from the last frame. Asks nobody but the simulation, so that it
    /// can run beside the items (ADR 0031).
    pub fn prepare_frame(&mut self, sim: &Simulation, fresh: bool) {
        // The labels change with the ticks and move with the submarines.
        let right = self.drawn.as_ref().is_some_and(|d| {
            let near = |a: Area| self.view.is_some_and(|v| a.covers(v));
            !fresh && d.sub_offsets == self.sub_offsets && d.area.is_none_or(near)
        });
        if right {
            return;
        }
        let mut own = ItemFrame::default();
        let mut keys: Vec<Arc<Path>> = Vec::new();
        let textures = self.draw_all(sim, &mut own, &mut |p| {
            let known = keys.iter().position(|k| **k == *p);
            known.unwrap_or_else(|| {
                keys.push(Arc::from(p));
                keys.len() - 1
            }) as u32
        });
        self.drawn = Some(DrawnLabels {
            back: own.back,
            front: own.front,
            keys,
            textures,
            sub_offsets: self.sub_offsets.clone(),
            area: self.view.map(Area::around),
        });
    }

    /// Adds the prepared labels to the item frame (`register` gives frame
    /// texture ids) and returns the generated atlas textures they use.
    pub fn add_to(
        &self,
        frame: &mut ItemFrame,
        register: &mut dyn FnMut(&Path) -> u32,
    ) -> Vec<GeneratedTexture> {
        let Some(drawn) = &self.drawn else {
            return Vec::new();
        };
        let ids: Vec<u32> = drawn.keys.iter().map(|k| register(k)).collect();
        let placed = |s: &CharacterSprite| CharacterSprite {
            texture: ids[s.texture as usize],
            ..*s
        };
        // The back joins the characters, and all of it is sorted then.
        frame.back.extend(drawn.back.iter().map(placed));
        if !drawn.front.is_empty() {
            frame.front.extend(drawn.front.iter().map(placed));
            frame.front.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        }
        drawn.textures.clone()
    }

    /// Where a submarine is drawn.
    fn sub_place(&self, sub: usize) -> [f32; 2] {
        let p = self.sub_positions.get(sub).copied().unwrap_or([0.0; 2]);
        let o = self.sub_offsets.get(sub).copied().unwrap_or([0.0; 2]);
        [p[0] + o[0], p[1] + o[1]]
    }

    fn draw_all(
        &mut self,
        sim: &Simulation,
        frame: &mut ItemFrame,
        register: &mut dyn FnMut(&Path) -> u32,
    ) -> Vec<GeneratedTexture> {
        self.sync(sim);
        let Some(font) = self.font.clone() else {
            return Vec::new();
        };
        let mut used: Vec<(FaceSpec, usize)> = Vec::new();
        let area = self.view.map(Area::around);
        for i in 0..self.labels.len() {
            if self.labels[i].text.is_empty() {
                continue;
            }
            // Most are on walls and stay where they are.
            if let (Some(area), true) = (area, self.labels[i].fixed) {
                let l = &self.labels[i];
                let (o, c) = (self.sub_place(l.sub), l.rect.center());
                let size = (l.rect.w.abs() + l.rect.h.abs()) as f32;
                if !area.meets([o[0] + c[0], o[1] + c[1]], size) {
                    continue;
                }
            }
            // Drawn with the item only, never inside an inventory.
            let Some(st) = sim.item_draw_state(self.labels[i].id) else {
                continue;
            };
            self.labels[i].fixed = !st.has_body && st.sub == self.labels[i].sub;
            if st.place != ItemPlace::Free || (st.has_body && st.body.is_none()) {
                continue;
            }
            if self.labels[i].def.scrollable && !self.labels[i].prepared {
                self.prepare(i);
            }
            let origin = self.sub_place(st.sub);
            let l = &self.labels[i];
            let centre = match &st.body {
                Some(b) => [origin[0] + b.position[0], origin[1] + b.position[1]],
                None => {
                    let c = l.rect.center();
                    [origin[0] + c[0], origin[1] + c[1]]
                }
            };
            let shown = if l.def.scrollable {
                TextRenderer::prepare(&font, &l.scroll.visible)
            } else {
                TextRenderer::prepare(&font, &l.text)
            };
            if shown.trim().is_empty() {
                continue;
            }
            let Some((spec, px)) = self.font_px(&shown) else {
                continue;
            };
            let Some(renderer) = self.text.as_mut() else {
                return Vec::new();
            };
            let Ok(face) = renderer.face(&spec) else {
                continue;
            };
            let b = label_box(l, px);
            let placed = place(&b, &shown, l.def.scrollable, l.scroll.shift(), face);
            let top_left = [
                centre[0] - l.rect.w as f32 / 2.0,
                centre[1] + l.rect.h as f32 / 2.0,
            ];
            let color = l.def.color.map(|c| f32::from(c) / 255.0);
            let glyphs = abyssal_font::layout_aligned(&placed.text, face, placed.align);
            let baseline = face.baseline() as f32;
            let line_height = face.line_height();
            let mut quads = Vec::new();
            for g in glyphs {
                let Ok(Some(info)) = face.glyph(g.c) else {
                    continue;
                };
                if info.rect[2] == 0 || info.rect[3] == 0 {
                    continue;
                }
                let [x, y, w, h] = info.rect.map(|v| v as f32);
                let k = b.scale;
                quads.push((
                    info.page,
                    WorldSprite {
                        pivot: top_left,
                        offset: [
                            placed.origin[0] + (g.x + info.left as f32) * k,
                            placed.origin[1]
                                + (g.line as f32 * line_height * k).ceil()
                                + (baseline - info.top as f32) * k,
                        ],
                        size: [w * k, h * k],
                        rotation: 0.0,
                        light: 0.0,
                        body: 0.0,
                        pad: [0.0; 3],
                        src: [x, y, w, h],
                        color,
                    },
                ));
            }
            let depth = l.depth;
            for (page, sprite) in quads {
                let key = (spec.clone(), page);
                if !used.contains(&key) {
                    used.push(key.clone());
                }
                let path = page_key(&spec, page);
                let texture = register(&path);
                let list = if depth > 0.5 {
                    &mut frame.back
                } else {
                    &mut frame.front
                };
                list.push(CharacterSprite {
                    texture,
                    mask: None,
                    depth,
                    sprite,
                });
            }
        }
        self.sync_pages(&used)
    }

    /// Copies changed atlas pages and returns the used ones.
    fn sync_pages(&mut self, used: &[(FaceSpec, usize)]) -> Vec<GeneratedTexture> {
        let Some(renderer) = self.text.as_mut() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (spec, page) in used {
            let Ok(face) = renderer.face(spec) else {
                continue;
            };
            let Some(p) = face.pages.get_mut(*page) else {
                continue;
            };
            let entry = self
                .pages
                .entry((spec.clone(), *page))
                .or_insert_with(|| Page {
                    key: Arc::from(page_key(spec, *page).as_path()),
                    version: 0,
                    rgba: Arc::new(Vec::new()),
                });
            if p.take_dirty() || entry.rgba.is_empty() {
                entry.rgba = Arc::new(p.rgba());
                entry.version += 1;
            }
            let side = ((entry.rgba.len() / 4) as f64).sqrt() as u32;
            out.push(GeneratedTexture {
                key: Arc::clone(&entry.key),
                size: [side, side],
                rgba: Arc::clone(&entry.rgba),
                version: entry.version,
            });
        }
        out
    }
}

/// The block of a label at font size `px`.
fn label_box(l: &Label, px: f32) -> LabelBox {
    LabelBox {
        size: [l.rect.w as f32, l.rect.h as f32],
        padding: l.def.padding.map(|p| p * l.scale),
        scale: l.def.real_scale(px),
    }
}

/// The frame texture key of an atlas page (not a real file).
fn page_key(spec: &FaceSpec, page: usize) -> PathBuf {
    let name = spec
        .file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    PathBuf::from(format!(
        "<generated>/label-glyphs/{name}-{}px-{page}",
        spec.px
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every glyph 6 px wide, lines 10 px.
    struct Fixed;

    impl GlyphSource for Fixed {
        fn advance(&mut self, _: char) -> f32 {
            6.0
        }
        fn line_height(&self) -> f32 {
            10.0
        }
    }

    fn parse(xml: &str) -> Element {
        abyssal_xml::Document::parse(xml).expect("xml").root
    }

    #[test]
    fn instance_values_win_over_the_prefab() {
        let prefab =
            parse(r#"<ItemLabel scrollable="true" padding="10,5,10,12" textcolor="1,1,1,1"/>"#);
        let d = LabelDef::read(None, &prefab);
        assert!(d.scrollable);
        assert_eq!(d.padding, [10.0, 5.0, 10.0, 12.0]);
        assert_eq!(d.color, [255; 4]);
        assert_eq!(d.scroll_speed, 20.0);
        let inst = parse(
            r#"<ItemLabel Text="label.ballast" TextScale="0.79999995" TextColor="0,0,0,255" Scrollable="False"/>"#,
        );
        let d = LabelDef::read(Some(&inst), &prefab);
        assert_eq!(d.text, "label.ballast");
        assert!(!d.scrollable);
        assert_eq!(d.color, [0, 0, 0, 255]);
        // Defaults: black text, scale 1, no padding.
        let d = LabelDef::read(None, &parse("<ItemLabel/>"));
        assert_eq!(d.color, [0, 0, 0, 255]);
        assert_eq!((d.text_scale, d.padding), (1.0, [0.0; 4]));
    }

    #[test]
    fn real_scale_is_a_12_px_em_clamped() {
        let mut d = LabelDef::read(None, &parse("<ItemLabel/>"));
        assert!((d.real_scale(24.0) - 0.5).abs() < 1e-6);
        d.text_scale = 0.8;
        assert!((d.real_scale(24.0) - 0.4).abs() < 1e-6);
        d.text_scale = 1000.0;
        assert_eq!(d.real_scale(24.0), 10.0);
        d.text_scale = 0.0;
        assert_eq!(d.real_scale(24.0), 0.1);
    }

    #[test]
    fn displayed_text_localises_tags_and_falls_back() {
        let lookup = |t: &str| (t == "label.ballast").then(|| "Ballast".to_owned());
        let special = |t: &str| format!("<{t}>");
        let mut d = LabelDef::read(None, &parse(r#"<ItemLabel text="label.ballast"/>"#));
        assert_eq!(displayed(&d, &lookup, &special), "Ballast");
        d.text = "ON; 100%".into();
        assert_eq!(displayed(&d, &lookup, &special), "ON; 100%");
        d.text = "label.ballast".into();
        d.ignore_localization = true;
        assert_eq!(displayed(&d, &lookup, &special), "label.ballast");
        d.text = "[CurrentSubName]".into();
        assert_eq!(displayed(&d, &lookup, &special), "<[CurrentSubName]>");
    }

    #[test]
    fn centred_block_wraps_and_centres() {
        // 100 × 40 block, no padding, scale 0.5: the inner width holds
        // 100 ÷ 0.5 ÷ 6 = 33 glyphs per line.
        let b = LabelBox {
            size: [100.0, 40.0],
            padding: [0.0; 4],
            scale: 0.5,
        };
        let p = place(&b, "HELLO", false, 0.0, &mut Fixed);
        assert_eq!(p.align, LineAlign::Center);
        // x: the inner centre; y: centre minus half of one 10-px line × 0.5.
        assert_eq!(p.origin, [50.0, 20.0 - 2.5]);
        let long = "AAAA ".repeat(10);
        let p = place(&b, &long, false, 0.0, &mut Fixed);
        assert!(p.text.contains('\n'), "wrapped: {:?}", p.text);
        // Scrollable: left, shifted, not wrapped.
        let s = LabelBox {
            padding: [5.0, 2.5, 5.0, 6.0],
            ..b
        };
        let p = place(&s, &long, true, -3.0, &mut Fixed);
        assert_eq!(p.align, LineAlign::Left);
        assert!(!p.text.contains('\n'));
        assert_eq!(p.origin[0], 2.0);
        assert!((p.origin[1] - (2.5 + 31.5 / 2.0 - 2.5)).abs() < 1e-5);
    }

    #[test]
    fn scrolling_worked_example() {
        // §9.6: area 53, 6-px glyphs at the real scale, "HELLO WORLD"
        // (66 px) → 9 spaces + text, padding 6; 1/3 px per tick.
        let mut s = Scroll::default();
        s.prepare("HELLO WORLD", 53.0, 1.0, &mut Fixed);
        assert_eq!(s.chars.len(), 20);
        assert_eq!(s.padding, 6.0);
        assert_eq!(s.visible.chars().count(), 7);
        let dt = 1.0 / 60.0;
        let mut ticks = 0;
        while s.index == 0 {
            s.update(dt, 20.0);
            ticks += 1;
        }
        assert_eq!(ticks, 18, "18 ticks per character");
        assert_eq!(s.offset, 0.0, "the overshoot is dropped");
        // A text that fits does not scroll.
        let mut f = Scroll::default();
        f.prepare("HI", 53.0, 1.0, &mut Fixed);
        assert_eq!((f.visible.as_str(), f.shift()), ("HI", 0.0));
        f.update(dt, 20.0);
        assert_eq!(f.offset, 0.0);
    }
}
