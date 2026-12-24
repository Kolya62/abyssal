// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Nests of vermin in vents (Home & Harbor): a picture that grows with the
//! nest and trembles while it burns, and what flies off it.
//!
//! Rules: `docs/specs/home-harbor/08-devices.md` §7.

use std::path::{Path, PathBuf};

use abyssal_content::prefabs::particles::EmitterPrefab;
use abyssal_content::prefabs::sprite::parse_sprite;
use abyssal_content::prefabs::{MapPrefabs, SpriteDef, TextureContext};
use abyssal_core::collections::HashMap;
use abyssal_render::world::WorldSprite;
use abyssal_render::world::characters::CharacterSprite;
use abyssal_sim::sim::misc_items::MiscEvent;
use abyssal_sim::sim::misc_items::nest::NestView;
use abyssal_sim::{EntityId, Simulation};

use super::items::ItemFrame;
use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{Env, ParticleSystem};

/// How far a burning nest is off its place at most (px).
const TREMBLE: f32 = 2.0;
/// How fast it comes to rest (px/s).
const CALMS: f32 = 1.0;

/// How the nests of one kind of vent look.
#[derive(Debug, Clone, Default)]
struct Look {
    sprite: Option<SpriteDef>,
    /// What flies off while it burns, and when it is gone.
    hurt: Vec<EmitterPrefab>,
    gone: Vec<EmitterPrefab>,
}

/// The nests of the view.
#[derive(Debug, Default)]
pub struct Nests {
    looks: HashMap<(usize, usize), Look>,
    states: HashMap<(EntityId, usize), EmitterState>,
    trembling: HashMap<EntityId, [f32; 2]>,
    rng: fastrand::Rng,
}

/// The picture of a nest that has grown so far.
fn quad(sprite: &SpriteDef, at: [f32; 2], progress: f32) -> WorldSprite {
    let scale = (progress + 0.3) * 0.4;
    let size = sprite.source_size().map(|v| v * scale);
    WorldSprite {
        pivot: at,
        offset: [-sprite.origin[0] * size[0], -sprite.origin[1] * size[1]],
        size,
        rotation: 0.0,
        light: 0.0,
        body: 0.0,
        pad: [0.0; 3],
        src: sprite.source,
        color: [1.0; 4],
    }
}

impl Nests {
    fn look(
        &mut self,
        prefabs: &MapPrefabs,
        [prefab, component]: [usize; 2],
        resolve: &dyn Fn(&str) -> Option<PathBuf>,
    ) -> &Look {
        self.looks.entry((prefab, component)).or_insert_with(|| {
            let item = prefabs.items.get(prefab);
            let Some(c) = item.and_then(|p| p.components.get(component)) else {
                return Look::default();
            };
            let ctx = TextureContext {
                folder: "",
                resolve,
            };
            let named = |name: &str| {
                let all = c.element.children.iter().filter(|c| c.is(name));
                all.map(EmitterPrefab::parse).collect()
            };
            let picture = { c.element.children.iter() }.find(|c| c.is("infestationsprite"));
            Look {
                sprite: picture.and_then(|c| parse_sprite(c, ctx, false).ok()),
                hurt: named("damageparticle"),
                gone: named("deathparticle"),
            }
        })
    }

    /// One tick: what burns trembles and throws off bits.
    pub fn tick(
        &mut self,
        events: &[MiscEvent],
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
        resolve: &dyn Fn(&str) -> Option<PathBuf>,
    ) {
        for at in self.trembling.values_mut() {
            *at = at.map(|v| (v - CALMS * dt).max(0.0));
        }
        self.trembling.retain(|_, at| *at != [0.0; 2]);
        for e in events {
            let MiscEvent::NestHurt {
                item,
                prefab,
                component,
                position,
                gone,
            } = e
            else {
                continue;
            };
            let look = self.look(prefabs, [*prefab, *component], resolve);
            let list = if *gone { &look.gone } else { &look.hurt }.clone();
            for (i, em) in list.iter().enumerate() {
                let state = self.states.entry((*item, i)).or_default();
                let mut whole = EmitterState::default();
                let state = if *gone { &mut whole } else { state };
                emit(particles, env, em, state, &EmitCall::new(dt, *position));
            }
            if *gone {
                self.trembling.remove(item);
                self.states.retain(|(i, _), _| i != item);
            } else {
                let mut off = || (self.rng.f32() * 2.0 - 1.0) * TREMBLE;
                self.trembling.insert(*item, [off(), off()]);
            }
        }
    }

    /// Adds the nests to the drawn items, just in front of their vents.
    pub fn add_to(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        place: &dyn Fn([f32; 2]) -> [f32; 2],
        frame: &mut ItemFrame,
        resolve: &dyn Fn(&str) -> Option<PathBuf>,
        register: &mut dyn FnMut(&Path) -> u32,
    ) {
        let nests: Vec<NestView> = sim.nests();
        for n in &nests {
            let off = self.trembling.get(&n.item).copied().unwrap_or_default();
            let vent = prefabs.items.get(n.prefab).and_then(|p| p.sprite.as_ref());
            let depth = (vent.map_or(0.5, |s| s.depth) - 0.01).max(0.001);
            let look = self.look(prefabs, [n.prefab, n.component], resolve);
            let Some(sprite) = &look.sprite else { continue };
            let Some(texture) = sprite.texture.as_deref().map(&mut *register) else {
                continue;
            };
            let at = place(n.position);
            let s = CharacterSprite {
                texture,
                mask: None,
                depth,
                sprite: quad(sprite, [at[0] + off[0], at[1] + off[1]], n.progress),
            };
            if depth > 0.5 {
                frame.back.push(s);
            } else {
                frame.front.push(s);
            }
        }
        if !nests.is_empty() {
            frame.back.sort_by(|a, b| b.depth.total_cmp(&a.depth));
            frame.front.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nest_grows_around_its_middle() {
        let xml = r#"<InfestationSprite texture="a.png" sourcerect="0,0,100,200"/>"#;
        let el = abyssal_xml::Document::parse(xml).expect("xml").root;
        let ctx = TextureContext {
            folder: "",
            resolve: &|_| None,
        };
        let sprite = parse_sprite(&el, ctx, false).expect("a sprite");
        let small = quad(&sprite, [5.0, 7.0], 0.0);
        let big = quad(&sprite, [5.0, 7.0], 1.0);
        assert!((small.size[0] - 12.0).abs() < 1e-3, "{:?}", small.size);
        assert!((big.size[0] - 52.0).abs() < 1e-3 && (big.size[1] - 104.0).abs() < 1e-3);
        assert_eq!(big.pivot, [5.0, 7.0]);
        assert_eq!(big.offset, big.size.map(|v| -v / 2.0));
    }
}
