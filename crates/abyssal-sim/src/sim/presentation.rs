// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character properties that status effects write only for the client: how
//! muffled the wearer of a suit hears, whether a mask hides a face, whether
//! a character is invisible, and the wounds that drip. The effects set them
//! anew every tick; without them they return to normal here.
//!
//! Rules: `docs/specs/status-effects.md` §16.9, `docs/specs/world-audio.md`
//! §4.5 (low-pass multiplier), `docs/specs/character-info.md` §6 (hidden
//! faces), `docs/specs/character-health.md` §8.3 (blood particles). The
//! obstructed vision is in [`super::lights`].

use abyssal_core::collections::HashMap;

use bevy_ecs::prelude::{Entity, Res, ResMut, Resource, World};

use super::characters::Ragdoll;
use super::characters::health::{AfflictionRegistry, Healths};
use super::effects::{PropBags, Target, Value};
use super::{EntityIndex, STEP, Simulation};
use crate::EntityId;

const HIDE_FACE: &str = "hideface";
/// Matches original behaviour: lighter limbs show no heat
/// (`character-hud.md` §13.6).
const HEAT_MASS: f32 = 0.5;
const LOW_PASS: &str = "lowpassmultiplier";
const INVISIBLE: &str = "invisibletimer";
const COLLAPSE: &str = "collapseeffectstrength";
// Matches original behaviour: a mask counts up by 1 per write and down by a
// half per tick, to at most 10, so a face shows a third of a second after
// the mask comes off.
const FACE_GAIN: f32 = 1.0;
const FACE_LOSS: f32 = 0.5;
const FACE_MAX: f32 = 10.0;
/// Part of the way back to clear hearing per tick.
const HEARING_RECOVERY: f32 = 0.1;
/// An invisible character is seen again after this time at most (s).
const INVISIBLE_MAX: f32 = 1.0;

/// How long each face stays hidden (counts, not seconds).
#[derive(Resource, Debug, Clone, Default)]
pub struct HiddenFaces(HashMap<Entity, f32>);

/// Monsters hit since the client asked last, and who hit them (`character-hud.md` §15).
#[derive(Resource, Debug, Clone, Default)]
pub struct MonsterHits(pub Vec<(EntityId, EntityId)>);

/// A bleeding wound (`character-health.md` §8.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BleedingWound {
    /// The character.
    pub character: EntityId,
    /// Its limb health, `None` = the whole body.
    pub limb_health: Option<usize>,
    /// Strength of the bleeding.
    pub strength: f32,
    /// Its largest strength.
    pub max: f32,
}

/// How afflictions change a character's looks (`character-rendering.md`
/// §5.3, §5.5; `afflictions.md` §6.2, §6.3).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SkinLook {
    /// Tint of the head and of the whole body; the alpha is its strength.
    pub face: [u8; 4],
    /// See `face`.
    pub body: [u8; 4],
    /// Strength of the space herpes.
    pub herpes: f32,
    /// How burnt each limb is, 0…1.
    pub burns: Vec<f32>,
    /// How wounded each limb looks, 0…1.
    pub wounds: Vec<f32>,
}

/// A tint of an affliction effect at strength factor `f`.
fn tint([min, max]: [[u8; 4]; 2], f: f32) -> [u8; 4] {
    let f = f.clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        let (a, b) = (f32::from(min[i]), f32::from(max[i]));
        (a + (b - a) * f) as u8
    })
}

/// The tint one affliction gives the body of a character now.
pub(crate) fn body_tint_of(world: &World, e: Entity, affliction: &str) -> Option<[u8; 4]> {
    let id = world.get::<super::characters::Character>(e)?.id;
    let h = world.get_resource::<Healths>()?.0.get(&id)?;
    let reg = &world.get_resource::<AfflictionRegistry>()?.0;
    let (a, _) = h.afflictions().find(|(a, _)| {
        reg.prefabs
            .get(a.prefab)
            .is_some_and(|p| p.identifier.eq_ignore_ascii_case(affliction))
    })?;
    let p = &reg.prefabs[a.prefab];
    let effect = p.effects.get(p.effect_at(a.strength)?)?;
    Some(tint(effect.body_tint, effect.factor(a.strength)))
}

/// Hides a character for some seconds.
pub(crate) fn vanish(world: &mut World, e: Entity, seconds: f32) {
    if let Some(mut bags) = world.get_resource_mut::<PropBags>() {
        let key = (Target::Character(e), INVISIBLE.to_owned());
        bags.0.insert(key, Value::Float(seconds));
    }
}

/// A character cannot be seen now.
pub(crate) fn is_invisible(world: &World, e: Entity) -> bool {
    matches!(bag(world, e, INVISIBLE), Some(Value::Float(t)) if *t > 0.0)
}

/// The start of a tick, before the effects write again.
pub(crate) fn recover(
    bags: Option<ResMut<PropBags>>,
    faces: Option<ResMut<HiddenFaces>>,
    fires: Option<Res<super::fire::Fires>>,
    crew: Option<Res<super::crew::CrewState>>,
    index: Option<Res<EntityIndex>>,
) {
    // Whom a psychosis hides from the player stays hidden (`afflictions.md`
    // §7.3 item 4); nothing hides the player's character for long.
    let ill = fires.is_some_and(|f| f.local_psychosis > 0.0);
    let own = crew
        .and_then(|c| c.controlled)
        .and_then(|id| index.as_ref()?.get(id));
    let (Some(mut bags), Some(mut faces)) = (bags, faces) else {
        return;
    };
    let dt = STEP as f32;
    for ((target, name), v) in &mut bags.0 {
        match (name.as_str(), &mut *v) {
            (LOW_PASS, Value::Float(m)) => {
                *m = (*m + (1.0 - *m) * HEARING_RECOVERY).clamp(0.0, 1.0);
            }
            // The level's collapse calms down by 1 per second
            // (`level-rendering.md` §11.2).
            (COLLAPSE, Value::Float(s)) => *s = (s.clamp(0.0, 1.0) - dt).max(0.0),
            (INVISIBLE, Value::Float(t)) => {
                let hidden = ill && own.is_some_and(|o| *target != Target::Character(o));
                let most = if hidden { f32::INFINITY } else { INVISIBLE_MAX };
                *t = (t.min(most) - dt).max(0.0);
            }
            (HIDE_FACE, Value::Bool(set)) => {
                if let (Target::Character(e), true) = (*target, *set) {
                    let t = faces.0.entry(e).or_insert(0.0);
                    *t = (*t + FACE_GAIN).min(FACE_MAX);
                }
                *set = false;
            }
            _ => {}
        }
    }
    faces.0.retain(|_, t| {
        *t -= FACE_LOSS;
        *t > 0.0
    });
}

/// `HideFace` as read.
pub(crate) fn face_hidden(world: &World, e: Entity) -> bool {
    world
        .get_resource::<HiddenFaces>()
        .is_some_and(|f| f.0.contains_key(&e))
        || matches!(bag(world, e, HIDE_FACE), Some(Value::Bool(true)))
}

fn bag<'w>(world: &'w World, e: Entity, name: &str) -> Option<&'w Value> {
    world
        .get_resource::<PropBags>()?
        .0
        .get(&(Target::Character(e), name.to_owned()))
}

/// A character this much below the viewer's floor is in another room (m).
const BELOW_THE_FLOOR: f32 = 1.5;

impl Simulation {
    /// `other` stands below the floor of the room `viewer` is in, aboard the
    /// same submarine: its name tag is not shown (`character-hud.md` §12.3).
    pub fn stands_below(&self, other: EntityId, viewer: EntityId) -> bool {
        let floor = |id: EntityId| {
            let e = self.world().resource::<EntityIndex>().get(id)?;
            let rd = self.world().get::<Ragdoll>(e)?;
            Some((rd.sub?, rd.floor_y, rd.stairs.is_some()))
        };
        let (Some((sub, y, _)), Some((own, floor, stairs))) = (floor(other), floor(viewer)) else {
            return false;
        };
        // Matches original behaviour: on stairs nobody is too low.
        other != viewer && sub == own && !stairs && y < floor - BELOW_THE_FLOOR
    }

    fn presentation(&self, id: EntityId, name: &str) -> Option<f32> {
        let e = self.world().get_resource::<EntityIndex>()?.get(id)?;
        match bag(self.world(), e, name)? {
            Value::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// How clearly a character hears, 0…1 (a suit's helmet: 0.2).
    pub fn hearing(&self, id: EntityId) -> f32 {
        self.presentation(id, LOW_PASS).unwrap_or(1.0)
    }

    /// How strongly the level collapses around a character by its status
    /// effects, not clamped (`level-rendering.md` §11.2).
    pub fn collapse_strength(&self, id: EntityId) -> f32 {
        self.presentation(id, COLLAPSE).unwrap_or(0.0)
    }

    /// Drains the hits on monsters, with who hit them.
    pub fn take_monster_hits(&mut self) -> Vec<(EntityId, EntityId)> {
        self.world_mut()
            .get_resource_mut::<MonsterHits>()
            .map(|mut h| std::mem::take(&mut h.0))
            .unwrap_or_default()
    }

    /// Any poison or paralysis works in the character.
    pub fn poisoned(&self, id: EntityId) -> bool {
        let Some(reg) = self.world().get_resource::<AfflictionRegistry>() else {
            return false;
        };
        self.world()
            .get_resource::<Healths>()
            .and_then(|h| h.0.get(&id))
            .is_some_and(|h| {
                let strength = |t| h.strength_of(&reg.0, Some(t), false);
                strength("poison") > 0.0 || strength("paralysis") > 0.0
            })
    }

    /// The character cannot be seen now.
    pub fn invisible(&self, id: EntityId) -> bool {
        self.presentation(id, INVISIBLE).is_some_and(|t| t > 0.0)
    }

    /// A mask or helmet hides the character's face.
    pub fn face_hidden(&self, id: EntityId) -> bool {
        self.world()
            .get_resource::<EntityIndex>()
            .and_then(|i| i.get(id))
            .is_some_and(|e| face_hidden(self.world(), e))
    }

    /// The limbs of a character that thermal goggles see, with their body
    /// sizes (px): the main limb and the heavy ones.
    pub fn heat_spots(&self, id: EntityId) -> Vec<(usize, [f32; 2])> {
        let Some((_, rd)) = self.character(id) else {
            return Vec::new();
        };
        let main = rd.main_limb();
        rd.limbs
            .iter()
            .filter(|l| l.mass >= HEAT_MASS || main == Some(l.id))
            .map(|l| {
                let size = [l.width + 2.0 * l.radius, l.height + 2.0 * l.radius];
                (l.id, size.map(|v| v * crate::physics::SIM_TO_DISPLAY))
            })
            .collect()
    }

    /// How a character's afflictions make it look now.
    pub fn skin_look(&self, id: EntityId) -> Option<SkinLook> {
        let world = self.world();
        let (_, rd) = self.character(id)?;
        let h = world.get_resource::<Healths>()?.0.get(&id)?;
        let reg = &world.get_resource::<AfflictionRegistry>()?.0;
        let n = rd.limbs.len();
        let mut out = SkinLook {
            burns: vec![0.0; n],
            wounds: vec![0.0; n],
            ..SkinLook::default()
        };
        // Both sides of a severed joint are raw.
        for j in rd.joints.iter().flatten().filter(|j| j.severed) {
            for limb in [j.limb_a, j.limb_b] {
                if let Some(w) = out.wounds.get_mut(limb) {
                    *w += 0.5;
                }
            }
        }
        let health_of = |limb: usize| {
            rd.params
                .limbs
                .iter()
                .find(|p| usize::try_from(p.id) == Ok(limb))
                .and_then(|p| usize::try_from(p.health_index).ok())
                .filter(|&i| i < h.limbs.len())
        };
        for (a, limb_health) in h.afflictions() {
            let Some(p) = reg.prefabs.get(a.prefab) else {
                continue;
            };
            if p.is_type("spaceherpes") {
                out.herpes += a.strength;
            }
            if h.params.apply_affliction_colors
                && a.strength >= p.activation_threshold
                && let Some(e) = p.effect_at(a.strength).and_then(|i| p.effects.get(i))
            {
                let f = e.factor(a.strength);
                for (tints, slot) in [(e.face_tint, &mut out.face), (e.body_tint, &mut out.body)] {
                    let c = tint(tints, f);
                    if c[3] > slot[3] {
                        *slot = c;
                    }
                }
            }
            if p.burn_overlay_alpha <= 0.0 && p.damage_overlay_alpha <= 0.0 {
                continue;
            }
            let share = a.strength / p.max_strength.clamp(f32::EPSILON, 100.0);
            for limb in 0..n {
                let Some(own) = health_of(limb) else {
                    continue;
                };
                if limb_health == Some(own) || !p.limb_specific {
                    out.burns[limb] += share * p.burn_overlay_alpha;
                    out.wounds[limb] += share * p.damage_overlay_alpha;
                } else {
                    // Burns redden the skin around them.
                    out.burns[limb] += share * p.burn_overlay_alpha / 2.0;
                }
            }
        }
        for v in out.burns.iter_mut().chain(&mut out.wounds) {
            *v = v.clamp(0.0, 1.0);
        }
        Some(out)
    }

    /// The bleeding wounds of living characters.
    pub fn bleeding_wounds(&self) -> Vec<BleedingWound> {
        let world = self.world();
        let (Some(healths), Some(reg)) = (
            world.get_resource::<Healths>(),
            world.get_resource::<AfflictionRegistry>(),
        ) else {
            return Vec::new();
        };
        let mut out: Vec<BleedingWound> = Vec::new();
        for (&character, h) in healths.0.iter().filter(|(_, h)| !h.dead) {
            for (a, limb_health) in h.afflictions() {
                let Some(p) = reg.0.prefabs.get(a.prefab) else {
                    continue;
                };
                if p.class == abyssal_content::afflictions::AfflictionClass::Bleeding
                    && a.strength > 0.0
                {
                    out.push(BleedingWound {
                        character,
                        limb_health,
                        strength: a.strength,
                        max: p.max_strength,
                    });
                }
            }
        }
        out.sort_by_key(|w| w.character.0);
        out
    }
}

#[cfg(test)]
mod tests {
    use bevy_ecs::schedule::Schedule;

    use super::*;

    fn run(world: &mut World, ticks: usize) {
        let mut s = Schedule::default();
        s.add_systems(recover);
        for _ in 0..ticks {
            s.run(world);
        }
    }

    /// Hearing comes back by a tenth of the way per tick, a face shows
    /// again after the count ran down, invisibility ends.
    #[test]
    fn properties_return_to_normal() {
        let mut world = World::new();
        let e = world.spawn_empty().id();
        let key = |n: &str| (Target::Character(e), n.to_owned());
        let mut bags = PropBags::default();
        bags.0.insert(key(LOW_PASS), Value::Float(0.2));
        bags.0.insert(key(HIDE_FACE), Value::Bool(true));
        bags.0.insert(key(INVISIBLE), Value::Float(0.1));
        world.insert_resource(bags);
        world.insert_resource(HiddenFaces::default());
        assert!(face_hidden(&world, e));
        run(&mut world, 1);
        assert_eq!(bag(&world, e, LOW_PASS), Some(&Value::Float(0.28)));
        assert!(face_hidden(&world, e), "one more tick");
        run(&mut world, 1);
        assert!(!face_hidden(&world, e));
        run(&mut world, 60);
        assert_eq!(bag(&world, e, INVISIBLE), Some(&Value::Float(0.0)));
    }

    #[test]
    fn tints_grow_with_the_affliction() {
        let green = [[0, 200, 0, 0], [0, 100, 0, 200]];
        assert_eq!(tint(green, 0.5), [0, 150, 0, 100]);
        assert_eq!(tint(green, 2.0), [0, 100, 0, 200]);
    }

    /// Worn long enough, a mask hides for 20 ticks more.
    #[test]
    fn a_mask_hides_a_little_longer() {
        let mut world = World::new();
        let e = world.spawn_empty().id();
        world.insert_resource(PropBags::default());
        world.insert_resource(HiddenFaces::default());
        for _ in 0..100 {
            world.resource_mut::<PropBags>().0.insert(
                (Target::Character(e), HIDE_FACE.to_owned()),
                Value::Bool(true),
            );
            run(&mut world, 1);
        }
        let mut ticks = 0;
        while face_hidden(&world, e) {
            run(&mut world, 1);
            ticks += 1;
        }
        assert_eq!(ticks, 19);
    }
}
