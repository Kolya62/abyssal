// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who becomes a traitor, when, and with which task.
//!
//! Rules: `docs/specs/net-traitors.md` §2, §3, §6, §7. The events themselves are the simulation's
//! (`abyssal_sim::sim::events::traitors`).

use std::sync::Arc;

use abyssal_content::events::EventPrefab;
use abyssal_content::events::actions::EventState;
use abyssal_xml::lossless::RawElement;

/// How many earlier events are remembered.
const REMEMBERED: usize = 10;
/// Seconds until the first try, and between tries.
const DELAY: std::ops::Range<f32> = 60.0..200.0;
/// Seconds at most once half of the way is done.
const HALF_WAY_DELAY: f32 = 10.0;
/// What the save calls an earlier event.
const EARLIER: &str = "PreviousTraitorEvent";

/// How a player is recognized in a later round.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    /// The account; empty: unknown.
    pub account: String,
    /// The address.
    pub address: String,
}

impl Identity {
    fn is(&self, other: &Self) -> bool {
        if self.account.is_empty() || other.account.is_empty() {
            self.address == other.address
        } else {
            self.account == other.account
        }
    }
}

/// A client that could become a traitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The client.
    pub client: u8,
    /// Who it is.
    pub who: Identity,
}

/// An event of an earlier round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earlier {
    /// The event.
    pub event: String,
    /// How it ended.
    pub state: EventState,
    /// Whose it was.
    pub who: Identity,
}

/// What a server's settings and the round say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    /// The most dangerous events allowed.
    pub danger: i32,
    /// How many candidates there must be.
    pub min_players: usize,
    /// How many clients have a character.
    pub players: i32,
    /// A round of a campaign.
    pub campaign: bool,
}

/// What has been chosen.
#[derive(Debug, Clone)]
pub struct Choice {
    /// The event.
    pub event: Arc<EventPrefab>,
    /// Its traitor.
    pub traitor: Candidate,
    /// Those who help.
    pub helpers: Vec<Candidate>,
}

/// An event that runs.
#[derive(Debug, Clone)]
pub struct Active {
    /// What was chosen.
    pub choice: Choice,
    /// The state its traitor knows of.
    pub told: EventState,
}

/// The earlier events, and what goes on in this round.
#[derive(Debug, Clone, Default)]
pub struct Traitors {
    earlier: Vec<Earlier>,
    /// `Some` while this round may still get a traitor: the seconds until the next try.
    timer: Option<f32>,
    /// What runs.
    pub active: Vec<Active>,
    /// An event the console has asked for; empty: any.
    pub wanted: Option<String>,
    /// Whom a traitor has killed, and who has been told so.
    pub victims: Vec<abyssal_sim::EntityId>,
}

fn name(event: &EventPrefab, of: &str) -> bool {
    event.identifier.eq_ignore_ascii_case(of)
        || event.tags.iter().any(|t| t.eq_ignore_ascii_case(of))
}

fn danger(event: &EventPrefab) -> i32 {
    event.traitor().map_or(1, |d| d.danger)
}

/// One of them by weight.
fn weighted<'a, T>(
    list: &'a [T],
    weight: impl Fn(&T) -> f32,
    rng: &mut fastrand::Rng,
) -> Option<&'a T> {
    let weights: Vec<f32> = list.iter().map(|t| weight(t).max(0.0)).collect();
    let sum: f32 = weights.iter().sum();
    if sum <= 0.0 {
        return None;
    }
    let mut at = rng.f32() * sum;
    for (item, w) in list.iter().zip(&weights) {
        if at < *w {
            return Some(item);
        }
        at -= w;
    }
    // Rounding: the last one that may be chosen at all.
    list.iter()
        .zip(&weights)
        .rev()
        .find(|(_, w)| **w > 0.0)
        .map(|(t, _)| t)
}

impl Traitors {
    /// A round begins. `probability` is that of a traitor.
    pub fn begin(&mut self, probability: f32, rng: &mut fastrand::Rng) {
        self.active.clear();
        self.victims.clear();
        self.timer = (rng.f32() < probability).then(|| delay(rng));
    }

    /// Lets this round have a traitor at once.
    pub fn hurry(&mut self) {
        if self.active.is_empty() {
            self.timer = Some(0.0);
        }
    }

    /// Time goes by. True when it is time to [`Self::choose`]; if that brings nobody, the next try
    /// comes later.
    pub fn is_due(&mut self, half_way: bool, dt: f32, rng: &mut fastrand::Rng) -> bool {
        let Some(timer) = &mut self.timer else {
            return false;
        };
        if half_way {
            *timer = timer.min(HALF_WAY_DELAY);
        }
        *timer -= dt;
        let due = *timer < 0.0;
        if due {
            *timer = delay(rng);
        }
        due
    }

    /// An event has begun: that is all for this round.
    pub fn begun(&mut self, choice: Choice) {
        self.timer = None;
        self.active.push(Active {
            choice,
            told: EventState::Incomplete,
        });
    }

    /// Smaller the shorter ago it was: 1 for what has never been.
    fn freshness(&self, was: impl Fn(&Earlier) -> bool) -> f32 {
        let ago = self.earlier.iter().rev().position(was);
        ago.map_or(1.0, |i| {
            ((i + 1) as f32 / REMEMBERED as f32).min(1.0).powi(2)
        })
    }

    /// The events that may happen, by the rules that need no simulation.
    fn allowed(&self, suitable: &[Arc<EventPrefab>], rules: Rules) -> Vec<Arc<EventPrefab>> {
        { suitable.iter() }
            .filter(|e| {
                let def = e.traitor();
                def.is_some_and(|d| d.danger <= rules.danger && rules.players >= d.min_players)
            })
            .cloned()
            .collect()
    }

    /// The next event of somebody who has completed one.
    fn follow_up(
        &self,
        allowed: &[Arc<EventPrefab>],
        candidates: &[Candidate],
        all: &dyn Fn(&str) -> Option<Arc<EventPrefab>>,
        rng: &mut fastrand::Rng,
    ) -> Option<(Arc<EventPrefab>, Candidate)> {
        let mut seen: Vec<&Identity> = Vec::new();
        for earlier in self.earlier.iter().rev() {
            if seen.iter().any(|s| s.is(&earlier.who)) {
                continue;
            }
            seen.push(&earlier.who);
            let Some(player) = candidates.iter().find(|c| c.who.is(&earlier.who)) else {
                continue;
            };
            let Some(before) = all(&earlier.event) else {
                continue;
            };
            let chains = before.traitor().is_some_and(|d| d.chainable);
            if earlier.state != EventState::Completed || !chains {
                continue;
            }
            let follows = |e: &EventPrefab| {
                e.traitor()
                    .is_some_and(|d| d.follows.iter().any(|t| name(&before, t)))
            };
            let worse = |e: &EventPrefab| {
                e.traitor().is_some_and(|d| d.follows.is_empty())
                    && danger(e) > danger(&before)
                    && e.faction.eq_ignore_ascii_case(&before.faction)
            };
            for fits in [&follows as &dyn Fn(&EventPrefab) -> bool, &worse] {
                let list: Vec<_> = allowed.iter().filter(|e| fits(e)).collect();
                if !list.is_empty() {
                    let event = Arc::clone(list[rng.usize(..list.len())]);
                    return Some((event, player.clone()));
                }
            }
        }
        None
    }

    /// Any event, by weight.
    fn any(
        &self,
        allowed: &[Arc<EventPrefab>],
        campaign: bool,
        all: &dyn Fn(&str) -> Option<Arc<EventPrefab>>,
        rng: &mut fastrand::Rng,
    ) -> Option<Arc<EventPrefab>> {
        let weight = |e: &Arc<EventPrefab>| {
            let was = |b: &Earlier| b.event.eq_ignore_ascii_case(&e.identifier);
            e.commonness * self.freshness(was)
        };
        if campaign {
            let worst = { self.earlier.iter() }
                .filter_map(|b| all(&b.event))
                .map(|e| danger(&e))
                .max()
                .unwrap_or(0);
            let first: Vec<_> = { allowed.iter() }
                .filter(|e| {
                    e.traitor().is_some_and(|d| {
                        let prepared = d.previous_danger < 1 || worst >= d.previous_danger;
                        d.follows.is_empty() && (d.danger == 1 || !d.follow_up_only && prepared)
                    })
                })
                .cloned()
                .collect();
            if let Some(e) = weighted(&first, weight, rng) {
                return Some(Arc::clone(e));
            }
            tracing::info!("no traitor event of the first kind suits; any will do");
        }
        weighted(allowed, weight, rng).cloned()
    }

    /// §3: chooses an event and its people. `suitable` are the events that fit the round, `all`
    /// finds any event by its identifier.
    pub fn choose(
        &self,
        suitable: &[Arc<EventPrefab>],
        candidates: &[Candidate],
        rules: Rules,
        all: &dyn Fn(&str) -> Option<Arc<EventPrefab>>,
        rng: &mut fastrand::Rng,
    ) -> Option<Choice> {
        if candidates.is_empty() || candidates.len() < rules.min_players {
            return None;
        }
        let allowed = self.allowed(suitable, rules);
        let (event, traitor) = match self.follow_up(&allowed, candidates, all, rng) {
            Some(found) => found,
            None => {
                let event = self.any(&allowed, rules.campaign, all, rng)?;
                (event, self.somebody(candidates, rng)?)
            }
        };
        let helpers = helpers(&event, &traitor, candidates, rng);
        Some(Choice {
            event,
            traitor,
            helpers,
        })
    }

    /// A traitor, by how long it is ago that they were one.
    pub fn somebody(&self, from: &[Candidate], rng: &mut fastrand::Rng) -> Option<Candidate> {
        let weight = |c: &Candidate| self.freshness(|b| b.who.is(&c.who));
        weighted(from, weight, rng).cloned()
    }

    /// The round is over: the running events become earlier ones.
    pub fn end(&mut self, ends: impl Fn(&Active) -> EventState) {
        self.timer = None;
        for active in std::mem::take(&mut self.active) {
            self.earlier.push(Earlier {
                event: active.choice.event.identifier.clone(),
                state: ends(&active),
                who: active.choice.traitor.who,
            });
        }
        let excess = self.earlier.len().saturating_sub(REMEMBERED);
        self.earlier.drain(..excess);
    }

    /// Reads the earlier events of a campaign's save.
    pub fn load(&mut self, element: Option<&RawElement>) {
        let entries = { element.into_iter() }
            .flat_map(RawElement::elements)
            .map(|(_, e)| e)
            .filter(|e| e.is(EARLIER));
        self.earlier = entries
            .map(|e| {
                let text = |new: &str, old: &str| {
                    let value = e.attr(new).or_else(|| e.attr(old));
                    value.unwrap_or_default().trim().to_owned()
                };
                Earlier {
                    event: e.attr("id").unwrap_or_default().trim().to_owned(),
                    state: match e.attr("state").map(|s| s.trim().to_lowercase()).as_deref() {
                        Some("completed") => EventState::Completed,
                        Some("incomplete") => EventState::Incomplete,
                        _ => EventState::Failed,
                    },
                    who: Identity {
                        account: text("accountid", "steamid"),
                        address: text("address", "endpoint"),
                    },
                }
            })
            .collect();
    }

    /// Writes them into the save's element, in place of what was there.
    pub fn save(&self, element: &mut RawElement) {
        let old: Vec<usize> = { element.elements() }
            .filter(|(_, e)| e.is(EARLIER))
            .map(|(i, _)| i)
            .collect();
        for i in old {
            element.take_element(i);
        }
        element.drop_holes();
        for earlier in &self.earlier {
            let mut e = RawElement::new(EARLIER);
            e.set_attr("id", earlier.event.as_str());
            let state = match earlier.state {
                EventState::Incomplete => "Incomplete",
                EventState::Completed => "Completed",
                EventState::Failed => "Failed",
            };
            e.set_attr("state", state);
            e.set_attr("accountid", earlier.who.account.as_str());
            e.set_attr("address", earlier.who.address.as_str());
            element.push(e);
        }
    }
}

fn delay(rng: &mut fastrand::Rng) -> f32 {
    DELAY.start + rng.f32() * (DELAY.end - DELAY.start)
}

/// Those who help.
pub fn helpers(
    event: &EventPrefab,
    traitor: &Candidate,
    candidates: &[Candidate],
    rng: &mut fastrand::Rng,
) -> Vec<Candidate> {
    let Some(def) = event.traitor() else {
        return Vec::new();
    };
    let mut others: Vec<Candidate> = { candidates.iter() }
        .filter(|c| c.client != traitor.client)
        .cloned()
        .collect();
    let share = (others.len() as f32 * def.helper_percentage.max(0.0) / 100.0).ceil() as usize;
    let wanted = share.max(usize::try_from(def.helpers).unwrap_or(0));
    if wanted > others.len() {
        tracing::error!(
            "traitor event {}: {wanted} helpers of {} players",
            event.identifier,
            others.len()
        );
    }
    rng.shuffle(&mut others);
    others.truncate(wanted);
    others
}

/// Whom the crew accuses: the one with the most votes among `voted` (client, votes), if these are
/// enough of all `clients`.
#[must_use]
pub fn accused(voted: &[(u8, usize)], clients: usize, percentage: f32) -> Option<u8> {
    let most = voted.iter().map(|(_, n)| *n).max().filter(|n| *n > 0)?;
    let enough = most as f32 >= clients as f32 * percentage / 100.0;
    { voted.iter() }
        .find(|(_, n)| *n == most && enough)
        .map(|(c, _)| *c)
}

#[cfg(test)]
mod tests;
