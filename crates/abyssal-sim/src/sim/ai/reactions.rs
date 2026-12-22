// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Bots' reactions to being attacked: accumulation, responses, the combat
//! mode table, informing other NPCs, adding combat objectives, freezing an
//! incapacitated bot.
//!
//! Rules: docs/specs/ai-human.md §3 steps 1–2, §6.1–§6.6, §6.8 (hostile
//! mark on death).
//!
//! Not modelled (no data yet): escorts, alien infections, CPR
//! (the exemption is a hook), karma-penalty afflictions (the total damage
//! equals the vitality damage), pets.

use bevy_ecs::prelude::{Entity, World};

use super::conduct::{self, EventCombat};
use super::controller::Controller;
use super::hulls;
use super::objective::{Kind, Objective, Tag};
use super::objectives::combat::{Abort, Combat, Mode};
use super::objectives::loops::LoopTag;
use super::{HumanAis, items};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::crew::CrewState;
use crate::sim::info::team_of;
use abyssal_content::jobs::Team;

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
    /// What each attacker did lately; fades with time.
    pub grudges: Vec<(Entity, f32)>,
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
    /// How much `attacker` hurt the bot lately.
    pub fn grudge(&self, attacker: Entity) -> f32 {
        self.grudges
            .iter()
            .find(|g| g.0 == attacker)
            .map_or(0.0, |g| g.1)
    }

    /// Remembers damage by an attacker.
    fn resent(&mut self, attacker: Entity, damage: f32) {
        match self.grudges.iter_mut().find(|g| g.0 == attacker) {
            Some(g) => g.1 += damage,
            None => self.grudges.push((attacker, damage)),
        }
    }

    /// Slowly forgets, little damage more slowly.
    pub fn forgive(&mut self, dt: f32) {
        for g in &mut self.grudges {
            g.1 -= if g.1 < 2.0 { dt * 0.5 } else { dt };
        }
        self.grudges.retain(|g| g.1 > 0.0);
    }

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
    /// The attacker is friendly to the attacked bot.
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
    /// The attacker is a player that C is friendly to, and C is in the
    /// attacker's team or the level is a player-owned outpost (step 1).
    pub attacker_own_player: bool,
    /// C is the attacked bot itself.
    pub is_victim: bool,
    /// A non-friendly active character is in the attacked bot's visible
    /// hulls (a fight is going on).
    pub enemy_around: bool,
    /// C is a security officer.
    pub security: bool,
    /// C is a witness with an event combat behaviour (step 5).
    pub witness_event: Option<EventCombat>,
    /// The instigator that is around (step 6): the attacker is none and is
    /// friendly to C.
    pub instigator: Option<EventCombat>,
    /// The attacker's event combat behaviour (step 7).
    pub attacker_event: Option<EventCombat>,
    /// The attacker is a friendly NPC (step 7).
    pub attacker_friendly_npc: bool,
    /// The attacker is a criminal (step 8).
    pub attacker_criminal: bool,
    /// C's last active combat objective already targets the attacker
    /// (step 8).
    pub already_targeting: bool,
    /// The attacker has an alien infection (damage counts as 100).
    pub attacker_infected: bool,
    /// The damage to react to.
    pub damage: f32,
    /// Minor and major thresholds.
    pub minor: f32,
    /// Major threshold.
    pub major: f32,
}

/// The outcome of the mode table: the mode and the marks it sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Decision {
    /// The mode (`None` = do nothing).
    pub mode: Option<Mode>,
    /// Mark the attacker a criminal.
    pub criminal: bool,
    /// Mark the attacker as acting offensively.
    pub offensive: bool,
    /// The attacker is fighting an enemy (no reputation loss).
    pub fighting_enemy: bool,
    /// C's existing combat objective may no longer hold fire.
    pub no_hold_fire: bool,
}

/// The combat mode of character C for an attack (§6.5.1); `None` = do
/// nothing.
pub fn mode_for(f: ModeFacts) -> Option<Mode> {
    decide(f).mode
}

/// The full mode table (§6.5.1) with its marks.
pub fn decide(f: ModeFacts) -> Decision {
    let none = Decision::default();
    let with = |mode: Mode| Decision {
        mode: Some(mode),
        ..Decision::default()
    };
    if !f.has_ai {
        return none;
    }
    if !f.friendly {
        if f.c_outside {
            return with(if f.attacker_outside {
                Mode::Defensive
            } else {
                Mode::Retreat
            });
        }
        if !f.attacker_outside && !f.connected {
            return if f.operating_controller {
                none
            } else {
                with(Mode::Retreat)
            };
        }
        if f.forced_offensive || f.fights_intruders {
            return with(Mode::Offensive);
        }
        return with(Mode::Defensive);
    }
    let mut damage = if f.attacker_infected { 100.0 } else { f.damage };
    // 1. Player-team bots never fight their own player.
    if f.attacker_own_player {
        return if f.is_victim && damage > f.minor {
            with(Mode::Retreat)
        } else {
            none
        };
    }
    // 2.
    if f.c_outside || !f.connected {
        return none;
    }
    // 3. Friendly fire during a fight.
    if f.enemy_around {
        return Decision {
            fighting_enemy: true,
            ..none
        };
    }
    // 4.
    if f.forced_offensive {
        return with(Mode::Offensive);
    }
    // 5.
    if let Some(e) = f.witness_event.filter(|_| !f.security) {
        return Decision {
            mode: e.witness_reaction,
            ..none
        };
    }
    // 6. Guards leave a fight with an instigator alone.
    if let Some(e) = f.instigator {
        return Decision {
            mode: e.witness_reaction.filter(|_| !f.security),
            fighting_enemy: true,
            ..none
        };
    }
    // 7. A friendly NPC attacker (nobody of the two mentally unstable):
    // guards fight it, others flee, unless its event says otherwise.
    if f.attacker_friendly_npc {
        let mode = match (f.attacker_event, f.security) {
            (Some(e), true) => e.guard_reaction,
            (Some(e), false) => e.witness_reaction,
            (None, true) => Some(Mode::Offensive),
            (None, false) => Some(Mode::Retreat),
        };
        return Decision { mode, ..none };
    }
    // 8.
    let mut d = none;
    let mut criminal = f.attacker_criminal;
    if f.already_targeting {
        damage *= 2.0;
        d.no_hold_fire = true;
        d.criminal = true;
        d.offensive = true;
        criminal = true;
    }
    if criminal {
        damage = damage.max(f.minor);
    }
    if damage > f.major {
        d.criminal = true;
        d.offensive = true;
        d.mode = Some(if f.security {
            Mode::Offensive
        } else if f.is_victim {
            Mode::Defensive
        } else {
            Mode::Retreat
        });
    } else if damage > f.minor {
        d.offensive = true;
        d.mode = Some(if f.security {
            Mode::Arrest
        } else {
            Mode::Retreat
        });
    }
    d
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

/// The job of a character.
pub fn job_of(world: &World, e: Entity) -> Option<String> {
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
    c.brain.fearless || c.manager.has_tag(Tag::Loop(LoopTag::FightIntruders))
}

/// §6.4: an attack result reaches the victim's controller, which remembers
/// the attacker afterwards.
pub fn on_attacked(
    world: &mut World,
    victim: Entity,
    c: &mut Controller,
    attacker: Option<Entity>,
    damage: f32,
) {
    answer(world, victim, c, attacker, damage);
    if let Some(a) = attacker {
        c.brain.attacks.resent(a, damage);
    }
}

/// Answers an attack at once or puts it into its pool.
fn answer(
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
    let same_team = team_of(world, attacker) == team_of(world, victim)
        || (team_of(world, attacker) == Team::Team1 && conduct::is_escorted(world, victim));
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
    let (minor, major) = thresholds(same_team, conduct::is_instigator(world, attacker));
    let friendly = hulls::friendly(world, victim, attacker);
    let security = conduct::is_security(world, victim);
    let victim_visible = c.brain.visible.clone();
    let ctx = Attack {
        victim,
        attacker,
        victim_visible: &victim_visible,
        minor,
        major,
        friendly,
    };
    if friendly {
        // 8. CPR exemption: a hook (no CPR yet).
        // Matches original behaviour: an attack answered from the pool is
        // in the memory already and counts twice.
        let mut dmg = real + c.brain.attacks.grudge(attacker);
        if !same_team {
            dmg = dmg.max(real + (total - real).min(major / 2.0));
        }
        // Accidental: a bot hit, unless an event makes the bot fight or one
        // of the two is out of its mind.
        let unstable =
            super::mind::unstable(world, victim) || super::mind::unstable(world, attacker);
        if attacker_is_bot && !unstable && conduct::event_combat(world, attacker).is_none() {
            if bot && (!same_team || (!security && dmg > minor)) {
                add_combat(world, victim, c, attacker, Mode::Retreat, Some(0.0));
            }
            return;
        }
        let attacker_player = is_player(world, attacker);
        let mut fighting_enemy = false;
        if dmg > minor && !(attacker_player && same_team) {
            fighting_enemy |= inform_others(world, &ctx, dmg);
        }
        if bot {
            let facts = facts_for(world, victim, c, &ctx, dmg, false);
            let d = decide(facts);
            fighting_enemy |= d.fighting_enemy;
            apply_marks(world, attacker, c, d);
            let mode = d.mode;
            if attacker_player && !conduct::is_instigator(world, victim) && !current_is_combat(c) {
                let line = match mode {
                    Some(Mode::Defensive | Mode::Retreat) => Some(if security {
                        "dialogattackedbyfriendlysecurityresponse"
                    } else {
                        "DialogAttackedByFriendly"
                    }),
                    Some(Mode::Offensive | Mode::Arrest) => {
                        Some("dialogattackedbyfriendlysecurityarrest")
                    }
                    None => (security && real > 1.0)
                        .then_some("dialogattackedbyfriendlysecurityresponse"),
                };
                if let (Some(line), Some(id)) = (line, victim_ch.as_ref().map(|v| v.id)) {
                    super::say(world, id, line, &[], 0.5, 10.0);
                }
            }
            if let Some(mode) = mode {
                let delay = if real > 1.0 {
                    super::controller::reaction_time(world)
                } else {
                    0.0
                };
                add_combat(world, victim, c, attacker, mode, Some(delay));
            }
        }
        // `reputation.md` §4.1: the campaign checks the teams and the
        // controlled attacker; the damage is the latest hit's.
        if !fighting_enemy
            && !conduct::is_instigator(world, victim)
            && victim_ch.as_ref().is_some_and(|v| v.alive)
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
    if conduct::subs_connected(world, victim_sub, attacker_sub) {
        inform_others(world, &ctx, 0.0);
    }
    if bot {
        let facts = facts_for(world, victim, c, &ctx, real, false);
        if let Some(mode) = decide(facts).mode {
            add_combat(world, victim, c, attacker, mode, Some(0.0));
        }
    }
}

/// One attack being answered.
struct Attack<'a> {
    victim: Entity,
    attacker: Entity,
    /// The attacked bot's visible hulls.
    victim_visible: &'a [Entity],
    minor: f32,
    major: f32,
    /// The attacker is friendly to the attacked bot.
    friendly: bool,
}

/// Applies the marks of a decision to the attacker and C's combat.
fn apply_marks(world: &mut World, attacker: Entity, c: &mut Controller, d: Decision) {
    if d.criminal {
        conduct::mark_criminal(world, attacker);
    }
    if d.offensive {
        conduct::mark_offensive(world, attacker);
    }
    if d.no_hold_fire {
        for o in &mut c.manager.objectives {
            if let Kind::Combat(k) = &mut o.kind
                && k.enemy == attacker
            {
                k.allow_hold_fire = false;
                k.hold_fire = 0.0;
            }
        }
    }
}

/// The current objective is combat.
fn current_is_combat(c: &Controller) -> bool {
    c.manager
        .current_objective()
        .is_some_and(|o| matches!(o.kind, Kind::Combat(_)))
}

/// C's last active combat objective targets the attacker.
pub(super) fn targets(c: &Controller, attacker: Entity) -> bool {
    c.manager.objectives.iter().rev().any(|o| match &o.kind {
        Kind::Combat(k) => k.enemy == attacker,
        _ => false,
    })
}

/// An instigator is around (§6.5.1 step 6): the attacked bot, C, or an
/// active one in C's submarine and visible hulls.
fn instigator_near(
    world: &World,
    who: Entity,
    c: &Controller,
    victim: Entity,
) -> Option<EventCombat> {
    let of = |e: Entity| conduct::event_combat(world, e).filter(|x| x.instigator);
    if let Some(e) = of(victim).or_else(|| of(who)) {
        return Some(e);
    }
    let records = world.get_resource::<conduct::Conduct>()?;
    if !records
        .0
        .values()
        .any(|r| r.event_combat.is_some_and(|x| x.instigator))
    {
        return None;
    }
    let sub = sub_of(world, who);
    world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .iter()
        .find_map(|&e| {
            let ch = world.get::<Character>(e)?;
            let near = !ch.removed
                && !ch.incapacitated
                && sub_of(world, e) == sub
                && ch.hull.is_some_and(|h| c.brain.visible.contains(&h));
            of(e).filter(|_| near)
        })
}

/// The mode facts of character `who` (with its controller `c`); `witness`
/// = it saw the attack on another character.
fn facts_for(
    world: &World,
    who: Entity,
    c: &Controller,
    a: &Attack<'_>,
    damage: f32,
    witness: bool,
) -> ModeFacts {
    let c_sub = sub_of(world, who);
    let a_sub = sub_of(world, a.attacker);
    // §6.5.1 step 3: a character in C's submarine that the attacked bot
    // considers unfriendly stands in one of the attacked bot's visible
    // hulls.
    let enemy_around = a.victim_visible.iter().any(|&h| {
        hulls::enemies_in(world, a.victim, h)
            .into_iter()
            .any(|e| sub_of(world, e) == c_sub)
    });
    let attacker_player = is_player(world, a.attacker);
    let c_friendly_to_attacker = hulls::friendly(world, who, a.attacker);
    ModeFacts {
        has_ai: true,
        friendly: a.friendly,
        c_outside: c_sub.is_none(),
        attacker_outside: a_sub.is_none(),
        connected: conduct::subs_connected(world, c_sub, a_sub),
        operating_controller: false,
        forced_offensive: job_of(world, who).as_deref() == Some("killer"),
        fights_intruders: fights_intruders(c),
        attacker_own_player: attacker_player
            && c_friendly_to_attacker
            && (team_of(world, a.attacker) == team_of(world, who)
                || crate::sim::npcs::team1_outpost_level(world)),
        is_victim: who == a.victim,
        enemy_around,
        security: conduct::is_security(world, who),
        witness_event: conduct::event_combat(world, who).filter(|_| witness),
        instigator: (c_friendly_to_attacker && !conduct::is_instigator(world, a.attacker))
            .then(|| instigator_near(world, who, c, a.victim))
            .flatten(),
        attacker_event: conduct::event_combat(world, a.attacker),
        attacker_friendly_npc: team_of(world, a.attacker) == Team::FriendlyNpc
            && !super::mind::unstable(world, a.attacker)
            && !super::mind::unstable(world, a.victim),
        attacker_criminal: conduct::is_criminal(world, a.attacker),
        already_targeting: targets(c, a.attacker),
        attacker_infected: false,
        damage,
        minor: a.minor,
        major: a.major,
    }
}

/// Options of an added combat objective (§6.3).
#[derive(Debug, Clone, Copy, Default)]
pub struct CombatOptions {
    /// Delay before the objective becomes active (s).
    pub delay: Option<f32>,
    /// Abort condition and its callback.
    pub abort: Abort,
    /// Arrest warnings may hold fire.
    pub allow_hold_fire: bool,
    /// Speak the arrest warnings.
    pub speak_warnings: bool,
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
    add_combat_with(
        world,
        bot,
        c,
        enemy,
        mode,
        CombatOptions {
            delay,
            ..CombatOptions::default()
        },
    );
}

/// §6.3 with every option.
pub fn add_combat_with(
    world: &mut World,
    bot: Entity,
    c: &mut Controller,
    enemy: Entity,
    mode: Mode,
    opts: CombatOptions,
) {
    if !alive_active(world, bot) || is_player(world, bot) {
        return;
    }
    // 2. Ceasefire: only retreating from the player team.
    if conduct::ceasefire(world, bot)
        && mode != Mode::Retreat
        && team_of(world, enemy) == Team::Team1
    {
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
    let mut combat = Combat::new(enemy, mode);
    combat.abort = opts.abort;
    combat.allow_hold_fire = opts.allow_hold_fire;
    combat.speak_warnings = opts.speak_warnings;
    let mut o = Objective::new(c.brain.uids, "combat", Kind::Combat(Box::new(combat)));
    o.priority = 0.0;
    match opts.delay.filter(|d| *d > 0.0) {
        Some(d) if existing.is_none() => c.manager.add_delayed(o, d),
        _ => c.manager.add(o),
    }
    // Re-sort soon (`ai-objectives.md` §10.1 construction).
    c.brain.sort_timer = 0.0;
}

/// §6.7 "security trigger": a security bot whose current objective is not
/// combat gets a combat objective (delay = reaction time). Returns whether
/// it accepted.
pub fn trigger_security(
    world: &mut World,
    officer: Entity,
    target: Entity,
    mode: Option<Mode>,
    opts: CombatOptions,
) -> bool {
    if !conduct::is_security(world, officer) || is_player(world, officer) {
        return false;
    }
    let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&officer) else {
        return false;
    };
    let accepted = !current_is_combat(&c);
    if accepted && let Some(mode) = mode {
        let delay = super::controller::reaction_time(world);
        add_combat_with(
            world,
            officer,
            &mut c,
            target,
            mode,
            CombatOptions {
                delay: Some(delay),
                ..opts
            },
        );
    }
    world.resource_mut::<HumanAis>().0.insert(officer, c);
    accepted
}

/// §6.6: informs the other NPCs about an attack on `victim`. Returns true
/// when some character found the attacker to be fighting an enemy.
fn inform_others(world: &mut World, a: &Attack<'_>, damage: f32) -> bool {
    let chars = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .clone();
    let (victim, attacker) = (a.victim, a.attacker);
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
    let mut fighting_enemy = false;
    for other in chars.iter().copied() {
        if other == attacker || other == victim {
            continue;
        }
        if !world
            .get::<Character>(other)
            .is_some_and(|c| c.alive && !c.incapacitated && !c.removed)
        {
            continue;
        }
        if sub_of(world, other) != victim_sub || sub_of(world, other) != attacker_sub {
            continue;
        }
        if job_of(world, other).is_none()
            || is_player(world, other)
            || conduct::is_instigator(world, other)
        {
            continue;
        }
        let Some(mut c) = world.resource_mut::<HumanAis>().0.remove(&other) else {
            continue;
        };
        let put_back = |world: &mut World, c: Controller| {
            world.resource_mut::<HumanAis>().0.insert(other, c);
        };
        if !hulls::friendly(world, other, victim) {
            put_back(world, c);
            continue;
        }
        // Quirk: one NPC already in combat stops the whole loop.
        if in_combat(&c) {
            put_back(world, c);
            return fighting_enemy;
        }
        if attacker_monster && hulls::friendly(world, other, attacker) {
            put_back(world, c);
            continue;
        }
        let witness = [victim_hull, attacker_hull]
            .into_iter()
            .flatten()
            .any(|h| c.brain.visible.contains(&h))
            || conduct::witnesses(world, other, attacker);
        if !witness
            && (victim_down || team_of(world, other) != victim_team || !c.manager.orders.is_empty())
        {
            put_back(world, c);
            continue;
        }
        let facts = facts_for(world, other, &c, a, damage, witness);
        let d = decide(facts);
        fighting_enemy |= d.fighting_enemy;
        apply_marks(world, attacker, &mut c, d);
        if !witness && matches!(d.mode, Some(Mode::Defensive | Mode::Retreat)) {
            put_back(world, c);
            continue;
        }
        if witness && !conduct::is_security(world, other) {
            // A non-security witness calls every security officer of its
            // team, each with its own mode.
            let team = team_of(world, other);
            put_back(world, c);
            for officer in chars.iter().copied() {
                if officer == other || team_of(world, officer) != team {
                    continue;
                }
                let Some(oc) = world.resource::<HumanAis>().0.get(&officer) else {
                    continue;
                };
                let of = facts_for(world, officer, oc, a, damage, witness);
                let od = decide(of);
                fighting_enemy |= od.fighting_enemy;
                trigger_security(world, officer, attacker, od.mode, CombatOptions::default());
            }
            let Some(back) = world.resource_mut::<HumanAis>().0.remove(&other) else {
                continue;
            };
            c = back;
        }
        if let Some(mode) = d.mode {
            let delay = if witness {
                super::controller::reaction_time(world)
            } else {
                super::nav::rand(world, 2.0, 3.0)
            };
            add_combat(world, other, &mut c, attacker, mode, Some(delay));
        }
        put_back(world, c);
    }
    fighting_enemy
}

/// §6.8: a bot killed by a character of another team marks the killer's
/// team hostile (once per death).
pub fn deaths(world: &mut World, chars: &[Entity]) {
    for &e in chars {
        let dead = world.get::<Character>(e).is_some_and(|c| !c.alive);
        let Some(c) = world.resource_mut::<HumanAis>().0.get_mut(&e).map(|c| {
            let handled = c.brain.death_handled;
            c.brain.death_handled = dead;
            handled
        }) else {
            continue;
        };
        if !dead || c {
            continue;
        }
        if let Some(k) = conduct::killer_of(world, e) {
            mark_killer_team(world, e, k);
        }
    }
}

/// The hostile mark of a death (§6.8): the killer's team, unless it is the
/// dead bot's own team.
pub fn mark_killer_team(world: &mut World, dead: Entity, killer: Entity) {
    let team = team_of(world, killer);
    if team != team_of(world, dead) {
        conduct::try_mark_team_hostile(world, dead, team);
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

/// Somebody an outpost NPC sees dragging the body of one of its own team,
/// killed by the dragger's team (§5.1 step 5). A dead instigator deserved it.
// Matches original behaviour: the NPC knows who the killer was.
pub fn body_dragger(world: &World, me: Entity) -> Option<Entity> {
    let my_team = team_of(world, me);
    if matches!(my_team, Team::Team1 | Team::Team2) {
        return None;
    }
    let sub = conduct::sub_of(world, me)?;
    if !world
        .get_resource::<crate::sim::info::SubAccess>()?
        .0
        .get(sub)?
        .outpost
    {
        return None;
    }
    let chars = &world.resource::<crate::sim::EntityOrder>().characters;
    chars.iter().copied().find(|&other| {
        let Some(body) = crate::sim::characters::drag::selected(world, other) else {
            return false;
        };
        world.get::<Character>(body).is_some_and(|c| !c.alive)
            && team_of(world, body) == my_team
            && !conduct::is_instigator(world, body)
            && !conduct::is_instigator(world, other)
            && conduct::killer_of(world, body)
                .is_some_and(|k| team_of(world, k) == team_of(world, other))
            && conduct::sees(world, me, other)
    })
}

/// Speaks up against [`body_dragger`]: guards arrest, the others flee.
pub fn react_to_dragged_body(world: &mut World, bot: Entity, c: &mut Controller, dragger: Entity) {
    let (line, mode) = if conduct::is_security(world, bot) {
        ("dialogdraggingcorpsereactionsecurity", Mode::Arrest)
    } else {
        ("dialogdraggingcorpsereaction", Mode::Retreat)
    };
    if let Some(id) = items::id_of(world, bot) {
        let delay = super::nav::rand(world, 0.5, 1.0);
        let line = super::Line {
            identifier: line,
            key: "dialogdraggingcorpsereaction",
            fallback: None,
            args: &[],
            delay,
            interval: 10.0,
        };
        super::say_line(world, id, &line, None);
    }
    add_combat(world, bot, c, dragger, mode, None);
}
