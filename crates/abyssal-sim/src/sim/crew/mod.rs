// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew manager's simulation side: crew membership, the controlled
//! character, crew list indices, per-character orders, crew-wide active
//! orders, speech and the single-player chat lines.
//! Rules: docs/specs/crew-and-orders.md §2, §4.7, §4.8, §5, §9, §10;
//! docs/specs/chat.md §3, §4; docs/specs/ai-human.md §12.6.
//!
//! The UI (crew list, command interface, chat box) lives in `abyssal-ui`;
//! it reads this state through [`Simulation`] queries and the events of
//! [`Simulation::take_crew_events`] and [`Simulation::take_chat_events`].
//!
//! AI hooks: orders go to the bot's objective manager (`ai-human.md`
//! §11.9, §12.6 step 7, [`crate::sim::ai`]), the AI of a character the
//! player leaves is reset (§5.3, `ai-human.md` §11.8), player reports feed
//! the bots' targets (§9.4, `ai-human.md` §5.4); each place is marked
//! `AI hook`.

pub mod chat;
pub mod chatter;
mod order_line;
pub mod orders;
pub mod saved;
#[cfg(test)]
mod tests;
pub mod voice;

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::Team;
use abyssal_content::orders::{OrderCategory, OrderPrefabs};
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Resource, Schedule, World};

use crate::EntityId;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::info::{Info, team_of};
use crate::sim::scripting;
use crate::sim::{EntityIndex, GameId, Physics, STEP, Simulation, TickCount, TickSet, Unsynced};

pub use chat::{ChatEvent, ChatKind, ChatMessage, ChatSender, ChatSound};
pub use orders::{ActiveOrder, Order, OrderTarget};

/// The crew manager (one per game session).
#[derive(Resource, Debug)]
pub struct CrewState {
    /// Live crew characters in order of adding.
    pub members: Vec<EntityId>,
    /// Characters whose info is in the crew (the "crew infos"; dead
    /// members stay here for revival, §4.8).
    pub infos: Vec<EntityId>,
    /// The controlled character (`C`).
    pub controlled: Option<EntityId>,
    /// Character switching is allowed (tutorials turn it off).
    pub allow_switch: bool,
    /// Order and category prefabs.
    pub prefabs: Arc<OrderPrefabs>,
    /// Crew-wide orders (§10).
    pub active: Vec<ActiveOrder>,
    /// Items marked for deconstruction (§9.1).
    pub deconstruct: Vec<EntityId>,
    /// Items and walls (wall, section) ordered to be ignored.
    pub ignored: Vec<OrderTarget>,
    events: Vec<CrewEvent>,
    chat: Vec<ChatEvent>,
}

impl Default for CrewState {
    fn default() -> Self {
        Self {
            members: Vec::new(),
            infos: Vec::new(),
            controlled: None,
            allow_switch: true,
            prefabs: Arc::new(OrderPrefabs::default()),
            active: Vec::new(),
            deconstruct: Vec::new(),
            ignored: Vec::new(),
            events: Vec::new(),
            chat: Vec::new(),
        }
    }
}

/// Something in the crew changed that the crew list shows.
#[derive(Debug, Clone, PartialEq)]
pub enum CrewEvent {
    /// A character joined the crew (a new row, §2.3).
    Added(EntityId),
    /// A crew member died: its row plays the death animation (§4.8).
    Died(EntityId),
    /// A character left the crew; `row` = its row goes too.
    Removed {
        /// The character.
        character: EntityId,
        /// The row is removed.
        row: bool,
    },
    /// A character's order list changed (§6.1); the incoming order (a
    /// dismissal for dismissals).
    OrdersChanged {
        /// The character.
        character: EntityId,
        /// The order that changed the list.
        incoming: Option<Order>,
    },
    /// The controlled character changed.
    Controlled(Option<EntityId>),
}

/// A character's crew list index (`CrewListIndex`, saved as
/// `crewlistindex`; −1 = unset, `i32::MAX` = bottom).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrewListIndex(pub i32);

/// A character's current orders, highest manual priority first
/// (`ai-human.md` §12.6).
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct CurrentOrders(pub Vec<Order>);

/// What the crew list needs of a character.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberState {
    /// Display name.
    pub name: String,
    /// Job identifier.
    pub job: Option<String>,
    /// Team.
    pub team: Team,
    /// Alive.
    pub alive: bool,
    /// Unconscious or paralysed.
    pub incapacitated: bool,
    /// Removed from the game.
    pub removed: bool,
    /// Hull the character is in.
    pub hull: Option<EntityId>,
    /// Submarine index of the character's body space.
    pub sub: Option<usize>,
    /// Crew list index.
    pub list_index: i32,
    /// Speech impediment 0–100.
    pub speech_impediment: f32,
}

/// Chat-linked wifi components of item prefabs, for items without built
/// signal components (items spawned at runtime, e.g. job headsets).
#[derive(Resource, Debug, Default)]
pub struct RadioLibrary(
    pub abyssal_core::collections::HashMap<usize, crate::sim::signals::wifi::Wifi>,
);

pub(crate) fn insert_resources(world: &mut World, prefabs: &abyssal_content::prefabs::MapPrefabs) {
    world.insert_resource(CrewState::default());
    let mut lib = RadioLibrary::default();
    for (i, p) in prefabs.items.iter().enumerate() {
        for c in &p.components {
            if !c.name.eq_ignore_ascii_case("wificomponent") {
                continue;
            }
            let mut w = crate::sim::signals::wifi::Wifi::default();
            for (name, value) in &c.element.attributes {
                w.apply(&name.to_lowercase(), value);
            }
            if w.link_to_chat {
                lib.0.insert(i, w);
                break;
            }
        }
    }
    world.insert_resource(lib);
}

pub(crate) fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(crew_session.in_set(TickSet::Session));
    schedule.add_systems(speech_queue.in_set(TickSet::Characters));
}

fn entity_of(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

/// Crew manager update (§4.8, §10 "Update"): dead and removed members
/// leave the crew list, revived ones rejoin, active orders fade.
fn crew_session(world: &mut World) {
    let dt = STEP as f32;
    let Some(state) = world.get_resource::<CrewState>() else {
        return;
    };
    let members = state.members.clone();
    let infos = state.infos.clone();
    let mut died = Vec::new();
    for id in &members {
        let gone = entity_of(world, *id)
            .and_then(|e| world.get::<Character>(e))
            .is_none_or(|c| !c.alive || c.removed);
        if gone {
            died.push(*id);
        }
    }
    let mut revived = Vec::new();
    for id in &infos {
        if members.contains(id) {
            continue;
        }
        if entity_of(world, *id)
            .and_then(|e| world.get::<Character>(e))
            .is_some_and(|c| c.alive && !c.removed)
        {
            revived.push(*id);
        }
    }
    for id in &died {
        if let Some(e) = entity_of(world, *id) {
            world.entity_mut(e).insert(CrewListIndex(i32::MAX));
        }
    }
    let exists = |world: &World, id: EntityId| entity_of(world, id).is_some();
    let alive_entities: Vec<EntityId> = world
        .resource::<CrewState>()
        .active
        .iter()
        .filter_map(|a| a.order.target_entity())
        .filter(|id| exists(world, *id))
        .collect();
    let mut state = world.resource_mut::<CrewState>();
    for id in died {
        state.members.retain(|m| *m != id);
        state.events.push(CrewEvent::Died(id));
    }
    for id in revived {
        state.members.push(id);
        state.events.push(CrewEvent::Removed {
            character: id,
            row: true,
        });
        state.events.push(CrewEvent::Added(id));
    }
    orders::update_active(&mut state.active, dt, &|id| alive_entities.contains(&id));
}

/// Speech queue processing (`chat.md` §4.2), in the character update.
fn speech_queue(world: &mut World) {
    let dt = STEP as f32;
    let now = world.resource::<TickCount>().0 as f64 * STEP;
    let speakers: Vec<(Entity, EntityId)> = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .iter()
        .filter_map(|&e| world.get::<Character>(e).map(|c| (e, c.id)))
        .collect();
    for (e, id) in speakers {
        let Some(ch) = world.get::<Character>(e) else {
            continue;
        };
        let can_speak = ch.alive && !ch.incapacitated;
        let Some(mut speech) = world.get_mut::<chat::Speech>(e) else {
            continue;
        };
        speech.text_chat_volume = (speech.text_chat_volume - 0.2 * dt).max(0.0);
        if !can_speak || speech.queue.is_empty() {
            continue;
        }
        let due = speech.due(dt);
        for line in due {
            send_line(world, id, &line, now);
            if let Some(mut speech) = world.get_mut::<chat::Speech>(e) {
                speech.record(line.identifier.as_deref(), now);
            }
        }
    }
}

/// A line comes into the player's chat; mods may change it, keep it away, or answer it.
fn show_line(world: &mut World, line: ChatMessage) {
    let Some(line) = scripting::chat_line(world, line) else {
        return;
    };
    let shown = ChatEvent::Message(line.clone());
    world.resource_mut::<CrewState>().chat.push(shown);
    scripting::chat_line_shown(world, &line);
}

/// Sends a due line (§4.2 "Send (single player)").
fn send_line(world: &mut World, speaker: EntityId, line: &chat::QueuedLine, _now: f64) {
    let radio = radios_of(world, speaker).into_iter().next();
    let kind = line.kind.unwrap_or(if radio.is_some() {
        ChatKind::Radio
    } else {
        ChatKind::Default
    });
    let listener = world.resource::<CrewState>().controlled;
    let text = heard_by(world, &line.text, kind, speaker, listener);
    let name = name_of(world, speaker);
    if !text.is_empty() {
        show_line(
            world,
            ChatMessage {
                sender_name: name,
                text: text.clone(),
                kind,
                sender: Some(ChatSender::Character(speaker)),
                custom_color: None,
            },
        );
    }
    let mut state = world.resource_mut::<CrewState>();
    if let Some(r) = radio {
        state.chat.push(ChatEvent::Transmit {
            radio: r.item,
            text,
        });
    }
    state.chat.push(ChatEvent::Bubble {
        entity: speaker,
        item: false,
        text: line.text.clone(),
        color: kind.color(),
    });
}

fn name_of(world: &World, id: EntityId) -> String {
    entity_of(world, id)
        .and_then(|e| world.get::<Info>(e))
        .map(|i| i.0.display_name().to_owned())
        .unwrap_or_default()
}

/// A character's world position and hull.
fn ear_of(world: &World, e: Entity) -> Option<chat::Ear> {
    let rd = world.get::<Ragdoll>(e)?;
    let physics = world.get_resource::<Physics>()?;
    let pose = rd.collider_pose(physics.0.solver())?;
    let spaces = crate::sim::interaction::reach::Spaces::capture(world);
    Some(chat::Ear {
        pos: spaces.to_world(pose.position, rd.sub),
        hull: rd.hull,
        sub: rd.sub,
    })
}

pub(crate) fn impediment_of(world: &World, id: EntityId) -> f32 {
    world
        .get_resource::<crate::sim::characters::health::Healths>()
        .and_then(|h| h.0.get(&id))
        .map_or(0.0, |h| h.speech_impediment)
}

/// One of the character's radios is jammed.
pub(crate) fn radio_jammed(world: &World, character: EntityId) -> bool {
    radios_of(world, character).iter().any(|r| r.jammed)
}

/// The equipped chat-linked radios of a character, inventory order;
/// the one with the largest range first (`chat.md` §1). Required contained
/// items (the headset's battery) are not checked yet.
fn radios_of(world: &World, character: EntityId) -> Vec<chat::Radio> {
    let Some(inv) = world.get_resource::<crate::sim::inventory::Inventories>() else {
        return Vec::new();
    };
    let Some(id) = inv.character_inventory(character) else {
        return Vec::new();
    };
    let Some(i) = inv.get(id) else {
        return Vec::new();
    };
    let mut out: Vec<chat::Radio> = Vec::new();
    for (k, slot) in i.slots.iter().enumerate() {
        let Some(&item) = slot.first() else { continue };
        if i.slot_type(k)
            .is_none_or(|t| t == abyssal_content::prefabs::inventory::slot::ANY)
            || out.iter().any(|r| r.item == item)
        {
            continue;
        }
        let Some(e) = entity_of(world, item) else {
            continue;
        };
        let wifis: Vec<crate::sim::signals::wifi::Wifi> = chat_wifi(world, e).into_iter().collect();
        for w in wifis {
            out.push(chat::Radio {
                item,
                pos: crate::sim::weapons::item_world_position(world, e),
                range: w.range,
                channel: w.channel,
                team: w.team.clone(),
                allow_cross_team: w.allow_cross_team,
                jammed: w.jam_timer > 0.0,
                memory: w.channel_memory,
            });
        }
    }
    // The transmitting radio: the largest range, first on ties.
    if let Some(best) =
        (0..out.len()).reduce(|a, b| if out[b].range > out[a].range { b } else { a })
    {
        let r = out.remove(best);
        out.insert(0, r);
    }
    out
}

/// A radio item's channel state when it has no built signal components
/// (items spawned at runtime): channel and presets set from the chat box.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct RuntimeWifi(pub crate::sim::signals::wifi::Wifi);

/// The chat-linked wifi of an item: its signal component, else the runtime
/// state, else the prefab's values.
fn chat_wifi(world: &World, e: Entity) -> Option<crate::sim::signals::wifi::Wifi> {
    let built = world
        .get::<crate::sim::signals::logic::LogicParts>(e)
        .and_then(|parts| {
            parts.0.iter().find_map(|p| match &p.kind {
                crate::sim::signals::logic::Logic::Wifi(w) if w.link_to_chat => Some(w.clone()),
                _ => None,
            })
        });
    built
        .or_else(|| world.get::<RuntimeWifi>(e).map(|w| w.0.clone()))
        .or_else(|| {
            let r = world.get::<crate::sim::ItemRef>(e)?;
            world
                .get_resource::<RadioLibrary>()?
                .0
                .get(&r.prefab)
                .cloned()
        })
}

/// Changes an item's chat-linked wifi (channel, presets).
pub(crate) fn edit_chat_wifi(
    world: &mut World,
    item: EntityId,
    edit: impl FnOnce(&mut crate::sim::signals::wifi::Wifi),
) -> bool {
    let Some(e) = entity_of(world, item) else {
        return false;
    };
    if let Some(mut parts) = world.get_mut::<crate::sim::signals::logic::LogicParts>(e)
        && let Some(w) = parts.0.iter_mut().find_map(|p| match &mut p.kind {
            crate::sim::signals::logic::Logic::Wifi(w) if w.link_to_chat => Some(w),
            _ => None,
        })
    {
        edit(w);
        return true;
    }
    let Some(mut w) = chat_wifi(world, e) else {
        return false;
    };
    edit(&mut w);
    world.entity_mut(e).insert(RuntimeWifi(w));
    true
}

/// The component that an item's chat-linked wifi is.
fn chat_wifi_component(world: &World, item: EntityId) -> Option<usize> {
    let e = entity_of(world, item)?;
    let parts = world.get::<crate::sim::signals::logic::LogicParts>(e);
    let slot = parts.and_then(|parts| {
        parts.0.iter().find(
            |p| matches!(&p.kind, crate::sim::signals::logic::Logic::Wifi(w) if w.link_to_chat),
        )
    });
    slot.map(|s| s.component)
}

/// What hides HUD parts while C uses a selected item (`turret-hud.md`
/// §2.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HudConditions {
    /// C's selected (primary) item.
    pub selected: Option<EntityId>,
    /// H: the selected item's controller is used by C and hides the HUD.
    pub hide_hud: bool,
    /// L: H and C is not using the item's connection panel.
    pub locked: bool,
    /// F: the selected item's controller used by C found a focus target.
    pub focus: bool,
    /// The focus target itself (`turret-hud.md` §1: T), when F.
    pub focus_target: Option<EntityId>,
}

fn speaker_of(world: &World, id: EntityId) -> Option<chat::Speaker> {
    let e = entity_of(world, id)?;
    let ch = world.get::<Character>(e)?;
    let has_inventory = world
        .get_resource::<crate::sim::inventory::Inventories>()
        .is_some_and(|i| i.character_inventory(id).is_some());
    Some(chat::Speaker {
        ear: ear_of(world, e)?,
        alive: ch.alive,
        has_inventory,
        impediment: impediment_of(world, id),
        radios: radios_of(world, id),
    })
}

fn blocked_between(world: &World, a: &chat::Ear, b: &chat::Ear) -> bool {
    let spaces = crate::sim::interaction::reach::Spaces::capture(world);
    let from = spaces.to_solver(a.pos, a.sub);
    let to = spaces.to_solver(b.pos, b.sub);
    crate::sim::interaction::reach::ray(world, from, to).is_some()
}

/// The read-only parts of a hearing check: both sides, the hulls near the
/// speaker and whether the visibility ray between them is blocked.
fn hearing_context(
    world: &World,
    speaker: EntityId,
    listener: Option<EntityId>,
) -> (
    Option<chat::Speaker>,
    Option<chat::Speaker>,
    Vec<Entity>,
    bool,
) {
    let s = speaker_of(world, speaker);
    let l = listener.and_then(|l| speaker_of(world, l));
    let near = s
        .as_ref()
        .and_then(|s| s.ear.hull)
        .map(|h| chat::connected_hulls(world, h))
        .unwrap_or_default();
    let blocked = match (&s, &l) {
        (Some(s), Some(l)) => blocked_between(world, &s.ear, &l.ear),
        _ => false,
    };
    (s, l, near, blocked)
}

/// `listener` can hear `speaker` (`chat.md` §3.4), without garbling draws.
pub(crate) fn hears(world: &World, listener: Entity, speaker: Entity) -> bool {
    let id = |e| world.get::<Character>(e).map(|c| c.id);
    let (Some(a), Some(b)) = (id(listener), id(speaker)) else {
        return false;
    };
    let (s, l, near, blocked) = hearing_context(world, b, Some(a));
    l.is_some_and(|l| {
        chat::can_hear(
            &l,
            s.as_ref(),
            a == b,
            &|_| near.clone(),
            &|| blocked,
            &mut || 0.5,
        )
    })
}

/// The text `listener` hears of `speaker`'s line (`chat.md` §3.3); the
/// garbling draws from the unsynced stream.
fn heard_by(
    world: &mut World,
    text: &str,
    kind: ChatKind,
    speaker: EntityId,
    listener: Option<EntityId>,
) -> String {
    let (s, l, near, blocked) = hearing_context(world, speaker, listener);
    let mut rng = world.resource_mut::<Unsynced>();
    chat::heard_text(
        text,
        kind,
        s.as_ref(),
        l.as_ref(),
        &|_| near.clone(),
        &|| blocked,
        &mut || abyssal_core::random::value(&mut rng.0),
    )
}

/// Queues a line for a character to speak: [`Simulation::speak`].
pub(crate) fn say(
    world: &mut World,
    speaker: Entity,
    text: &str,
    kind: Option<ChatKind>,
    delay: f32,
    identifier: Option<&str>,
    min_interval: f32,
) -> bool {
    let id = world.get::<GameId>(speaker).map(|g| g.0);
    // On a client only the server lets anybody speak.
    if text.is_empty()
        || crate::sim::net::is_client(world)
        || id.is_none_or(|id| impediment_of(world, id) >= 100.0)
    {
        return false;
    }
    let now = world.resource::<TickCount>().0 as f64 * STEP;
    let Some((text, delay)) = told_by_mods(world, speaker, text, delay, identifier) else {
        return false;
    };
    if world.get::<chat::Speech>(speaker).is_none() {
        world.entity_mut(speaker).insert(chat::Speech::default());
    }
    let Some(mut speech) = world.get_mut::<chat::Speech>(speaker) else {
        return false;
    };
    speech.push(
        chat::QueuedLine {
            text,
            kind,
            delay,
            identifier: identifier.map(str::to_owned),
        },
        f64::from(min_interval),
        now,
    )
}

/// What somebody says and after how long, once mods have had their say
/// (`lua-mods.md` §5). `None`: they say nothing.
fn told_by_mods(
    world: &mut World,
    speaker: Entity,
    text: &str,
    delay: f32,
    identifier: Option<&str>,
) -> Option<(String, f32)> {
    use crate::sim::scripting::{self, Arg};
    let patched = scripting::before(world, scripting::SPEAK, |_| {
        let this = Arg::Thing(crate::sim::effects::Target::Character(speaker));
        let args = vec![
            ("message", Arg::Text(text.to_owned())),
            ("messageType", Arg::Nil),
            ("delay", Arg::Number(f64::from(delay))),
            (
                "identifier",
                Arg::Text(identifier.unwrap_or_default().to_owned()),
            ),
        ];
        (this, args)
    });
    let (mut text, mut delay) = (text.to_owned(), delay);
    for (name, value) in patched.map_or(Some(Vec::new()), Result::ok)? {
        match (name, value) {
            ("message", Arg::Text(new)) => text = new,
            ("delay", Arg::Number(new)) => delay = new as f32,
            _ => {}
        }
    }
    Some((text, delay))
}

impl Simulation {
    /// What `listener` hears when a player lets `speaker` say `text`, over the radio or not
    /// (`chat.md` §3.3); `None` if it is too far away or has no radio.
    pub fn net_heard(
        &mut self,
        speaker: EntityId,
        listener: EntityId,
        text: &str,
        radio: bool,
    ) -> Option<String> {
        if speaker == listener {
            return Some(text.to_owned());
        }
        let kind = if radio {
            ChatKind::Radio
        } else {
            ChatKind::Default
        };
        let heard = heard_by(self.world_mut(), text, kind, speaker, Some(listener));
        (!heard.trim().is_empty()).then_some(heard)
    }

    /// Shows a line that came from the server.
    pub fn net_say(&mut self, sender: Option<EntityId>, name: &str, text: &str, kind: ChatKind) {
        let sender = sender.filter(|&c| entity_of(self.world(), c).is_some());
        let line = ChatMessage {
            sender_name: name.to_owned(),
            text: text.to_owned(),
            kind,
            sender: sender.map(ChatSender::Character),
            custom_color: None,
        };
        show_line(self.world_mut(), line);
        let mut state = self.world_mut().resource_mut::<CrewState>();
        if let Some(entity) = sender {
            state.chat.push(ChatEvent::Bubble {
                entity,
                item: false,
                text: text.to_owned(),
                color: kind.color(),
            });
        }
    }

    /// Sets the order prefabs (`Orders` content).
    pub fn set_order_prefabs(&mut self, prefabs: Arc<OrderPrefabs>) {
        self.world_mut().resource_mut::<CrewState>().prefabs = prefabs;
        self.give_saved_orders();
    }

    /// The order prefabs.
    pub fn order_prefabs(&self) -> Arc<OrderPrefabs> {
        self.world().resource::<CrewState>().prefabs.clone()
    }

    /// Adds a character to the crew (`crew-and-orders.md` §2.3). Refused
    /// for a missing, removed or dead character.
    pub fn add_to_crew(&mut self, id: EntityId) -> bool {
        let Some(e) = entity_of(self.world(), id) else {
            tracing::error!("cannot add character {} to the crew: not found", id.0);
            return false;
        };
        let ok = self
            .world()
            .get::<Character>(e)
            .is_some_and(|c| c.alive && !c.removed);
        if !ok {
            tracing::error!("cannot add a dead or removed character to the crew");
            return false;
        }
        if self.world().get::<Info>(e).is_none() {
            tracing::error!("character {} joins the crew without an info", id.0);
        }
        {
            let mut ent = self.world_mut().entity_mut(e);
            if !ent.contains::<CrewListIndex>() {
                ent.insert(CrewListIndex(-1));
            }
            if !ent.contains::<CurrentOrders>() {
                ent.insert(CurrentOrders::default());
            }
            if !ent.contains::<chat::Speech>() {
                ent.insert(chat::Speech::default());
            }
        }
        let mut state = self.world_mut().resource_mut::<CrewState>();
        if !state.members.contains(&id) {
            state.members.push(id);
        }
        if !state.infos.contains(&id) {
            state.infos.push(id);
        }
        state.events.push(CrewEvent::Added(id));
        // AI hook: a human AI's idle objective takes the job's idle
        // behaviour (`ai-human.md` §13.1); the controller reads it when it
        // is created (`ai::Controller::new`).
        true
    }

    /// Removes a character from the crew (§4.8 `RemoveCharacter`).
    pub fn remove_from_crew(&mut self, id: EntityId, remove_info: bool, reset_index: bool) {
        if reset_index && let Some(e) = entity_of(self.world(), id) {
            self.world_mut()
                .entity_mut(e)
                .insert(CrewListIndex(i32::MAX));
        }
        let mut state = self.world_mut().resource_mut::<CrewState>();
        state.members.retain(|m| *m != id);
        if remove_info {
            state.infos.retain(|m| *m != id);
        }
        state.events.push(CrewEvent::Removed {
            character: id,
            row: remove_info,
        });
    }

    /// Somebody of the crew has this id, alive or dead; not another who got
    /// the id of a crew member that is gone.
    pub fn in_crew_records(&self, id: EntityId) -> bool {
        self.world()
            .get_resource::<CrewState>()
            .is_some_and(|c| c.infos.contains(&id))
    }

    /// The live crew characters in order of adding.
    pub fn crew_members(&self) -> Vec<EntityId> {
        self.world().resource::<CrewState>().members.clone()
    }

    /// The test-mode crew at round start (`crew-and-orders.md` §2.2, crew
    /// init): spawned by [`Simulation::spawn_test_crew`], each added to the
    /// crew, the first one controlled.
    pub fn init_test_crew(
        &mut self,
        characters: &CharacterPrefabs,
        main_sub: usize,
    ) -> Vec<EntityId> {
        let crew = self.spawn_test_crew(characters, main_sub);
        for &id in &crew {
            self.add_to_crew(id);
        }
        if let Some(&first) = crew.first() {
            self.set_controlled(Some(first));
        }
        crew
    }

    /// The console's `spawn human` (§2.2): a human of C's team (team 1
    /// without C) that joins the crew; control does not change.
    pub fn spawn_crew_human(
        &mut self,
        characters: &CharacterPrefabs,
        position: [f32; 2],
    ) -> Result<EntityId, crate::sim::characters::SpawnError> {
        let id = self.spawn_human(characters, position)?;
        let team = self
            .controlled()
            .and_then(|c| entity_of(self.world(), c))
            .map(|e| team_of(self.world(), e))
            .filter(|t| *t != Team::None)
            .unwrap_or(Team::Team1);
        if let Some(e) = entity_of(self.world(), id)
            && let Some(mut info) = self.world_mut().get_mut::<Info>(e)
        {
            info.0.team = team;
        }
        self.add_to_crew(id);
        Ok(id)
    }

    /// The controlled character (`C`).
    pub fn controlled(&self) -> Option<EntityId> {
        self.world().resource::<CrewState>().controlled
    }

    /// Changes `C` (§5.4). The old character keeps its state; AI hook: its
    /// AI controller is reset and takes over (§5.3 step 1, `ai-human.md`
    /// §11.8); the new one's AI stops while it is controlled.
    pub fn set_controlled(&mut self, id: Option<EntityId>) {
        let old = {
            let mut state = self.world_mut().resource_mut::<CrewState>();
            if state.controlled == id {
                return;
            }
            let old = state.controlled;
            state.controlled = id;
            state.events.push(CrewEvent::Controlled(id));
            old
        };
        {
            if let Some(old) = old
                && let Some(e) = entity_of(self.world(), old)
                && self.world().contains_resource::<crate::sim::ai::HumanAis>()
            {
                crate::sim::ai::controller::controller_reset(self.world_mut(), e);
            }
        }
    }

    /// Is character switching allowed?
    pub fn crew_switch_allowed(&self) -> bool {
        self.world().resource::<CrewState>().allow_switch
    }

    /// Turns character switching on or off.
    pub fn set_crew_switch_allowed(&mut self, allowed: bool) {
        self.world_mut().resource_mut::<CrewState>().allow_switch = allowed;
    }

    /// What the crew list shows of a character.
    pub fn member_state(&self, id: EntityId) -> Option<MemberState> {
        let world = self.world();
        let e = entity_of(world, id)?;
        let ch = world.get::<Character>(e)?;
        let rd = world.get::<Ragdoll>(e);
        let info = world.get::<Info>(e).map(|i| &i.0);
        Some(MemberState {
            name: info
                .map(|i| i.display_name().to_owned())
                .unwrap_or_default(),
            job: info.and_then(|i| i.job.as_ref().map(|j| j.identifier().to_owned())),
            team: team_of(world, e),
            alive: ch.alive,
            incapacitated: ch.incapacitated,
            removed: ch.removed,
            hull: rd
                .and_then(|r| r.hull)
                .and_then(|h| world.get::<GameId>(h))
                .map(|g| g.0),
            sub: rd.and_then(|r| r.sub),
            list_index: world.get::<CrewListIndex>(e).map_or(-1, |i| i.0),
            speech_impediment: impediment_of(world, id),
        })
    }

    /// Sets a character's crew list index (§4.7 renumbering).
    pub fn set_crew_list_index(&mut self, id: EntityId, index: i32) {
        if let Some(e) = entity_of(self.world(), id) {
            self.world_mut().entity_mut(e).insert(CrewListIndex(index));
        }
    }

    /// A character's current orders, highest priority first.
    pub fn character_orders(&self, id: EntityId) -> Vec<Order> {
        entity_of(self.world(), id)
            .and_then(|e| self.world().get::<CurrentOrders>(e))
            .map(|o| o.0.clone())
            .unwrap_or_default()
    }

    /// The crew-wide active orders.
    pub fn active_orders(&self) -> Vec<ActiveOrder> {
        self.world().resource::<CrewState>().active.clone()
    }

    /// Can `listener` hear `speaker` (`chat.md` §3.4)?
    pub fn can_hear(&mut self, listener: EntityId, speaker: EntityId) -> bool {
        let (s, l, near, blocked) = hearing_context(self.world(), speaker, Some(listener));
        let Some(l) = l else {
            return false;
        };
        let mut rng = self.world_mut().resource_mut::<Unsynced>();
        chat::can_hear(
            &l,
            s.as_ref(),
            listener == speaker,
            &|_| near.clone(),
            &|| blocked,
            &mut || abyssal_core::random::value(&mut rng.0),
        )
    }

    /// The HUD hiding conditions of a controlled character (`turret-hud.md`
    /// §2.1). Connection panels have no interface yet, so L = H (hook).
    pub fn hud_conditions(&self, c: EntityId) -> HudConditions {
        let world = self.world();
        let Some(ce) = entity_of(world, c) else {
            return HudConditions::default();
        };
        let Some(item) = world
            .get::<crate::sim::interaction::Interactor>(ce)
            .and_then(|i| i.selected)
        else {
            return HudConditions::default();
        };
        let mut out = HudConditions {
            selected: world.get::<GameId>(item).map(|g| g.0),
            ..HudConditions::default()
        };
        if let Some(ii) = world.get::<crate::sim::interaction::data::ItemInteract>(item) {
            for c in ii.controllers.iter().filter(|c| c.user == Some(ce)) {
                let hide = ii
                    .components
                    .get(c.component)
                    .and_then(|k| k.controller.as_ref())
                    .is_some_and(|d| d.hide_hud);
                out.hide_hud |= hide;
                out.focus |= c.focus_target.is_some();
                if out.focus_target.is_none() {
                    out.focus_target = c
                        .focus_target
                        .and_then(|t| world.get::<GameId>(t))
                        .map(|g| g.0);
                }
            }
        }
        // L: H and C is not using the item's connection panel
        // (`turret-hud.md` §2, `wiring.md` §4).
        let using_panel = world
            .get::<crate::sim::wiring::PanelState>(item)
            .is_some_and(|p| p.user == Some(ce));
        out.locked = out.hide_hud && !using_panel;
        out
    }

    /// The character's radio for the channel panel (`chat.md` §9): the
    /// transmitting chat-linked radio, jamming ignored.
    pub fn chat_radio(&self, character: EntityId) -> Option<chat::Radio> {
        radios_of(self.world(), character).into_iter().next()
    }

    /// Sets a radio item's channel (clamped 0…10000, SG §11.1).
    pub fn set_radio_channel(&mut self, item: EntityId, channel: i32) -> bool {
        let world = self.world_mut();
        let set = edit_chat_wifi(world, item, |w| w.channel = channel.clamp(0, 10_000));
        if set && let Some(component) = chat_wifi_component(world, item) {
            crate::sim::net::properties::note_property(world, item, Some(component), "Channel");
        }
        set
    }

    /// Stores a channel in a radio item's preset `index` (0–9).
    pub fn set_radio_preset(&mut self, item: EntityId, index: usize, channel: i32) -> bool {
        edit_chat_wifi(self.world_mut(), item, |w| {
            if let Some(m) = w.channel_memory.get_mut(index) {
                *m = channel.clamp(0, 10_000);
            }
        })
    }

    /// Can the character use a radio (an equipped chat-linked radio that
    /// can transmit)?
    pub fn can_use_radio(&self, character: EntityId) -> bool {
        radios_of(self.world(), character)
            .first()
            .is_some_and(|r| !r.jammed)
    }

    /// Queues a line for a character to speak (`chat.md` §4.2). Ignored
    /// for empty text and a speaker with speech impediment ≥ 100.
    pub fn speak(
        &mut self,
        speaker: EntityId,
        text: &str,
        kind: Option<ChatKind>,
        delay: f32,
        identifier: Option<&str>,
        min_interval: f32,
    ) -> bool {
        let Some(e) = entity_of(self.world(), speaker) else {
            return false;
        };
        let world = self.world_mut();
        say(world, e, text, kind, delay, identifier, min_interval)
    }

    /// Makes a living character say a line whatever it is doing
    /// (`status-effects.md` §11.6): on the radio only when asked to and
    /// when it has one.
    pub fn force_say(
        &mut self,
        speaker: EntityId,
        text: &str,
        radio: bool,
        even_if_mute: bool,
    ) -> bool {
        let world = self.world();
        let mute = impediment_of(world, speaker) >= 100.0 && !even_if_mute;
        let told = crate::sim::net::is_client(world);
        let living = entity_of(world, speaker)
            .filter(|&e| world.get::<Character>(e).is_some_and(|c| c.alive));
        let Some(e) = living.filter(|_| !text.is_empty() && !mute && !told) else {
            return false;
        };
        let kind = if radio && self.can_use_radio(speaker) {
            ChatKind::Radio
        } else {
            ChatKind::Default
        };
        let now = self.world().resource::<TickCount>().0 as f64 * STEP;
        let mut speaker = self.world_mut().entity_mut(e);
        if !speaker.contains::<chat::Speech>() {
            speaker.insert(chat::Speech::default());
        }
        let line = chat::QueuedLine {
            text: text.to_owned(),
            kind: Some(kind),
            delay: 0.0,
            identifier: None,
        };
        speaker
            .get_mut::<chat::Speech>()
            .is_some_and(|mut s| s.push(line, 0.0, now))
    }

    /// The player sends a typed line (`chat.md` §4.1 step 3): `message`
    /// without prefix, `typed` the full text (bubble), `radio` = the line
    /// wants the radio. Not garbled, not queued; also while C is
    /// unconscious, dead or mute.
    pub fn send_player_chat(&mut self, message: &str, typed: &str, radio: bool) {
        if crate::sim::net::actions::asks(self.world()) {
            // The server passes it on to everybody, also back to this player.
            let said = crate::sim::net::NetAction::Say {
                text: message.to_owned(),
                radio,
            };
            crate::sim::net::actions::note(self.world_mut(), said);
            return;
        }
        let Some(c) = self.controlled() else {
            return;
        };
        let radio_item = radios_of(self.world(), c)
            .into_iter()
            .next()
            .filter(|r| !r.jammed);
        let kind = if radio && radio_item.is_some() {
            ChatKind::Radio
        } else {
            ChatKind::Default
        };
        let name = name_of(self.world(), c);
        if let Some(e) = entity_of(self.world(), c) {
            let mut e = self.world_mut().entity_mut(e);
            if !e.contains::<chat::Speech>() {
                e.insert(chat::Speech::default());
            }
            if let Some(mut speech) = e.get_mut::<chat::Speech>() {
                speech.text_chat_volume = 1.0;
            }
        }
        if !message.is_empty() {
            let line = ChatMessage {
                sender_name: name,
                text: message.to_owned(),
                kind,
                sender: Some(ChatSender::Character(c)),
                custom_color: None,
            };
            show_line(self.world_mut(), line);
        }
        let mut state = self.world_mut().resource_mut::<CrewState>();
        state.chat.push(ChatEvent::Bubble {
            entity: c,
            item: false,
            text: typed.to_owned(),
            color: kind.color(),
        });
        if kind == ChatKind::Radio
            && let Some(r) = radio_item
        {
            state.chat.push(ChatEvent::Transmit {
                radio: r.item,
                text: message.to_owned(),
            });
        }
    }

    /// Chat events since the last call.
    pub fn take_chat_events(&mut self) -> Vec<ChatEvent> {
        std::mem::take(&mut self.world_mut().resource_mut::<CrewState>().chat)
    }

    /// Crew events since the last call.
    pub fn take_crew_events(&mut self) -> Vec<CrewEvent> {
        std::mem::take(&mut self.world_mut().resource_mut::<CrewState>().events)
    }

    /// The manual priority a new order would get from the UI (§9.2).
    pub fn new_order_priority(&self, recipient: Option<EntityId>, order: &Order) -> i32 {
        match recipient {
            Some(r) => orders::new_manual_priority(&self.character_orders(r), &order.prefab),
            None => orders::HIGHEST_MANUAL_PRIORITY,
        }
    }

    /// Quick assignment (§9.3, `ai-human.md` §12.6): the crew member the
    /// order goes to when the player does not pick one; the giver when
    /// nobody can hear it.
    pub fn quick_assign(&mut self, order: &Order, giver: EntityId) -> EntityId {
        let members = self.crew_members();
        let giver_sub = self.member_state(giver).and_then(|m| m.sub);
        let target = order.target_entity();
        let operate = order.prefab.category == Some(OrderCategory::Operate);
        // An operator already using the target item who can hear wins.
        if operate && let Some(t) = target {
            for &m in &members {
                if m != giver
                    && self.interaction(m).and_then(|v| v.selected) == Some(t)
                    && self.can_hear(m, giver)
                {
                    return m;
                }
            }
        }
        let mut candidates = Vec::new();
        for &m in &members {
            if m == giver && order.identifier() == "follow" {
                continue;
            }
            if m == giver {
                continue;
            }
            let Some(state) = self.member_state(m) else {
                continue;
            };
            let giver_team = self.member_state(giver).map(|g| g.team);
            if giver_team.is_some_and(|t| t != state.team) {
                continue;
            }
            let list = self.character_orders(m);
            let job = state.job.clone().unwrap_or_default();
            let has = |jobs: &[String]| jobs.iter().any(|j| j.eq_ignore_ascii_case(&job));
            let skill = order
                .prefab
                .appropriate_skill
                .as_deref()
                .map_or(0.0, |s| self.skill_level(m, s));
            let can_hear = self.can_hear(m, giver);
            candidates.push(orders::Candidate {
                id: m,
                on_giver_sub: giver_sub.is_some() && state.sub == giver_sub,
                operating_target: operate
                    && target.is_some()
                    && list.iter().any(|o| {
                        o.identifier() == order.identifier() && o.target_entity() == target
                    }),
                appropriate_job: has(&order.prefab.appropriate_jobs),
                has_order: list.iter().any(|o| o.identifier() == order.identifier()),
                preferred_job: has(&order.prefab.preferred_jobs),
                bot: Some(m) != self.controlled(),
                objective_priority: self.ai_objective(m).map_or(0.0, |o| o.priority),
                skill,
                can_hear,
            });
        }
        orders::quick_assign(&candidates).unwrap_or(giver)
    }

    /// What the crew is told about an item (`inventory-hud.md` §5.6):
    /// `true` = leave it alone, `false` = take it apart.
    pub fn item_mark(&self, id: EntityId) -> Option<bool> {
        let state = self.world().get_resource::<CrewState>()?;
        if state.ignored.contains(&OrderTarget::Entity(id)) {
            return Some(true);
        }
        state.deconstruct.contains(&id).then_some(false)
    }

    /// What the icon of an order is drawn at (`character-hud.md` §11.3):
    /// the periscope of an ordered turret, else the target.
    pub fn order_icon_target(&self, order: &Order) -> Option<EntityId> {
        let target = order.target_entity()?;
        let world = self.world();
        let controller = || {
            let e = entity_of(world, target)?;
            let tags = &order.prefab.controller_tags;
            let c = crate::sim::ai::objectives::operate::find_controller(world, e, tags)?;
            Some(world.get::<GameId>(c)?.0)
        };
        let used = order.prefab.use_controller.then(controller).flatten();
        Some(used.unwrap_or(target))
    }

    /// Issues an order (`crew-and-orders.md` §9.1). Crew-wide orders take
    /// no recipient; targeted orders without one do nothing. `text` is the
    /// chat line the giver speaks (composed by the client from the game
    /// texts; empty = nothing is spoken). Returns whether the order took
    /// effect.
    pub fn issue_order(
        &mut self,
        recipient: Option<EntityId>,
        order: Order,
        text: &str,
        is_new: bool,
    ) -> bool {
        if crate::sim::net::actions::asks(self.world()) {
            // The server gives it, and says so to everybody who hears it.
            let wish = crate::sim::net::NetAction::Order {
                recipient,
                order,
                is_new,
            };
            crate::sim::net::actions::note(self.world_mut(), wish);
            return true;
        }
        let giver = order.giver;
        if order.prefab.target_all_characters {
            let applied = self.apply_crew_wide(order);
            if let Some(g) = giver
                && applied
            {
                self.speak(g, text, Some(ChatKind::Order), 0.0, None, 0.0);
            }
            return applied;
        }
        let Some(r) = recipient else {
            return false;
        };
        let applied = self.set_character_order(r, order, false);
        if let Some(g) = giver
            && !text.is_empty()
        {
            self.speak(g, text, None, 0.0, None, 0.0);
        }
        let _ = is_new;
        applied
    }

    /// An order that came over the network takes effect, without a word (`net-orders.md` §3, §4).
    pub fn net_order(&mut self, recipient: Option<EntityId>, order: Order) -> bool {
        if order.prefab.target_all_characters {
            return self.apply_crew_wide(order);
        }
        recipient.is_some_and(|r| self.set_character_order(r, order, false))
    }

    /// Crew-wide orders (§9.1): reports become active orders on a hull;
    /// ignore and deconstruct marks update the flags.
    fn apply_crew_wide(&mut self, order: Order) -> bool {
        let id = order.identifier().to_owned();
        let linked = |_a: EntityId, _b: EntityId| false;
        if order.prefab.is_report() {
            let hull = match &order.target {
                OrderTarget::Entity(h) => Some(*h),
                _ => order
                    .giver
                    .and_then(|g| self.member_state(g))
                    .and_then(|m| m.hull),
            };
            let Some(hull) = hull else {
                return false;
            };
            let fade = order.prefab.fade_out_time;
            let mut o = order;
            o.target = OrderTarget::Entity(hull);
            let mut state = self.world_mut().resource_mut::<CrewState>();
            let ok = orders::add_active(&mut state.active, o, Some(fade), &linked);
            // AI hook: the report goes to the AI's problem reporting
            // (`ai-human.md` §5.4) so bots react.
            if let Some(h) = entity_of(self.world(), hull)
                && self.ai_takes_orders()
            {
                crate::sim::ai::controller::player_report(self.world_mut(), &id, h);
            }
            return ok;
        }
        let Some(target) = order.target_entity() else {
            return false;
        };
        let mut state = self.world_mut().resource_mut::<CrewState>();
        match id.as_str() {
            "deconstructthis" => {
                if !state.deconstruct.contains(&target) {
                    state.deconstruct.push(target);
                }
                true
            }
            "dontdeconstructthis" => {
                state.deconstruct.retain(|d| *d != target);
                true
            }
            "ignorethis" | "unignorethis" => {
                let t = order.target.clone();
                if id == "ignorethis" {
                    if !state.ignored.contains(&t) {
                        state.ignored.push(t);
                    }
                } else {
                    state.ignored.retain(|i| *i != t);
                }
                orders::add_active(&mut state.active, order, None, &linked)
            }
            _ => orders::add_active(&mut state.active, order, None, &linked),
        }
    }

    /// The recipient's set order (`ai-human.md` §12.6 steps 1–6).
    /// `forced` skips the hearing check.
    pub fn set_character_order(&mut self, recipient: EntityId, order: Order, forced: bool) -> bool {
        // Step 1: the recipient must hear the giver.
        if !forced
            && let Some(g) = order.giver
            && !self.can_hear(recipient, g)
        {
            tracing::debug!(
                "order {} ignored: cannot hear the giver",
                order.identifier()
            );
            return false;
        }
        // Step 2: option validity.
        let connects = self.level_route().is_some_and(|r| r.connection);
        if !orders::option_valid(&order.prefab, &order.option, connects) {
            tracing::debug!("order {} ignored: invalid option", order.identifier());
            return false;
        }
        let Some(e) = entity_of(self.world(), recipient) else {
            return false;
        };
        // Step 3: auto-dismiss.
        if order.prefab.category == Some(OrderCategory::Operate)
            && let Some(target) = order.target_entity()
        {
            let team = team_of(self.world(), e);
            // Everybody of the team with orders, also crews that are not
            // the player's.
            let world = self.world();
            let all: Vec<EntityId> = world
                .resource::<crate::sim::EntityOrder>()
                .characters
                .iter()
                .filter(|&&c| world.get::<CurrentOrders>(c).is_some())
                .filter_map(|&c| world.get::<Character>(c).map(|c| c.id))
                .collect();
            for m in all {
                if m == recipient {
                    continue;
                }
                let Some(me) = entity_of(self.world(), m) else {
                    continue;
                };
                if team_of(self.world(), me) != team {
                    continue;
                }
                let list = self.character_orders(m);
                if let Some(o) = list.iter().find(|o| {
                    o.prefab.auto_dismiss
                        && o.identifier() == order.identifier()
                        && o.target_entity() == Some(target)
                }) && let Some(dismissal) = self.dismissal_of(o)
                {
                    self.apply_order(m, &dismissal);
                    if self.ai_takes_orders() {
                        crate::sim::ai::controller::set_order(self.world_mut(), me, &dismissal);
                    }
                }
            }
        }
        if orders::is_movement(&order.prefab) {
            let list = self.character_orders(recipient);
            if let Some(o) = list
                .iter()
                .find(|o| orders::is_movement(&o.prefab) && o.identifier() != order.identifier())
                && o.prefab.auto_dismiss
                && let Some(dismissal) = self.dismissal_of(o)
            {
                self.apply_order(recipient, &dismissal);
            }
        }
        // Steps 4–5.
        self.apply_order(recipient, &order);
        // Step 6: the giver remembers whom it ordered; its talents answer.
        if !order.is_dismissal() {
            crate::sim::talents::order_given(self.world_mut(), order.giver, e);
        }
        // AI hook (step 7): the bot's objective manager sets the order
        // (`ai-human.md` §11.9); its reply line comes from there.
        if self.ai_takes_orders() {
            crate::sim::ai::controller::set_order(self.world_mut(), e, &order);
        }
        true
    }

    /// Whether bots are controlled here: a client only shows what the server's bots do.
    fn ai_takes_orders(&self) -> bool {
        let world = self.world();
        world.contains_resource::<crate::sim::ai::HumanAis>() && !crate::sim::net::is_client(world)
    }

    /// Takes every order from a character.
    pub fn clear_orders(&mut self, character: EntityId) {
        for o in self.character_orders(character) {
            if let Some(dismissal) = self.dismissal_of(&o) {
                self.set_character_order(character, dismissal, true);
            }
        }
    }

    fn dismissal_of(&self, order: &Order) -> Option<Order> {
        let prefab = self.order_prefabs().dismissal()?.clone();
        Some(Order {
            prefab,
            option: order.dismissal_option(),
            manual_priority: order.manual_priority,
            giver: order.giver,
            target: OrderTarget::None,
        })
    }

    fn apply_order(&mut self, character: EntityId, order: &Order) {
        let Some(e) = entity_of(self.world(), character) else {
            return;
        };
        let mut list = self
            .world()
            .get::<CurrentOrders>(e)
            .map(|o| o.0.clone())
            .unwrap_or_default();
        orders::apply_to_list(&mut list, order);
        self.world_mut().entity_mut(e).insert(CurrentOrders(list));
        self.world_mut()
            .resource_mut::<CrewState>()
            .events
            .push(CrewEvent::OrdersChanged {
                character,
                incoming: Some(order.clone()),
            });
    }
}

/// Self-dismissal of an order whose objective was abandoned or completed
/// (`ai-human.md` §11.9, single player: through the character, without
/// speech).
pub(crate) fn self_dismiss(world: &mut World, e: Entity, order: &Order) {
    let Some(prefab) = world.resource::<CrewState>().prefabs.dismissal().cloned() else {
        return;
    };
    let dismissal = Order {
        prefab,
        option: order.dismissal_option(),
        manual_priority: order.manual_priority,
        giver: order.giver,
        target: OrderTarget::None,
    };
    let Some(character) = world.get::<Character>(e).map(|c| c.id) else {
        return;
    };
    let mut list = world
        .get::<CurrentOrders>(e)
        .map(|o| o.0.clone())
        .unwrap_or_default();
    orders::apply_to_list(&mut list, &dismissal);
    world.entity_mut(e).insert(CurrentOrders(list));
    world
        .resource_mut::<CrewState>()
        .events
        .push(CrewEvent::OrdersChanged {
            character,
            incoming: Some(dismissal),
        });
}
