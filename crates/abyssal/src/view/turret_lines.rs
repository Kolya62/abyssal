// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lines turrets point and burn with (Home & Harbor): glowing pictures
//! stretched from the muzzle to where the line ends, and the sound of a
//! line that a torpedo follows.
//!
//! Rules: `docs/specs/home-harbor/08-devices.md` §1.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::particles::ParticlePrefabs;
use abyssal_content::prefabs::sprite::parse_sprite;
use abyssal_content::prefabs::weapons::{LineDef, WeaponDefs};
use abyssal_content::prefabs::{SpriteDef, TextureContext};
use abyssal_content::round_sound::{RoundSound, parse_round_sound};
use abyssal_core::collections::HashMap;
use abyssal_render::world::{SceneSprite, WHITE_TEXTURE, WorldSprite};
use abyssal_sim::EntityId;
use abyssal_sim::sim::weapons::guide::LineView;

use super::items::ropes::quad;
use super::scene::SceneBuilder;

/// The thinnest a line gets (px on the screen).
const THINNEST: f32 = 5.0;

/// A picture in the scene: its texture and source rectangle.
type Picture = (u32, [f32; 4]);

/// How the line of one turret looks and sounds.
#[derive(Debug, Clone)]
struct Look {
    def: LineDef,
    line: Option<Picture>,
    hit: Option<(Picture, SpriteDef)>,
    followed: Option<RoundSound>,
}

/// The lines of every kind of turret.
#[derive(Debug, Default)]
pub struct TurretLines {
    looks: HashMap<usize, Look>,
    /// Pictures of particles that ammunition draws the line with.
    particles: HashMap<String, Picture>,
}

impl TurretLines {
    /// Registers the pictures of all lines of the content.
    pub fn new(
        builder: &mut SceneBuilder<'_>,
        prefabs: &MapPrefabs,
        particles: &ParticlePrefabs,
        resolve: &dyn Fn(&str) -> Option<std::path::PathBuf>,
    ) -> Self {
        let mut out = Self::default();
        for (i, p) in prefabs.items.iter().enumerate() {
            let named = |name: &str| {
                let mut all = p.components.iter();
                all.any(|c| c.name.eq_ignore_ascii_case(name))
            };
            if named("turretammo")
                && let Some(ammo) = WeaponDefs::parse(p).turret_ammo
                && let Some(name) = ammo.line.particle
                && let Some(sprite) = particles.get(&name).and_then(|p| p.sprites.first())
                && let Some(picture) = builder.sprite_texture(&sprite.sprite)
            {
                out.particles.insert(name, picture);
            }
            if !named("linedrawer") {
                continue;
            }
            let Some(def) = WeaponDefs::parse(p).line else {
                continue;
            };
            let ctx = TextureContext {
                folder: "",
                resolve,
            };
            let el = &p.components[def.component].element;
            let picture = |name: &str| {
                let child = el.children.iter().find(|c| c.is(name))?;
                parse_sprite(child, ctx, false).ok()
            };
            let line = picture("linesprite").and_then(|s| builder.sprite_texture(&s));
            let hit = picture("hitsprite").and_then(|s| Some((builder.sprite_texture(&s)?, s)));
            // The original never tells a line that ends on a target from
            // one that does not: only this one of its two sounds plays.
            let sound = el.children.iter().find(|c| c.is("nottargetedsound"));
            let sound = sound.and_then(|c| parse_round_sound(c, resolve, &mut Vec::new()));
            let look = Look {
                def,
                line,
                hit,
                followed: sound,
            };
            out.looks.insert(i, look);
        }
        out
    }

    /// The pictures of the lines that shine now; `place` moves points of
    /// the simulation into the drawn frame.
    pub fn sprites(
        &self,
        lines: &[LineView],
        zoom: f32,
        place: &dyn Fn([f32; 2]) -> [f32; 2],
    ) -> Vec<SceneSprite> {
        let mut out = Vec::new();
        for l in lines {
            let Some(look) = self.looks.get(&l.prefab) else {
                continue;
            };
            let other = l.look.as_ref();
            let color = other.and_then(|o| o.color).unwrap_or(look.def.color);
            let color = color.map(|c| f32::from(c) / 255.0);
            let factor = other.map_or(1.0, |o| o.width);
            let width = (look.def.width * factor).max(THINNEST / zoom.max(0.001));
            let particle = other.and_then(|o| self.particles.get(o.particle.as_ref()?));
            let white = (WHITE_TEXTURE, [0.0, 0.0, 1.0, 1.0]);
            let (texture, src) = particle.copied().or(look.line).unwrap_or(white);
            let [from, to] = l.ends.map(place);
            let line = quad(from, to, width.trunc().max(1.0), src, color);
            out.extend(line.map(|sprite| SceneSprite { texture, sprite }));
            if let Some(((texture, src), sprite)) = &look.hit {
                let size = [src[2], src[3]];
                let sprite = WorldSprite {
                    pivot: to,
                    offset: [-sprite.origin[0] * size[0], -sprite.origin[1] * size[1]],
                    size,
                    rotation: (from[1] - to[1]).atan2(to[0] - from[0]),
                    light: 0.0,
                    body: 0.0,
                    pad: [0.0; 3],
                    src: *src,
                    color,
                };
                out.push(SceneSprite {
                    texture: *texture,
                    sprite,
                });
            }
        }
        out
    }

    /// The sound of the line that the torpedoes of `who` follow, while
    /// they are at the turret: its turret, where it sounds and what.
    pub fn followed(
        &self,
        lines: &[LineView],
        who: Option<EntityId>,
    ) -> Option<(EntityId, [f32; 2], &RoundSound)> {
        let mut mine = lines.iter().filter(|l| l.followed && l.gunner.is_some());
        let line = mine.find(|l| l.gunner == who)?;
        let sound = self.looks.get(&line.prefab)?.followed.as_ref()?;
        Some((line.item, line.ends[0], sound))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ammunition_changes_how_a_line_looks() {
        let el = abyssal_xml::Document::parse(
            r#"<LineDrawer range="100" width="40" color="255,0,0,255"/>"#,
        );
        let el = el.expect("xml").root;
        let look = Look {
            def: LineDef::parse(&el, 0, None),
            line: Some((3, [0.0, 0.0, 16.0, 16.0])),
            hit: None,
            followed: None,
        };
        let mut lines = TurretLines::default();
        lines.looks.insert(7, look);
        lines.particles.insert("green".into(), (9, [0.0; 4]));
        let mut view = LineView {
            item: EntityId(1),
            prefab: 7,
            component: 0,
            ends: [[10.0, 0.0], [110.0, 0.0]],
            followed: true,
            gunner: Some(EntityId(2)),
            look: None,
        };
        let draw = |v: &LineView, zoom| lines.sprites(std::slice::from_ref(v), zoom, &|p| p);
        let plain = draw(&view, 1.0);
        assert_eq!((plain.len(), plain[0].texture), (1, 3));
        assert_eq!(plain[0].sprite.size, [100.0, 40.0]);
        assert_eq!(plain[0].sprite.color, [1.0, 0.0, 0.0, 1.0]);
        // Far away it stays wide enough to be seen.
        assert_eq!(draw(&view, 0.05)[0].sprite.size[1], 100.0);
        view.look = Some(abyssal_content::prefabs::weapons::LineLook {
            color: Some([0, 255, 0, 255]),
            width: 0.5,
            particle: Some("green".into()),
        });
        let green = draw(&view, 1.0);
        assert_eq!((green[0].texture, green[0].sprite.size[1]), (9, 20.0));
        assert_eq!(green[0].sprite.color, [0.0, 1.0, 0.0, 1.0]);
        // Its sound belongs to the one at the turret, and there is none.
        assert!(lines.followed(&[view], Some(EntityId(2))).is_none());
    }
}
