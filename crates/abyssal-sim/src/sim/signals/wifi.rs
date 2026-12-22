// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wireless transmission between wifi components.
//! Rules: `docs/specs/signals.md` §11.
//!
//! Not modelled yet: teams other than "none" (no team data on loaded
//! submarines), jamming (status effects), required contained items, and
//! the chat link (radio chat lines, chat entering wifi, cooldowns).

use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Entity, World};

use super::logic::{Logic, LogicParts};
use super::text::{parse_float, parse_int};
use super::{Signal, SignalBus, send_named};
use crate::sim::power::PowerNet;
use crate::sim::power::math::{nmax, parse_serialized_f32};
use crate::sim::water::SubFrames;

// Matches original behaviour: wifi limits (signals.md §16).
const DEFAULT_RANGE: f32 = 20_000.0;
const MAX_CHANNEL: i32 = 10_000;
const CHANNEL_MEMORY: usize = 10;

/// A wifi component's state (§11.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Wifi {
    /// `TeamID` as written (`None` by default).
    pub team: String,
    /// `Range` (px, as a sender).
    pub range: f32,
    /// `Channel`.
    pub channel: i32,
    /// `AllowCrossTeamCommunication`.
    pub allow_cross_team: bool,
    /// `LinkToChat`.
    pub link_to_chat: bool,
    /// `MinChatMessageInterval` (s).
    pub min_chat_interval: f32,
    /// `DiscardDuplicateChatMessages`.
    pub discard_duplicates: bool,
    /// `channelmemory`.
    pub channel_memory: [i32; CHANNEL_MEMORY],
    /// Jam timer (s).
    pub jam_timer: f32,
}

impl Default for Wifi {
    fn default() -> Self {
        Self {
            team: "None".into(),
            range: DEFAULT_RANGE,
            channel: 0,
            allow_cross_team: false,
            link_to_chat: false,
            min_chat_interval: 1.0,
            discard_duplicates: false,
            channel_memory: std::array::from_fn(|i| i as i32),
            jam_timer: 0.0,
        }
    }
}

impl Wifi {
    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        let b = || parse_serialized_bool(value);
        match name {
            "teamid" => self.team = value.trim().to_owned(),
            "range" => {
                if let Some(v) = parse_serialized_f32(value) {
                    self.range = nmax(v, 0.0);
                }
            }
            "channel" => {
                if let Ok(v) = abyssal_xml::values::parse_i32(value) {
                    self.channel = v.clamp(0, MAX_CHANNEL);
                }
            }
            "allowcrossteamcommunication" => self.allow_cross_team = b(),
            "linktochat" => self.link_to_chat = b(),
            "minchatmessageinterval" => {
                if let Some(v) = parse_serialized_f32(value) {
                    self.min_chat_interval = v;
                }
            }
            "discardduplicatechatmessages" => self.discard_duplicates = b(),
            "channelmemory" => {
                let values: Vec<i32> = value
                    .split(',')
                    .map(|v| v.trim().parse::<i32>().unwrap_or(0))
                    .collect();
                if values.len() != CHANNEL_MEMORY {
                    tracing::warn!(
                        count = values.len(),
                        "wifi channel memory with the wrong length, resized to 10"
                    );
                }
                let mut memory = [0; CHANNEL_MEMORY];
                for (m, v) in memory.iter_mut().zip(values) {
                    *m = v;
                }
                self.channel_memory = if memory.iter().all(|&v| v == 0) {
                    std::array::from_fn(|i| i as i32)
                } else {
                    memory
                };
            }
            _ => {}
        }
    }
}

fn wifi_of(world: &World, entity: Entity, index: usize) -> Option<Wifi> {
    match &world.get::<LogicParts>(entity)?.0.get(index)?.kind {
        Logic::Wifi(w) => Some(w.clone()),
        _ => None,
    }
}

/// World position of power-net item `item`.
fn world_position(world: &World, item: usize) -> [f32; 2] {
    let net = world.resource::<PowerNet>();
    let Some(i) = net.items().get(item) else {
        return [0.0; 2];
    };
    let origin = world
        .resource::<SubFrames>()
        .world
        .get(i.sub)
        .copied()
        .unwrap_or([0.0; 2]);
    [origin[0] + i.position[0], origin[1] + i.position[1]]
}

/// A signal into a wifi component's connection `name` (§11.4, §11.6).
pub(crate) fn receive(
    world: &mut World,
    item: usize,
    entity: Entity,
    index: usize,
    name: &str,
    signal: &Signal,
) {
    match name {
        "signal_in" => transmit(world, item, entity, index, signal),
        "set_channel" | "set_range" => {
            let Some(mut parts) = world.get_mut::<LogicParts>(entity) else {
                return;
            };
            let Some(Logic::Wifi(w)) = parts.0.get_mut(index).map(|s| &mut s.kind) else {
                return;
            };
            if name == "set_channel" {
                if let Some(v) = parse_int(&signal.value) {
                    w.channel = v.clamp(0, MAX_CHANNEL);
                }
            } else if let Some(v) = parse_float(&signal.value) {
                w.range = nmax(v, 0.0);
            }
        }
        _ => {}
    }
}

/// §11.3–§11.4: transmission of a signal received on `signal_in`.
fn transmit(world: &mut World, item: usize, entity: Entity, index: usize, signal: &Signal) {
    let Some(sender) = wifi_of(world, entity, index) else {
        return;
    };
    let from = world_position(world, item);
    let receivers = world.resource::<SignalBus>().wifi.clone();
    for (w_entity, w_index, w_item) in receivers {
        if w_entity == entity && w_index == index {
            continue;
        }
        let Some(w) = wifi_of(world, w_entity, w_index) else {
            continue;
        };
        let (w_in, w_out) = {
            let net = world.resource::<PowerNet>();
            (
                net.item_connection_named(w_item, "signal_in"),
                net.item_connection_named(w_item, "signal_out"),
            )
        };
        let out_connected = w_out.is_some_and(|c| world.resource::<PowerNet>().has_wires(c));
        let same_team = w.team.eq_ignore_ascii_case(&sender.team);
        if w.channel != sender.channel
            || !(same_team || w.allow_cross_team)
            || w.jam_timer > 0.0
            || !(w.link_to_chat || out_connected)
        {
            continue;
        }
        let to = world_position(world, w_item);
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let d2 = dx * dx + dy * dy;
        if d2 > sender.range * sender.range {
            continue;
        }
        let distance = d2.sqrt();
        let strength = signal.strength * (1.0 - distance / w.range).clamp(0.0, 1.0);
        let mut relayed = signal.clone();
        relayed.step = signal.step + 1;
        relayed.power = 0.0;
        relayed.strength = strength;
        if w_out.is_some() {
            if let Some(source) = signal.source
                && let Some(w_in) = w_in
            {
                let mut bus = world.resource_mut::<SignalBus>();
                if bus.trail(source).contains(&w_in) {
                    continue;
                }
                bus.trail_mut(source).push(w_in);
            }
            send_named(world, w_item, "signal_out", relayed);
        }
        if let Some(source) = signal.source {
            let mut bus = world.resource_mut::<SignalBus>();
            let branch = bus.trail(w_item).to_vec();
            for c in branch {
                if !bus.trail(source).contains(&c) {
                    bus.trail_mut(source).push(c);
                }
            }
        }
        // Chat lines (step 6) need the chat system.
    }
}

/// The wifi components a wifi component (`item` in the power net) can talk
/// to now, whether or not anything hangs on their outputs
/// (`engine-steering.md` §11); none for other items.
pub(crate) fn partners(world: &World, item: usize) -> Vec<usize> {
    let net = world.resource::<PowerNet>();
    let (Some(entity), Some(bus)) = (
        net.items().get(item).map(|i| i.entity),
        world.get_resource::<SignalBus>(),
    ) else {
        return Vec::new();
    };
    let own = bus.wifi.iter().find(|w| w.0 == entity);
    let Some(me) = own.and_then(|&(e, i, _)| wifi_of(world, e, i)) else {
        return Vec::new();
    };
    if me.jam_timer > 0.0 {
        return Vec::new();
    }
    let from = world_position(world, item);
    bus.wifi
        .iter()
        .filter(|w| w.0 != entity)
        .filter(|&&(e, i, other)| {
            let to = world_position(world, other);
            let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
            wifi_of(world, e, i).is_some_and(|w| {
                w.channel == me.channel
                    && (w.allow_cross_team || w.team.eq_ignore_ascii_case(&me.team))
                    && w.jam_timer <= 0.0
                    && dx * dx + dy * dy <= me.range * me.range
            })
        })
        .map(|w| w.2)
        .collect()
}

/// The wifi update: counts the chat cooldown and jam timer down; without
/// chat it has nothing to do and deactivates.
pub(crate) fn update(world: &mut World, entity: Entity, index: usize) {
    if let Some(mut parts) = world.get_mut::<LogicParts>(entity)
        && let Some(slot) = parts.0.get_mut(index)
    {
        slot.active = false;
    }
}
