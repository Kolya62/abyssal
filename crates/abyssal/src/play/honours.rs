// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The one place that tells Steam what the player has achieved.
//!
//! Rules: `docs/specs/achievements.md` §1, §6, §7. Whoever has cheated earns nothing until the game
//! is started anew, and nothing is told if the player does not want it.

use std::time::Duration;

use abyssal_net::honours::{Growth, Number};
use abyssal_sim::sim::feats::{Feat, kilometres, known};

use super::steam::Seat;

/// The name of the end of the campaign.
const CAMPAIGN: &str = "campaigncompleted";

/// What keeps the player's achievements from Steam.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Rules {
    /// The player wants them.
    pub wanted: bool,
    /// Somebody has cheated since the game was started.
    pub cheated: bool,
    /// The start of the game has been counted.
    pub counted: bool,
}

/// What Steam calls a number.
fn steam_name(number: Number) -> &'static str {
    match number {
        Number::Launches => "gamelaunchcount",
        Number::Monsters => "monsterskilled",
        Number::Humans => "humanskilled",
        Number::Kilometres => "kmstraveled",
        Number::EditorHours => "hoursineditor",
        Number::Metres => "meterstraveled",
        Number::EditorMinutes => "minutesineditor",
    }
}

impl Seat {
    /// Whether the player wants achievements. The start of the game counts once Steam runs.
    pub fn want_honours(&mut self, wanted: bool) {
        self.rules.wanted = wanted;
        if wanted && !self.rules.counted && self.steam().is_some() {
            self.rules.counted = true;
            self.grow(Growth {
                number: Number::Launches,
                amount: 1.0,
            });
            self.store();
        }
    }

    /// Somebody has cheated: there are no achievements until the game is started anew. True the
    /// first time.
    pub fn cheated(&mut self) -> bool {
        let first = !std::mem::replace(&mut self.rules.cheated, true);
        if first {
            tracing::info!("cheats are on: no achievements until the game is started again");
        }
        first
    }

    /// Whether Steam may be told.
    fn open(&self) -> bool {
        self.rules.wanted && !self.rules.cheated
    }

    /// The player has earned an achievement.
    pub fn honour(&self, name: &str) {
        let Some(name) = known(name) else {
            return;
        };
        if !self.open() {
            tracing::debug!("the achievement {name} is not told to Steam");
            return;
        }
        if let Some(steam) = self.steam() {
            tracing::debug!("the achievement {name}");
            steam.achieve(name.to_owned());
        }
    }

    /// The campaign has come to its end.
    pub fn campaign_completed(&self) {
        self.honour(CAMPAIGN);
    }

    /// A number has grown.
    pub fn grow(&self, growth: Growth) {
        // A server can say anything.
        let sound = growth.amount.is_finite() && growth.amount > 0.0;
        if let Some(steam) = self.steam().filter(|_| sound && self.open()) {
            steam.add_to_number(steam_name(growth.number).to_owned(), growth.amount);
        }
    }

    /// The submarine editor was open for so long.
    pub fn edited(&self, time: Duration) {
        self.grow(Growth {
            number: Number::EditorHours,
            amount: time.as_secs_f32() / 3600.0,
        });
        self.store();
    }

    /// The numbers that have changed are to reach Steam now.
    pub fn store(&self) {
        if let Some(steam) = self.steam().filter(|_| self.open()) {
            steam.store_numbers();
        }
    }

    /// What the player has done in a round of their own.
    pub fn feats(&self, feats: &[Feat]) {
        for feat in feats {
            let (number, amount) = match feat {
                Feat::Achievement { name, .. } => {
                    self.honour(name);
                    continue;
                }
                Feat::Kill { human: true, .. } => (Number::Humans, 1.0),
                Feat::Kill { human: false, .. } => (Number::Monsters, 1.0),
                Feat::Travelled(width) => (Number::Kilometres, kilometres(*width)),
            };
            self.grow(Growth { number, amount });
        }
    }
}

#[cfg(test)]
mod tests {
    use abyssal_sim::EntityId;
    use abyssal_sim::sim::feats::Share;
    use abyssal_steam::fake::{FakeNetwork, Records};
    use abyssal_steam::{NumberKind, Steam, SteamId, Worker};

    use super::*;

    const ME: SteamId = SteamId(76_561_197_960_266_111);

    fn seat() -> (FakeNetwork, Seat, Worker) {
        let net = FakeNetwork::new();
        net.set_records(
            &["healcrit", "campaigncompleted"],
            &[
                ("gamelaunchcount", NumberKind::Whole),
                ("monsterskilled", NumberKind::Whole),
                ("kmstraveled", NumberKind::Fraction),
                ("hoursineditor", NumberKind::Fraction),
            ],
        );
        let (steam, worker) = Steam::by_hand(Box::new(net.account(ME, "Ann")));
        (net, Seat::with(steam), worker)
    }

    fn healed() -> Feat {
        Feat::Achievement {
            name: "healcrit",
            to: Share::Everybody,
        }
    }

    #[test]
    fn a_round_is_told_to_steam() {
        let (net, mut seat, mut worker) = seat();
        seat.want_honours(true);
        // Told again when the settings change, but the start counts once.
        seat.want_honours(true);
        worker.turn();
        assert_eq!(net.records(ME).numbers["gamelaunchcount"], 1.0);

        let kill = Feat::Kill {
            by: EntityId(7),
            human: false,
        };
        // 100 pixels are a metre.
        seat.feats(&[healed(), kill, Feat::Travelled(200_000)]);
        seat.store();
        seat.edited(Duration::from_secs(1800));
        seat.campaign_completed();
        seat.honour("nothing of the kind");
        worker.turn();
        let has = net.records(ME);
        assert_eq!(
            Vec::from_iter(&has.achievements),
            ["campaigncompleted", "healcrit"]
        );
        assert_eq!(has.numbers["monsterskilled"], 1.0);
        assert_eq!(has.numbers["kmstraveled"], 2.0);
        assert_eq!(has.numbers["hoursineditor"], 0.5);
    }

    #[test]
    fn nothing_is_told_without_the_wish_or_after_cheating() {
        let (net, mut seat, mut worker) = seat();
        let all = |seat: &Seat| {
            seat.feats(&[healed(), Feat::Travelled(200_000)]);
            seat.edited(Duration::from_secs(1800));
            seat.campaign_completed();
        };
        seat.want_honours(false);
        all(&seat);
        worker.turn();
        assert_eq!(net.records(ME), Records::default());

        assert!(seat.cheated() && !seat.cheated());
        seat.want_honours(true);
        all(&seat);
        worker.turn();
        assert_eq!(net.records(ME), Records::default());
    }

    #[test]
    fn a_server_cannot_say_just_anything() {
        let (net, mut seat, mut worker) = seat();
        seat.want_honours(true);
        for amount in [f32::NAN, f32::INFINITY, -5.0, 0.0] {
            let number = Number::Monsters;
            seat.grow(Growth { number, amount });
        }
        seat.store();
        worker.turn();
        assert!(!net.records(ME).numbers.contains_key("monsterskilled"));
    }
}
