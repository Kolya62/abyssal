// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing the game world: submarines with lighting, shadows and water.
//!
//! Frame composition: `docs/specs/world-rendering.md` §3; design:
//! `docs/adr/0010-submarine-view-and-world-renderer.md`. A [`WorldScene`]
//! holds everything static (sprites, lights, occluders, hulls) and is
//! uploaded once; a [`WorldFrame`] adds the camera.

mod renderer;

use std::path::Path;
use std::sync::Arc;

pub use renderer::WorldRenderer;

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
    /// Padding.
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
    /// Padding.
    pub pad: [f32; 3],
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
    /// Builds a shadow mask.
    pub cast_shadows: bool,
    /// Background light (drawn before hulls are filled, never shadowed).
    pub behind_subs: bool,
    /// Brightness animation (evaluated by the client each frame).
    pub anim: LightAnim,
}

/// A convex shadow caster (world corners in order).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Occluder {
    /// Corners.
    pub corners: [[f32; 2]; 4],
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
    /// Transforms of moving bodies (indexed by [`WorldSprite::body`] − 1).
    pub bodies: Vec<BodyTransform>,
    /// Line of sight, when there is a view point.
    pub los: Option<LosView>,
}

#[cfg(test)]
mod tests {
    use super::*;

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
