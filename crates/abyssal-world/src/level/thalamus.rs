// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A Thalamus growing in a wreck during generation: the ammunition of its
//! turrets, its brain and the room it fills, the background of that room,
//! its spawn organs. Everything is drawn from the synced stream.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §5.1, §5.3.

use std::sync::Arc;

use abyssal_content::level_subs::{self, WreckAiConfig};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::item::ItemPrefab;
use abyssal_sim::outpost::dock::own_borders;
use abyssal_sim::sim::inventory::prefab_fits_slot;
use abyssal_sim::{EntityId, EntityKind, MapEntity, Rect as EntityRect, Submarine};

use super::math::{Vec2, inverse_lerp, lerp};
use super::round::Late;
use super::ruins::gap_hulls;

/// A Thalamus as generation left it, for the simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct Thalamus {
    /// Its configuration.
    pub config: Arc<WreckAiConfig>,
    /// The turrets it operates, in item order.
    pub turrets: Vec<EntityId>,
    /// Its brain; without one it never lives.
    pub brain: Option<EntityId>,
    /// Its items, the brain last.
    pub items: Vec<EntityId>,
    /// Its structures, the background of the brain room last.
    pub structures: Vec<EntityId>,
    /// The organs that send reinforcements.
    pub organs: Vec<EntityId>,
    /// Doors of the brain room, jammed while it lives.
    pub jammed_doors: Vec<EntityId>,
}

/// The `subcategory` of an item prefab.
pub(super) fn item_subcategory(prefabs: &MapPrefabs, prefab: usize) -> &str {
    prefabs.items.get(prefab).map_or("", |p| subcategory(p))
}

fn subcategory(p: &ItemPrefab) -> &str {
    let attr = |name: &str| {
        p.attributes
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    level_subs::subcategory(attr("category"), attr("subcategory"))
}

/// The entity's prefab belongs to the Thalamus (§5.2).
pub(super) fn belongs(prefabs: &MapPrefabs, config: &WreckAiConfig, e: &MapEntity) -> bool {
    match &e.kind {
        EntityKind::Item(i) => prefabs
            .items
            .get(i.prefab)
            .is_some_and(|p| config.owns(subcategory(p), &p.tags)),
        EntityKind::Structure(s) => prefabs
            .structures
            .get(s.prefab)
            .is_some_and(|p| config.owns(&p.subcategory, &p.tags)),
        _ => false,
    }
}

fn has_tag(tags: &[String], tag: &str) -> bool {
    !tag.is_empty() && tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
}

/// The items linked to `from`, followed to any depth, depth first.
fn linked_items(sub: &Submarine, from: EntityId) -> Vec<EntityId> {
    fn visit(sub: &Submarine, from: EntityId, out: &mut Vec<EntityId>) {
        let Some(e) = sub.entity(from) else { return };
        for &l in &e.links {
            let item = sub
                .entity(l)
                .is_some_and(|x| matches!(x.kind, EntityKind::Item(_)));
            if item && !out.contains(&l) {
                out.push(l);
                visit(sub, l, out);
            }
        }
    }
    let mut out = Vec::new();
    visit(sub, from, &mut out);
    out
}

/// The hull a sub-local point lies in (list order).
fn hull_of(sub: &Submarine, p: [f32; 2]) -> Option<&MapEntity> {
    sub.entities
        .iter()
        .find(|e| matches!(e.kind, EntityKind::Hull(_)) && e.rect.contains(p))
}

/// The door item whose gap is `gap`.
fn door_of<'a>(sub: &'a Submarine, prefabs: &MapPrefabs, gap: EntityId) -> Option<&'a MapEntity> {
    sub.entities.iter().find(|d| {
        matches!(&d.kind, EntityKind::Item(i)
            if prefabs.items.get(i.prefab).is_some_and(|p| p.door.is_some()))
            && d.links.iter().find(|l| {
                sub.entity(**l)
                    .is_some_and(|x| matches!(x.kind, EntityKind::Gap(_)))
            }) == Some(&gap)
    })
}

/// Rooms the brain fits in, with their weights (§5.3). `min` is the brain's
/// size, `items` the Thalamus items, `airlock_outside` tells whether an item
/// tagged `airlock` lies outside a hull.
pub(super) fn brain_rooms(
    sub: &Submarine,
    prefabs: &MapPrefabs,
    min: [i32; 2],
    items: &[EntityId],
    airlock_outside: &dyn Fn(&MapEntity) -> bool,
) -> Vec<(EntityId, f32)> {
    let gaps = gap_hulls(sub);
    let borders = own_borders(sub, prefabs);
    let reach = borders.w.max(borders.h) as f32 / 2.0;
    let enough = [min[0] as f32 * 2.0, min[1] as f32 * 1.1];
    let mut out: Vec<(EntityId, f32)> = Vec::new();
    for h in &sub.entities {
        let EntityKind::Hull(hull) = &h.kind else {
            continue;
        };
        let linked = h.links.iter().any(|l| {
            sub.entity(*l)
                .is_some_and(|x| matches!(x.kind, EntityKind::Hull(_)))
        });
        if linked {
            continue;
        }
        let centre = h.rect.center();
        let open = sub.entities.iter().any(|g| {
            let EntityKind::Gap(gap) = &g.kind else {
                return false;
            };
            let sides = gaps.get(&g.id).map_or(&[][..], Vec::as_slice);
            if !sides.contains(&h.id) {
                return false;
            }
            let broken = door_of(sub, prefabs, g.id)
                .is_some_and(|d| matches!(&d.kind, EntityKind::Item(i) if i.condition <= 0.0));
            (gap.open > 0.0 || broken) && (sides.len() < 2 || g.rect.center()[1] < centre[1])
        });
        if open {
            continue;
        }
        let taken = items.iter().any(|&i| {
            sub.entity(i).is_some_and(|e| {
                let wire = matches!(&e.kind, EntityKind::Item(x) if has_tag(&x.tags, "wire"));
                !wire && hull_of(sub, e.rect.center()).is_some_and(|x| x.id == h.id)
            })
        });
        if taken || h.rect.w < min[0] || h.rect.h < min[1] {
            continue;
        }
        let airlock = hull.room_name.to_lowercase().contains("airlock") || airlock_outside(h);
        let weight = if airlock {
            0.0
        } else {
            let d = Vec2::new(centre[0], centre[1]).length();
            let near = lerp(1.0, 0.5, inverse_lerp(0.0, reach, d));
            let wide = lerp(
                0.5,
                1.0,
                inverse_lerp(min[0] as f32, enough[0], h.rect.w as f32),
            );
            let high = lerp(
                0.5,
                1.0,
                inverse_lerp(min[1] as f32, enough[1], h.rect.h as f32),
            );
            high * wide * near
        };
        if weight > 0.0 || out.is_empty() {
            out.push((h.id, weight));
        }
    }
    out
}

impl Late<'_, '_, '_, '_> {
    /// §5.1: grows a Thalamus in wreck `s`. `None` without a configuration.
    pub(super) fn create_thalamus(&mut self, s: usize) -> Option<Thalamus> {
        let prefabs = self.content.prefabs;
        let turrets = self.wake_turrets(s);
        let configs = &self.content.outposts.level_subs.wreck_ai;
        let k = self.g.rng.pick(configs.len(), "thalamus.config")?;
        let config = Arc::clone(&configs[k]);
        for &t in &turrets {
            self.load_turret(s, t, &config);
        }
        let mut out = Thalamus {
            config: Arc::clone(&config),
            turrets,
            brain: None,
            items: Vec::new(),
            structures: Vec::new(),
            organs: Vec::new(),
            jammed_doors: Vec::new(),
        };
        let mut brains: Vec<usize> = (0..prefabs.items.len())
            .filter(|&i| {
                let p = &prefabs.items[i];
                config.owns(subcategory(p), &p.tags) && has_tag(&p.tags, &config.brain)
            })
            .collect();
        brains.sort_by_key(|&i| prefabs.items[i].uint_id);
        let Some(k) = self.g.rng.pick(brains.len(), "thalamus.brain") else {
            self.warn(format!("no brain prefab for \"{}\"", config.entity));
            return Some(out);
        };
        let own = |sub: &Submarine, items: bool| -> Vec<EntityId> {
            sub.entities
                .iter()
                .filter(|e| matches!(e.kind, EntityKind::Item(_)) == items)
                .filter(|e| belongs(prefabs, &config, e))
                .map(|e| e.id)
                .collect()
        };
        out.items = own(&self.world.submarines[s], true);
        let brain = match self.world.add_item(s, brains[k], prefabs, [0.0; 2]) {
            Ok(id) => id,
            Err(e) => {
                self.warn(format!("the brain of a Thalamus: {e}"));
                return Some(out);
            }
        };
        out.items.push(brain);
        let Some(room) = self.brain_room(s, brain, &out.items) else {
            self.warn(format!(
                "no room for a brain in {}",
                self.world.submarines[s].name
            ));
            return Some(out);
        };
        self.fill(s, room);
        let (room_rect, centre) = {
            let r = self.world.submarines[s].entity(room)?.rect;
            (r, r.center())
        };
        if let Some(e) = self.entity_mut(s, brain) {
            e.rect.x = (centre[0] - e.rect.w as f32 / 2.0).round_ties_even() as i32;
            e.rect.y = (centre[1] + e.rect.h as f32 / 2.0).round_ties_even() as i32;
        }
        let sub = &self.world.submarines[s];
        let gaps = gap_hulls(sub);
        out.jammed_doors = sub
            .entities
            .iter()
            .filter(|g| gaps.get(&g.id).is_some_and(|h| h.contains(&room)))
            .filter_map(|g| door_of(sub, prefabs, g.id))
            .map(|d| d.id)
            .collect();
        self.background(s, &config, room_rect);
        for &i in &out.items {
            let Some(e) = self.entity_mut(s, i) else {
                continue;
            };
            e.disabled = false;
            let at = e.rect.center();
            let organ = matches!(&e.kind, EntityKind::Item(x) if has_tag(&x.tags, &config.spawner));
            if organ && !out.organs.contains(&i) {
                out.organs.push(i);
                if let Some(h) = hull_of(&self.world.submarines[s], at).map(|h| h.id) {
                    self.fill(s, h);
                }
            }
        }
        out.structures = own(&self.world.submarines[s], false);
        out.brain = Some(brain);
        Some(out)
    }

    fn entity_mut(&mut self, sub: usize, id: EntityId) -> Option<&mut MapEntity> {
        self.world.submarines[sub]
            .entities
            .iter_mut()
            .find(|e| e.id == id)
    }

    /// Fills a hull with water.
    fn fill(&mut self, sub: usize, hull: EntityId) {
        if let Some(e) = self.entity_mut(sub, hull) {
            let volume = e.rect.w as f32 * e.rect.h as f32;
            if let EntityKind::Hull(h) = &mut e.kind {
                h.water = volume;
            }
        }
    }

    /// §5.1 step 1: the turrets, repaired with everything linked to them.
    fn wake_turrets(&mut self, s: usize) -> Vec<EntityId> {
        let prefabs = self.content.prefabs;
        let sub = &self.world.submarines[s];
        let turrets: Vec<(EntityId, Vec<EntityId>)> = sub
            .entities
            .iter()
            .filter(|e| {
                matches!(&e.kind, EntityKind::Item(i)
                    if prefabs.items.get(i.prefab).is_some_and(|p| p.turret.is_some()))
            })
            .map(|e| (e.id, e.links.clone()))
            .collect();
        for (t, links) in &turrets {
            for id in std::iter::once(t).chain(links) {
                if let Some(e) = self.entity_mut(s, *id)
                    && let EntityKind::Item(i) = &mut e.kind
                {
                    i.condition = 100.0;
                }
            }
        }
        turrets.into_iter().map(|(t, _)| t).collect()
    }

    /// §5.1 step 3: ammunition for the empty slots of what is linked to a
    /// turret. (The original removes the turret when a slot refuses the
    /// chosen item; an empty slot never refuses an item it accepts.)
    fn load_turret(&mut self, s: usize, turret: EntityId, config: &WreckAiConfig) {
        let prefabs = self.content.prefabs;
        for id in linked_items(&self.world.submarines[s], turret) {
            let Some(e) = self.world.submarines[s].entity(id) else {
                continue;
            };
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(def) = prefabs
                .items
                .get(item.prefab)
                .and_then(|p| p.inventory.containers.first())
            else {
                continue;
            };
            let at = e.rect.center();
            let empty: Vec<usize> = item
                .contained
                .iter()
                .enumerate()
                .filter(|(_, c)| c.is_empty())
                .map(|(i, _)| i)
                .collect();
            for slot in empty {
                let mut fitting: Vec<usize> = (0..prefabs.items.len())
                    .filter(|&i| {
                        let p = &prefabs.items[i];
                        prefab_fits_slot(def, slot, &p.inventory)
                            && !config
                                .forbidden_ammunition
                                .iter()
                                .any(|f| f.eq_ignore_ascii_case(&p.identifier))
                    })
                    .collect();
                fitting.sort_by_key(|&i| prefabs.items[i].uint_id);
                let Some(k) = self.g.rng.pick(fitting.len(), "thalamus.ammo") else {
                    continue;
                };
                match self.world.add_item(s, fitting[k], prefabs, at) {
                    Ok(ammo) => self.world.put_into(s, ammo, id, 0, slot),
                    Err(e) => self.warn_once(&format!("ammunition of a Thalamus: {e}")),
                }
            }
        }
    }

    /// §5.1 step 7: the room of the brain.
    fn brain_room(&mut self, s: usize, brain: EntityId, items: &[EntityId]) -> Option<EntityId> {
        let e = self.world.submarines[s].entity(brain)?;
        // Matches original behaviour: the scaled size times the scale again.
        let min = [
            (e.rect.w as f32 * e.scale) as i32,
            (e.rect.h as f32 * e.scale) as i32,
        ];
        let prefabs = self.content.prefabs;
        let tagged: Vec<(usize, [f32; 2])> = self
            .world
            .submarines
            .iter()
            .enumerate()
            .flat_map(|(i, sub)| sub.entities.iter().map(move |e| (i, e)))
            .filter(|(_, e)| matches!(&e.kind, EntityKind::Item(x) if has_tag(&x.tags, "airlock")))
            .map(|(i, e)| (i, e.rect.center()))
            .collect();
        let airlock = |h: &MapEntity| tagged.iter().any(|(i, p)| *i != s || !h.rect.contains(*p));
        let rooms = brain_rooms(&self.world.submarines[s], prefabs, min, items, &airlock);
        let weights: Vec<f32> = rooms.iter().map(|(_, w)| *w).collect();
        if let Some(k) = self.g.rng.weighted(&weights, "thalamus.room") {
            return Some(rooms[k].0);
        }
        tracing::warn!(
            "no good room for a brain in {}: using any",
            self.world.submarines[s].name
        );
        let hulls: Vec<EntityId> = self.world.submarines[s]
            .entities
            .iter()
            .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
            .map(|e| e.id)
            .collect();
        let k = self.g.rng.pick(hulls.len(), "thalamus.any_room")?;
        Some(hulls[k])
    }

    /// §5.1 step 10: the background of the brain room.
    fn background(&mut self, s: usize, config: &WreckAiConfig, room: EntityRect) {
        let prefabs = self.content.prefabs;
        let mut fitting: Vec<usize> = (0..prefabs.structures.len())
            .filter(|&i| {
                let p = &prefabs.structures[i];
                config.owns(&p.subcategory, &p.tags) && has_tag(&p.tags, &config.background)
            })
            .collect();
        fitting.sort_by_key(|&i| {
            abyssal_content::afflictions::uint_identifier(&prefabs.structures[i].identifier)
        });
        let Some(k) = self.g.rng.pick(fitting.len(), "thalamus.background") else {
            return;
        };
        match self.world.add_structure(s, fitting[k], prefabs, room) {
            Ok(id) => {
                let depth = prefabs.structures[fitting[k]]
                    .sprite
                    .as_ref()
                    .map_or(0.5, |d| d.depth);
                if let Some(e) = self.entity_mut(s, id) {
                    e.sprite_depth = Some(depth - 0.01);
                }
            }
            Err(e) => self.warn(format!("the brain room of a Thalamus: {e}")),
        }
    }
}
