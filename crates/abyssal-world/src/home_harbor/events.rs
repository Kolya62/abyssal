// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The DLC's event actions on the campaign: what they ask of an outpost and
//! do to it.
//!
//! Rules: `docs/specs/home-harbor/02-resources.md` §11.

use std::sync::Arc;

use abyssal_content::home_harbor::HomeHarbor;
use abyssal_content::home_harbor::economy::{
    Condition, MissionTrigger, Operand, Operator, Subject,
};
use abyssal_content::home_harbor::events::{
    At, Deed, DeedSource, ModuleState, Question, ResourceDeed,
};
use abyssal_content::home_harbor::modules::Module;
use abyssal_content::missions::MissionPrefab;
use abyssal_content::status_effects::CompareOp;
use abyssal_core::random::{GameRng, MtRandom, shuffle};

use super::expedition::{self, Wanted};
use super::log::{Entry, Reason};
use super::outpost::Outpost;
use super::sending::{Campaign, Sender, ways};
use super::spreading::Settlers;
use crate::map::missions::Mission;
use crate::map::{CampaignMap, Location, MapContent};
use crate::session::GameSession;

/// The locations an event action can mean.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ends {
    current: Option<usize>,
    /// Where the mission comes from, and its first location.
    origin: Option<usize>,
    first: Option<usize>,
    /// Where the mission goes, and its second location.
    destination: Option<usize>,
    second: Option<usize>,
    /// The ends of the level.
    level: [Option<usize>; 2],
    /// The level is an outpost's.
    pub in_outpost: bool,
    /// The modules that stand there, among those of the DLC.
    pub standing: Vec<usize>,
}

impl Ends {
    /// For an event of `mission`, or of none.
    pub fn new(map: &CampaignMap, level: [Option<usize>; 2], mission: Option<&Mission>) -> Self {
        Self {
            current: map.current_location,
            origin: mission.and_then(|m| m.origin),
            first: mission.map(|m| m.locations[0]),
            destination: mission.map(Mission::destination),
            second: mission.map(|m| m.locations[1]),
            level,
            in_outpost: false,
            standing: Vec::new(),
        }
    }

    /// The end of a mission whose outpost changes hands.
    pub(crate) fn of_ownership(&self, at: At) -> Option<usize> {
        match at {
            At::Current => self.current,
            At::Start => self.first.or(self.current),
            At::End => self.second.or(self.current),
        }
    }

    fn start(&self) -> Option<usize> {
        self.origin
            .or(self.first)
            .or(self.level[0])
            .or(self.current)
    }

    fn end(&self) -> Option<usize> {
        self.destination.or(self.level[1]).or(self.current)
    }

    /// Where a deed is done.
    fn of_deed(&self, at: At) -> Option<usize> {
        match at {
            At::Current => self.current,
            At::Start => self.start(),
            At::End => self.end(),
        }
    }

    /// Where a question looks. Matches original behaviour: a mission's ends
    /// are its two locations here, whatever its origin and destination.
    fn of_question(&self, at: At) -> Option<usize> {
        match at {
            At::Current => self.current,
            At::Start => self.first.or(self.level[0]).or(self.current),
            At::End => self.second.or(self.level[1]).or(self.current),
        }
    }
}

/// Answers a question of an event. `sent`: a mission the player is told of.
pub fn ask(
    session: &mut GameSession,
    content: &MapContent,
    q: &Question,
    ends: &Ends,
    sent: &mut Option<Arc<MissionPrefab>>,
) -> bool {
    let data = &content.home_harbor;
    match q {
        Question::Technology(id) => {
            let campaign = session.archive.session.campaign.as_mut();
            let progress = session.home_harbor.as_mut();
            progress
                .zip(campaign)
                .is_some_and(|(p, c)| p.research(data, c).is_finished(id))
        }
        Question::Conquered => {
            let here = ends.current.and_then(|i| session.map.locations.get(i));
            here.is_some_and(|l| {
                let outpost = l.outpost.as_ref();
                outpost.is_some_and(|o| o.was_conquered(l.faction.as_deref()))
            })
        }
        Question::Owned => {
            let here = ends.level[0].and_then(|i| session.map.locations.get(i));
            let outpost = here.and_then(|l| l.outpost.as_ref());
            ends.in_outpost && outpost.is_some_and(|o| o.player_owned)
        }
        Question::Mission {
            trigger,
            from_here,
            notification,
        } => {
            let mission = send(session, content, trigger, *from_here);
            let yes = mission.is_some();
            *sent = mission.filter(|_| *notification);
            yes
        }
        Question::Expedition {
            mission,
            tag,
            distance,
            shortcuts,
            notification,
        } => {
            let open = { session.home_harbor.as_ref() }.is_some_and(|p| p.shortcuts_open);
            let wanted = Wanted {
                mission,
                tag,
                distance: *distance,
                shortcuts: *shortcuts,
            };
            let rng = &mut session.unsynced;
            let mission = expedition::send(&mut session.map, content, open, &wanted, rng);
            let yes = mission.is_some();
            *sent = mission.filter(|_| *notification);
            yes
        }
        Question::Module {
            module,
            category,
            state,
        } => {
            let is = |m: &Module| {
                let same =
                    |asked: &str, own: &str| asked.is_empty() || asked.eq_ignore_ascii_case(own);
                same(module, &m.identifier) && same(category, &m.category)
            };
            let here = ends.current.and_then(|i| session.map.locations.get(i));
            let orders = here.and_then(|l| l.outpost.as_ref()).map(|o| &o.orders);
            let ordered = orders.is_some_and(|o| {
                let mut all = o.modules.iter();
                all.any(|m| {
                    let mut known = data.modules.iter();
                    let m = known.find(|k| k.identifier.eq_ignore_ascii_case(&m.module));
                    m.is_some_and(is)
                })
            });
            let stands = ends
                .standing
                .iter()
                .filter_map(|i| data.modules.get(*i))
                .any(is);
            match state {
                ModuleState::InProgress => ordered,
                ModuleState::Either => ordered || stands,
                ModuleState::Done => stands,
            }
        }
        Question::Resource {
            condition,
            by_chance,
            at,
            // Done before anybody asks.
            recount: _,
        } => {
            let index = ends.of_question(*at);
            let place = index.and_then(|i| Some((i, session.map.locations.get(i)?)));
            let Some((i, loc)) = place else { return false };
            let outpost = loc.outpost.as_ref();
            outpost.is_some_and(|o| {
                if *by_chance {
                    o.by_chance(content, loc, i, condition, &mut session.unsynced)
                } else {
                    o.holds(content, loc, i, condition)
                }
            })
        }
    }
}

/// An outpost sends a mission of `t`: the current one to a neighbour, or a
/// neighbour to it. The nearest are asked first.
fn send(
    session: &mut GameSession,
    content: &MapContent,
    t: &MissionTrigger,
    from_here: bool,
) -> Option<Arc<MissionPrefab>> {
    let campaign = session.archive.session.campaign.as_ref()?;
    let hostile = |f: Option<&str>| {
        let faction = f.and_then(|f| content.faction(f));
        faction.is_some_and(|f| crate::campaign::reputation::is_hostile(campaign, f))
    };
    let map = &mut session.map;
    let sending = Campaign {
        content,
        hostile: &hostile,
        step: map.world_step_count,
    };
    let here = map.current_location?;
    let rng = &mut session.unsynced;
    let mut near = ways(map, here, t.distance);
    shuffle(rng, &mut near);
    near.sort_by_key(Vec::len);
    let mut from = |at: usize, there: Vec<Vec<usize>>| {
        let mut outpost = map.locations.get_mut(at)?.outpost.take()?;
        let mut place = outpost.place(content, &map.locations[at], at);
        let sent = outpost.stock.as_mut().and_then(|stock| {
            let mut sender = Sender {
                at,
                stock,
                place: &mut place,
            };
            sending.send(map, t, &mut sender, None, Some(there), rng)
        });
        let loc = &mut map.locations[at];
        outpost.keep_place(loc, &place);
        outpost.look(content, loc, at);
        loc.outpost = Some(outpost);
        sent
    };
    if from_here {
        return from(here, near);
    }
    near.into_iter().find_map(|mut way| {
        way.reverse();
        from(way[0], vec![way])
    })
}

/// Does what an event says.
pub fn carry_out(session: &mut GameSession, content: &MapContent, deed: &Deed, ends: &Ends) {
    let data = &content.home_harbor;
    match deed {
        Deed::Technology(id) => {
            let campaign = session.archive.session.campaign.as_mut();
            let Some((p, c)) = session.home_harbor.as_mut().zip(campaign) else {
                return;
            };
            match data.technology(id) {
                Some(t) => p.unlock(data, c, t),
                None => tracing::error!("UnlockTechnologyAction: no technology \"{id}\""),
            }
        }
        Deed::Conquered(conquered) => {
            let here = ends.current.and_then(|i| session.map.locations.get_mut(i));
            if let Some(l) = here
                && let Some(o) = &mut l.outpost
            {
                o.set_conquered(*conquered, l.faction.as_deref());
            }
        }
        Deed::Shortcut => {
            let here = ends.current.and_then(|i| session.map.locations.get_mut(i));
            if let Some(o) = here.and_then(|l| l.outpost.as_mut()) {
                o.has_shortcut = true;
            }
        }
        Deed::Discover { at, visited } => {
            let place = match at {
                At::Current => ends.current,
                At::Start => ends.origin.or(ends.first).or(ends.level[0]),
                At::End => ends.destination.or(ends.level[1]),
            };
            let Some(i) = place else {
                tracing::warn!("DiscoverLocationAction: no location");
                return;
            };
            session.map.discover(i);
            if *visited {
                session.map.visit(i, true, false, true);
            }
        }
        Deed::Shortcuts => {
            if let Some(p) = &mut session.home_harbor {
                p.shortcuts_open = true;
            }
        }
        Deed::Spreading(s) => {
            if let Some(p) = &mut session.home_harbor {
                p.settlers.begin(&session.map, content, s);
            }
        }
        // Need more than the session (`event_requests.rs`).
        Deed::Ownership { .. }
        | Deed::Manage
        | Deed::Menu { .. }
        | Deed::Ending(_)
        | Deed::Ceasefire(_) => {}
        Deed::Resource(d) => {
            let step = session.map.world_step_count;
            let Some(i) = ends.of_deed(d.at) else { return };
            let Some(loc) = session.map.locations.get_mut(i) else {
                return;
            };
            if let Some(mut outpost) = loc.outpost.take() {
                // The log names the other end.
                let returned = d.source == DeedSource::CrewReturned && d.log_text.is_empty();
                let other = if ends.origin == Some(i) || returned {
                    ends.end()
                } else {
                    ends.start()
                };
                outpost.change(content, loc, i, d, (step, other));
                loc.outpost = Some(outpost);
            }
        }
    }
}

/// The story starts over with the end of the campaign: the shortcuts close,
/// and the Descendants leave what they took.
pub fn start_over(session: &mut GameSession) {
    if let Some(p) = &mut session.home_harbor {
        p.shortcuts_open = false;
        p.settlers = Settlers::default();
    }
    for l in &mut session.map.locations {
        let theirs = l.faction.as_deref();
        if theirs.is_some_and(|f| f.eq_ignore_ascii_case("descendants"))
            && !l.is_type(&l.original_type)
            && !l.forbid_type_changes
        {
            l.faction = None;
            l.original_faction = None;
        }
    }
}

impl Outpost {
    /// Whether a condition holds here.
    fn holds(&self, content: &MapContent, loc: &Location, i: usize, c: &Condition) -> bool {
        let place = self.place(content, loc, i);
        let known = |s: &super::Stock, id: &str| {
            let has = s.has(&content.home_harbor, id);
            if !has {
                tracing::error!(
                    "CheckResourceAction: no resource \"{id}\" at {}",
                    loc.display_name
                );
            }
            has
        };
        self.stock.as_ref().is_some_and(|s| {
            let there = match &c.subject {
                Subject::Indicator(_) => true,
                Subject::Amount { resource, with } => {
                    known(s, resource)
                        && match with {
                            Operand::Resource(r) => known(s, r),
                            Operand::Number(_) => true,
                        }
                }
            };
            there && s.holds_between(&content.home_harbor, &place, c, (s, &place))
        })
    }

    /// A chance as large as the part of what is asked that is there.
    fn by_chance(
        &self,
        content: &MapContent,
        loc: &Location,
        i: usize,
        c: &Condition,
        rng: &mut MtRandom,
    ) -> bool {
        let Subject::Amount { resource, with } = &c.subject else {
            return self.holds(content, loc, i, c);
        };
        let place = self.place(content, loc, i);
        let data = &content.home_harbor;
        let Some(s) = self.stock.as_ref().filter(|s| s.has(data, resource)) else {
            return false;
        };
        let asked = match with {
            Operand::Number(n) => *n,
            Operand::Resource(r) => s.amount(data, &place, r),
        };
        let part = s.amount(data, &place, resource) / asked;
        let enough = part > rng.next_double() as f32;
        // Asking for less turns it round.
        enough != matches!(c.op, CompareOp::LessThan | CompareOp::LessThanEquals)
    }

    /// Changes a resource and logs it; `when` = the world step and the
    /// location the log names.
    fn change(
        &mut self,
        content: &MapContent,
        loc: &mut Location,
        i: usize,
        d: &ResourceDeed,
        (step, other): (i32, Option<usize>),
    ) {
        let data: &HomeHarbor = &content.home_harbor;
        let mut place = self.place(content, loc, i);
        let Some(stock) = &mut self.stock else {
            tracing::warn!(
                "ModifyResourceAction: {} has no resources",
                loc.display_name
            );
            return;
        };
        let Some(told) = stock.told(data, &d.resource) else {
            tracing::error!("ModifyResourceAction: no resource \"{}\"", d.resource);
            return;
        };
        let old = stock.amount(data, &place, &told);
        if d.duration > 0 {
            let effect = (d.op, d.value);
            if !stock.add_effect(data, &place, &d.resource, effect, d.duration) {
                tracing::error!("\"{}\" cannot change for a time only", d.resource);
                return;
            }
        } else {
            // Matches original behaviour: a hidden part is set by the amount
            // of the sum it is told as.
            let new = match d.op {
                Operator::Set => d.value,
                Operator::Add => old + d.value,
                Operator::Subtract => old - d.value,
                Operator::Multiply => old * d.value,
                Operator::Min => old.min(d.value),
                Operator::Max => old.max(d.value),
                // Not among this action's operations.
                Operator::Divide => old,
            };
            stock.set(data, &mut place, &d.resource, new);
        }
        let grown = stock.amount(data, &place, &d.resource) > old;
        let general = |r: &str| Reason::General(r.to_owned());
        let reason = match (d.log_text.is_empty(), d.source) {
            (false, _) => Reason::Text(d.log_text.clone()),
            (_, DeedSource::CargoArrived) => general("CargoArrived"),
            (_, DeedSource::CrewReturned) => general("CrewReturned"),
            (_, DeedSource::Unknown) => general("None"),
            (_, DeedSource::Talk) => Reason::Text(
                if grown {
                    "economylog.increasedbydwellerevent"
                } else {
                    "economylog.decreasedbydwellerevent"
                }
                .to_owned(),
            ),
        };
        let entry = Entry {
            reason,
            change: stock.amount(data, &place, &told) - old,
            resource: told,
            location: other,
            related: None,
        };
        stock.log.add(step, entry);
        self.keep_place(loc, &place);
        self.look(content, loc, i);
    }
}
