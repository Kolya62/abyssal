// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a server does with a conversation: several players see it, the first answer counts, and
//! somebody who cannot look at it now is left alone for a while.
//!
//! Rules: `docs/specs/net-missions.md` §7, `docs/specs/event-actions.md` §5.7.

use abyssal_content::events::actions::ConversationDef;
use bevy_ecs::prelude::Entity;

use super::conversation::Conv;
use super::news::{Audience, EventNews, Talk};
use super::runner::Cx;
use super::targets::Target;
use super::world as w;

// Matches original behaviour: how long somebody who ignores a conversation is left alone, and how
// much later it starts again when nobody is left who sees it.
const IGNORE_TIME: f64 = 3.0;
const AGAIN_AFTER: f32 = 4.0;

impl Conv {
    /// The player of this character does not want to see it now.
    pub(super) fn ignores(&self, who: Entity, now: f64) -> bool {
        self.ignoring
            .iter()
            .any(|&(e, until)| e == who && now < until)
    }

    /// Some player could see it.
    pub(super) fn anybody_there(&self, cx: &Cx<'_>) -> bool {
        w::players(cx.sim.world())
            .into_iter()
            .any(|p| !self.ignores(p, cx.sh.time))
    }

    /// Another event talks with one of `targets` (nobody: with anybody).
    pub(super) fn blocked_for(&self, targets: &[Entity], time: f64, cx: &Cx<'_>) -> bool {
        cx.sh.last_talks.iter().any(|&(who, event, _, at)| {
            (targets.is_empty() || targets.contains(&who))
                && event != cx.ev.uid
                && !cx.sh.finished_uids.contains(&event)
                && cx.sh.time - at < time
        })
    }

    /// Shows the dialog to those it is for: the players with the target tag, else the one who has
    /// asked, else everybody.
    pub(super) fn show(
        &mut self,
        def: &ConversationDef,
        speaker: Option<Entity>,
        who: Option<Entity>,
        text: String,
        cx: &mut Cx<'_>,
    ) {
        let players = w::players(cx.sim.world());
        self.shown_to = if def.target_tag.is_empty() {
            let now = cx.sh.time;
            players
                .into_iter()
                .filter(|&p| !self.ignores(p, now) && who.is_none_or(|w| w == p))
                .collect()
        } else {
            let mut tagged: Vec<Entity> = cx
                .targets(&def.target_tag)
                .into_iter()
                .filter_map(Target::character)
                .filter(|c| players.contains(c))
                .collect();
            tagged.dedup();
            tagged
        };
        self.keep_shown(cx);
        let talk = Talk {
            speaker: speaker.and_then(|s| w::game_id(cx.sim.world(), s)),
            text,
            fade_to_black: def.fade_to_black,
            hide_close_button: def.disable_close_button,
            options: def.options.iter().map(|o| o.text.clone()).collect(),
            endings: def.ending_options(),
            ..self.closing(def)
        };
        let to = self.audience(&self.shown_to, cx);
        cx.sh.tell(to, EventNews::Talk(talk));
    }

    /// Notes that the players still look at it.
    pub(super) fn keep_shown(&self, cx: &mut Cx<'_>) {
        let (event, now) = (cx.ev.uid, cx.sh.time);
        for &p in &self.shown_to {
            cx.sh.last_talks.retain(|t| t.0 != p);
            cx.sh.last_talks.push((p, event, self.id, now));
        }
    }

    /// The message that closes the dialog.
    fn closing(&self, def: &ConversationDef) -> Talk {
        Talk {
            id: self.id,
            sprite: def.event_sprite.clone(),
            dialog_type: def.dialog_type,
            continues: def.continue_conversation,
            ..Talk::default()
        }
    }

    fn audience(&self, who: &[Entity], cx: &Cx<'_>) -> Audience {
        let world = cx.sim.world();
        Audience::Of(who.iter().filter_map(|&e| w::game_id(world, e)).collect())
    }

    /// The conversation breaks off: everybody closes it, and whatever else this event shows them.
    pub(super) fn tell_interrupted(&mut self, cx: &mut Cx<'_>) {
        let close = |id| {
            EventNews::Talk(Talk {
                id,
                ..Talk::default()
            })
        };
        cx.sh.tell(Audience::Everyone, close(self.id));
        let others: Vec<(Entity, u16)> = cx
            .sh
            .last_talks
            .iter()
            .filter(|t| t.1 == cx.ev.uid && t.2 != self.id)
            .map(|t| (t.0, t.2))
            .collect();
        for (who, id) in others {
            let to = self.audience(&[who], cx);
            cx.sh.tell(to, close(id));
        }
        self.shown_to.clear();
    }

    /// A player has answered; `None`: they cannot look at it now.
    pub(super) fn on_answer(
        &mut self,
        def: &ConversationDef,
        who: Entity,
        option: Option<u8>,
        key: u32,
        cx: &mut Cx<'_>,
    ) {
        let now = cx.sh.time;
        let sees = self.shown_to.contains(&who) && !self.ignores(who, now);
        if !sees {
            self.ignore(def, who, key, cx);
            return;
        }
        if !self.opened || self.selected >= 0 {
            // Too late: somebody else was faster, or the event has gone on.
            let to = self.audience(&[who], cx);
            let talk = self.closing(def);
            cx.sh.tell(to, EventNews::Talk(talk));
            return;
        }
        let Some(option) = option else {
            self.ignore(def, who, key, cx);
            if self.shown_to.iter().all(|&p| self.ignores(p, now)) {
                self.start_delay = AGAIN_AFTER;
                self.invoker = None;
            }
            return;
        };
        if !def.options.is_empty() && usize::from(option) >= def.options.len() {
            tracing::debug!("conversation {}: there is no option {option}", self.id);
            return;
        }
        self.selected = i32::from(option);
        if def.options.is_empty() {
            return;
        }
        let others: Vec<Entity> = self
            .shown_to
            .iter()
            .copied()
            .filter(|&p| p != who && !self.ignores(p, now))
            .collect();
        let chosen = EventNews::Chosen {
            id: self.id,
            option: self.selected,
            closes: def.ending_options().contains(&self.selected),
        };
        let to = self.audience(&others, cx);
        cx.sh.tell(to, chosen);
    }

    /// Leaves a player alone for a while; the conversation begins anew for the others.
    fn ignore(&mut self, def: &ConversationDef, who: Entity, key: u32, cx: &mut Cx<'_>) {
        self.ignoring.retain(|(e, _)| *e != who);
        self.ignoring.push((who, cx.sh.time + IGNORE_TIME));
        cx.sh.last_talks.retain(|t| !(t.0 == who && t.2 == self.id));
        self.reset(def, true, key, cx);
    }
}
