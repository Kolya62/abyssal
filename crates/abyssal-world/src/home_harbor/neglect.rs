// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The player's outpost gets dirty while nobody is there: machines drip
//! oil, pets and water soil the rooms.
//!
//! Rules: `docs/specs/home-harbor/04-makers.md` §8.

use abyssal_content::home_harbor::OutpostSettings;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_core::random::{MtRandom, range_f32, shuffle};
use abyssal_sim::sim::decals::AddDecal;
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::{Simulation, World};

/// The decal machines leave.
const OIL: &str = "oilyspatter";
/// Matches original behaviour: a machine drips once in so many world steps.
const DRIPS_EVERY: f32 = 20.0;
/// What a pet and a room full of water add in a world step, and the most it
/// can be (percent).
const PET: f32 = 3.0;
const FLOODED: f32 = 15.0;
const MOST: f32 = 10.0;

/// A machine that a mechanic keeps running.
fn drips(p: &ItemPrefab) -> bool {
    let category = p
        .attributes
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("category"));
    let machine = category.is_some_and(|(_, v)| {
        v.split(',')
            .any(|c| c.trim().eq_ignore_ascii_case("machine"))
    });
    let has = |name: &str| p.components.iter().any(|c| c.element.is(name));
    let repairable = p.components.iter().find(|c| c.element.is("repairable"));
    machine
        && (has("powered") || p.components.iter().any(|c| is_powered(&c.name)))
        && repairable.is_some_and(|c| {
            let skills = c.element.children_named("requiredskill");
            { skills }.any(|s| {
                let id = s.attr("identifier").or_else(|| s.attr("name"));
                id.is_some_and(|i| i.trim().eq_ignore_ascii_case("mechanical"))
            })
        })
}

/// Components that take power.
fn is_powered(name: &str) -> bool {
    const KINDS: [&str; 12] = [
        "pump",
        "engine",
        "fabricator",
        "deconstructor",
        "oxygengenerator",
        "reactor",
        "steering",
        "sonar",
        "minimap",
        "powercontainer",
        "powertransfer",
        "electricaldischarger",
    ];
    KINDS.iter().any(|k| k.eq_ignore_ascii_case(name))
}

/// `steps` world steps of neglect. Mechanics at work look after some machines
/// of the outpost itself.
pub(crate) fn soil(
    sim: &mut Simulation,
    records: &World,
    prefabs: &MapPrefabs,
    settings: &OutpostSettings,
    (sub, parts): (usize, &[usize]),
    steps: i32,
    rng: &mut MtRandom,
) {
    if steps <= 0 {
        return;
    }
    let steps = steps as f32;
    let mut maintained = sim.machines_maintained(sub);
    let mut machines: Vec<(usize, [f32; 2], [i32; 2])> = Vec::new();
    for it in sim.item_saves() {
        let prefab = prefabs
            .item(&it.identifier)
            .and_then(|i| prefabs.items.get(i));
        if parts.contains(&it.sub)
            && it.place == ItemPlace::Free
            && prefab.is_some_and(|p| drips(p))
            && let Some(o) = sim.physics().submarine_world_position(it.sub)
        {
            let c = it.rect.center();
            let at = [o[0] + c[0], o[1] + c[1]];
            machines.push((it.sub, at, [it.rect.w, it.rect.h]));
        }
    }
    // Which of them are looked after is a matter of chance.
    shuffle(rng, &mut machines);
    for (own, at, size) in machines {
        if maintained > 0 && own == sub {
            maintained -= 1;
            continue;
        }
        let chance = steps / DRIPS_EVERY * settings.oil_decal_chance;
        if range_f32(rng, 0.0, 1.0) > chance {
            continue;
        }
        let far = range_f32(rng, 0.0, size[0].min(size[1]) as f32 * 0.25);
        let angle = range_f32(rng, 0.0, std::f32::consts::TAU);
        let at = [at[0] + angle.cos() * far, at[1] + angle.sin() * far];
        sim.add_decal(OIL, None, &AddDecal::at(at, 1.0));
    }
    let pets: Vec<_> = { sim.character_briefs().into_iter() }
        .filter(|c| sim.pet(c.id).is_some())
        .filter_map(|c| c.hull)
        .collect();
    for h in sim.hull_snapshots() {
        let rect = { records.submarines.get(h.sub) }.and_then(|s| s.entity(h.id));
        let Some(rect) = rect.map(|e| e.rect).filter(|_| parts.contains(&h.sub)) else {
            continue;
        };
        let pets = pets.iter().filter(|p| **p == h.id).count() as f32;
        let volume = (rect.w as f32 * rect.h as f32).max(1.0);
        let dirt = (pets * PET + h.water / volume * FLOODED).min(MOST);
        if dirt > 0.0 {
            let amount = dirt / 100.0 * steps * settings.hull_dirtiness;
            sim.soil_hull(h.id, amount);
        }
    }
}

/// How dirty a room has to be for vermin: an empty one, and one that people
/// use.
const DIRTY: [f32; 2] = [0.2, 0.5];

/// How many vents of an outpost with so many modules can hold a nest.
fn most_nests(modules: usize) -> usize {
    match modules {
        0..=3 => 0,
        4..=10 => 1,
        _ => 2,
    }
}

/// Vermin nests in the vents of dirty rooms
/// (`docs/specs/home-harbor/08-devices.md` §7).
pub(crate) fn infest(
    sim: &mut Simulation,
    parts: &[usize],
    modules: usize,
    steps: i32,
    rng: &mut MtRandom,
) {
    if steps <= 0 {
        return;
    }
    let mut vents = sim.vent_places();
    vents.retain(|v| parts.contains(&v.sub));
    // Older saves may have nests in wet rooms.
    for v in vents.iter_mut().filter(|v| v.infested && v.wet) {
        v.infested = !sim.infest(v.item, false);
    }
    let mut nests = vents.iter().filter(|v| v.infested).count();
    for v in vents.iter().filter(|v| v.suits) {
        if nests >= most_nests(modules) {
            break;
        }
        let dirt = sim.hull_dirt(v.hull);
        if dirt < DIRTY[usize::from(v.lived_in)] {
            continue;
        }
        let mut chance = steps as f32 / 5.0 * dirt;
        if v.lived_in {
            chance *= 0.5;
        }
        if range_f32(rng, 0.0, 1.0) <= chance {
            sim.infest(v.item, true);
            // Matches original behaviour: a vent that has a nest already
            // counts again.
            nests += 1;
        }
    }
}
