// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Every submarine's part of the static scene drawn at that submarine's
//! own position (`world-rendering.md` §1.1: a sub's entities are drawn at
//! their local position plus the sub's draw position).
//!
//! The scene is built once with every sub where it was loaded. Each frame
//! carries one offset per sub ([`super::WorldFrame::sub_offsets`]): how far
//! the sub is drawn from that place. Sprites move on the GPU (their sub is
//! in [`super::WorldSprite::pad`]`[1]`); lights, shadow casters, doors, LOS
//! segments and hull water move on the CPU with the helpers here.
//!
//! Only a translation: submarine bodies have fixed rotation (`physics.md`
//! §3.3), so a sub never turns relative to its loaded orientation.

use super::{Casters, Occluder, WorldLight, WorldScene, WorldSprite};

/// The submarine of the scene's non-sprite elements: load index + 1, 0 =
/// none (drawn where built). Each list follows the order of its
/// [`WorldScene`] list; a missing entry is 0, so an empty list tags nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubTags {
    /// Per [`WorldScene::lights`] entry.
    pub lights: Vec<u32>,
    /// Per [`WorldScene::hulls`] entry.
    pub hulls: Vec<u32>,
}

/// The submarine of the elements of [`Casters`], as [`SubTags`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CasterTags {
    /// Per [`Casters::occluders`] entry.
    pub occluders: Vec<u32>,
    /// Per [`Casters::door_shadows`] entry.
    pub door_shadows: Vec<u32>,
    /// Per [`Casters::los_segments`] entry.
    pub los_segments: Vec<u32>,
}

fn tag_at(tags: &[u32], i: usize) -> u32 {
    tags.get(i).copied().unwrap_or(0)
}

impl SubTags {
    /// The tag of light `i`.
    pub fn light(&self, i: usize) -> u32 {
        tag_at(&self.lights, i)
    }

    /// The tag of hull `i`.
    pub fn hull(&self, i: usize) -> u32 {
        tag_at(&self.hulls, i)
    }
}

impl CasterTags {
    /// The tag of occluder `i`.
    pub fn occluder(&self, i: usize) -> u32 {
        tag_at(&self.occluders, i)
    }

    /// The tag of door `i`.
    pub fn door(&self, i: usize) -> u32 {
        tag_at(&self.door_shadows, i)
    }

    /// The tag of LOS segment `i`.
    pub fn los_segment(&self, i: usize) -> u32 {
        tag_at(&self.los_segments, i)
    }
}

/// The offset of the submarine with this tag (load index + 1; 0 = none).
pub fn sub_offset(offsets: &[[f32; 2]], tag: u32) -> [f32; 2] {
    match tag.checked_sub(1) {
        Some(i) => offsets.get(i as usize).copied().unwrap_or([0.0; 2]),
        None => [0.0; 2],
    }
}

fn add(p: [f32; 2], o: [f32; 2]) -> [f32; 2] {
    [p[0] + o[0], p[1] + o[1]]
}

/// The sub tag of a scene sprite.
pub(crate) fn sprite_tag(s: &WorldSprite) -> u32 {
    if s.pad[1] >= 0.5 { s.pad[1] as u32 } else { 0 }
}

/// A scene sprite moved with its submarine on the CPU (as `world.wgsl`
/// does after the body transform). The tag is cleared, so the sprite can go
/// to passes that read `pad[1]` differently (the character pass).
pub fn place_sprite(mut s: WorldSprite, offsets: &[[f32; 2]]) -> WorldSprite {
    s.pivot = add(s.pivot, sub_offset(offsets, sprite_tag(&s)));
    s.pad[1] = 0.0;
    s
}

/// The scene's lights at their submarines' offsets.
pub fn placed_lights(scene: &WorldScene, offsets: &[[f32; 2]]) -> Vec<WorldLight> {
    scene
        .lights
        .iter()
        .enumerate()
        .map(|(i, l)| WorldLight {
            position: add(l.position, sub_offset(offsets, scene.subs.light(i))),
            ..*l
        })
        .collect()
}

/// Static shadow casters plus the closed parts of the doors at these open
/// amounts (one per [`Casters::door_shadows`] entry), each at its
/// submarine's offset.
pub fn placed_occluders(
    casters: &Casters,
    door_open: &[f32],
    offsets: &[[f32; 2]],
) -> Vec<Occluder> {
    let shift = |o: Occluder, by: [f32; 2]| Occluder {
        corners: o.corners.map(|c| add(c, by)),
    };
    let mut out: Vec<Occluder> = casters
        .occluders
        .iter()
        .enumerate()
        .map(|(i, o)| shift(*o, sub_offset(offsets, casters.subs.occluder(i))))
        .collect();
    for (i, (d, &open)) in casters.door_shadows.iter().zip(door_open).enumerate() {
        let by = sub_offset(offsets, casters.subs.door(i));
        out.extend(d.occluders(open).into_iter().map(|o| shift(o, by)));
    }
    out
}

/// The LOS segments of this frame: the casters' segments with every door's
/// segment cut to its closed part at `door_open` (one amount per
/// [`Casters::door_shadows`] entry; missing = as built), each at its
/// submarine's offset.
pub fn placed_los_segments(
    casters: &Casters,
    door_open: &[f32],
    offsets: &[[f32; 2]],
) -> Vec<[f32; 4]> {
    let mut doors: Vec<Option<(usize, &super::DoorShadow)>> =
        vec![None; casters.los_segments.len()];
    for (i, d) in casters.door_shadows.iter().enumerate() {
        if let Some(slot) = d.los.and_then(|s| doors.get_mut(s as usize)) {
            *slot = Some((i, d));
        }
    }
    let mut out = Vec::with_capacity(casters.los_segments.len());
    for (k, (&s, door)) in casters.los_segments.iter().zip(&doors).enumerate() {
        let [dx, dy] = sub_offset(offsets, casters.subs.los_segment(k));
        let parts = match door {
            Some((i, d)) => d.los_segments(s, door_open.get(*i).copied().unwrap_or(d.open)),
            None => vec![s],
        };
        out.extend(
            parts
                .into_iter()
                .map(|[x0, y0, x1, y1]| [x0 + dx, y0 + dy, x1 + dx, y1 + dy]),
        );
    }
    out
}

/// The submarines whose offset differs from the applied one by more than
/// `tolerance` on either axis (missing entries are zero).
pub(crate) fn moved_subs(applied: &[[f32; 2]], now: &[[f32; 2]], tolerance: f32) -> Vec<usize> {
    (0..applied.len().max(now.len()))
        .filter(|&i| {
            let a = applied.get(i).copied().unwrap_or([0.0; 2]);
            let b = now.get(i).copied().unwrap_or([0.0; 2]);
            (a[0] - b[0]).abs() > tolerance || (a[1] - b[1]).abs() > tolerance
        })
        .collect()
}

/// Bounding box (min x, min y, max x, max y) of each submarine's shadow
/// casters (occluders and door rects) as built, indexed by load index.
pub(crate) fn caster_bounds(casters: &Casters) -> Vec<Option<[f32; 4]>> {
    let mut out: Vec<Option<[f32; 4]>> = Vec::new();
    let mut grow = |tag: u32, p: [f32; 2]| {
        let Some(i) = tag.checked_sub(1).map(|i| i as usize) else {
            return;
        };
        if out.len() <= i {
            out.resize(i + 1, None);
        }
        let b = out[i].get_or_insert([p[0], p[1], p[0], p[1]]);
        *b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    };
    for (i, o) in casters.occluders.iter().enumerate() {
        for c in o.corners {
            grow(casters.subs.occluder(i), c);
        }
    }
    for (i, d) in casters.door_shadows.iter().enumerate() {
        let [x, top, w, h] = d.rect;
        grow(casters.subs.door(i), [x, top]);
        grow(casters.subs.door(i), [x + w, top - h]);
    }
    out
}

/// True if a box may count as an occluder of a light.
pub(crate) fn light_reaches(light: &WorldLight, b: [f32; 4]) -> bool {
    let [x, y] = light.position;
    let r = super::light_volume::texture_range(light);
    b[2] >= x - r && b[0] <= x + r && b[3] >= y - r && b[1] <= y + r
}

/// A box moved by an offset.
pub(crate) fn shifted_box(b: [f32; 4], o: [f32; 2]) -> [f32; 4] {
    [b[0] + o[0], b[1] + o[1], b[2] + o[0], b[3] + o[1]]
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{DoorShadow, SceneSprite, WorldScene};
    use super::*;

    fn light(position: [f32; 2]) -> WorldLight {
        WorldLight {
            position,
            range: 100.0,
            color: [1.0; 4],
            texture: 0,
            cast_shadows: true,
            behind_subs: false,
            anim: Default::default(),
            origin: WorldLight::CENTRED,
            rotation: 0.0,
        }
    }

    fn square(x: f32, y: f32) -> Occluder {
        Occluder {
            corners: [[x, y], [x + 10.0, y], [x + 10.0, y - 10.0], [x, y - 10.0]],
        }
    }

    /// Two subs: sub 0 untouched, sub 1 drawn 100 right and 50 down.
    fn scene() -> WorldScene {
        WorldScene {
            lights: vec![light([0.0, 0.0]), light([500.0, 0.0]), light([9.0, 9.0])],
            casters: Arc::new(Casters {
                occluders: vec![square(0.0, 0.0), square(500.0, 0.0)],
                door_shadows: vec![DoorShadow {
                    rect: [600.0, 100.0, 20.0, 100.0],
                    horizontal: false,
                    open: 0.0,
                    los: Some(1),
                    shadow_scale: [1.0; 2],
                    mirrored: false,
                    window: None,
                }],
                los_segments: vec![[0.0, 0.0, 0.0, 100.0], [610.0, 0.0, 610.0, 100.0]],
                subs: CasterTags {
                    occluders: vec![1, 2],
                    door_shadows: vec![2],
                    los_segments: vec![1, 2],
                },
            }),
            subs: SubTags {
                lights: vec![1, 2],
                hulls: vec![],
            },
            ..WorldScene::default()
        }
    }

    const OFFSETS: [[f32; 2]; 2] = [[0.0, 0.0], [100.0, -50.0]];

    #[test]
    fn tags_pick_their_sub_offset() {
        assert_eq!(sub_offset(&OFFSETS, 0), [0.0; 2], "untagged");
        assert_eq!(sub_offset(&OFFSETS, 2), [100.0, -50.0]);
        assert_eq!(sub_offset(&OFFSETS, 3), [0.0; 2], "unknown sub");
        assert_eq!(sub_offset(&[], 2), [0.0; 2], "no offsets this frame");
    }

    #[test]
    fn sprites_move_with_their_sub_and_lose_the_tag() {
        let s = SceneSprite {
            texture: 0,
            sprite: WorldSprite {
                pivot: [10.0, 20.0],
                offset: [0.0; 2],
                size: [1.0; 2],
                rotation: 0.0,
                light: 0.0,
                body: 0.0,
                pad: [0.0, 2.0, 0.0],
                src: [0.0; 4],
                color: [1.0; 4],
            },
        };
        let placed = place_sprite(s.sprite, &OFFSETS);
        assert_eq!(placed.pivot, [110.0, -30.0]);
        assert_eq!(placed.pad[1], 0.0);
        let untagged = WorldSprite {
            pad: [0.0; 3],
            ..s.sprite
        };
        assert_eq!(place_sprite(untagged, &OFFSETS).pivot, [10.0, 20.0]);
    }

    #[test]
    fn lights_casters_and_los_follow_their_sub() {
        let scene = scene();
        let lights = placed_lights(&scene, &OFFSETS);
        assert_eq!(lights[0].position, [0.0, 0.0]);
        assert_eq!(lights[1].position, [600.0, -50.0]);
        assert_eq!(lights[2].position, [9.0, 9.0], "untagged light stays");
        let occluders = placed_occluders(&scene.casters, &[0.0], &OFFSETS);
        assert_eq!(occluders.len(), 3, "two walls and the closed door");
        assert_eq!(occluders[0].corners[0], [0.0, 0.0]);
        assert_eq!(occluders[1].corners[0], [600.0, -50.0]);
        assert_eq!(occluders[2].corners[0], [700.0, 50.0], "door moves too");
        assert_eq!(placed_occluders(&scene.casters, &[1.0], &OFFSETS).len(), 2);
        let los = placed_los_segments(&scene.casters, &[0.0], &OFFSETS);
        assert_eq!(los[0], [0.0, 0.0, 0.0, 100.0]);
        assert_eq!(los[1], [710.0, -50.0, 710.0, 50.0]);
        assert_eq!(
            placed_los_segments(&scene.casters, &[0.0], &[]),
            super::super::los_segments_now(&scene.casters, &[0.0]),
            "no offsets: as built"
        );
    }

    #[test]
    fn moved_subs_use_a_tolerance() {
        assert!(moved_subs(&[], &[[0.0; 2], [0.2, 0.0]], 0.5).is_empty());
        assert_eq!(
            moved_subs(&[[0.0; 2]], &[[0.0; 2], [0.0, 0.6]], 0.5),
            vec![1]
        );
        assert_eq!(moved_subs(&[[0.0; 2], [3.0, 0.0]], &[], 0.5), vec![1]);
    }

    #[test]
    fn caster_bounds_per_sub() {
        let b = caster_bounds(&scene().casters);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0], Some([0.0, -10.0, 10.0, 0.0]));
        assert_eq!(b[1], Some([500.0, -10.0, 620.0, 100.0]));
        let l = light([700.0, 0.0]);
        assert!(!light_reaches(&l, b[0].unwrap_or_default()));
        assert!(light_reaches(&l, b[1].unwrap_or_default()));
        assert_eq!(
            shifted_box([0.0, 0.0, 1.0, 1.0], [2.0, 3.0]),
            [2.0, 3.0, 3.0, 4.0]
        );
    }
}
