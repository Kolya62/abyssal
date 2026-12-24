// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The state of a plant: health, growing conditions, age and what it bears.
//! Rules: `docs/specs/growables.md` §6, §7.1, §8 steps 1–6, §14.2.

use std::sync::Arc;

use abyssal_content::prefabs::gardening::{GrowableDef, PlantProps, PlantValue, SEAWATER};
use abyssal_core::random::{self, GameRng};
use bevy_ecs::prelude::Component;

use super::vines::Vine;
use crate::sim::inventory::nearly_equal;

// Matches original behaviour: §6.1, §6.4.
const LEAST_MAX_HEALTH: f32 = 10.0;
const WITHER_DELAY: f64 = 30.0;

/// What a plant lives on.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Soil {
    /// Water fraction.
    pub water: f32,
    /// Fertilizer fraction.
    pub fertilizer: f32,
    /// Salinity (%).
    pub salinity: f32,
    /// Plant light (0…100).
    pub light: f32,
}

/// What a plant suffers from or enjoys (§6.2 steps 2–6).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Condition {
    /// Health per second from salt (either sign).
    pub salt: f32,
    /// Too dry: health per second.
    pub dry: f32,
    /// Too wet.
    pub wet: f32,
    /// Too little fertilizer.
    pub starved: f32,
    /// Too much fertilizer.
    pub overfed: f32,
    /// Too dark.
    pub dark: f32,
    /// Too bright.
    pub bright: f32,
    /// Recovery in optimal conditions.
    pub recovery: f32,
    /// The conditions are optimal (§6.3).
    pub optimal: bool,
}

impl Condition {
    /// Health per second.
    pub fn total(&self) -> f32 {
        self.salt
            + self.dry
            + self.wet
            + self.starved
            + self.overfed
            + self.dark
            + self.bright
            + self.recovery
    }
}

/// What a product roll gives (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fruit {
    /// Product by index.
    Product(usize),
    /// A copy of the seed.
    Seed,
}

/// The plant a seed holds.
#[derive(Component, Debug, Clone)]
pub struct Plant {
    /// Prefab data.
    pub def: Arc<GrowableDef>,
    /// Its properties.
    pub props: PlantProps,
    health: f32,
    max_health: f32,
    /// Tiles in the order they grew.
    pub vines: Vec<Vine>,
    /// Vine numbers with a flower.
    pub flower_tiles: Vec<i32>,
    /// Dead for good.
    pub decayed: bool,
    /// It has all its vines.
    pub grown: bool,
    /// It is in a planter.
    pub active: bool,
    pub(super) growth_time: f32,
    product_time: f32,
    pub(super) fire_cooldown: f32,
    /// Colour of the decay overlay (§14.2).
    pub overlay: [u8; 4],
}

fn mix(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t) as u8)
}

impl Plant {
    /// A new seed.
    pub fn new(def: Arc<GrowableDef>) -> Self {
        let mut p = Self {
            props: def.props.clone(),
            def,
            health: 0.0,
            max_health: 0.0,
            vines: Vec::new(),
            flower_tiles: Vec::new(),
            decayed: false,
            grown: false,
            active: false,
            growth_time: 0.0,
            product_time: 0.0,
            fire_cooldown: 0.0,
            overlay: [0; 4],
        };
        p.update_max_health();
        p
    }

    /// Health.
    pub fn health(&self) -> f32 {
        self.health
    }

    /// Maximum health.
    pub fn max_health(&self) -> f32 {
        self.max_health
    }

    /// Health fraction.
    pub fn vitality(&self) -> f32 {
        self.health / self.max_health
    }

    /// Sets the health within its bounds.
    pub fn set_health(&mut self, v: f32) {
        self.health = v.clamp(0.0, self.max_health);
    }

    /// §6.1: after the number of vines changed.
    pub fn update_max_health(&mut self) {
        let old = self.max_health;
        self.max_health = (self.props.base_health
            + self.props.health_per_vine * self.vines.len() as f32)
            .max(LEAST_MAX_HEALTH);
        let health = if old > 0.0 {
            self.health * (self.max_health / old)
        } else {
            self.max_health
        };
        self.set_health(health);
    }

    /// Share of the vines it will have.
    pub fn vine_fraction(&self) -> f32 {
        if self.props.maximum_vines <= 0 {
            return 1.0;
        }
        self.vines.len() as f32 / self.props.maximum_vines as f32
    }

    /// Reads a property by name.
    pub fn property(&self, name: &str) -> Option<PlantValue> {
        if name.eq_ignore_ascii_case("health") {
            return Some(PlantValue::Float(self.health));
        }
        self.props.get(name)
    }

    /// Writes a property by name.
    pub fn set_property(&mut self, name: &str, value: &PlantValue) -> bool {
        if name.eq_ignore_ascii_case("health") {
            let PlantValue::Float(h) = value else {
                return false;
            };
            self.set_health(*h);
            return true;
        }
        self.props.set(name, value)
    }

    /// How the plant takes these surroundings.
    pub fn condition(&self, s: &Soil) -> Condition {
        let p = &self.props;
        // §6.3: a check without damage does not count.
        let fine = |damage: f32, bad: bool| damage <= 0.0 || !bad;
        let (dry, wet) = (s.water < p.too_dry, s.water > p.overwater);
        let (starved, overfed) = (
            s.fertilizer < p.underfertilized,
            s.fertilizer > p.overfertilized,
        );
        let (dark, bright) = (s.light < p.not_enough_light, s.light > p.too_much_light);
        let optimal = fine(p.dryness_damage, dry)
            && fine(p.overwater_damage, wet)
            && fine(p.underfertilized_damage, starved)
            && fine(p.overfertilized_damage, overfed)
            && fine(p.not_enough_light_damage, dark)
            && fine(p.too_much_light_damage, bright)
            && (s.salinity <= 0.0 || p.salinity_effect >= 0.0);
        let hurt = |on: bool, damage: f32| if on { -damage } else { 0.0 };
        Condition {
            salt: if s.salinity > 0.0 {
                p.salinity_effect * (s.salinity / SEAWATER)
            } else {
                0.0
            },
            dry: hurt(dry, p.dryness_damage),
            wet: hurt(!dry && wet, p.overwater_damage),
            starved: hurt(starved, p.underfertilized_damage),
            overfed: hurt(!starved && overfed, p.overfertilized_damage),
            dark: hurt(dark, p.not_enough_light_damage),
            bright: hurt(!dark && bright, p.too_much_light_damage),
            recovery: if optimal { p.optimal_recovery } else { 0.0 },
            optimal,
        }
    }

    /// Lives through `t` seconds in these surroundings (§6.2 steps 2–6);
    /// takes salt out of them. Returns whether they are optimal.
    pub fn live(&mut self, s: &mut Soil, t: f32) -> bool {
        let salt = self.condition(s).salt;
        if s.salinity > 0.0 {
            self.set_health(self.health + salt * t);
            s.salinity = super::planter::settle_salt(
                s.salinity,
                s.salinity - self.props.salt_absorption * t,
            );
        }
        let c = self.condition(s);
        for change in [
            c.dry, c.wet, c.starved, c.overfed, c.dark, c.bright, c.recovery,
        ] {
            self.set_health(self.health + change * t);
        }
        c.optimal
    }

    /// Whether it can bear anything (§6.2 step 7).
    pub fn can_produce(&self) -> bool {
        self.can_produce_at(self.vine_fraction())
    }

    fn can_produce_at(&self, f: f32) -> bool {
        !self.decayed && f >= self.props.required_vines_for_products
    }

    /// Multiplier of the product and seed chances (§8 step 2).
    pub fn product_multiplier(&self) -> f32 {
        self.multiplier_at(self.vine_fraction())
    }

    /// The same once it has this part of its vines.
    pub fn multiplier_at(&self, f: f32) -> f32 {
        if !self.can_produce_at(f) {
            return 0.0;
        }
        if self.grown || f >= 1.0 {
            return 1.0;
        }
        let [a, b] = self.props.product_multiplier;
        a + (b - a) * f
    }

    /// A product roll after `t` seconds (§8 steps 1–7): the fruit and the
    /// vine it hangs on.
    pub fn bear(&mut self, t: f32, speed: f32, rng: &mut impl GameRng) -> Option<(Fruit, usize)> {
        self.product_time += t;
        if self.product_time <= self.props.product_interval / speed {
            return None;
        }
        self.product_time = 0.0;
        let m = self.product_multiplier();
        if nearly_equal(m, 0.0) {
            return None;
        }
        let places: Vec<usize> = (0..self.vines.len())
            .filter(|&i| self.vines[i].tile != crate::sim::ballast_flora::STEM)
            .collect();
        let product =
            random::range_f32(rng, 0.0, 1.0) < self.props.product_chance * m && !places.is_empty();
        let seed =
            random::range_f32(rng, 0.0, 1.0) < self.props.seed_chance * m && !places.is_empty();
        if !product && !seed {
            return None;
        }
        let vine = places[random::random_index(rng, places.len())?];
        if product && !self.def.products.is_empty() {
            let v = self.vitality();
            let weights: Vec<f32> = self
                .def
                .products
                .iter()
                .map(|p| p.weight[0] + (p.weight[1] - p.weight[0]) * v)
                .collect();
            return random::weighted_index(rng, &weights).map(|i| (Fruit::Product(i), vine));
        }
        seed.then_some((Fruit::Seed, vine))
    }

    /// Death and full growth (§6.4). Returns whether it died now.
    pub fn check(&mut self, in_character: bool, rng: &mut impl GameRng) -> bool {
        if self.decayed {
            return false;
        }
        let dead = self.health <= 0.0;
        if dead {
            self.decayed = true;
            for v in &mut self.vines {
                v.wither_delay = (rng.next_double() * WITHER_DELAY) as f32;
            }
        }
        if self.vines.len() as i32 >= self.props.maximum_vines {
            self.grown = true;
        }
        if in_character {
            self.decayed = true;
        }
        dead
    }

    /// The overlay colour (§14.2 step 2).
    pub fn update_overlay(&mut self, s: &Soil) {
        let p = &self.props;
        let mut status = None;
        if s.water < p.too_dry {
            status = Some(p.too_dry_color);
        } else if s.water > p.overwater {
            status = Some(p.overwatered_color);
        }
        let food = if s.fertilizer < p.underfertilized {
            Some(p.underfertilized_color)
        } else if s.fertilizer > p.overfertilized {
            Some(p.overfertilized_color)
        } else {
            None
        };
        let status = match (status, food) {
            (Some(a), Some(b)) => mix(a, b, 0.5),
            (a, b) => a.or(b).unwrap_or([255; 4]),
        };
        self.overlay = mix([255; 4], status, 1.0 - self.vitality());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::sprite::TextureContext;
    use abyssal_core::random::MtRandom;
    use abyssal_xml::Document;

    fn plant(attributes: &str) -> Plant {
        let doc = Document::parse(&format!(
            r#"<Growable {attributes}>
                 <ProducedItem identifier="good" probabilityatmincondition="0"
                               probabilityatmaxcondition="1" fertilizerconsumedperfruiting="2"/>
                 <ProducedItem identifier="bad" probabilityatmincondition="1"
                               probabilityatmaxcondition="0"/>
               </Growable>"#
        ))
        .expect("xml");
        let ctx = TextureContext {
            folder: "",
            resolve: &|_| None,
        };
        Plant::new(Arc::new(GrowableDef::parse(&doc.root, 0, "p", ctx)))
    }

    const GOOD: Soil = Soil {
        water: 0.5,
        fertilizer: 0.5,
        salinity: 0.0,
        light: 50.0,
    };

    #[test]
    fn health_keeps_its_share_when_the_plant_grows() {
        let mut p = plant("");
        assert_eq!((p.health(), p.max_health()), (100.0, 100.0));
        p.set_health(50.0);
        p.vines.push(Vine::stem());
        p.update_max_health();
        assert_eq!((p.health(), p.max_health()), (56.0, 112.0));
        let p = plant(r#"basehealth="0" healthpervine="0""#);
        assert_eq!(p.max_health(), 10.0);
    }

    #[test]
    fn each_bad_condition_costs_its_own_health() {
        let make = || {
            let mut p = plant(
                r#"toodrythreshold="0.2" overwaterthreshold="0.8" drynessdamage="1" overwaterdamage="2"
                   underfertilizedthreshold="0.2" overfertilizedthreshold="0.8"
                   underfertilizeddamage="3" overfertilizeddamage="4"
                   notenoughlightthreshold="10" notenoughlightdamage="5"
                   toomuchlightthreshold="80" toomuchlightdamage="6" salinityeffect="-7""#,
            );
            p.set_health(50.0);
            p
        };
        let cases = [
            (Soil { water: 0.1, ..GOOD }, 1.0),
            (Soil { water: 0.9, ..GOOD }, 2.0),
            (
                Soil {
                    fertilizer: 0.1,
                    ..GOOD
                },
                3.0,
            ),
            (
                Soil {
                    fertilizer: 0.9,
                    ..GOOD
                },
                4.0,
            ),
            (Soil { light: 5.0, ..GOOD }, 5.0),
            (
                Soil {
                    light: 90.0,
                    ..GOOD
                },
                6.0,
            ),
            (
                Soil {
                    salinity: SEAWATER,
                    ..GOOD
                },
                7.0,
            ),
        ];
        for (soil, loss) in cases {
            let mut p = make();
            assert!(!p.live(&mut { soil }, 1.0), "{soil:?}");
            assert!((p.health() - (50.0 - loss)).abs() < 1e-4, "{soil:?}");
        }
        let mut p = make();
        assert!(p.live(&mut { GOOD }, 2.0));
        assert_eq!(p.health(), 50.5);
    }

    #[test]
    fn harmless_conditions_do_not_stop_growth_and_salt_can_heal() {
        let mut p = plant(r#"toodrythreshold="0.9" drynessdamage="0" salinityeffect="0.1""#);
        p.set_health(50.0);
        let mut soil = Soil {
            salinity: SEAWATER,
            ..GOOD
        };
        assert!(p.live(&mut soil, 1.0));
        assert!((soil.salinity - (SEAWATER - 0.005)).abs() < 1e-6);
        assert!((p.health() - 50.35).abs() < 1e-4);
        // Full water is not above a threshold of 1.
        assert!(p.condition(&Soil { water: 1.0, ..GOOD }).optimal);
    }

    #[test]
    fn a_plant_without_health_dies_for_good() {
        let mut p = plant("");
        let mut rng = MtRandom::from_u32(1);
        p.vines.push(Vine::stem());
        assert!(!p.check(false, &mut rng));
        p.set_health(0.0);
        assert!(p.check(false, &mut rng));
        p.set_health(50.0);
        assert!(!p.check(false, &mut rng) && p.decayed && !p.can_produce());
        let mut p = plant("");
        assert!(!p.check(true, &mut rng) && p.decayed, "torn out");
    }

    #[test]
    fn fruit_needs_vines_time_and_luck() {
        let mut rng = MtRandom::from_u32(7);
        let mut p = plant(
            r#"maximumvines="4" productinterval="1" productspawnchance="1" seedspawnchance="0""#,
        );
        assert_eq!(p.bear(2.0, 1.0, &mut rng), None, "no vines");
        p.vines = vec![Vine::stem(); 2];
        p.vines[1].tile = 4;
        assert_eq!(p.product_multiplier(), 0.5);
        assert_eq!(p.bear(1.0, 1.0, &mut rng), None, "not yet");
        let rolls = 4000;
        let n = (0..rolls)
            .filter(|_| p.bear(2.0, 1.0, &mut rng).is_some())
            .count();
        assert!((1800..2200).contains(&n), "{n}");
        // In full health only the good fruit, never on the stem.
        p.grown = true;
        for _ in 0..50 {
            assert_eq!(p.bear(2.0, 1.0, &mut rng), Some((Fruit::Product(0), 1)));
        }
        p.set_health(0.0);
        assert_eq!(p.bear(2.0, 1.0, &mut rng), Some((Fruit::Product(1), 1)));
    }

    #[test]
    fn a_product_comes_before_a_seed() {
        let mut rng = MtRandom::from_u32(7);
        let mut p = plant(r#"maximumvines="2" productspawnchance="1" seedspawnchance="1""#);
        p.vines = vec![Vine::stem(); 2];
        p.vines[1].tile = 4;
        assert!(matches!(
            p.bear(11.0, 1.0, &mut rng),
            Some((Fruit::Product(_), 1))
        ));
        p.props.product_chance = 0.0;
        assert_eq!(p.bear(11.0, 1.0, &mut rng), Some((Fruit::Seed, 1)));
    }

    #[test]
    fn the_overlay_shows_what_is_wrong() {
        let mut p = plant(r#"toodrythreshold="0.2""#);
        p.update_overlay(&GOOD);
        assert_eq!(p.overlay, [255; 4]);
        p.set_health(0.0);
        p.update_overlay(&Soil { water: 0.0, ..GOOD });
        assert_eq!(p.overlay, p.props.too_dry_color);
    }
}
