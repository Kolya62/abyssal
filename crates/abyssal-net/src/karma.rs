// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's judgement of its players.
//!
//! Rules: `docs/specs/net-karma.md`.
//!
//! The simulation tells what players do ([`Deed`]); here it is weighed. Nothing here touches the
//! simulation or the network: what follows from a judgement is told as [`News`].

use std::collections::{BTreeMap, VecDeque};

use abyssal_sim::EntityId;
use abyssal_sim::sim::net::deeds::{Deed, Hurt, What};

use crate::server_settings::{ServerSettings, Setting};

pub mod presets;

pub use presets::{CUSTOM, FILE_NAME, KarmaPreset, KarmaPresets};

/// The best karma, and what everybody has without the system.
pub const BEST: f32 = 100.0;
/// What somebody is lifted to who is thrown out, and everybody after a round.
const NEUTRAL: f32 = 50.0;
/// Below this a name is marked in the log.
pub const DUBIOUS: f32 = 40.0;
/// How far karma must move until the clients are told.
const STEP: f32 = 10.0;
/// Seconds between two warnings.
const WARNING_GAP: f64 = 5.0;
/// Seconds of the past that count.
const MINUTE: f64 = 60.0;
/// Losing more than this in a minute is worth a line in the log.
const STEEP: f32 = 25.0;

/// How everything weighs.
#[derive(Debug, Clone, PartialEq)]
struct Rules {
    reset: bool,
    decay: f32,
    decay_above: f32,
    increase: f32,
    increase_below: f32,
    wall_repair: f32,
    wall_damage: f32,
    wall_damage_per_second: f32,
    item_repair: f32,
    overheating: f32,
    meltdown: f32,
    enemy: f32,
    heal: f32,
    friend: f32,
    stun: f32,
    stun_threshold: f32,
    fire: f32,
    theft: f32,
    theft_from_bots: bool,
    flora: f32,
    wires: usize,
    wire: f32,
    steering: f32,
    spam: f32,
    herpes: f32,
    out: f32,
    kicks: i32,
    warning: f32,
    retaliation: f64,
    oxygen: f32,
    oxygen_grows: bool,
    oxygen_most: f32,
}

impl Rules {
    fn new(s: &ServerSettings) -> Self {
        Self {
            reset: s.on(Setting::ResetKarmaBetweenRounds),
            decay: s.number(Setting::KarmaDecay),
            decay_above: s.number(Setting::KarmaDecayThreshold),
            increase: s.number(Setting::KarmaIncrease),
            increase_below: s.number(Setting::KarmaIncreaseThreshold),
            wall_repair: s.number(Setting::StructureRepairKarmaIncrease),
            wall_damage: s.number(Setting::StructureDamageKarmaDecrease),
            wall_damage_per_second: s.number(Setting::MaxStructureDamageKarmaDecreasePerSecond),
            item_repair: s.number(Setting::ItemRepairKarmaIncrease),
            overheating: s.number(Setting::ReactorOverheatKarmaDecrease),
            meltdown: s.number(Setting::ReactorMeltdownKarmaDecrease),
            enemy: s.number(Setting::DamageEnemyKarmaIncrease),
            heal: s.number(Setting::HealFriendlyKarmaIncrease),
            friend: s.number(Setting::DamageFriendlyKarmaDecrease),
            stun: s.number(Setting::StunFriendlyKarmaDecrease),
            stun_threshold: s.number(Setting::StunFriendlyKarmaDecreaseThreshold),
            fire: s.number(Setting::ExtinguishFireKarmaIncrease),
            theft: s.number(Setting::DangerousItemStealKarmaDecrease),
            theft_from_bots: s.on(Setting::DangerousItemStealBots),
            flora: s.number(Setting::BallastFloraKarmaIncrease),
            wires: usize::try_from(s.int(Setting::AllowedWireDisconnectionsPerMinute)).unwrap_or(0),
            wire: s.number(Setting::WireDisconnectionKarmaDecrease),
            steering: s.number(Setting::SteerSubKarmaIncrease),
            spam: s.number(Setting::SpamFilterKarmaDecrease),
            herpes: s.number(Setting::HerpesThreshold),
            out: s.number(Setting::KickBanThreshold),
            kicks: s.int(Setting::KicksBeforeBan),
            warning: s.number(Setting::KarmaNotificationInterval),
            retaliation: f64::from(s.number(Setting::AllowedRetaliationTime)),
            oxygen: s.number(Setting::DangerousItemContainKarmaDecrease),
            oxygen_grows: s.on(Setting::IsDangerousItemContainKarmaDecreaseIncremental),
            oxygen_most: s.number(Setting::MaxDangerousItemContainKarmaDecrease),
        }
    }
}

/// What a player is like now, as far as it matters here.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Player {
    /// The character, if there is one that lives.
    pub character: Option<EntityId>,
    /// Its job.
    pub job: String,
    /// It has something selected that steers.
    pub steers: bool,
    /// It wears the clown's mask and costume.
    pub clown: bool,
    /// The permission that makes karma pointless.
    pub immune: bool,
    /// The server's owner.
    pub owner: bool,
}

/// What follows from a judgement.
#[derive(Debug, Clone, PartialEq)]
pub enum News {
    /// Somebody's karma has moved so far that the clients should know.
    Moved,
    /// A player is warned.
    Warned(u8),
    /// A player loses karma very fast.
    Steep(u8),
    /// A player is thrown out; `ban`: for good, that is for the time automatic bans last.
    Out {
        /// The client.
        client: u8,
        /// Not only kicked.
        ban: bool,
    },
    /// The test mode tells every change.
    Told {
        /// The client.
        client: u8,
        /// The karma now.
        karma: f32,
        /// It has fallen.
        worse: bool,
        /// Why.
        why: &'static str,
    },
}

/// What somebody takes along who leaves, and gets back on their return.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Record {
    karma: f32,
    kicks: i32,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            karma: BEST,
            kicks: 0,
        }
    }
}

impl Record {
    /// Lifts it to neutral: whoever has been thrown out for it starts anew.
    #[must_use]
    pub fn forgiven(self) -> Self {
        Self {
            karma: self.karma.max(NEUTRAL),
            ..self
        }
    }
}

/// What is remembered of a player during a round.
#[derive(Debug, Clone)]
struct Memory {
    told: f32,
    told_at: f64,
    /// Damage to walls in this second and in the one before.
    walls: [f32; 2],
    stuns: Vec<(f64, f32)>,
    stun_factor: f32,
    losses: VecDeque<(f64, f32)>,
    /// Who attacked them last, and when.
    attacks: BTreeMap<EntityId, f64>,
    wires: Vec<(EntityId, f64)>,
    oxygen: u32,
}

impl Memory {
    fn new(karma: f32) -> Self {
        Self {
            told: karma,
            told_at: 0.0,
            walls: [0.0; 2],
            stuns: Vec::new(),
            stun_factor: 1.0,
            losses: VecDeque::new(),
            attacks: BTreeMap::new(),
            wires: Vec::new(),
            oxygen: 0,
        }
    }
}

#[derive(Debug, Clone)]
struct Case {
    now: Player,
    record: Record,
    /// The karma the clients know of.
    shown: f32,
    memory: Memory,
    /// Wears space herpes, as far as the log is concerned.
    herpes: bool,
}

/// Judges the players.
#[derive(Debug, Clone)]
pub struct Judge {
    rules: Rules,
    on: bool,
    test: bool,
    cases: BTreeMap<u8, Case>,
    second: f64,
    news: Vec<News>,
}

impl Judge {
    /// A judge by these settings.
    #[must_use]
    pub fn new(settings: &ServerSettings) -> Self {
        Self {
            rules: Rules::new(settings),
            on: settings.on(Setting::KarmaEnabled),
            test: false,
            cases: BTreeMap::new(),
            second: 0.0,
            news: Vec::new(),
        }
    }

    /// The settings have changed, or the kind of the round. In PvP nobody is judged.
    pub fn set_rules(&mut self, settings: &ServerSettings, pvp: bool) {
        self.rules = Rules::new(settings);
        self.on = settings.on(Setting::KarmaEnabled) && !pvp;
    }

    /// Whether anybody is judged.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Tells the players every change and throws nobody out. Returns whether it does now.
    pub fn toggle_test(&mut self) -> bool {
        self.test = !self.test;
        self.test
    }

    /// Somebody has come, or come back.
    pub fn joined(&mut self, client: u8, record: Record) {
        let case = Case {
            now: Player::default(),
            shown: record.karma,
            memory: Memory::new(record.karma),
            record,
            herpes: false,
        };
        self.cases.insert(client, case);
    }

    /// Somebody has left.
    pub fn left(&mut self, client: u8) -> Record {
        let case = self.cases.remove(&client);
        case.map(|c| c.record).unwrap_or_default()
    }

    /// Lifts somebody to neutral.
    pub fn forgive(&mut self, client: u8) {
        let karma = self.karma(client).max(NEUTRAL);
        self.set(client, karma);
    }

    /// A player's karma.
    #[must_use]
    pub fn karma(&self, client: u8) -> f32 {
        match self.cases.get(&client) {
            Some(c) if self.on && !c.now.immune => c.record.karma,
            _ => BEST,
        }
    }

    /// Sets it.
    pub fn set(&mut self, client: u8, karma: f32) {
        if !self.on {
            return;
        }
        let Some(case) = self.cases.get_mut(&client) else {
            return;
        };
        case.record.karma = karma.clamp(0.0, BEST);
        if (case.record.karma - case.shown).abs() >= STEP {
            case.shown = case.record.karma;
            self.news.push(News::Moved);
        }
    }

    /// What has followed since the last call.
    pub fn take_news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news)
    }

    fn of(&self, character: EntityId) -> Option<u8> {
        let mut cases = self.cases.iter();
        let found = cases.find(|(_, c)| c.now.character == Some(character));
        found.map(|(id, _)| *id)
    }

    fn job(&self, client: u8, job: &str) -> bool {
        let case = self.cases.get(&client);
        case.is_some_and(|c| c.now.job.eq_ignore_ascii_case(job))
    }

    /// What a job's own work counts: double.
    fn twice(&self, client: u8, job: &str) -> f32 {
        if self.job(client, job) { 2.0 } else { 1.0 }
    }

    /// Changes the karma of a player whose character has done something.
    fn adjust(&mut self, client: u8, amount: f32, clown: bool, now: f64, why: &'static str) {
        if !self.on {
            return;
        }
        let amount = if clown { amount * 0.5 } else { amount };
        self.set(client, self.karma(client) + amount);
        let karma = self.karma(client);
        let Some(case) = self.cases.get_mut(&client) else {
            return;
        };
        let memory = &mut case.memory;
        if amount < 0.0 {
            memory.losses.retain(|(at, _)| at + MINUTE >= now);
            let before: f32 = memory.losses.iter().map(|(_, a)| a).sum();
            memory.losses.push_back((now, -amount));
            if !case.herpes && before <= STEEP && before - amount > STEEP {
                self.news.push(News::Steep(client));
            }
        }
        if self.test && (karma - memory.told).abs() > 1.0 {
            self.news.push(News::Told {
                client,
                karma,
                worse: karma < memory.told,
                why,
            });
            (memory.told, memory.told_at) = (karma, now);
        }
    }

    /// A character has done something.
    pub fn deed(&mut self, deed: &Deed, now: f64, dt: f32) {
        if !self.on {
            return;
        }
        let by = self.of(deed.by);
        if let What::Hurt(h) = &deed.what {
            self.hurt(by, deed, h, now);
            return;
        }
        let Some(by) = by else {
            return;
        };
        let r = &self.rules;
        let (amount, why) = match &deed.what {
            What::Hurt(_) => return,
            What::Wall(damage) if *damage > 0.0 => {
                let (per, most) = (r.wall_damage, r.wall_damage_per_second);
                if per <= 0.0 {
                    return;
                }
                let Some(case) = self.cases.get_mut(&by) else {
                    return;
                };
                let walls = &mut case.memory.walls;
                let used = walls[0].max(walls[1]);
                let counted = damage.min(most / per - used);
                if counted <= 0.0 {
                    return;
                }
                walls[0] += counted;
                (-counted * per, "Damaged structures")
            }
            What::Wall(damage) => {
                let gain = -damage * r.wall_repair * self.twice(by, "mechanic");
                (gain, "Repaired structures")
            }
            What::Repaired(amount, skilled) => {
                let factor = if *skilled { 2.0 } else { 1.0 };
                (amount * r.item_repair * factor, "Repaired item")
            }
            What::Unwired(wire) => {
                if let Some(case) = self.cases.get_mut(&by) {
                    case.memory.wires.retain(|(w, _)| w != wire);
                    case.memory.wires.push((*wire, now));
                }
                return;
            }
            What::Extinguished(fires) => (r.fire * dt * *fires as f32, "Extinguished a fire"),
            What::Flora(damage) => (damage * r.flora, "Damaged ballast flora"),
            What::Took { from, bot, weapon } => {
                if *bot && !r.theft_from_bots || r.theft == 0.0 {
                    return;
                }
                let owner = self.of(*from).map_or(NEUTRAL, |o| self.karma(o));
                let low = (r.theft - 10.0).max(0.0);
                let high = r.theft + 10.0 + (10.0 - r.theft).max(0.0);
                let place = ((owner - self.karma(by)) / 50.0).clamp(-1.0, 1.0);
                let guard = *weapon && self.job(by, "securityofficer");
                let amount = low + (place + 1.0) * (high - low) / 2.0;
                let amount = if guard { amount * 0.5 } else { amount };
                (-amount, "Stolen dangerous item")
            }
            What::OxygenInFuel => {
                let (each, most, grows) = (r.oxygen, r.oxygen_most, r.oxygen_grows);
                let Some(case) = self.cases.get_mut(&by) else {
                    return;
                };
                let times = if grows {
                    case.memory.oxygen as f32
                } else {
                    1.0
                };
                case.memory.oxygen += 1;
                let why = "Put an oxygen tank inside a welding tool";
                (-(each * times).min(most), why)
            }
            What::Overheating => (-r.overheating * dt, "Caused reactor to overheat"),
            What::MeltedDown => (-r.meltdown, "Caused a reactor meltdown"),
        };
        self.adjust(by, amount, deed.clown, now, why);
    }

    /// §3.1 from step 4 on.
    fn hurt(&mut self, by: Option<u8>, deed: &Deed, h: &Hurt, now: f64) {
        let (mut damage, mut stun) = (h.damage, h.stun);
        let target = self.of(h.target);
        if damage > 0.0
            && let Some(case) = target.and_then(|t| self.cases.get_mut(&t))
        {
            case.memory.attacks.insert(deed.by, now);
        }
        let Some(by) = by else {
            return;
        };
        let attacks = self.cases.get(&by).map(|c| &c.memory.attacks);
        let last = attacks.and_then(|a| a.get(&h.target));
        if last.is_some_and(|at| *at > now - self.rules.retaliation) {
            damage = damage.min(0.0);
            stun = 0.0;
        }
        if h.clown {
            damage *= 0.5;
            stun *= 0.5;
        }
        if damage > 0.0 && h.aims {
            damage *= 0.5;
            stun *= 0.5;
        }
        if damage > 0.0
            && let Some(target) = target
        {
            damage *= (self.karma(target) / NEUTRAL).clamp(0.0, 1.0);
        }
        if h.enemies {
            if damage > 0.0 {
                let gain = damage * self.rules.enemy * self.twice(by, "securityofficer");
                self.adjust(by, gain, deed.clown, now, "Damaged enemy");
            }
            return;
        }
        if stun > 0.0 {
            self.stunned(by, stun, deed.clown, now);
        }
        if damage > 0.0 {
            let loss = -damage * self.rules.friend;
            self.adjust(by, loss, deed.clown, now, "Damaged friendly");
        } else if damage < 0.0 {
            let gain = -damage * self.rules.heal * self.twice(by, "medicaldoctor");
            self.adjust(by, gain, deed.clown, now, "Healed friendly");
        }
    }

    fn stunned(&mut self, by: u8, stun: f32, clown: bool, now: f64) {
        let (each, threshold) = (self.rules.stun, self.rules.stun_threshold);
        let Some(case) = self.cases.get_mut(&by) else {
            return;
        };
        let memory = &mut case.memory;
        memory.stuns.push((now, stun));
        let [first, second, ..] = memory.stuns[..] else {
            return;
        };
        // Matches original behaviour: the first one is measured against the time until the second.
        let mut rate = first.1 / (second.0 - first.0) as f32;
        for pair in memory.stuns.windows(2) {
            rate += pair[1].1 / (pair[1].0 - pair[0].0) as f32;
        }
        if rate > threshold || memory.stun_factor > 1.0 {
            let loss = -each * memory.stun_factor;
            memory.stun_factor *= 2.0;
            self.adjust(by, loss, clown, now, "Stunned friendly");
        }
    }

    /// The spam filter has stopped somebody.
    pub fn spammed(&mut self, client: u8, now: f64) {
        self.set(client, self.karma(client) - self.rules.spam);
        self.warn(client, now);
    }

    /// Time goes by in a round. `players` are all clients.
    pub fn tick(&mut self, players: &[(u8, Player)], now: f64, dt: f32) {
        for (id, player) in players {
            if let Some(case) = self.cases.get_mut(id) {
                case.now = player.clone();
            }
        }
        if !self.on {
            return;
        }
        for (id, player) in players {
            if player.character.is_some() {
                self.live(*id, player, now, dt);
            }
            if self.karma(*id) < self.rules.out && !player.owner {
                self.out(*id);
            }
        }
        if now < self.second {
            return;
        }
        self.second = now + 1.0;
        for (id, _) in players {
            let retaliation = self.rules.retaliation;
            if let Some(case) = self.cases.get_mut(id) {
                let m = &mut case.memory;
                m.walls = [0.0, m.walls[0]];
                m.stuns.retain(|(at, _)| at + MINUTE >= now);
                if m.stuns.is_empty() {
                    m.stun_factor = 1.0;
                }
                m.attacks.retain(|_, at| *at >= now - retaliation);
            }
            self.warn(*id, now);
        }
    }

    /// §4 for somebody who has a living character.
    fn live(&mut self, id: u8, player: &Player, now: f64, dt: f32) {
        let karma = self.karma(id);
        let r = &self.rules;
        if karma > r.decay_above {
            self.set(id, karma - r.decay * dt);
        } else if karma < r.increase_below {
            self.set(id, karma + r.increase * dt);
        }
        let allowed = self.rules.wires;
        let mut cut = false;
        if let Some(case) = self.cases.get_mut(&id) {
            let wires = &mut case.memory.wires;
            if wires.len() > allowed {
                wires.drain(..wires.len() - allowed);
                cut = wires.iter().all(|(_, at)| now - at < MINUTE);
            }
        }
        if cut {
            let factor = if self.job(id, "engineer") { 0.5 } else { 1.0 };
            let loss = -self.rules.wire * factor;
            self.adjust(
                id,
                loss,
                player.clown,
                now,
                "Disconnected excessive number of wires",
            );
        }
        if player.steers && self.job(id, "captain") {
            let gain = self.rules.steering * dt;
            self.adjust(id, gain, player.clown, now, "Steering the sub");
        }
    }

    fn warn(&mut self, id: u8, now: f64) {
        let karma = self.karma(id);
        let line = self.rules.out + self.rules.warning;
        if self.test || !self.on {
            return;
        }
        if let Some(case) = self.cases.get_mut(&id) {
            let m = &mut case.memory;
            if now >= m.told_at + WARNING_GAP && m.told >= line && karma < line {
                (m.told, m.told_at) = (karma, now);
                self.news.push(News::Warned(id));
            }
        }
    }

    fn out(&mut self, id: u8) {
        if self.test {
            self.set(id, NEUTRAL);
            return;
        }
        let most = self.rules.kicks;
        if let Some(case) = self.cases.get_mut(&id) {
            case.record.kicks += 1;
            let ban = case.record.kicks > most;
            self.news.push(News::Out { client: id, ban });
        }
        self.forgive(id);
    }

    /// How strong a player's space herpes shall be: in steps, so that nobody can read their karma
    /// off it. The log hears of heavy losses only from those without.
    pub fn herpes(&mut self, client: u8) -> f32 {
        let karma = self.karma(client);
        let h = self.rules.herpes;
        let strength = if karma < h * 0.5 {
            100.0
        } else if karma < h * 0.75 {
            60.0
        } else if karma < h {
            30.0
        } else {
            0.0
        };
        if let Some(case) = self.cases.get_mut(&client) {
            case.herpes = strength > 0.0;
        }
        strength
    }

    /// A round is over.
    pub fn round_ended(&mut self) {
        if !self.rules.reset {
            return;
        }
        let ids: Vec<u8> = self.cases.keys().copied().collect();
        for id in ids {
            self.forgive(id);
            let karma = self.karma(id);
            if let Some(case) = self.cases.get_mut(&id) {
                case.memory = Memory::new(karma);
            }
        }
    }
}

#[cfg(test)]
mod tests;
