// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Bots' reactions to being attacked: accumulation, responses, the combat
//! mode table, informing other NPCs, adding combat objectives, freezing an
//! incapacitated bot.
//!
//! Rules: docs/specs/ai-human.md §3 steps 1–2, §6.1–§6.6.
//!
//! Not modelled (no data yet): instigators, escorts, event combat
//! behaviours, criminals, NPC factions and outposts, mental states, CPR
//! (the exemption is a hook), karma-penalty afflictions (the total damage
//! equals the vitality damage), the security trigger of §6.6/§6.7.

use bevy_ecs::prelude::{Entity, World};

use super::controller::Controller;
use super::hulls;
use super::objective::{Kind, Objective, Tag};
use super::objectives::combat::{Combat, Mode};
use super::objectives::loops::LoopTag;
use super::{HumanAis, items};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::crew::CrewState;
use crate::sim::info::team_of;

// Matches original behaviour: response constants (ai-human.md §6, §21).
/// Respond interval of the active pool (s).
pub const RESPOND_INTERVAL: f32 = 1.0;
/// Heal memory decay per response.
const HEAL_DECAY: f32 = 5.0;
/// Heal memory cap.
const HEAL_CAP: f32 = 100.0;
/// Similar combat target distance (px).
const SIMILAR_TARGET: f32 = 300.0;

/// Damage thresholds (minor, major) for an attacker (§6.5 step 7).
pub fn thresholds(same_team: bool, instigator: bool) -> (f32, f32) {
    if same_team && !instigator {
        (10.0, 40.0)
    } else {
        (5.0, 20.0)
    }
}

/// One accumulated attack: (attacker, real damage, total damage).
pub type Hit = (Option<Entity>, f32, f32);

/// The attack and heal memory of a controller (§2, §6.4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AttackMemory {
    /// Attacks while active, answered once per second.
    pub active: Vec<Hit>,
    /// Attacks while incapacitated or stunned.
    pub incapacitated: Vec<Hit>,
    /// Recent heals per healer.
    pub heal: Vec<(Entity, f32)>,
    /// All damage each attacker did so far.
    pub dealt: Vec<(Entity, f32)>,
    /// Respond timer.
    pub respond_timer: f32,
    /// Frozen after reacting while incapacitated.
    pub frozen: bool,
    /// Dead at the last attack.
    pub was_dead: bool,
    /// The latest single hit's damage per attacker (`reputation.md` §4.1
    /// uses it instead of the accumulated amount).
    pub latest: Vec<(Entity, f32)>,
}

impl AttackMemory {
    /// Accumulates into a pool: the same attacker adds up.
    fn accumulate(pool: &mut Vec<Hit>, attacker: Option<Entity>, real: f32, total: f32) {
        match pool.iter_mut().find(|h| h.0 == attacker) {
            Some(h) => {
                h.1 += real;
                h.2 += total;
            }
            None => pool.push((attacker, real, total)),
        }
    }

    /// A heal by `healer` (§6.4 "Heals").
    pub fn healed(&mut self, healer: Entity, amount: f32) {
        match self.heal.iter_mut().find(|h| h.0 == healer) {
            Some(h) => h.1 = (h.1 + amount).min(HEAL_CAP),
            None => self.heal.push((healer, amount.min(HEAL_CAP))),
        }
    }

    /// The heal memory of an attacker.
    pub fn heal_of(&self, attacker: Option<Entity>) -> f32 {
        attacker
            .and_then(|a| self.heal.iter().find(|h| h.0 == a))
            .map_or(0.0, |h| h.1)
    }

    /// After answering an attacker (§3 step 2): its heal memory drops by 5
    /// (capped at 100) and goes when ≤ 0.
    pub fn decay_heal(&mut self, attacker: Option<Entity>) {
        let Some(a) = attacker else {
            return;
        };
        if let Some(h) = self.heal.iter_mut().find(|h| h.0 == a) {
            h.1 = (h.1 - HEAL_DECAY).min(HEAL_CAP);
        }
        self.heal.retain(|h| h.1 > 0.0);
    }
}

/// What the mode table (§6.5.1) needs to know.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ModeFacts {
    /// C has a human AI.
    pub has_ai: bool,
    /// The attacker is friendly to C.
    pub friendly: bool,
    /// C is outside any submarine.
    pub c_outside: bool,
    /// The attacker is outside any submarine.
    pub attacker_outside: bool,
    /// The attacker's submarine is connected to C's.
    pub connected: bool,
    /// C's current order operates a controller-driven item (turret).
    pub operating_controller: bool,
    /// C is forced offensive (params, `killer` job).
    pub forced_offensive: bool,
    /// C has a fight-intruders objective or order.
    pub fights_intruders: bool,
    /// The attacker is a player of C's team (or the level is a
    /// player-owned outpost).
    pub attacker_own_player: bool,
    /// C is the attacked bot itself.
    pub is_victim: bool,
    /// A non-friendly active character is in the attacked bot's visible
    /// hulls (a fight is going on).
    pub enemy_around: bool,
    /// C is a security officer.
    pub security: bool,
    /// The damage to react to.
    pub damage: f32,
    /// Minor and major thresholds.
    pub minor: f32,
    /// Major threshold.
    pub major: f32,
}

/// The combat mode of character C for an attack (§6.5.1); `None` = do
/// nothing.
pub fn mode_for(f: ModeFacts) -> Option<Mode> {
    if !f.has_ai {
        return None;
    }
    if !f.friendly {
        if f.c_outside {
            return Some(if f.attacker_outside {
                Mode::Defensive
            } else {
                Mode::Retreat
            });
        }
        if !f.attacker_outside && !f.connected {
            return if f.operating_controller {
                None
            } else {
                Some(Mode::Retreat)
            };
        }
        if f.forced_offensive || f.fights_intruders {
            return Some(Mode::Offensive);
        }
        return Some(Mode::Defensive);
    }
    // 1. Player-team bots never fight their own player.
    if f.attacker_own_player {
        return (f.is_victim && f.damage > f.minor).then_some(Mode::Retreat);
    }
    // 2.
    if f.c_outside || !f.connected {
        return None;
    }
    // 3. Friendly fire during a fight.
    if f.enemy_around {
        return None;
    }
    // 4.
    if f.forced_offensive {
        return Some(Mode::Offensive);
    }
    // 8. (5–7 need events, instigators and friendly NPCs.)
    if f.damage > f.major {
        return Some(if f.security {
            Mode::Offensive
        } else if f.is_victim {
            Mode::Defensive
        } else {
            Mode::Retreat
        });
    }
    if f.damage > f.minor {
        // Arrest is played as offensive until arresting exists.
        return Some(if f.security {
            Mode::Offensive
        } else {
            Mode::Retreat
        });
    }
    None
}

fn alive_active(world: &World, e: Entity) -> bool {
    world
        .get::<Character>(e)
        .is_some_and(|c| c.alive && !c.incapacitated && !c.removed)
}

fn sub_of(world: &World, e: Entity) -> Option<usize> {
    world.get::<Ragdoll>(e).and_then(|r| r.sub)
}

/// A player-controlled character.
pub fn is_player(world: &World, e: Entity) -> bool {
    let ch = world.get::<Character>(e);
    ch.is_some_and(|c| c.input.is_some())
        || world
            .get_resource::<CrewState>()
            .is_some_and(|s| s.controlled.is_some() && s.controlled == ch.map(|c| c.id))
}

/// A bot: a human AI character that is not player-controlled.
pub fn is_bot(world: &World, ais: &HumanAis, e: Entity) -> bool {
    ais.0.contains_key(&e) && !is_player(world, e)
}

fn job_of(world: &World, e: Entity) -> Option<String> {
    crate::sim::info::info_of(world, e)
        .and_then(|i| i.job.as_ref().map(|j| j.identifier().to_owned()))
}

fn in_combat(c: &Controller) -> bool {
    c.manager.has_tag(Tag::Combat)
        || c.manager
            .delayed
            .iter()
            .any(|(_, o)| matches!(o.kind, Kind::Combat(_)))
}

fn fights_intruders(c: &Controller) -> bool {
    c.manager.has_tag(Tag::Loop(LoopTag::FightIntruders))
}

/// §6.4: an attack result reaches the victim's controller.
pub fn on_attacked(
    world: &mut World,
    victim: Entity,
    c: &mut Controller,
    attacker: Option<Entity>,
    damage: f32,
) {
    let Some(ch) = world.get::<Character>(victim).cloned() else {
        return;
    };
    let dead = !ch.alive;
    let m = &mut c.brain.attacks;
    if dead && m.was_dead {
        return;
    }
    let real = damage;
    let total = damage;
    if let Some(a) = attacker {
        match m.latest.iter_mut().find(|l| l.0 == a) {
            Some(l) => l.1 = damage,
            None => m.latest.push((a, damage)),
        }
    }
    let player = is_player(world, victim);
    if ch.incapacitated || ch.stun > 0.0 {
        if !player {
            AttackMemory::accumulate(&mut m.incapacitated, attacker, real, total);
            if total > 0.01 {
                let (r, t) = m
                    .incapacitated
                    .iter()
                    .filter(|h| h.0 == attacker)
                    .fold((0.0, 0.0), |acc, h| (acc.0 + h.1, acc.1 + h.2));
                respond(world, victim, c, attacker, r, t);
            }
        }
        c.brain.attacks.was_dead = dead;
        return;
    }
    if attacker.is_none() || player {
        respond(world, victim, c, attacker, real, total);
        return;
    }
    AttackMemory::accumulate(&mut m.active, attacker, real, total);
}

/// §3 step 2: answers the active pool once per second.
pub fn respond_timer(world: &mut World, victim: Entity, c: &mut Controller, dt: f32) {
    c.brain.attacks.respond_timer -= dt;
    if c.brain.attacks.respond_timer > 0.0 {
        return;
    }
    let pool = std::mem::take(&mut c.brain.attacks.active);
    for (attacker, real, total) in pool {
        respond(world, victim, c, attacker, real, total);
        c.brain.attacks.decay_heal(attacker);
    }
    c.brain.attacks.respond_timer = RESPOND_INTERVAL;
}

/// §6.5: the response to one (accumulated) attack.
pub fn respond(
    world: &mut World,
    victim: Entity,
    c: &mut Controller,
    attacker: Option<Entity>,
    damage: f32,
    total_damage: f32,
) {
    let heal = c.brain.attacks.heal_of(attacker);
    let real = damage - heal;
    let total = total_damage - heal;
    // 1.
    if total <= 0.01 {
        return;
    }
    let victim_ch = world.get::<Character>(victim).cloned();
    let bot = !is_player(world, victim);
    // 2. Freeze an incapacitated bot: recreate its autonomous objectives
    // (drops combat).
    if bot
        && victim_ch
            .as_ref()
            .is_some_and(|v| v.alive && v.incapacitated)
        && !c.brain.attacks.frozen
    {
        super::controller::recreate_autonomous(world, victim, c);
        c.brain.attacks.frozen = true;
    }
    // 3.
    let Some(attacker) = attacker else {
        return;
    };
    let attacker_ok = world
        .get::<Character>(attacker)
        .is_some_and(|a| !a.removed && a.alive && !a.incapacitated);
    if !attacker_ok {
        return;
    }
    // 4–6.
    let same_team = team_of(world, attacker) == team_of(world, victim);
    let attacker_is_bot = world
        .get_resource::<HumanAis>()
        .is_some_and(|a| is_bot(world, a, attacker));
    if real <= 0.0 && (attacker_is_bot || same_team) {
        return;
    }
    let victim_sub = sub_of(world, victim);
    let attacker_sub = sub_of(world, attacker);
    if attacker_sub.is_none() && victim_sub.is_some() {
        return;
    }
    // 7.
    let (minor, major) = thresholds(same_team, false);
    let friendly = hulls::friendly(world, victim, attacker);
    let security = job_of(world, victim).as_deref() == Some("securityofficer");
    if friendly {
        // 8. CPR exemption: a hook (no CPR yet).
        let before = c
            .brain
            .attacks
            .dealt
            .iter()
            .find(|d| d.0 == attacker)
            .map_or(0.0, |d| d.1);
        let mut dmg = real + before;
        if !same_team {
            dmg = dmg.max(real + (total - real).min(major / 2.0));
        }
        match c.brain.attacks.dealt.iter_mut().find(|d| d.0 == attacker) {
            Some(d) => d.1 += real,
            None => c.brain.attacks.dealt.push((attacker, real)),
        }
        // Accidental: a bot hit (no mental states, no event behaviours).
        if attacker_is_bot {
            if bot && (!same_team || (!security && dmg > minor)) {
                add_combat(world, victim, c, attacker, Mode::Retreat, None);
            }
            return;
        }
        let attacker_player = is_player(world, attacker);
        if dmg > minor && !(attacker_player && same_team) {
            inform_others(world, victim, attacker, dmg, minor, major);
        }
        if !bot {
            return;
        }
        let facts = facts_for(world, victim, c, victim, attacker, true, dmg, minor, major);
        let mode = mode_for(facts);
        if attacker_player && !in_combat(c) {
            let line = match mode {
                Some(Mode::Defensive | Mode::Retreat) => Some(if security {
                    "dialogattackedbyfriendlysecurityresponse"
                } else {
                    "DialogAttackedByFriendly"
                }),
                Some(Mode::Offensive) => Some("dialogattackedbyfriendlysecurityarrest"),
                None => {
                    (security && real > 1.0).then_some("dialogattackedbyfriendlysecurityresponse")
                }
            };
            if let (Some(line), Some(id)) = (line, victim_ch.as_ref().map(|v| v.id)) {
                super::say(world, id, line, &[], 0.5, 10.0);
            }
        }
        if let Some(mode) = mode {
            let delay = (real > 1.0).then(|| super::controller::reaction_time(world));
            add_combat(world, victim, c, attacker, mode, delay);
        }
        // `reputation.md` §4.1: the campaign checks the teams and the
        // controlled attacker; the damage is the latest hit's.
        if victim_ch.as_ref().is_some_and(|v| v.alive)
            && let (Some(npc), Some(by)) = (
                victim_ch.as_ref().map(|v| v.id),
                world.get::<Character>(attacker).map(|a| a.id),
            )
        {
            let latest = c
                .brain
                .attacks
                .latest
                .iter()
                .find(|l| l.0 == attacker)
                .map_or(real, |l| l.1);
            crate::sim::campaign::push_event(
                world,
                crate::sim::campaign::CampaignEvent::NpcAttacked {
                    npc,
                    attacker: by,
                    damage: latest,
                },
            );
        }
        return;
    }
    // 9. Hostile attacker.
    let connected = victim_sub.is_some() && victim_sub == attacker_sub;
    if connected {
        inform_others(world, victim, attacker, real, minor, major);
    }
    if bot {
        let facts = facts_for(
            world, victim, c, victim, attacker, false, real, minor, major,
        );
        if let Some(mode) = mode_for(facts) {
            add_combat(world, victim, c, attacker, mode, None);
        }
    }
}

/// The mode facts of character `who` (with its controller `c`).
#[allow(clippy::too_many_arguments)]
fn facts_for(
    world: &World,
    who: Entity,
    c: &Controller,
    victim: Entity,
    attacker: Entity,
    friendly: bool,
    damage: f32,
    minor: f32,
    major: f32,
) -> ModeFacts {
    let c_sub = sub_of(world, who);
    let a_sub = sub_of(world, attacker);
    let victim_visible: Vec<Entity> = world
        .get_resource::<HumanAis>()
        .and_then(|a| a.0.get(&victim).map(|v| v.brain.visible.clone()))
        .unwrap_or_else(|| {
            if who == victim {
                c.brain.visible.clone()
            } else {
                Vec::new()
            }
        });
    let enemy_around = victim_visible
        .iter()
        .any(|&h| !hulls::enemies_in(world, who, h).is_empty());
    ModeFacts {
        has_ai: true,
        friendly,
        c_outside: c_sub.is_none(),
        attacker_outside: a_sub.is_none(),
        connected: c_sub.is_some() && c_sub == a_sub,
        operating_controller: false,
        forced_offensive: job_of(world, who).as_deref() == Some("killer"),
        fights_intruders: fights_intruders(c),
        attacker_own_player: is_player(world, attacker)
            && team_of(world, attacker) == team_of(world, who)
            && hulls::friendly(world, who, attacker),
        is_victim: who == victim,
        enemy_around,
        security: job_of(world, who).as_deref() == Some("securityofficer"),
        damage,
        minor,
        major,
    }
}

/// §6.3: adds a combat objective to bot `bot` (its controller `c`).
pub fn add_combat(
    world: &mut World,
    bot: Entity,
    c: &mut Controller,
    enemy: Entity,
    mode: Mode,
    delay: Option<f32>,
) {
    if !alive_active(world, bot) || is_player(world, bot) {
        return;
    }
    let enemy_pos = items::world_pos(world, enemy);
    let existing = c.manager.objectives.iter().find_map(|o| match &o.kind {
        Kind::Combat(k) => Some((k.enemy, k.mode)),
        _ => None,
    });
    if let Some((old_enemy, old_mode)) = existing {
        if old_mode == Mode::Offensive && mode != Mode::Offensive {
            return;
        }
        let near = alive_active(world, old_enemy)
            && match (items::world_pos(world, old_enemy), enemy_pos) {
                (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]) < SIMILAR_TARGET,
                _ => false,
            };
        if near {
            return;
        }
        if old_mode == mode && old_enemy == enemy {
            return;
        }
        c.manager
            .objectives
            .retain(|o| !matches!(o.kind, Kind::Combat(_)));
    }
    c.brain.uids += 1;
    let mut o = Objective::new(
        c.brain.uids,
        "combat",
        Kind::Combat(Box::new(Combat::new(enemy, mode))),
    );
    o.priority = 0.0;
    match delay.filter(|d| *d > 0.0) {
        Some(d) if existing.is_none() => c.manager.add_delayed(o, d),
        _ => c.manager.add(o),
    }
    // Re-sort soon (`ai-objectives.md` §10.1 construction).
    c.brain.sort_timer = 0.0;
}

/// §6.6: informs the other NPCs about an attack on `victim`.
fn inform_others(
    world: &mut World,
    victim: Entity,
    attacker: Entity,
    damage: f32,
    minor: f32,
    major: f32,
) {
    let chars = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .clone();
    let victim_sub = sub_of(world, victim);
    let attacker_sub = sub_of(world, attacker);
    let victim_hull = world.get::<Character>(victim).and_then(|c| c.hull);
    let attacker_hull = world.get::<Character>(attacker).and_then(|c| c.hull);
    let victim_down = world
        .get::<Character>(victim)
        .is_some_and(|c| c.incapacitated || c.stun > 0.0);
    let victim_team = team_of(world, victim);
    let attacker_monster = world
        .get::<Character>(attacker)
        .is_some_and(|c| !c.species.eq_ignore_ascii_case("human"));
    for other in chars {
        if other == attacker || other == victim {
            continue;
        }
        if !alive_active(world, other) || is_player(world, other) {
            continue;
        }
        if sub_of(world, other) != victim_sub || sub_of(world, other) != attacker_sub {
            continue;
        }
        if job_of(world, other).is_none() {
            continue;
        }
        let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&other) else {
            continue;
        };
        if !hulls::friendly(world, other, victim) {
            world.resource_mut::<HumanAis>().0.insert(other, c);
            continue;
        }
        // Quirk: one NPC already in combat stops the whole loop.
        if in_combat(&c) {
            world.resource_mut::<HumanAis>().0.insert(other, c);
            return;
        }
        if attacker_monster && hulls::friendly(world, other, attacker) {
            world.resource_mut::<HumanAis>().0.insert(other, c);
            continue;
        }
        let witness = [victim_hull, attacker_hull]
            .into_iter()
            .flatten()
            .any(|h| c.brain.visible.contains(&h));
        if !witness
            && (victim_down || team_of(world, other) != victim_team || !c.manager.orders.is_empty())
        {
            world.resource_mut::<HumanAis>().0.insert(other, c);
            continue;
        }
        let friendly = hulls::friendly(world, other, attacker);
        let facts = facts_for(
            world, other, &c, victim, attacker, friendly, damage, minor, major,
        );
        let mode = mode_for(facts);
        let mode = match mode {
            Some(Mode::Defensive | Mode::Retreat) if !witness => None,
            m => m,
        };
        if let Some(mode) = mode {
            let delay = if witness {
                super::controller::reaction_time(world)
            } else {
                super::nav::rand(world, 2.0, 3.0)
            };
            add_combat(world, other, &mut c, attacker, mode, Some(delay));
        }
        world.resource_mut::<HumanAis>().0.insert(other, c);
    }
}

/// The immediate reaction to a spotted intruder (§5.1 step 1, §6.2):
/// offensive with a fight-intruders objective (or against a weak target
/// while healthy), else defensive.
pub fn react_to_intruder(world: &mut World, bot: Entity, c: &mut Controller, enemy: Entity) {
    if in_combat(c) {
        return;
    }
    let mode = if fights_intruders(c) {
        Mode::Offensive
    } else {
        Mode::Defensive
    };
    add_combat(world, bot, c, enemy, mode, None);
}
