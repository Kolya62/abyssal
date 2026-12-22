// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What damage and welding add to a door: the wreckage that grows over the
//! leaf and the weld seam. The leaf itself is a static scene sprite that
//! follows [`leaf`].
//!
//! Rules: `docs/specs/doors.md` §11.

use abyssal_core::collections::HashSet;

use abyssal_content::prefabs::item::DoorDef;
use abyssal_content::prefabs::{MapPrefabs, SpriteDef};
use abyssal_render::world::BodyTransform;
use abyssal_sim::sim::DoorSnapshot;
use abyssal_sim::{EntityId, Rect, Simulation};

use super::Loaded;
use super::draw::{Part, Tex, simple, unit};

/// The doors that have wreckage to show.
pub fn with_wreckage(sim: &Simulation, prefabs: &MapPrefabs) -> HashSet<EntityId> {
    let has = |id: EntityId| {
        let prefab = prefabs.items.get(sim.item_draw_state(id)?.prefab)?;
        prefab.door.as_ref()?.wreck.as_ref()
    };
    let doors = sim.doors();
    let ids = doors.iter().map(|d| d.id);
    ids.filter(|&id| has(id).is_some()).collect()
}

/// Where a door is and how it moves this frame.
#[derive(Debug, Clone, Copy)]
pub(super) struct Place {
    /// The item's rect (submarine frame).
    pub rect: Rect,
    /// Where its submarine is drawn.
    pub origin: [f32; 2],
    /// The rattle of a door that refused.
    pub shake: [f32; 2],
    /// Item scale and flips.
    pub scale: f32,
    pub flip: [bool; 2],
}

/// The transform of the leaf of door `d`: cut by the open amount, moved by
/// the rattle; gone when it is wrecked and has wreckage to show (`wreck`),
/// darkened by the damage when it has none.
pub fn leaf(d: &DoorSnapshot, wreck: bool, shake: [f32; 2]) -> BodyTransform {
    BodyTransform {
        delta: shake,
        crop: if d.broken && wreck { 1.0 } else { d.amount },
        crop_axis: if d.horizontal { 2.0 } else { 1.0 },
        shade: if wreck {
            0.0
        } else {
            1.0 - d.condition.clamp(0.0, 1.0)
        },
        ..BodyTransform::default()
    }
}

/// The wreckage and the weld seam of a door.
pub(super) fn parts(
    def: &DoorDef,
    d: &DoorSnapshot,
    at: &Place,
    loaded: Loaded,
    source: &dyn Fn(&SpriteDef) -> Option<[f32; 4]>,
    out: &mut Vec<Part>,
) {
    let r = at.rect;
    let world = |x: f32, y: f32| {
        [
            at.origin[0] + x + at.shake[0],
            at.origin[1] + y + at.shake[1],
        ]
    };
    let (left, top) = (r.x as f32, r.y as f32);
    let color = unit(loaded.color);
    if d.stuck > 0.0
        && let Some(seam) = &def.welded
        && let (Some(src), Some(path)) = (source(seam), seam.texture.clone())
    {
        let alpha = d.stuck / 100.0;
        out.push(simple(
            Tex::File(path),
            src,
            seam.origin,
            world(left + (r.w / 2) as f32, top - r.h as f32 / 2.0),
            [at.scale; 2],
            0.0,
            [false; 2],
            color.map(|c| c * alpha),
            seam.depth,
        ));
    }
    let Some(wreck) = &def.wreck else { return };
    if d.amount >= 1.0 || d.health >= 1.0 {
        return;
    }
    let (Some(src), Some(path)) = (source(&wreck.sprite), wreck.sprite.texture.clone()) else {
        return;
    };
    let damage = (1.0 - d.health).clamp(0.0, 1.0);
    let across = if wreck.grows { damage } else { 1.0 };
    let (scale, pos) = if d.horizontal {
        ([1.0, across], world(left, top - (r.h / 2) as f32))
    } else {
        ([across, 1.0], world(left + (r.w / 2) as f32, top))
    };
    let alpha = if wreck.fades { damage } else { 1.0 };
    let mut part = simple(
        Tex::File(path),
        src,
        wreck.sprite.origin,
        pos,
        scale.map(|k| k * at.scale),
        0.0,
        at.flip,
        color.map(|c| c * alpha),
        wreck.sprite.depth,
    );
    // Cut like the leaf while the door is not shut.
    let cut = BodyTransform {
        shade: 0.0,
        ..leaf(d, false, [0.0; 2])
    };
    part.sprite.body = 1.0;
    part.sprite = super::apply_body(part.sprite, &[cut]);
    out.push(part);
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::{ItemPrefab, TextureContext};

    fn prefab(wreck: &str) -> ItemPrefab {
        let xml = format!(
            r#"<Item identifier="door"><Door><Sprite texture="d.png" sourcerect="0,0,40,400" origin="0.5,0"/>
               <WeldedSprite texture="w.png" sourcerect="0,0,60,300" origin="0.5,0.5" depth="0"/>
               {wreck}</Door></Item>"#
        );
        let doc = abyssal_xml::Document::parse(&xml).unwrap();
        let resolve = |p: &str| Some(std::path::PathBuf::from(p));
        let ctx = TextureContext {
            folder: "",
            resolve: &resolve,
        };
        abyssal_content::prefabs::item::parse_item(&doc.root, "door".into(), ctx)
    }

    const WRECK: &str = r#"<BrokenSprite texture="b.png" sourcerect="0,0,120,400" origin="0.5,0" depth="0.509" scale="true"/>"#;

    fn door(health: f32) -> DoorSnapshot {
        DoorSnapshot {
            id: EntityId(1),
            amount: 0.0,
            open: false,
            broken: health <= 0.0,
            horizontal: false,
            stuck: 0.0,
            condition: health * 0.5,
            health,
        }
    }

    fn draw(p: &ItemPrefab, d: &DoorSnapshot) -> Vec<Part> {
        let at = Place {
            rect: Rect {
                x: 100,
                y: 200,
                w: 20,
                h: 200,
            },
            origin: [1000.0, 0.0],
            shake: [0.0; 2],
            scale: 0.5,
            flip: [false; 2],
        };
        let loaded = Loaded {
            color: [255; 4],
            depth: None,
        };
        let mut out = Vec::new();
        let def = p.door.as_ref().unwrap();
        parts(def, d, &at, loaded, &|s| Some(s.source), &mut out);
        out
    }

    #[test]
    fn wreckage_grows_across_the_door() {
        let p = prefab(WRECK);
        assert!(draw(&p, &door(1.0)).is_empty());
        let half = draw(&p, &door(0.25));
        assert_eq!(half.len(), 1);
        assert_eq!(half[0].depth, 0.509);
        assert_eq!(half[0].sprite.pivot, [1110.0, 200.0]);
        // 120 px × 0.75 × scale 0.5 wide, full length.
        assert_eq!(half[0].sprite.size, [45.0, 200.0]);
        assert_eq!(draw(&p, &door(0.0))[0].sprite.size, [60.0, 200.0]);
        // A quarter open: a quarter of its length is gone.
        let ajar = DoorSnapshot {
            amount: 0.25,
            ..door(0.0)
        };
        assert_eq!(draw(&p, &ajar)[0].sprite.size, [60.0, 150.0]);
    }

    #[test]
    fn the_leaf_goes_with_the_door() {
        // Wrecked: only the wreckage is left; darker without wreckage.
        assert_eq!(leaf(&door(0.0), true, [0.0; 2]).crop, 1.0);
        assert_eq!(leaf(&door(0.5), true, [0.0; 2]).shade, 0.0);
        let dark = leaf(&door(0.5), false, [1.0, 2.0]);
        assert_eq!((dark.crop, dark.shade, dark.delta), (0.0, 0.75, [1.0, 2.0]));
    }

    #[test]
    fn welding_fades_the_seam_in() {
        let p = prefab("");
        let welded = DoorSnapshot {
            stuck: 40.0,
            ..door(1.0)
        };
        let seam = draw(&p, &welded);
        assert_eq!(seam.len(), 1);
        assert_eq!(seam[0].sprite.pivot, [1110.0, 100.0]);
        assert!((seam[0].sprite.color[3] - 0.4).abs() < 1e-6);
    }
}
