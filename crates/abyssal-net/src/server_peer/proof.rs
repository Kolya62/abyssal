// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who a client says they are, and whether they have proven it.
//!
//! Rules: `docs/specs/net-steam.md` §6, `docs/specs/net-connection.md`. Over UDP the name and the
//! version come first, then the ticket if the server wants proof; over the relay the ticket comes
//! first, and everybody needs one.

use abyssal_steam::{Answer, Proof, Refusal, SteamId};

use super::{ServerPeer, version_compatible};
use crate::endpoint::Endpoint;
use crate::headers::{ConnectionInitialization, DisconnectReason};
use crate::structs::{AuthenticationTicketKind, ClientAuthTicketAndVersion};
use crate::transport::Datagram;
use crate::who::{Account, Who};

/// Seconds Steam has for a ticket.
const TIME_TO_PROVE: f64 = 60.0;

/// A client whose ticket is being checked.
#[derive(Debug)]
pub(super) struct Proving {
    answer: Answer<Result<Proof, Refusal>>,
    account: SteamId,
    until: f64,
    packet: ClientAuthTicketAndVersion,
}

/// The account a ticket is for, and what the library has made.
fn ticket_of(packet: &ClientAuthTicketAndVersion) -> Option<(SteamId, Vec<u8>)> {
    let ticket = packet.auth_ticket.as_ref()?;
    // The only kind there is; another cannot even be read.
    let AuthenticationTicketKind::SteamAuthTicketForSteamHost = ticket.kind;
    let (account, bytes) = ticket.data.split_first_chunk::<8>()?;
    Some((SteamId(u64::from_le_bytes(*account)), bytes.to_vec()))
}

impl<S: Datagram> ServerPeer<S> {
    /// A client says who they are. `None`: what they say cannot be read.
    pub(super) fn introduce(
        &mut self,
        client: Endpoint,
        packet: Option<ClientAuthTicketAndVersion>,
        now: f64,
    ) {
        let Endpoint::Steam(id) = client else {
            let Some(packet) = packet else {
                self.reject(client, DisconnectReason::MalformedData, now);
                return;
            };
            let is_owner = self.is_owner(&packet);
            if !self.may_join(client, &packet, now) {
                return;
            }
            if is_owner {
                // The player at this machine proves it by the key; who they are Steam says.
                let me = self.steam.as_ref().and_then(|s| s.me());
                self.set_accounts(client, me.map(|me| me.id).into_iter());
                self.let_in(client, packet);
            } else if let (Some(_), Some((account, ticket))) = (&self.steam, ticket_of(&packet)) {
                // Without the duty to prove anything nobody asks for licences either.
                let apps = if self.cfg.require_authentication {
                    self.cfg.licences.clone()
                } else {
                    Vec::new()
                };
                self.start_proof(client, account, ticket, apps, packet, now);
            } else if self.cfg.require_authentication {
                self.reject(client, DisconnectReason::AuthenticationFailed, now);
            } else {
                self.let_in(client, packet);
            }
            return;
        };
        // The ticket has to be one for the account at the other end.
        let shown = packet.and_then(|packet| {
            let (account, ticket) = ticket_of(&packet)?;
            (account == id).then_some((packet, ticket))
        });
        match shown {
            Some((packet, ticket)) => {
                let apps = self.cfg.licences.clone();
                self.start_proof(client, id, ticket, apps, packet, now);
            }
            None => self.reject(client, DisconnectReason::AuthenticationFailed, now),
        }
    }

    fn is_owner(&self, packet: &ClientAuthTicketAndVersion) -> bool {
        self.cfg.owner_key.is_some() && packet.owner_key == self.cfg.owner_key
    }

    fn start_proof(
        &mut self,
        client: Endpoint,
        account: SteamId,
        ticket: Vec<u8>,
        apps: Vec<u32>,
        packet: ClientAuthTicketAndVersion,
        now: f64,
    ) {
        // One at a time: Steam checks an account once, and its end would end the other's check too.
        let taken = self.checked.iter().any(|(_, id)| *id == account);
        let Some(steam) = self.steam.as_ref().filter(|_| !taken) else {
            self.unproven(client, packet, now);
            return;
        };
        let answer = steam.check(account, ticket, apps);
        self.checked.push((client, account));
        if let Some(pending) = { self.pending.iter_mut() }.find(|p| p.who.endpoint == client) {
            pending.proving = Some(Proving {
                answer,
                account,
                until: now + TIME_TO_PROVE,
                packet,
            });
        }
    }

    /// Looks whether Steam has answered.
    pub(super) fn follow_proof(&mut self, client: Endpoint, now: f64) {
        let Some(pending) = { self.pending.iter_mut() }.find(|p| p.who.endpoint == client) else {
            return;
        };
        let Some(proving) = &pending.proving else {
            return;
        };
        let answer = match proving.answer.poll() {
            Some(answer) => answer.unwrap_or(Err(Refusal::Ticket)),
            None if now > proving.until => Err(Refusal::Ticket),
            None => return,
        };
        let Some(proving) = pending.proving.take() else {
            return;
        };
        match answer {
            Ok(proof) => {
                // A library that knows no owner says 0.
                let owner = Some(proof.owner).filter(|o| *o != proof.id && o.0 != 0);
                self.set_accounts(client, [proof.id].into_iter().chain(owner));
                let banned = { self.pending.iter() }.find(|p| p.who.endpoint == client);
                let banned = banned.and_then(|p| self.banned(&p.who.all()));
                if let Some(packet) = banned {
                    self.disconnect(client, &packet, now);
                    return;
                }
                let relay = matches!(client, Endpoint::Steam(_));
                if !relay || self.may_join(client, &proving.packet, now) {
                    self.let_in(client, proving.packet);
                }
            }
            Err(Refusal::Licence) => {
                self.reject(client, DisconnectReason::DlcAuthenticationFailed, now);
            }
            Err(Refusal::Ticket) => {
                self.end_proof(client, proving.account);
                self.unproven(client, proving.packet, now);
            }
        }
    }

    fn end_proof(&mut self, client: Endpoint, account: SteamId) {
        self.checked.retain(|known| *known != (client, account));
        if let Some(steam) = &self.steam {
            steam.end_check(account);
        }
    }

    /// Somebody has shown a ticket that proves nothing.
    fn unproven(&mut self, client: Endpoint, packet: ClientAuthTicketAndVersion, now: f64) {
        let relay = matches!(client, Endpoint::Steam(_));
        if relay || self.cfg.require_authentication {
            self.reject(client, DisconnectReason::AuthenticationFailed, now);
        } else {
            self.let_in(client, packet);
        }
    }

    fn set_accounts(&mut self, client: Endpoint, ids: impl Iterator<Item = SteamId>) {
        if let Some(pending) = { self.pending.iter_mut() }.find(|p| p.who.endpoint == client) {
            pending.who.accounts = ids.map(Account::of_steam).collect();
        }
    }

    /// Whether a client's name and version are good and their name is not banned. If not they are
    /// told.
    fn may_join(
        &mut self,
        client: Endpoint,
        packet: &ClientAuthTicketAndVersion,
        now: f64,
    ) -> bool {
        if packet.name.trim().is_empty() {
            self.reject(client, DisconnectReason::InvalidName, now);
            return false;
        }
        if !version_compatible(&packet.game_version, &self.cfg.game_version) {
            self.reject(client, DisconnectReason::InvalidVersion, now);
            return false;
        }
        // Names can be banned too, for those who prove nothing.
        let name = Who::Account(Account::of_name(&packet.name));
        let refusal = self.banned(&[name]).filter(|_| !self.is_owner(packet));
        if let Some(refusal) = refusal {
            self.disconnect(client, &refusal, now);
            return false;
        }
        true
    }

    /// Goes on with the password or the content.
    fn let_in(&mut self, client: Endpoint, packet: ClientAuthTicketAndVersion) {
        let owner = matches!(client, Endpoint::Udp(_)) && self.is_owner(&packet);
        let password = self.cfg.password.is_some() && !owner;
        if let Some(pending) = { self.pending.iter_mut() }.find(|p| p.who.endpoint == client) {
            pending.owner = owner;
            pending.name = Some(packet.name);
            pending.step = if password {
                ConnectionInitialization::Password
            } else {
                ConnectionInitialization::ContentPackageOrder
            };
        }
    }
}
