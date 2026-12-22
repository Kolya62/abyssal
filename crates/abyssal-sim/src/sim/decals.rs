// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hull decals: creation (placement and clipping in the hull), the
//! per-hull limit, fade timers and removal, cleaning, the callers' hooks
//! (blood, severing, explosions, burns), saving and loading, and the
//! snapshot the renderer draws.
//!
//! Rules: `docs/specs/decals.md` §4 (creating), §5 (limits), §6 (fade),
//! §7 (callers), §8 (cleaning), §9 (what is drawn), §11 (saving), §13
//! (tick stages), §14 (edge cases).
//!
//! Abyssal keeps the decals of a hull in a [`HullDecals`] component. A
//! decal never changes the simulation except through the limit and the
//! fires' burn spacing. Every decal has an id unique in its hull, so a
//! fire can keep referring to its burn decals after they are gone (§5.2).

use std::sync::Arc;

use abyssal_content::prefabs::decals::{DecalPrefab, DecalPrefabs};
use abyssal_core::random::{MtRandom, range_f32, range_i32};
use abyssal_xml::{Element, values};
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

use super::characters::{Character, CharacterEvent, CharacterEvents, Ragdoll};
use super::components::{EntityIndex, EntityOrder, GameId, Unsynced};
use super::schedule::TickSet;
use super::signals::text::float_text;
use super::water::{HullState, SubFrames};
use super::{STEP, Simulation};
use crate::{EntityId, Rect};

// Matches original behaviour: constants of decals.md §2.
/// At most this many decals per hull (§5.1).
pub const MAX_DECALS_PER_HULL: usize = 10;
/// Base alpha at or below which a decal is removed (§6.3).
pub const REMOVE_ALPHA: f32 = 0.001;
/// Background section size (§4.6).
pub(crate) const SECTION_SIZE: i32 = 16;
/// Divisor of the cleaning size modifier (§8.1).
const CLEAN_DIVISOR: f32 = 10_000.0;
/// The `cleanhulls` cleaning value (§8.2).
pub const CLEAN_ALL_VALUE: f32 = -100.0;
/// The fire burn decal (§2, `fire.md` §10).
pub const BURN_DECAL: &str = "burnt";

/// The decal prefabs, shared with the client.
#[derive(Resource, Debug, Clone, Default)]
pub struct DecalRegistry {
    /// Prefabs and grime sprites.
    pub prefabs: Arc<DecalPrefabs>,
    /// Single player or server: decals are removed by the timers and
    /// created without a network flag (§4.2 step 1, §6.3). False on a
    /// multiplayer client.
    pub authority: bool,
}

/// One decal (§4).
#[derive(Debug, Clone, PartialEq)]
pub struct Decal {
    /// Abyssal's id, unique within the hull.
    pub id: u64,
    /// Prefab index.
    pub prefab: usize,
    /// Sprite index into the prefab's sprites.
    pub sprite: usize,
    /// Hull-relative centre `c` (Y up, unclamped; saved as `pos`).
    pub center: [f32; 2],
    /// Final scale `s`.
    pub scale: f32,
    /// Colour (RGBA); only its alpha is ever changed (stop fade-in).
    pub color: [u8; 4],
    /// Base alpha 0…1.
    pub base_alpha: f32,
    /// Fade timer (s).
    pub timer: f32,
    /// Cleaned at least once since the last refresh.
    pub cleaned: bool,
    /// Clipped source rectangle (x, y, w, h) in texels (§4.4 step 5).
    pub source: [i32; 4],
    /// Hull-relative top-left of the visible part `p` (§4.4 step 6).
    pub top_left: [f32; 2],
    /// Unclipped integer size `(w0, h0)`.
    pub size: [i32; 2],
    /// Affected background sections: column range, row range, columns
    /// (§4.6); `None` = none.
    pub sections: Option<SectionRange>,
    /// Unknown attributes of the saved element, written back (§11.3).
    pub extra: Vec<(String, String)>,
}

/// Background sections a decal covers (§4.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionRange {
    /// First and last column.
    pub columns: [i32; 2],
    /// First and last row (counted downward from the top).
    pub rows: [i32; 2],
    /// Columns of the hull.
    pub cols: i32,
}

impl SectionRange {
    /// Whether the section with this index is covered.
    pub fn contains(&self, section: usize) -> bool {
        if self.cols <= 0 {
            return false;
        }
        let i = section as i32;
        let (c, r) = (i % self.cols, i / self.cols);
        (self.columns[0]..=self.columns[1]).contains(&c)
            && (self.rows[0]..=self.rows[1]).contains(&r)
    }
}

/// The decals of one hull.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct HullDecals {
    /// Live decals in list order (creation order).
    pub list: Vec<Decal>,
    /// Saved `<decal>` elements naming no prefab, written back after the
    /// live decals (§11.3).
    pub kept: Vec<Element>,
    next_id: u64,
}

/// The geometry of the hull a decal goes into.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HullGeometry {
    /// Sub-local hull rect (left, top, width, height; Y up).
    pub rect: Rect,
    /// World position of the hull's submarine (simulated).
    pub origin: [f32; 2],
}

impl HullGeometry {
    /// World location of the hull rect's top-left corner.
    pub fn world_location(&self) -> [f32; 2] {
        [
            self.rect.x as f32 + self.origin[0],
            self.rect.y as f32 + self.origin[1],
        ]
    }
}

/// How a decal is made (§4.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AddDecal {
    /// World point P.
    pub point: [f32; 2],
    /// Scale `a`.
    pub scale: f32,
    /// Multiply `a` by the prefab's random factor.
    pub multiply: bool,
    /// Fixed sprite index, else a random one.
    pub sprite: Option<usize>,
    /// Network flag (clients only create decals with it, §4.2 step 1).
    pub network: bool,
}

impl AddDecal {
    /// A gameplay decal at `point` (multiply on, no network flag).
    pub fn at(point: [f32; 2], scale: f32) -> Self {
        Self {
            point,
            scale,
            multiply: true,
            sprite: None,
            network: false,
        }
    }
}

/// §4.3–§4.6: scale, sprite, colour, placement, clipping and sections of
/// a new decal. `None` for a prefab without sprites (§3.3).
pub fn make_decal(
    prefab: &DecalPrefab,
    prefab_index: usize,
    hull: &HullGeometry,
    req: &AddDecal,
    rng: &mut MtRandom,
) -> Option<Decal> {
    if prefab.sprites.is_empty() {
        return None;
    }
    // §4.3: the unsynced draws, scale first.
    let s = if req.multiply {
        req.scale * range_f32(rng, prefab.min_scale, prefab.max_scale)
    } else {
        req.scale
    };
    let k = match req.sprite {
        Some(k) => k,
        None => range_i32(rng, 0, prefab.sprites.len() as i32).max(0) as usize,
    };
    let sprite = prefab.sprites.get(k)?;
    let [sx, sy, sw_src, sh_src] = sprite.source;
    let (sw, sh) = (sw_src * sprite.size[0], sh_src * sprite.size[1]);
    let Rect { x: l, y: t, w, h } = hull.rect;
    let loc = hull.world_location();
    // §4.4.
    let c = [req.point[0] - loc[0], req.point[1] - loc[1]];
    let q = [c[0] + l as f32, c[1] + t as f32];
    let x0 = (q[0] - sw / 2.0 * s) as i32;
    let y0 = (q[1] + sh / 2.0 * s) as i32;
    let w0 = (sw * s) as i32;
    let h0 = (sh * s) as i32;
    let o_l = (l - x0).max(0);
    let o_t = (y0 - t).max(0);
    let o_r = ((x0 + w0) - (l + w)).max(0);
    let o_b = ((t - h) - (y0 - h0)).max(0);
    let div = |o: i32| -> i32 { if s > 0.0 { (o as f32 / s) as i32 } else { 0 } };
    let source = [
        sx as i32 + div(o_l),
        sy as i32 + div(o_t),
        sw_src as i32 - div(o_l + o_r),
        sh_src as i32 - div(o_t + o_b),
    ];
    let top_left = [
        c[0] - sw / 2.0 * s + o_l as f32,
        c[1] + sh / 2.0 * s - o_t as f32,
    ];
    let sections = if s > 0.0 {
        sections(top_left, [w0, h0], w, h)
    } else {
        None
    };
    Some(Decal {
        id: 0,
        prefab: prefab_index,
        sprite: k,
        center: c,
        scale: s,
        color: prefab.color,
        base_alpha: 1.0,
        timer: 0.0,
        cleaned: false,
        source,
        top_left,
        size: [w0, h0],
        sections,
        extra: Vec::new(),
    })
}

/// §4.6: the sections under the decal's query rect.
fn sections(p: [f32; 2], size: [i32; 2], w: i32, h: i32) -> Option<SectionRange> {
    let cols = w / SECTION_SIZE;
    let rows = h / SECTION_SIZE;
    if cols <= 0 || rows <= 0 {
        return None;
    }
    let x = p[0] as i32;
    let b = p[1] as i32;
    let x_min = (x / SECTION_SIZE).max(0);
    if x_min >= cols {
        return None;
    }
    let x_max = ((x + size[0]) / SECTION_SIZE).min(cols - 1);
    if x_max < 0 {
        return None;
    }
    let y_min = ((-b) / SECTION_SIZE).max(0);
    if y_min >= rows {
        return None;
    }
    let y_max = ((size[1] - b) / SECTION_SIZE).min(rows - 1);
    if y_max < 0 {
        return None;
    }
    Some(SectionRange {
        columns: [x_min, x_max],
        rows: [y_min, y_max],
        cols,
    })
}

impl Decal {
    /// The prefab.
    pub fn prefab<'a>(&self, prefabs: &'a DecalPrefabs) -> Option<&'a DecalPrefab> {
        prefabs.prefabs.get(self.prefab)
    }

    /// Assigns the timer (clamped to [0, lifetime], §6.1).
    pub fn set_timer(&mut self, prefab: &DecalPrefab, value: f32) {
        self.timer = value.clamp(0.0, prefab.lifetime.max(0.0));
    }

    /// Sets the base alpha (clamped to [0, 1]).
    pub fn set_base_alpha(&mut self, value: f32) {
        self.base_alpha = value.clamp(0.0, 1.0);
    }

    /// The current alpha (§6.2).
    pub fn alpha(&self, prefab: &DecalPrefab) -> f32 {
        let (b, t) = (self.base_alpha, self.timer);
        let (fi, fo, lt) = (prefab.fade_in, prefab.fade_out, prefab.lifetime);
        if t < fi && !self.cleaned {
            b * t / fi
        } else if self.cleaned || t > lt - fo {
            b * ((lt - t) / fo).min(1.0)
        } else {
            b
        }
    }

    /// The draw colour: only the alpha channel scaled (§6.4).
    pub fn draw_color(&self, prefab: &DecalPrefab) -> [u8; 4] {
        let a = scale_alpha(self.color[3], self.alpha(prefab));
        [self.color[0], self.color[1], self.color[2], a]
    }

    /// Refresh by a fire (§6.1): timer := value (no clamp), not cleaned.
    pub fn refresh(&mut self, value: f32) {
        self.timer = value;
        self.cleaned = false;
    }

    /// Stop fade-in (§6.1): the current alpha is baked into the colour's
    /// alpha channel and the timer jumps to the fade-in time.
    pub fn stop_fade_in(&mut self, prefab: &DecalPrefab) {
        self.color[3] = scale_alpha(self.color[3], self.alpha(prefab));
        self.timer = prefab.fade_in;
    }

    /// Cleans by `v < 0` (§8.1).
    pub fn clean(&mut self, prefab: &DecalPrefab, v: f32) {
        self.cleaned = true;
        let (sw, sh) = prefab.sprites.get(self.sprite).map_or((0.0, 0.0), |s| {
            (s.source[2] * s.size[0], s.source[3] * s.size[1])
        });
        let m = (sw * sh * self.scale / CLEAN_DIVISOR).clamp(1.0, 25.0);
        self.set_base_alpha(self.base_alpha - (-v) / m);
    }

    /// Sub-local X of the visible part's centre (§4.5; fires space their
    /// burn decals by it), for a hull at sub-local `rect`.
    pub fn visible_x(&self, rect: &Rect) -> f32 {
        self.top_left[0] + self.source[2] as f32 / 2.0 * self.scale + rect.x as f32
    }

    /// Whether anything is drawn (§14: clipped away or scale ≤ 0).
    pub fn visible(&self) -> bool {
        self.scale > 0.0 && self.source[2] > 0 && self.source[3] > 0
    }
}

/// `clamp(trunc(A × alpha), 0, 255)` (§6.4).
fn scale_alpha(a: u8, alpha: f32) -> u8 {
    let v = f32::from(a) * alpha;
    if v.is_nan() {
        0
    } else {
        (v as i32).clamp(0, 255) as u8
    }
}

impl HullDecals {
    /// `AddDecal` (§4.2 steps 3–7) with a resolved prefab: refused when
    /// full; returns the new decal's id.
    pub fn add(
        &mut self,
        prefabs: &DecalPrefabs,
        prefab_index: usize,
        hull: &HullGeometry,
        req: &AddDecal,
        rng: &mut MtRandom,
    ) -> Option<u64> {
        if self.list.len() >= MAX_DECALS_PER_HULL {
            return None;
        }
        let prefab = prefabs.prefabs.get(prefab_index)?;
        let mut d = make_decal(prefab, prefab_index, hull, req, rng)?;
        self.next_id += 1;
        d.id = self.next_id;
        self.list.push(d);
        Some(self.next_id)
    }

    /// The decal with an id, if it still exists.
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Decal> {
        self.list.iter_mut().find(|d| d.id == id)
    }

    /// §6.1 and §6.3: timers advance; the authority removes decals at the
    /// end of their lifetime or with base alpha ≤ 0.001 (last to first).
    pub fn update(&mut self, prefabs: &DecalPrefabs, dt: f32, authority: bool) {
        for d in &mut self.list {
            d.timer += dt;
        }
        if !authority {
            return;
        }
        let mut i = self.list.len();
        while i > 0 {
            i -= 1;
            let d = &self.list[i];
            let lifetime = d.prefab(prefabs).map_or(0.0, |p| p.lifetime);
            if d.timer >= lifetime || d.base_alpha <= REMOVE_ALPHA {
                self.list.remove(i);
            }
        }
    }

    /// `CleanSection` (§8.1) for the decal part: every decal covering the
    /// section (and not about to be removed) is cleaned by `v`. Returns
    /// whether any decal was cleaned.
    pub fn clean_section(&mut self, prefabs: &DecalPrefabs, section: usize, v: f32) -> bool {
        let mut any = false;
        for d in &mut self.list {
            if d.base_alpha <= REMOVE_ALPHA {
                continue;
            }
            if d.sections.is_some_and(|s| s.contains(section))
                && let Some(p) = prefabs.prefabs.get(d.prefab)
            {
                d.clean(p, v);
                any = true;
            }
        }
        any
    }

    /// The `<decal>` elements of this hull (§11.1), then the kept unknown
    /// ones (§11.3).
    pub fn save(&self, prefabs: &DecalPrefabs) -> Vec<Element> {
        let mut out: Vec<Element> = self
            .list
            .iter()
            .filter_map(|d| {
                let p = d.prefab(prefabs)?;
                let mut attributes = vec![
                    ("id".to_owned(), p.identifier.clone()),
                    (
                        "pos".to_owned(),
                        format!("{},{}", float_text(d.center[0]), float_text(d.center[1])),
                    ),
                    ("scale".to_owned(), float_text(d.scale)),
                    ("timer".to_owned(), float_text(d.timer)),
                    ("alpha".to_owned(), float_text(d.base_alpha)),
                ];
                attributes.extend(d.extra.iter().cloned());
                Some(Element {
                    name: "decal".to_owned(),
                    attributes,
                    ..Element::default()
                })
            })
            .collect();
        out.extend(self.kept.iter().cloned());
        out
    }

    /// Loads saved `<decal>` elements (§11.2): network flag on, multiply
    /// off, a random sprite; then timer and base alpha. Unknown ids are
    /// reported and kept verbatim; decals past the limit are dropped.
    pub fn load(
        &mut self,
        prefabs: &DecalPrefabs,
        hull: &HullGeometry,
        elements: &[Element],
        rng: &mut MtRandom,
        issues: &mut Vec<String>,
    ) {
        const KNOWN: [&str; 5] = ["id", "pos", "scale", "timer", "alpha"];
        for el in elements.iter().filter(|e| e.is("decal")) {
            let id = el.attr("id").unwrap_or("").trim();
            let f = |n: &str, d: f32| {
                el.attr(n)
                    .and_then(|v| values::parse_f32(v.trim()).ok())
                    .unwrap_or(d)
            };
            let pos = el
                .attr("pos")
                .map(|v| values::parse_vec2(v).unwrap_or([0.0; 2]))
                .unwrap_or([0.0; 2]);
            let Some(index) = prefabs.index(id) else {
                issues.push(format!("decal prefab \"{id}\" not found"));
                self.kept.push(el.clone());
                continue;
            };
            let loc = hull.world_location();
            let req = AddDecal {
                point: [pos[0] + loc[0], pos[1] + loc[1]],
                scale: f("scale", 1.0),
                multiply: false,
                sprite: None,
                network: true,
            };
            let Some(new) = self.add(prefabs, index, hull, &req, rng) else {
                continue;
            };
            let prefab = &prefabs.prefabs[index];
            if let Some(d) = self.get_mut(new) {
                d.set_timer(prefab, f("timer", 1.0));
                d.set_base_alpha(f("alpha", 1.0));
                d.extra = el
                    .attributes
                    .iter()
                    .filter(|(n, _)| !KNOWN.iter().any(|k| n.eq_ignore_ascii_case(k)))
                    .cloned()
                    .collect();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Requests from callers that cannot reach the world (§13).

/// A blood decal asked for by a limb hit or a cosmetic (eating) hit
/// (`character-health.md` §5.5 step 4, `animation.md` §16.8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BloodSplat {
    /// The bleeding character.
    pub character: EntityId,
    /// Its current hull.
    pub hull: Entity,
    /// World point.
    pub point: [f32; 2],
    /// Scale `a`.
    pub scale: f32,
}

/// Decals to create, in caller order, and the character event cursor.
#[derive(Resource, Debug, Default)]
pub struct DecalRequests {
    /// Blood splats from health.
    pub blood: Vec<BloodSplat>,
    /// Character events already looked at (severing).
    cursor: usize,
}

/// A character's `BloodDecal` (`character-params.md`; empty = none).
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct BloodDecal(pub String);

/// Gives a new character its blood decal identifier.
pub(crate) fn on_character_spawned(world: &mut World, e: Entity, blood_decal: &str) {
    if let Ok(mut entity) = world.get_entity_mut(e) {
        entity.insert(BloodDecal(blood_decal.to_owned()));
    }
}

/// Bleeding scale of a limb hit (§7): `clamp(B / 5, 0.5, 1)` (the inner
/// clamp to 0.1 never matters).
pub fn blood_scale(bleeding: f32) -> f32 {
    (bleeding / 5.0).clamp(0.1, 1.0).clamp(0.5, 1.0)
}

/// Severing scale (§7): `clamp(min(mass A, mass B), 0.5, 2)`.
pub fn sever_scale(mass_a: f32, mass_b: f32) -> f32 {
    mass_a.min(mass_b).clamp(0.5, 2.0)
}

fn geometry(world: &World, hull: Entity) -> Option<HullGeometry> {
    let h = world.get::<HullState>(hull)?;
    let origin = world
        .get_resource::<SubFrames>()
        .and_then(|f| f.world.get(h.sub).copied())
        .unwrap_or([0.0; 2]);
    Some(HullGeometry {
        rect: h.rect,
        origin,
    })
}

/// `AddDecal` by identifier on a hull entity (§4.2): the client gate,
/// unknown prefab (reported), the limit. Returns the decal's id.
pub fn add_decal(world: &mut World, hull: Entity, prefab: &str, req: &AddDecal) -> Option<u64> {
    let reg = world.get_resource::<DecalRegistry>()?.clone();
    if !reg.authority && !req.network {
        return None;
    }
    let geo = geometry(world, hull)?;
    if world
        .get::<HullDecals>(hull)
        .is_some_and(|d| d.list.len() >= MAX_DECALS_PER_HULL)
    {
        return None;
    }
    let Some(index) = reg.prefabs.index(prefab) else {
        tracing::warn!("decal prefab \"{prefab}\" not found");
        return None;
    };
    let mut decals = match world.get_mut::<HullDecals>(hull) {
        Some(mut d) => std::mem::take(&mut *d),
        None => HullDecals::default(),
    };
    let id = {
        let mut rng = world.get_resource_mut::<Unsynced>()?;
        decals.add(&reg.prefabs, index, &geo, req, &mut rng.0)
    };
    if let Ok(mut entity) = world.get_entity_mut(hull) {
        entity.insert(decals);
    }
    id
}

/// An explosion's decal (§7, `attacks-and-explosions.md` §9.1 step 1): in
/// the hull at the point, skipped for an empty identifier or a size ≤ 0.
pub fn explosion_decal(world: &mut World, point: [f32; 2], decal: &str, size: f32) {
    if decal.trim().is_empty() || size <= 0.0 {
        return;
    }
    if let Some(hull) = super::effects::hull_at(world, point) {
        add_decal(world, hull, decal.trim(), &AddDecal::at(point, size));
    }
}

fn blood_id(world: &World, character: Entity) -> Option<String> {
    world
        .get::<BloodDecal>(character)
        .map(|b| b.0.clone())
        .filter(|b| !b.is_empty())
}

/// Creates the requested decals: blood splats of health, then the blood
/// of severed joints since the last look (§7 table, `ragdoll.md` §9.5
/// step 5).
pub fn flush(world: &mut World) {
    let blood = match world.get_resource_mut::<DecalRequests>() {
        Some(mut r) => std::mem::take(&mut r.blood),
        None => return,
    };
    for b in blood {
        let Some(e) = world.resource::<EntityIndex>().get(b.character) else {
            continue;
        };
        if let Some(id) = blood_id(world, e) {
            add_decal(world, b.hull, &id, &AddDecal::at(b.point, b.scale));
        }
    }
    let severed: Vec<(EntityId, usize, [f32; 2])> = {
        let len = world
            .get_resource::<CharacterEvents>()
            .map_or(0, |e| e.0.len());
        let start = {
            let r = world.resource::<DecalRequests>();
            if r.cursor > len { 0 } else { r.cursor }
        };
        let list = world
            .get_resource::<CharacterEvents>()
            .map(|events| {
                events.0[start..len]
                    .iter()
                    .filter_map(|ev| match ev {
                        // Restored state makes no blood (§7, "disable
                        // sever effects").
                        CharacterEvent::Severed {
                            character,
                            joint,
                            point,
                            disable_effects: false,
                            ..
                        } => Some((*character, *joint, *point)),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        world.resource_mut::<DecalRequests>().cursor = len;
        list
    };
    for (character, joint, point) in severed {
        let Some(e) = world.resource::<EntityIndex>().get(character) else {
            continue;
        };
        let (Some(id), Some(hull)) = (
            blood_id(world, e),
            world.get::<Character>(e).and_then(|c| c.hull),
        ) else {
            continue;
        };
        let Some(scale) = world.get::<Ragdoll>(e).and_then(|rd| {
            let j = rd.joints.get(joint)?.as_ref()?;
            let (a, b) = (rd.limbs.get(j.limb_a)?, rd.limbs.get(j.limb_b)?);
            Some(sever_scale(a.mass, b.mass))
        }) else {
            continue;
        };
        add_decal(world, hull, &id, &AddDecal::at(point, scale));
    }
}

/// Resets the severing cursor when the client drains the character
/// events (they are looked at first).
pub(crate) fn before_character_events_drained(world: &mut World) {
    flush(world);
    if let Some(mut r) = world.get_resource_mut::<DecalRequests>() {
        r.cursor = 0;
    }
}

/// §6.1/§6.3 per hull in list order (after the hull's fires, `game-loop.md`
/// §3.1 step 5): timers advance, the authority removes.
fn update_decals(world: &mut World) {
    flush(world);
    let Some(reg) = world.get_resource::<DecalRegistry>().cloned() else {
        return;
    };
    let hulls = world.resource::<EntityOrder>().hulls.clone();
    for e in hulls {
        if let Some(mut d) = world.get_mut::<HullDecals>(e)
            && !d.list.is_empty()
        {
            d.update(&reg.prefabs, STEP as f32, reg.authority);
        }
    }
}

/// Inserts the resources and every hull's decals, created from the saved
/// `<decal>` elements of the records (§11.2).
pub fn build(
    world: &mut World,
    records: &crate::World,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) {
    let reg = DecalRegistry {
        prefabs: Arc::new(prefabs.decals.clone()),
        authority: true,
    };
    world.insert_resource(reg.clone());
    world.insert_resource(DecalRequests::default());
    let hulls = world.resource::<EntityOrder>().hulls.clone();
    for e in &hulls {
        if let Ok(mut entity) = world.get_entity_mut(*e) {
            entity.insert(HullDecals::default());
        }
    }
    let mut issues = Vec::new();
    for sub in &records.submarines {
        for (id, elements) in &sub.hull_decals {
            let Some(e) = world.resource::<EntityIndex>().get(*id) else {
                continue;
            };
            let Some(geo) = geometry(world, e) else {
                continue;
            };
            let mut decals = HullDecals::default();
            {
                let mut rng = world.resource_mut::<Unsynced>();
                decals.load(&reg.prefabs, &geo, elements, &mut rng.0, &mut issues);
            }
            if let Ok(mut entity) = world.get_entity_mut(e) {
                entity.insert(decals);
            }
        }
    }
    for issue in issues {
        tracing::warn!("decals: {issue}");
    }
}

/// §8.1 for one section: its decals, then its paint. Returns whether a
/// decal was cleaned.
pub(crate) fn clean_section(
    world: &mut World,
    hull: Entity,
    prefabs: &DecalPrefabs,
    section: usize,
    v: f32,
) -> bool {
    if let Some(mut p) = world.get_mut::<super::hull_paint::HullPaint>(hull) {
        p.clean(section, v);
    }
    world
        .get_mut::<HullDecals>(hull)
        .is_some_and(|mut d| d.clean_section(prefabs, section, v))
}

/// Adds the decal systems: requests and timers right after the hull stage
/// (every hull's fires have run, as in the original's per-hull order where
/// a hull's decals update after its fires and nothing else touches them),
/// and the late requests at the end of the tick.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(update_decals.in_set(TickSet::Structures));
    schedule.add_systems(flush.in_set(TickSet::Deferred));
}

// ---------------------------------------------------------------------------
// Fire burn decals (§7.3, `fire.md` §10).

/// A burn decal a fire keeps: its id in the hull and the sub-local X of
/// its visible part (`fire.md` §10 spacing).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireDecal {
    /// Decal id in the hull (the decal may be gone, §5.2).
    pub id: u64,
    /// Sub-local X of the visible part's centre.
    pub x: f32,
}

/// What a fire does to decals.
pub trait BurnSink {
    /// Adds a `burnt` decal at a sub-local point (scale 1, multiply on, no
    /// network flag); `None` when refused.
    fn burn(&mut self, at: [f32; 2]) -> Option<FireDecal>;
    /// Refresh: timer := min(timer, fade-in), not cleaned (§7.3).
    fn refresh(&mut self, id: u64);
    /// Stop fade-in (§6.1) when the fire is removed or merged.
    fn stop_fade_in(&mut self, id: u64);
}

/// The burn sink of one hull.
pub struct HullBurns<'a> {
    /// The hull's decals.
    pub decals: &'a mut HullDecals,
    /// The prefabs.
    pub prefabs: &'a DecalPrefabs,
    /// The hull.
    pub hull: HullGeometry,
    /// Unsynced stream.
    pub rng: &'a mut MtRandom,
}

impl BurnSink for HullBurns<'_> {
    fn burn(&mut self, at: [f32; 2]) -> Option<FireDecal> {
        let index = self.prefabs.index(BURN_DECAL)?;
        let point = [at[0] + self.hull.origin[0], at[1] + self.hull.origin[1]];
        let id = self.decals.add(
            self.prefabs,
            index,
            &self.hull,
            &AddDecal::at(point, 1.0),
            self.rng,
        )?;
        let rect = self.hull.rect;
        let x = self.decals.get_mut(id)?.visible_x(&rect);
        Some(FireDecal { id, x })
    }

    fn refresh(&mut self, id: u64) {
        let prefabs = self.prefabs;
        if let Some(d) = self.decals.get_mut(id)
            && let Some(p) = prefabs.prefabs.get(d.prefab)
        {
            let t = d.timer.min(p.fade_in);
            d.refresh(t);
        }
    }

    fn stop_fade_in(&mut self, id: u64) {
        let prefabs = self.prefabs;
        if let Some(d) = self.decals.get_mut(id)
            && let Some(p) = prefabs.prefabs.get(d.prefab)
        {
            d.stop_fade_in(p);
        }
    }
}

/// Stop fade-in for decals of a hull from outside the hull update
/// (extinguishing tools).
pub(crate) fn stop_fade_in(world: &mut World, hull: Entity, ids: &[u64]) {
    if ids.is_empty() {
        return;
    }
    let Some(reg) = world.get_resource::<DecalRegistry>().cloned() else {
        return;
    };
    if let Some(mut decals) = world.get_mut::<HullDecals>(hull) {
        for &id in ids {
            if let Some(d) = decals.get_mut(id)
                && let Some(p) = reg.prefabs.prefabs.get(d.prefab)
            {
                d.stop_fade_in(p);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Snapshot and API.

/// One decal for drawing (§9.2).
#[derive(Debug, Clone, PartialEq)]
pub struct DecalSnapshot {
    /// The hull's game id.
    pub hull: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Prefab index.
    pub prefab: usize,
    /// Sprite index.
    pub sprite: usize,
    /// Clipped source rectangle (texels).
    pub source: [i32; 4],
    /// Sub-local top-left of the visible part (Y up).
    pub top_left: [f32; 2],
    /// Uniform scale.
    pub scale: f32,
    /// Colour with the alpha applied (§6.4).
    pub color: [u8; 4],
}

/// Decals to draw, hull by hull in list order, each hull's in list order
/// (older first: newer ones are in front, §9.1).
pub fn snapshot(world: &World) -> Vec<DecalSnapshot> {
    let (Some(order), Some(reg)) = (
        world.get_resource::<EntityOrder>(),
        world.get_resource::<DecalRegistry>(),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &e in &order.hulls {
        let (Some(decals), Some(h), Some(id)) = (
            world.get::<HullDecals>(e),
            world.get::<HullState>(e),
            world.get::<GameId>(e),
        ) else {
            continue;
        };
        for d in &decals.list {
            let Some(p) = d.prefab(&reg.prefabs) else {
                continue;
            };
            if !d.visible() {
                continue;
            }
            out.push(DecalSnapshot {
                hull: id.0,
                sub: h.sub,
                prefab: d.prefab,
                sprite: d.sprite,
                source: d.source,
                top_left: [
                    d.top_left[0] + h.rect.x as f32,
                    d.top_left[1] + h.rect.y as f32,
                ],
                scale: d.scale,
                color: d.draw_color(p),
            });
        }
    }
    out
}

impl Simulation {
    /// The decal prefabs the simulation uses.
    pub fn decal_prefabs(&self) -> Arc<DecalPrefabs> {
        self.world()
            .get_resource::<DecalRegistry>()
            .map(|r| Arc::clone(&r.prefabs))
            .unwrap_or_default()
    }

    /// `AddDecal` by identifier at a world point (§4): in the hull with
    /// game id `hull`, or the hull containing the point. Returns the
    /// decal id within its hull.
    pub fn add_decal(
        &mut self,
        prefab: &str,
        hull: Option<EntityId>,
        req: &AddDecal,
    ) -> Option<u64> {
        let e = match hull {
            Some(id) => self.world().resource::<EntityIndex>().get(id)?,
            None => super::effects::hull_at(self.world(), req.point)?,
        };
        add_decal(self.world_mut(), e, prefab, req)
    }

    /// A debug decal at a world point in the hull there (multiply on),
    /// with its timer set when given (clamped, §6.1). Returns whether one
    /// was made.
    pub fn add_decal_at(
        &mut self,
        prefab: &str,
        point: [f32; 2],
        scale: f32,
        timer: Option<f32>,
    ) -> bool {
        let Some(hull) = super::effects::hull_at(self.world(), point) else {
            return false;
        };
        let Some(id) = add_decal(self.world_mut(), hull, prefab, &AddDecal::at(point, scale))
        else {
            return false;
        };
        let prefabs = self.decal_prefabs();
        if let (Some(t), Some(mut decals)) = (timer, self.world_mut().get_mut::<HullDecals>(hull))
            && let Some(d) = decals.get_mut(id)
            && let Some(p) = prefabs.prefabs.get(d.prefab)
        {
            d.set_timer(p, t);
        }
        true
    }

    /// The decals of a hull (`None` for an unknown hull).
    pub fn hull_decals(&self, hull: EntityId) -> Option<&HullDecals> {
        let e = self.world().resource::<EntityIndex>().get(hull)?;
        self.world().get::<HullDecals>(e)
    }

    /// The `<decal>` elements of a hull for saving (§11.1, §11.3).
    pub fn save_hull_decals(&self, hull: EntityId) -> Vec<Element> {
        let prefabs = self.decal_prefabs();
        self.hull_decals(hull)
            .map(|d| d.save(&prefabs))
            .unwrap_or_default()
    }

    /// Cleans background section `section` of a hull by `v < 0` (§8.1).
    /// Returns whether a decal was cleaned.
    pub fn clean_hull_section(&mut self, hull: EntityId, section: usize, v: f32) -> bool {
        let prefabs = self.decal_prefabs();
        let Some(e) = self.world().resource::<EntityIndex>().get(hull) else {
            return false;
        };
        clean_section(self.world_mut(), e, &prefabs, section, v)
    }

    /// `cleanhulls` (§8.2): every section of every hull with −100.
    pub fn clean_all_hulls(&mut self) {
        let prefabs = self.decal_prefabs();
        let hulls = self.world().resource::<EntityOrder>().hulls.clone();
        for e in hulls {
            let Some(rect) = self.world().get::<HullState>(e).map(|h| h.rect) else {
                continue;
            };
            let n = ((rect.w / SECTION_SIZE).max(0) * (rect.h / SECTION_SIZE).max(0)) as usize;
            for section in 0..n {
                clean_section(self.world_mut(), e, &prefabs, section, CLEAN_ALL_VALUE);
            }
        }
    }

    /// The decals to draw this frame.
    pub fn decal_snapshot(&self) -> Vec<DecalSnapshot> {
        snapshot(self.world())
    }
}

#[cfg(test)]
mod tests;
