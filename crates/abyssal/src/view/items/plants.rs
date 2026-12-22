// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The vines, flowers and leaves of what grows in planters.
//! Rules: `docs/specs/growables.md` §14.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::prefabs::SpriteDef;
use abyssal_sim::sim::ballast_flora::Foliage;
use abyssal_sim::sim::gardening::{PlantedView, Vine};

use super::draw::{Part, Tex, simple, unit};

// Matches original behaviour: what lies in front of what, relative to the
// planter's depth (§14.2).
const VINE_LAYER: f32 = 0.04;
const LEAF_LAYER: f32 = 0.03;
const DECAY_LAYER: f32 = 0.02;
const FLOWER_LAYER: f32 = 0.01;
const VINE_STEP: f32 = 0.0001;

/// Adds the pictures of a plant whose planter is drawn at `at` with `depth`;
/// `source` gives a sprite's part of its texture.
pub fn parts(
    view: &PlantedView<'_>,
    at: [f32; 2],
    depth: f32,
    source: &dyn Fn(&SpriteDef) -> Option<[f32; 4]>,
    out: &mut Vec<Part>,
) {
    let plant = view.plant;
    let Some(sprites) = &plant.def.sprites else {
        return;
    };
    let p = &plant.props;
    let shade = |tint| unit(if plant.decayed { p.dead_tint } else { tint });
    let base = [
        at[0] + view.offset[0] + p.draw_offset[0],
        at[1] + view.offset[1] + p.draw_offset[1],
    ];
    for (i, v) in plant.vines.iter().enumerate() {
        let depth = depth - VINE_STEP * (i + 1) as f32;
        let place = [base[0] + v.position[0], base[1] + v.position[1]];
        let mut tile = |texture: &Option<Arc<Path>>, at, color, layer| {
            let (Some(t), Some(r)) = (
                texture,
                sprites
                    .regions
                    .get(usize::from(v.tile))
                    .and_then(Option::as_ref),
            ) else {
                return;
            };
            out.push(simple(
                Tex::File(Arc::clone(t)),
                r.source,
                r.origin,
                at,
                [p.vine_scale * v.vine_scale; 2],
                0.0,
                [false; 2],
                color,
                depth + layer,
            ));
        };
        let pushed = [place[0] + v.offset[0], place[1] + v.offset[1]];
        tile(&sprites.atlas, pushed, shade(p.vine_tint), VINE_LAYER);
        tile(&sprites.decay, place, unit(plant.overlay), DECAY_LAYER);
        let mut foliage = |list: &[Option<SpriteDef>], f: &Foliage, scale, color, layer| {
            let sprite = usize::try_from(f.variant)
                .ok()
                .and_then(|k| list.get(k))
                .and_then(Option::as_ref);
            if let Some(s) = sprite
                && let (Some(src), Some(t)) = (source(s), &s.texture)
            {
                out.push(simple(
                    Tex::File(Arc::clone(t)),
                    src,
                    s.origin,
                    place,
                    [scale * f.scale * v.flower_scale; 2],
                    f.rotation.to_radians(),
                    [false; 2],
                    color,
                    depth + layer,
                ));
            }
        };
        if !plant.decayed {
            let tint = unit(p.flower_tint);
            foliage(
                &sprites.flowers,
                &v.flower,
                p.base_flower_scale,
                tint,
                FLOWER_LAYER,
            );
        }
        let tint = shade(p.leaf_tint);
        foliage(
            &sprites.leaves,
            &v.leaf,
            p.base_leaf_scale,
            tint,
            LEAF_LAYER,
        );
    }
}

/// How far a plant reaches from its planter's centre (px, §14.4).
pub fn reach(view: &PlantedView<'_>) -> f32 {
    let half = view.plant.props.tile_size as f32 / 2.0;
    let far = |v: &Vine| {
        // Matches original behaviour: the rectangles count one half tile
        // too high.
        let x = (view.offset[0] + v.position[0]).abs() + half;
        let y = view.offset[1] + v.position[1] + half;
        x.max((y - half).abs()).max((y + half).abs())
    };
    view.plant.vines.iter().map(far).fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::TextureContext;
    use abyssal_content::prefabs::gardening::GrowableDef;
    use abyssal_sim::EntityId;
    use abyssal_sim::sim::gardening::Plant;

    fn plant() -> Plant {
        let xml = r#"<Growable vinescale="0.5" maximumvines="4"><VineSprites vineatlas="v.png" decayatlas="d.png">
              <VineSprite type="Stem" sourcerect="0,0,64,64" origin="0.5,0.5"/>
              <FlowerSprite texture="f.png" sourcerect="0,0,32,32" origin="0.5,0.5"/>
              <LeafSprite texture="l.png" sourcerect="0,0,16,16" origin="0.5,0.5"/>
            </VineSprites></Growable>"#;
        let doc = abyssal_xml::Document::parse(xml).expect("xml");
        let resolve = |p: &str| Some(std::path::PathBuf::from(p));
        let ctx = TextureContext {
            folder: "Mod",
            resolve: &resolve,
        };
        let mut p = Plant::new(Arc::new(GrowableDef::parse(&doc.root, 0, "seed", ctx)));
        let mut v = Vine::stem();
        (v.vine_scale, v.flower_scale) = (1.0, 1.0);
        v.position = [0.0, 32.0];
        v.flower.variant = 0;
        v.leaf.variant = 0;
        p.vines = vec![v];
        p
    }

    fn drawn(plant: &Plant) -> Vec<(String, f32, [f32; 4])> {
        let view = PlantedView {
            planter: EntityId(1),
            seed: EntityId(2),
            offset: [10.0, 0.0],
            plant,
        };
        let mut out = Vec::new();
        parts(&view, [100.0, 100.0], 0.6, &|s| Some(s.source), &mut out);
        out.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        assert!(out.iter().all(|p| p.sprite.pivot == [110.0, 132.0]));
        out.into_iter()
            .map(|p| match p.tex {
                Tex::File(f) => (f.display().to_string(), p.sprite.size[0], p.sprite.color),
                Tex::White => (String::new(), 0.0, p.sprite.color),
            })
            .collect()
    }

    #[test]
    fn layers_from_back_to_front() {
        let mut p = plant();
        let names = |p: &Plant| -> Vec<String> {
            let name = |d: (String, f32, [f32; 4])| d.0.chars().rev().nth(4).map(String::from);
            drawn(p).into_iter().filter_map(name).collect()
        };
        assert_eq!(names(&p), ["v", "l", "d", "f"]);
        // A dead plant has no flowers, and its vines and leaves are dark.
        p.decayed = true;
        assert_eq!(names(&p), ["v", "l", "d"]);
        assert_eq!(drawn(&p)[0].2, unit(p.props.dead_tint));
        assert_eq!(drawn(&p)[0].1, 32.0);
    }

    #[test]
    fn reach_covers_the_vines() {
        let p = plant();
        let view = PlantedView {
            planter: EntityId(1),
            seed: EntityId(2),
            offset: [10.0, 0.0],
            plant: &p,
        };
        assert_eq!(reach(&view), 64.0);
    }
}
