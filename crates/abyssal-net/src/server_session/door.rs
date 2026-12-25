// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Throwing players out of a [`ServerSession`], keeping them out, and letting them in again.
//!
//! Rules: `docs/specs/net-admin.md` §2, §3.

use super::*;
use crate::bans::Ban;
use crate::who::{Account, Who};

/// The most players that are remembered after they have left.
const MOST_GONE: usize = 200;

/// Somebody who has left.
#[derive(Debug, Clone)]
pub(super) struct Gone {
    name: String,
    /// As they are banned.
    marks: Vec<Who>,
    /// The clients who have voted against them.
    kick: Vec<u8>,
}

/// By what a player is known again: their account, else the address, or the name where every address
/// is this machine's.
pub(super) fn mark(who: &Identity, name: &str) -> Who {
    let best = who.best();
    if best.is_here() {
        Who::Account(Account::of_name(name))
    } else {
        best
    }
}

/// By what a player is banned: all their accounts, or the mark.
fn marks(who: &Identity, name: &str) -> Vec<Who> {
    if who.accounts.is_empty() {
        return vec![mark(who, name)];
    }
    { who.accounts.iter().cloned() }.map(Who::Account).collect()
}

/// A sentence about somebody who is out, with the reason.
pub(super) fn with_reason(text: &str, reason: &str) -> String {
    if reason.trim().is_empty() {
        text.to_owned()
    } else {
        format!("{text}/ /ServerMessage.Reason/: /{reason}")
    }
}

impl<S: Datagram> ServerSession<S> {
    /// The bans.
    #[must_use]
    pub fn bans(&self) -> &BanList {
        &self.peer.config().bans
    }

    fn bans_mut(&mut self) -> &mut BanList {
        &mut self.peer.config_mut().bans
    }

    pub(super) fn bans_changed(&mut self) {
        // The list is part of the lobby's state for those who may see it.
        self.lobby_changed();
        self.events.push_back(HostEvent::BansChanged);
    }

    pub(super) fn throw_out(&mut self, k: usize, reason: DisconnectReason, why: &str) {
        let mut packet = PeerDisconnect::with_reason(reason);
        packet.additional_information = why.to_owned();
        let at = self.clients[k].who.endpoint;
        self.peer.disconnect(at, &packet, self.now);
        self.lose_client(k, &packet);
    }

    /// Bans a client, for some seconds or for good, and shows it the door.
    pub(super) fn ban(&mut self, k: usize, why: &str, seconds: Option<f64>) {
        let client = &self.clients[k];
        let (name, marks) = (client.name.clone(), marks(&client.who, &client.name));
        for who in marks {
            self.ban_who(&name, who, why, seconds);
        }
        self.throw_out(k, DisconnectReason::Banned, why);
    }

    /// Somebody sends too much over Steam's relay: they are thrown out, the fourth time for good.
    pub(super) fn stop_flood(&mut self, from: Endpoint, again: bool) {
        let key = if again {
            "DoSProtectionBanned"
        } else {
            "DoSProtectionKicked"
        };
        let why = self.in_words(key);
        let Some(k) = self.client_at(from) else {
            // Somebody who has not even joined.
            if again {
                self.ban_who("Unnamed", from.who(), &why, None);
            }
            let mut packet = PeerDisconnect::with_reason(DisconnectReason::Kicked);
            packet.additional_information = why;
            self.peer.disconnect(from, &packet, self.now);
            return;
        };
        let line = format!("{} has sent too much.", self.clients[k].name);
        self.note(LogKind::DoSProtection, &line);
        if again {
            self.ban(k, &why, None);
        } else {
            self.throw_out(k, DisconnectReason::Kicked, &why);
        }
    }

    /// Bans an account or address. False if that cannot be.
    pub(super) fn ban_who(
        &mut self,
        name: &str,
        who: Who,
        why: &str,
        seconds: Option<f64>,
    ) -> bool {
        let banned = self.bans_mut().ban(name, who, why, seconds, today());
        if banned {
            self.bans_changed();
        }
        banned
    }

    /// Lifts bans by their numbers.
    pub(super) fn lift_bans(&mut self, ids: &[u32]) {
        for &id in ids {
            let lifted = self.bans_mut().lift(id);
            self.lifted(lifted);
        }
    }

    /// Lifts the ban of a player by name, or of an address or account.
    pub(super) fn lift_ban(&mut self, text: &str, by_name: bool) -> bool {
        let account = || Account::parse(text).map(Who::Account);
        let who = || Who::parse_address(text).or_else(account);
        let lifted = if by_name {
            self.bans_mut().lift_name(text)
        } else {
            who().and_then(|who| self.bans_mut().lift_who(&who))
        };
        self.lifted(lifted)
    }

    fn lifted(&mut self, ban: Option<Ban>) -> bool {
        let Some(ban) = ban else {
            return false;
        };
        self.log(&format!("The ban of {} is lifted.", ban.name));
        self.bans_changed();
        true
    }

    /// A client asks to throw somebody out.
    pub(super) fn kick_wanted(&mut self, k: usize, name: &str, reason: &str) {
        let by = self.clients[k].name.clone();
        let Some(target) = self.somebody_else(k, name) else {
            self.not_found(k, name);
            return;
        };
        self.log(&format!("{by} kicks {}.", self.clients[target].name));
        let reason = or_by(reason, "KickedBy", &by);
        self.throw_out(target, DisconnectReason::Kicked, &reason);
    }

    /// A client asks to ban somebody, who may have left already.
    pub(super) fn ban_wanted(&mut self, k: usize, name: &str, reason: &str, seconds: f64) {
        let by = self.clients[k].name.clone();
        let seconds = (seconds > 0.0).then_some(seconds);
        let reason = or_by(reason, "BannedBy", &by);
        if let Some(target) = self.somebody_else(k, name) {
            self.log(&format!("{by} bans {}.", self.clients[target].name));
            self.ban(target, &reason, seconds);
        } else if !self.ban_gone(name, &reason, seconds) {
            self.not_found(k, name);
        }
    }

    /// Bans somebody who has left. False if nobody of this name has.
    pub(super) fn ban_gone(&mut self, name: &str, reason: &str, seconds: Option<f64>) -> bool {
        let named = |g: &&Gone| g.name.to_lowercase() == name.to_lowercase();
        let Some(gone) = self.gone.iter().rev().find(named).cloned() else {
            return false;
        };
        self.log(&format!("{}, who has left, is banned.", gone.name));
        for who in gone.marks {
            self.ban_who(&gone.name, who, reason, seconds);
        }
        let text = format!("ServerMessage.BannedFromServer~[client]={}", gone.name);
        let text = with_reason(&text, reason);
        let change = Some(PlayerConnectionChangeType::Banned);
        self.tell_all(ChatMessageType::Server, &text, change);
        true
    }

    /// The client of this name who is neither the one who asks nor the owner.
    fn somebody_else(&self, k: usize, name: &str) -> Option<usize> {
        let name = name.trim().to_lowercase();
        let meant = |(i, c): (usize, &Client)| i != k && !c.owner && c.name.to_lowercase() == name;
        self.clients.iter().enumerate().position(meant)
    }

    fn not_found(&mut self, k: usize, name: &str) {
        let text = format!("ServerMessage.PlayerNotFound~[player]={name}");
        let text = self.in_words(&text);
        self.tell(k, ChatMessageType::Console, &text);
    }

    /// A message in the server's language, for the kinds clients show as they come.
    pub(super) fn in_words(&self, message: &str) -> String {
        let texts = self.content.as_ref().map(|c| &c.texts.english);
        abyssal_l10n::server_message::server_message(message, &|key| {
            texts?.get(key).map(abyssal_l10n::unescape)
        })
    }

    /// Remembers somebody who leaves.
    pub(super) fn remember_gone(&mut self, client: &Client) {
        let marks = marks(&client.who, &client.name);
        self.gone.retain(|g| g.marks.first() != marks.first());
        self.gone.push(Gone {
            name: client.name.clone(),
            marks,
            kick: client.votes.kick.clone(),
        });
        if self.gone.len() > MOST_GONE {
            self.gone.remove(0);
        }
        // The next one may get the same number and has voted against nobody.
        for gone in &mut self.gone {
            gone.kick.retain(|v| *v != client.id);
        }
    }

    /// Somebody joins who may have been here before: the votes against them count again, and
    /// everybody hears of an earlier name.
    pub(super) fn welcome_back(&mut self, k: usize) {
        let client = &self.clients[k];
        let who = mark(&client.who, &client.name);
        let known = |g: &&Gone| g.marks.first() == Some(&who);
        let Some(gone) = { self.gone.iter() }.find(known).cloned() else {
            return;
        };
        let text = (gone.name != client.name).then(|| {
            format!(
                "ServerMessage.PreviousClientName~[client]={}~[previousname]={}",
                client.log_name(),
                gone.name
            )
        });
        let here = |v: &u8| self.clients.iter().any(|c| c.id == *v);
        let votes = gone.kick.iter().copied().filter(here).collect();
        self.clients[k].votes.kick = votes;
        if let Some(text) = text {
            self.tell_all(ChatMessageType::Server, &text, None);
        }
    }

    /// The votes against somebody are used up.
    pub(super) fn forget_votes_against(&mut self, name: &str) {
        for gone in self.gone.iter_mut().filter(|g| g.name == name) {
            gone.kick.clear();
        }
    }
}

/// The reason, or who it was.
pub(super) fn or_by(reason: &str, key: &str, by: &str) -> String {
    if reason.trim().is_empty() {
        format!("ServerMessage.{key}~[initiator]={by}")
    } else {
        reason.to_owned()
    }
}
