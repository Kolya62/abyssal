// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `ConversationAction`: speaker and talk interaction, starting and
//! showing the dialog, interruption, options, reset and jumps. What a
//! server does for several players is in [`super::conversation_net`].
//!
//! Rules: `docs/specs/event-actions.md` §5.1–§5.8.
//!
//! Not modelled yet: the speaker's forced follow order, facing and the
//! remembered idle/go-to objectives (§5.4.1, §5.4.2 step 3), the human
//! AI's "campaign interaction allowed" test, and input-blocking menus.

use abyssal_content::events::actions::{ActionKind, ConversationDef};
use bevy_ecs::prelude::Entity;

use super::runner::{Cx, Grp, St};
use super::targets::Target;
use super::world as w;
use super::{CampaignInteraction, EventUi, Shared};

// Matches original behaviour: interruption distance between the speaker
// and every target (§5.5).
const INTERRUPT_DISTANCE: f32 = 300.0;
// Matches original behaviour: a conversation of another unfinished event
// shown less than 5 s ago blocks a new one (§5.4.2 step 2).
const BLOCK_TIME: f64 = 5.0;
// Matches original behaviour: force-say delay (§5.4.2 step 5).
const FORCE_SAY_DELAY: f32 = 0.7;

/// Runtime state of a conversation.
pub(crate) struct Conv {
    /// Network id.
    pub id: u16,
    pub speaker: Option<Entity>,
    pub force_say: Option<Target>,
    pub selected: i32,
    pub opened: bool,
    pub interrupted: bool,
    pub start_delay: f32,
    pub invoker: Option<Entity>,
    pub from_parent: bool,
    pub options: Vec<Grp>,
    pub interrupt: Option<Grp>,
    /// Characters of a server's players who see the dialog.
    pub shown_to: Vec<Entity>,
    /// Those who do not want to see it, and until when.
    pub ignoring: Vec<(Entity, f64)>,
}

impl Conv {
    pub fn new(def: &ConversationDef, sh: &mut Shared) -> Self {
        Self {
            id: sh.conversation_id(),
            speaker: None,
            force_say: None,
            selected: -1,
            opened: false,
            interrupted: false,
            start_delay: 0.0,
            invoker: None,
            from_parent: false,
            options: def
                .options
                .iter()
                .map(|o| Grp::new(&o.actions, sh))
                .collect(),
            interrupt: def.interrupt.as_ref().map(|g| Grp::new(g, sh)),
            shown_to: Vec::new(),
            ignoring: Vec::new(),
        }
    }

    pub fn update(&mut self, def: &ConversationDef, key: u32, cx: &mut Cx<'_>) {
        self.start_delay -= cx.dt;
        if self.start_delay > 0.0 {
            return;
        }
        if self.interrupted {
            if let Some(g) = &mut self.interrupt {
                g.update(cx);
            }
            return;
        }
        if self.selected < 0 {
            if (self.opened || !def.only_interrupt_in_dialogue)
                && self.should_interrupt(def, true, cx)
            {
                self.release(key, cx);
                self.interrupted = true;
                return;
            }
            if self.opened && cx.sh.serves {
                self.keep_shown(cx);
                return;
            }
            if self.opened {
                cx.sh.last_conversation = Some((cx.ev.uid, cx.sh.time));
                if !cx.sh.conversation_box.contains(&self.id) {
                    // Closed some other way: shown again.
                    self.reset(def, false, key, cx);
                }
                return;
            }
            if !def.speaker_tag.is_empty() {
                let speaker = cx
                    .targets(&def.speaker_tag)
                    .into_iter()
                    .find_map(Target::character);
                if self.speaker.is_some() && self.speaker != speaker {
                    cx.sh.interactions.retain(|i| i.owner != key);
                }
                self.speaker = speaker;
                let Some(speaker) =
                    speaker.filter(|&s| !w::removed(cx.sim.world(), Target::Character(s)))
                else {
                    self.force_say = cx
                        .targets(&def.speaker_tag)
                        .into_iter()
                        .find(|t| matches!(t, Target::Character(_) | Target::Item(_)));
                    if self.force_say.is_some() {
                        self.start(def, None, None, key, cx);
                    }
                    return;
                };
                let other = cx
                    .sh
                    .interactions
                    .iter()
                    .find(|i| i.npc == speaker && i.talk && i.owner != key)
                    .map(|i| i.priority);
                if let Some(p) = other
                    && def.priority <= p
                    && def.wait_for_interaction
                {
                    return;
                }
                if !def.wait_for_interaction || self.from_parent {
                    self.start(def, Some(speaker), None, key, cx);
                } else if !cx.sh.interactions.iter().any(|i| i.owner == key) {
                    cx.sh.interactions.retain(|i| i.npc != speaker);
                    cx.sh.interactions.push(CampaignInteraction {
                        npc: speaker,
                        talk: true,
                        owner: key,
                        priority: def.priority,
                    });
                }
                return;
            }
            self.start(def, None, None, key, cx);
            return;
        }
        if self.should_interrupt(def, false, cx) {
            self.release(key, cx);
            self.interrupted = true;
        } else if let Some(g) = self.options.get_mut(self.selected as usize) {
            g.update(cx);
        }
    }

    /// The player used the speaker (the talk interaction).
    pub fn on_interact(
        &mut self,
        def: &ConversationDef,
        key: u32,
        npc: Entity,
        who: Entity,
        cx: &mut Cx<'_>,
    ) {
        if self.speaker == Some(npc) && !self.opened {
            self.start(def, Some(npc), Some(who), key, cx);
            if self.opened {
                self.invoker = Some(who);
                if !def.invoker_tag.is_empty() {
                    cx.ev.targets.remove_tag(&def.invoker_tag);
                    cx.tag(&def.invoker_tag, Target::Character(who));
                }
            }
        }
    }

    /// The player chose an option.
    pub fn on_response(&mut self, def: &ConversationDef, option: i32, cx: &mut Cx<'_>) {
        if !self.opened || self.selected >= 0 || self.interrupted {
            return;
        }
        if !def.options.is_empty() && (option < 0 || option as usize >= def.options.len()) {
            tracing::warn!("conversation {}: option {option} out of range", self.id);
            return;
        }
        self.selected = option.max(0);
        let ending = def.ending_options();
        let closes = if def.options.is_empty() {
            !def.continue_conversation
        } else {
            ending.contains(&option)
        };
        if closes {
            close_box(cx.sh);
        }
    }

    pub(super) fn valid_targets(&self, def: &ConversationDef, cx: &mut Cx<'_>) -> Vec<Entity> {
        let world_targets = cx.targets(&def.target_tag);
        let world = cx.sim.world();
        world_targets
            .into_iter()
            .filter_map(Target::character)
            .filter(|&e| {
                !w::removed(world, Target::Character(e))
                    && !w::dead(world, e)
                    && !w::incapacitated(world, e)
                    && w::is_player(world, e)
                    && (self.opened || !self.ignores(e, cx.sh.time))
            })
            .collect()
    }

    fn should_interrupt(&self, def: &ConversationDef, with_targets: bool, cx: &mut Cx<'_>) -> bool {
        let mut targets = Vec::new();
        if with_targets {
            if !def.target_tag.is_empty() {
                targets = self.valid_targets(def, cx);
                if targets.is_empty() {
                    return true;
                }
            } else if let Some(inv) = self.invoker {
                let world = cx.sim.world();
                if w::removed(world, Target::Character(inv))
                    || w::dead(world, inv)
                    || w::incapacitated(world, inv)
                    || !w::is_player(world, inv)
                {
                    return true;
                }
                targets.push(inv);
            }
        }
        let Some(speaker) = self.speaker else {
            return false;
        };
        let world = cx.sim.world();
        if !targets.is_empty() && !def.ignore_interrupt_distance {
            let sp = w::position(world, Target::Character(speaker));
            let all_far =
                targets
                    .iter()
                    .all(|&t| match (sp, w::position(world, Target::Character(t))) {
                        (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]) > INTERRUPT_DISTANCE,
                        _ => true,
                    });
            if all_far {
                return true;
            }
        }
        w::removed(world, Target::Character(speaker))
            || w::dead(world, speaker)
            || (self.opened && w::incapacitated(world, speaker))
    }

    fn blocked(&self, targets: &[Entity], cx: &Cx<'_>) -> bool {
        if cx.sh.serves {
            return self.blocked_for(targets, BLOCK_TIME, cx);
        }
        cx.sh.last_conversation.is_some_and(|(uid, t)| {
            uid != cx.ev.uid && !cx.sh.finished_uids.contains(&uid) && cx.sh.time - t < BLOCK_TIME
        })
    }

    /// Starting the conversation (§5.4.2); `who` has asked the speaker.
    fn start(
        &mut self,
        def: &ConversationDef,
        speaker: Option<Entity>,
        who: Option<Entity>,
        key: u32,
        cx: &mut Cx<'_>,
    ) {
        if !def.target_tag.is_empty() {
            let valid = self.valid_targets(def, cx);
            if valid.is_empty() || self.blocked(&valid, cx) {
                return;
            }
            // Somebody it is not meant for.
            if who.is_some_and(|w| !valid.contains(&w)) {
                return;
            }
        } else {
            let asked: Vec<Entity> = who.into_iter().collect();
            if cx.sh.serves && !self.anybody_there(cx) || self.blocked(&asked, cx) {
                return;
            }
        }
        if def.force_say && !def.force_say_only_others {
            let text = if def.force_say_text.is_empty() {
                def.text.tag.clone()
            } else {
                def.force_say_text.clone()
            };
            let line = cx.sh.text(&text);
            if let Some(id) = speaker
                .map(Target::Character)
                .or(self.force_say)
                .and_then(|t| t.entity())
                .and_then(|e| w::game_id(cx.sim.world(), e))
            {
                let kind = def
                    .force_say_in_radio
                    .then_some(crate::sim::crew::chat::ChatKind::Radio);
                cx.sim.speak(id, &line, kind, FORCE_SAY_DELAY, None, 0.0);
            }
        }
        let text = super::actions::display_text(&def.text, cx);
        let text = text.replace("\\n", "\n");
        let text = match speaker
            .and_then(|s| super::actions::entity_name(cx.sim.world(), Target::Character(s)))
        {
            Some(n) => text.replace("[speakername]", &n),
            None => text,
        };
        if cx.sh.serves {
            self.show(def, speaker, who, text, cx);
        } else {
            self.show_here(def, speaker, text, cx);
        }
        // Direct sub-conversations open without another interaction.
        for g in &mut self.options {
            for n in &mut g.nodes {
                if let (ActionKind::Conversation(_), St::Conv(c)) = (&n.def.kind, &mut n.st) {
                    c.speaker = speaker;
                    c.force_say = self.force_say;
                    c.invoker = self.invoker;
                    c.from_parent = true;
                }
            }
        }
        self.speaker = speaker;
        self.opened = true;
        cx.sh.interactions.retain(|i| i.owner != key);
    }

    /// Shows the dialog to the player of this machine.
    fn show_here(
        &self,
        def: &ConversationDef,
        speaker: Option<Entity>,
        text: String,
        cx: &mut Cx<'_>,
    ) {
        let options: Vec<String> = def.options.iter().map(|o| cx.sh.text(&o.text)).collect();
        cx.sh.outbox.push(EventUi::Conversation {
            id: self.id,
            speaker: speaker.and_then(|s| w::game_id(cx.sim.world(), s)),
            text,
            options,
            ending: def.ending_options(),
            sprite: def.event_sprite.clone(),
            dialog_type: def.dialog_type,
            continue_conversation: def.continue_conversation,
            fade_to_black: def.fade_to_black,
            hide_close_button: def.disable_close_button,
        });
        if !cx.sh.conversation_box.contains(&self.id) {
            cx.sh.conversation_box.push(self.id);
        }
        cx.sh.fade = def.fade_to_black;
        cx.sh.last_conversation = Some((cx.ev.uid, cx.sh.time));
    }

    /// Releasing the speaker (§5.4.1).
    fn release(&mut self, key: u32, cx: &mut Cx<'_>) {
        self.force_say = None;
        cx.sh.interactions.retain(|i| i.owner != key);
    }

    pub fn finished(
        &mut self,
        def: &ConversationDef,
        key: u32,
        cx: &mut Cx<'_>,
    ) -> (bool, Option<String>) {
        if self.interrupted {
            if self.opened {
                if cx.sh.serves {
                    self.tell_interrupted(cx);
                }
                remove_from_box(cx.sh, self.id);
                self.release(key, cx);
                self.opened = false;
            }
            return match &mut self.interrupt {
                None => (
                    true,
                    def.end_event_if_interrupted
                        .then(|| def.interrupted_goto_label.clone()),
                ),
                Some(g) => g.finished(cx),
            };
        }
        if def.continue_automatically && def.options.is_empty() {
            return (self.opened, None);
        }
        if self.selected >= 0 {
            let r = match self.options.get_mut(self.selected as usize) {
                None => (true, None),
                Some(g) => g.finished(cx),
            };
            if r.0 {
                self.release(key, cx);
            }
            return r;
        }
        (false, None)
    }

    pub fn reset(
        &mut self,
        _def: &ConversationDef,
        end_conversations: bool,
        key: u32,
        cx: &mut Cx<'_>,
    ) {
        for g in &mut self.options {
            g.reset(end_conversations, cx);
        }
        self.release(key, cx);
        self.selected = -1;
        self.interrupted = false;
        if end_conversations {
            self.invoker = None;
            if self.opened || cx.sh.conversation_box.contains(&self.id) {
                remove_from_box(cx.sh, self.id);
            }
        }
        self.opened = false;
        self.speaker = None;
    }

    pub fn set_goto(&mut self, label: &str) -> bool {
        self.selected = -1;
        for (i, g) in self.options.iter_mut().enumerate() {
            if g.set_goto(label) {
                self.selected = i as i32;
                self.interrupted = false;
                self.opened = true;
                return true;
            }
        }
        false
    }
}

/// Closes the conversation box (every conversation in it).
pub(super) fn close_box(sh: &mut Shared) {
    for id in std::mem::take(&mut sh.conversation_box) {
        sh.outbox.push(EventUi::CloseConversation { id });
    }
}

/// Closes this action's dialog: the box closes when it shows it.
fn remove_from_box(sh: &mut Shared, id: u16) {
    if sh.conversation_box.contains(&id) {
        close_box(sh);
    }
}
