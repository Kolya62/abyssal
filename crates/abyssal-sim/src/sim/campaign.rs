// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the campaign layer (`abyssal-world`) reads from a running round:
//! events it turns into reputation changes, brief character facts for the
//! exit and crew checks, and the save view of items and health.
//!
//! Rules: `docs/specs/reputation.md` §4.1 (the attack event),
//! `docs/specs/round-flow.md` §7.4, §7.8 (character facts),
//! `docs/specs/submarine-format.md` §4.9 and `docs/specs/save-format.md`
//! §5.9.4–§5.9.5 (the save view).

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Resource, World};

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::item_view::ItemPlace;

/// An event for the campaign layer, in the order it happened.
#[derive(Debug, Clone, PartialEq)]
pub enum CampaignEvent {
    /// A human bot answered a non-accidental attack by a friendly
    /// character (`reputation.md` §4.1). The campaign checks the teams and
    /// whether the attacker is the controlled character.
    NpcAttacked {
        /// The attacked bot.
        npc: EntityId,
        /// The attacker.
        attacker: EntityId,
        /// The latest hit's damage.
        damage: f32,
    },
    /// A monster was hit while it was after somebody or something in a
    /// submarine (`missions.md` §7.9 "Character attacked").
    MonsterAttacked {
        /// Who hit it.
        attacker: EntityId,
        /// The hit's damage.
        damage: f32,
        /// The submarine of what it was after.
        prey_sub: usize,
    },
    /// An item became stolen during the round (`reputation.md` §4.3 "item
    /// taken"); `noticed` = a camera or an NPC saw it (the stealing loss
    /// applies once now).
    ItemStolen {
        /// The item.
        item: EntityId,
        /// Its prefab identifier (the stealing loss uses its price).
        identifier: String,
        /// Its contents (recursive), stolen with it.
        contents: Vec<EntityId>,
        /// The thief.
        thief: EntityId,
        /// Somebody noticed.
        noticed: bool,
    },
    /// The player pulled out a plant that grew in this submarine or
    /// outpost of another team (`ai-human.md` §6.7).
    PlantUprooted {
        /// Its submarine.
        sub: usize,
    },
    /// The player damaged a wall or a door of another team, and somebody
    /// minded (`ai-human.md` §6.7).
    StructureDamaged {
        /// Its submarine.
        sub: usize,
        /// The damage.
        damage: f32,
    },
    /// An event action asks for a change of the campaign.
    Request(crate::sim::events::CampaignRequest),
    /// A talent does (ADR 0028).
    Talent(crate::sim::talents::TalentRequest),
}

/// Campaign events since the last [`Simulation::take_campaign_events`].
#[derive(Resource, Debug, Default)]
pub struct CampaignEvents(pub Vec<CampaignEvent>);

/// Records an event (created on first use).
pub fn push_event(world: &mut World, event: CampaignEvent) {
    match world.get_resource_mut::<CampaignEvents>() {
        Some(mut e) => e.0.push(event),
        None => world.insert_resource(CampaignEvents(vec![event])),
    }
}

/// Brief facts of a character.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterBrief {
    /// Game id.
    pub id: EntityId,
    /// Species identifier.
    pub species: String,
    /// Alive.
    pub alive: bool,
    /// Incapacitated.
    pub incapacitated: bool,
    /// Unconscious (health).
    pub unconscious: bool,
    /// Removed from the game.
    pub removed: bool,
    /// Vitality ÷ max vitality (1 without health).
    pub vitality_ratio: f32,
    /// The submarine it is in.
    pub sub: Option<usize>,
    /// The hull it is in.
    pub hull: Option<EntityId>,
    /// World position (display units).
    pub position: [f32; 2],
    /// Its team (`None` for monsters).
    pub team: Team,
}

/// A saved affliction with the identifier resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthEntry {
    /// Prefab identifier.
    pub identifier: String,
    /// Strength.
    pub strength: f32,
}

/// A character's health as `save-format.md` §5.9.5 writes it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HealthSave {
    /// Afflictions not bound to a limb (strength > 0, not reset between
    /// rounds).
    pub body: Vec<HealthEntry>,
    /// One list per limb-health slot, in index order (strength > 0).
    pub limbs: Vec<Vec<HealthEntry>>,
    /// `severedjoints`.
    pub severed_joints: String,
}

/// An item as the save writers need it.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemSave {
    /// Game id.
    pub id: EntityId,
    /// Prefab identifier.
    pub identifier: String,
    /// Submarine index (of the item, not of its root container).
    pub sub: usize,
    /// Where it is.
    pub place: ItemPlace,
    /// Rect in sub-local display units (x left, y top).
    pub rect: crate::Rect,
    /// Body position (sub-local display units, Y up) when it has an
    /// enabled body.
    pub body: Option<[f32; 2]>,
    /// Condition and maximum condition.
    pub condition: (f32, f32),
    /// Instance tags (the prefab's until changed).
    pub tags: Vec<String>,
    /// The ID card component.
    pub id_card: Option<crate::sim::info::idcard::IdCard>,
    /// Contents of each item container in component order: slots, each a
    /// stack.
    pub containers: Vec<Vec<Vec<EntityId>>>,
    /// The origin given by the automatic item placer (`initial-supplies.md`
    /// §7.5 step 4.4).
    pub placed: Option<crate::sim::supplies::PlacedOrigin>,
    /// What talents gave the item, if they gave it anything.
    pub stats: Option<crate::sim::talents::item_stats::ItemStats>,
    /// It was made during the round, not loaded with a submarine.
    pub made_later: bool,
}

impl Simulation {
    /// Campaign events since the last call, in order.
    pub fn take_campaign_events(&mut self) -> Vec<CampaignEvent> {
        self.world_mut()
            .get_resource_mut::<CampaignEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }

    /// Brief facts of every character, in character list order.
    pub fn character_briefs(&self) -> Vec<CharacterBrief> {
        self.briefs(None)
    }

    /// The character is alive and not removed (a cheap check for the
    /// per-tick crew-dead rule).
    pub fn character_alive(&self, id: EntityId) -> bool {
        let world = self.world();
        world
            .get_resource::<crate::sim::EntityIndex>()
            .and_then(|i| i.get(id))
            .and_then(|e| world.get::<crate::sim::characters::Character>(e))
            .is_some_and(|c| c.alive && !c.removed)
    }

    fn briefs(&self, only: Option<EntityId>) -> Vec<CharacterBrief> {
        use crate::sim::characters::{Character, Ragdoll};
        let world = self.world();
        let Some(physics) = world.get_resource::<crate::sim::components::Physics>() else {
            return Vec::new();
        };
        let env = crate::sim::characters::env::Env::submarines(world, physics);
        let solver = physics.0.solver();
        let reg = world.get_resource::<crate::sim::characters::health::AfflictionRegistry>();
        let healths = world.get_resource::<crate::sim::characters::health::Healths>();
        let who = match only {
            Some(id) => self.character_entity(id).into_iter().collect(),
            None => crate::sim::characters::control::order(world),
        };
        who.into_iter()
            .filter_map(|e| {
                let ch = world.get::<Character>(e)?;
                if only.is_some_and(|o| o != ch.id) {
                    return None;
                }
                let rd = world.get::<Ragdoll>(e)?;
                let offset = env.sub_position(rd.sub);
                let position = rd.collider().map_or(offset, |c| {
                    let p = crate::sim::characters::ragdoll::pose(solver, c.body);
                    [
                        p.position.x * crate::sim::characters::SIM_TO_DISPLAY + offset[0],
                        p.position.y * crate::sim::characters::SIM_TO_DISPLAY + offset[1],
                    ]
                });
                let health = healths.and_then(|h| h.0.get(&ch.id));
                let unconscious = match (health, reg) {
                    (Some(h), Some(r)) => h.unconscious(&r.0),
                    _ => false,
                };
                let vitality_ratio = health.map_or(1.0, |h| {
                    if h.max_vitality > 0.0 {
                        h.vitality_read() / h.max_vitality
                    } else {
                        1.0
                    }
                });
                Some(CharacterBrief {
                    id: ch.id,
                    species: ch.species.clone(),
                    alive: ch.alive,
                    incapacitated: ch.incapacitated,
                    unconscious,
                    removed: ch.removed,
                    vitality_ratio,
                    sub: rd.sub,
                    hull: rd
                        .hull
                        .and_then(|h| world.get::<crate::sim::GameId>(h))
                        .map(|g| g.0),
                    position,
                    team: crate::sim::info::team_of(world, e),
                })
            })
            .collect()
    }

    /// One character's brief facts.
    pub fn character_brief(&self, id: EntityId) -> Option<CharacterBrief> {
        self.briefs(Some(id)).into_iter().next()
    }

    /// A character's health for the save (`save-format.md` §5.9.5).
    pub fn health_save(&self, id: EntityId) -> Option<HealthSave> {
        let world = self.world();
        let h = world
            .get_resource::<crate::sim::characters::health::Healths>()?
            .0
            .get(&id)?;
        let reg = &world
            .get_resource::<crate::sim::characters::health::AfflictionRegistry>()?
            .0;
        let mut out = HealthSave {
            limbs: vec![Vec::new(); h.limbs.len()],
            ..HealthSave::default()
        };
        for (a, limb) in h.afflictions() {
            if a.strength <= 0.0 {
                continue;
            }
            let Some(prefab) = reg.prefabs.get(a.prefab) else {
                continue;
            };
            let entry = HealthEntry {
                identifier: prefab.identifier.clone(),
                strength: a.strength,
            };
            match limb {
                None if !prefab.reset_between_rounds => out.body.push(entry),
                None => {}
                Some(i) => {
                    if let Some(l) = out.limbs.get_mut(i) {
                        l.push(entry);
                    }
                }
            }
        }
        out.severed_joints = self.severed_joints(id).unwrap_or_default();
        Some(out)
    }

    /// Every item in item list order with what the save writers need.
    pub fn item_saves(&self) -> Vec<ItemSave> {
        let world = self.world();
        let index = world.get_resource::<crate::sim::EntityIndex>();
        let store = world.get_resource::<crate::sim::inventory::Inventories>();
        self.item_draw_states()
            .into_iter()
            .filter_map(|d| {
                let e = index?.get(d.id)?;
                let identifier = crate::sim::events::world::item_identifier(world, e)?;
                let containers = store
                    .map(|s| {
                        s.owned_by(d.id)
                            .iter()
                            .filter_map(|inv| s.get(*inv))
                            .map(|inv| inv.slots.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                Some(ItemSave {
                    id: d.id,
                    identifier,
                    sub: d.sub,
                    place: d.place,
                    rect: d.rect,
                    body: d.body.map(|b| b.position),
                    condition: d.condition,
                    tags: crate::sim::info::idcard::tags(world, e),
                    id_card: world.get::<crate::sim::info::idcard::IdCard>(e).cloned(),
                    containers,
                    placed: world.get::<crate::sim::supplies::PlacedOrigin>(e).copied(),
                    stats: world.get(e).cloned(),
                    made_later: world.get::<crate::sim::components::MadeLater>(e).is_some(),
                })
            })
            .collect()
    }
}

impl Simulation {
    /// Applies the saved instance state of an item restored from a session
    /// document (`save-format.md` §5.9.4): the instance `tags` replace the
    /// prefab's, and a saved `IdCard` element overlays the card. Returns
    /// false for an unknown item.
    pub fn apply_saved_item_state(
        &mut self,
        id: EntityId,
        tags: Option<&str>,
        id_card: Option<&abyssal_xml::Element>,
    ) -> bool {
        let Some(e) = self
            .world()
            .get_resource::<crate::sim::EntityIndex>()
            .and_then(|i| i.get(id))
        else {
            return false;
        };
        if let Some(t) = tags {
            let list: Vec<String> = abyssal_xml::values::identifier_list(t)
                .map(str::to_owned)
                .collect();
            let world = self.world_mut();
            if let Some(mut placements) =
                world.get_resource_mut::<crate::sim::inventory::Placements>()
            {
                let p =
                    placements
                        .0
                        .entry(id)
                        .or_insert_with(|| crate::sim::inventory::Placement {
                            scale: 1.0,
                            flipped: [false; 2],
                            rotation: 0.0,
                            tags: Vec::new(),
                        });
                p.tags = list;
            }
        }
        if let Some(el) = id_card
            && let Some(mut card) = self
                .world_mut()
                .get_mut::<crate::sim::info::idcard::IdCard>(e)
        {
            card.overlay(el);
        }
        true
    }
}

impl Simulation {
    /// Moves a submarine body by `delta` world px (tests and the debug
    /// console's level exits).
    pub fn move_submarine(&mut self, index: usize, delta: [f32; 2]) {
        if let Some(mut p) = self
            .world_mut()
            .get_resource_mut::<crate::sim::components::Physics>()
        {
            p.0.move_submarine(index, delta);
        }
    }
}
