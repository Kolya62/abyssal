// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Something the player aims to put up: it is shown at its place before it
//! is there, with what is in its way, and can be moved back and mirrored.
//! Rules: `docs/specs/home-harbor/11-catalogs.md` §3.

use std::path::Path;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_render::world::characters::CharacterSprite;
use abyssal_render::world::{WHITE_TEXTURE, WorldSprite};
use abyssal_sim::EntityId;
use abyssal_sim::sim::Simulation;
use abyssal_sim::sim::misc_items::furnishing::PlacementView;
use abyssal_ui::hud::inventory::HudTexts;

use super::items::ropes::quad;
use super::items::{ItemFrame, ItemViews};

/// Matches original behaviour: how far a press moves a thing back, after
/// how long it goes on by itself (s), and how fast (1/s).
const STEP: f32 = 0.01;
const DELAY: f32 = 0.5;
const SPEED: f32 = 0.1;
/// Matches original behaviour: lines of the grid, their distance (px),
/// width, depth and how much of them is seen.
const LINES: i32 = 14;
const GRID: f32 = 16.0;
const WIDTH: f32 = 3.0;
const DEPTH: f32 = 0.6;
const SEEN: f32 = 0.4;
/// How far the lines in the middle stand out.
const OUT: f32 = 30.0;
/// How strongly the things in the way are tinted.
const TINT: f32 = 0.7;

/// A key: pressed in this frame, and held.
pub type Key = (bool, bool);

/// The keys that move a thing back while it is aimed.
#[derive(Debug, Default)]
pub struct Placing {
    /// How long they are held (s).
    held: [f32; 2],
}

impl Placing {
    /// One tick; `keys`: further back, to the front, mirrored.
    pub fn update(&mut self, sim: &mut Simulation, who: EntityId, keys: [Key; 3], dt: f32) {
        let [back, front, mirror] = keys;
        let busy = [back, front].iter().any(|k| k.0 || k.1);
        if !busy && !mirror.0 {
            self.held = [0.0; 2];
            return;
        }
        if sim.placement(who).is_none() {
            return;
        }
        let mut by = 0.0;
        for ((hit, held), (timer, sign)) in
            { [back, front].into_iter() }.zip(self.held.iter_mut().zip([1.0, -1.0]))
        {
            if hit {
                by += sign * STEP;
            } else if held && *timer > DELAY {
                by += sign * SPEED * dt;
            }
            *timer = if held { *timer + dt } else { 0.0 };
        }
        sim.adjust_placement(who, by, mirror.0);
    }
}

/// Adds the thing at its place to the drawn items: with the grid it keeps
/// to, a mark in its middle, and what is in its way in red.
pub fn add_to(
    v: &PlacementView,
    items: &mut ItemViews,
    prefabs: &MapPrefabs,
    place: &dyn Fn([f32; 2]) -> [f32; 2],
    frame: &mut ItemFrame,
    register: &mut dyn FnMut(&Path) -> u32,
) {
    for id in &v.in_the_way {
        items.tinted(prefabs, *id, [TINT, 0.0, 0.0, TINT], frame, register);
    }
    // White where it can go, red where it cannot.
    let other = if v.fits { 1.0 } else { 0.0 };
    let color = |a: f32| [a, a * other, a * other, a];
    let whole = [0.0, 0.0, 1.0, 1.0];
    let white = |depth, sprite: WorldSprite| CharacterSprite {
        texture: WHITE_TEXTURE,
        mask: None,
        depth,
        sprite,
    };
    if let Some(middle) = v.grid {
        let [x, y] = place(middle);
        let half = GRID * LINES as f32 / 2.0;
        let centre = (LINES - 1) as f32 / 2.0;
        for i in 0..LINES {
            let far = ((i as f32 - centre) / centre).abs();
            let out = half + OUT * (1.0 - far);
            let c = color((1.0 - far) * SEEN);
            let at = i as f32 * GRID - half;
            let lines = [
                ([x - out, y + at], [x + out, y + at]),
                ([x + at, y - out], [x + at, y + out]),
            ];
            for (a, b) in lines {
                if let Some(l) = quad(a, b, WIDTH, whole, c) {
                    frame.back.push(white(DEPTH, l));
                }
            }
        }
    }
    let alpha = if v.depth_editing { 0.8 } else { 0.5 };
    items.ghost(prefabs, v, (place(v.at), color(alpha)), frame, register);
    let [x, y] = place(v.at);
    let side = 8.0;
    frame.front.push(white(
        0.0,
        WorldSprite {
            pivot: [x, y],
            offset: [-side / 2.0; 2],
            size: [side; 2],
            rotation: 0.0,
            light: 0.0,
            body: 0.0,
            pad: [0.0; 3],
            src: whole,
            color: super::link_tool::RED.to_f32(),
        },
    ));
}

/// The keys that can be pressed, a line each.
pub fn hint(
    v: &PlacementView,
    texts: &dyn HudTexts,
    key: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut lines = Vec::new();
    let mut add = |tag: &str| {
        let text = texts.text(tag).unwrap_or_default();
        let depth = (v.depth * 100.0).round() / 100.0;
        let text = text.replace("[SpriteDepth]", &depth.to_string());
        lines.push(super::hud::resolve_inputs(&text, key).replace("\\n", "\n"));
    };
    if v.depth_editing {
        add("Holdable.SpriteDepth");
    }
    if v.mirrored.is_some() {
        add("Holdable.Flip");
    }
    if v.snapping {
        add("Holdable.FreePlacement");
    }
    lines.join("\n")
}
