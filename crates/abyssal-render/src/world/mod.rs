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
pub(crate) mod cover;
mod light_volume;
mod overlay;
mod placement;
pub(crate) mod pulls;
mod renderer;
mod scene_list;
mod screen_fx;
mod smoothing;
mod texture_slots;
mod wall_damage;

use std::path::Path;
use std::sync::Arc;

pub use characters::{CharacterFrame, HighlightFrame, LevelLayer, LevelObjectRun};
pub use check::{
    ImageDiff, render_offscreen, render_offscreen_as, render_offscreen_sequence, time_offscreen,
};
pub use overlay::{DebugLine, DebugShapes};
pub use placement::{
    CasterTags, SubTags, place_sprite, placed_lights, placed_los_segments, placed_occluders,
    sub_offset,
};
pub use pulls::Pull;
pub use renderer::{TextureOptions, WorldRenderer, los_segments_now};
pub use smoothing::{AntiAliasing, ImageQuality};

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
    /// Light sprites take their colour from light `i`: `i + 1` = drawn on
    /// the item (alpha × power brightness), `−(i + 1)` = in the light map
    /// (rgb × power brightness, alpha × animation). The sprite's own alpha
    /// replaces the light's unless it is negative. 0 for other sprites.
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
    /// How much darker the sprites are, 0 to 1 (a damaged door without
    /// wreckage to show).
    pub shade: f32,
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
    /// x, top, width, height (world, Y up) of the closed leaf.
    pub rect: [f32; 4],
    /// Hatch (slides along X) rather than a door (slides along Y).
    pub horizontal: bool,
    /// Open amount when the scene was built.
    pub open: f32,
    /// Index of the door's LOS segment in [`Casters::los_segments`]
    /// (merged as if closed); it is cut to the closed part each frame.
    pub los: Option<u32>,
    /// Size of the shadow-casting area relative to each solid part, about
    /// the part's centre (`shadowscale`).
    pub shadow_scale: [f32; 2],
    /// The leaf slides the other way (a hatch flipped in X, a door flipped
    /// in Y): the solid parts are mirrored about the door's centre.
    pub mirrored: bool,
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
        let shift = open.clamp(0.0, 1.0) * self.length();
        let (a, b) = ((ws - shift).max(0.0), (we - shift).min(closed));
        if b <= a {
            return vec![[0.0, closed]];
        }
        [[0.0, a], [b, closed]]
            .into_iter()
            .filter(|[s, e]| e > s)
            .collect()
    }

    /// The solid parts as cast: mirrored when the leaf slides the other way
    /// and scaled about their centres along the sliding axis.
    fn cast(&self, open: f32) -> Vec<[f32; 2]> {
        let k = self.shadow_scale[usize::from(!self.horizontal)];
        self.solid(open)
            .into_iter()
            .map(|[s, e]| {
                let (c, h) = ((s + e) / 2.0, (e - s) / 2.0 * k);
                let c = if self.mirrored { self.length() - c } else { c };
                [c - h, c + h]
            })
            .filter(|[s, e]| e > s)
            .collect()
    }

    /// The solid closed parts as occluders (`world-rendering.md` §4.7);
    /// none once fully open.
    pub fn occluders(&self, open: f32) -> Vec<Occluder> {
        let [x, top, w, h] = self.rect;
        // Across the sliding axis the area shrinks about the centre line.
        let [kx, ky] = self.shadow_scale;
        let (dx, dy) = (w * (1.0 - kx) / 2.0, h * (1.0 - ky) / 2.0);
        self.cast(open)
            .into_iter()
            .map(|[s, e]| {
                let (x0, x1, y0, y1) = if self.horizontal {
                    (x + s, x + e, top - dy, top - h + dy)
                } else {
                    (x + dx, x + w - dx, top - s, top - e)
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
        self.cast(open)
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
    /// Shadow casters and LOS segments when the scene was built; a frame may
    /// replace them ([`LightFrame::casters`]).
    pub casters: Arc<Casters>,
    /// Damageable walls (§8.1); sprites of the walls list refer to them
    /// through [`WorldSprite::pad`]`[0]` (index + 1).
    pub walls: Vec<WallView>,
    /// Section extents of all walls (start, end along the wall's axis,
    /// world units, unrotated), indexed by [`WallView::base`].
    pub wall_sections: Vec<[f32; 2]>,
    /// The wall damage stencil (`Content/Map/walldamage.png`).
    pub wall_stencil: Option<u32>,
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
    /// The submarine of every light and hull (sprites carry theirs in
    /// [`WorldSprite::pad`]`[1]`).
    pub subs: SubTags,
}

/// What blocks light and sight (`world-rendering.md` §4.7). Replaced as a
/// whole when a wall breaks or is repaired or when ports dock or undock;
/// doors keep their place in the list and follow
/// [`WorldFrame::door_open`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Casters {
    /// Shadow casters.
    pub occluders: Vec<Occluder>,
    /// Doors: their closed part casts light shadows (§4.7), following the
    /// open amount of each frame.
    pub door_shadows: Vec<DoorShadow>,
    /// Line-of-sight segments (centre lines of the casters, merged): x0,
    /// y0, x1, y1.
    pub los_segments: Vec<[f32; 4]>,
    /// The submarine of every element above.
    pub subs: CasterTags,
}

/// What this frame's lighting changes against the static scene.
#[derive(Debug, Clone, Default)]
pub struct LightFrame {
    /// The casters when they differ from the scene's.
    pub casters: Option<Arc<Casters>>,
    /// Current colour of every scene light (same order as
    /// [`WorldScene::lights`]; missing entries: as built).
    pub colors: Vec<[f32; 4]>,
    /// Glow sprites of lights that exist only this frame, added to the
    /// light map with the scene's light sprites (`light-component.md`
    /// §9.3). Textures index [`WorldScene::textures`].
    pub sprites: Vec<SceneSprite>,
    /// Rooms that exist only now (docking tunnels) with their water, in the
    /// drawn frame.
    pub tunnels: Vec<(HullView, HullWater)>,
    /// Light map size ÷ screen size (the `lightmapscale` setting); 0 = 1.
    pub map_scale: f32,
}

/// The camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Centre of the view (world).
    pub position: [f32; 2],
    /// Zoom (screen pixels per world unit).
    pub zoom: f32,
    /// Rotation about the view centre (radians, clockwise on screen);
    /// only during impacts (`world-rendering.md` §2.1).
    pub rotation: f32,
}

impl Camera {
    /// World point → screen pixel for a screen of `size`.
    pub fn world_to_screen(&self, p: [f32; 2], size: (u32, u32)) -> [f32; 2] {
        let d = [
            (p[0] - self.position[0]) * self.zoom,
            (self.position[1] - p[1]) * self.zoom,
        ];
        let (s, c) = self.rotation.sin_cos();
        [
            d[0] * c - d[1] * s + size.0 as f32 / 2.0,
            d[0] * s + d[1] * c + size.1 as f32 / 2.0,
        ]
    }

    /// Screen pixel → world point.
    pub fn screen_to_world(&self, s: [f32; 2], size: (u32, u32)) -> [f32; 2] {
        let d = [s[0] - size.0 as f32 / 2.0, s[1] - size.1 as f32 / 2.0];
        let (sin, cos) = self.rotation.sin_cos();
        [
            self.position[0] + (d[0] * cos + d[1] * sin) / self.zoom,
            self.position[1] - (d[1] * cos - d[0] * sin) / self.zoom,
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
    /// Strength of the overlay, 0–1 (1 except while it fades in).
    pub alpha: f32,
    /// Obstructed vision (§5.2 step 1): only the area this sprite covers is
    /// visible at all. Its texture indexes [`WorldScene::textures`].
    pub vision: Option<SceneSprite>,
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
    /// §3.2 step 5, first: the biome's background sprites
    /// (`world-rendering.md` §3.5, `level-rendering.md` §5), alpha-blended
    /// right after the clear.
    pub backdrop: Vec<SceneSprite>,
    /// §3.2 step 6, first: hull decals (`decals.md` §9), hull by hull in
    /// list order, older first. Their depth (1.0 and below by 10⁻⁶ steps)
    /// puts them behind every other sprite of the back batch, so they are
    /// drawn before it, alpha-blended (non-premultiplied).
    pub hull_decals: Vec<SceneSprite>,
    /// §3.2 step 5: the biome's water particle layers, after the back
    /// level objects (`level-rendering.md` §4.2, §6).
    pub water_layers: Vec<SceneSprite>,
    /// §3.2 step 5: alpha water particles outside hulls with the
    /// background draw order, behind the level walls
    /// (`level-rendering.md` §4.2 step 3).
    pub level_background: Vec<SceneSprite>,
}

/// How many lists [`ParticleLists`] has.
pub(crate) const PARTICLE_LISTS: usize = 12;

impl ParticleLists {
    /// The lists in a fixed order (upload order).
    pub fn all(&self) -> [&[SceneSprite]; PARTICLE_LISTS] {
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
            &self.water_layers,
            &self.level_background,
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
    /// [`Casters::door_shadows`]; 1 for a broken door); empty = as built.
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
    /// How much darker the sprites of each entry of
    /// [`WorldFrame::sub_offsets`] are, 0 to 1; missing entries are zero.
    pub sub_shades: Vec<f32>,
    /// The level walls (`crate::level`); `None` = a level-less view.
    pub level: Option<crate::level::LevelFrame>,
    /// How far the water distortion pattern has moved.
    pub water: WaterScroll,
    /// Changing lighting: casters, light colours, glow sprites.
    pub light: LightFrame,
}

impl WorldFrame {
    /// A frame that shows a scene as it was built: nothing moves, nothing is broken, and there is no lighting.
    pub fn plain(scene: Arc<WorldScene>, camera: Camera) -> Self {
        Self {
            scene,
            camera,
            lighting: false,
            chromatic_aberration: false,
            brightness: Vec::new(),
            light_power: Vec::new(),
            bodies: Vec::new(),
            los: None,
            hull_water: Vec::new(),
            door_open: Vec::new(),
            wall_damage: Vec::new(),
            particles: ParticleLists::default(),
            characters: CharacterFrame::default(),
            dynamic_lights: Vec::new(),
            screen: ScreenEffects::default(),
            gap_glows: Vec::new(),
            halos: Vec::new(),
            electrical_arcs: Vec::new(),
            debug_lines: Vec::new(),
            sub_offsets: Vec::new(),
            sub_shades: Vec::new(),
            level: None,
            water: WaterScroll::default(),
            light: LightFrame::default(),
        }
    }

    /// The casters of this frame.
    pub fn casters(&self) -> &Arc<Casters> {
        self.light.casters.as_ref().unwrap_or(&self.scene.casters)
    }
}

/// Where the water distortion pattern is this frame (`world-rendering.md`
/// §6.3, `level-rendering.md` §3.4), in world units.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WaterScroll {
    /// Outside hulls: `WavePos` plus the shift of the drawn frame from the
    /// world, so the pattern stays anchored in the world.
    pub outdoor: [f32; 2],
    /// `WavePos`: inside hulls, where the pattern moves with the
    /// submarine; its x is the phase of the surface sines.
    pub wave_pos: [f32; 2],
}

impl WaterScroll {
    /// The uv shifts of the pattern (outside, inside) and the phase of the
    /// surface sines, wrapped to one period so they stay exact.
    pub(crate) fn uniform(&self, size: (u32, u32)) -> ([f32; 2], [f32; 2], f32) {
        // The pattern repeats 2 × 1.5 times per screen size in world units.
        let uv = |p: [f32; 2]| {
            [
                (p[0] * 2.0 / size.0.max(1) as f32) % 1.0,
                (-p[1] * 1.5 / size.1.max(1) as f32) % 1.0,
            ]
        };
        // The sines use the phase and a quarter of it.
        let phase = self.wave_pos[0] % (4.0 * std::f32::consts::TAU);
        (uv(self.outdoor), uv(self.wave_pos), phase)
    }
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
    /// Uv offset of the normal-map taps (`WavePos × 0.001`; still without
    /// a level).
    pub distort_offset: [f32; 2],
    /// The distortion normal map (`Content/Effects/distortnormals.png`);
    /// without it the distortion is off.
    pub distort_texture: Option<Arc<Path>>,
    /// Affliction chromatic aberration strength (added as
    /// `(−0.03, −0.015, 0) ×` this, whatever the aberration setting).
    pub chromatic_aberration: f32,
    /// Radial distortion strength (subtracted from every channel's
    /// aberration); 0 when the `radialdistortion` setting is off.
    pub radial_distort: f32,
    /// Grain intensity (step 16); 0 = no grain pass.
    pub grain: f32,
    /// Grain colour (RGBA, 0..1).
    pub grain_color: [f32; 4],
    /// Full-screen HUD overlays in drawing order (affliction overlays,
    /// then the damage overlay), drawn over the post-processed image.
    pub overlays: Vec<ScreenOverlay>,
    /// Points that bend the picture around them.
    pub pulls: Vec<Pull>,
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
pub const DYNAMIC_LIGHTS: usize = 256;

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

/// The phases of a hull's surface band (`world-rendering.md` §6.4).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BandPhase {
    /// x of the hull's left edge where the scene was built, so the band
    /// stays still while the submarine moves.
    pub x: f32,
    /// The phase of the surface sines ([`WaterScroll::uniform`]).
    pub wave: f32,
}

impl BandPhase {
    /// The band's lower edge below a surface point `along` units from the
    /// hull's left edge.
    fn depth(&self, along: f32) -> f32 {
        let x = self.x + along;
        // Matches original behaviour: 10 units, two sines of amplitude 2.
        10.0 - 2.0 * (0.01 * x + 0.25 * self.wave).sin() - 2.0 * (0.05 * x - self.wave).sin()
    }
}

/// Water columns of one hull: each column spans one wave interval
/// (clipped to the hull) and carries the surface and the lower edge of its
/// band at both interval ends (`world-rendering.md` §6.4: the original
/// draws water per column).
pub fn water_columns(
    rect: [f32; 4],
    surface: f32,
    waves: &[f32],
    phase: BandPhase,
) -> Vec<WaterColumn> {
    let [x, top, w, h] = rect;
    // The band is gone once the left surface point comes within 10 units
    // of the ceiling, over one unit of height.
    let column = |x0: f32, x1: f32, drawn: f32, [s0, s1]: [f32; 2]| {
        let k = 1.0 - (s0 - (top - 10.0)).clamp(0.0, 1.0);
        WaterColumn {
            rect: [x0, top, drawn, h],
            span: [x0, x1],
            surface: [s0, s1],
            band: [s0 - k * phase.depth(x0 - x), s1 - k * phase.depth(x1 - x)],
        }
    };
    if w <= 0.0 || h <= 0.0 {
        return Vec::new();
    }
    if waves.len() < 2 {
        let s = surface + waves.first().copied().unwrap_or(0.0);
        return vec![column(x, x + w, w, [s, s])];
    }
    let mut out = Vec::with_capacity(waves.len() - 1);
    for (i, pair) in waves.windows(2).enumerate() {
        let x0 = x + i as f32 * WAVE_SPACING;
        if x0 >= x + w {
            break;
        }
        let x1 = x0 + WAVE_SPACING;
        out.push(column(
            x0,
            x1,
            x1.min(x + w) - x0,
            [surface + pair[0], surface + pair[1]],
        ));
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
    /// Lower edge of the surface band at both ends (the surface itself =
    /// no band).
    pub band: [f32; 2],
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
            shadow_scale: [1.0; 2],
            mirrored: false,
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
    fn door_shadows_scale_and_mirror() {
        let door = DoorShadow {
            rect: [0.0, 200.0, 20.0, 200.0],
            horizontal: false,
            open: 0.0,
            los: None,
            shadow_scale: [0.5, 1.0],
            mirrored: false,
            window: None,
        };
        // Half as wide about the centre line, full height.
        assert_eq!(door.occluders(0.0)[0].corners[0], [5.0, 200.0]);
        assert_eq!(door.occluders(0.0)[0].corners[2], [15.0, 0.0]);
        // Flipped in Y the closed part stays at the bottom.
        let flipped = DoorShadow {
            mirrored: true,
            ..door
        };
        assert_eq!(flipped.occluders(0.75)[0].corners[0], [5.0, 50.0]);
        assert_eq!(flipped.occluders(0.75)[0].corners[2], [15.0, 0.0]);
        assert_eq!(
            flipped.los_segments([10.0, 0.0, 10.0, 200.0], 0.75),
            vec![[10.0, 0.0, 10.0, 50.0]]
        );
        // A hatch's height shrinks about its centre line.
        let hatch = DoorShadow {
            rect: [0.0, 20.0, 200.0, 20.0],
            horizontal: true,
            shadow_scale: [1.0, 0.8],
            ..door
        };
        let c = hatch.occluders(0.5)[0].corners;
        assert_eq!([c[0][0], c[2][0]], [0.0, 100.0]);
        assert!((c[0][1] - 18.0).abs() < 1e-4 && (c[2][1] - 2.0).abs() < 1e-4);
    }

    #[test]
    fn water_columns_follow_wave_points() {
        let still = BandPhase::default();
        // A 70-wide hull: points at 0, 32, 64, 96 (ceil(70/32) + 1 = 4).
        let cols = water_columns(
            [10.0, 100.0, 70.0, 100.0],
            50.0,
            &[0.0, 2.0, -2.0, 4.0],
            still,
        );
        assert_eq!(cols.len(), 3);
        assert_eq!(cols[0].rect, [10.0, 100.0, 32.0, 100.0]);
        assert_eq!(cols[0].surface, [50.0, 52.0]);
        assert_eq!(cols[2].rect, [74.0, 100.0, 6.0, 100.0]);
        assert_eq!(cols[2].span, [74.0, 106.0]);
        assert_eq!(cols[2].surface, [48.0, 54.0]);
        let flat = water_columns([0.0, 100.0, 50.0, 100.0], 3.0, &[], still);
        assert_eq!(flat.len(), 1);
        assert_eq!(flat[0].surface, [3.0, 3.0]);
        assert!(water_columns([0.0, 0.0, 0.0, 10.0], 0.0, &[], still).is_empty());
        // The band: 10 units plus two sines read at the wave points.
        let x = 74.0f32 - 10.0;
        let depth = 10.0 - 2.0 * (0.01 * x).sin() - 2.0 * (0.05 * x).sin();
        assert!((cols[2].band[0] - (48.0 - depth)).abs() < 1e-4, "{cols:?}");
        assert!((flat[0].band[0] + 7.0).abs() < 1e-5);
        // Half a unit into the last 10 below the ceiling it is half as
        // deep, one unit in it is gone.
        let half = water_columns([0.0, 100.0, 50.0, 100.0], 90.5, &[], still);
        assert!((half[0].band[0] - 85.5).abs() < 1e-4, "{half:?}");
        let full = water_columns([0.0, 100.0, 50.0, 100.0], 100.0, &[], still);
        assert_eq!(full[0].band, full[0].surface);
    }

    #[test]
    fn camera_round_trip() {
        let cam = Camera {
            position: [100.0, -50.0],
            zoom: 2.0,
            rotation: 0.0,
        };
        let s = cam.world_to_screen([110.0, -40.0], (800, 600));
        assert_eq!(s, [420.0, 280.0]);
        assert_eq!(cam.screen_to_world(s, (800, 600)), [110.0, -40.0]);
        // A quarter turn clockwise: right of the centre goes below it.
        let turned = Camera {
            rotation: std::f32::consts::FRAC_PI_2,
            ..cam
        };
        let s = turned.world_to_screen([110.0, -50.0], (800, 600));
        assert!((s[0] - 400.0).abs() < 1e-3 && (s[1] - 320.0).abs() < 1e-3);
        let back = turned.screen_to_world(s, (800, 600));
        assert!((back[0] - 110.0).abs() < 1e-3 && (back[1] + 50.0).abs() < 1e-3);
    }

    #[test]
    fn water_scroll_wraps_to_one_pattern() {
        let still = WaterScroll::default().uniform((1920, 1080));
        assert_eq!(still, ([0.0; 2], [0.0; 2], 0.0));
        // The pattern repeats every 960 × 720 world units, Y flipped.
        let (outdoor, indoor, phase) = WaterScroll {
            outdoor: [960.0 * 100.0 + 240.0, 720.0 * 50.0 + 180.0],
            wave_pos: [-960.0, 0.0],
        }
        .uniform((1920, 1080));
        assert!((outdoor[0] - 0.25).abs() < 1e-4 && (outdoor[1] + 0.25).abs() < 1e-4);
        assert!(indoor[0].abs() < 1e-4 && indoor[1] == 0.0);
        // Both sines (phase ÷ 4 and phase) keep their value.
        let raw = -960.0f32;
        assert!((phase.sin() - raw.sin()).abs() < 1e-2);
        assert!(((phase * 0.25).sin() - (raw * 0.25).sin()).abs() < 1e-2);
    }

    #[test]
    fn shaders_are_valid_wgsl() {
        for (name, src) in [
            ("world", renderer::WORLD_SHADER),
            ("screen", renderer::SCREEN_SHADER),
            ("fxaa", renderer::FXAA_SHADER),
            ("pull", pulls::SHADER),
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
