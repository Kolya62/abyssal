// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Two teams: who plays in which, how the lobby keeps them equal, and which submarine is whose.
//!
//! Rules: `docs/specs/net-pvp.md` §1, §2.

use abyssal_content::jobs::Team;

use super::{Client, Phase, ServerSession};
use crate::chat::ChatMessageType;
use crate::client_list::CharacterTeamType;
use crate::duel::{TEAMS, is_duel};
use crate::round_messages::SubRef;
use crate::server_settings::Setting;
use crate::transport::Datagram;

/// Seconds the players of a lobby have to make the teams equal by themselves.
const COUNTDOWN: f64 = 10.0;
/// The countdown is told again every this many seconds.
const COUNTDOWN_NEWS: i32 = 5;
/// The names of the teams.
const TEAM_NAMES: [&str; 2] = ["teampreference.team1", "teampreference.team2"];

/// The state of the balance.
#[derive(Debug, Default)]
pub(super) struct Teams {
    /// When players are moved.
    balance_at: Option<f64>,
    /// The last whole second that was looked at.
    seconds: i32,
}

/// The place of a team in lists of two.
pub(super) fn index(team: Team) -> Option<usize> {
    TEAMS.iter().position(|t| *t == team)
}

/// The team a client would like, by its number.
pub(super) fn wished(client: &Client) -> Team {
    match client.preferred_team {
        1 => Team::Team1,
        2 => Team::Team2,
        _ => Team::None,
    }
}

pub(super) fn shown(team: Team) -> CharacterTeamType {
    match team {
        Team::Team1 => CharacterTeamType::Team1,
        Team::Team2 => CharacterTeamType::Team2,
        _ => CharacterTeamType::None,
    }
}

impl<S: Datagram> ServerSession<S> {
    /// The next round is one of two teams.
    pub(super) fn duel_chosen(&self) -> bool {
        is_duel(self.settings.text(Setting::GameModeIdentifier))
    }

    /// The round that runs or is being made is one of two teams.
    pub(super) fn duel_runs(&self) -> bool {
        match &self.phase {
            Phase::Lobby => false,
            Phase::Asking { start, .. } | Phase::Building(start) => is_duel(&start.mode),
            Phase::Round(r) => is_duel(&r.start.mode),
        }
    }

    /// The clients who play, by their place.
    fn playing(&self) -> Vec<usize> {
        let spectating = self.settings.on(Setting::AllowSpectating);
        (0..self.clients.len())
            .filter(|&k| {
                let c = &self.clients[k];
                !c.afk && !(c.spectate && (spectating || c.owner))
            })
            .collect()
    }

    /// How many play in each team.
    pub(super) fn team_sizes(&self) -> [usize; 2] {
        let playing = self.playing();
        TEAMS.map(|t| {
            playing
                .iter()
                .filter(|&&k| self.clients[k].team == t)
                .count()
        })
    }

    /// The team a client is shown in.
    pub(super) fn shown_team(&self, client: &Client) -> CharacterTeamType {
        let in_round = matches!(self.phase, Phase::Round(_));
        if self.duel_runs() || (self.duel_chosen() && !in_round) {
            shown(client.team)
        } else if in_round {
            CharacterTeamType::Team1
        } else {
            CharacterTeamType::None
        }
    }

    /// A text of the game for everybody, in their own languages.
    fn tell_teams(&mut self, key: &str, variables: &[(&str, &str)]) {
        let text = { variables.iter() }.fold(key.to_owned(), |text, (name, value)| {
            format!("{text}~{name}={value}")
        });
        self.tell_all(ChatMessageType::Server, &text, None);
    }

    /// Makes the teams anew from what the players want. `force`: the round begins, so everybody
    /// gets one, and nobody is asked any more whether they want to change sides.
    pub(super) fn make_teams(&mut self, force: bool) {
        let playing = self.playing();
        let mut open = Vec::new();
        for &k in &playing {
            let wish = wished(&self.clients[k]);
            if wish == Team::None {
                open.push(k);
            } else {
                self.clients[k].team = wish;
            }
        }
        if force && !open.is_empty() {
            self.tell_teams("PvP.WithoutTeamWillBeRandomlyAssigned", &[]);
            for &k in &open {
                self.clients[k].team = Team::None;
            }
            while !open.is_empty() {
                let k = open.swap_remove(self.rng.usize(..open.len()));
                let [a, b] = self.team_sizes();
                self.clients[k].team = TEAMS[usize::from(a >= b)];
            }
        }
        let most =
            usize::try_from(self.settings.int(Setting::PvpAutoBalanceThreshold)).unwrap_or(0);
        let [a, b] = self.team_sizes();
        if most == 0 || a.abs_diff(b) <= most {
            self.cancel_balance();
        } else if force {
            self.balance(most);
        } else if self
            .settings
            .is(Setting::PvpTeamSelectionMode, "PlayerChoice")
            && self.teams.balance_at.is_none()
        {
            let bigger = format!("§{}", TEAM_NAMES[usize::from(b > a)]);
            let number = (a.abs_diff(b) - most).to_string();
            let seconds = COUNTDOWN.to_string();
            self.tell_teams(
                "AutoBalance.CountdownStarted",
                &[
                    ("[teamname]", &bigger),
                    ("[numberplayers]", &number),
                    ("[numberseconds]", &seconds),
                ],
            );
            self.teams = Teams {
                balance_at: Some(self.now + COUNTDOWN),
                seconds: COUNTDOWN as i32,
            };
        }
        self.list_id = self.list_id.wrapping_add(1);
    }

    /// Moves players until the teams differ by no more than `most`.
    fn balance(&mut self, most: usize) {
        self.tell_teams("AutoBalance.Activating", &[]);
        loop {
            let [a, b] = self.team_sizes();
            if a.abs_diff(b) <= most {
                break;
            }
            let to = usize::from(a > b);
            let mut bigger = self.playing();
            bigger.retain(|&k| self.clients[k].team == TEAMS[1 - to]);
            if bigger.is_empty() {
                break;
            }
            let k = bigger[self.rng.usize(..bigger.len())];
            let client = &mut self.clients[k];
            client.team = TEAMS[to];
            client.preferred_team = to as u8 + 1;
            let name = client.name.clone();
            let team = format!("§{}", TEAM_NAMES[to]);
            let variables = [("[clientname]", &*name), ("[teamname]", &*team)];
            self.tell_teams("AutoBalance.PlayerMoved", &variables);
        }
        self.teams.balance_at = None;
        self.list_id = self.list_id.wrapping_add(1);
    }

    fn cancel_balance(&mut self) {
        if self.teams.balance_at.take().is_some() {
            self.tell_teams("AutoBalance.CountdownCancelled", &[]);
        }
    }

    /// Something has changed in the lobby that the teams depend on.
    pub(super) fn teams_changed(&mut self) {
        if matches!(self.phase, Phase::Lobby) {
            if self.duel_chosen() {
                self.make_teams(false);
            } else {
                self.cancel_balance();
            }
        }
    }

    /// Counts down to the balance, and gives a team to those who come into a running round.
    pub(super) fn step_teams(&mut self) {
        if matches!(self.phase, Phase::Round(_)) && self.duel_runs() {
            for k in self.playing() {
                if self.clients[k].team == Team::None {
                    self.join_team(k);
                }
                let (id, team) = (self.clients[k].id, self.clients[k].team);
                if let Phase::Round(running) = &mut self.phase {
                    running.round.set_team(id, team);
                }
            }
        } else if matches!(self.phase, Phase::Round(_)) {
            for client in &mut self.clients {
                client.team = Team::Team1;
            }
        }
        let Some(at) = self.teams.balance_at else {
            return;
        };
        if !matches!(self.phase, Phase::Lobby) || !self.duel_chosen() {
            self.cancel_balance();
            return;
        }
        let left = at - self.now;
        if left <= 0.0 {
            let most = self.settings.int(Setting::PvpAutoBalanceThreshold);
            self.balance(usize::try_from(most).unwrap_or(0).max(1));
            return;
        }
        let seconds = left.ceil() as i32;
        if seconds < self.teams.seconds {
            self.teams.seconds = seconds;
            if seconds % COUNTDOWN_NEWS == 0 {
                let text = seconds.to_string();
                self.tell_teams("AutoBalance.CountdownRemaining", &[("[number]", &text)]);
            }
        }
    }

    /// Somebody without a team comes into a running round.
    fn join_team(&mut self, k: usize) {
        let sizes = self.team_sizes();
        let most =
            usize::try_from(self.settings.int(Setting::PvpAutoBalanceThreshold)).unwrap_or(0);
        let coin = usize::from(self.rng.bool());
        let to = join(sizes, index(wished(&self.clients[k])), most, coin);
        self.clients[k].team = TEAMS[to];
        self.list_id = self.list_id.wrapping_add(1);
    }

    /// Everybody's team for the round that is about to begin.
    pub(super) fn teams_of_the_round(&mut self) {
        // The players may have voted for another mode.
        self.karma_rules_changed();
        if self.duel_chosen() {
            self.make_teams(true);
        } else {
            for client in &mut self.clients {
                client.team = Team::Team1;
            }
        }
    }

    /// The submarine of the second team in the next round: its own, else that of the first.
    pub(super) fn enemy_of_the_round(&self) -> Option<SubRef> {
        self.duel_chosen()
            .then(|| self.enemy.clone().unwrap_or_else(|| self.sub.clone()))
    }

    /// Chooses the submarine of the second team by its name.
    pub fn set_enemy_sub(&mut self, name: &str) {
        self.enemy = self.subs.by_name(name).map(|s| s.reference());
        self.lobby_changed();
    }

    /// The submarines the teams want, by the votes of each.
    pub(super) fn apply_team_votes(&mut self, votes: [Option<String>; 2]) {
        let known = |name: &String| Some(self.subs.by_name(name)?.reference());
        let [first, second] = votes.map(|v| v.as_ref().and_then(known));
        if let Some(sub) = first.as_ref().or(second.as_ref()) {
            self.sub = sub.clone();
        }
        self.enemy = second;
    }
}

/// The team (0 or 1) somebody joins who comes late: the wished one if the teams may differ that
/// much, else the smaller one; `coin` decides where nothing else does.
fn join(sizes: [usize; 2], wish: Option<usize>, most: usize, coin: usize) -> usize {
    let smaller = usize::from(sizes[0] >= sizes[1]);
    match wish {
        None if sizes[0] == sizes[1] => coin,
        None => smaller,
        Some(wish) => {
            let mut then = sizes;
            then[wish] += 1;
            if most == 0 || then[0].abs_diff(then[1]) <= most {
                wish
            } else {
                smaller
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn who_comes_late_does_not_make_the_teams_uneven() {
        assert_eq!(join([2, 1], None, 1, 0), 1);
        assert_eq!(join([1, 2], None, 1, 1), 0);
        assert_eq!(join([2, 2], None, 1, 1), 1);
        assert_eq!(join([2, 2], Some(0), 1, 1), 0, "one more is allowed");
        assert_eq!(join([3, 2], Some(0), 1, 1), 1, "two more are not");
        assert_eq!(join([9, 2], Some(0), 0, 1), 0, "anything goes");
    }
}
