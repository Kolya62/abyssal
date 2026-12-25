// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The event manager of a round and the scripted-event runner: active
//! and queued events, targets, the action protocol, and the actions that
//! act on the simulation. What players see (dialogs, message boxes,
//! objectives, highlights, icons, the event log) leaves as [`EventUi`]
//! messages for the client.
//!
//! Rules: `docs/specs/events.md` §3, §5.1 steps 10–11, §5.7–§5.8, §9,
//! §11, §12; `docs/specs/event-actions.md` (actions); content in
//! `abyssal_content::events`.
//!
//! Abyssal design (`events.md` §16): the manager is an ECS resource. Its
//! update runs at the start of every tick, before the schedule (the
//! session stage of the original follows the network stages, which are
//! empty in single player), because actions use [`Simulation`] methods
//! (spawning, crew, health) that are not reachable from inside a system.
//! Spawns of actions therefore happen during the event update instead of
//! the end-of-tick spawn queue; ids are taken in the same order. The
//! level arrives as an [`level::EventLevel`], the campaign's facts as a
//! [`round_start::RoundEventInput`].

pub(crate) mod actions;
mod campaign;
mod combat;
mod conversation;
mod conversation_net;
pub(crate) mod effect_events;
pub mod level;
mod monster;
pub mod news;
mod residents;
pub mod round_start;
mod runner;
pub mod selected;
pub mod targets;
mod things;
pub mod traitors;
pub mod world;

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::Arc;

use abyssal_content::events::actions::EventState;
use abyssal_content::events::{EventContent, EventKind, EventPrefab, EventSet};
use bevy_ecs::prelude::{Entity, Resource};

pub use actions::{SpawnPointQuery, combine_data};
pub use campaign::{
    CampaignFacts, CampaignRequest, MissionFact, MissionRequest, Payee, ResultActions, TradeFact,
};
pub use targets::Target;

use crate::EntityId;
use crate::sim::Simulation;
use runner::ScriptedEvent;

/// Looks up a game text by tag in the active language.
pub type TextLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Content the actions need besides the event prefabs.
#[derive(Clone, Default)]
pub struct EventSpawnContent {
    /// Character prefabs (creatures and humans).
    pub characters: Option<Arc<abyssal_content::characters::CharacterPrefabs>>,
    /// Outpost content (NPC sets, human prefabs).
    pub outposts: Option<Arc<abyssal_content::outposts::OutpostContent>>,
}

/// A message for the client (single player: the local HUD).
#[derive(Debug, Clone, PartialEq)]
pub enum EventUi {
    /// Open a conversation dialog, or append to the open one
    /// (`event-actions.md` §5.6).
    Conversation {
        /// Action id (responses name it).
        id: u16,
        /// The speaker.
        speaker: Option<EntityId>,
        /// Display text (resolved).
        text: String,
        /// Option labels (resolved).
        options: Vec<String>,
        /// Ending options (−1 = no option / close button).
        ending: Vec<i32>,
        /// Event sprite identifier.
        sprite: String,
        /// 0 Regular, 1 Small, 2 Mission.
        dialog_type: u8,
        /// Keep the box open for the next conversation.
        continue_conversation: bool,
        /// Darken the screen.
        fade_to_black: bool,
        /// No close button without options.
        hide_close_button: bool,
    },
    /// Open the window of a campaign service in the name of an NPC (Home &
    /// Harbor).
    Service {
        /// Whose service.
        npc: EntityId,
        /// Which one.
        kind: crate::sim::npcs::InteractionType,
    },
    /// Close the conversation box of an action.
    CloseConversation {
        /// Action id.
        id: u16,
    },
    /// Create a message box (§11.4), resolved texts.
    MessageBox {
        /// Identifier (objective id).
        identifier: String,
        /// Tag (closing by tag).
        tag: String,
        /// Header text.
        header: String,
        /// Body text.
        text: String,
        /// Icon style.
        icon_style: String,
        /// Tutorial (0) or default (1) style.
        style: u8,
        /// No close button.
        hide_close_button: bool,
        /// The auto-close condition: (kind, value), kind 1 input … 6 in room.
        close_on: Option<(u8, String)>,
        /// The objective row this box belongs to (`objectivetag` set): the
        /// row with this identifier reopens the box when clicked.
        objective: Option<String>,
    },
    /// Close message boxes with a tag.
    CloseMessageBoxes {
        /// The tag.
        tag: String,
    },
    /// Remove every message box.
    ClearMessageBoxes,
    /// The obsolete info-box segment (`EventObjectiveAction`
    /// `Type="Trigger"`, §11.2, `tutorial-runtime.md` §4.6): its OK can
    /// open the tutorial video panel (`video-playback.md` §9).
    InfoBox {
        /// Segment id (title text tag).
        id: String,
        /// Body text tag.
        text_tag: String,
        /// The objective's text tag (added to the list after OK or the
        /// video).
        objective_tag: String,
        /// `VideoFile` as written.
        video_file: String,
        /// `AutoPlayVideo`.
        autoplay: bool,
        /// `Width`, `Height`.
        size: [i32; 2],
    },
    /// The objective list changed (§11.2).
    Objectives(Vec<ObjectiveView>),
    /// An entity highlight (§11.3).
    Highlight {
        /// The entity.
        entity: EntityId,
        /// On (orange) or off.
        on: bool,
    },
    /// Slot highlights of an inventory (§11.5).
    InventoryHighlight {
        /// A character or an item.
        owner: EntityId,
        /// Container index (−1 = all).
        container_index: i32,
        /// Item identifier or tag; empty = empty slots.
        item: String,
        /// Look into contained inventories.
        recursive: bool,
    },
    /// Flash a UI element (§11.6).
    UiHighlight {
        /// Element id name (lower-cased), `none` when unused.
        id: String,
        /// Entity identifier.
        entity_identifier: String,
        /// Order identifier, option, category, order target item tag.
        order: (String, String, String, String),
        /// Bounce.
        bounce: bool,
        /// Highlight every match.
        multiple: bool,
    },
    /// The tutorial icon list changed (§10.33).
    TutorialIcons(Vec<(EntityId, String)>),
    /// The tutorial is complete (§10.32).
    TutorialComplete,
    /// An event log entry was added (§11.1).
    LogEntry {
        /// Event identifier.
        event: String,
        /// Entry id.
        entry: String,
        /// Text.
        text: String,
        /// Also show a message box.
        send_message: bool,
    },
    /// An event's log entries were removed.
    LogRemove {
        /// Event identifier.
        event: String,
    },
}

/// One objective row (§11.2).
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectiveView {
    /// Identifier.
    pub id: String,
    /// Display text.
    pub text: String,
    /// Parent objective id.
    pub parent: String,
    /// Can be completed (`canbecompleted`): nothing waits for one that
    /// cannot, such as the first outpost's "leave the outpost".
    pub can_be_completed: bool,
    /// Completed.
    pub completed: bool,
    /// Failed.
    pub failed: bool,
    /// Being removed (fading out).
    pub removing: bool,
}

/// An objective segment.
#[derive(Debug, Clone)]
pub(crate) struct Objective {
    pub id: String,
    pub text_tag: String,
    pub parent: String,
    pub can_be_completed: bool,
    pub completed: bool,
    pub failed: bool,
    /// Seconds left of the removal fade.
    pub removing: Option<f32>,
}

// Matches original behaviour: objective rows fade out over 1.5 s and stay
// active until then (event-actions.md §11.2).
const OBJECTIVE_FADE: f32 = 1.5;

/// A campaign metadata value (`event-actions.md` §9.4–§9.5).
#[derive(Debug, Clone, PartialEq)]
pub enum MetaValue {
    /// `System.Boolean`.
    Bool(bool),
    /// `System.Single`.
    Float(f32),
    /// `System.Int32`.
    Int(i32),
    /// `System.String`.
    Str(String),
    /// A value no event check reads (`Barotrauma.Identifier`, unknown
    /// types): the key exists, its text.
    Other(String),
}

/// Whether an event waits for the player to examine this item
/// (`npc-interactions.md` §2.3, the item's interaction type `Examine`).
pub fn item_examinable(world: &bevy_ecs::prelude::World, item: Entity) -> bool {
    world
        .get_resource::<EventManager>()
        .is_some_and(|m| m.shared.interactions.iter().any(|i| i.npc == item))
}

/// Campaign interaction offered by an NPC (talk/examine) or an item
/// (examine).
#[derive(Debug, Clone, PartialEq)]
pub struct CampaignInteraction {
    /// The NPC or item.
    pub npc: Entity,
    /// Talk (conversation) or examine (trigger).
    pub talk: bool,
    /// The action node key that owns it.
    pub owner: u32,
    /// Conversation priority (talk).
    pub priority: i32,
}

/// One event log record: event id, state, entries (id, text, persistent).
pub(crate) type LogRecord = (String, EventState, Vec<(String, String, bool)>);

/// State shared by every event of the manager.
#[derive(Default)]
pub(crate) struct Shared {
    pub content: Arc<EventContent>,
    pub texts: Option<TextLookup>,
    pub spawn: EventSpawnContent,
    pub outbox: Vec<EventUi>,
    pub campaign: bool,
    pub metadata: Vec<(String, MetaValue)>,
    /// What checks read from the campaign.
    pub facts: CampaignFacts,
    pub objectives: Vec<Objective>,
    /// Event log: (event id, state, entries (id, text, persistent)).
    pub log: Vec<LogRecord>,
    pub interactions: Vec<CampaignInteraction>,
    /// Interactions the player made since the last update: (npc,
    /// interactor).
    pub interacted: Vec<(Entity, Entity)>,
    /// Conversation responses since the last update: (id, option).
    pub responses: Vec<(u16, i32)>,
    /// The open conversation box: the action ids shown in it.
    pub conversation_box: Vec<u16>,
    /// Last conversation shown: (event uid, time).
    pub last_conversation: Option<(u64, f64)>,
    pub next_conversation_id: u16,
    pub next_key: u32,
    pub tutorial_icons: Vec<(Target, String)>,
    pub tutorial_completed: bool,
    /// Event identifiers or tags to trigger now: (identifier, tag).
    pub trigger: Vec<(String, String)>,
    /// Event identifiers to cancel.
    pub cancel: Vec<String>,
    /// Identifiers queued for the next round.
    pub next_round: Vec<String>,
    /// Uids of finished events.
    pub finished_uids: Vec<u64>,
    /// Spawned entities this update (cache invalidation, §9.4.3).
    pub spawned: Vec<Target>,
    /// Unsupported action names already logged.
    pub reported: Vec<String>,
    /// Manager clock (s).
    pub time: f64,
    /// Fade-to-black of the open conversation.
    pub fade: bool,
    /// Seed of the event instance being created (§4.2).
    pub event_seed: i32,
    /// Generator of the `MissionAction`s of the top-level action being
    /// created (`event-actions.md` §8.2).
    pub mission_generator: Option<abyssal_core::random::MtRandom>,
    /// Generators of `MissionAction`s the campaign has given back, by
    /// action key.
    pub generators: Vec<(u32, abyssal_core::random::MtRandom)>,
    /// Questions the campaign was asked, by action key, and its answers.
    pub questions: Vec<(u32, Option<bool>)>,
    /// Talks the campaign was asked to find words for, by action key.
    pub talks: Vec<(u32, Option<String>)>,
    /// This is a server: what players see goes to them as news.
    pub serves: bool,
    /// What the players of a server are to be told.
    pub news: Vec<(news::Audience, news::EventNews)>,
    /// Answers of a server's players since the last update.
    pub answers: Vec<(Entity, news::Answer)>,
    /// Who saw a conversation last: the player's character, the event, its
    /// conversation, when.
    pub last_talks: Vec<(Entity, u64, u16, f64)>,
    /// The conversation a client shows.
    pub told_talk: Option<news::ToldTalk>,
    /// Answers of a client's player for the server.
    pub to_server: Vec<news::Answer>,
    /// The items used since the last update.
    pub uses: Vec<effect_events::ItemUse>,
    /// Whom the players accuse of being the traitor.
    pub accused: Option<Entity>,
    /// Lines for the server's log.
    pub server_log: Vec<String>,
    /// The round is ending: its secrets may be told.
    pub ending: bool,
}

impl Shared {
    /// Text lookup with the literal as fallback.
    pub fn text(&self, tag: &str) -> String {
        self.texts
            .as_ref()
            .and_then(|t| t(tag))
            .unwrap_or_else(|| tag.to_owned())
    }

    pub fn key(&mut self) -> u32 {
        self.next_key += 1;
        self.next_key
    }

    pub fn conversation_id(&mut self) -> u16 {
        // A process-wide 16-bit counter starting at 1 (§5.1).
        self.next_conversation_id = self.next_conversation_id.wrapping_add(1);
        if self.next_conversation_id == 0 {
            self.next_conversation_id = 1;
        }
        self.next_conversation_id
    }

    pub fn meta(&self, key: &str) -> Option<&MetaValue> {
        self.metadata
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    pub fn set_meta(&mut self, key: &str, v: MetaValue) {
        match self
            .metadata
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
        {
            Some(e) => e.1 = v,
            None => self.metadata.push((key.to_owned(), v)),
        }
    }

    /// Writes a line into the event log. False when it was there already.
    pub fn log_entry(&mut self, event: &str, entry: &str, text: &str, persistent: bool) -> bool {
        let same = |e: &LogRecord| e.0.eq_ignore_ascii_case(event);
        let record = match self.log.iter().position(same) {
            Some(i) => i,
            None => {
                self.log
                    .push((event.to_owned(), Default::default(), Vec::new()));
                self.log.len() - 1
            }
        };
        let entries = &mut self.log[record].2;
        match entries
            .iter_mut()
            .find(|(id, ..)| id.eq_ignore_ascii_case(entry))
        {
            Some(x) => {
                let news = x.1 != text;
                x.1 = text.to_owned();
                x.2 |= persistent;
                news
            }
            None => {
                entries.push((entry.to_owned(), text.to_owned(), persistent));
                true
            }
        }
    }

    pub fn objective_views(&self) -> Vec<ObjectiveView> {
        self.objectives
            .iter()
            .map(|o| ObjectiveView {
                id: o.id.clone(),
                text: self.text(&o.text_tag),
                parent: o.parent.clone(),
                can_be_completed: o.can_be_completed,
                completed: o.completed,
                failed: o.failed,
                removing: o.removing.is_some(),
            })
            .collect()
    }

    pub fn report_unsupported(&mut self, name: &str) {
        if !self.reported.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            tracing::warn!("event action {name} is not supported yet; it does nothing");
            self.reported.push(name.to_owned());
        }
    }
}

/// What an event instance does.
pub(crate) enum Run {
    /// A scripted event.
    Scripted(Box<ScriptedEvent>),
    /// Creatures (§10).
    Monster(Box<monster::MonsterRun>),
    /// An artifact to find (§10.9).
    Artifact(things::ArtifactRun),
    /// Failing devices (§10.10).
    Malfunction(things::MalfunctionRun),
}

/// An event instance.
pub(crate) struct ActiveEvent {
    pub prefab: Arc<EventPrefab>,
    pub run: Run,
    /// The set it belongs to (§9.1); `None` before initialisation and for
    /// events nobody chose from a set.
    pub set: Option<Arc<EventSet>>,
    /// Which places it may use (§4.5 step 2).
    pub area: Option<level::AreaFilter>,
    pub initialized: bool,
    /// Finished (scripted events keep their own flag).
    done: bool,
    /// Its end was handled ([`EventManager::ended`]).
    end_seen: bool,
    /// The set is created anew when it finishes (§5.6).
    pub recreates: Option<Arc<EventSet>>,
}

impl ActiveEvent {
    pub fn scripted(&self) -> Option<&ScriptedEvent> {
        match &self.run {
            Run::Scripted(s) => Some(s),
            _ => None,
        }
    }

    pub fn scripted_mut(&mut self) -> Option<&mut ScriptedEvent> {
        match &mut self.run {
            Run::Scripted(s) => Some(s),
            _ => None,
        }
    }

    pub fn finished(&self) -> bool {
        self.scripted().map_or(self.done, |s| s.ctx.finished)
    }

    /// Initialise (§9.1) with the set it belongs to.
    pub fn init(&mut self, sim: &mut Simulation, sh: &Shared, set: Option<&Arc<EventSet>>) {
        self.initialized = true;
        self.set = set.map(Arc::clone);
        let reset = set.map_or(0.0, |s| s.reset_time);
        match &mut self.run {
            Run::Scripted(_) => {}
            Run::Monster(m) => match &sh.spawn.characters {
                Some(c) => m.init(sim, c, reset),
                None => m.disallowed = true,
            },
            Run::Artifact(a) => a.init(sim, self.area),
            Run::Malfunction(m) => m.init(sim),
        }
    }

    fn update(&mut self, sim: &mut Simulation, sh: &mut Shared, dt: f32) {
        match &mut self.run {
            Run::Scripted(s) => {
                s.update(sim, sh, dt);
                if s.ctx.finished {
                    sh.finished_uids.push(s.ctx.uid);
                }
            }
            Run::Monster(m) => self.done = m.update(sim, self.area, dt),
            Run::Artifact(a) => self.done = a.update(sim),
            Run::Malfunction(m) => self.done = m.update(sim, dt),
        }
    }

    fn describe(&self) -> String {
        match &self.run {
            Run::Scripted(s) => s.describe(),
            Run::Monster(m) => format!(
                "{} [{} × {}, {}]",
                self.prefab.identifier,
                m.monsters.len(),
                m.species(),
                m.describe()
            ),
            _ => self.prefab.identifier.clone(),
        }
    }
}

/// The event manager of a round (`events.md` §3).
#[derive(Resource, Default)]
pub struct EventManager {
    pub(crate) shared: Shared,
    pub(crate) active: Vec<ActiveEvent>,
    pub(crate) queued: VecDeque<ActiveEvent>,
    /// Prefabs whose finish was registered this round (§5.7), lower case,
    /// with the set of the event.
    pub(crate) finished: Vec<(String, Option<Arc<EventSet>>)>,
    /// Identifiers queued for the next round (saved, §13.2).
    pub next_round: VecDeque<String>,
    /// The round seed every instance gets (§4.2).
    pub round_seed: i32,
    /// Debug toggle (`eventmanager` console command).
    pub enabled: bool,
    next_uid: u64,
    /// Round start, pending sets, threshold and cooldown (§4, §5.2).
    pub(crate) round: round_start::RoundState,
}

/// Read-only state for the client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventSnapshot {
    /// A conversation box is open (the controlled character's controls
    /// are disabled while it is).
    pub conversation_open: bool,
    /// The open conversation darkens the screen.
    pub fade_to_black: bool,
    /// NPCs offering an interaction: (npc, talk).
    pub interactions: Vec<(EntityId, bool)>,
    /// The objective list.
    pub objectives: Vec<ObjectiveView>,
    /// Active events: (identifier, current action index, finished).
    pub active: Vec<(String, i32, bool)>,
    /// The tutorial was completed.
    pub tutorial_completed: bool,
}

/// Why an event could not start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EventError {
    /// No event content was given to the simulation.
    #[error("no event content loaded")]
    NoContent,
    /// No prefab with that identifier or tag.
    #[error("no event prefab \"{0}\"")]
    NotFound(String),
    /// The prefab cannot be instantiated.
    #[error("event \"{0}\" cannot be created: {1}")]
    Invalid(String, &'static str),
    /// No way out of the current location suits it (`events.md` §9.1).
    #[error("event \"{0}\" has no destination here")]
    NoDestination(String),
}

impl EventError {
    /// Logs why an event did not start; an unsuitable place is no error.
    fn report(&self, what: &str) {
        match self {
            Self::NoDestination(_) => tracing::info!("{what}: {self}"),
            _ => tracing::error!("{what}: {self}"),
        }
    }
}

impl EventManager {
    /// Keeps a talk going that belongs to something else: the event runs
    /// while there is a speaker, and they are who has its tag. `running`:
    /// what this returned before; `None`: it does not run.
    pub(crate) fn keep_talk(
        &mut self,
        sim: &mut Simulation,
        running: Option<u64>,
        (event, tag): (&str, &str),
        speakers: &[Entity],
    ) -> Option<u64> {
        /// There is no such event; it was told.
        const MISSING: u64 = u64::MAX;
        if running == Some(MISSING) || self.shared.content.all_prefabs().is_empty() {
            return running;
        }
        let is = |e: &ActiveEvent| {
            { e.scripted() }.is_some_and(|s| Some(s.ctx.uid) == running && !s.ctx.finished)
        };
        let mut at = self.active.iter().position(is);
        if speakers.is_empty() {
            if let Some(s) = at.and_then(|k| self.active[k].scripted_mut()) {
                s.cancel(sim, &mut self.shared);
                s.ctx.targets.remove_tag(tag);
            }
            return None;
        }
        if at.is_none() {
            let prefab = self.shared.content.prefab(event).cloned();
            let made = prefab.map(|p| self.new_instance(&p));
            let Some(Ok(mut e)) = made else {
                tracing::error!("a workstation's talk: no event \"{event}\"");
                return Some(MISSING);
            };
            e.init(sim, &self.shared, None);
            self.active.push(e);
            at = Some(self.active.len() - 1);
        }
        let s = self.active.get_mut(at?)?.scripted_mut()?;
        let there = s.ctx.targets.get(sim.world(), tag);
        for t in &there {
            if !t.character().is_some_and(|c| speakers.contains(&c)) {
                s.ctx.targets.remove(tag, *t);
            }
        }
        for &c in speakers {
            if !there.contains(&Target::Character(c)) {
                s.ctx.targets.add(tag, Target::Character(c));
            }
        }
        Some(s.ctx.uid)
    }

    fn new_instance(&mut self, prefab: &Arc<EventPrefab>) -> Result<ActiveEvent, EventError> {
        let run = match &prefab.kind {
            EventKind::Scripted(_) | EventKind::Traitor(_) => {
                let def = prefab.scripted().cloned().unwrap_or_default();
                if !round_start::destination_ok(&def, &self.round.input.ways) {
                    return Err(EventError::NoDestination(prefab.identifier.clone()));
                }
                self.next_uid += 1;
                self.shared.event_seed = self.round_seed;
                Run::Scripted(Box::new(ScriptedEvent::new(
                    Arc::clone(prefab),
                    def,
                    self.next_uid,
                    &mut self.shared,
                )))
            }
            EventKind::Monster(def) if def.species.is_empty() => {
                return Err(EventError::Invalid(
                    prefab.identifier.clone(),
                    "it names no species",
                ));
            }
            EventKind::Monster(def) => Run::Monster(Box::new(monster::MonsterRun::new(def))),
            EventKind::Artifact { item } => Run::Artifact(things::ArtifactRun::new(item)),
            EventKind::Malfunction {
                min_items,
                max_items,
                decrease,
                duration,
                items,
            } => Run::Malfunction(things::MalfunctionRun::new(
                [*min_items, *max_items],
                *decrease,
                *duration,
                items,
            )),
            EventKind::Unknown => {
                return Err(EventError::Invalid(
                    prefab.identifier.clone(),
                    "unknown event kind",
                ));
            }
        };
        Ok(ActiveEvent {
            prefab: Arc::clone(prefab),
            run,
            set: None,
            area: None,
            initialized: false,
            done: false,
            end_seen: false,
            recreates: None,
        })
    }

    /// `FindEventPrefab` (§11.1): identifier first, else a weighted pick
    /// by commonness among prefabs with the tag (unsynced).
    fn find_prefab(
        &self,
        sim: &mut Simulation,
        identifier: &str,
        tag: &str,
    ) -> Option<Arc<EventPrefab>> {
        let content = &self.shared.content;
        if !identifier.is_empty() {
            return content.prefab(identifier).cloned();
        }
        if tag.is_empty() {
            return None;
        }
        let list = content.prefabs_with_tag(tag);
        let weights: Vec<f32> = list.iter().map(|p| p.commonness).collect();
        let mut rng = sim.world_mut().resource_mut::<crate::sim::Unsynced>();
        abyssal_core::random::weighted_index(&mut rng.0, &weights).map(|i| Arc::clone(list[i]))
    }
}

/// Inserts the resources events need.
pub(crate) fn build(
    world: &mut bevy_ecs::world::World,
    records: &crate::World,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) {
    world::build(world, records, prefabs);
    world.insert_resource(EventManager {
        enabled: true,
        ..EventManager::default()
    });
}

/// The manager update (`events.md` §5.1 steps 1, 10, 11 and the
/// interaction/response inputs).
pub(crate) fn update(sim: &mut Simulation, dt: f32) {
    let Some(mut mgr) = sim.world_mut().remove_resource::<EventManager>() else {
        return;
    };
    let logged = mgr.shared.outbox.len();
    if mgr.enabled {
        mgr.shared.time += f64::from(dt);
        update_objectives(&mut mgr.shared, dt);
        // §5.1 steps 2 and 5–9: the sets of the round.
        mgr.round_update(sim, dt);
        effect_events::take_up(sim, &mut mgr);
        let mut active = std::mem::take(&mut mgr.active);
        runner::dispatch_inputs(sim, &mut mgr.shared, &mut active);
        let mut i = 0;
        while i < active.len() {
            let ev = &mut active[i];
            if ev.finished() {
                let id = ev.prefab.identifier.to_lowercase();
                if !mgr.finished.iter().any(|(f, _)| *f == id) {
                    mgr.finished.push((id, ev.set.clone()));
                }
            } else {
                ev.update(sim, &mut mgr.shared, dt);
            }
            apply_requests(sim, &mut mgr, &mut active);
            // Whoever finished now, also a cancelled one (§5.6).
            for ev in &mut active {
                if ev.finished() && !ev.end_seen {
                    ev.end_seen = true;
                    if let Some(set) = ev.recreates.take() {
                        mgr.recreate(sim, &set);
                    }
                }
            }
            i += 1;
        }
        // One queued event becomes active per tick, not initialised.
        if let Some(e) = mgr.queued.pop_front() {
            active.push(e);
        }
        mgr.active = active;
    }
    for u in mgr.shared.outbox.iter().skip(logged) {
        tracing::debug!("event ui: {u:?}");
    }
    // Nobody may drain the outbox (no HUD yet): keep the newest messages.
    if mgr.shared.outbox.len() > OUTBOX_LIMIT {
        let excess = mgr.shared.outbox.len() - OUTBOX_LIMIT;
        mgr.shared.outbox.drain(..excess);
    }
    sim.world_mut().insert_resource(mgr);
}

/// Messages kept for a client that does not drain them.
const OUTBOX_LIMIT: usize = 1024;

fn update_objectives(sh: &mut Shared, dt: f32) {
    let before = sh.objectives.len();
    for o in &mut sh.objectives {
        if let Some(t) = &mut o.removing {
            *t -= dt;
        }
    }
    sh.objectives.retain(|o| o.removing.is_none_or(|t| t > 0.0));
    if sh.objectives.len() != before {
        let v = sh.objective_views();
        sh.outbox.push(EventUi::Objectives(v));
    }
}

/// Trigger and cancel requests of the actions that just ran.
fn apply_requests(sim: &mut Simulation, mgr: &mut EventManager, active: &mut [ActiveEvent]) {
    for id in std::mem::take(&mut mgr.shared.next_round) {
        mgr.next_round.push_back(id);
    }
    for (identifier, tag) in std::mem::take(&mut mgr.shared.trigger) {
        match mgr.find_prefab(sim, &identifier, &tag) {
            Some(p) => match mgr.new_instance(&p) {
                Ok(e) => mgr.queued.push_back(e),
                Err(e) => e.report("TriggerEventAction"),
            },
            None => tracing::error!(
                "TriggerEventAction: no event prefab \"{identifier}\" (tag \"{tag}\")"
            ),
        }
    }
    for id in std::mem::take(&mut mgr.shared.cancel) {
        for e in active.iter_mut() {
            if let Some(ev) = e.scripted_mut()
                && ev.ctx.prefab.identifier.eq_ignore_ascii_case(&id)
            {
                ev.cancel(sim, &mut mgr.shared);
                mgr.shared.finished_uids.push(ev.ctx.uid);
            }
        }
    }
    let spawned = std::mem::take(&mut mgr.shared.spawned);
    if !spawned.is_empty() {
        for e in active.iter_mut() {
            if let Some(ev) = e.scripted_mut() {
                for t in &spawned {
                    ev.ctx.targets.on_spawned(sim.world(), *t);
                }
            }
        }
    }
}

/// A text of the game by its tag.
pub(crate) fn text(world: &bevy_ecs::prelude::World, tag: &str) -> Option<String> {
    let texts = world.get_resource::<EventManager>()?.shared.texts.clone()?;
    texts(tag)
}

impl Simulation {
    fn events(&self) -> Option<&EventManager> {
        self.world().get_resource::<EventManager>()
    }

    fn events_mut(&mut self) -> Option<bevy_ecs::world::Mut<'_, EventManager>> {
        self.world_mut().get_resource_mut::<EventManager>()
    }

    /// Gives the event manager its content, the text lookup and the
    /// spawn content.
    pub fn set_event_content(
        &mut self,
        content: Arc<EventContent>,
        texts: Option<TextLookup>,
        spawn: EventSpawnContent,
    ) {
        if let Some(mut m) = self.events_mut() {
            m.shared.content = content;
            m.shared.texts = texts;
            m.shared.spawn = spawn;
        }
        let characters = self
            .events()
            .and_then(|m| m.shared.spawn.characters.clone());
        if let Some(c) = characters {
            self.set_character_content(c);
        }
    }

    /// Marks the session as a campaign (campaign metadata actions work).
    pub fn set_event_campaign(&mut self, campaign: bool) {
        if let Some(mut m) = self.events_mut() {
            m.shared.campaign = campaign;
        }
    }

    /// Activates an event by identifier (`events.md` §11.2, the console's
    /// `triggerevent`): it runs from the next tick.
    pub fn start_event(&mut self, identifier: &str) -> Result<(), EventError> {
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return Err(EventError::NoContent);
        };
        let result = (|| {
            if mgr.shared.content.all_prefabs().is_empty() {
                return Err(EventError::NoContent);
            }
            let prefab = mgr
                .shared
                .content
                .prefab(identifier)
                .cloned()
                .ok_or_else(|| EventError::NotFound(identifier.to_owned()))?;
            let mut e = mgr.new_instance(&prefab)?;
            e.init(self, &mgr.shared, None);
            mgr.active.push(e);
            Ok(())
        })();
        self.world_mut().insert_resource(mgr);
        result
    }

    /// Enables or disables the event manager (`eventmanager` command).
    pub fn set_events_enabled(&mut self, enabled: bool) {
        if let Some(mut m) = self.events_mut() {
            m.enabled = enabled;
        }
    }

    /// Gives hulls their outpost module tags (module spawn points, module
    /// triggers and `RequiredModuleTag`, `event-actions.md` §6–§7, §9.25).
    pub fn set_outpost_module_tags<'a>(
        &mut self,
        tags: impl IntoIterator<Item = &'a (EntityId, Vec<String>)>,
    ) {
        if let Some(mut w) = self.world_mut().get_resource_mut::<world::EventWorld>() {
            for (hull, t) in tags {
                w.module_tags
                    .insert(*hull, t.iter().map(|t| t.to_lowercase()).collect());
            }
        }
    }

    /// Takes the messages for the client produced since the last call.
    pub fn take_event_ui(&mut self) -> Vec<EventUi> {
        self.events_mut()
            .map(|mut m| std::mem::take(&mut m.shared.outbox))
            .unwrap_or_default()
    }

    /// The player chose a conversation option (`option` = −1 … n−1; the
    /// continue arrow of a dialog without options is option 0).
    pub fn event_conversation_response(&mut self, id: u16, option: i32) {
        if let Some(mut m) = self.events_mut() {
            if m.shared.told_talk.is_some() {
                news::chosen_here(&mut m.shared, id, option);
            } else {
                m.shared.responses.push((id, option));
            }
        }
    }

    /// The client closed the conversation box without choosing.
    pub fn event_conversation_closed(&mut self) {
        if let Some(mut m) = self.events_mut() {
            m.shared.conversation_box.clear();
        }
    }

    /// The player used (interacted with) an NPC that offers a campaign
    /// interaction ([`EventSnapshot::interactions`]).
    pub fn event_interact(&mut self, npc: EntityId, interactor: EntityId) -> bool {
        let (Some(n), Some(i)) = (
            world::entity(self.world(), npc),
            world::entity(self.world(), interactor),
        ) else {
            return false;
        };
        let Some(mut m) = self.events_mut() else {
            return false;
        };
        if !m.shared.interactions.iter().any(|x| x.npc == n) {
            return false;
        }
        m.shared.interacted.push((n, i));
        true
    }

    /// Runs the round-end actions of every active scripted event
    /// (`events.md` §9.3).
    pub fn run_round_end_actions(&mut self) {
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return;
        };
        mgr.shared.ending = true;
        let mut active = std::mem::take(&mut mgr.active);
        for e in &mut active {
            if let Some(ev) = e.scripted_mut() {
                ev.round_end(self, &mut mgr.shared);
            }
        }
        mgr.active = active;
        self.world_mut().insert_resource(mgr);
    }

    /// A message box's auto-close condition that reads the world
    /// (`event-actions.md` §11.4, kinds 2–6 of [`EventUi::MessageBox`]'s
    /// `close_on`) holds for `character` now. Kind 1 (input held) and
    /// unknown kinds are false here.
    pub fn message_box_close_condition(&self, character: EntityId, kind: u8, value: &str) -> bool {
        world::entity(self.world(), character)
            .is_some_and(|c| actions::box_close_condition(self.world(), c, kind, value))
    }

    /// The slots an `InventoryHighlightAction` message points at
    /// (`event-actions.md` §11.5): `(inventory, slot)` pairs of `owner`'s
    /// inventory (a character) or of its containers (an item; container
    /// `container_index`, −1 = every one, other negatives none). A slot
    /// matches when `item` is empty and the slot is empty, or its item's
    /// prefab identifier is `item` or the item has that tag; with
    /// `recursive` also when the slot's item holds a match at any depth.
    /// The client skips slots whose highlight is still running.
    pub fn inventory_highlight_slots(
        &self,
        owner: EntityId,
        container_index: i32,
        item: &str,
        recursive: bool,
    ) -> Vec<(u32, usize)> {
        use crate::sim::inventory::{InvId, Inventories};
        let world = self.world();
        let Some(store) = world.get_resource::<Inventories>() else {
            return Vec::new();
        };
        let invs: Vec<InvId> = match store.character_inventory(owner) {
            Some(i) => vec![i],
            None => store
                .owned_by(owner)
                .iter()
                .enumerate()
                .filter(|(i, _)| container_index == -1 || *i as i32 == container_index)
                .map(|(_, inv)| *inv)
                .collect(),
        };
        let suitable_item = |id: EntityId| {
            world::entity(world, id).is_some_and(|e| {
                world::item_identifier(world, e).is_some_and(|x| x.eq_ignore_ascii_case(item))
                    || world::item_has_tag(world, e, item)
            })
        };
        fn holds(
            store: &Inventories,
            id: EntityId,
            item: &str,
            ok: &dyn Fn(EntityId) -> bool,
            depth: usize,
        ) -> bool {
            if depth > 16 {
                return false;
            }
            store.owned_by(id).iter().any(|&inv| {
                store.get(inv).is_some_and(|i| {
                    i.slots.iter().any(|s| match s.first() {
                        None => item.is_empty(),
                        Some(&x) => {
                            (!item.is_empty() && ok(x)) || holds(store, x, item, ok, depth + 1)
                        }
                    })
                })
            })
        }
        let mut out = Vec::new();
        for inv in invs {
            let Some(i) = store.get(inv) else { continue };
            for (n, slot) in i.slots.iter().enumerate() {
                let hit = match slot.first() {
                    None => item.is_empty(),
                    Some(&x) => {
                        (!item.is_empty() && suitable_item(x))
                            || (recursive && holds(store, x, item, &suitable_item, 0))
                    }
                };
                if hit {
                    out.push((inv.0, n));
                }
            }
        }
        out
    }

    /// The local reactor interface shows its infographic overlay or not
    /// (`IsInfographicVisible`, `tutorial-runtime.md` §4.5; client state
    /// written by the HUD).
    pub fn set_reactor_infographic_visible(&mut self, reactor: EntityId, visible: bool) {
        let Some(e) = world::entity(self.world(), reactor) else {
            return;
        };
        if let Some(mut c) = self
            .world_mut()
            .get_resource_mut::<crate::sim::effects::ClientProps>()
        {
            if visible {
                c.infographic_visible.insert(e);
            } else {
                c.infographic_visible.remove(&e);
            }
        }
    }

    /// Takes the reactor's `TriggerInfographic` flag (`tutorial-runtime.md`
    /// §4.5): true once after an effect wrote true; the flag is cleared.
    pub fn take_infographic_trigger(&mut self, reactor: EntityId) -> bool {
        use crate::sim::effects::{PropBags, Target, Value};
        let Some(e) = world::entity(self.world(), reactor) else {
            return false;
        };
        let Some(k) = self
            .world()
            .get::<crate::sim::machines::ReactorState>(e)
            .map(|r| r.component as u16)
        else {
            return false;
        };
        let Some(mut bags) = self.world_mut().get_resource_mut::<PropBags>() else {
            return false;
        };
        let key = (Target::Component(e, k), "triggerinfographic".to_owned());
        if bags.0.get(&key) == Some(&Value::Bool(true)) {
            bags.0.insert(key, Value::Bool(false));
            true
        } else {
            false
        }
    }

    /// The local fabricator interface's selected recipe: its target item
    /// identifier (`SelectedItemIdentifier`, `tutorial-runtime.md` §3.3);
    /// `None` = nothing selected.
    pub fn set_fabricator_selection(&mut self, fabricator: EntityId, item: Option<&str>) {
        let Some(e) = world::entity(self.world(), fabricator) else {
            return;
        };
        if let Some(mut c) = self
            .world_mut()
            .get_resource_mut::<crate::sim::effects::ClientProps>()
        {
            match item {
                Some(i) => {
                    c.fabricator_selection.insert(e, i.to_owned());
                }
                None => {
                    c.fabricator_selection.remove(&e);
                }
            }
        }
    }

    /// Sets the submarine index of the level's end outpost (`AtEndExit`).
    pub fn set_end_outpost(&mut self, sub: Option<usize>) {
        self.world_mut()
            .insert_resource(crate::sim::docking::EndOutpost(sub));
    }

    /// Campaign metadata value (tests, saves).
    pub fn event_metadata(&self, key: &str) -> Option<MetaValue> {
        self.events()?.shared.meta(key).cloned()
    }

    /// Sets a campaign metadata value (loaded saves).
    pub fn set_event_metadata(&mut self, key: &str, value: MetaValue) {
        if let Some(mut m) = self.events_mut() {
            m.shared.set_meta(key, value);
        }
    }

    /// Read-only event state for the client.
    pub fn event_snapshot(&self) -> EventSnapshot {
        let Some(m) = self.events() else {
            return EventSnapshot::default();
        };
        let world = self.world();
        EventSnapshot {
            conversation_open: !m.shared.conversation_box.is_empty(),
            fade_to_black: !m.shared.conversation_box.is_empty() && m.shared.fade,
            interactions: m
                .shared
                .interactions
                .iter()
                .filter_map(|i| Some((world::game_id(world, i.npc)?, i.talk)))
                .collect(),
            objectives: m.shared.objective_views(),
            active: m
                .active
                .iter()
                .map(|e| {
                    let index = e.scripted().map_or(-1, |s| s.index);
                    (e.prefab.identifier.clone(), index, e.finished())
                })
                .collect(),
            tutorial_completed: m.shared.tutorial_completed,
        }
    }

    /// A one-line description of every active event's current action
    /// (debug console, headless runs).
    pub fn event_debug(&self) -> Vec<String> {
        let Some(m) = self.events() else {
            return Vec::new();
        };
        m.active.iter().map(ActiveEvent::describe).collect()
    }

    /// The targets of a tag in the first active event that resolves it
    /// (debugging, tests).
    pub fn event_targets(&mut self, event: &str, tag: &str) -> Vec<Target> {
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for e in &mut mgr.active {
            if let Some(s) = e.scripted_mut()
                && s.ctx.prefab.identifier.eq_ignore_ascii_case(event)
            {
                out = s.ctx.targets.get(self.world(), tag);
                break;
            }
        }
        self.world_mut().insert_resource(mgr);
        out
    }

    /// The scripted state of an active event (`SetEventStateAction`).
    pub fn event_state(&self, event: &str) -> Option<EventState> {
        self.events()?
            .active
            .iter()
            .filter(|e| e.prefab.identifier.eq_ignore_ascii_case(event))
            .find_map(|e| Some(e.scripted()?.ctx.state))
    }

    /// Whether a property name resolves on some loaded entity (install
    /// audits of the properties events read).
    pub fn property_readable_somewhere(&self, name: &str) -> bool {
        use crate::sim::effects::Target as T;
        let world = self.world();
        let order = world.resource::<crate::sim::EntityOrder>();
        let mut candidates: Vec<T> = Vec::new();
        for &e in &order.characters {
            candidates.push(T::Character(e));
        }
        for &e in &order.items {
            candidates.push(T::Item(e));
            let mut objs = Vec::new();
            crate::sim::effects::target::property_objects(world, e, &mut objs);
            candidates.extend(objs);
        }
        for &e in &order.structures {
            candidates.push(T::Structure(e));
        }
        candidates
            .into_iter()
            .any(|t| crate::sim::effects::props::read(world, t, name).is_some())
    }
}
