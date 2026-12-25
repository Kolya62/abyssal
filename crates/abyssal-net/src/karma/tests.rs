// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use super::*;
use crate::server_settings::Value;

const ANN: EntityId = EntityId(10);
const BOB: EntityId = EntityId(20);
const BOT: EntityId = EntityId(30);

/// Ann (client 1) and Bob (client 2), judged by the rules' own defaults.
struct Court {
    judge: Judge,
    settings: ServerSettings,
    players: Vec<(u8, Player)>,
    now: f64,
}

impl Court {
    fn new() -> Self {
        let mut settings = ServerSettings::default();
        settings.set(Setting::KarmaEnabled, Value::Bool(true));
        let mut judge = Judge::new(&settings);
        judge.joined(1, Record::default());
        judge.joined(2, Record::default());
        let player = |character, job: &str| Player {
            character: Some(character),
            job: job.to_owned(),
            ..Player::default()
        };
        let players = vec![(1, player(ANN, "assistant")), (2, player(BOB, "assistant"))];
        let mut court = Self {
            judge,
            settings,
            players,
            now: 100.0,
        };
        court.pass(0.0);
        court.judge.take_news();
        court
    }

    fn rule(&mut self, setting: Setting, value: Value) {
        self.settings.set(setting, value);
        self.judge.set_rules(&self.settings, false);
    }

    /// Lets time go by without anybody's karma mending or fading.
    fn pass(&mut self, seconds: f64) {
        self.now += seconds;
        self.judge.tick(&self.players, self.now, 0.0);
    }

    fn does(&mut self, by: EntityId, what: What) {
        let deed = Deed {
            by,
            clown: false,
            what,
        };
        self.judge.deed(&deed, self.now, 0.5);
    }

    fn start_at(&mut self, ann: f32, bob: f32) {
        self.judge.set(1, ann);
        self.judge.set(2, bob);
        self.judge.take_news();
    }

    #[track_caller]
    fn stands(&self, ann: f32, bob: f32) {
        let (a, b) = (self.judge.karma(1), self.judge.karma(2));
        assert!((a - ann).abs() < 1e-3 && (b - bob).abs() < 1e-3, "{a} {b}");
    }
}

fn blow(target: EntityId, damage: f32) -> Hurt {
    Hurt {
        target,
        damage,
        stun: 0.0,
        enemies: false,
        clown: false,
        aims: false,
    }
}

#[test]
fn hurting_friends_costs_and_healing_pays() {
    let mut c = Court::new();
    c.start_at(60.0, 60.0);
    c.does(ANN, What::Hurt(blow(BOB, 20.0)));
    c.stands(55.0, 60.0);
    // Bob may hit back for two minutes.
    c.does(BOB, What::Hurt(blow(ANN, 20.0)));
    c.stands(55.0, 60.0);
    c.pass(121.0);
    c.does(BOB, What::Hurt(blow(ANN, 20.0)));
    c.stands(55.0, 55.0);
    c.does(ANN, What::Hurt(blow(BOB, -10.0)));
    c.stands(57.0, 55.0);
    c.players[0].1.job = "MedicalDoctor".to_owned();
    c.pass(0.0);
    c.does(ANN, What::Hurt(blow(BOB, -10.0)));
    c.stands(61.0, 55.0);
}

#[test]
fn some_targets_weigh_less() {
    let mut c = Court::new();
    c.start_at(80.0, 25.0);
    // Half, because Bob's own karma is half of what is neutral.
    c.does(ANN, What::Hurt(blow(BOB, 16.0)));
    c.stands(78.0, 25.0);
    let clown = Hurt {
        clown: true,
        aims: true,
        ..blow(BOT, 16.0)
    };
    c.does(ANN, What::Hurt(clown));
    c.stands(77.0, 25.0);
    // Clowns themselves are taken half as seriously.
    let deed = Deed {
        by: ANN,
        clown: true,
        what: What::MeltedDown,
    };
    c.judge.deed(&deed, c.now, 0.5);
    c.stands(62.0, 25.0);
}

#[test]
fn enemies_are_fair_game() {
    let mut c = Court::new();
    c.start_at(50.0, 50.0);
    let enemy = |damage| {
        What::Hurt(Hurt {
            enemies: true,
            stun: 5.0,
            ..blow(BOT, damage)
        })
    };
    c.does(ANN, enemy(30.0));
    c.stands(53.0, 50.0);
    c.does(ANN, enemy(-30.0));
    c.stands(53.0, 50.0);
    c.players[0].1.job = "securityofficer".to_owned();
    c.pass(0.0);
    c.does(ANN, enemy(30.0));
    c.stands(59.0, 50.0);
}

#[test]
fn stunning_again_and_again_costs_more_and_more() {
    let mut c = Court::new();
    c.start_at(60.0, 60.0);
    let stun = What::Hurt(Hurt {
        stun: 2.0,
        ..blow(BOT, 0.0)
    });
    c.does(ANN, stun.clone());
    c.stands(60.0, 60.0);
    c.pass(5.0);
    // 2 ÷ 5 + 2 ÷ 5 per second.
    c.does(ANN, stun.clone());
    c.stands(59.75, 60.0);
    c.pass(5.0);
    c.does(ANN, stun.clone());
    c.stands(59.25, 60.0);
    // A minute without one, and it starts over.
    c.pass(62.0);
    c.does(ANN, stun.clone());
    c.pass(30.0);
    c.does(ANN, stun);
    c.stands(59.25, 60.0);
}

#[test]
fn walls_cost_no_more_than_so_much_in_a_second() {
    let mut c = Court::new();
    c.start_at(90.0, 90.0);
    c.does(ANN, What::Wall(100.0));
    c.stands(80.0, 90.0);
    c.does(ANN, What::Wall(100.0));
    c.stands(75.0, 90.0);
    c.does(ANN, What::Wall(100.0));
    c.stands(75.0, 90.0);
    // The second before still counts.
    c.pass(1.0);
    c.does(ANN, What::Wall(10.0));
    c.stands(75.0, 90.0);
    c.pass(1.0);
    c.does(ANN, What::Wall(10.0));
    c.stands(74.0, 90.0);
    c.does(ANN, What::Wall(-40.0));
    c.stands(76.0, 90.0);
}

#[test]
fn work_pays() {
    let mut c = Court::new();
    c.start_at(50.0, 50.0);
    c.does(ANN, What::Repaired(100.0, false));
    c.stands(53.0, 50.0);
    c.does(ANN, What::Repaired(100.0, true));
    c.stands(59.0, 50.0);
    c.does(ANN, What::Extinguished(2));
    c.stands(60.0, 50.0);
    c.does(ANN, What::Flora(20.0));
    c.stands(61.0, 50.0);
    c.does(ANN, What::Overheating);
    c.stands(60.75, 50.0);
    // Nobody's bot is judged.
    c.does(BOT, What::MeltedDown);
    c.stands(60.75, 50.0);
}

#[test]
fn stealing_costs_by_who_is_robbed() {
    let mut c = Court::new();
    let took = |from, bot, weapon| What::Took { from, bot, weapon };
    c.start_at(80.0, 80.0);
    c.does(ANN, took(BOB, false, false));
    c.stands(65.0, 80.0);
    c.start_at(30.0, 80.0);
    c.does(ANN, took(BOB, false, false));
    c.stands(5.0, 80.0);
    c.start_at(100.0, 50.0);
    c.does(ANN, took(BOB, false, false));
    c.stands(95.0, 50.0);
    c.does(ANN, took(BOT, true, true));
    c.stands(95.0, 50.0);
    c.rule(Setting::DangerousItemStealBots, Value::Bool(true));
    c.start_at(50.0, 50.0);
    c.players[0].1.job = "securityofficer".to_owned();
    c.pass(0.0);
    c.does(ANN, took(BOT, true, true));
    c.stands(42.5, 50.0);
    c.does(ANN, took(BOT, true, false));
    // A card is a card for an officer as well: 15 + 1.5 for the difference to a bot's 50.
    c.stands(26.0, 50.0);
}

#[test]
fn wires_and_oxygen() {
    let mut c = Court::new();
    c.start_at(90.0, 90.0);
    for i in 0..5 {
        c.does(ANN, What::Unwired(EntityId(100 + i)));
        c.does(ANN, What::Unwired(EntityId(100)));
        c.pass(1.0);
    }
    c.stands(90.0, 90.0);
    c.does(ANN, What::Unwired(EntityId(105)));
    c.pass(1.0);
    c.stands(84.0, 90.0);
    c.pass(1.0);
    c.stands(84.0, 90.0);
    c.pass(80.0);
    c.does(ANN, What::Unwired(EntityId(106)));
    c.pass(1.0);
    c.stands(84.0, 90.0);
    for lost in [0.0, 5.0, 15.0] {
        c.does(BOB, What::OxygenInFuel);
        c.stands(84.0, 90.0 - lost);
    }
}

#[test]
fn time_mends_and_fades() {
    let mut c = Court::new();
    c.start_at(60.0, 20.0);
    c.judge.tick(&c.players, c.now, 10.0);
    c.stands(59.0, 21.5);
    c.players[0].1.job = "captain".to_owned();
    c.players[0].1.steers = true;
    c.judge.tick(&c.players, c.now, 10.0);
    c.stands(59.5, 23.0);
    // The dead stay as they are.
    c.players[1].1.character = None;
    c.judge.tick(&c.players, c.now, 10.0);
    c.stands(60.0, 23.0);
}

#[test]
fn a_warning_then_the_door() {
    let mut c = Court::new();
    c.rule(Setting::KickBanThreshold, Value::Float(5.0));
    c.rule(Setting::KicksBeforeBan, Value::Int(1));
    c.start_at(12.0, 90.0);
    c.pass(10.0);
    assert_eq!(c.judge.take_news(), [News::Warned(1)]);
    c.pass(10.0);
    assert_eq!(c.judge.take_news(), []);
    c.judge.set(1, 3.0);
    c.pass(0.1);
    let out = |ban| News::Out { client: 1, ban };
    assert!(c.judge.take_news().contains(&out(false)));
    c.stands(50.0, 90.0);
    // They come back with what they had, and are banned the next time.
    let record = c.judge.left(1);
    c.judge.joined(1, record);
    c.judge.set(1, 0.0);
    c.pass(0.1);
    assert!(c.judge.take_news().contains(&out(true)));
    // The owner stays, whatever they do.
    c.players[0].1.owner = true;
    c.judge.set(1, 0.0);
    c.pass(0.1);
    assert!(
        !c.judge
            .take_news()
            .iter()
            .any(|n| matches!(n, News::Out { .. }))
    );
}

#[test]
fn herpes_comes_in_steps() {
    let mut c = Court::new();
    for (karma, strength) in [(40.0, 0.0), (39.0, 30.0), (29.0, 60.0), (19.0, 100.0)] {
        c.judge.set(1, karma);
        assert_eq!(c.judge.herpes(1), strength, "{karma}");
    }
}

#[test]
fn without_the_system_everybody_is_best() {
    let mut c = Court::new();
    c.start_at(20.0, 20.0);
    c.players[1].1.immune = true;
    c.pass(0.0);
    c.stands(20.0, 100.0);
    c.judge.set_rules(&c.settings, true);
    c.stands(100.0, 100.0);
    c.does(ANN, What::MeltedDown);
    c.judge.set_rules(&c.settings, false);
    c.stands(20.0, 100.0);
}

#[test]
fn a_round_ends_and_the_clients_hear_of_large_steps() {
    let mut c = Court::new();
    c.judge.set(1, 95.0);
    assert_eq!(c.judge.take_news(), []);
    c.judge.set(1, 90.0);
    assert_eq!(c.judge.take_news(), [News::Moved]);
    c.start_at(10.0, 90.0);
    c.does(ANN, What::Hurt(blow(BOB, 1.0)));
    c.judge.round_ended();
    c.stands(50.0, 90.0);
    // Forgotten who started it.
    c.does(BOB, What::Hurt(blow(ANN, 4.0)));
    c.stands(50.0, 89.0);
}

#[test]
fn losing_much_at_once_is_noted_once() {
    let mut c = Court::new();
    c.does(ANN, What::MeltedDown);
    let steep = |n: &Vec<News>| n.contains(&News::Steep(1));
    assert!(steep(&c.judge.take_news()));
    c.does(ANN, What::MeltedDown);
    assert!(!steep(&c.judge.take_news()));
}

#[test]
fn the_test_mode_tells_everything_and_throws_nobody_out() {
    let mut c = Court::new();
    assert!(c.judge.toggle_test());
    c.does(ANN, What::MeltedDown);
    let news = c.judge.take_news();
    let told = News::Told {
        client: 1,
        karma: 70.0,
        worse: true,
        why: "Caused a reactor meltdown",
    };
    assert!(news.contains(&told), "{news:?}");
    c.judge.set(1, 0.0);
    c.pass(0.1);
    c.stands(50.0, 100.0);
}
