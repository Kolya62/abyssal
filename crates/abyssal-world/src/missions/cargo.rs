// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Cargo missions: how many crates the submarine takes, what they are worth,
//! and bringing them to the other end.
//!
//! Rules: `docs/specs/missions.md` §7.3.

use abyssal_content::missions::MissionPrefab;
use abyssal_sim::sim::missions::CargoContainer;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::Element;

use super::elements::{float, int, item_prefab, text};

// Matches original behaviour: crates of one kind without `maxcount`.
const DEFAULT_MAX: i32 = 10;

/// One crate kind of a mission.
#[derive(Debug, Clone, PartialEq)]
pub struct Kind {
    element: Element,
    reward: i32,
    max: i32,
    /// Prefab index (`None` = unknown item).
    prefab: Option<usize>,
}

/// The crate kinds (`Items` children); `None` = the mission has no
/// `Items`. `resolve` finds the item prefab of an element.
pub fn kinds(
    prefab: &MissionPrefab,
    mut resolve: impl FnMut(&Element) -> Option<usize>,
) -> Option<Vec<Kind>> {
    let items = prefab.element.child("items")?;
    Some(
        items
            .children
            .iter()
            .map(|e| Kind {
                reward: int(e, "reward", 0),
                max: int(e, "maxcount", DEFAULT_MAX),
                prefab: resolve(e),
                element: e.clone(),
            })
            .collect(),
    )
}

/// What a cargo mission brings on board.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    /// Crates: the kind and the container each goes into.
    pub crates: Vec<(usize, Option<EntityId>)>,
    /// The most crates the mission has.
    pub max: i32,
    /// The base reward.
    pub reward: i32,
    /// The base reward of one crate when all are worth the same.
    pub per_crate: Option<i32>,
}

impl Plan {
    /// Plans the crates (§7.3 "Otherwise"). `prior` = the plans of the
    /// cargo missions selected before this one that go the same way.
    pub fn new(
        kinds: &[Kind],
        mut containers: Vec<CargoContainer>,
        prior: &[&Plan],
        accepts: &dyn Fn(EntityId, usize) -> bool,
    ) -> Self {
        let mut out = Self {
            max: kinds.iter().map(|k| k.max).sum(),
            ..Self::default()
        };
        // Abyssal: a stable sort (§12 item 17).
        containers.sort_by_key(|c| std::cmp::Reverse(c.capacity));
        for c in prior.iter().flat_map(|p| &p.crates).filter_map(|c| c.1) {
            if let Some(c) = containers.iter_mut().find(|x| x.item == c) {
                c.free -= 1;
            }
        }
        let mut counts = vec![0; kinds.len()];
        for c in &mut containers {
            for (i, k) in kinds.iter().enumerate() {
                let Some(prefab) = k.prefab else { continue };
                while counts[i] < k.max && c.free > 0 && accepts(c.item, prefab) {
                    c.free -= 1;
                    counts[i] += 1;
                    out.crates.push((i, Some(c.item)));
                }
            }
        }
        if out.crates.is_empty() && !kinds.is_empty() {
            out.crates.push((0, None));
        }
        let rewards = || out.crates.iter().map(|(k, _)| kinds[*k].reward);
        let total: i32 = rewards().sum();
        let mut all = rewards();
        let first = all.next();
        let uniform = first.filter(|f| all.all(|r| r == *f));
        out.per_crate = uniform.map(|_| total / out.crates.len() as i32);
        out.reward = total;
        out
    }

    /// Plans for the submarine as it is now.
    pub fn for_sub(sim: &Simulation, sub: usize, kinds: &[Kind], prior: &[&Plan]) -> Self {
        Self::new(kinds, sim.cargo_containers(sub), prior, &|c, p| {
            sim.container_takes_prefab(c, p)
        })
    }
}

/// A cargo mission during a round.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cargo {
    /// The plan of this round.
    pub plan: Plan,
    /// The spawned items, contents included.
    pub items: Vec<EntityId>,
    required: f32,
}

impl Cargo {
    /// What a client expects before the server tells what came on board.
    pub fn expected(prefab: &MissionPrefab, sim: &Simulation, sub: usize, prior: &[&Plan]) -> Self {
        let kinds = kinds(prefab, |e| {
            sim.preview_item_prefab(text(e, "identifier"), text(e, "tag"))
        });
        let plan = match kinds {
            Some(kinds) => Plan::for_sub(sim, sub, &kinds, prior),
            None => Plan {
                reward: prefab.reward,
                ..Plan::default()
            },
        };
        Self {
            plan,
            ..Self::default()
        }
    }

    /// Brings the crates on board (§7.3 "Start").
    pub fn start(
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        sub: usize,
        prior: &[&Plan],
    ) -> Self {
        let resolved = kinds(prefab, |e| item_prefab(sim, e, &prefab.identifier));
        let Some(kinds) = resolved else {
            tracing::error!("cargo mission {}: no Items", prefab.identifier);
            return Self {
                plan: Plan {
                    reward: prefab.reward,
                    ..Plan::default()
                },
                ..Self::default()
            };
        };
        let mut out = Self {
            plan: Plan::for_sub(sim, sub, &kinds, prior),
            items: Vec::new(),
            required: float(&prefab.element, "requireddeliveryamount", 0.98).min(1.0),
        };
        if out.required <= 0.0 {
            out.required = 1.0;
        }
        let mut tags = vec!["cargomission".to_owned(), prefab.identifier.clone()];
        tags.extend(prefab.tags.iter().cloned());
        for (kind, container) in out.plan.crates.clone() {
            let k = &kinds[kind];
            if let Some(p) = k.prefab {
                out.load(prefab, sim, sub, &k.element, p, container, &tags);
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn load(
        &mut self,
        mission: &MissionPrefab,
        sim: &mut Simulation,
        sub: usize,
        element: &Element,
        prefab: usize,
        parent: Option<EntityId>,
        tags: &[String],
    ) {
        let id = match sim.spawn_mission_cargo(sub, prefab, parent, tags) {
            Ok(id) => id,
            Err(e) => {
                tracing::error!("mission {}: no items: {e}", mission.identifier);
                return;
            }
        };
        self.items.push(id);
        for c in &element.children {
            for _ in 0..int(c, "amount", 1) {
                if let Some(p) = item_prefab(sim, c, &mission.identifier) {
                    self.load(mission, sim, sub, c, p, Some(id), tags);
                }
            }
        }
    }

    /// Enough of the cargo is still on board (§7.3 "Completion", without
    /// the exit).
    pub fn delivered(&self, sim: &Simulation, sub: usize) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let subs = sim.connected_submarines(sub);
        let n = self
            .items
            .iter()
            .filter_map(|&i| sim.mission_item(i))
            .filter(|i| i.condition > 0.0 && i.sub.is_some_and(|s| subs.contains(&s)))
            .count();
        n as f32 / self.items.len() as f32 >= self.required
    }

    /// Takes the cargo away.
    pub fn end(&mut self, sim: &mut Simulation) {
        for id in self.items.drain(..) {
            sim.remove_mission_item(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(reward: i32, max: i32, prefab: usize) -> Kind {
        Kind {
            element: Element::default(),
            reward,
            max,
            prefab: Some(prefab),
        }
    }

    fn shelf(id: u16, capacity: usize, free: i32) -> CargoContainer {
        CargoContainer {
            item: EntityId(id),
            capacity,
            free,
        }
    }

    #[test]
    fn crates_fill_the_largest_shelf_first() {
        let kinds = [kind(100, 3, 0), kind(250, 4, 1)];
        let p = Plan::new(
            &kinds,
            vec![shelf(1, 2, 2), shelf(2, 6, 4)],
            &[],
            &|_, _| true,
        );
        let at = |n: usize| (p.crates[n].0, p.crates[n].1.map(|e| e.0));
        assert_eq!(p.crates.len(), 6);
        assert_eq!(
            [at(0), at(3), at(4)],
            [(0, Some(2)), (1, Some(2)), (1, Some(1))]
        );
        assert_eq!((p.max, p.reward, p.per_crate), (7, 3 * 100 + 3 * 250, None));
    }

    #[test]
    fn earlier_missions_take_their_slots() {
        let kinds = [kind(200, 10, 0)];
        let shelves = || vec![shelf(1, 4, 4), shelf(2, 4, 4)];
        let first = Plan::new(&[kind(1, 5, 0)], shelves(), &[], &|_, _| true);
        let second = Plan::new(&kinds, shelves(), &[&first], &|_, _| true);
        assert_eq!(second.crates.len(), 3);
        assert_eq!((second.reward, second.per_crate), (600, Some(200)));
        // At the round start the first mission's crates are on the shelves
        // already and count again.
        let loaded = vec![shelf(1, 4, 0), shelf(2, 4, 3)];
        let again = Plan::new(&kinds, loaded, &[&first], &|_, _| true);
        assert_eq!(again.crates.len(), 2);
    }

    #[test]
    fn a_sub_without_room_still_gets_one_crate() {
        let kinds = [kind(300, 5, 0), kind(1, 5, 0)];
        let p = Plan::new(&kinds, vec![shelf(1, 9, 9)], &[], &|_, _| false);
        assert_eq!(p.crates, [(0, None)]);
        assert_eq!((p.reward, p.per_crate, p.max), (300, Some(300), 10));
    }
}
