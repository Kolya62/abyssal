// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Plants and planters in saves, both ways.
//! Rules: `docs/specs/growables.md` §19.

use std::sync::Arc;

use abyssal_xml::format::{bool_x, float_s, float_x, parse_float_any};
use abyssal_xml::{Element, values};

use super::plant::Plant;
use super::planter::Planter;
use super::vines::Vine;
use crate::sim::ballast_flora::Foliage;

/// Sets an attribute of a copied element, keeping its place.
fn put(el: &mut Element, name: &str, value: String) {
    match el
        .attributes
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
    {
        Some((_, v)) => *v = value,
        None => el.attributes.push((name.to_owned(), value)),
    }
}

fn int(el: &Element, name: &str, default: i32) -> i32 {
    el.attr(name)
        .and_then(|v| values::parse_i32(v.trim()).ok())
        .unwrap_or(default)
}

fn float(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| parse_float_any(v.trim()))
        .unwrap_or(default)
}

/// The packed foliage of old saves (§19.2 step 1).
fn unpack(v: i32) -> Foliage {
    Foliage {
        variant: (v & 15) - 1,
        scale: ((v >> 4) & 15) as f32 / 10.0,
        rotation: (((v >> 8) & 15) as f32 / 10.0 * std::f32::consts::TAU).to_degrees(),
    }
}

fn foliage(el: Option<&Element>) -> Foliage {
    el.map_or_else(Foliage::default, |e| Foliage {
        variant: int(e, "variant", -1),
        rotation: float(e, "rotation", 0.0),
        scale: float(e, "scale", 1.0),
    })
}

fn load_vine(el: &Element) -> Vine {
    let packed = el.attr("flowerconfig").zip(el.attr("leafconfig")).is_some();
    let of = |old: &str, child: &str| {
        if packed {
            unpack(int(el, old, 0))
        } else {
            foliage(el.child(child))
        }
    };
    let side = |name: &str| (int(el, name, 0) & 15) as u8;
    let mut v = Vine {
        position: el
            .attr("pos")
            .and_then(|p| values::parse_vec2(p).ok())
            .unwrap_or([0.0; 2]),
        tile: side("tile"),
        sides: side("sides"),
        blocked: side("blockedsides"),
        failed: int(el, "failedattempts", 0),
        flower: of("flowerconfig", "flowerconfig"),
        leaf: of("leafconfig", "leafconfig"),
        source: Some(Arc::new(el.clone())),
        ..Vine::default()
    };
    v.set_step(float(el, "growthscale", 0.0));
    v
}

/// Applies a saved `<Growable>` element (§19.2). Flower tiles the element
/// does not have stay as they are.
pub(crate) fn load_plant(plant: &mut Plant, el: &Element) {
    plant.vines = el.children_named("vine").map(load_vine).collect();
    plant.update_max_health();
    for (name, value) in &el.attributes {
        // Not a saved property.
        if !name.eq_ignore_ascii_case("drawoffset") {
            plant.props.set_text(name, value);
        }
    }
    // The saved tuning can give another maximum.
    plant.update_max_health();
    if let Some(h) = el.attr("health").and_then(|v| parse_float_any(v.trim())) {
        plant.set_health(h);
    }
    let tiles: Vec<i32> = el
        .attr("flowertiles")
        .unwrap_or("")
        .split(',')
        .filter_map(|v| values::parse_i32(v.trim()).ok())
        .collect();
    if tiles.iter().any(|&t| t != 0) {
        plant.flower_tiles = tiles;
    }
    plant.decayed = el
        .attr("decayed")
        .is_some_and(|v| values::parse_bool(v).unwrap_or(false));
}

fn save_foliage(vine: &mut Element, name: &str, f: &Foliage) {
    let at = vine
        .children
        .iter()
        .position(|c| c.is(name))
        .unwrap_or_else(|| {
            vine.children.push(Element {
                name: name.to_owned(),
                ..Element::default()
            });
            vine.children.len() - 1
        });
    let el = &mut vine.children[at];
    put(el, "variant", f.variant.to_string());
    put(el, "rotation", float_x(f.rotation));
    put(el, "scale", float_x(f.scale));
}

/// The `<Vine>` elements (§19.1); what the loaded ones had besides stays.
pub fn save_vines(plant: &Plant) -> Vec<Element> {
    plant
        .vines
        .iter()
        .map(|v| {
            let mut el = v.source.as_deref().cloned().unwrap_or_else(|| Element {
                name: "Vine".to_owned(),
                ..Element::default()
            });
            el.attributes.retain(|(k, _)| {
                !k.eq_ignore_ascii_case("flowerconfig") && !k.eq_ignore_ascii_case("leafconfig")
            });
            put(&mut el, "sides", v.sides.to_string());
            put(&mut el, "blockedsides", v.blocked.to_string());
            let [x, y] = v.position;
            put(&mut el, "pos", format!("{},{}", float_s(x), float_s(y)));
            put(&mut el, "tile", v.tile.to_string());
            put(&mut el, "failedattempts", v.failed.to_string());
            put(&mut el, "growthscale", float_x(v.step));
            save_foliage(&mut el, "FlowerConfig", &v.flower);
            save_foliage(&mut el, "LeafConfig", &v.leaf);
            el
        })
        .collect()
}

/// The attributes of a plant that a round changes: name, text, and the
/// value a missing one stands for.
pub fn save_plant(plant: &Plant) -> [(&'static str, String, &'static str); 3] {
    let tiles: Vec<String> = plant.flower_tiles.iter().map(i32::to_string).collect();
    // Without the attribute a plant is in full health, whatever that is.
    let full = if plant.vines.is_empty() { "100" } else { "" };
    [
        ("Health", float_s(plant.health()), full),
        ("flowertiles", tiles.join(","), ""),
        ("decayed", bool_x(plant.decayed).to_owned(), "false"),
    ]
}

/// Applies a saved `<Planter>` element (§19.3).
pub(crate) fn load_planter(planter: &mut Planter, el: &Element) {
    let value = |name: &str| el.attr(name).and_then(|v| parse_float_any(v.trim()));
    if let Some(v) = value("currentwater") {
        planter.set_water(v);
    }
    if let Some(v) = value("fertilizer") {
        planter.set_fertilizer(v);
    }
    if let Some(v) = value("salinity") {
        planter.set_salinity(v);
    }
    if let Some(v) = value("targetwaterlevel") {
        planter.set_target_water(v);
    }
}

/// The saved attributes of a planter.
pub fn save_planter(p: &Planter) -> [(&'static str, String, &'static str); 4] {
    [
        ("CurrentWater", float_s(p.water()), "0"),
        ("Fertilizer", float_s(p.fertilizer()), "0"),
        ("Salinity", float_s(p.salinity()), "0"),
        ("TargetWaterLevel", float_s(p.target_water()), "50"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::gardening::GrowableDef;
    use abyssal_content::prefabs::sprite::TextureContext;
    use abyssal_xml::Document;

    fn loaded(saved: &str) -> Plant {
        let prefab = Document::parse(r#"<Growable growthspeed="0.1" maximumvines="5"/>"#);
        let ctx = TextureContext {
            folder: "",
            resolve: &|_| None,
        };
        let def = GrowableDef::parse(&prefab.expect("xml").root, 0, "p", ctx);
        let mut plant = Plant::new(Arc::new(def));
        load_plant(&mut plant, &Document::parse(saved).expect("xml").root);
        plant
    }

    #[test]
    fn a_plant_survives_saving_with_what_we_do_not_know() {
        let p = loaded(
            r#"<Growable health="60" flowertiles="1,3" decayed="True" HealthPerVine="20">
                 <Vine sides="1" blockedsides="14" pos="0,0" tile="0" failedattempts="2"
                       growthscale="1.5" modded="yes">
                   <FlowerConfig variant="-1" rotation="0" scale="1"/>
                   <LeafConfig variant="1" rotation="90" scale="0.5" extra="7"/><Other/>
                 </Vine>
                 <Vine sides="4" pos="0,32" tile="4" growthscale="0.5"/>
               </Growable>"#,
        );
        assert_eq!((p.health(), p.max_health()), (60.0, 140.0));
        assert_eq!(p.props.growth_interval, 10.0);
        assert!(p.decayed);
        assert_eq!(p.vines[0].flower_scale, 0.25);
        let vines = save_vines(&p);
        assert_eq!(vines[0].attr("modded"), Some("yes"));
        let leaf = vines[0].child("leafconfig").expect("leaf");
        assert_eq!(
            (leaf.attr("extra"), leaf.attr("scale")),
            (Some("7"), Some("0.5"))
        );
        assert!(vines[0].child("other").is_some());
        let mut again = Element {
            name: "Growable".into(),
            children: vines,
            ..Element::default()
        };
        for (name, value, _) in save_plant(&p) {
            put(&mut again, name, value);
        }
        put(&mut again, "healthpervine", "20".into());
        let mut q = loaded("<Growable/>");
        load_plant(&mut q, &again);
        let bare = |p: &Plant| -> Vec<Vine> {
            p.vines
                .iter()
                .map(|v| Vine {
                    source: None,
                    ..v.clone()
                })
                .collect()
        };
        assert_eq!(bare(&p), bare(&q));
        assert_eq!((p.health(), &p.flower_tiles), (q.health(), &q.flower_tiles));
    }

    #[test]
    fn packed_foliage_of_old_saves() {
        // Variant 2, scale 0.7, rotation 0.5 turns.
        let packed = 3 + (7 << 4) + (5 << 8);
        let p = loaded(&format!(
            r#"<Growable><Vine flowerconfig="{packed}" leafconfig="0"/></Growable>"#
        ));
        let v = &p.vines[0];
        assert_eq!((v.flower.variant, v.leaf.variant), (2, -1));
        assert!((v.flower.scale - 0.7).abs() < 1e-6 && (v.flower.rotation - 180.0).abs() < 1e-3);
        let saved = save_vines(&p);
        assert!(saved[0].attr("flowerconfig").is_none());
        assert_eq!(
            saved[0]
                .child("flowerconfig")
                .and_then(|c| c.attr("variant")),
            Some("2")
        );
    }
}
