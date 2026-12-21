// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing the game world: submarines with lighting, shadows and water.
//!
//! Frame composition: `docs/specs/world-rendering.md` §3; design:
//! `docs/adr/0010-submarine-view-and-world-renderer.md`. A [`WorldScene`]
//! holds everything static (sprites, lights, occluders, hulls) and is
//! uploaded once; a [`WorldFrame`] adds the camera.

mod character_pass;
pub mod characters;
mod check;
mod light_volume;
mod overlay;
mod placement;
mod renderer;
mod screen_fx;
mod texture_slots;
mod wall_damage;

use std::path::Path;
use std::sync::Arc;

pub use characters::{CharacterFrame, HighlightFrame};
pub use check::{ImageDiff, render_offscreen, render_offscreen_sequence};
pub use overlay::{DebugLine, DebugShapes};
pub use placement::{
    SubTags, place_sprite, placed_lights, placed_los_segments, placed_occluders, sub_offset,
};
pub use renderer::{TextureOptions, WorldRenderer, los_segments_now};

/// Texture index meaning "solid white" (filled rectangles).
pub const WHITE_TEXTURE: u32 = u32::MAX;

/// One sprite quad in world space.
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct WorldSprite {
    /// Pivot in world units (Y up).
    pub pivot: [f32; 2],
    /// Top-left of the quad relative to the pivot, in screen axes (Y down),
    /// world units.
    pub offset: [f32; 2],
    /// Quad size in world units.
    pub size: [f32; 2],
    /// Rotation about the pivot, radians, clockwise on screen.
    pub rotation: f32,
    /// Light sprites: `i + 1` scales the colour by light `i`'s brightness,
    /// `−(i + 1)` only the alpha; 0 for other sprites.
    pub light: f32,
    /// Source rectangle in texels: x, y, w, h (negative size mirrors).
    pub src: [f32; 4],
    /// Tint, straight alpha.
    pub color: [f32; 4],
    /// Moving bodies: `i + 1` applies [`WorldFrame::bodies`]`[i]`; 0 = static.
    pub body: f32,
    /// `pad[0]`: the damageable wall this sprite belongs to
    /// ([`WorldScene::walls`] index + 1, 0 = none). `pad[1]`: the
    /// submarine of a scene sprite (load index + 1, 0 = none), moved by
    /// [`WorldFrame::sub_offsets`] after its body transform (the character
    /// pass reads `pad[1]` as its sprite mode instead, see
    /// [`place_sprite`]). `pad[2]` is padding.
    pub pad: [f32; 3],
}

/// Where a moving body is now relative to where the scene was built.
#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct BodyTransform {
    /// Rest position (world) the body's sprites rotate about.
    pub center: [f32; 2],
    /// Movement since the scene was built (world units).
    pub delta: [f32; 2],
    /// Rotation since then, radians, counter-clockwise (Y up).
    pub angle: f32,
    /// Door leaf: the fraction cut from the sprite (the open amount).
    pub crop: f32,
    /// Door leaf axis: 0 none, 1 cut along Y (doors), 2 along X (hatches).
    pub crop_axis: f32,
    /// Padding.
    pub pad: f32,
}

/// A sprite with its texture, in drawing order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneSprite {
    /// Index into [`WorldScene::textures`], or [`WHITE_TEXTURE`].
    pub texture: u32,
    /// The quad.
    pub sprite: WorldSprite,
}

/// Brightness animation of a light (`world-rendering.md` §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LightAnim {
    /// Flicker amount 0..1.
    pub flicker: f32,
    /// Flicker speed.
    pub flicker_speed: f32,
    /// Pulse frequency (Hz).
    pub pulse_frequency: f32,
    /// Pulse amount 0..1.
    pub pulse_amount: f32,
    /// Blink frequency (Hz).
    pub blink_frequency: f32,
}

/// A light source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldLight {
    /// Position (world).
    pub position: [f32; 2],
    /// Range (half the texture's width in world units).
    pub range: f32,
    /// Colour 0–1; alpha scales intensity.
    pub color: [f32; 4],
    /// Light texture.
    pub texture: u32,
    /// Casts shadows: drawn as a light volume (`world-rendering.md` §4.4).
    pub cast_shadows: bool,
    /// Background light (drawn before hulls are filled, never shadowed).
    pub behind_subs: bool,
    /// Brightness animation (evaluated by the client each frame).
    pub anim: LightAnim,
    /// Light texture origin (0–1, U right, V down; centred = 0.5, 0.5).
    /// Used by lights without shadows (`world-rendering.md` §4.4).
    pub origin: [f32; 2],
    /// Light texture rotation, radians counter-clockwise (Y up); used by
    /// lights without shadows.
    pub rotation: f32,
}

impl WorldLight {
    /// The texture origin of an ordinary, centred light.
    pub const CENTRED: [f32; 2] = [0.5, 0.5];
}

/// A convex shadow caster (world corners in order).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Occluder {
    /// Corners.
    pub corners: [[f32; 2]; 4],
}

/// A damageable wall for the damage shader (`world-rendering.md` §8.1).
#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct WallView {
    /// Pivot of the wall's sprites (world).
    pub center: [f32; 2],
    /// Rotation of the wall's sprites (as [`WorldSprite::rotation`]).
    pub rotation: f32,
    /// 1 if the sections run along X, else 0.
    pub horizontal: f32,
    /// First section in [`WorldScene::wall_sections`].
    pub base: u32,
    /// Number of sections.
    pub count: u32,
    /// Padding.
    pub pad: [u32; 2],
}

/// A door as a shadow caster.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorShadow {
    /// x, top, width, height (world, Y up) of the door item.
    pub rect: [f32; 4],
    /// Hatch (slides along X) rather than a door (slides along Y).
    pub horizontal: bool,
    /// Open amount when the scene was built.
    pub open: f32,
    /// Index of the door's LOS segment in [`WorldScene::los_segments`]
    /// (merged as if closed); it is cut to the closed part each frame.
    pub los: Option<u32>,
    /// Leaf length along the sliding axis (scaled sprite size).
    pub leaf: f32,
    /// Window along the sliding axis, measured from the fixed edge of a
    /// closed door (top for doors, left for hatches), scaled; light and
    /// sight pass through it (`doors.md` §11).
    pub window: Option<[f32; 2]>,
}

impl DoorShadow {
    /// Length of the door along its sliding axis.
    fn length(&self) -> f32 {
        if self.horizontal {
            self.rect[2]
        } else {
            self.rect[3]
        }
    }

    /// The solid parts of the closed portion along the sliding axis, as
    /// distances from the fixed edge: the closed part (the leaf slides into
    /// its frame) minus the window, which moves with the leaf.
    fn solid(&self, open: f32) -> Vec<[f32; 2]> {
        let closed = self.length() * (1.0 - open).clamp(0.0, 1.0);
        if closed <= 0.0 {
            return Vec::new();
        }
        let Some([ws, we]) = self.window else {
            return vec![[0.0, closed]];
        };
        let shift = open.clamp(0.0, 1.0) * self.leaf;
        let (a, b) = ((ws - shift).max(0.0), (we - shift).min(closed));
        if b <= a {
            return vec![[0.0, closed]];
        }
        [[0.0, a], [b, closed]]
            .into_iter()
            .filter(|[s, e]| e > s)
            .collect()
    }

    /// The solid closed parts as occluders (`world-rendering.md` §4.7);
    /// none once fully open.
    pub fn occluders(&self, open: f32) -> Vec<Occluder> {
        let [x, top, w, h] = self.rect;
        self.solid(open)
            .into_iter()
            .map(|[s, e]| {
                let (x0, x1, y0, y1) = if self.horizontal {
                    (x + s, x + e, top, top - h)
                } else {
                    (x, x + w, top - s, top - e)
                };
                Occluder {
                    corners: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
                }
            })
            .collect()
    }

    /// The door's LOS segment cut to its solid closed parts: measured from
    /// the top end for doors, from the left end for hatches, keeping the
    /// segment's direction. `segment` is the merged closed segment.
    pub fn los_segments(&self, segment: [f32; 4], open: f32) -> Vec<[f32; 4]> {
        let (a, b) = ([segment[0], segment[1]], [segment[2], segment[3]]);
        let a_fixed = if self.horizontal {
            a[0] <= b[0]
        } else {
            a[1] >= b[1]
        };
        let (fixed, free) = if a_fixed { (a, b) } else { (b, a) };
        let len = self.length().max(f32::EPSILON);
        let at = |d: f32| {
            let t = (d / len).clamp(0.0, 1.0);
            [
                fixed[0] + (free[0] - fixed[0]) * t,
                fixed[1] + (free[1] - fixed[1]) * t,
            ]
        };
        self.solid(open)
            .into_iter()
            .map(|[s, e]| {
                // The merged (stretched) ends stay where a part touches them.
                let p = if s <= 0.0 { fixed } else { at(s) };
                let q = if e >= len { free } else { at(e) };
                if a_fixed {
                    [p[0], p[1], q[0], q[1]]
                } else {
                    [q[0], q[1], p[0], p[1]]
                }
            })
            .collect()
    }
}

/// A hull: its rectangle, water surface and ambient light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HullView {
    /// x, top, width, height (world, Y up).
    pub rect: [f32; 4],
    /// Water surface height (world); `rect` bottom when dry.
    pub surface: f32,
    /// Ambient light inside, 0–1 (rgb × alpha applied by the renderer).
    pub ambient: [f32; 4],
}

/// Sprite lists in drawing order, one per pass (`world-rendering.md` §3.2,
/// `map-entity-prefabs.md` §5.4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneLists {
    /// Back structures (depth ≥ 0.9 or with a background sprite).
    pub back_structures: Vec<SceneSprite>,
    /// Everything else below water.
    pub back: Vec<SceneSprite>,
    /// Damageable walls.
    pub walls: Vec<SceneSprite>,
    /// Entities over water.
    pub front: Vec<SceneSprite>,
    /// Light sprites added into the light map.
    pub light_sprites: Vec<SceneSprite>,
    /// Sprite batch depth of each [`SceneLists::back`] sprite (back to
    /// front); characters are interleaved by it. Empty = characters go on
    /// top of the whole list.
    pub back_depths: Vec<f32>,
    /// Sprite batch depth of each [`SceneLists::front`] sprite; per-frame
    /// items over water are interleaved by it (empty = on top).
    pub front_depths: Vec<f32>,
}

/// Everything static about the drawn world.
#[derive(Debug, Clone, Default)]
pub struct WorldScene {
    /// Changes whenever the content changes (re-upload).
    pub generation: u64,
    /// Texture files referenced by index.
    pub textures: Vec<Arc<Path>>,
    /// Sprites per pass.
    pub lists: SceneLists,
    /// Lights.
    pub lights: Vec<WorldLight>,
    /// Shadow casters.
    pub occluders: Vec<Occluder>,
    /// Doors: their closed part casts light shadows (§4.7), following the
    /// open amount of each frame.
    pub door_shadows: Vec<DoorShadow>,
    /// Damageable walls (§8.1); sprites of the walls list refer to them
    /// through [`WorldSprite::pad`]`[0]` (index + 1).
    pub walls: Vec<WallView>,
    /// Section extents of all walls (start, end along the wall's axis,
    /// world units, unrotated), indexed by [`WallView::base`].
    pub wall_sections: Vec<[f32; 2]>,
    /// The wall damage stencil (`Content/Map/walldamage.png`).
    pub wall_stencil: Option<u32>,
    /// Line-of-sight segments (wall centre lines): x0, y0, x1, y1.
    pub los_segments: Vec<[f32; 4]>,
    /// Hulls.
    pub hulls: Vec<HullView>,
    /// Water bump texture.
    pub bump_texture: Option<u32>,
    /// LOS penumbra texture.
    pub penumbra_texture: Option<u32>,
    /// Ambient light outside hulls, 0–1.
    pub ambient: [f32; 4],
    /// Background clear colour, 0–1.
    pub background: [f32; 4],
    /// The submarine of every light, occluder, door, LOS segment and hull
    /// (sprites carry theirs in [`WorldSprite::pad`]`[1]`).
    pub subs: SubTags,
}

/// The camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Centre of the view (world).
    pub position: [f32; 2],
    /// Zoom (screen pixels per world unit).
    pub zoom: f32,
}

impl Camera {
    /// World point → screen pixel for a screen of `size`.
    pub fn world_to_screen(&self, p: [f32; 2], size: (u32, u32)) -> [f32; 2] {
        [
            (p[0] - self.position[0]) * self.zoom + size.0 as f32 / 2.0,
            (self.position[1] - p[1]) * self.zoom + size.1 as f32 / 2.0,
        ]
    }

    /// Screen pixel → world point.
    pub fn screen_to_world(&self, s: [f32; 2], size: (u32, u32)) -> [f32; 2] {
        [
            self.position[0] + (s[0] - size.0 as f32 / 2.0) / self.zoom,
            self.position[1] - (s[1] - size.1 as f32 / 2.0) / self.zoom,
        ]
    }
}

/// A line-of-sight view point (`world-rendering.md` §5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LosView {
    /// Eye position (world).
    pub eye: [f32; 2],
    /// Colour of hidden areas (black: opaque mode).
    pub color: [f32; 4],
}

/// Particle quads of one frame, one list per draw call
/// (`particles.md` §8.4), each in drawing order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParticleLists {
    /// §3.2 step 5, behind subs: alpha-blended water particles outside
    /// hulls (and foreground ones).
    pub behind_alpha: Vec<SceneSprite>,
    /// §3.2 step 5, behind subs: additive water particles outside hulls.
    pub behind_additive: Vec<SceneSprite>,
    /// §3.2 step 7, into the water copy: alpha water particles in hulls.
    pub water_alpha: Vec<SceneSprite>,
    /// §3.2 step 8, into the scene: alpha air particles.
    pub air_alpha: Vec<SceneSprite>,
    /// §3.2 step 8, into the scene: additive air particles.
    pub air_additive: Vec<SceneSprite>,
    /// §3.2 step 12, into the final image: additive water particles in
    /// hulls.
    pub sub_additive: Vec<SceneSprite>,
    /// Light map, first additive group: additive water particles.
    pub light_water: Vec<SceneSprite>,
    /// Light map, last additive group: additive air particles.
    pub light_air: Vec<SceneSprite>,
    /// §3.2 step 5, first: the level-less biome background
    /// (`world-rendering.md` §3.5): background sprites and water particle
    /// layers, alpha-blended right after the clear.
    pub backdrop: Vec<SceneSprite>,
    /// §3.2 step 6, first: hull decals (`decals.md` §9), hull by hull in
    /// list order, older first. Their depth (1.0 and below by 10⁻⁶ steps)
    /// puts them behind every other sprite of the back batch, so they are
    /// drawn before it, alpha-blended (non-premultiplied).
    pub hull_decals: Vec<SceneSprite>,
}

impl ParticleLists {
    /// The lists in a fixed order (upload order).
    pub fn all(&self) -> [&[SceneSprite]; 10] {
        [
            &self.behind_alpha,
            &self.behind_additive,
            &self.water_alpha,
            &self.air_alpha,
            &self.air_additive,
            &self.sub_additive,
            &self.light_water,
            &self.light_air,
            &self.backdrop,
            &self.hull_decals,
        ]
    }
}

/// What the world renderer draws this frame.
#[derive(Debug, Clone)]
pub struct WorldFrame {
    /// The static scene.
    pub scene: Arc<WorldScene>,
    /// Camera.
    pub camera: Camera,
    /// Multiply the light map over the scene.
    pub lighting: bool,
    /// Chromatic aberration (setting).
    pub chromatic_aberration: bool,
    /// Brightness of every light this frame (same order as
    /// [`WorldScene::lights`]; missing entries are 1).
    pub brightness: Vec<f32>,
    /// Power brightness `b` of every scene light this frame (same order;
    /// missing entries are 1): 0 for a light whose source is disabled
    /// (`light-component.md` §8.1).
    pub light_power: Vec<f32>,
    /// Transforms of moving bodies (indexed by [`WorldSprite::body`] − 1).
    pub bodies: Vec<BodyTransform>,
    /// Line of sight, when there is a view point.
    pub los: Option<LosView>,
    /// Water of every hull this frame (same order as
    /// [`WorldScene::hulls`]); empty = the scene's static surfaces.
    pub hull_water: Vec<HullWater>,
    /// Open amount of every door this frame (same order as
    /// [`WorldScene::door_shadows`]); empty = as built.
    pub door_open: Vec<f32>,
    /// Damage ÷ max health of every wall section (same order as
    /// [`WorldScene::wall_sections`]); empty = undamaged.
    pub wall_damage: Vec<f32>,
    /// Particles (textures index [`WorldScene::textures`]).
    pub particles: ParticleLists,
    /// Characters (`docs/specs/character-rendering.md`); their textures
    /// come with the frame.
    pub characters: CharacterFrame,
    /// Lights that exist only this frame (fires, `fire.md` §14.1, turret
    /// searchlights, explosion flashes), drawn after the scene's lights
    /// (background ones with the scene's background lights); at most
    /// [`DYNAMIC_LIGHTS`] are used.
    pub dynamic_lights: Vec<WorldLight>,
    /// Screen effects of the controlled character's health (grain,
    /// blur, distortion, aberration, overlays); default = none.
    pub screen: ScreenEffects,
    /// Additive light-map sprites drawn right after the hulls are filled
    /// and before the walls are blacked out: the gap glow at open breaches
    /// (`world-rendering.md` §4.5 step 3, §8.3). Textures index
    /// [`WorldScene::textures`].
    pub gap_glows: Vec<SceneSprite>,
    /// Additive light-map sprites drawn last: the halo around the
    /// controlled character (§4.5 step 4).
    pub halos: Vec<SceneSprite>,
    /// Electrical discharge arcs (`misc-item-components.md` §2.13), drawn
    /// additively twice: into the light map after the character
    /// silhouettes (§4.5 step 3, "electrical discharges"), and into the
    /// final image with the additive particles inside subs (§3.2 step 12).
    /// Textures index [`WorldScene::textures`].
    pub electrical_arcs: Vec<SceneSprite>,
    /// Debug lines drawn over the finished world image (console debug
    /// drawing); empty = none.
    pub debug_lines: Vec<DebugLine>,
    /// Where each submarine (by load index) is drawn this frame relative to
    /// where the scene placed it (`world-rendering.md` §1.1: each sub's
    /// entities follow its own position); missing entries are zero.
    pub sub_offsets: Vec<[f32; 2]>,
    /// The level walls (`crate::level`); `None` = a level-less view.
    pub level: Option<crate::level::LevelFrame>,
}

/// Health-driven screen effects of one frame (`character-hud.md` §8,
/// `world-rendering.md` §3.2 steps 16–17, §7). All zero = none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScreenEffects {
    /// Blur strength (§8.1 final value); the taps are `0.005 ×` this
    /// apart in uv.
    pub blur: f32,
    /// Distortion strength (§8.1 final value): uv displacement scale of
    /// the normal map.
    pub distort: f32,
    /// Uv offset of the normal-map taps (`WavePos × 0.001`; 0 without a
    /// level).
    pub distort_offset: [f32; 2],
    /// The distortion normal map (`Content/Effects/distortnormals.png`);
    /// without it the distortion is off.
    pub distort_texture: Option<Arc<Path>>,
    /// Affliction chromatic aberration strength (added as
    /// `(−0.03, −0.015, 0) ×` this when the aberration setting is on).
    pub chromatic_aberration: f32,
    /// Radial distortion strength (subtracted from every channel's
    /// aberration when the aberration setting is on); 0 when the
    /// `radialdistortion` setting is off.
    pub radial_distort: f32,
    /// Grain intensity (step 16); 0 = no grain pass.
    pub grain: f32,
    /// Grain colour (RGBA, 0..1).
    pub grain_color: [f32; 4],
    /// Full-screen HUD overlays in drawing order (affliction overlays,
    /// then the damage overlay), drawn over the post-processed image.
    pub overlays: Vec<ScreenOverlay>,
}

/// One texture stretched over the whole screen, white × alpha.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenOverlay {
    /// Texture file.
    pub texture: Arc<Path>,
    /// Source rectangle in texels (x, y, w, h); `None` = whole texture.
    pub source: Option<[f32; 4]>,
    /// Alpha multiplier.
    pub alpha: f32,
}

/// How many per-frame lights a frame may carry (shadow-casting ones get a
/// light volume rebuilt every frame).
pub const DYNAMIC_LIGHTS: usize = 64;

/// Spacing of wave points along a hull (`world-rendering.md` §6.2).
pub const WAVE_SPACING: f32 = 32.0;

/// The water of one hull in one frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HullWater {
    /// Drawn surface height (world); the hull bottom when dry. NaN = use
    /// the scene's static surface.
    pub surface: f32,
    /// Wave offsets at points every [`WAVE_SPACING`] units from the hull's
    /// left edge (may be empty).
    pub waves: Vec<f32>,
}

/// Water columns of one hull: each column spans one wave interval
/// (clipped to the hull) and carries the surface at both interval ends
/// (`world-rendering.md` §6.4: the original draws water per column).
pub fn water_columns(rect: [f32; 4], surface: f32, waves: &[f32]) -> Vec<WaterColumn> {
    let [x, top, w, h] = rect;
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    if waves.len() < 2 {
        let s = surface + waves.first().copied().unwrap_or(0.0);
        return vec![WaterColumn {
            rect,
            span: [x, x + w],
            surface: [s, s],
        }];
    }
    let mut out = Vec::with_capacity(waves.len() - 1);
    for (i, pair) in waves.windows(2).enumerate() {
        let x0 = x + i as f32 * WAVE_SPACING;
        if x0 >= x + w {
            break;
        }
        let x1 = x0 + WAVE_SPACING;
        out.push(WaterColumn {
            rect: [x0, top, x1.min(x + w) - x0, h],
            span: [x0, x1],
            surface: [surface + pair[0], surface + pair[1]],
        });
    }
    out
}

/// One drawn water column.
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct WaterColumn {
    /// x, top, width, height (world, Y up) of the drawn area.
    pub rect: [f32; 4],
    /// x of the wave points at both ends.
    pub span: [f32; 2],
    /// Surface height at both ends.
    pub surface: [f32; 2],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn door_shadows_keep_the_closed_part() {
        let door = DoorShadow {
            rect: [10.0, 100.0, 20.0, 200.0],
            horizontal: false,
            open: 0.0,
            los: None,
            leaf: 200.0,
            window: None,
        };
        let closed = door.occluders(0.0);
        assert_eq!(closed[0].corners[2], [30.0, -100.0]);
        assert_eq!(
            door.occluders(0.5)[0].corners[2],
            [30.0, 0.0],
            "the top half stays"
        );
        assert!(door.occluders(1.0).is_empty(), "fully open casts nothing");
        assert_eq!(
            door.los_segments([20.0, -100.0, 20.0, 100.0], 0.25),
            vec![[20.0, -50.0, 20.0, 100.0]],
            "the top three quarters, direction kept"
        );
        let hatch = DoorShadow {
            horizontal: true,
            ..door
        };
        assert_eq!(hatch.occluders(0.75)[0].corners[1], [15.0, 100.0]);
        // A window 40..80 below the top splits the closed door in two; at
        // half open the leaf moved up 100, so the window left the frame.
        let windowed = DoorShadow {
            window: Some([40.0, 80.0]),
            ..door
        };
        let parts = windowed.occluders(0.0);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].corners[2], [30.0, 60.0]);
        assert_eq!(parts[1].corners[0], [10.0, 20.0]);
        assert_eq!(windowed.occluders(0.5).len(), 1);
        let segs = windowed.los_segments([20.0, -100.0, 20.0, 100.0], 0.0);
        assert_eq!(
            segs,
            vec![[20.0, 60.0, 20.0, 100.0], [20.0, -100.0, 20.0, 20.0]]
        );
    }

    #[test]
    fn water_columns_follow_wave_points() {
        // A 70-wide hull: points at 0, 32, 64, 96 (ceil(70/32) + 1 = 4).
        let cols = water_columns([10.0, 100.0, 70.0, 100.0], 50.0, &[0.0, 2.0, -2.0, 4.0]);
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[0].rect, [10.0, 100.0, 32.0, 100.0]);
        assert_eq!(cols[0].surface, [50.0, 52.0]);
        assert_eq!(cols[2].rect, [74.0, 100.0, 6.0, 100.0]);
        assert_eq!(cols[2].span, [74.0, 106.0]);
        assert_eq!(cols[2].surface, [48.0, 54.0]);
        let flat = water_columns([0.0, 10.0, 50.0, 10.0], 3.0, &[]);
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].surface, [3.0, 3.0]);
        assert!(water_columns([0.0, 0.0, 0.0, 10.0], 0.0, &[]).is_empty());
    }

    #[test]
    fn camera_round_trip() {
        let cam = Camera {
            position: [100.0, -50.0],
            zoom: 2.0,
        };
        let s = cam.world_to_screen([110.0, -40.0], (800, 600));
        assert_eq!(s, [420.0, 280.0]);
        assert_eq!(cam.screen_to_world(s, (800, 600)), [110.0, -40.0]);
    }

    #[test]
    fn shaders_are_valid_wgsl() {
        for (name, src) in [
            ("world", renderer::WORLD_SHADER),
            ("screen", renderer::SCREEN_SHADER),
            ("water", renderer::WATER_SHADER),
            ("light", renderer::LIGHT_SHADER),
            ("los", renderer::LOS_SHADER),
            ("character", character_pass::CHARACTER_SHADER),
            ("highlight", character_pass::HIGHLIGHT_SHADER),
            ("post", screen_fx::POST_SHADER),
            ("debug", overlay::DEBUG_SHADER),
        ] {
            let module =
                naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{name}: {e}"));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }
}
