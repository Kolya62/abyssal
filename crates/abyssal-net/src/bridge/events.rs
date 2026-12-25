// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Carrying out the server's entity events in the client's simulation.
//!
//! Rules: `docs/specs/net-client-simulation.md`.

use abyssal_content::prefabs::recipes::identifier_hash;
use abyssal_sim::sim::net::hulls::{NetFire, NetHull};
use abyssal_sim::sim::net::stains::NetDecal;
use abyssal_sim::sim::walls::DamageFlags;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::round::RoundContent;

use super::characters::apply_character;
use super::components::apply_component_state;
use super::map;
use super::people::team_of_number;
use super::properties::apply_property;
use super::spawns::{SubIds, spawn_character, spawn_item};
use super::status::apply_status;
use crate::character_events::CharacterEvent;
use crate::entity_spawner::SpawnerEvent;
use crate::event_dispatch::EntityEventBody;
use crate::item_events::{InventorySlots, ItemEvent};
use crate::map_events::{HullEvent, WallEvent, paint_of};

/// What an event means for the session itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consequence {
    /// A client controls this character from now on.
    Control {
        /// It is this client.
        is_you: bool,
        /// The session id of the client.
        owner: u8,
        /// The character.
        character: u16,
    },
}

/// An inventory state that waits for the events before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingSlots {
    owner: u16,
    component: usize,
    after: u16,
    slots: InventorySlots,
}

/// The state the client keeps between events.
#[derive(Debug, Clone, Default)]
pub struct Applier {
    /// The submarines' ids.
    pub subs: SubIds,
    waiting: Vec<WaitingSlots>,
}

/// The number of "talk to them" among the campaign interactions.
pub const OFFERS_TALK: u8 = 1;
/// The number of "examine it".
pub const OFFERS_EXAMINE: u8 = 2;

/// What a scripted event offers: `true` = a conversation.
fn offered(interaction: u8) -> Option<bool> {
    match interaction {
        OFFERS_TALK => Some(true),
        OFFERS_EXAMINE => Some(false),
        _ => None,
    }
}

fn unhandled(id: u16, what: &dyn std::fmt::Debug) {
    tracing::debug!("an event for {id} that is not carried out: {what:?}");
}

impl Applier {
    /// For a round with these submarines.
    #[must_use]
    pub fn new(subs: SubIds) -> Self {
        Self {
            subs,
            waiting: Vec::new(),
        }
    }

    /// Carries out one event.
    pub fn apply(
        &mut self,
        sim: &mut Simulation,
        content: &RoundContent,
        id: u16,
        event: &EntityEventBody,
    ) -> Option<Consequence> {
        use EntityEventBody as B;
        match event {
            B::Spawner(e) => match e {
                SpawnerEvent::Remove { entity_id } => {
                    self.waiting.retain(|w| w.owner != *entity_id);
                    self.rescue(sim, EntityId(*entity_id));
                    sim.net_remove(EntityId(*entity_id));
                }
                SpawnerEvent::SpawnItem(item) => {
                    spawn_item(sim, content, &self.subs, item);
                }
                SpawnerEvent::SpawnCharacter(c) => spawn_character(sim, content, c),
            },
            B::Item(e) => self.item(sim, id, e),
            B::Character(e) => return self.character(sim, id, e),
            B::Hull(e) => hull(sim, id, e),
            B::Wall(e) => wall(sim, id, e),
            B::Level(e) => map::apply_level(sim, e),
            B::LevelObject(e) => map::apply_level_object(sim, e),
            B::Submarine(e) => map::apply_layer(sim, id, e),
            // The session does that.
            B::Respawn(_) => unhandled(id, event),
        }
        None
    }

    fn item(&mut self, sim: &mut Simulation, id: u16, event: &ItemEvent) {
        let item = EntityId(id);
        match event {
            ItemEvent::Component { index, state } => {
                if let Ok(index) = usize::try_from(*index) {
                    sim.as_told(|sim| apply_component_state(sim, item, index, state));
                }
            }
            ItemEvent::Inventory {
                index,
                after_event,
                slots,
            } => {
                if let Ok(component) = usize::try_from(*index) {
                    self.wait(id, component, *after_event, slots);
                }
            }
            ItemEvent::Status { condition, .. } => {
                sim.as_told(|sim| sim.set_item_condition(item, *condition));
            }
            ItemEvent::CampaignInteraction(offer) => {
                sim.told_interaction(item, offer.and_then(offered));
            }
            ItemEvent::ChangeProperty(change) => apply_property(sim, item, change),
            ItemEvent::Flip { x, y } => sim.net_mirror(item, [*x, *y]),
            other => unhandled(id, other),
        }
    }

    fn character(
        &mut self,
        sim: &mut Simulation,
        id: u16,
        event: &CharacterEvent,
    ) -> Option<Consequence> {
        let character = EntityId(id);
        match event {
            CharacterEvent::Inventory { after_event, slots } => {
                self.wait(id, 0, *after_event, slots);
            }
            CharacterEvent::Control { is_you, owner, .. } => {
                return Some(Consequence::Control {
                    is_you: *is_you,
                    owner: *owner,
                    character: id,
                });
            }
            CharacterEvent::Status { status, .. } => apply_status(sim, id, status),
            CharacterEvent::Team(team) => {
                sim.set_character_team(character, team_of_number(*team));
            }
            CharacterEvent::CampaignInteraction { interaction, .. } => {
                sim.told_interaction(character, offered(*interaction));
            }
            CharacterEvent::Experience {
                points,
                talent_points,
            } => {
                sim.edit_character_info(character, |info| {
                    info.experience = *points;
                    info.additional_talent_points = *talent_points;
                });
            }
            CharacterEvent::Talents(talents) => {
                let content = sim.crew_content();
                for state in talents {
                    let known = content.talents.talents.iter();
                    let talent = known
                        .clone()
                        .find(|t| identifier_hash(&t.identifier) == state.talent);
                    match talent {
                        Some(t) => sim.as_told(|sim| {
                            sim.net_give_talent(character, &t.identifier, state.added_this_round);
                        }),
                        None => tracing::warn!("{id} gets the unknown talent {:#x}", state.talent),
                    }
                }
            }
            CharacterEvent::RefundPoints(points) => {
                sim.edit_character_info(character, |info| info.talents.refund_points = *points);
            }
            CharacterEvent::ConfirmRefund => {
                sim.as_told(|sim| sim.reset_talents(character));
            }
            CharacterEvent::Skill {
                skill,
                change: Some((_, level)),
            } => {
                sim.set_character_skill(character, skill, *level);
            }
            other => {
                if !apply_character(sim, character, other) {
                    unhandled(id, other);
                }
            }
        }
        None
    }

    fn wait(&mut self, owner: u16, component: usize, after: u16, slots: &InventorySlots) {
        // Only the newest state of the same slots matters.
        self.waiting
            .retain(|w| (w.owner, w.component, w.slots.start) != (owner, component, slots.start));
        self.waiting.push(WaitingSlots {
            owner,
            component,
            after,
            slots: slots.clone(),
        });
    }

    /// Something is about to be removed with what is in it. What the server has said to be in another
    /// inventory goes there first, although the rest of that one may not have arrived yet.
    fn rescue(&self, sim: &mut Simulation, gone: EntityId) {
        if self.waiting.is_empty() {
            return;
        }
        let inside = sim.carried_items(gone);
        for w in &self.waiting {
            let known = |id: &u16| Some(EntityId(*id)).filter(|id| sim.has_entity(*id));
            let slots: Vec<Vec<EntityId>> = { w.slots.slots.iter() }
                .map(|s| s.0.iter().filter_map(known).collect())
                .collect();
            if !slots.iter().flatten().any(|i| inside.contains(i)) {
                continue;
            }
            if let Some(inv) = sim.net_inventory(EntityId(w.owner), w.component) {
                sim.net_set_slots(inv, usize::from(w.slots.start), &slots);
            }
        }
    }

    /// Fills the inventories whose items must have arrived: `received` is the newest event the
    /// client has. Those that are `held` wait. Returns the ones that were filled: their owners and
    /// components.
    pub fn fill_inventories(
        &mut self,
        sim: &mut Simulation,
        received: u16,
        held: &dyn Fn(u16, usize) -> bool,
    ) -> Vec<(u16, usize)> {
        let (due, waiting) =
            std::mem::take(&mut self.waiting)
                .into_iter()
                .partition(|w: &WaitingSlots| {
                    !crate::ids::is_newer(w.after, received) && !held(w.owner, w.component)
                });
        self.waiting = waiting;
        let due: Vec<WaitingSlots> = due;
        let mut filled = Vec::new();
        for w in due {
            filled.push((w.owner, w.component));
            let Some(inv) = sim.net_inventory(EntityId(w.owner), w.component) else {
                tracing::debug!("no inventory {} of {}", w.component, w.owner);
                continue;
            };
            let slots: Vec<Vec<EntityId>> = w
                .slots
                .slots
                .iter()
                .map(|s| s.0.iter().copied().map(EntityId).collect())
                .collect();
            sim.net_set_slots(inv, usize::from(w.slots.start), &slots);
        }
        filled
    }
}

fn hull(sim: &mut Simulation, id: u16, event: &HullEvent) {
    match event {
        HullEvent::Status(s) => {
            sim.net_set_hull(
                EntityId(id),
                &NetHull {
                    oxygen: s.oxygen.0,
                    water: s.water,
                    volume: 0.0,
                    fires: s
                        .fires
                        .iter()
                        .map(|f| NetFire {
                            x: f.x.0,
                            y: f.y.0,
                            width: f.width.0,
                        })
                        .collect(),
                },
            );
        }
        HullEvent::Decals(decals) => {
            let decals: Vec<NetDecal> = decals
                .iter()
                .map(|d| NetDecal {
                    prefab: d.prefab,
                    sprite: usize::from(d.sprite),
                    at: [d.x.0, d.y.0],
                    scale: d.scale.0,
                    alpha: d.alpha.0,
                })
                .collect();
            sim.net_set_decals(EntityId(id), &decals);
        }
        HullEvent::Sections { sector, paint } => {
            let (first, paint) = paint_of(*sector, paint);
            sim.net_set_paint(EntityId(id), first, &paint);
        }
        HullEvent::Flora(e) => map::apply_flora(sim, id, e),
    }
}

fn wall(sim: &mut Simulation, id: u16, event: &WallEvent) {
    let wall = EntityId(id);
    let Some(max) = sim.wall(wall).map(|w| w.max_health) else {
        return;
    };
    let flags = DamageFlags {
        create_network_event: false,
        is_network_event: true,
        create_explosion_effect: true,
        create_wall_damage_projectiles: false,
    };
    sim.as_told(|sim| {
        for (section, damage) in event.0.iter().enumerate() {
            sim.set_wall_damage(wall, section, damage.0 * max, None, flags);
        }
    });
}
