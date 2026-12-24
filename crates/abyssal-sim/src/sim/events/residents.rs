// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event actions about the people of the player's outpost (Home & Harbor):
//! whom they mean, what happens to them, talks in which they do something,
//! and the ceasefire.
//!
//! Rules: `docs/specs/home-harbor/07-events.md`.

use abyssal_content::home_harbor::events::{PeopleDeed, Post, Residents, Service, Talk};
use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, World};

use super::EventUi;
use super::campaign::{self, CampaignRequest};
use super::runner::Cx;
use super::targets::Target;
use super::world as w;
use crate::sim::Simulation;
use crate::sim::ai::{conduct, controller};
use crate::sim::makers;
use crate::sim::npcs::{InteractionType, OutpostNpc};

/// How a talk stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Stage {
    /// It has not begun.
    #[default]
    New,
    /// The campaign looks for the words.
    Asked,
    /// The box is open.
    Open,
    /// It is over.
    Done,
}

/// Somebody lives in the player's outpost.
pub(crate) fn lives_here(world: &World, e: Entity) -> bool {
    makers::own_outpost(world) && world.get::<OutpostNpc>(e).is_some_and(|n| n.resident)
}

/// Whether a `DwellerTagAction` means this character.
pub(crate) fn meant(world: &World, e: Entity, r: &Residents) -> bool {
    if !lives_here(world, e) {
        return false;
    }
    let busy = world
        .get::<OutpostNpc>(e)
        .is_some_and(|n| n.service != InteractionType::None || n.speaker);
    !(r.without_service && busy) && (r.posts.is_empty() || works_at(world, e, &r.posts))
}

fn works_at(world: &World, e: Entity, items: &[String]) -> bool {
    let at = makers::station_item(world, e).and_then(|s| w::item_identifier(world, s));
    at.is_some_and(|id| items.iter().any(|i| i.eq_ignore_ascii_case(&id)))
}

/// `CheckWorkstationAction`.
pub(crate) fn works(p: &Post, cx: &mut Cx<'_>) -> bool {
    let who = cx.targets(&p.npc_tag);
    let who = who.into_iter().find_map(Target::character);
    let world = cx.sim.world();
    who.is_some_and(|e| lives_here(world, e) && works_at(world, e, &p.items))
}

/// Something happens to people; false: nobody is there yet, or the player is
/// not at an outpost of theirs.
pub(crate) fn happens(p: &PeopleDeed, cx: &mut Cx<'_>) -> bool {
    if !cx.sh.campaign || !makers::own_outpost(cx.sim.world()) {
        return false;
    }
    let me = cx.sim.controlled();
    let all = cx.targets(&p.tag);
    let world = cx.sim.world();
    let mut who = Vec::new();
    for e in all.into_iter().filter_map(Target::character) {
        let id = w::game_id(world, e).filter(|id| Some(*id) != me);
        let known = crate::sim::info::info_of(world, e).is_some();
        if let Some(id) = id.filter(|_| known && !w::dead(world, e)) {
            who.push(id);
        }
    }
    if who.is_empty() {
        return false;
    }
    let what = p.what.clone();
    campaign::request(cx.sim, CampaignRequest::Residents { what, who });
    true
}

/// A talk: asks for the words, shows them, and waits until the box closes.
pub(crate) fn talk(t: &Talk, id: u16, stage: &mut Stage, key: u32, cx: &mut Cx<'_>) {
    match stage {
        Stage::New => {
            if !cx.sh.campaign {
                *stage = Stage::Done;
                return;
            }
            let what = Box::new(t.what.clone());
            cx.sh.talks.push((key, None));
            campaign::request(cx.sim, CampaignRequest::Service { action: key, what });
            *stage = Stage::Asked;
        }
        Stage::Asked => {
            let Some(i) = cx.sh.talks.iter().position(|(k, _)| *k == key) else {
                *stage = Stage::Done;
                return;
            };
            if cx.sh.talks[i].1.is_none() {
                return;
            }
            let (_, words) = cx.sh.talks.swap_remove(i);
            // Empty: it could not be done.
            let Some(text) = words.filter(|w| !w.is_empty()) else {
                *stage = Stage::Done;
                return;
            };
            let speaker = cx.targets(&t.speaker_tag);
            let speaker = speaker.into_iter().find_map(Target::character);
            let speaker = speaker.and_then(|e| w::game_id(cx.sim.world(), e));
            cx.sh.outbox.push(EventUi::Conversation {
                id,
                speaker,
                text,
                options: vec![cx.sh.text("ok")],
                ending: vec![0, -1],
                sprite: String::new(),
                dialog_type: 0,
                continue_conversation: false,
                fade_to_black: false,
                hide_close_button: false,
            });
            if !cx.sh.conversation_box.contains(&id) {
                cx.sh.conversation_box.push(id);
            }
            cx.sh.last_conversation = Some((cx.ev.uid, cx.sh.time));
            *stage = Stage::Open;
        }
        Stage::Open => {
            cx.sh.last_conversation = Some((cx.ev.uid, cx.sh.time));
            if !cx.sh.conversation_box.contains(&id) {
                *stage = Stage::Done;
            }
        }
        Stage::Done => {}
    }
}

/// `OpenCampaignInteractionAction`: the window of somebody's service opens
/// for the player.
pub(crate) fn menu(speaker: &str, target: &str, kind: &str, cx: &mut Cx<'_>) {
    let kind = InteractionType::parse(kind);
    if kind == InteractionType::None || target.is_empty() {
        tracing::error!("OpenCampaignInteractionAction: no InteractionType or no TargetTag");
        return;
    }
    let npc = cx.targets(speaker).into_iter().find_map(Target::character);
    let Some(npc) = npc.and_then(|e| w::game_id(cx.sim.world(), e)) else {
        tracing::error!("OpenCampaignInteractionAction: nobody has the tag \"{speaker}\"");
        return;
    };
    let me = cx.sim.controlled();
    let meant = cx.targets(target).into_iter().filter_map(Target::character);
    let ids: Vec<_> = meant.collect();
    let world = cx.sim.world();
    if cx.sh.campaign
        && ids
            .iter()
            .any(|e| w::game_id(world, *e) == me && me.is_some())
    {
        cx.sh.outbox.push(EventUi::Service { npc, kind });
    }
}

/// `OutpostCeasefireAction`: the people of the outpost begin or end it.
pub(crate) fn ceasefire(sim: &mut Simulation, on: bool) {
    let world = sim.world_mut();
    let mut all = w::all_outpost_npcs(world);
    all.sort_unstable();
    all.dedup();
    for e in all {
        // Also those a mission brought are listed.
        if w::team(world, e) != Team::FriendlyNpc || w::dead(world, e) {
            continue;
        }
        conduct::set_ceasefire(world, e, on);
        if on {
            // Whoever fights already does not look again whether to.
            controller::begin_anew(world, e);
        }
    }
}

impl Simulation {
    /// The words of a talk an event asked the campaign for; `None`: it could
    /// not be done.
    pub fn answer_event_talk(&mut self, action: u32, text: Option<String>) {
        if let Some(mut m) = self.events_mut() {
            let asked = m.shared.talks.iter_mut();
            for (_, a) in asked.filter(|(k, _)| *k == action) {
                *a = Some(text.clone().unwrap_or_default());
            }
        }
    }

    /// Things in the player's submarines that a service of the outpost takes
    /// away; returns how many.
    pub fn clean_submarines(&mut self, what: &Service) -> usize {
        let Service::Cleanup {
            items,
            tags,
            empty,
            below,
            ..
        } = what
        else {
            return 0;
        };
        let named = |all: &[String], id: &str| all.iter().any(|i| i.eq_ignore_ascii_case(id));
        let subs = self.player_subs();
        let mut gone = Vec::new();
        for t in self.trade_items() {
            // What somebody carries stays.
            if t.character.is_some() || !t.sub.is_some_and(|s| subs.contains(&s)) {
                continue;
            }
            let world = self.world();
            let Some(e) = w::entity(world, t.id) else {
                continue;
            };
            let wanted =
                named(items, &t.prefab) || tags.iter().any(|x| w::item_has_tag(world, e, x));
            let full = !t.contents.is_empty();
            let worn = t.condition_percent < *below;
            if wanted && worn && !(*empty && full) {
                gone.push(t.id);
            }
        }
        for id in &gone {
            self.remove_item(*id);
        }
        gone.len()
    }
}
