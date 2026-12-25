// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Minerals to collect: a cluster of their own on the level's walls, but
//! any of the kind counts.
//!
//! Rules: `docs/specs/missions.md` §7.6, `docs/specs/level-resources.md`
//! §10.

use abyssal_content::missions::MissionPrefab;
use abyssal_sim::sim::level_items::LevelItemRecord;
use abyssal_sim::{EntityId, Simulation};

use super::elements::{flag, float, text};
use super::place::{Place, put_back, synced};
use super::told::Brought;
use crate::level::{MissionResources, PositionType};
use crate::round::RoundContent;

/// Enough is collected.
pub const DONE: i32 = 1;

/// One kind of resource.
#[derive(Debug, Clone, Default)]
pub struct Resource {
    /// Item prefab.
    prefab: Option<usize>,
    /// How many are wanted.
    pub wanted: usize,
    /// What the mission grew.
    pub grown: Vec<EntityId>,
    /// Where (mean position).
    cluster: Option<[f32; 2]>,
    /// Everything of the kind that hung in the level at the start.
    relevant: Vec<EntityId>,
}

/// A mineral mission during a round.
#[derive(Debug, Clone, Default)]
pub struct Mineral {
    /// The resources in the order they were first named.
    pub resources: Vec<Resource>,
    /// Caves with some of them.
    pub caves: Vec<usize>,
    handover: f32,
    on_collection: bool,
}

/// The wanted items: identifier and count, first appearance first.
pub fn wanted(prefab: &MissionPrefab) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for i in prefab
        .element
        .children_named("items")
        .flat_map(|c| &c.children)
    {
        let id = text(i, "identifier");
        if id.is_empty() {
            continue;
        }
        match out.iter_mut().find(|(x, _)| x.eq_ignore_ascii_case(id)) {
            Some((_, n)) => *n += 1,
            None => out.push((id.to_owned(), 1)),
        }
    }
    out
}

fn position(prefab: &MissionPrefab) -> PositionType {
    let t = text(&prefab.element, "positiontype");
    [
        ("mainpath", PositionType::MainPath),
        ("sidepath", PositionType::SidePath),
        ("abysscave", PositionType::AbyssCave),
    ]
    .into_iter()
    .find(|(n, _)| n.eq_ignore_ascii_case(t))
    .map_or(PositionType::Cave, |(_, p)| p)
}

/// The share of what was collected that the outpost keeps (0…1).
pub fn handover(prefab: &MissionPrefab) -> f32 {
    float(&prefab.element, "resourcehandoveramount", 0.0).clamp(0.0, 1.0)
}

impl Mineral {
    /// What a client expects before the server tells of the resources.
    pub fn expected(prefab: &MissionPrefab, content: &RoundContent) -> Self {
        Self {
            handover: handover(prefab),
            on_collection: flag(&prefab.element, "completeoncollection", false),
            resources: wanted(prefab)
                .into_iter()
                .map(|(id, n)| Resource {
                    prefab: content.prefabs.item(&id),
                    wanted: n,
                    ..Resource::default()
                })
                .collect(),
            ..Self::default()
        }
    }

    /// What clients are told of the start.
    pub(super) fn brought(&self, prefab: &MissionPrefab) -> Brought {
        let names = wanted(prefab).into_iter().map(|(id, _)| id);
        Brought::Mineral {
            caves: self.caves.clone(),
            grown: self.resources.iter().map(|r| r.grown.clone()).collect(),
            relevant: names
                .zip(self.resources.iter().map(|r| r.relevant.clone()))
                .collect(),
        }
    }

    /// The server's resources hang on the walls.
    pub(super) fn receive(
        &mut self,
        sim: &Simulation,
        caves: Vec<usize>,
        grown: Vec<Vec<EntityId>>,
        relevant: Vec<(String, Vec<EntityId>)>,
    ) {
        self.caves = caves;
        for (r, grown) in self.resources.iter_mut().zip(grown) {
            r.cluster = mean(sim, &grown);
            r.grown = grown;
        }
        // Matches original behaviour: the kinds come in the server's order.
        for (r, (_, relevant)) in self.resources.iter_mut().zip(relevant) {
            r.relevant = relevant;
        }
    }

    /// §7.6 "Start".
    pub fn start(prefab: &MissionPrefab, sim: &mut Simulation, s: &Place<'_>) -> Self {
        let mission = &prefab.identifier;
        let mut out = Self::expected(prefab, s.content);
        for ((id, n), mut r) in
            { wanted(prefab).into_iter() }.zip(std::mem::take(&mut out.resources))
        {
            match (r.prefab, s.level) {
                (None, _) => tracing::error!("mineral mission \"{mission}\": no item \"{id}\""),
                (_, None) => {}
                (Some(kind), Some(level)) => {
                    let mut rng = synced(sim);
                    let items = level.mission_resources(
                        s.records,
                        &s.content.prefabs,
                        &MissionResources {
                            prefab: kind,
                            amount: n as i32,
                            position: position(prefab),
                            caves: &out.caves,
                            still_there: &|i| {
                                sim.level_resource(i).is_none_or(|(_, hangs)| hangs)
                                    && sim.loose_item_position(i).is_some()
                            },
                        },
                        &mut rng,
                    );
                    put_back(sim, rng);
                    let records = items
                        .iter()
                        .map(|i| LevelItemRecord {
                            id: i.id,
                            prefab: i.prefab,
                            rect: i.rect,
                            rotation: i.rotation,
                            attached: i.attached,
                            body_angle: i.body_angle,
                            host_wall: i.host_wall,
                        })
                        .collect();
                    r.grown = sim.grow_resources(records);
                    if r.grown.len() < n {
                        tracing::error!(
                            "mineral mission \"{mission}\": only {} of {n} \"{id}\"",
                            r.grown.len()
                        );
                    }
                    out.find_caves(sim, level, &r.grown);
                    r.cluster = mean(sim, &r.grown);
                }
            }
            out.resources.push(r);
        }
        for r in &mut out.resources {
            r.relevant = r.prefab.map(|p| sim.wild_items(p)).unwrap_or_default();
        }
        out
    }

    fn find_caves(&mut self, sim: &Simulation, level: &crate::level::Level, items: &[EntityId]) {
        let at: Vec<[f32; 2]> = items
            .iter()
            .filter_map(|&i| sim.loose_item_position(i))
            .collect();
        for (k, c) in level.caves.iter().enumerate() {
            let a = c.area;
            let inside = at.iter().any(|p| {
                (a.x0() as f32..a.x1() as f32).contains(&p[0])
                    && (a.y0() as f32..a.y1() as f32).contains(&p[1])
            });
            if inside && !self.caves.contains(&k) {
                self.caves.push(k);
            }
        }
    }

    /// The item is on board or with one of the crew.
    fn collected(sim: &Simulation, i: EntityId, s: &Place<'_>) -> bool {
        s.aboard(sim, i)
            || sim
                .mission_item(i)
                .and_then(|i| i.holder)
                .is_some_and(|h| sim.session_crew().contains(&h))
    }

    /// Enough of every resource is collected.
    pub fn enough(&self, sim: &Simulation, s: &Place<'_>) -> bool {
        self.resources.iter().all(|r| {
            let n = r
                .relevant
                .iter()
                .filter(|i| Self::collected(sim, **i, s))
                .take(r.wanted)
                .count();
            n >= r.wanted
        })
    }

    /// One update; the new state.
    pub fn update(&self, sim: &Simulation, state: i32, s: &Place<'_>, at_exit: bool) -> i32 {
        match state {
            0 if self.enough(sim, s) => DONE,
            DONE if at_exit => 2,
            _ => state,
        }
    }

    /// The completion test.
    pub fn completed(&self, sim: &Simulation, state: i32, s: &Place<'_>) -> bool {
        (self.on_collection && state > 0) || self.enough(sim, s)
    }

    /// §7.6 "End": the outpost gets its share, the rest of the mission's
    /// cluster disappears.
    pub fn end(&mut self, sim: &mut Simulation, completed: bool, s: &Place<'_>) {
        for r in self.resources.drain(..) {
            if completed {
                let got: Vec<EntityId> = r
                    .relevant
                    .iter()
                    .copied()
                    .filter(|&i| Self::collected(sim, i, s))
                    .collect();
                // Matches original behaviour: ties go to the even number.
                let n = (self.handover * got.len() as f32).round_ties_even() as usize;
                for i in got.into_iter().take(n) {
                    sim.remove_mission_item(i);
                }
            }
            for i in r.grown {
                if !Self::collected(sim, i, s) {
                    sim.remove_mission_item(i);
                }
            }
        }
        self.caves.clear();
    }

    /// The clusters with something left to collect.
    pub fn clusters(&self, sim: &Simulation, s: &Place<'_>) -> Vec<[f32; 2]> {
        self.resources
            .iter()
            .filter(|r| {
                r.grown
                    .iter()
                    .any(|&i| sim.mission_item(i).is_some() && !Self::collected(sim, i, s))
            })
            .filter_map(|r| r.cluster)
            .collect()
    }
}

fn mean(sim: &Simulation, items: &[EntityId]) -> Option<[f32; 2]> {
    let at: Vec<[f32; 2]> = items
        .iter()
        .filter_map(|&i| sim.loose_item_position(i))
        .collect();
    let n = at.len() as f32;
    let sum = at
        .iter()
        .fold([0.0f32; 2], |a, p| [a[0] + p[0], a[1] + p[1]]);
    (!at.is_empty()).then(|| [sum[0] / n, sum[1] / n])
}
