// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The "visible light limit" setting: of the lights with shadows in view
//! only the most important are drawn.
//!
//! Rules: `docs/specs/world-rendering.md` §4.5 step 1.

use abyssal_render::world::WorldLight;

// Matches original behaviour: light priorities (§4.5 step 1).
const OWN_SUB: f32 = 2.0;
const TURRET: f32 = 10.0;

/// A light with shadows and what makes it important.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Candidate {
    /// Index among all lights.
    index: usize,
    priority: f32,
}

/// What the limit looks at besides the lights.
#[derive(Debug, Clone, Copy)]
pub struct LimitInput<'a> {
    /// Most lights with shadows; negative means none.
    pub limit: i32,
    /// The visible rectangle: left, top, width, height (world px, y up).
    pub view: [f32; 4],
    /// The borders of the submarine the player is in, in the same way.
    pub own: Option<[f32; 4]>,
    /// Which of the frame's own lights are turrets'.
    pub turrets: &'a std::ops::Range<usize>,
}

fn inside(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] <= r[1] && p[1] >= r[1] - r[3]
}

/// The circle meets the rectangle.
fn meets(r: [f32; 4], p: [f32; 2], range: f32) -> bool {
    let near = [p[0].clamp(r[0], r[0] + r[2]), p[1].clamp(r[1] - r[3], r[1])];
    (p[0] - near[0]).hypot(p[1] - near[1]) <= range
}

/// Switches off the least important lights beyond the limit: scene lights
/// (`scene`, at their places in this frame) by their `power`, the frame's
/// own by leaving them out.
pub fn apply(
    input: &LimitInput<'_>,
    scene: &[WorldLight],
    power: &mut Vec<f32>,
    own: &mut Vec<WorldLight>,
) {
    let limit = usize::try_from(input.limit).unwrap_or(0);
    if scene.len() + own.len() <= limit {
        return;
    }
    let weigh = |l: &WorldLight, power: f32, factor: f32| {
        let alpha = l.color[3] * power;
        // Lights in the player's submarine count double. The original asks
        // for the light's submarine; the place says the same here.
        let near = input.own.is_some_and(|r| inside(r, l.position));
        (l.cast_shadows && l.range >= 1.0 && alpha > 0.0 && meets(input.view, l.position, l.range))
            .then_some(l.range * alpha * factor * if near { OWN_SUB } else { 1.0 })
    };
    let first_own = scene.len();
    let mut shown: Vec<Candidate> = Vec::new();
    for (index, l) in scene.iter().enumerate() {
        let b = power.get(index).copied().unwrap_or(1.0);
        if let Some(priority) = weigh(l, b, 1.0) {
            shown.push(Candidate { index, priority });
        }
    }
    for (i, l) in own.iter().enumerate() {
        let factor = if input.turrets.contains(&i) {
            TURRET
        } else {
            1.0
        };
        if let Some(priority) = weigh(l, 1.0, factor) {
            shown.push(Candidate {
                index: first_own + i,
                priority,
            });
        }
    }
    if shown.len() <= limit {
        return;
    }
    // Equal ones stay in order, so no light flickers.
    shown.sort_by(|a, b| b.priority.total_cmp(&a.priority));
    let mut drop = vec![false; own.len()];
    power.resize(scene.len().max(power.len()), 1.0);
    for c in &shown[limit..] {
        match c.index.checked_sub(first_own) {
            Some(i) => drop[i] = true,
            None => power[c.index] = 0.0,
        }
    }
    let mut dropped = drop.into_iter();
    own.retain(|_| !dropped.next().unwrap_or(false));
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: [f32; 4] = [-1000.0, 1000.0, 2000.0, 2000.0];

    fn light(x: f32, range: f32) -> WorldLight {
        WorldLight {
            position: [x, 0.0],
            range,
            color: [1.0; 4],
            texture: 0,
            cast_shadows: true,
            behind_subs: false,
            anim: Default::default(),
            origin: WorldLight::CENTRED,
            rotation: 0.0,
        }
    }

    fn run(
        limit: i32,
        own_sub: Option<[f32; 4]>,
        turrets: std::ops::Range<usize>,
        scene: &[WorldLight],
        mut own: Vec<WorldLight>,
    ) -> (Vec<f32>, Vec<f32>) {
        let mut power = vec![1.0; scene.len()];
        let input = LimitInput {
            limit,
            view: VIEW,
            own: own_sub,
            turrets: &turrets,
        };
        apply(&input, scene, &mut power, &mut own);
        (power, own.iter().map(|l| l.range).collect())
    }

    #[test]
    fn the_largest_lights_stay() {
        let scene = [light(0.0, 300.0), light(0.0, 100.0)];
        let own = vec![light(0.0, 200.0), light(0.0, 50.0)];
        let all = run(4, None, 0..0, &scene, own.clone());
        assert_eq!(all, (vec![1.0, 1.0], vec![200.0, 50.0]));
        let two = run(2, None, 0..0, &scene, own.clone());
        assert_eq!(two, (vec![1.0, 0.0], vec![200.0]));
        // A turret's light counts ten times, one in the own submarine twice.
        let turret = run(2, None, 1..2, &scene, own.clone());
        assert_eq!(turret, (vec![1.0, 0.0], vec![50.0]));
        let mut there = scene;
        there[1].position = [500.0, 0.0];
        there[1].range = 160.0;
        let aboard = Some([400.0, 100.0, 200.0, 200.0]);
        assert_eq!(run(2, aboard, 0..0, &there, own).0, [1.0, 1.0]);
    }

    /// Lights without shadows and lights out of view neither count nor go.
    #[test]
    fn only_visible_shadow_lights_count() {
        let mut plain = light(0.0, 10.0);
        plain.cast_shadows = false;
        let far = light(5000.0, 20.0);
        let own = vec![light(0.0, 30.0), plain, far, light(0.0, 40.0)];
        let (_, left) = run(1, None, 0..0, &[], own);
        assert_eq!(left, [10.0, 20.0, 40.0]);
    }
}
