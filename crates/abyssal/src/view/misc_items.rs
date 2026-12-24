// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Client visuals of the discharge coil and of propulsion: smoke at every
//! arc node and sparks along every arc segment and from every hit
//! character to its node; the arc sprites while the arc is visible; one
//! propulsion particle per use.
//!
//! Rules: `docs/specs/misc-item-components.md` §2.13 (discharge particles
//! and arc drawing), §2.5 (the per-update frame offset), §5.2 step 10
//! (propulsion particle). Sounds come from the simulation's use events and
//! status-effect hooks (`view/audio`).

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::weapons::WeaponDefs;
use abyssal_render::world::{SceneSprite, WorldSprite};
use abyssal_sim::EntityId;
use abyssal_sim::sim::misc_items::{ArcNode, ArcSnapshot, MiscEvent};

use super::particles::{Env, ParticleSystem, Spawn};

/// The discharger's client properties (§2.1), instance values not kept
/// (the prefab's are used).
#[derive(Debug, Clone, PartialEq)]
struct DischargeLook {
    spark: String,
    spark_size: [f32; 2],
    spark_color: [u8; 4],
    spark_interval: f32,
    spark_lifetime: f32,
    smoke: String,
    smoke_size: [f32; 2],
    arc: ArcLook,
}

/// How the arc sprites look (§2.1 client attributes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcLook {
    /// `ElectricityScale`.
    pub scale: [f32; 2],
    /// `ElectricityScaleRandomMultiplier`: the range of the random width
    /// factor.
    pub random: [f32; 2],
    /// `ElectricityColor1`.
    pub color1: [u8; 4],
    /// `ElectricityColor2`.
    pub color2: [u8; 4],
}

impl Default for ArcLook {
    fn default() -> Self {
        Self {
            scale: [1.0, 1.0],
            random: [0.5, 2.0],
            color1: [173, 216, 230, 255],
            color2: [255, 255, 255, 255],
        }
    }
}

/// The arc sprite sheet (§2.13): 4 × 4 frames of 128 × 128.
pub const ELECTRICITY_TEXTURE: &str = "Content/Lights/Electricity.png";
/// Frame size of the sheet (texels).
const ARC_FRAME: f32 = 128.0;
/// Frames per sheet row.
const ARC_COLUMNS: usize = 4;
/// Frames in the sheet.
const ARC_FRAMES: usize = 16;

/// The arc sprites of one discharger's nodes (§2.13), in node order: for
/// every node with a drawn length > 1, frame `(i + frame_offset) mod 16`,
/// pivot at the node (`place` moves simulation points into the drawn
/// frame), origin at the frame's top centre, turned so the sprite runs
/// from the node towards its parent, `length` long and
/// `min(length ÷ 128, 1) × U(random)` frames wide, both × the look's scale;
/// the colour mixes the two colours by a fresh `U(0, 1)`. `uniform` gives
/// `U(0, 1)` draws, two per sprite (colour first, then width).
pub fn arc_quads(
    nodes: &[ArcNode],
    look: &ArcLook,
    frame_offset: usize,
    texture: u32,
    uniform: &mut dyn FnMut() -> f32,
    place: &dyn Fn([f32; 2]) -> [f32; 2],
) -> Vec<SceneSprite> {
    let mut out = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if n.length <= 1.0 {
            continue;
        }
        let frame = (i + frame_offset) % ARC_FRAMES;
        let src = [
            (frame % ARC_COLUMNS) as f32 * ARC_FRAME,
            (frame / ARC_COLUMNS) as f32 * ARC_FRAME,
            ARC_FRAME,
            ARC_FRAME,
        ];
        let t = uniform();
        // Byte colours mix with truncation (`world-rendering.md` §1.2).
        let color = std::array::from_fn(|k| {
            let (a, b) = (f32::from(look.color1[k]), f32::from(look.color2[k]));
            (a + (b - a) * t).clamp(0.0, 255.0).trunc() / 255.0
        });
        let u = uniform();
        let width = (n.length / ARC_FRAME).min(1.0)
            * (look.random[0] + (look.random[1] - look.random[0]) * u);
        let size = [
            ARC_FRAME * width * look.scale[0],
            ARC_FRAME * (n.length / ARC_FRAME) * look.scale[1],
        ];
        out.push(SceneSprite {
            texture,
            sprite: WorldSprite {
                pivot: place(n.position),
                // Origin (0.5, 0) of the frame.
                offset: [-size[0] / 2.0, 0.0],
                size,
                rotation: -n.angle - std::f32::consts::FRAC_PI_2,
                light: 0.0,
                body: 0.0,
                pad: [0.0; 3],
                src,
                color,
            },
        });
    }
    out
}

impl ArcLook {
    fn read(el: &abyssal_xml::Element) -> Self {
        let d = Self::default();
        let v = |n: &str, d: [f32; 2]| {
            el.attr(n)
                .and_then(|v| abyssal_xml::values::parse_vec2(v).ok())
                .unwrap_or(d)
        };
        let c = |n: &str, d: [u8; 4]| {
            el.attr(n)
                .map_or(d, abyssal_xml::color::parse_color_or_white)
        };
        Self {
            scale: v("electricityscale", d.scale),
            random: v("electricityscalerandommultiplier", d.random),
            color1: c("electricitycolor1", d.color1),
            color2: c("electricitycolor2", d.color2),
        }
    }
}

impl DischargeLook {
    fn read(el: &abyssal_xml::Element) -> Self {
        let f = |n: &str, d: f32| {
            el.attr(n)
                .and_then(|v| abyssal_xml::values::parse_f32(v).ok())
                .unwrap_or(d)
        };
        let v = |n: &str, d: [f32; 2]| {
            el.attr(n)
                .and_then(|v| abyssal_xml::values::parse_vec2(v).ok())
                .unwrap_or(d)
        };
        Self {
            spark: el
                .attr("sparkparticle")
                .unwrap_or("ElectricShock")
                .to_owned(),
            spark_size: v("sparkparticlesize", [0.3, 0.3]),
            spark_color: el
                .attr("sparkparticlecolormultiplier")
                .map_or([255; 4], abyssal_xml::color::parse_color_or_white),
            spark_interval: f("sparkparticleinterval", 50.0),
            spark_lifetime: f("sparkparticlelifetime", 0.0),
            smoke: el.attr("smokeparticle").unwrap_or("swirlysmoke").to_owned(),
            smoke_size: v("smokeparticlesize", [1.0, 1.0]),
            arc: ArcLook::read(el),
        }
    }
}

/// The discharge and propulsion visuals of the view.
#[derive(Debug, Default)]
pub struct MiscVisuals {
    looks: HashMap<(usize, usize, Option<usize>), DischargeLook>,
    propulsion: HashMap<(usize, usize), String>,
    /// The sprite frame offset of each visible arc (item, component) and
    /// the tick it was drawn for (§2.5: a new one every update).
    frames: HashMap<(EntityId, usize), (u64, usize)>,
    /// The client's own draws for the arcs (frame offsets, colours, widths).
    rng: fastrand::Rng,
}

impl MiscVisuals {
    /// How a discharge looks, with what the ammunition of its turret
    /// changes (`docs/specs/home-harbor/08-devices.md` §4).
    fn look(
        &mut self,
        prefabs: &MapPrefabs,
        [prefab, component]: [usize; 2],
        ammo: Option<usize>,
    ) -> DischargeLook {
        let read = || {
            let item = prefabs.items.get(prefab);
            let own = item.and_then(|p| p.components.get(component));
            let mut look = DischargeLook::read(own.map_or(&empty(), |c| &c.element));
            let ammo = ammo.and_then(|a| prefabs.items.get(a));
            if let Some(a) = ammo.and_then(|p| WeaponDefs::parse(p).turret_ammo) {
                let arc = &mut look.arc;
                arc.color1 = a.arcs.colors[0].unwrap_or(arc.color1);
                arc.color2 = a.arcs.colors[1].unwrap_or(arc.color2);
                arc.scale = a.arcs.scale.unwrap_or(arc.scale);
                look.spark_color = a.arcs.sparks.unwrap_or(look.spark_color);
            }
            look
        };
        let key = (prefab, component, ammo);
        self.looks.entry(key).or_insert_with(read).clone()
    }

    /// The arc sprites of every visible discharge this frame (§2.13), with
    /// the sheet's scene texture; `tick` is the simulation tick (a new frame
    /// offset per update), `place` moves simulation points into the drawn
    /// frame. Empty without the texture.
    pub fn arc_sprites(
        &mut self,
        arcs: &[ArcSnapshot],
        prefabs: &MapPrefabs,
        texture: Option<u32>,
        tick: u64,
        place: &dyn Fn([f32; 2]) -> [f32; 2],
    ) -> Vec<SceneSprite> {
        self.frames
            .retain(|k, _| arcs.iter().any(|a| (a.item, a.component) == *k));
        let Some(texture) = texture else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for a in arcs {
            let look = self.look(prefabs, [a.prefab, a.component], a.ammo).arc;
            let rng = &mut self.rng;
            let entry = self
                .frames
                .entry((a.item, a.component))
                .or_insert((tick, rng.usize(..ARC_FRAMES)));
            if entry.0 != tick {
                *entry = (tick, rng.usize(..ARC_FRAMES));
            }
            let offset = entry.1;
            out.extend(arc_quads(
                &a.nodes,
                &look,
                offset,
                texture,
                &mut || rng.f32(),
                place,
            ));
        }
        out
    }

    /// Particles of this tick's events.
    pub fn tick(
        &mut self,
        events: &[MiscEvent],
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        env: &Env,
    ) {
        for e in events {
            match e {
                MiscEvent::Discharged {
                    prefab,
                    component,
                    nodes,
                    hits,
                    ammo,
                    ..
                } => {
                    let look = self.look(prefabs, [*prefab, *component], *ammo);
                    discharge(&look, nodes, hits, particles, env);
                }
                MiscEvent::PropulsionParticle {
                    prefab,
                    component,
                    position,
                    angle,
                    ..
                } => {
                    let name = self
                        .propulsion
                        .entry((*prefab, *component))
                        .or_insert_with(|| {
                            prefabs
                                .items
                                .get(*prefab)
                                .and_then(|p| p.components.get(*component))
                                .and_then(|c| c.element.attr("particles"))
                                .unwrap_or_default()
                                .to_owned()
                        })
                        .clone();
                    if let Some(p) = particles.prefab_index(&name) {
                        let spawn = Spawn {
                            rotation: *angle,
                            ..Spawn::at(p, *position, [0.0; 2])
                        };
                        particles.create(env, spawn);
                    }
                }
                _ => {}
            }
        }
    }
}

fn empty() -> abyssal_xml::Element {
    abyssal_xml::Element {
        name: String::new(),
        attributes: Vec::new(),
        children: Vec::new(),
        text: None,
        tail: None,
        line: 0,
    }
}

/// §2.13: smoke at every node, sparks along every segment from the
/// parent, then sparks from every hit character to its node.
fn discharge(
    look: &DischargeLook,
    nodes: &[ArcNode],
    hits: &[([f32; 2], usize)],
    particles: &mut ParticleSystem,
    env: &Env,
) {
    if let Some(smoke) = particles.prefab_index(&look.smoke) {
        for n in nodes {
            if let Some(i) = particles.create(env, Spawn::at(smoke, n.position, [0.0; 2]))
                && let Some(p) = particles.particle_mut(i)
            {
                p.size = [
                    p.size[0] * look.smoke_size[0],
                    p.size[1] * look.smoke_size[1],
                ];
            }
        }
    }
    if look.spark_interval <= 0.0 {
        return;
    }
    let Some(spark) = particles.prefab_index(&look.spark) else {
        return;
    };
    let mut segments: Vec<([f32; 2], [f32; 2])> = nodes
        .iter()
        .filter_map(|n| {
            n.parent
                .and_then(|p| nodes.get(p))
                .map(|p| (p.position, n.position))
        })
        .collect();
    segments.extend(
        hits.iter()
            .filter_map(|(at, n)| nodes.get(*n).map(|n| (*at, n.position))),
    );
    for (a, b) in segments {
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        if d <= 0.0 {
            continue;
        }
        let mut x = 0.0;
        while x < d {
            let t = x / d;
            let at = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if let Some(i) = particles.create(env, Spawn::at(spark, at, [0.0; 2]))
                && let Some(p) = particles.particle_mut(i)
            {
                p.size = [
                    p.size[0] * look.spark_size[0],
                    p.size[1] * look.spark_size[1],
                ];
                if look.spark_lifetime > 0.0 {
                    p.lifetime_left = look.spark_lifetime;
                    p.lifetime_total = look.spark_lifetime;
                }
                if look.spark_color != [255; 4] {
                    for (c, m) in p.color.iter_mut().zip(look.spark_color) {
                        *c = ((u16::from(*c) * u16::from(m)) / 255) as u8;
                    }
                }
            }
            x += look.spark_interval;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(position: [f32; 2], parent: Option<usize>, length: f32, angle: f32) -> ArcNode {
        ArcNode {
            position,
            parent,
            length,
            angle,
        }
    }

    #[test]
    fn arc_quads_run_from_each_node_to_its_parent() {
        // Root at 0; node 1 is 256 px right of it (parent − node points
        // left: angle π); node 2 is 64 px above node 1 (angle −π/2); node 3
        // has a length of 1 and draws nothing.
        let nodes = [
            node([0.0, 0.0], None, 0.0, 0.0),
            node([256.0, 0.0], Some(0), 256.0, std::f32::consts::PI),
            node([256.0, 64.0], Some(1), 64.0, -std::f32::consts::FRAC_PI_2),
            node([300.0, 64.0], Some(2), 1.0, 0.0),
        ];
        let look = ArcLook::default();
        // U = 0.5 for colour and width.
        let quads = arc_quads(&nodes, &look, 15, 7, &mut || 0.5, &|p| [p[0] - 10.0, p[1]]);
        assert_eq!(quads.len(), 2, "only nodes longer than 1 px");
        let a = quads[0].sprite;
        assert_eq!(quads[0].texture, 7);
        assert_eq!(a.pivot, [246.0, 0.0], "at the node, in the drawn frame");
        // Frame (1 + 15) mod 16 = 0, frame (2 + 15) mod 16 = 1.
        assert_eq!(a.src, [0.0, 0.0, 128.0, 128.0]);
        assert_eq!(quads[1].sprite.src, [128.0, 0.0, 128.0, 128.0]);
        // Width: min(256/128, 1) × U(0.5, 2) at 0.5 = 1.25 frames; length
        // 256; origin at the top centre.
        assert_eq!(a.size, [160.0, 256.0]);
        assert_eq!(a.offset, [-80.0, 0.0]);
        // The quad's local +y (screen) axis, turned clockwise by the
        // rotation, points from the node to its parent (world: left).
        let dir = |r: f32| [-r.sin(), -r.cos()]; // world (Y up)
        let d = dir(a.rotation);
        assert!((d[0] + 1.0).abs() < 1e-5 && d[1].abs() < 1e-5, "{d:?}");
        let d = dir(quads[1].sprite.rotation);
        assert!(
            d[0].abs() < 1e-5 && (d[1] + 1.0).abs() < 1e-5,
            "down: {d:?}"
        );
        // A short arc is narrower: min(64/128, 1) × 1.25 = 0.625 frames.
        assert_eq!(quads[1].sprite.size, [80.0, 64.0]);
        // Colour: halfway between (173,216,230) and white, truncated.
        let c = a.color;
        assert_eq!(
            [c[0] * 255.0, c[1] * 255.0, c[2] * 255.0, c[3] * 255.0].map(f32::round),
            [214.0, 235.0, 242.0, 255.0]
        );
    }

    #[test]
    fn arc_look_reads_the_client_attributes() {
        let doc = abyssal_xml::Document::parse(
            r#"<ElectricalDischarger electricityscale="2,0.5" electricityscalerandommultiplier="1,1" electricitycolor1="255,0,0,255"/>"#,
        )
        .expect("xml");
        let look = ArcLook::read(&doc.root);
        assert_eq!(look.scale, [2.0, 0.5]);
        assert_eq!(look.random, [1.0, 1.0]);
        assert_eq!(look.color1, [255, 0, 0, 255]);
        assert_eq!(look.color2, [255; 4], "default");
        let nodes = [
            node([0.0, 0.0], None, 0.0, 0.0),
            node([0.0, 64.0], Some(0), 64.0, -std::f32::consts::FRAC_PI_2),
        ];
        let q = arc_quads(&nodes, &look, 0, 0, &mut || 0.0, &|p| p);
        assert_eq!(
            q[0].sprite.size,
            [128.0, 32.0],
            "scaled by ElectricityScale"
        );
        assert_eq!(q[0].sprite.color, [1.0, 0.0, 0.0, 1.0], "U = 0: colour 1");
    }

    #[test]
    fn frame_offsets_change_every_tick_and_forget_finished_arcs() {
        let arc = ArcSnapshot {
            item: EntityId(5),
            prefab: 0,
            component: 0,
            ammo: None,
            nodes: vec![
                node([0.0, 0.0], None, 0.0, 0.0),
                node([0.0, 64.0], Some(0), 64.0, 0.0),
            ],
        };
        let prefabs = MapPrefabs::default();
        let mut v = MiscVisuals::default();
        let first = v.arc_sprites(std::slice::from_ref(&arc), &prefabs, Some(3), 10, &|p| p);
        assert_eq!(first.len(), 1);
        let again = v.arc_sprites(std::slice::from_ref(&arc), &prefabs, Some(3), 10, &|p| p);
        assert_eq!(
            first[0].sprite.src, again[0].sprite.src,
            "same tick, same frame"
        );
        assert!(v.arc_sprites(&[], &prefabs, Some(3), 11, &|p| p).is_empty());
        assert!(v.frames.is_empty(), "finished arcs are forgotten");
        assert!(
            v.arc_sprites(std::slice::from_ref(&arc), &prefabs, None, 12, &|p| p)
                .is_empty(),
            "no texture, no sprites"
        );
    }
}
