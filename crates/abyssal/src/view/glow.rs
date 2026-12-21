// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Light-map glows of the submarine view: the halo around the controlled
//! character (or, without one, every living human aboard a submarine) and
//! the gap glow at open breaches to the outside. Both are additive sprites
//! of the light map; the renderer draws the gap glow after the hull fill
//! and before the walls are blacked out, the halo last.
//!
//! Rules: `docs/specs/world-rendering.md` §4.5 step 4 (halo), §8.3 (gap
//! glow).

use abyssal_core::perlin::noise01;
use abyssal_render::world::{SceneSprite, WorldSprite};
use abyssal_sim::EntityId;
use abyssal_sim::sim::Simulation;
use abyssal_sim::sim::water::GapState;

/// The halo's light texture.
pub const HALO_TEXTURE: &str = "Content/Lights/pointlight_bright.png";
/// The gap glow's texture.
pub const GAP_GLOW_TEXTURE: &str = "Content/Lights/pointlight_rays.png";

// Matches original behaviour: the halo is 512 units wide and its strength
// is 0.3 minus the ambient brightness (§4.5 step 4).
const HALO_SIZE: f32 = 512.0;
const HALO_BASE: f32 = 0.3;
// Matches original behaviour: the gap glow's minimum HSV value, size and
// colour ranges (§8.3).
const GLOW_MIN_VALUE: f32 = 0.4;
const GLOW_SCALE: [f32; 2] = [0.5, 2.0];
const GLOW_COLOR: [f32; 2] = [0.5, 1.0];
/// Abyssal's reading (UNVERIFIED, the spec names no noise input): the
/// glow's noise advances this many units per second from the gap's phase.
const GLOW_NOISE_SPEED: f32 = 0.5;

/// A whole texture of the scene: index and size in texels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WholeTexture {
    /// Index into the scene's textures.
    pub index: u32,
    /// Size in texels.
    pub size: [f32; 2],
}

/// The halo's strength: `0.3 − mean(ambient rgb)`, at least 0. It is the
/// colour on every channel, alpha included, so the additive blend adds its
/// square times the texture.
pub fn halo_strength(ambient: [f32; 4]) -> f32 {
    (HALO_BASE - (ambient[0] + ambient[1] + ambient[2]) / 3.0).max(0.0)
}

/// A sprite covering `size` world units centred at `centre`, turned by
/// `rotation` (clockwise on screen), showing the whole texture.
fn centred(
    texture: WholeTexture,
    centre: [f32; 2],
    size: [f32; 2],
    rotation: f32,
    color: [f32; 4],
) -> SceneSprite {
    SceneSprite {
        texture: texture.index,
        sprite: WorldSprite {
            pivot: centre,
            offset: [-size[0] / 2.0, -size[1] / 2.0],
            size,
            rotation,
            light: 0.0,
            src: [0.0, 0.0, texture.size[0], texture.size[1]],
            color,
            body: 0.0,
            pad: [0.0; 3],
        },
    }
}

/// The halo sprite at `centre`; none when the ambient is bright enough.
pub fn halo_sprite(
    texture: WholeTexture,
    centre: [f32; 2],
    ambient: [f32; 4],
) -> Option<SceneSprite> {
    let k = halo_strength(ambient);
    (k > 0.0).then(|| centred(texture, centre, [HALO_SIZE; 2], 0.0, [k; 4]))
}

/// `rgb` with its HSV value raised to at least `min` (hue and saturation
/// kept: the channels scale together; black becomes grey `min`).
pub fn raise_value(rgb: [f32; 3], min: f32) -> [f32; 3] {
    let v = rgb[0].max(rgb[1]).max(rgb[2]);
    if v >= min {
        rgb
    } else if v <= 0.0 {
        [min; 3]
    } else {
        rgb.map(|c| c * min / v)
    }
}

/// The gap glow's colour: the ambient with its value raised to 0.4, all
/// channels (alpha too) × `lerp(0.5, 1, n)`.
pub fn gap_glow_color(ambient: [f32; 4], n: f32) -> [f32; 4] {
    let [r, g, b] = raise_value([ambient[0], ambient[1], ambient[2]], GLOW_MIN_VALUE);
    let k = lerp(GLOW_COLOR[0], GLOW_COLOR[1], n);
    [r * k, g * k, b * k, ambient[3] * k]
}

/// The gap glow sprite over a gap rect (x, top, width, height, drawn
/// frame): the gap size × `lerp(0.5, 2, n[0])`, turned by `n[1] · 2π`,
/// coloured with `n[2]`.
pub fn gap_glow_sprite(
    texture: WholeTexture,
    rect: [f32; 4],
    n: [f32; 3],
    ambient: [f32; 4],
) -> SceneSprite {
    let [x, top, w, h] = rect;
    let s = lerp(GLOW_SCALE[0], GLOW_SCALE[1], n[0]);
    centred(
        texture,
        [x + w / 2.0, top - h / 2.0],
        [w * s, h * s],
        n[1] * std::f32::consts::TAU,
        gap_glow_color(ambient, n[2]),
    )
}

/// The three noise values of a gap's glow at time `t` (s): Perlin noise
/// along the gap's own phase (its unsynced draw, `hull-water.md` §11), one sample per use (size, rotation, colour).
pub fn glow_noise(phase: f32, t: f32) -> [f32; 3] {
    let u = f64::from(phase * 255.0 + t * GLOW_NOISE_SPEED);
    [0.0, 1.0, 2.0].map(|z| noise01(u, u / 2.0, z) as f32)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The glow textures of the scene.
#[derive(Debug, Clone, Copy, Default)]
pub struct GlowViews {
    halo: Option<WholeTexture>,
    gap: Option<WholeTexture>,
}

impl GlowViews {
    /// The glows with their scene textures (a missing texture turns its
    /// glow off).
    pub fn new(halo: Option<(u32, [f32; 2])>, gap: Option<(u32, [f32; 2])>) -> Self {
        let whole =
            |t: Option<(u32, [f32; 2])>| t.map(|(index, size)| WholeTexture { index, size });
        Self {
            halo: whole(halo),
            gap: whole(gap),
        }
    }

    /// The halos of this frame: around `controlled` (its drawn position),
    /// else around every living human aboard a submarine.
    pub fn halos(
        &self,
        sim: &Simulation,
        controlled: Option<EntityId>,
        ambient: [f32; 4],
        draw_position: &dyn Fn(&abyssal_sim::sim::characters::CharacterSnapshot) -> [f32; 2],
    ) -> Vec<SceneSprite> {
        let Some(texture) = self.halo else {
            return Vec::new();
        };
        let all = abyssal_sim::sim::characters::snapshot(sim.world());
        all.iter()
            .filter(|c| match controlled {
                Some(id) => c.id == id,
                None => c.alive && c.submarine.is_some() && c.species.eq_ignore_ascii_case("human"),
            })
            .filter_map(|c| halo_sprite(texture, draw_position(c), ambient))
            .collect()
    }

    /// The gap glows of this frame: every open breach gap of the damaged
    /// walls `walls` that leads outside (one linked hull). `origin` gives a
    /// submarine's origin in the drawn frame; `t` is the view time (s).
    pub fn gap_glows(
        &self,
        sim: &Simulation,
        walls: &[EntityId],
        ambient: [f32; 4],
        t: f32,
        origin: &dyn Fn(usize) -> [f32; 2],
    ) -> Vec<SceneSprite> {
        let Some(texture) = self.gap else {
            return Vec::new();
        };
        let world = sim.world();
        walls
            .iter()
            .filter_map(|&id| sim.wall(id))
            .flat_map(|w| w.sections.iter().filter_map(|s| s.gap))
            .filter_map(|e| world.get::<GapState>(e))
            .filter(|g| g.open_value() > 0.0 && g.links.len() < 2)
            .map(|g| {
                let o = origin(g.sub);
                let r = g.rect;
                let rect = [o[0] + r.x as f32, o[1] + r.y as f32, r.w as f32, r.h as f32];
                // The phase the gap drew from the unsynced stream when it
                // was made (`hull-water.md` §11).
                gap_glow_sprite(texture, rect, glow_noise(g.glow_phase, t), ambient)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the halo adds to the light map at its centre (texture value 1):
    /// the colour times its own alpha in the additive blend.
    fn halo_peak(ambient: [f32; 4]) -> f32 {
        let k = halo_strength(ambient);
        k * k
    }

    const TEX: WholeTexture = WholeTexture {
        index: 3,
        size: [1024.0, 1024.0],
    };

    #[test]
    fn halo_follows_the_ambient() {
        // Cold Caverns ambient 4,6,8: strength 0.3 − 6/255.
        let ambient = [4.0 / 255.0, 6.0 / 255.0, 8.0 / 255.0, 1.0];
        let k = halo_strength(ambient);
        assert!((k - (0.3 - 6.0 / 255.0)).abs() < 1e-6);
        // The added value is k² (colour × alpha in the additive blend):
        // about 19.5/255 at the centre (spec: ≈ 0.076).
        assert!((halo_peak(ambient) * 255.0 - 19.49).abs() < 0.05);
        let s = halo_sprite(TEX, [10.0, 20.0], ambient).expect("dark ambient");
        assert_eq!(s.texture, 3);
        assert_eq!(s.sprite.size, [512.0, 512.0]);
        assert_eq!(s.sprite.offset, [-256.0, -256.0]);
        assert_eq!(s.sprite.pivot, [10.0, 20.0]);
        assert_eq!(s.sprite.src, [0.0, 0.0, 1024.0, 1024.0]);
        assert_eq!(s.sprite.color, [k; 4]);
        // A bright ambient (mean ≥ 0.3) gives no halo.
        assert!(halo_sprite(TEX, [0.0; 2], [0.4, 0.3, 0.2, 1.0]).is_none());
        assert_eq!(halo_strength([1.0; 4]), 0.0);
    }

    #[test]
    fn gap_glow_colour_raises_the_value() {
        // 4,6,8: value 8/255 → 0.4, hue kept (ratios 0.5 : 0.75 : 1).
        let ambient = [4.0 / 255.0, 6.0 / 255.0, 8.0 / 255.0, 1.0];
        let c = gap_glow_color(ambient, 1.0);
        assert!(
            (c[0] - 0.2).abs() < 1e-6 && (c[1] - 0.3).abs() < 1e-6 && (c[2] - 0.4).abs() < 1e-6
        );
        assert_eq!(c[3], 1.0);
        let dim = gap_glow_color(ambient, 0.0);
        assert!((dim[2] - 0.2).abs() < 1e-6 && (dim[3] - 0.5).abs() < 1e-6);
        // Already bright enough: unchanged; black: grey.
        assert_eq!(raise_value([0.5, 0.1, 0.0], 0.4), [0.5, 0.1, 0.0]);
        assert_eq!(raise_value([0.0; 3], 0.4), [0.4; 3]);
    }

    #[test]
    fn gap_glow_sprite_covers_the_gap() {
        let ambient = [0.0, 0.0, 0.0, 1.0];
        let s = gap_glow_sprite(TEX, [100.0, 50.0, 40.0, 120.0], [0.0, 0.25, 1.0], ambient);
        assert_eq!(s.sprite.pivot, [120.0, -10.0], "centre of the gap");
        assert_eq!(s.sprite.size, [20.0, 60.0], "× 0.5 at noise 0");
        assert_eq!(s.sprite.offset, [-10.0, -30.0]);
        assert!((s.sprite.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let big = gap_glow_sprite(TEX, [0.0, 0.0, 40.0, 120.0], [1.0, 0.0, 0.0], ambient);
        assert_eq!(big.sprite.size, [80.0, 240.0], "× 2 at noise 1");
    }

    /// A hull over a 200-health shell wall (hand-written fixture).
    fn breach_sim() -> Simulation {
        use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let doc = abyssal_xml::Document::parse(
            r#"<prefabs><shell identifier="shell" body="true" resizehorizontal="true" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></shell></prefabs>"#,
        )
        .expect("prefabs");
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        }]);
        let sub = abyssal_xml::Document::parse(
            r#"<Submarine name="Glow" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,400,800,400"/>
  <Structure ID="2" name="" identifier="shell" rect="-400,0,800,32"/>
</Submarine>"#,
        )
        .expect("sub");
        let mut world = abyssal_sim::World::new();
        world
            .load_submarine(&sub.root, &prefabs, [0.0; 2])
            .expect("loads");
        Simulation::new(&world, &prefabs, abyssal_sim::SimOptions::default())
    }

    #[test]
    fn gap_glow_only_at_open_breaches() {
        let mut sim = breach_sim();
        let glows = GlowViews::new(None, Some((5, [1024.0, 1024.0])));
        let wall = [EntityId(2)];
        let origin = |_: usize| [0.0; 2];
        let ambient = [0.1, 0.1, 0.1, 1.0];
        assert!(
            glows
                .gap_glows(&sim, &wall, ambient, 0.0, &origin)
                .is_empty()
        );
        assert!(sim.damage_wall_section(EntityId(2), 0, 200.0, None));
        let out = glows.gap_glows(&sim, &wall, ambient, 0.0, &origin);
        assert_eq!(out.len(), 1, "one breach to the outside");
        assert_eq!(out[0].texture, 5);
        // Centred on the breach gap's rect (the load recentres the sub).
        let e = sim
            .wall(EntityId(2))
            .and_then(|w| w.sections[0].gap)
            .expect("gap");
        let r = sim.world().get::<GapState>(e).expect("gap state").rect;
        let centre = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 - r.h as f32 / 2.0];
        assert_eq!(out[0].sprite.pivot, centre);
        // The sprite follows the phase the gap drew when it was made.
        let phase = sim.world().get::<GapState>(e).expect("gap").glow_phase;
        let expected = gap_glow_sprite(
            WholeTexture {
                index: 5,
                size: [1024.0, 1024.0],
            },
            [r.x as f32, r.y as f32, r.w as f32, r.h as f32],
            glow_noise(phase, 0.0),
            ambient,
        );
        assert_eq!(out[0], expected);
        // No texture: no glow.
        assert!(
            GlowViews::default()
                .gap_glows(&sim, &wall, ambient, 0.0, &origin)
                .is_empty()
        );
    }

    #[test]
    fn glow_noise_is_smooth_and_in_range() {
        let phase = 0.37;
        assert_ne!(
            glow_noise(phase, 1.0),
            glow_noise(0.81, 1.0),
            "the phase shifts the noise"
        );
        let a = glow_noise(phase, 1.0);
        let b = glow_noise(phase, 1.0 + 1.0 / 60.0);
        for i in 0..3 {
            assert!((0.0..=1.0).contains(&a[i]));
            assert!((a[i] - b[i]).abs() < 0.05, "one frame changes little");
        }
    }
}
