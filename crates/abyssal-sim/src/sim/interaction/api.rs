// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The [`Simulation`] side of interaction: inputs of the controlled
//! character, a read-only view for the client, and entry points for AI,
//! tests and debug tools.

use bevy_ecs::prelude::Entity;

use super::act::{self, Force};
use super::data::ItemInteract;
use super::geometry::WRect;
use super::reach::{self, Spaces};
use super::{InteractionEvent, InteractionEvents, InteractionInput, Interactor, ladders};
use crate::EntityId;
use crate::sim::characters::{Character, LadderGrip, drag};
use crate::sim::{EntityIndex, GameId, Simulation};
use abyssal_content::prefabs::interaction::ComponentRole;

/// What the client needs to know about a character's interaction state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InteractionView {
    /// The item under the cursor (highlight).
    pub focused_item: Option<EntityId>,
    /// Its rect (world px: left, top, width, height).
    pub focused_rect: Option<[f32; 4]>,
    /// The character under the cursor.
    pub focused_character: Option<EntityId>,
    /// The selected item (its interface is a hook, §14).
    pub selected: Option<EntityId>,
    /// The selected secondary item.
    pub secondary: Option<EntityId>,
    /// The selected character.
    pub selected_character: Option<EntityId>,
    /// The ladder found by the auto-grab scan (highlight).
    pub ladder_candidate: Option<EntityId>,
    /// The timed pick: item and progress 0…1 (progress bar hook).
    pub picking: Option<(EntityId, f32)>,
    /// The entity the camera follows (a controller's focus target).
    pub view_target: Option<EntityId>,
    /// Camera hook: target position (world px) and offset amount (px).
    pub camera: Option<([f32; 2], f32)>,
}

/// One focus text of an item component (`character-hud.md` §10.1.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// Component index.
    pub component: usize,
    /// The `msg` attribute (a text key, or the text itself).
    pub msg: String,
    /// The interaction is possible (else a requirement is missing).
    pub visible: bool,
}

/// What keeps a character in a pose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holding {
    /// It climbs a ladder.
    Ladder {
        /// The ladder.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// The character is at the left of its middle.
        left: bool,
    },
    /// It uses machines that place its limbs, the primary item first.
    Machines(Vec<Seat>),
}

/// A machine somebody takes a pose in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    /// The machine.
    pub item: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// It is drawn in front of its user (`drawuserbehind`).
    pub user_behind: bool,
}

impl Simulation {
    /// The characters that climb or are in place at a machine.
    pub fn holdings(&self) -> Vec<(EntityId, Holding)> {
        let world = self.world();
        let characters = &world.resource::<crate::sim::EntityOrder>().characters;
        let all = characters.iter().filter_map(|&c| {
            let id = world.get::<GameId>(c)?.0;
            Some((id, self.holding(c)?))
        });
        all.collect()
    }

    fn holding(&self, c: Entity) -> Option<Holding> {
        let world = self.world();
        let st = world.get::<Interactor>(c)?;
        let of = |e: Entity| {
            let ii = world.get::<ItemInteract>(e)?;
            Some((world.get::<GameId>(e)?.0, ii))
        };
        if let Some((item, ii)) = st.secondary.and_then(of).filter(|(_, i)| i.is_ladder()) {
            let ladder = st.secondary?;
            let x = crate::sim::effects::target::item_world_position(world, ladder)[0];
            let me = self.character_brief(world.get::<GameId>(c)?.0)?.position[0];
            return Some(Holding::Ladder {
                item,
                prefab: ii.prefab,
                left: me < x,
            });
        }
        let mut seats = Vec::new();
        for (item, ii) in [st.selected, st.secondary]
            .into_iter()
            .flatten()
            .filter_map(of)
        {
            for (k, part) in ii.components.iter().enumerate() {
                let (Some(d), Some(u)) = (&part.controller, ii.controller(k)) else {
                    continue;
                };
                if d.controls_pose() && u.user == Some(c) && u.user_in_position {
                    seats.push(Seat {
                        item,
                        prefab: ii.prefab,
                        user_behind: d.draw_user_behind,
                    });
                }
            }
        }
        (!seats.is_empty()).then_some(Holding::Machines(seats))
    }

    fn char_entity(&self, id: EntityId) -> Option<Entity> {
        let e = self.world().resource::<EntityIndex>().get(id)?;
        self.world().get::<Character>(e).is_some().then_some(e)
    }

    fn item_entity(&self, id: EntityId) -> Option<Entity> {
        let e = self.world().resource::<EntityIndex>().get(id)?;
        self.world().get::<ItemInteract>(e).is_some().then_some(e)
    }

    fn game_id(&self, e: Entity) -> Option<EntityId> {
        self.world().get::<GameId>(e).map(|g| g.0)
    }

    /// Sets the controlled character's interaction inputs for the next
    /// tick (`interaction.md` §2). Hits count for one tick; the character
    /// must also have a movement input (it is the controlled one) for the
    /// interaction update to run.
    pub fn set_interaction_input(&mut self, id: EntityId, input: InteractionInput) -> bool {
        let Some(e) = self.char_entity(id) else {
            return false;
        };
        let Some(mut st) = self.world_mut().get_mut::<Interactor>(e) else {
            return false;
        };
        st.input = input;
        true
    }

    /// Sets a character's action-key held states (networked apply): aim, shoot, use, attack. Leaves
    /// the other interaction keys and the `hit` edges untouched.
    pub fn set_character_action_keys(
        &mut self,
        id: EntityId,
        aim: bool,
        shoot: bool,
        use_tool: bool,
        attack: bool,
    ) -> bool {
        let Some(e) = self.char_entity(id) else {
            return false;
        };
        let Some(mut st) = self.world_mut().get_mut::<Interactor>(e) else {
            return false;
        };
        st.input.aim.held = aim;
        st.input.shoot.held = shoot;
        st.input.use_key.held = use_tool;
        st.input.attack.held = attack;
        true
    }

    /// Sets the selected **secondary** item absolutely (networked apply). Unlike the primary
    /// selection, the secondary is normally chosen by the interaction stage; the networked path
    /// writes it directly since the server has already resolved it. `None` clears it.
    pub fn set_secondary_item(&mut self, character: EntityId, item: Option<EntityId>) -> bool {
        let Some(c) = self.char_entity(character) else {
            return false;
        };
        let i = match item {
            Some(id) => match self.item_entity(id) {
                Some(i) => Some(i),
                None => return false,
            },
            None => None,
        };
        let Some(mut st) = self.world_mut().get_mut::<Interactor>(c) else {
            return false;
        };
        st.secondary = i;
        true
    }

    /// The interaction state of a character.
    pub fn interaction(&self, id: EntityId) -> Option<InteractionView> {
        let e = self.char_entity(id)?;
        let st = self.world().get::<Interactor>(e)?;
        let gid = |e: Option<Entity>| e.and_then(|e| self.game_id(e));
        let spaces = Spaces::capture(self.world());
        let focused_rect = st
            .focused_item
            .and_then(|i| reach::item_geo(self.world(), i, &spaces))
            .map(|g| [g.rect.left, g.rect.top, g.rect.width, g.rect.height]);
        Some(InteractionView {
            focused_item: gid(st.focused_item),
            focused_rect,
            focused_character: gid(st.focused_character),
            selected: gid(st.selected),
            secondary: gid(st.secondary),
            selected_character: gid(st.selected_character),
            ladder_candidate: gid(st.ladder_candidate),
            picking: st
                .picking
                .and_then(|p| Some((self.game_id(p.item)?, p.progress()))),
            view_target: gid(st.view_target),
            camera: st.camera.map(|c| (c.position, c.offset)),
        })
    }

    /// `TryInteract` for AI, network corrections and tests (§6): with
    /// `force` the select or use key counts as hit.
    pub fn try_interact(&mut self, character: EntityId, item: EntityId, force: Force) -> bool {
        let (Some(c), Some(i)) = (self.char_entity(character), self.item_entity(item)) else {
            return false;
        };
        act::try_interact(self.world_mut(), c, i, force)
    }

    /// Sets (or clears) the selected item directly (debug and AI).
    pub fn select_item(&mut self, character: EntityId, item: Option<EntityId>) -> bool {
        let Some(c) = self.char_entity(character) else {
            return false;
        };
        let i = match item {
            Some(id) => match self.item_entity(id) {
                Some(i) => Some(i),
                None => return false,
            },
            None => None,
        };
        act::set_selected(self.world_mut(), c, i);
        true
    }

    /// Can the character interact with another one: is it in reach?
    #[must_use]
    pub fn can_interact_with_character(&self, character: EntityId, other: EntityId) -> bool {
        let (Some(c), Some(o)) = (self.char_entity(character), self.char_entity(other)) else {
            return false;
        };
        let spaces = Spaces::capture(self.world());
        reach::who(self.world(), c, &spaces)
            .is_some_and(|who| reach::can_interact_character(self.world(), &who, o, &spaces))
    }

    /// Can the character interact with the item (§3.4)? The distance when
    /// it can.
    pub fn can_interact_with(&self, character: EntityId, item: EntityId) -> Option<f32> {
        let c = self.char_entity(character)?;
        let i = self.item_entity(item)?;
        let spaces = Spaces::capture(self.world());
        let who = reach::who(self.world(), c, &spaces)?;
        reach::can_interact_with(self.world(), &who, i, &spaces, true)
    }

    /// The ladder grip a character would climb on `ladder` (§8.4).
    pub fn ladder_grip(&self, character: EntityId, ladder: EntityId) -> Option<LadderGrip> {
        let c = self.char_entity(character)?;
        let l = self.item_entity(ladder)?;
        let spaces = Spaces::capture(self.world());
        let who = reach::who(self.world(), c, &spaces)?;
        ladders::grip(self.world(), &who, l, &spaces)
    }

    /// An item's rect and transformed triggers in world px (left, top,
    /// width, height).
    pub fn item_interaction_rects(&self, item: EntityId) -> Option<([f32; 4], Vec<[f32; 4]>)> {
        let i = self.item_entity(item)?;
        let spaces = Spaces::capture(self.world());
        let g = reach::item_geo(self.world(), i, &spaces)?;
        let r = |w: &WRect| [w.left, w.top, w.width, w.height];
        Some((r(&g.rect), g.triggers.iter().map(r).collect()))
    }

    /// An event waits for the player to examine this item
    /// (`npc-interactions.md` §6.6).
    pub fn item_examinable(&self, item: EntityId) -> bool {
        self.item_entity(item)
            .is_some_and(|i| crate::sim::events::item_examinable(self.world(), i))
    }

    /// The interactables in range of a character (§4.2) with their rects
    /// (world px: left, top, width, height), in item list order: the
    /// candidates of the interaction labels (`character-hud.md` §10.3).
    pub fn interactables_in_range(&self, character: EntityId) -> Vec<(EntityId, [f32; 4])> {
        let Some(c) = self.char_entity(character) else {
            return Vec::new();
        };
        let spaces = Spaces::capture(self.world());
        let Some(who) = reach::who(self.world(), c, &spaces) else {
            return Vec::new();
        };
        super::focus::interactables_in_range(self.world(), &who, &spaces)
            .into_iter()
            .filter_map(|cand| {
                let id = self.game_id(cand.entity)?;
                let r = &cand.geo.rect;
                Some((id, [r.left, r.top, r.width, r.height]))
            })
            .collect()
    }

    /// The focus texts of an item's components for a character
    /// (`character-hud.md` §10.1.1): each component that can be picked or
    /// selected and has a `msg`, with whether the interaction is visible
    /// (required items present; a `Repairable` also needs the item below
    /// its repair threshold) or only shown greyed (a requirement is
    /// missing). Interactions through held items and the detach/rewire
    /// conditions are hooks (always shown).
    pub fn interaction_prompts(&self, character: EntityId, item: EntityId) -> Vec<Prompt> {
        let (Some(c), Some(i)) = (self.char_entity(character), self.item_entity(item)) else {
            return Vec::new();
        };
        let world = self.world();
        let Some(ii) = world.get::<ItemInteract>(i) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (k, comp) in ii.components.iter().enumerate() {
            if !(comp.can_be_picked || comp.can_be_selected) {
                continue;
            }
            let mut visible = reach::has_required_items(world, c, i, k).0;
            if visible && comp.role == ComponentRole::Repairable {
                let percent = crate::sim::repair::percent_of_default_max(world, i);
                let below = world
                    .get::<crate::sim::repair::ItemRepair>(i)
                    .and_then(|r| r.units.first())
                    .zip(percent)
                    .is_some_and(|(u, p)| u.def.below_threshold(p));
                visible = below;
            }
            out.push(Prompt {
                component: k,
                msg: self.prompt_text(c, ii, k),
                visible,
            });
        }
        // The catalog in hand can take it back.
        if let Some((component, msg)) = crate::sim::misc_items::furnishing::message(world, c, i) {
            out.push(Prompt {
                component,
                msg,
                visible: true,
            });
        }
        out
    }

    /// The hover text of a component: a machine for people says what would
    /// happen to them (`interaction.md` §9.2).
    fn prompt_text(&self, c: Entity, ii: &ItemInteract, k: usize) -> String {
        let world = self.world();
        let part = &ii.components[k];
        if let (Some(d), Some(u)) = (&part.controller, ii.controller(k)) {
            let inside = u
                .user
                .and_then(|x| world.get::<Character>(x))
                .is_some_and(|x| !x.removed);
            if d.selecting_kicks_character_out && inside && !d.kick_out_msg.is_empty() {
                return d.kick_out_msg.clone();
            }
            let fits = d.allow_putting_in_other_characters
                && drag::selected(world, c).is_some_and(|x| reach::can_be_put_inside(world, x));
            if fits && !d.put_other_msg.is_empty() {
                return d.put_other_msg.clone();
            }
        }
        part.msg.clone()
    }

    /// Sets (or clears) the character a character drags or treats
    /// (`interaction.md` §12; the health window closing deselects,
    /// `character-hud.md` §7.1).
    pub fn set_selected_character(&mut self, character: EntityId, other: Option<EntityId>) -> bool {
        let Some(c) = self.char_entity(character) else {
            return false;
        };
        let o = match other {
            Some(id) => match self.char_entity(id) {
                Some(o) => Some(o),
                None => return false,
            },
            None => None,
        };
        if self.world().get::<Interactor>(c).is_none() {
            return false;
        }
        match o {
            Some(o) => drag::select(self.world_mut(), c, o),
            None => drag::release(self.world_mut(), c),
        }
        true
    }

    /// The character that holds `character` (`cpr-and-dragging.md` §2.3).
    pub fn selected_by(&self, character: EntityId) -> Option<EntityId> {
        let c = self.char_entity(character)?;
        let h = self.world().get::<Interactor>(c)?.selected_by?;
        self.game_id(h)
    }

    /// Can `character` drag `other` (`cpr-and-dragging.md` §1
    /// `CanBeDraggedBy` and §2.1 step 2; `GrabHint`)?
    pub fn can_drag_character(&self, character: EntityId, other: EntityId) -> bool {
        let (Some(c), Some(o)) = (self.char_entity(character), self.char_entity(other)) else {
            return false;
        };
        let spaces = Spaces::capture(self.world());
        reach::who(self.world(), c, &spaces).is_some_and(|w| w.can_interact)
            && drag::can_be_dragged_by(self.world(), o, c)
    }

    /// Can `character` treat `other` (`cpr-and-dragging.md` §1
    /// `CanBeHealedBy`; `HealHint`, the Health key)?
    pub fn can_heal_character(&self, character: EntityId, other: EntityId) -> bool {
        let (Some(c), Some(o)) = (self.char_entity(character), self.char_entity(other)) else {
            return false;
        };
        drag::can_be_healed_by(self.world(), o, c)
    }

    /// The interaction events not yet taken.
    pub fn take_interaction_events(&mut self) -> Vec<InteractionEvent> {
        self.world_mut()
            .get_resource_mut::<InteractionEvents>()
            .map(|mut e| std::mem::take(&mut e.pending))
            .unwrap_or_default()
    }

    /// Creates an item of the prefab `identifier` directly in a character's
    /// inventory (equipment, tests, debug tools) through the runtime item
    /// spawner (`sim::weapons::spawn`): condition, inventories, effects,
    /// interaction and weapon state; no body. `None` when the prefab is
    /// unknown or the inventory cannot take it.
    pub fn spawn_item_in_inventory(
        &mut self,
        character: EntityId,
        identifier: &str,
    ) -> Option<EntityId> {
        let c = self.char_entity(character)?;
        let prefab = self.prefab_index(identifier)?;
        let sub = self
            .world()
            .get::<crate::sim::characters::Ragdoll>(c)
            .and_then(|r| r.sub);
        let at = crate::sim::effects::target_position(
            self.world(),
            crate::sim::effects::Target::Character(c),
        )
        .unwrap_or([0.0; 2]);
        let world = self.world_mut();
        let e = crate::sim::weapons::spawn::create_item(world, prefab, sub, at)?;
        let id = world.get::<GameId>(e)?.0;
        if self.put_in_character(character, id, None, None) {
            return Some(id);
        }
        tracing::warn!(
            "item \"{identifier}\" did not fit into character {}",
            character.0
        );
        crate::sim::weapons::spawn::remove_item(self.world_mut(), e);
        None
    }
}
