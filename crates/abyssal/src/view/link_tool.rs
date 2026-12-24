// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The link tool of Home & Harbor in the hands of the player: the links are
//! drawn in the world, what is under the mouse is tinted.
//! Rules: `docs/specs/home-harbor/08-devices.md` §9.

use std::path::Path;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_render::world::characters::CharacterSprite;
use abyssal_render::world::{WHITE_TEXTURE, WorldSprite};
use abyssal_sim::EntityId;
use abyssal_sim::sim::Simulation;
use abyssal_sim::sim::misc_items::link_tool::{LinkRefusal, Linkable};
use abyssal_ui::Color;
use abyssal_ui::UiSound;
use abyssal_ui::hud::character::link_tool::LinkHud;
use abyssal_ui::hud::character::model::HudCamera;
use abyssal_ui::hud::inventory::HudTexts;

use super::items::ropes::quad;
use super::items::{ItemFrame, ItemViews};

/// A refusal at the top of the screen, and the marks at the ends of links.
pub const RED: Color = Color::rgba(255, 0, 0, 255);
/// Seconds between two presses that count, and between two looks at what
/// can be linked.
const PRESS: f32 = 0.2;
const LOOK: f32 = 1.0;
/// Width of a link (px at zoom 1).
const LINE: f32 = 3.0;
/// How strongly the thing under the mouse is tinted.
const TINT: f32 = 0.7;

/// The tool's state while it is in hand.
#[derive(Debug, Default)]
pub struct LinkTool {
    /// What can be linked; `None`: no tool in hand.
    things: Option<Vec<Linkable>>,
    chosen: Option<EntityId>,
    under_mouse: Option<(EntityId, bool)>,
    hint: String,
    look: f32,
    press: f32,
}

/// The key bound to an input, by the input's name.
type KeyOf<'a> = &'a dyn Fn(&str) -> Option<String>;

impl LinkTool {
    /// One frame; returns the sound to play and what to say.
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        (texts, key): (&dyn HudTexts, KeyOf<'_>),
        mouse_on_ui: bool,
        dt: f32,
    ) -> (Option<UiSound>, Option<String>) {
        self.press -= dt;
        self.look -= dt;
        if self.look <= 0.0 {
            self.look = if self.things.is_some() { LOOK } else { PRESS };
            self.things = controlled.and_then(|c| sim.linkable_items(c));
        }
        let (Some(who), Some(things)) = (controlled, &self.things) else {
            self.chosen = None;
            self.under_mouse = None;
            return (None, None);
        };
        if self
            .chosen
            .is_some_and(|c| things.iter().all(|t| t.item != c))
        {
            self.chosen = None;
        }
        let (pressed, cursor) = sim.aims_and_shoots(who);
        let over = |t: &&Linkable| {
            cursor.is_some_and(|p| {
                (t.rect[0]..=t.rect[2]).contains(&p[0]) && (t.rect[1]..=t.rect[3]).contains(&p[1])
            })
        };
        // The one drawn last counts.
        let hit = things.iter().rfind(over).map(|t| t.item);
        self.under_mouse = hit.map(|h| {
            let fits = self.chosen.is_none_or(|c| sim.can_link(who, c, h));
            (h, fits)
        });
        let name = |sim: &Simulation, id: EntityId| {
            let item = super::machines::prefab_index(sim, id);
            let prefab = item.and_then(|k| prefabs.items.get(k));
            prefab.map_or_else(String::new, |p| super::inventory::item_name(p, texts))
        };
        let mut out = (None, None);
        if pressed && !mouse_on_ui && self.press <= 0.0 {
            self.press = PRESS;
            self.look = 0.0;
            match (self.chosen, hit) {
                (_, None) => {
                    self.chosen = None;
                    out.0 = Some(UiSound::Decrease);
                }
                (Some(a), Some(b)) if a != b => {
                    self.chosen = None;
                    match sim.link_items(who, a, b) {
                        Ok(_) => out.0 = Some(UiSound::Increase),
                        Err(why) => {
                            let names = [name(sim, a), name(sim, b)];
                            let full = |id| name(sim, id);
                            out.1 = Some(refusal(why, &names, &full, texts));
                        }
                    }
                }
                (_, Some(h)) => {
                    self.chosen = Some(h);
                    out.0 = Some(UiSound::Select);
                }
            }
        }
        self.hint = match self.chosen {
            Some(c) => texts
                .text("currentlylinkingitem")
                .unwrap_or_default()
                .replace("[item]", &name(sim, c)),
            None => {
                let tip = texts.text("linktip").unwrap_or_default();
                super::hud::resolve_inputs(&tip, key).replace("\\n", "\n")
            }
        };
        out
    }

    /// Adds the links and the tinted thing under the mouse to the drawn
    /// items. `square`: the side of the marks at the ends (px); `colors`:
    /// green, blue and red of the interface.
    pub fn add_to(
        &self,
        items: &mut ItemViews,
        prefabs: &MapPrefabs,
        (square, [green, blue, red]): (f32, [Color; 3]),
        place: &dyn Fn([f32; 2]) -> [f32; 2],
        frame: &mut ItemFrame,
        register: &mut dyn FnMut(&Path) -> u32,
    ) {
        let Some(things) = &self.things else { return };
        if let Some((id, fits)) = self.under_mouse {
            let color = if fits { blue } else { red }.to_f32();
            let tint = [color[0] * TINT, color[1] * TINT, color[2] * TINT, TINT];
            items.tinted(prefabs, id, tint, frame, register);
        }
        let mut put = |sprite: WorldSprite| {
            frame.front.push(CharacterSprite {
                texture: WHITE_TEXTURE,
                mask: None,
                depth: 0.0,
                sprite,
            });
        };
        // As in the original, each thing draws its links with their marks:
        // the marks end up on top of the lines.
        let white = [0.0, 0.0, 1.0, 1.0];
        for t in things {
            for (_, to) in &t.links {
                let ends = [place(t.at), place(*to)];
                if let Some(l) = quad(ends[0], ends[1], LINE, white, green.to_f32()) {
                    put(l);
                }
                for pivot in ends {
                    put(WorldSprite {
                        pivot,
                        offset: [-square / 2.0; 2],
                        size: [square; 2],
                        rotation: 0.0,
                        light: 0.0,
                        body: 0.0,
                        pad: [0.0; 3],
                        src: white,
                        color: RED.to_f32(),
                    });
                }
            }
        }
    }

    /// What to draw over the world; `None` without the tool.
    pub fn hud(&self, camera: &HudCamera, mouse: [f32; 2]) -> Option<LinkHud> {
        let things = self.things.as_ref()?;
        let of = |id: EntityId| things.iter().find(|t| t.item == id);
        Some(LinkHud {
            from: self.chosen.and_then(of).map(|t| camera.to_screen(t.at)),
            mouse,
            hint: self.hint.clone(),
        })
    }
}

/// Why it does not work, in the game's own words.
fn refusal(
    why: LinkRefusal,
    names: &[String; 2],
    name: &dyn Fn(EntityId) -> String,
    texts: &dyn HudTexts,
) -> String {
    let text = |tag: &str| texts.text(tag).unwrap_or_default();
    let both = |tag: &str| {
        text(tag)
            .replace("[item1]", &names[0])
            .replace("[item2]", &names[1])
    };
    match why {
        LinkRefusal::Foreign => text("linkfailhostilesub"),
        LinkRefusal::Unfit => both("linkfailinvalid"),
        LinkRefusal::TooFar => both("linktoofar"),
        LinkRefusal::Full(id, most) => text("linklimitreached")
            .replace("[item]", &name(id))
            .replace("[limit]", &most.to_string()),
    }
}
