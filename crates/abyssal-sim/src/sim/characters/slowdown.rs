// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What slows a character down or changes its gait: injured feet and hands,
//! afflictions and effects, a ban on running, and temporary animations
//! (a diving suit's heavy walk).
//!
//! Rules: docs/specs/animation.md §3.9 (temporary animations), §4.1 (who
//! may run), §4.2 (movement limits), §6.3 (limping);
//! docs/specs/character-health.md §15.1 (limb damage).

use std::sync::Arc;

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_content::characters::{AnimationParams, AnimationType, AnimationVariants, LimbType};

use super::anim::Animator;
use super::health::{BodyView, CharacterHealth};

/// Movement penalties of the last health update.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Penalties {
    /// The temporary speed reduction r (§4.2 step 3).
    pub reduction: f32,
    /// The leg penalty counted from 0 (swimming legs).
    pub legs: f32,
    /// The leg penalty counted from −0.1 (limping, §6.3).
    pub limp: f32,
    /// The right and the left hand's penalty.
    pub hands: [f32; 2],
    /// The damage strength of the right and the left foot (§6.8 step 2);
    /// 100 without the foot.
    pub feet: [f32; 2],
    /// The damage (0–1) of the right and the left hand, for the aim wobble
    /// (`holdable.md` §6.6).
    pub hand_damage: [f32; 2],
    /// Space herpes: strength and strength over its maximum.
    pub herpes: [f32; 2],
    /// An ability flag forbids running (`MustWalk`).
    pub must_walk: bool,
}

/// One limb added to a penalty sum.
fn add(sum: f32, damage: Option<f32>, max: f32) -> f32 {
    (sum + damage.map_or(0.0, |d| max * d)).clamp(0.0, 1.0)
}

impl Penalties {
    /// The penalties of a character's injuries.
    pub fn of(
        h: &CharacterHealth,
        reg: &AfflictionPrefabs,
        body: &BodyView,
        humanoid: bool,
    ) -> Self {
        let strength = h.strength_of(reg, Some("spaceherpes"), false);
        let max = reg
            .prefabs
            .iter()
            .find(|p| p.identifier.eq_ignore_ascii_case("spaceherpes"))
            .map_or(0.0, |p| p.max_strength);
        let herpes = [strength, if max > 0.0 { strength / max } else { 0.0 }];
        let must_walk = h.has_flag(reg, "mustwalk");
        let limb = |t: LimbType| body.limbs.iter().find(|l| l.limb_type == t && !l.severed);
        let feet = [LimbType::RightFoot, LimbType::LeftFoot]
            .map(|t| limb(t).map_or(100.0, |l| h.limb_strength(reg, l, Some("damage"))));
        let hand_damage = [LimbType::RightHand, LimbType::LeftHand]
            .map(|t| limb(t).map_or(0.0, |l| h.limb_damage(reg, l, Some("damage"))));
        if !h.params.apply_movement_penalties {
            return Self {
                feet,
                hand_damage,
                herpes,
                must_walk,
                ..Self::default()
            };
        }
        let damage = |t: LimbType| {
            body.limbs
                .iter()
                .find(|l| l.limb_type == t)
                .map(|l| h.limb_damage(reg, l, Some("damage")))
        };
        let hands = [damage(LimbType::RightHand), damage(LimbType::LeftHand)];
        let mut r = 0.0;
        for foot in [LimbType::RightFoot, LimbType::LeftFoot] {
            r = add(r, damage(foot), 0.8);
        }
        if humanoid {
            if body.in_water {
                for hand in hands {
                    r = add(r, hand, 0.8);
                }
            }
        } else {
            let tails = || body.limbs.iter().filter(|l| l.limb_type == LimbType::Tail);
            let (all, lost) = (tails().count(), tails().filter(|l| l.severed).count());
            if lost > 0 {
                let most = if body.in_water { 1.0 } else { 0.5 };
                r += most * lost as f32 / all as f32;
            }
        }
        // Matches original behaviour: each foot adds the running sum again.
        let legs = |start: f32| {
            let mut sum = start;
            for l in &body.limbs {
                if matches!(l.limb_type, LimbType::RightFoot | LimbType::LeftFoot) {
                    sum += add(sum, Some(h.limb_damage(reg, l, Some("damage"))), 0.5);
                }
            }
            sum.clamp(0.0, 1.0)
        };
        Self {
            must_walk,
            reduction: r.clamp(0.0, 1.0),
            legs: legs(0.0),
            limp: legs(-0.1),
            hands: hands.map(|d| add(0.0, d, 1.0)),
            feet,
            hand_damage,
            herpes,
        }
    }
}

/// An active temporary animation (§3.9).
#[derive(Debug, Clone)]
struct Swap {
    kind: AnimationType,
    file: String,
    priority: f32,
    /// Requested since the last controller update.
    active: bool,
    /// The parameters to return to.
    default: Option<AnimationParams>,
}

/// The temporary animations of a character.
#[derive(Debug, Clone, Default)]
pub struct Swaps {
    variants: Arc<AnimationVariants>,
    active: Vec<Swap>,
}

impl Swaps {
    /// None active, with the species' variants.
    pub fn new(variants: Arc<AnimationVariants>) -> Self {
        Self {
            variants,
            active: Vec::new(),
        }
    }
}

impl Animator {
    /// Requests a temporary animation (§3.9); false when the species has no
    /// such animation.
    pub fn request_animation(&mut self, kind: AnimationType, file: &str, priority: f32) -> bool {
        let file = file.to_lowercase();
        if let Some(i) = self.swaps.active.iter().position(|s| s.kind == kind) {
            let s = &mut self.swaps.active[i];
            if s.file == file {
                s.active = true;
                return true;
            }
            if s.priority >= priority {
                return true;
            }
        }
        let Some(params) = self.swaps.variants.get(&(kind, file.clone())).cloned() else {
            return false;
        };
        // An overridden swap hands its default on.
        let old = self.swaps.active.iter().position(|s| s.kind == kind);
        let default = match old.map(|i| self.swaps.active.swap_remove(i)) {
            Some(s) => s.default,
            None => self.params(kind).cloned(),
        };
        self.set_params(kind, Some(params));
        self.swaps.active.push(Swap {
            kind,
            file,
            priority,
            active: true,
            default,
        });
        true
    }

    /// The start of a controller update (§3.9): swaps nobody asked for since
    /// the last one end.
    pub fn update_swaps(&mut self) {
        let (keep, ended): (Vec<Swap>, Vec<Swap>) = std::mem::take(&mut self.swaps.active)
            .into_iter()
            .partition(|s| s.active);
        for s in ended {
            self.set_params(s.kind, s.default);
        }
        self.swaps.active = keep;
        for s in &mut self.swaps.active {
            s.active = false;
        }
    }

    fn set_params(&mut self, kind: AnimationType, params: Option<AnimationParams>) {
        match kind {
            AnimationType::Walk => self.walk = params,
            AnimationType::Run => self.run = params,
            AnimationType::Crouch => self.crouch = params,
            AnimationType::SwimSlow => self.swim_slow = params,
            AnimationType::SwimFast => self.swim_fast = params,
            AnimationType::NotDefined => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(kind: AnimationType, speed: f32) -> AnimationParams {
        let mut p = AnimationParams::unloaded(kind, true);
        p.common.movement_speed = speed;
        p
    }

    /// §3.9: a suit's walk lasts while it is asked for, a stronger request
    /// wins, and the species' own walk comes back.
    #[test]
    fn temporary_animations_last_while_requested() {
        let walk = AnimationType::Walk;
        let variants: AnimationVariants = [("suit", 1.1), ("drunk", 1.2)]
            .into_iter()
            .map(|(n, s)| ((walk, n.to_owned()), params(walk, s)))
            .collect();
        let mut a = Animator {
            walk: Some(params(walk, 1.7)),
            swaps: Swaps::new(Arc::new(variants)),
            ..Animator::default()
        };
        let speed = |a: &Animator| a.params(walk).map(|p| p.common.movement_speed);
        assert!(!a.request_animation(walk, "unknown", 5.0));
        for _ in 0..3 {
            assert!(a.request_animation(walk, "Suit", 1.0));
            a.update_swaps();
            assert_eq!(speed(&a), Some(1.1));
        }
        // Not stronger: ignored; stronger: replaces it.
        assert!(a.request_animation(walk, "drunk", 1.0));
        assert_eq!(speed(&a), Some(1.1));
        assert!(a.request_animation(walk, "drunk", 2.0));
        assert_eq!(speed(&a), Some(1.2));
        a.update_swaps();
        assert_eq!(speed(&a), Some(1.2), "one update of grace");
        a.update_swaps();
        assert_eq!(speed(&a), Some(1.7), "the species' own walk again");
    }

    #[test]
    fn penalties_add_up_to_one() {
        assert_eq!(add(0.0, None, 0.8), 0.0);
        assert_eq!(add(0.0, Some(0.5), 0.8), 0.4);
        assert_eq!(add(0.8, Some(1.0), 0.8), 1.0);
    }
}
