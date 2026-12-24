// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign state of one running round and its per-tick session
//! update: round duration, NPC damage and thefts turned into reputation,
//! the crew-dead timer, the available transition with its automatic
//! triggers, and the end-round button.
//!
//! Rules: `docs/specs/round-flow.md` §7.2–§7.8; `docs/specs/reputation.md`
//! §4.1, §4.3, §6.

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_content::jobs::Team;
use abyssal_sim::sim::campaign::CampaignEvent;
use abyssal_sim::sim::info::InfoEvent;
use abyssal_sim::{EntityId, EntityKind};
use abyssal_xml::RawElement;

use super::reputation::{self, Change};
use super::summary::RoundSummary;
use super::transition::{
    self, Available, ButtonFacts, ExitInput, ExitPoint, LoadedLevel, SubFacts, TransitionKind,
    WorldRect,
};
use crate::round::{RoundContent, RoundView};
use crate::store::CrewStats;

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
    /// The management window of the player's outpost opens with the modules.
    ManageOutpost,
    /// The story of the Home & Harbor DLC ends with this slideshow.
    Ending(String),
    /// A reputation change with a non-zero integer change.
    Reputation(Change),
    /// A crew member's skill reached a new integer level
    /// (`character-info.md` §4.6 step 6).
    Skill {
        /// The character.
        character: EntityId,
        /// Skill identifier.
        skill: String,
        /// The change.
        change: f32,
        /// The whole levels gained (at least 1), 0 when none was reached.
        increase: i32,
        /// The change was at least 1 in one step (orange) or less (green).
        big: bool,
    },
    /// A crew member gained experience (`talents/01-experience.md` §3.1).
    Experience {
        /// The character.
        character: EntityId,
        /// Points.
        amount: i32,
    },
    /// A crew member learned a talent (`talents/06-ui.md` §6.1).
    Talent {
        /// The character.
        character: EntityId,
        /// Talent identifier.
        talent: String,
    },
    /// The talents of a crew member can be reset once more
    /// (`talents/02-trees-and-unlocking.md` §7).
    RefundPoint {
        /// The character.
        character: EntityId,
    },
    /// The crew can make another item (`status-effects.md` §11.9).
    Recipe {
        /// Item identifier.
        item: String,
    },
    /// A message box in the middle of the screen (round-flow §5.2 step 3).
    Message(Message),
    /// An in-game message box (`missions.md` §9.3).
    Box(NoticeBox),
}

/// A message box that stays until the player closes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Header (may be empty).
    pub header: String,
    /// Text.
    pub text: String,
}

/// An in-game message box with an icon: top centre, closes by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeBox {
    /// Header (may be empty).
    pub header: String,
    /// Rich text.
    pub text: String,
    /// The icon.
    pub icon: BoxIcon,
}

/// The icon of a [`NoticeBox`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoxIcon {
    /// The icon of a mission prefab in its colour.
    Mission(String),
    /// A UI style.
    Style(&'static str),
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
    /// Who of the outpost's people is left (Home & Harbor).
    pub claims: crate::home_harbor::claims::Watch,
    /// The people of the player's outpost (Home & Harbor).
    pub dwellers: Vec<crate::home_harbor::dwellers::Living>,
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
    /// A mission already sent the crew on.
    pub left: bool,
    /// The crew record index (in the campaign's crew list) of each spawned
    /// crew character.
    pub crew_records: Vec<(usize, EntityId)>,
    /// What the creatures of the round were restored from.
    pub creatures: super::creatures::CreatureRecords,
    /// Source elements of crew inventory items restored from the save.
    pub item_sources: HashMap<EntityId, RawElement>,
    /// Items that came from outposts.
    pub origins: HashMap<EntityId, ItemOrigin>,
    /// Items stolen during the round.
    pub stolen: HashSet<EntityId>,
    /// Items the crew took from this outpost in an earlier round: guards
    /// that find them see a theft.
    pub taken_before: HashSet<EntityId>,
    /// The round's missions (`missions.md` §6).
    pub missions: crate::missions::RoundMissions,
    /// Notices for the client since the last take.
    pub notices: Vec<RoundNotice>,
    /// The transition evaluated last.
    pub available: Available,
    /// The location to load at once (`campaign-map.md` §10.3, console only).
    pub teleport_to: Option<usize>,
    /// The end-round button: text key and location name.
    pub button: Option<(&'static str, String)>,
    /// Leaving now would lose what a mission looks for (§7.6: a red button
    /// with `SalvageTargetNotInSub`).
    pub forgets_salvage: bool,
    /// The transition kind remembered for the auto-open rule (§7.6).
    pub remembered_kind: TransitionKind,
    /// Session ticks.
    pub ticks: u64,
    /// The bank as the simulation's events know it.
    pub known_balance: Option<i32>,
    /// The faction that was just thankful for help against an attacker
    /// (`hints.md` §3).
    pub helped: Option<String>,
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
                EntityKind::WayPoint(w) if is_exit_point(&w.spawn) => Some(ExitPoint {
                    position: [e.rect.x as f32 + pos[0], e.rect.y as f32 + pos[1]],
                    size: w.exit_point_size,
                }),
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

fn is_exit_point(spawn: &str) -> bool {
    let mut kinds = spawn.split(',');
    kinds.any(|p| p.trim().eq_ignore_ascii_case("exitpoint"))
}

/// One leaves and enters submarine `sub` through exit points (§7.4).
pub fn has_exit_points(round: &RoundView<'_>, sub: usize) -> bool {
    let sub = round.records.submarines.get(sub);
    sub.is_some_and(|s| {
        s.entities
            .iter()
            .any(|e| matches!(&e.kind, EntityKind::WayPoint(w) if is_exit_point(&w.spawn)))
    })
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
        round.campaign.teleport_to,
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
    let forgets_salvage =
        available.kind == TransitionKind::None && round.campaign.missions.salvage_missing();
    // §7.6: a mission can keep the crew here.
    let label = transition::button_label(&available, &round.campaign.level, outpost_level, facts)
        .filter(|_| !round.campaign.missions.disallow_leaving());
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
    round.campaign.forgets_salvage = forgets_salvage;
    round.campaign.available = available;
}

fn balance(round: &RoundView<'_>) -> Option<i32> {
    round
        .session
        .as_deref()
        .and_then(|s| s.campaign())
        .map(|c| c.wallet.balance)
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
    let mut changed = drain_events(round, content, None);
    crate::missions::update(round, content, dt);
    crate::missions::result::run_outcomes(round, content);
    // The boss is dead and the level collapsed (`missions.md` §7.14).
    if round.campaign.missions.level_is_over() && !round.campaign.left {
        round.campaign.left = true;
        refresh_transition(round, content);
        return SessionSignal::Transition(match round.campaign.available.kind {
            TransitionKind::None => TransitionKind::End,
            kind => kind,
        });
    }
    // Furniture and devices from a catalog count for the outpost.
    if round.sim.take_furnished() {
        crate::home_harbor::counting::settle(round, content);
    }
    super::radiation::update(round, content);
    changed |= round.campaign.known_balance != balance(round);
    // Event checks and the hostility rule read the campaign as it is now.
    if changed || round.campaign.ticks % 15 == 1 {
        super::facts::sync(round, content);
        round.campaign.known_balance = balance(round);
    }
    skill_notices(round);
    if round.campaign.ticks % 15 == 1 {
        let markers = crate::missions::markers(round, content);
        round.sim.set_mission_markers(markers);
        crate::missions::show_in_hud(round);
    }
    if round.campaign.ticks % 30 == 1 {
        scan_thefts(round);
    }
    if round.campaign.ticks % 30 == 2 {
        crate::home_harbor::claims::watch(round, content);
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
        let (character, skill, old, new, force_notification) = match e {
            InfoEvent::SkillChanged {
                character,
                skill,
                old,
                new,
                force_notification,
            } => (character, skill, old, new, force_notification),
            InfoEvent::ExperienceGained { character, amount } => {
                if crew.contains(&character) {
                    round
                        .campaign
                        .notices
                        .push(RoundNotice::Experience { character, amount });
                }
                continue;
            }
            InfoEvent::TalentUnlocked { character, talent } => {
                if crew.contains(&character) {
                    let notice = RoundNotice::Talent { character, talent };
                    round.campaign.notices.push(notice);
                }
                continue;
            }
            InfoEvent::RefundPoint { character } => {
                if crew.contains(&character) {
                    let notice = RoundNotice::RefundPoint { character };
                    round.campaign.notices.push(notice);
                }
                continue;
            }
            InfoEvent::RecipeUnlocked { item } => {
                round.campaign.notices.push(RoundNotice::Recipe { item });
                continue;
            }
        };
        if !crew.contains(&character) {
            continue;
        }
        let rose = new.floor() > old.floor();
        if rose || (force_notification && (new - old).abs() > 0.01) {
            let whole = (new.floor() as i32) - (old.floor() as i32);
            round.campaign.notices.push(RoundNotice::Skill {
                character,
                skill,
                change: new - old,
                increase: if rose { whole.max(1) } else { 0 },
                big: new - old >= 1.0,
            });
        }
    }
}

/// The simulation's campaign events: attacks (`reputation.md` §4.1),
/// thefts and the requests of scripted events. False without any.
/// `parent` = the mission whose own actions asked.
pub(crate) fn drain_events(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    parent: Option<&crate::map::missions::Mission>,
) -> bool {
    let events = round.sim.take_campaign_events();
    if events.is_empty() {
        return false;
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
            CampaignEvent::MonsterAttacked {
                attacker,
                damage,
                prey_sub,
            } => {
                crate::missions::encounter_helped(round, content, attacker, damage, prey_sub);
                continue;
            }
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
            CampaignEvent::PlantUprooted { .. } => {
                location_loss(round, content, reputation::LOSS_PER_UPROOTED_PLANT);
                continue;
            }
            CampaignEvent::StructureDamaged { sub, damage } => {
                wall_loss(round, content, sub, damage);
                continue;
            }
            CampaignEvent::Request(r) => {
                super::event_requests::answer(round, content, r, parent);
                continue;
            }
            CampaignEvent::Talent(r) => {
                super::talents::answer(round, content, r);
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
            &CrewStats::of(round.sim),
            f,
            -damage * reputation::LOSS_PER_NPC_DAMAGE,
            reputation::MAX_LOSS_FROM_NPC_DAMAGE,
            start,
        ) && ch.increase() != 0
        {
            round.campaign.notices.push(RoundNotice::Reputation(ch));
        }
    }
    true
}

/// Hands the round's theft rules to the simulation (`reputation.md` §4.3):
/// the illegitimate items (outpost items that may not be stolen, unless the
/// outpost is the player team's) and the player-owned-outpost flag
/// (`ai-human.md` §6.5.1 step 1, §6.8).
pub(super) fn hand_over_theft_rules(round: &mut RoundView<'_>) {
    let team1 = round.campaign.team1_outpost;
    round.sim.set_team1_outpost(team1);
    let foreign: Vec<EntityId> = round.campaign.origins.keys().copied().collect();
    round.sim.set_foreign_items(foreign);
    let ids: Vec<EntityId> = if team1 {
        Vec::new()
    } else {
        round
            .campaign
            .origins
            .iter()
            .filter(|(_, o)| !o.allow_stealing)
            .map(|(id, _)| *id)
            .chain(round.campaign.taken_before.iter().copied())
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
    let price = super::round_end::min_price(content, identifier);
    location_loss(round, content, reputation::stealing_loss(price));
}

/// The faction of the current location thinks less of the crew.
/// `ai-human.md` §6.7: damage to a submarine of a faction costs its good
/// will, damage to the outpost of this place that of the place.
fn wall_loss(round: &mut RoundView<'_>, content: &RoundContent, sub: usize, damage: f32) {
    let here = round.sim.is_the_outpost(sub);
    let faction = crate::missions::vessel_faction(round, sub).or_else(|| {
        let session = round.session.as_deref()?;
        let at = session.map.current_location.filter(|_| here)?;
        session.map.locations.get(at)?.faction.clone()
    });
    let Some(f) = faction.and_then(|f| content.map.faction(&f)) else {
        return;
    };
    let start = reputation::start_value(&round.campaign.reputation_start, f);
    let Some(c) = round.session.as_deref_mut().and_then(|s| s.campaign_mut()) else {
        return;
    };
    if let Some(ch) = reputation::add(
        c,
        &CrewStats::of(round.sim),
        f,
        -damage * reputation::LOSS_PER_WALL_DAMAGE,
        reputation::MAX_LOSS_FROM_WALL_DAMAGE,
        start,
    ) && ch.increase() != 0
    {
        round.campaign.notices.push(RoundNotice::Reputation(ch));
    }
}

fn location_loss(round: &mut RoundView<'_>, content: &RoundContent, loss: f32) {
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
    let Some(c) = session.campaign_mut() else {
        return;
    };
    if let Some(ch) = reputation::add(c, &CrewStats::of(round.sim), f, -loss, f32::MAX, 0.0)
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
