// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the botanist's goggles read from the planter in view.
//! Rules: `docs/specs/growables.md` §16.

use abyssal_content::prefabs::gardening::SEAWATER;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::character::plant_info::{Level, PlantFacts, PlantInfo};
use abyssal_ui::hud::inventory::HudTexts;

fn prefab_of<'p>(
    sim: &Simulation,
    id: EntityId,
    prefabs: &'p MapPrefabs,
) -> Option<&'p ItemPrefab> {
    { prefabs.items.get(sim.item_draw_state(id)?.prefab) }.map(|p| &**p)
}

/// Does the character wear something that shows plant information?
fn wears_goggles(sim: &Simulation, character: EntityId, prefabs: &MapPrefabs) -> bool {
    sim.equipped_huds_allowed(character)
        && sim.equipped_items(character).into_iter().any(|i| {
            prefab_of(sim, i, prefabs).is_some_and(|p| {
                p.components.iter().any(|c| {
                    c.name.eq_ignore_ascii_case("statushud")
                        && c.element
                            .attr("showplantinfo")
                            .is_some_and(abyssal_xml::values::parse_serialized_bool)
                })
            })
        })
}

/// The planter whose panel shows, `last` being the one of the last frame
/// and `on_panel` whether the mouse is on it.
pub fn target(
    sim: &mut Simulation,
    controlled: Option<EntityId>,
    prefabs: &MapPrefabs,
    last: Option<EntityId>,
    on_panel: bool,
) -> Option<EntityId> {
    let me = controlled?;
    if !wears_goggles(sim, me, prefabs) {
        return None;
    }
    let view = sim.interaction(me)?;
    let planter = |sim: &Simulation, id: &EntityId| sim.planter(*id).is_some();
    // Another item's interface hides it.
    if view.selected.is_some_and(|s| !planter(sim, &s)) {
        return None;
    }
    let kept = last.filter(|l| on_panel && planter(sim, l));
    if kept.is_some() {
        return kept;
    }
    let id = view
        .focused_item
        .filter(|f| planter(sim, f))
        .or(view.selected)?;
    // Without power it sends nothing.
    sim.planter_view(id).filter(|v| v.powered).map(|_| id)
}

/// The panel of a planter.
pub fn read(
    sim: &mut Simulation,
    planter: EntityId,
    prefabs: &MapPrefabs,
    texts: &dyn HudTexts,
) -> Option<PlantInfo> {
    let soil = sim.planter_soil(planter)?;
    let view = sim.planter_view(planter)?;
    let speed = sim.garden_mut().speed;
    let level = |value, range| Level { value, range };
    let light = soil.light / 100.0;
    let mut info = PlantInfo {
        water: level(soil.water, None),
        fertilizer: level(soil.fertilizer, None),
        salinity: [soil.salinity, soil.salinity / SEAWATER],
        light: view.in_hull.then_some(level(light, None)),
        plant: None,
    };
    let Some(seed) = view.first else {
        return Some(info);
    };
    let plant = sim.plant(seed)?;
    let prefab = prefab_of(sim, seed, prefabs)?;
    let p = &plant.props;
    info.water.range = Some([p.too_dry, p.overwater]);
    info.fertilizer.range = Some([p.underfertilized, p.overfertilized]);
    if let Some(l) = &mut info.light {
        l.range = Some([p.not_enough_light / 100.0, p.too_much_light / 100.0]);
    }
    let c = plant.condition(&soil);
    let salt = if c.salt > 0.0 {
        "salinitybonus"
    } else {
        "salinitydamage"
    };
    let effects = [
        (salt, c.salt),
        ("underfertilized", c.starved),
        ("overfertilized", c.overfed),
        ("toodry", c.dry),
        ("overwatered", c.wet),
        ("notenoughlight", c.dark),
        ("toomuchlight", c.bright),
        ("optimal", c.recovery),
    ];
    let named = |id: &str| {
        prefabs
            .items
            .iter()
            .find(|i| i.identifier.eq_ignore_ascii_case(id))
            .map_or_else(|| id.to_owned(), |i| super::inventory::item_name(i, texts))
    };
    let rolls = 3600.0 * speed / p.product_interval.max(f32::EPSILON);
    let bears = !plant.def.products.is_empty();
    info.plant = Some(PlantFacts {
        name: super::machines::plant_name(plant, prefab, texts),
        health: [plant.health(), plant.max_health()],
        decayed: plant.decayed,
        grown: plant.grown,
        optimal: c.optimal,
        // What rounds to nothing is not told.
        effects: effects.into_iter().filter(|e| e.1.abs() >= 0.005).collect(),
        oxygen: plant.vines.len() as f32 * p.oxygen_per_vine,
        products: plant
            .def
            .products
            .iter()
            .map(|i| named(&i.identifier))
            .collect(),
        rate: if bears {
            p.product_chance * plant.product_multiplier() * rolls
        } else {
            0.0
        },
    });
    Some(info)
}
