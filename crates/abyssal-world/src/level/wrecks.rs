// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wrecks and the beacon station (stage 20): which files, how many, their
//! places on the main path, the water in the wrecks and whether a Thalamus
//! lives in them.
//!
//! Rules: `docs/specs/level-ruins-wrecks.md` §2.2, §3.6, §4, §7.1.

use abyssal_core::collections::HashSet;

use abyssal_content::level_subs::{LevelSubFile, is_thalamus};
use abyssal_content::outposts::modules::id_eq;
use abyssal_core::random::shuffle;
use abyssal_sim::outpost::dock::move_with_docked;
use abyssal_sim::{EntityKind, draw_wearables};

use super::generate::LevelGenError;
use super::math::Vec2;
use super::round::Late;
use super::{Beacon, PositionOfInterest, PositionType, Wreck};

/// How often another try is made with the same wreck (§4.4).
const TRIES: usize = 2;
/// Added to the real-world depth of a wreck for its walls (m).
const CRUSH_MARGIN: f32 = 1000.0;

/// What the round's missions want of the wrecks (§4.1–§4.3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WreckRequest {
    /// A wreck that must appear (file name without extension, or path end).
    pub forced: Option<String>,
    /// Missions that need a wreck of their own.
    pub specific: usize,
    /// Some mission needs a wreck, any wreck.
    pub any: bool,
    /// Some mission needs a Thalamus.
    pub thalamus: bool,
    /// Wrecks are off (PvP servers).
    pub disabled: bool,
    /// Nothing lives in them (duels without monsters).
    pub no_thalamus: bool,
}

/// What the round's missions want of the beacon station (§7.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BeaconRequest {
    /// Some mission needs a station.
    pub required: bool,
    /// It must stand near the middle of the level.
    pub in_middle: bool,
    /// A certain station (file name without extension, or path end).
    pub forced: Option<String>,
}

/// The file a request names: by its stem, else by the end of its path.
fn named(files: &[LevelSubFile], name: &str) -> Option<usize> {
    let wanted = name.replace('\\', "/").to_lowercase();
    files
        .iter()
        .position(|f| id_eq(&f.file.stem, name))
        .or_else(|| {
            files.iter().position(|f| {
                f.file
                    .path
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_lowercase()
                    .ends_with(&wanted)
            })
        })
}

impl Late<'_, '_, '_, '_> {
    /// §4: chooses and places the wrecks.
    pub(super) fn wrecks(&mut self) -> Result<(), LevelGenError> {
        self.g.reset()?;
        let want = self.req.wrecks.clone();
        if want.disabled {
            return Ok(());
        }
        let content = self.content.outposts;
        let files = &content.level_subs.wrecks;
        let difficulty = self.g.level.difficulty;
        let mut placeable: Vec<usize> = (0..files.len())
            .filter(|&i| files[i].placeable(difficulty))
            .collect();
        if placeable.is_empty() {
            if !files.is_empty() {
                self.warn(format!("no wreck fits the level difficulty {difficulty}"));
            }
            return Ok(());
        }
        shuffle(&mut *self.g.rng, &mut placeable);
        let n = i32::try_from(placeable.len()).unwrap_or(i32::MAX);
        let (lo, hi) = (
            self.g.level.params.min_wreck_count.min(n),
            self.g.level.params.max_wreck_count.min(n),
        );
        let mut count = self.g.rng.range_i(lo, hi + 1, "wrecks.count");
        if want.any || want.specific > 0 {
            count = count.max(want.specific as i32 + i32::from(want.any));
        }
        if want.thalamus {
            let mut inhabited: Vec<usize> = placeable
                .iter()
                .copied()
                .filter(|&i| files[i].thalamus)
                .collect();
            if !inhabited.is_empty() {
                shuffle(&mut *self.g.rng, &mut inhabited);
                for i in inhabited {
                    placeable.retain(|&p| p != i);
                    placeable.insert(0, i);
                }
            }
        }
        if let Some(name) = &want.forced {
            match named(files, name) {
                Some(i) => {
                    placeable.retain(|&p| p != i);
                    placeable.insert(0, i);
                    if want.thalamus && !files[i].thalamus {
                        count = count.max(2);
                    }
                }
                None => self.warn(format!("no wreck file \"{name}\"")),
            }
            count = count.max(1);
        }
        let mut spawned = false;
        for _ in 0..count {
            let before = self.g.level.contents.wrecks.len();
            for _ in 0..TRIES {
                let Some(&first) = placeable.first() else {
                    break;
                };
                let forced = want.thalamus && !spawned;
                if !self.place_wreck(&files[first], forced) {
                    continue;
                }
                spawned |= files[first].thalamus;
                if placeable.len() > 1 {
                    placeable.remove(0);
                }
                break;
            }
            if self.g.level.contents.wrecks.len() == before {
                self.g.level.contents.wrecks_without_place += 1;
            }
        }
        // §4.5.
        for k in 0..self.g.level.contents.wrecks.len() {
            let s = self.g.level.contents.wrecks[k].submarine;
            let depth = self.real_world_depth(self.world.submarines[s].position[1]);
            self.world
                .set_crush_depth(s, self.content.prefabs, depth + CRUSH_MARGIN);
            self.linked_crush_depth(s);
        }
        Ok(())
    }

    /// Real-world depth (m) of a level height as the round shows it.
    fn real_world_depth(&self, y: f32) -> f32 {
        let initial = self.req.campaign.then_some(self.req.data.initial_depth);
        self.g.level.real_world_depth(y, initial)
    }

    /// §2.2: nothing docked to a level submarine breaks above the level's
    /// bottom.
    pub(super) fn linked_crush_depth(&mut self, sub: usize) {
        let least = self.real_world_depth(0.0) + CRUSH_MARGIN;
        for s in self.world.connected_at_load(sub) {
            let now = self.world.crush_depth(s, self.content.prefabs);
            if now.is_finite() {
                self.world
                    .set_crush_depth(s, self.content.prefabs, now.max(least));
            }
        }
    }

    /// Loads a file at `at` (§3.6): the submarine's index.
    fn load_level_sub(&mut self, file: &LevelSubFile, kind: &str, at: Vec2) -> Option<usize> {
        self.flush_ids();
        let hidden = [0.0, self.g.level.height as f32 + 100_000.0];
        let first = self.world.submarines.len();
        let s = match self
            .world
            .load_submarine(&file.file.root(), self.content.prefabs, hidden)
        {
            Ok(s) => s,
            Err(e) => {
                self.warn(format!("loading {}: {e}", file.file.stem));
                return None;
            }
        };
        draw_wearables(self.world, first, self.content.prefabs, &mut *self.g.rng);
        self.world.submarines[s].sub_type = kind.to_owned();
        self.g.level.positions_of_interest.push(PositionOfInterest {
            position: at.trunc(),
            position_type: if kind == "Wreck" {
                PositionType::Wreck
            } else {
                PositionType::BeaconStation
            },
            cave: None,
            ruin: None,
            submarine: Some(s),
            is_valid: true,
        });
        Some(s)
    }

    /// The loaded submarine takes its place; so does what is docked to it.
    fn place_level_sub(&mut self, sub: usize, at: Vec2) {
        move_with_docked(self.world, sub, [at.x, at.y]);
        let slot = self.g.level.bodies.len();
        for s in self.world.connected_at_load(sub) {
            self.placed.push(s);
            self.g.level.submarine_body_slots.push((s, slot));
        }
    }

    /// One placement of a wreck with its water and its Thalamus (§4.4).
    fn place_wreck(&mut self, file: &LevelSubFile, force_thalamus: bool) -> bool {
        let Some(at) = self.find_place_on_path(file, false) else {
            tracing::debug!("no place for the wreck {}", file.file.stem);
            return false;
        };
        let Some(s) = self.load_level_sub(file, "Wreck", at) else {
            return false;
        };
        self.flood(s);
        let chance = self.g.level.params.thalamus_probability;
        let by_chance = self.g.rng.range_f(0.0, 1.0, "wrecks.thalamus") <= chance;
        let prefabs = self.content.prefabs;
        let inhabited = self.world.submarines[s].entities.iter().any(|e| {
            matches!(&e.kind, EntityKind::Item(i)
                if is_thalamus(super::thalamus::item_subcategory(prefabs, i.prefab)))
        });
        let wanted = !self.req.wrecks.no_thalamus && (force_thalamus || by_chance);
        let ai = if wanted && inhabited {
            self.create_thalamus(s)
        } else {
            None
        };
        if ai.is_none() {
            self.remove_thalamus(s);
        }
        self.place_level_sub(s, at);
        self.g.level.contents.wrecks.push(Wreck {
            submarine: s,
            file: file.file.stem.clone(),
            thalamus: ai,
        });
        true
    }

    /// §4.4 step 2: some dry rooms are flooded.
    fn flood(&mut self, sub: usize) {
        let p = std::sync::Arc::clone(&self.g.level.params);
        for k in 0..self.world.submarines[sub].entities.len() {
            let e = &self.world.submarines[sub].entities[k];
            let EntityKind::Hull(h) = &e.kind else {
                continue;
            };
            let volume = e.rect.w as f32 * e.rect.h as f32;
            if h.water > 0.0 {
                continue;
            }
            if self.g.rng.range_f(0.0, 1.0, "wrecks.flood") > p.wreck_hull_flooding_chance {
                continue;
            }
            let part = self.g.rng.range_f(
                p.wreck_flooding_hull_min_water_percentage,
                p.wreck_flooding_hull_max_water_percentage,
                "wrecks.water",
            );
            if let EntityKind::Hull(h) = &mut self.world.submarines[sub].entities[k].kind {
                h.water = h.water.max(volume * part);
            }
        }
    }

    /// §5.2: removes what belongs to a Thalamus.
    fn remove_thalamus(&mut self, sub: usize) {
        let prefabs = self.content.prefabs;
        let configs = &self.content.outposts.level_subs.wreck_ai;
        let ids: HashSet<_> = self.world.submarines[sub]
            .entities
            .iter()
            .filter(|e| {
                configs
                    .iter()
                    .any(|c| super::thalamus::belongs(prefabs, c, e))
            })
            .map(|e| e.id)
            .collect();
        self.world.remove_entities(sub, &ids);
    }

    /// §7.1: the beacon station.
    pub(super) fn beacon_station(&mut self) -> Result<(), LevelGenError> {
        self.g.reset()?;
        let want = self.req.beacon.clone();
        let by_params = self.g.level.params.force_beacon_station.clone();
        if !want.required
            && !self.req.data.has_beacon_station
            && want.forced.is_none()
            && by_params.trim().is_empty()
        {
            return Ok(());
        }
        let files = &self.content.outposts.level_subs.beacons;
        if files.is_empty() {
            self.warn("no beacon station files".to_owned());
            return Ok(());
        }
        let mut chosen = None;
        if !by_params.trim().is_empty() {
            // Relative to the parameter set's package.
            let path = by_params.replace("%ModDir%", "");
            chosen = named(files, path.trim());
            if chosen.is_none() {
                self.warn(format!("no beacon station file \"{by_params}\""));
            }
        } else if let Some(name) = &want.forced {
            chosen = named(files, name);
        }
        let chosen = match chosen {
            Some(i) => i,
            None => {
                let difficulty = self.g.level.difficulty;
                let fitting: Vec<usize> = (0..files.len())
                    .filter(|&i| files[i].placeable(difficulty))
                    .collect();
                let Some(k) = self.g.rng.pick(fitting.len(), "beacon.file") else {
                    self.warn(format!(
                        "no beacon station fits the level difficulty {difficulty}"
                    ));
                    return Ok(());
                };
                fitting[k]
            }
        };
        let file = &files[chosen];
        let Some(at) = self.find_place_on_path(file, want.required && want.in_middle) else {
            tracing::info!("no place for the beacon station {}", file.file.stem);
            self.g.level.contents.beacon_failed = true;
            return Ok(());
        };
        if let Some(s) = self.load_level_sub(file, "BeaconStation", at) {
            self.place_level_sub(s, at);
            self.g.level.contents.beacon = Some(Beacon {
                submarine: s,
                file: file.file.stem.clone(),
                allow_damaged_walls: file.allow_damaged_walls,
                allow_damaged_devices: file.allow_damaged_devices,
                allow_disconnected_wires: file.allow_disconnected_wires,
            });
        }
        Ok(())
    }
}
