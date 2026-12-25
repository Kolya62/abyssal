// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Scripted events in a multiplayer round: what a server's events tell the players, what the
//! players answer, and how a client shows what it is told.
//!
//! Rules: `docs/specs/net-missions.md` §7 (`event-actions.md` §5.7 for the conversations).
//!
//! Events run on the server only. Its event manager notes what players see as [`EventNews`], each
//! with the characters whose players hear of it; the session sends them. On a client the manager
//! runs nothing and only keeps the interface's state: what the server tells goes into the same
//! [`EventUi`] messages a single-player round makes, and the player's answers wait for the session.

use abyssal_content::events::EventPrefab;
use abyssal_content::events::actions::{ActionKind, EventState, MessageBoxDef};
use bevy_ecs::prelude::{Entity, World};

use super::actions::{objective_op, show_message_box};
use super::{CampaignInteraction, EventManager, EventUi, Shared, Target};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::net::NetRole;

/// Whose players hear of something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Audience {
    /// All of them.
    Everyone,
    /// Those of these characters.
    Of(Vec<EntityId>),
}

/// A conversation as the players see it. Without a text and options it closes the dialog.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Talk {
    /// The number an answer names.
    pub id: u16,
    /// The picture beside it.
    pub sprite: String,
    /// 0 Regular, 1 Small, 2 Mission.
    pub dialog_type: u8,
    /// The dialog stays open for the next conversation.
    pub continues: bool,
    /// Who speaks.
    pub speaker: Option<EntityId>,
    /// What they say.
    pub text: String,
    /// The screen goes dark.
    pub fade_to_black: bool,
    /// Without options there is no close button.
    pub hide_close_button: bool,
    /// The options: text tags or plain texts.
    pub options: Vec<String>,
    /// Which options close the dialog (−1: the close button).
    pub endings: Vec<i32>,
}

/// What an event tells players.
#[derive(Debug, Clone, PartialEq)]
pub enum EventNews {
    /// Show this conversation, or close it.
    Talk(Talk),
    /// Somebody else has chosen an option.
    Chosen {
        /// The conversation.
        id: u16,
        /// The option.
        option: i32,
        /// The dialog closes.
        closes: bool,
    },
    /// Status effects act on these entities.
    Effects {
        /// The event.
        event: String,
        /// The number of the action in the event's element.
        action: u32,
        /// The targets.
        targets: Vec<EntityId>,
    },
    /// An objective begins, ends or goes.
    Objective(ObjectiveNews),
    /// A message box is made or closed.
    MessageBox(Box<MessageBoxDef>),
    /// A line of the event log.
    LogEntry {
        /// The event.
        event: String,
        /// The entry.
        entry: String,
        /// The text.
        text: String,
        /// Also shown as a message.
        send_message: bool,
        /// Stays when the event is over.
        persistent: bool,
    },
    /// How an event stands in the log.
    LogState {
        /// The event.
        event: String,
        /// Its state.
        state: EventState,
    },
    /// An event leaves the log.
    LogRemove {
        /// The event.
        event: String,
    },
}

/// What happens to an objective.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectiveNews {
    /// `EventObjectiveAction` `Type`.
    pub op: u8,
    /// The objective.
    pub identifier: String,
    /// The tag of its text.
    pub objective_tag: String,
    /// The tag of an info box's text.
    pub text_tag: String,
    /// The objective above it.
    pub parent: String,
    /// It can be completed.
    pub can_be_completed: bool,
}

/// An answer of a player to a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// The conversation.
    pub id: u16,
    /// The option; `None`: the player cannot look at it now.
    pub option: Option<u8>,
}

/// The conversation a client shows.
#[derive(Debug, Clone, Default)]
pub(crate) struct ToldTalk {
    id: u16,
    options: usize,
    endings: Vec<i32>,
    continues: bool,
}

impl Shared {
    /// Notes something for the players.
    pub fn tell(&mut self, to: Audience, news: EventNews) {
        if self.serves {
            self.news.push((to, news));
        }
    }
}

/// The players among the targets of a tag, or everybody without one.
pub(crate) fn audience(tag: &str, targets: &[Target], world: &World) -> Audience {
    if tag.is_empty() {
        return Audience::Everyone;
    }
    let players = super::world::players(world);
    let mut to: Vec<EntityId> = targets
        .iter()
        .filter_map(|t| t.character())
        .filter(|c| players.contains(c))
        .filter_map(|c| super::world::game_id(world, c))
        .collect();
    to.dedup();
    Audience::Of(to)
}

impl Simulation {
    /// Tells the event manager which side of a multiplayer round it is on.
    pub(crate) fn set_event_role(&mut self, role: NetRole) {
        if let Some(mut m) = self.world_mut().get_resource_mut::<EventManager>() {
            m.shared.serves = role == NetRole::Server;
        }
    }

    /// Takes what the events of a server tell the players.
    pub fn take_event_news(&mut self) -> Vec<(Audience, EventNews)> {
        self.world_mut()
            .get_resource_mut::<EventManager>()
            .map(|mut m| std::mem::take(&mut m.shared.news))
            .unwrap_or_default()
    }

    /// A client's player answers a conversation of the server.
    pub fn event_answer(&mut self, player: EntityId, answer: Answer) {
        let Some(who) = super::world::entity(self.world(), player) else {
            return;
        };
        if let Some(mut m) = self.world_mut().get_resource_mut::<EventManager>() {
            m.shared.answers.push((who, answer));
        }
    }

    /// Whom the players can talk to now, and what they can examine: `true` = a conversation.
    #[must_use]
    pub fn event_offers(&self) -> Vec<(EntityId, bool)> {
        let Some(m) = self.world().get_resource::<EventManager>() else {
            return Vec::new();
        };
        let id = |e| super::world::game_id(self.world(), e);
        let mut offers: Vec<_> = { m.shared.interactions.iter() }
            .filter_map(|i| Some((id(i.npc)?, i.talk)))
            .collect();
        // Talking goes first where both are offered.
        offers.sort_unstable_by_key(|&(id, talk)| (id, !talk));
        offers.dedup_by_key(|o| o.0);
        offers
    }

    /// Takes the answers this client's player has given.
    pub fn take_event_answers(&mut self) -> Vec<Answer> {
        self.world_mut()
            .get_resource_mut::<EventManager>()
            .map(|mut m| std::mem::take(&mut m.shared.to_server))
            .unwrap_or_default()
    }

    /// The character or item offers an interaction on this client, or no longer: `talk` is a
    /// conversation, else it can be examined.
    pub fn told_interaction(&mut self, of: EntityId, talk: Option<bool>) {
        let Some(e) = super::world::entity(self.world(), of) else {
            return;
        };
        let Some(mut m) = self.world_mut().get_resource_mut::<EventManager>() else {
            return;
        };
        m.shared.interactions.retain(|i| i.npc != e);
        if let Some(talk) = talk {
            m.shared.interactions.push(CampaignInteraction {
                npc: e,
                talk,
                owner: 0,
                priority: 0,
            });
        }
    }

    /// Shows on this client what the server's events tell.
    pub fn told_event(&mut self, news: &EventNews) {
        if let EventNews::Effects {
            event,
            action,
            targets,
        } = news
        {
            self.told_effects(event, *action, targets);
            return;
        }
        let Some(mut m) = self.world_mut().get_resource_mut::<EventManager>() else {
            return;
        };
        let sh = &mut m.shared;
        match news {
            EventNews::Talk(talk) => told_talk(sh, talk),
            EventNews::Chosen { id, closes, .. } => {
                if *closes && sh.told_talk.as_ref().is_some_and(|t| t.id == *id) {
                    close(sh);
                }
            }
            EventNews::Objective(o) => {
                let tag = if o.objective_tag.is_empty() {
                    &o.identifier
                } else {
                    &o.objective_tag
                };
                objective_op(sh, o.op, &o.identifier, tag, &o.parent, o.can_be_completed);
            }
            EventNews::MessageBox(def) => show_message_box(def, sh),
            EventNews::LogEntry {
                event,
                entry,
                text,
                send_message,
                persistent,
            } => {
                sh.log_entry(event, entry, text, *persistent);
                sh.outbox.push(EventUi::LogEntry {
                    event: event.clone(),
                    entry: entry.clone(),
                    text: text.replace("\\n", "\n"),
                    send_message: *send_message,
                });
            }
            EventNews::LogState { event, state } => {
                if let Some(l) = sh
                    .log
                    .iter_mut()
                    .find(|(e, ..)| e.eq_ignore_ascii_case(event))
                {
                    l.1 = *state;
                }
            }
            EventNews::LogRemove { event } => {
                sh.log.retain(|(e, ..)| !e.eq_ignore_ascii_case(event));
                sh.outbox.push(EventUi::LogRemove {
                    event: event.clone(),
                });
            }
            EventNews::Effects { .. } => {}
        }
    }

    fn told_effects(&mut self, event: &str, action: u32, targets: &[EntityId]) {
        let content = self
            .world()
            .get_resource::<EventManager>()
            .map(|m| std::sync::Arc::clone(&m.shared.content));
        let same = |p: &std::sync::Arc<EventPrefab>| p.identifier.eq_ignore_ascii_case(event);
        let found = content.and_then(|c| {
            let n = c.all_prefabs().iter().position(same)?;
            Some((n, std::sync::Arc::clone(&c.all_prefabs()[n])))
        });
        let Some((number, prefab)) = found else {
            tracing::debug!("status effects of the unknown event \"{event}\"");
            return;
        };
        let Some(def) = prefab.scripted() else {
            return;
        };
        let mut all = Vec::new();
        for a in &def.actions {
            a.walk(1, &mut all);
        }
        let effects = all.into_iter().find_map(|(a, _)| match &a.kind {
            ActionKind::StatusEffect { effects, .. } if a.index == action => Some(effects),
            _ => None,
        });
        let Some(effects) = effects else {
            tracing::debug!("event \"{event}\": action {action} has no status effects");
            return;
        };
        let targets: Vec<Target> = targets
            .iter()
            .filter_map(|&id| {
                let e: Entity = super::world::entity(self.world(), id)?;
                super::world::target_of(self.world(), e)
            })
            .collect();
        let key = (number as u64) << 24;
        // Matches original behaviour: a client applies them for a whole second at once.
        self.as_told(|sim| {
            super::actions::apply_status_effects(sim, effects, &targets, (key, action), 1.0);
        });
    }
}

/// A conversation of the server on a client.
fn told_talk(sh: &mut Shared, talk: &Talk) {
    if talk.text.is_empty() && talk.options.is_empty() {
        if sh.conversation_box.contains(&talk.id) {
            close(sh);
        }
        return;
    }
    if sh.conversation_box.last() == Some(&talk.id) {
        return;
    }
    sh.told_talk = Some(ToldTalk {
        id: talk.id,
        options: talk.options.len(),
        endings: talk.endings.clone(),
        continues: talk.continues,
    });
    let options = talk.options.iter().map(|o| sh.text(o)).collect();
    sh.outbox.push(EventUi::Conversation {
        id: talk.id,
        speaker: talk.speaker,
        text: talk.text.replace("\\n", "\n"),
        options,
        ending: talk.endings.clone(),
        sprite: talk.sprite.clone(),
        dialog_type: talk.dialog_type,
        continue_conversation: talk.continues,
        fade_to_black: talk.fade_to_black,
        hide_close_button: talk.hide_close_button,
    });
    if !sh.conversation_box.contains(&talk.id) {
        sh.conversation_box.push(talk.id);
    }
    sh.fade = talk.fade_to_black;
}

fn close(sh: &mut Shared) {
    sh.told_talk = None;
    super::conversation::close_box(sh);
}

/// The player of a client has chosen: the server hears of it, and the dialog closes if nothing
/// follows.
pub(crate) fn chosen_here(sh: &mut Shared, id: u16, option: i32) {
    let Some(talk) = sh.told_talk.clone().filter(|t| t.id == id) else {
        return;
    };
    sh.to_server.push(Answer {
        id,
        option: Some(u8::try_from(option.max(0)).unwrap_or(0)),
    });
    let closes = if talk.options == 0 {
        !talk.continues
    } else {
        talk.endings.contains(&option)
    };
    if closes {
        close(sh);
    }
}
