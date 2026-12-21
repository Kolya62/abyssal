// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign state of one running round and its per-tick session
//! update: round duration, NPC damage and thefts turned into reputation,
//! the crew-dead timer, the available transition with its automatic
//! triggers, and the end-round button.
//!
//! Rules: `docs/specs/round-flow.md` §7.2–§7.8; `docs/specs/reputation.md`
//! §4.1, §4.3, §6.

use std::collections::{HashMap, HashSet};

use abyssal_content::jobs::Team;
use abyssal_sim::sim::campaign::CampaignEvent;
use abyssal_sim::{EntityId, EntityKind};
use abyssal_xml::RawElement;

use super::reputation::{self, Change};
use super::summary::RoundSummary;
use super::transition::{
    self, Available, ButtonFacts, ExitInput, ExitPoint, LoadedLevel, SubFacts, TransitionKind,
    WorldRect,
};
use crate::round::{RoundContent, RoundView};

// Matches original behaviour: the crew-dead timer (round-flow §7.8).
/// Seconds between "no crew alive" and game over.
pub const CREW_DEAD_DELAY: f32 = 5.0;

/// How the item came into the round (`reputation.md` §4.3 flags).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemOrigin {
    /// Taking it is not stealing.
    pub allow_stealing: bool,
    /// Outpost module index (−1 outside modules).
    pub module_index: i32,
    /// Original container index (−1 when unknown).
    pub container_index: i32,
}

/// Something the client shows (floating messages, `reputation.md` §5).
#[derive(Debug, Clone, PartialEq)]
pub enum RoundNotice {
    /// A reputation change with a non-zero integer change.
    Reputation(Change),
    /// A crew member's skill reached a new integer level
    /// (`character-info.md` §4.6 step 6).
    Skill {
        /// The character.
        character: EntityId,
        /// Skill identifier.
        skill: String,
        /// The new level.
        level: f32,
        /// The change was at least 1 in one step (orange) or less (green).
        big: bool,
    },
}

/// The campaign state of a running round.
#[derive(Debug, Clone, Default)]
pub struct CampaignRound {
    /// The level and its ends.
    pub level: LoadedLevel,
    /// The level is mirrored.
    pub mirror: bool,
    /// The level is in the end biome.
    pub end_biome: bool,
    /// The start outpost belongs to team 1 (items are not illegitimate).
    pub team1_outpost: bool,
    /// Game time of the round (unpaused ticks).
    pub duration: f32,
    /// Reputation of every faction at the round start (`reputation.md` §6).
    pub reputation_start: Vec<(String, f32)>,
    /// No crew member alive (§7.8).
    pub crew_dead: bool,
    /// The crew-dead timer.
    pub crew_dead_timer: f32,
    /// The crew-dead timer ran out (game over, §13.1).
    pub over: bool,
    /// The crew record index (in the campaign's crew list) of each spawned
    /// crew character.
    pub crew_records: Vec<(usize, EntityId)>,
    /// Source elements of crew inventory items restored from the save.
    pub item_sources: HashMap<EntityId, RawElement>,
    /// Items that came from outposts.
    pub origins: HashMap<EntityId, ItemOrigin>,
    /// Items stolen during the round.
    pub stolen: HashSet<EntityId>,
    /// Notices for the client since the last take.
    pub notices: Vec<RoundNotice>,
    /// The transition evaluated last.
    pub available: Available,
    /// The end-round button: text key and location name.
    pub button: Option<(&'static str, String)>,
    /// The transition kind remembered for the auto-open rule (§7.6).
    pub remembered_kind: TransitionKind,
    /// Session ticks.
    pub ticks: u64,
    /// The summary of the previous round, shown over this one until closed.
    pub summary: Option<RoundSummary>,
    /// The round content (for the session update on the game screen).
    pub content: Option<std::sync::Arc<RoundContent>>,
}

/// What the session update asks the flow to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSignal {
    /// Nothing.
    None,
    /// Load a new level with this transition (§7.3 step 6).
    Transition(TransitionKind),
    /// The crew-dead timer ran out (§13.1).
    GameOver,
}

/// The exit facts of a round (§7.4).
pub fn exit_input(round: &RoundView<'_>) -> ExitInput {
    let sim = &round.sim;
    let records = &round.records;
    let level_height = round
        .level
        .level
        .as_ref()
        .map_or(f32::MAX, |l| l.height as f32);
    let subs: Vec<SubFacts> = records
        .submarines
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let t = s.sub_type.to_ascii_lowercase();
            let position = sim
                .physics()
                .submarine_world_position(i)
                .unwrap_or(s.position);
            let borders = sim
                .physics()
                .submarine_borders(i)
                .map(|b| WorldRect {
                    x: b.x as f32 + position[0],
                    y: b.y as f32 + position[1],
                    w: b.w as f32,
                    h: b.h as f32,
                })
                .unwrap_or_default();
            SubFacts {
                outpost: t == "outpost" || t == "outpostmodule",
                player: t == "player",
                team1: i == round.info.main_sub || s.parent == Some(round.info.main_sub),
                shuttle: false,
                above_level: round.level.level.is_some() && position[1] > level_height,
                position,
                borders,
                docked_to: sim.docked_to(i),
                belongs_to_outpost: s
                    .parent
                    .and_then(|p| records.submarines.get(p))
                    .is_some_and(|p| {
                        let pt = p.sub_type.to_ascii_lowercase();
                        pt == "outpost" || pt == "outpostmodule"
                    }),
            }
        })
        .collect();
    let exit_points = |o: Option<usize>| -> Vec<ExitPoint> {
        let Some(o) = o else { return Vec::new() };
        let Some(sub) = records.submarines.get(o) else {
            return Vec::new();
        };
        let pos = subs.get(o).map_or([0.0; 2], |s| s.position);
        sub.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::WayPoint(w)
                    if w.spawn
                        .split(',')
                        .any(|p| p.trim().eq_ignore_ascii_case("exitpoint")) =>
                {
                    Some(ExitPoint {
                        position: [e.rect.x as f32 + pos[0], e.rect.y as f32 + pos[1]],
                        size: w.exit_point_size,
                    })
                }
                _ => None,
            })
            .collect()
    };
    let (start_exit, end_exit) = round
        .level
        .level
        .as_ref()
        .map_or(([0.0; 2], [0.0; 2]), |l| {
            (
                [l.start_exit.x as f32, l.start_exit.y as f32],
                [l.end_exit.x as f32, l.end_exit.y as f32],
            )
        });
    let players = sim
        .controlled()
        .and_then(|c| sim.character_brief(c))
        .filter(|b| b.alive && !b.removed)
        .map(|b| vec![b.sub])
        .unwrap_or_default();
    ExitInput {
        outpost_level: round
            .campaign
            .level
            .data
            .as_ref()
            .is_some_and(|d| d.level_type == crate::map::LevelType::Outpost),
        start_outpost: round.level.start_outpost,
        end_outpost: round.level.end_outpost,
        start_exit,
        end_exit,
        start_exit_points: exit_points(round.level.start_outpost),
        end_exit_points: exit_points(round.level.end_outpost),
        main: round.info.main_sub,
        subs,
        players,
    }
}

/// Re-evaluates the available transition and the end-round button
/// (§7.5, §7.6).
pub fn refresh_transition(round: &mut RoundView<'_>, content: &RoundContent) {
    let exits = exit_input(round);
    let Some(session) = round.session.as_deref() else {
        return;
    };
    let available = transition::available(
        &session.map,
        &content.map,
        &round.campaign.level,
        &exits,
        None,
    );
    let outpost_level = exits.outpost_level;
    let docked = |o: Option<usize>| {
        available
            .leaving
            .zip(o)
            .is_some_and(|(l, o)| exits.subs.get(l).is_some_and(|s| s.docked_to.contains(&o)))
    };
    let controlled = round
        .sim
        .controlled()
        .and_then(|c| round.sim.character_brief(c));
    let friendly_or_airlock = controlled.as_ref().is_some_and(|b| {
        b.sub
            .is_some_and(|s| exits.subs.get(s).is_some_and(|f| f.team1))
            || b.hull.is_some_and(|h| hull_is_airlock(round, h))
    });
    let facts = ButtonFacts {
        docked_to_end: docked(exits.end_outpost),
        docked_to_start: docked(exits.start_outpost),
        end_biome: round.campaign.end_biome,
        in_friendly_sub_or_airlock: friendly_or_airlock,
    };
    let label = transition::button_label(&available, &round.campaign.level, outpost_level, facts);
    let usable = controlled
        .as_ref()
        .is_some_and(|b| b.alive && !b.incapacitated && !b.removed);
    round.campaign.button = label.filter(|_| usable).map(|l| {
        let name = l
            .location
            .and_then(|i| session.map.locations.get(i))
            .map(|x| x.display_name.clone())
            .unwrap_or_default();
        (l.key, name)
    });
    round.campaign.available = available;
}

fn hull_is_airlock(round: &RoundView<'_>, hull: EntityId) -> bool {
    round.level.generated_outposts.iter().any(|o| {
        o.module_tags
            .iter()
            .any(|(h, tags)| *h == hull && tags.iter().any(|t| t.eq_ignore_ascii_case("airlock")))
    })
}

/// The per-tick session update (§7.3 steps 6–7, reputation hooks).
pub fn update(round: &mut RoundView<'_>, content: &RoundContent, dt: f32) -> SessionSignal {
    if round.session.is_none() || round.campaign.game_over() {
        return SessionSignal::None;
    }
    round.campaign.duration += dt;
    round.campaign.ticks += 1;
    if round.campaign.ticks == 1 {
        hand_over_theft_rules(round);
    }
    npc_attacks(round, content);
    skill_notices(round);
    if round.campaign.ticks % 30 == 1 {
        scan_thefts(round);
    }
    if round.campaign.ticks % 15 == 1 {
        refresh_transition(round, content);
        if let Some(kind) = auto_trigger(round) {
            return SessionSignal::Transition(kind);
        }
    }
    // §7.8.
    let crew = round.sim.crew_members();
    let any_alive = crew.iter().any(|&c| round.sim.character_alive(c));
    if !round.campaign.crew_dead && !any_alive {
        round.campaign.crew_dead = true;
    }
    if round.campaign.crew_dead {
        round.campaign.crew_dead_timer -= dt;
        if round.campaign.crew_dead_timer <= 0.0 {
            round.campaign.over = true;
            return SessionSignal::GameOver;
        }
    }
    SessionSignal::None
}

impl CampaignRound {
    /// The crew-dead timer ran out.
    pub fn game_over(&self) -> bool {
        self.over
    }

    /// Notices since the last call.
    pub fn take_notices(&mut self) -> Vec<RoundNotice> {
        std::mem::take(&mut self.notices)
    }
}

/// §7.3 step 6: the automatic transitions.
fn auto_trigger(round: &RoundView<'_>) -> Option<TransitionKind> {
    let a = &round.campaign.available;
    let outpost_level = round
        .campaign
        .level
        .data
        .as_ref()
        .is_some_and(|d| d.level_type == crate::map::LevelType::Outpost);
    let end_biome = round.campaign.end_biome;
    a.next.as_ref()?;
    let docked = |o: Option<usize>| {
        a.leaving
            .zip(o)
            .is_some_and(|(l, o)| round.sim.docked_to(l).contains(&o))
    };
    match a.kind {
        TransitionKind::Teleport => Some(a.kind),
        TransitionKind::Next if outpost_level => end_biome.then_some(a.kind),
        TransitionKind::Next if end_biome || docked(round.level.end_outpost) => Some(a.kind),
        TransitionKind::Back if !outpost_level && docked(round.level.start_outpost) => Some(a.kind),
        _ => None,
    }
}

/// Skill notifications (`character-info.md` §4.6 step 6): the integer part
/// rose, or a forced change above 0.01; crew members only.
fn skill_notices(round: &mut RoundView<'_>) {
    let events = round.sim.take_info_events();
    if events.is_empty() {
        return;
    }
    let crew = round.sim.crew_members();
    for e in events {
        let abyssal_sim::sim::info::InfoEvent::SkillChanged {
            character,
            skill,
            old,
            new,
            force_notification,
        } = e;
        if !crew.contains(&character) {
            continue;
        }
        let rose = new.floor() > old.floor();
        if rose || (force_notification && (new - old).abs() > 0.01) {
            round.campaign.notices.push(RoundNotice::Skill {
                character,
                skill,
                level: new,
                big: new - old >= 1.0,
            });
        }
    }
}

/// `reputation.md` §4.1: the simulation's attack events.
fn npc_attacks(round: &mut RoundView<'_>, content: &RoundContent) {
    let events = round.sim.take_campaign_events();
    if events.is_empty() {
        return;
    }
    let controlled = round.sim.controlled();
    let location_faction = round.session.as_deref().and_then(|s| {
        s.map
            .current_location
            .and_then(|c| s.map.locations.get(c))
            .and_then(|l| l.faction.clone())
    });
    for e in events {
        let (npc, attacker, damage) = match e {
            CampaignEvent::NpcAttacked {
                npc,
                attacker,
                damage,
            } => (npc, attacker, damage),
            CampaignEvent::ItemStolen {
                item,
                identifier,
                contents,
                noticed,
                ..
            } => {
                item_stolen(round, content, item, &identifier, &contents, noticed);
                continue;
            }
        };
        if Some(attacker) != controlled {
            continue;
        }
        let Some(b) = round.sim.character_brief(npc) else {
            continue;
        };
        if !b.alive || b.team != Team::FriendlyNpc {
            continue;
        }
        let npc_faction = round
            .sim
            .outpost_npc(npc)
            .map(|n| n.faction.clone())
            .filter(|f| !f.is_empty());
        let faction = npc_faction
            .as_deref()
            .and_then(|f| content.map.faction(f))
            .or_else(|| {
                location_faction
                    .as_deref()
                    .and_then(|f| content.map.faction(f))
            });
        let Some(f) = faction else { continue };
        let start = reputation::start_value(&round.campaign.reputation_start, f);
        let Some(c) = round.session.as_deref_mut().and_then(|s| s.campaign_mut()) else {
            continue;
        };
        if let Some(ch) = reputation::add(
            c,
            f,
            -damage * reputation::LOSS_PER_NPC_DAMAGE,
            reputation::MAX_LOSS_FROM_NPC_DAMAGE,
            start,
        ) && ch.increase() != 0
        {
            round.campaign.notices.push(RoundNotice::Reputation(ch));
        }
    }
}

/// Hands the round's theft rules to the simulation (`reputation.md` §4.3):
/// the illegitimate items (outpost items that may not be stolen, unless the
/// outpost is the player team's) and the player-owned-outpost flag
/// (`ai-human.md` §6.5.1 step 1, §6.8).
fn hand_over_theft_rules(round: &mut RoundView<'_>) {
    let team1 = round.campaign.team1_outpost;
    round.sim.set_team1_outpost(team1);
    let ids: Vec<EntityId> = if team1 {
        Vec::new()
    } else {
        round
            .campaign
            .origins
            .iter()
            .filter(|(_, o)| !o.allow_stealing)
            .map(|(id, _)| *id)
            .collect()
    };
    round.sim.set_illegitimate_items(ids);
}

/// `reputation.md` §4.3 "item taken" reported by the simulation: the item
/// and its contents are stolen during the round; a noticed theft costs the
/// stealing loss once now (outpost levels with a current location).
fn item_stolen(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    item: EntityId,
    identifier: &str,
    contents: &[EntityId],
    noticed: bool,
) {
    round.campaign.stolen.insert(item);
    round.campaign.stolen.extend(contents.iter().copied());
    let outpost_level = round
        .campaign
        .level
        .data
        .as_ref()
        .is_some_and(|d| d.level_type == crate::map::LevelType::Outpost);
    if !noticed || !outpost_level {
        return;
    }
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    let Some(f) = session
        .map
        .current_location
        .and_then(|c| session.map.locations.get(c))
        .and_then(|l| l.faction.clone())
    else {
        return;
    };
    let Some(f) = content.map.faction(&f) else {
        return;
    };
    let loss = reputation::stealing_loss(super::round_end::min_price(content, identifier));
    let Some(c) = session.campaign_mut() else {
        return;
    };
    if let Some(ch) = reputation::add(c, f, -loss, f32::MAX, 0.0)
        && ch.increase() != 0
    {
        round.campaign.notices.push(RoundNotice::Reputation(ch));
    }
}

/// `reputation.md` §4.3 "item taken": illegitimate outpost items that are
/// now in a crew character's inventory become stolen (the "noticed" part
/// needs witness checks: not modelled).
fn scan_thefts(round: &mut RoundView<'_>) {
    if round.campaign.origins.is_empty() || round.campaign.team1_outpost {
        return;
    }
    let Some(store) = round.sim.inventories() else {
        return;
    };
    let mut found = Vec::new();
    for c in round.sim.crew_members() {
        let Some(inv) = store.character_inventory(c).and_then(|i| store.get(i)) else {
            continue;
        };
        let mut stack: Vec<EntityId> = inv.slots.iter().flatten().copied().collect();
        let mut guard = 0;
        while let Some(id) = stack.pop() {
            guard += 1;
            if guard > 4096 {
                break;
            }
            if let Some(o) = round.campaign.origins.get(&id)
                && !o.allow_stealing
                && !round.campaign.stolen.contains(&id)
            {
                found.push(id);
            }
            for inner in store.owned_by(id) {
                if let Some(i) = store.get(*inner) {
                    stack.extend(i.slots.iter().flatten().copied());
                }
            }
        }
    }
    for id in found {
        round.campaign.stolen.insert(id);
    }
}
