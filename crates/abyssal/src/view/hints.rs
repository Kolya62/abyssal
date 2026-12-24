// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! In-game hints: watches the controlled character's situation and shows
//! the box that explains it, each at most once a round.
//!
//! Rules: `docs/specs/hints.md` §2–§4.

use abyssal_core::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_config::{ControlSettings, GameplaySettings, Settings};
use abyssal_content::hints::HintFile;
use abyssal_content::prefabs::ItemPrefab;
use abyssal_l10n::TextStore;
use abyssal_sim::sim::characters::CharacterEvent;
use abyssal_sim::sim::characters::health::HealthEvent;
use abyssal_sim::sim::crew::orders::{Order, OrderTarget};
use abyssal_sim::sim::hint_facts::HintFacts;
use abyssal_sim::sim::interaction::InteractionEvent;
use abyssal_sim::sim::repair::RepairEvent;
use abyssal_sim::sim::repair_tool::RepairToolEvent;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::hints::{HintAction, HintBox, HintTexts};
use abyssal_ui::hud::inventory::{HudTexts, Icon};
use abyssal_ui::{Color, InputEvent, SpriteDef, UiDrawList, UiResources, UiSound};
use abyssal_world::campaign::transition::TransitionKind;

/// Seconds between two looks at the character's situation.
const LOOK_INTERVAL: f32 = 0.25;
/// Matches original behaviour: how near a checkpoint's port is when its hint
/// appears (hints.md §3), px.
const CHECKPOINT_RANGE: f32 = 2000.0;
/// Matches original behaviour: the hint about aiming waits this long after
/// an interaction ended (hints.md §3).
const AFTER_INTERACTION: f32 = 1.0;
/// How long vermin nest before the player is told (s), and a tick.
const NESTS_AFTER: f32 = 10.0;
const TICK: f32 = 1.0 / 60.0;

/// When an open hint closes by itself (§3, last column).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Until {
    Dismissed,
    HealthOpen,
    HealthClosed,
    CommandOpen,
    CommandClosed,
    TabOpen,
    MapClosed,
    AimHeld,
    HandsFree,
    Breathing,
    Fuelled,
    Docked,
    Gone(EntityId),
}

/// A hint that wants to appear.
#[derive(Debug, Clone, PartialEq)]
struct Want {
    id: String,
    vars: Vec<(&'static str, String)>,
    icon: Option<(SpriteDef, Color)>,
    until: Until,
}

fn want(id: impl Into<String>, until: Until) -> Want {
    Want {
        id: id.into(),
        vars: Vec::new(),
        icon: None,
        until,
    }
}

/// Which hints may still appear this round (§2, §3.1).
#[derive(Debug, Clone, Default)]
struct Rules {
    file: HintFile,
    shown: HashSet<String>,
    time: f32,
    last_reminder: Option<f32>,
}

/// The checkpoint the player's submarine could reach in this round
/// (hints.md §3): the outpost at the end of a way that leads to a location
/// with one, unless it is left through exit points.
pub fn checkpoint(round: &abyssal_world::round::RoundView<'_>) -> Option<Checkpoint> {
    let session = round.session.as_deref()?;
    let sub = round.level.end_outpost?;
    let level = &round.campaign.level;
    let way = level.data.as_ref()?.level_type == abyssal_world::map::LevelType::LocationConnection;
    let content = round.campaign.content.as_deref()?;
    let end = session.map.locations.get(level.end?)?;
    let leads = end.has_outpost(&content.map, session.map.radiation.as_ref());
    let exits = || abyssal_world::campaign::round_state::has_exit_points(round, sub);
    (way && leads && !exits()).then(|| Checkpoint {
        sub,
        docked: round.sim.docked_to(round.info.main_sub).contains(&sub),
    })
}

/// What the reminders depend on.
#[derive(Debug, Clone, Copy, Default)]
struct ReminderState {
    outpost: bool,
    toolbelt: bool,
}

impl Rules {
    fn may_show(&self, id: &str, ignored: &[String]) -> bool {
        let id = id.to_lowercase();
        self.file.get(&id).is_some() && !self.shown.contains(&id) && !ignored.contains(&id)
    }

    fn done(&mut self, id: &str) {
        self.shown.insert(id.to_lowercase());
    }

    /// The next reminder, when it is time for one.
    fn reminder(&self, state: ReminderState, ignored: &[String]) -> Option<(&'static str, Until)> {
        let rested = self
            .last_reminder
            .is_none_or(|t| self.time >= t + self.file.reminder_cooldown);
        if self.time < self.file.before_reminders || !rested {
            return None;
        }
        [
            ("reminder.characterchange", Until::Dismissed, true),
            (
                "reminder.commandinterface",
                Until::CommandOpen,
                !state.outpost,
            ),
            ("reminder.tabmenu", Until::TabOpen, true),
            ("reminder.toolbelt", Until::Dismissed, state.toolbelt),
        ]
        .into_iter()
        .find(|(id, _, on)| *on && self.may_show(id, ignored))
        .map(|(id, until, _)| (id, until))
    }
}

/// The simulation's events of one tick the hints listen to.
pub struct HintEvents<'a> {
    /// Items used and doors tried.
    pub interactions: &'a [InteractionEvent],
    /// Deaths.
    pub health: &'a [HealthEvent],
    /// Lost limbs.
    pub characters: &'a [CharacterEvent],
    /// Doors welded.
    pub tools: &'a [RepairToolEvent],
    /// Repairs that failed.
    pub repairs: &'a [RepairEvent],
}

/// The state of the interface this frame.
#[derive(Debug, Clone, Copy)]
pub struct HintFrame<'a> {
    /// Seconds since the last frame.
    pub dt: f32,
    /// The world stands still.
    pub paused: bool,
    /// The controlled character; `None` during the opening pan.
    pub controlled: Option<EntityId>,
    /// An event shows objectives.
    pub objectives: bool,
    /// Bindings that went down, and those held.
    pub hits: &'a [String],
    /// See `hits`.
    pub held: &'a [String],
    /// The mouse is on some interface.
    pub mouse_on_ui: bool,
    /// The command interface is open.
    pub command_open: bool,
    /// The info tab menu is open.
    pub tab_open: bool,
    /// The campaign map is open.
    pub map_open: bool,
    /// The health window is open.
    pub health_open: bool,
    /// The level is an outpost level.
    pub outpost: bool,
    /// How the level could be left now.
    pub transition: TransitionKind,
    /// The submarine is at the start and at the end exit, where an outpost
    /// lies.
    pub at_outpost: [bool; 2],
    /// The outpost at the level's end, if one can dock there or swim in to
    /// enter it.
    pub checkpoint: Option<Checkpoint>,
    /// The name of the faction that is thankful for help just now.
    pub helped: Option<&'a str>,
}

/// The checkpoint at the level's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    /// Its submarine index.
    pub sub: usize,
    /// The player's submarine is docked to it.
    pub docked: bool,
}

/// The hints of the game view.
pub struct HintView {
    enabled: bool,
    rules: Rules,
    shown: HintBox,
    open: Option<(String, Until)>,
    texts: TextStore,
    controls: ControlSettings,
    icons: HashMap<PathBuf, Option<[f32; 2]>>,
    /// From the simulation's events since the last frame.
    wants: Vec<Want>,
    started: bool,
    look: f32,
    facts: HintFacts,
    /// Whose `facts` these are.
    whose: Option<EntityId>,
    last: Option<Seen>,
    since_interaction: f32,
    /// How long vermin nest in the player's outpost (s).
    nests: f32,
    /// The prosthesis panel was opened for the player since the last frame.
    panel_opened: bool,
}

/// The interface's state a frame ago.
#[derive(Debug, Clone, Copy)]
struct Seen {
    command_open: bool,
    health_open: bool,
    map_open: bool,
    controlled: Option<EntityId>,
    unconscious: bool,
    /// A station refines or combines genes for the player.
    mixing: bool,
}

/// The station the character stands at works on genes only.
fn mixes_genes(sim: &Simulation, character: EntityId) -> bool {
    let Some(station) = sim.interaction(character).and_then(|i| i.selected) else {
        return false;
    };
    let input = || {
        let store = sim.inventories()?;
        store.get(*store.owned_by(station).first()?)
    };
    sim.deconstructor(station).is_some_and(|d| d.active)
        && input().is_some_and(|i| {
            let items = i.all_items();
            !items.is_empty() && items.iter().all(|&i| sim.gene(i).is_some())
        })
}

struct Lookup<'a>(&'a TextStore);

impl HudTexts for Lookup<'_> {
    fn text(&self, tag: &str) -> Option<String> {
        self.0.get_pinned(tag).map(abyssal_l10n::unescape)
    }
}

/// The transition's hint name.
fn transition_name(kind: TransitionKind) -> Option<&'static str> {
    match kind {
        TransitionKind::NextEmpty => Some("progresstonextemptylocation"),
        TransitionKind::BackEmpty => Some("returntopreviousemptylocation"),
        _ => None,
    }
}

fn sprite_of(icon: Icon) -> SpriteDef {
    SpriteDef {
        texture: Some(icon.texture),
        source: Some(icon.source.map(|v| v as i32)),
        size: [1.0, 1.0],
        overrides: Vec::new(),
    }
}

impl HintView {
    /// The hints of a round; only campaigns and missions have any.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
        enabled: bool,
    ) -> anyhow::Result<Self> {
        let own = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        let texts = content.texts.store(&language);
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language,
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let get = |tag: &str| {
            Lookup(&texts)
                .text(&format!("hintmessagebox.{tag}"))
                .unwrap_or_default()
        };
        let labels = HintTexts {
            dont_show: [get("dontshowagain"), get("dontshowagaintooltip")],
            disable: [get("disablehints"), get("disablehintstooltip")],
            dismiss: get("dismiss"),
        };
        Ok(Self {
            enabled,
            rules: Rules {
                file: content.hints.clone(),
                ..Rules::default()
            },
            shown: HintBox::new(resources, size, labels)?,
            open: None,
            texts,
            controls: settings.controls.clone(),
            icons: HashMap::default(),
            wants: Vec::new(),
            started: false,
            look: 0.0,
            facts: HintFacts::default(),
            whose: None,
            last: None,
            since_interaction: f32::MAX,
            nests: 0.0,
            panel_opened: false,
        })
    }

    /// The quick action of a prosthesis opened the health window with its
    /// panel (§3).
    pub fn prosthetics_opened(&mut self) {
        self.panel_opened = true;
    }

    /// A window event; true when the box takes it.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        self.shown.event(ev);
        matches!(ev, InputEvent::Button { pressed: true, .. }) && self.shown.mouse_on()
    }

    /// The pointer is on the box.
    pub fn mouse_on(&self) -> bool {
        self.shown.mouse_on()
    }

    /// Draws the box.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.shown.draw(list);
    }

    /// The events of one simulation tick.
    pub fn tick(
        &mut self,
        sim: &Simulation,
        controlled: Option<EntityId>,
        items: &[Arc<ItemPrefab>],
        events: &HintEvents<'_>,
    ) {
        let Some(me) = controlled.filter(|_| self.enabled) else {
            return;
        };
        let id = |e| sim.world().get::<abyssal_sim::sim::GameId>(e).map(|g| g.0);
        for e in events.interactions {
            match e {
                InteractionEvent::Selected {
                    character,
                    item,
                    previous,
                } if id(*character) == Some(me) => {
                    if previous.is_some() {
                        self.since_interaction = 0.0;
                    }
                    if let Some(item) = item.and_then(&id) {
                        self.selected(sim, me, item, items);
                    }
                }
                InteractionEvent::DoorFailed { item, character }
                    if character.and_then(&id) == Some(me)
                        && sim
                            .world()
                            .get::<abyssal_sim::sim::doors::DoorState>(*item)
                            .is_some_and(|d| d.is_stuck) =>
                {
                    self.wants
                        .push(want("ontryopenstuckdoor", Until::Dismissed));
                }
                _ => {}
            }
        }
        for e in events.health {
            if let HealthEvent::Died { character, .. } = e
                && *character == me
                && sim
                    .character_briefs()
                    .iter()
                    .any(|b| b.alive && b.id != me && sim.character_info(b.id).is_some())
            {
                self.wants.push(want("oncharacterkilled", Until::Dismissed));
            }
        }
        for e in events.characters {
            if let CharacterEvent::Severed { character, .. } = e
                && *character == me
                && sim.character_alive(me)
            {
                self.wants.push(want("onlimbsevered", Until::Dismissed));
            }
        }
        for e in events.tools {
            match e {
                RepairToolEvent::WeldingDoor { user } if *user == me => {
                    self.wants.push(want("onweldingdoor", Until::Dismissed));
                }
                _ => {}
            }
        }
        // Vermin nest in the player's own outpost, for a while already.
        let nests = !sim.player_outposts().is_empty() && !sim.nests().is_empty();
        self.nests = if nests { self.nests + TICK } else { 0.0 };
        if nests && self.nests >= NESTS_AFTER && self.nests - TICK < NESTS_AFTER {
            self.wants.push(want("ventinfestation", Until::Dismissed));
        }
        for e in events.repairs {
            if let RepairEvent::StartFailed { character, .. } = e
                && *character == me
            {
                self.wants.push(want("onrepairfailed", Until::Dismissed));
            }
        }
    }

    /// The character selected an item (§3, `onstartedinteracting`).
    fn selected(
        &mut self,
        sim: &Simulation,
        me: EntityId,
        item: EntityId,
        items: &[Arc<ItemPrefab>],
    ) {
        let repairs = sim.repair_interfaces(me, item);
        if repairs.iter().any(|r| r.needs_repair) {
            self.wants
                .push(want("onstartedinteracting.brokenitem", Until::Dismissed));
        }
        if repairs.iter().any(|r| r.shown) {
            return;
        }
        let Some(tags) = tags_of(sim, item, items) else {
            return;
        };
        if sim.looting_is_stealing(item) {
            let id = "onstartedinteracting.lootingisstealing";
            self.wants.push(want(id, Until::Dismissed));
        }
        if tags.iter().any(|t| t == "periscope") {
            let mut w = want("onstartedinteracting.turretperiscope", Until::Dismissed);
            w.vars = vec![
                ("[shootkey]", self.key("Shoot")),
                ("[deselectkey]", self.key("Deselect")),
            ];
            self.wants.push(w);
        }
        let about = self.rules.file.hints.iter().find(|h| {
            h.id.starts_with("onstartedinteracting.item") && h.tags.iter().any(|t| tags.contains(t))
        });
        if let Some(h) = about {
            self.wants.push(want(h.id.clone(), Until::Dismissed));
        }
    }

    fn key(&self, input: &str) -> String {
        super::hud::binding_name(&self.controls.binding(input), &Lookup(&self.texts))
    }

    /// One frame: closes the open hint when its reason is gone, or shows
    /// the next. Answers with the changes the player made to the settings.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        sim: &Simulation,
        content: &crate::play::Content,
        gameplay: &GameplaySettings,
        f: &HintFrame<'_>,
        affliction: Option<(&str, Option<Icon>, Color)>,
        sounds: &mut Vec<UiSound>,
    ) -> Vec<(String, HintAction)> {
        if !self.enabled || gameplay.disable_in_game_hints {
            // A hint switched off with its own tick box stays until it is
            // dismissed, so that the tick can be taken back. Then it still
            // has to slide out.
            if self.open.is_none() && !self.shown.visible() {
                self.wants.clear();
                return Vec::new();
            }
        }
        if !f.paused {
            self.rules.time += f.dt;
            self.since_interaction += f.dt;
            self.look(sim, &content.prefabs.items, f);
        }
        self.remember(sim, f);
        let actions: Vec<_> = self
            .shown
            .update(f.dt)
            .into_iter()
            .filter_map(|a| Some((self.open.as_ref()?.0.clone(), a)))
            .collect();
        if let Some((_, until)) = &self.open {
            if self.over(*until, f) {
                self.shown.close();
            }
            if !self.shown.is_open() {
                self.open = None;
            }
        }
        // The campaign map stops the world but has a hint of its own.
        let quiet = (f.paused && !f.map_open)
            || f.objectives
            || f.controlled.is_none()
            || gameplay.disable_in_game_hints
            || self.open.is_some();
        let mut wants = std::mem::take(&mut self.wants);
        if !quiet {
            if !f.paused {
                self.situation(sim, content, f, affliction, &mut wants);
            }
            let mut wants = wants.into_iter();
            let ignored = &gameplay.ignored_hints;
            if !wants.any(|w| self.show(w, ignored))
                && !f.paused
                && let Some((id, until)) = self.rules.reminder(
                    ReminderState {
                        outpost: f.outpost,
                        toolbelt: self.facts.toolbelt,
                    },
                    ignored,
                )
            {
                let mut w = want(id, until);
                w.vars = vec![
                    ("[commandkey]", self.key("Command")),
                    ("[infotabkey]", self.key("InfoTab")),
                ];
                if self.show(w, ignored) {
                    self.rules.last_reminder = Some(self.rules.time);
                }
            }
        }
        sounds.extend(self.shown.take_sounds());
        actions
    }

    /// Looks at the character's situation now and then.
    fn look(&mut self, sim: &Simulation, items: &[Arc<ItemPrefab>], f: &HintFrame<'_>) {
        self.look -= f.dt;
        let Some(me) = f.controlled else { return };
        if self.look > 0.0 && self.whose == Some(me) {
            return;
        }
        self.look = LOOK_INTERVAL;
        let Some(facts) = sim.hint_facts(me) else {
            return;
        };
        // What a character had when it was taken over is not news.
        if self.whose == Some(me) {
            let old = std::mem::take(&mut self.facts);
            for (item, _) in facts
                .carried
                .iter()
                .filter(|c| !old.carried.iter().any(|o| o.0 == c.0))
            {
                self.got("onobtaineditem", sim, *item, items);
            }
            if facts.marked > old.marked {
                let id = "onitemmarkedfordeconstruction";
                self.wants.push(want(id, Until::Dismissed));
            }
            if facts.deconstruct_order && !old.deconstruct_order && facts.marked == 0 {
                self.wants
                    .push(want("ondeconstructorder", Until::Dismissed));
            }
            for item in facts.equipped.iter().filter(|e| !old.equipped.contains(e)) {
                self.got("onequip", sim, *item, items);
            }
            if facts.handcuffed && !old.handcuffed {
                self.wants.push(want("onhandcuffed", Until::HandsFree));
            }
            if let Some((item, _)) = facts.carried.iter().find(|(i, _)| sim.item_stolen(*i)) {
                self.wants.push(want("onstoleitem", Until::Gone(*item)));
            }
        }
        self.whose = Some(me);
        self.facts = facts;
    }

    /// An item came into the inventory or was put on.
    fn got(&mut self, how: &str, sim: &Simulation, item: EntityId, items: &[Arc<ItemPrefab>]) {
        let Some(tags) = tags_of(sim, item, items) else {
            return;
        };
        self.wants.extend(
            tags.iter()
                .map(|t| format!("{how}.{t}"))
                .filter(|id| self.rules.file.get(id).is_some())
                .map(|id| want(id, Until::Dismissed)),
        );
        let genetic = |t: &String| t == "geneticmaterial" || t == "geneticdevice";
        if how == "onobtaineditem" && tags.iter().any(genetic) {
            self.wants
                .push(want("geneticmaterial.useinstructions", Until::Dismissed));
        }
    }

    /// Notices interfaces that open, and characters that change.
    fn remember(&mut self, sim: &Simulation, f: &HintFrame<'_>) {
        let unconscious = f
            .controlled
            .and_then(|c| sim.character_brief(c))
            .is_some_and(|b| b.alive && b.unconscious);
        let now = Seen {
            command_open: f.command_open,
            health_open: f.health_open,
            map_open: f.map_open,
            controlled: f.controlled,
            unconscious,
            mixing: f.controlled.is_some_and(|c| mixes_genes(sim, c)),
        };
        let last = self.last.replace(now).unwrap_or(now);
        if now.mixing && !last.mixing {
            let id = "geneticmaterial.onrefiningorcombining";
            self.wants.push(want(id, Until::Dismissed));
        }
        if now.command_open {
            self.rules.done("reminder.commandinterface");
            if !last.command_open {
                self.wants
                    .push(want("onshowcommandinterface", Until::CommandClosed));
            }
        }
        if f.tab_open {
            self.rules.done("reminder.tabmenu");
        }
        if now.health_open && !last.health_open {
            self.wants
                .push(want("onshowhealthinterface", Until::HealthClosed));
        }
        // After the hint about the window, which goes first.
        if std::mem::take(&mut self.panel_opened) {
            self.wants
                .push(want("prostheticinterfaceopened", Until::HealthClosed));
        }
        if now.map_open && !last.map_open {
            self.wants
                .push(want("onshowcampaigninterface.map", Until::MapClosed));
        }
        if last.controlled.is_some() && now.controlled.is_some() {
            if last.controlled != now.controlled {
                self.rules.done("reminder.characterchange");
            } else if now.unconscious && !last.unconscious {
                self.wants
                    .push(want("oncharacterunconscious", Until::Dismissed));
            }
        }
    }

    /// The reason of an open hint is gone.
    fn over(&self, until: Until, f: &HintFrame<'_>) -> bool {
        match until {
            Until::Dismissed => false,
            Until::HealthOpen => f.health_open,
            Until::HealthClosed => !f.health_open,
            Until::CommandOpen => f.command_open,
            Until::CommandClosed => !f.command_open,
            Until::TabOpen => f.tab_open,
            Until::MapClosed => !f.map_open,
            Until::AimHeld => f.held.contains(&self.controls.binding("Aim")) && !f.mouse_on_ui,
            Until::HandsFree => !self.facts.handcuffed,
            Until::Breathing => !self.facts.empty_diving_gear,
            Until::Fuelled => !self.facts.reactor_empty,
            Until::Docked => f.checkpoint.is_none_or(|c| c.docked),
            Until::Gone(item) => !self.facts.carried.iter().any(|(i, _)| *i == item),
        }
    }

    /// Hints about a state, in the original's order of checks.
    fn situation(
        &mut self,
        sim: &Simulation,
        content: &crate::play::Content,
        f: &HintFrame<'_>,
        affliction: Option<(&str, Option<Icon>, Color)>,
        out: &mut Vec<Want>,
    ) {
        let Some(me) = f.controlled else { return };
        if !std::mem::replace(&mut self.started, true) && !f.outpost {
            out.extend(self.job(sim, content, me));
        }
        if self.shot_without_aiming(sim, content, me, f) {
            let mut w = want("onshootwithoutaiming", Until::AimHeld);
            w.vars = vec![("[key]", self.key("Aim"))];
            out.push(w);
        }
        if let Some((_, icon, color)) = affliction {
            let mut w = want("onafflictiondisplayed", Until::HealthOpen);
            w.vars = vec![("[key]", self.key("Health"))];
            w.icon = icon.map(|i| (sprite_of(i), color));
            out.push(w);
        }
        if let Some(name) = transition_name(f.transition) {
            out.push(want(
                format!("onavailabletransition.{name}"),
                Until::Dismissed,
            ));
        }
        if let Some(faction) = f.helped {
            let mut w = want("onsubmarinehelpedagainstattacker", Until::Dismissed);
            w.vars = vec![("[faction]", faction.to_owned())];
            out.push(w);
        }
        let near = f.checkpoint.filter(|c| !c.docked).is_some_and(|c| {
            let terminal = sim.interaction(me).and_then(|v| v.selected);
            terminal.and_then(|t| sim.port_ahead(t, CHECKPOINT_RANGE)) == Some(c.sub)
        });
        let s = &self.facts;
        let arrived = s
            .autopilot_arrived
            .is_some_and(|end| f.at_outpost[usize::from(end)]);
        for (on, id, until) in [
            (near, "onapproachingcheckpoint", Until::Docked),
            (arrived, "onautopilotreachedoutpost", Until::Dismissed),
            (s.relocating, "onitemmarkedforrelocation", Until::Dismissed),
            (
                s.extra_rods,
                "onisinteracting.reactorwithextrarods",
                Until::Dismissed,
            ),
            (s.reactor_empty, "onreactoroutoffuel", Until::Fuelled),
            (
                s.empty_diving_gear,
                "ondivinggearoutofoxygen",
                Until::Breathing,
            ),
            (s.weak_suit, "divingsuitwarning", Until::Dismissed),
            (s.flora, "onballastflorainfected", Until::Dismissed),
            (s.radio_jammed, "radiojammed", Until::Dismissed),
            (s.sonar_enemy, "onsonarspottedenemy", Until::Dismissed),
            (
                s.pressure_behind_door,
                "onadjacenthull.highpressure",
                Until::Dismissed,
            ),
            (
                s.water_behind_door,
                "onadjacenthull.highwaterpercentage",
                Until::Dismissed,
            ),
        ] {
            if on {
                out.push(want(id, until));
            }
        }
    }

    /// The hint of the character's job, and the order that goes with it.
    fn job(
        &mut self,
        sim: &Simulation,
        content: &crate::play::Content,
        me: EntityId,
    ) -> Option<Want> {
        let job = sim.character_info_snapshot(me)?.job?;
        let mut w = want(
            format!("onstartedcontrolling.job.{}", job.to_lowercase()),
            Until::Dismissed,
        );
        if let Some(p) = content.crew.jobs.get(&job) {
            let root = content.install_root.clone();
            let resolver = abyssal_platform::CaseInsensitiveResolver::new();
            let resolve = |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
            let [r, g, b, a] = p.ui_color;
            w.icon = p
                .icon
                .as_ref()
                .and_then(|el| super::crew::sprite_icon(el, &resolve, &mut self.icons))
                .map(|i| (sprite_of(i), Color::rgba(r, g, b, a)));
        }
        Some(w)
    }

    /// The user fired a weapon or tool that needs aiming without aiming.
    fn shot_without_aiming(
        &self,
        sim: &Simulation,
        content: &crate::play::Content,
        me: EntityId,
        f: &HintFrame<'_>,
    ) -> bool {
        let bound = |list: &[String], input: &str| list.contains(&self.controls.binding(input));
        if !bound(f.hits, "Shoot")
            || bound(f.held, "Aim")
            || f.mouse_on_ui
            || self.since_interaction < AFTER_INTERACTION
        {
            return false;
        }
        let busy = sim
            .interaction(me)
            .is_some_and(|v| v.selected.or(v.secondary).or(v.focused_item).is_some());
        let Some(hint) = self.rules.file.get("onshootwithoutaiming") else {
            return false;
        };
        let items = &content.prefabs.items;
        !busy
            && self.facts.equipped.iter().any(|&i| {
                prefab_of(sim, i, items)
                    .is_some_and(|p| p.interaction.is_shootable && p.interaction.require_aim_to_use)
                    && tags_of(sim, i, items)
                        .is_some_and(|tags| tags.iter().any(|t| hint.tags.contains(t)))
            })
    }

    /// Shows a hint if it may appear and has a text.
    fn show(&mut self, w: Want, ignored: &[String]) -> bool {
        if !self.rules.may_show(&w.id, ignored) {
            return false;
        }
        let tag = if w.id == "divingsuitwarning" {
            w.id.clone()
        } else {
            format!("hint.{}", w.id)
        };
        let Some(mut text) = Lookup(&self.texts).text(&tag).filter(|t| !t.is_empty()) else {
            tracing::debug!("no text for the hint {}", w.id);
            return false;
        };
        for (name, value) in &w.vars {
            text = text.replace(name, value);
        }
        let name_of = |input: &str| Some(self.key(input));
        let text = super::hud::resolve_inputs(&text, &name_of);
        self.rules.done(&w.id);
        self.shown.open(&text, w.icon);
        self.open = Some((w.id, w.until));
        true
    }

    /// The order that comes with the hint that just opened (§3): the
    /// character's own, at the highest priority.
    pub fn take_order(
        &mut self,
        sim: &Simulation,
        content: &crate::play::Content,
        me: EntityId,
    ) -> Option<Order> {
        let (id, _) = self.open.as_ref()?;
        let at = self.rules.file.hints.iter().position(|h| h.id == *id)?;
        let (order, option) = self.rules.file.hints[at].order.take()?;
        let prefabs = sim.order_prefabs();
        let prefab = prefabs.get(&order)?;
        let mut out = Order::new(Arc::clone(prefab));
        out.option = option;
        out.giver = Some(me);
        if out.prefab.must_set_target {
            let sub = sim.character_brief(me)?.sub?;
            let target = super::crew::matching_items(sim, &content.prefabs, &out.prefab, sub);
            out.target = OrderTarget::Entity(EntityId(*target.first()?));
        }
        Some(out)
    }
}

fn prefab_of<'a>(
    sim: &Simulation,
    id: EntityId,
    items: &'a [Arc<ItemPrefab>],
) -> Option<&'a ItemPrefab> {
    let world = sim.world();
    let e = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    let prefab = world.get::<abyssal_sim::sim::ItemRef>(e)?.prefab;
    items.get(prefab).map(|p| &**p)
}

/// The item's identifier, then its tags, lower case.
fn tags_of(sim: &Simulation, id: EntityId, items: &[Arc<ItemPrefab>]) -> Option<Vec<String>> {
    let p = prefab_of(sim, id, items)?;
    Some(
        std::iter::once(&p.identifier)
            .chain(&p.tags)
            .map(|t| t.to_lowercase())
            .collect(),
    )
}

/// Applies what the player ticked to the settings.
pub fn apply(gameplay: &mut GameplaySettings, hint: &str, action: HintAction) {
    match action {
        HintAction::DisableHints(on) => gameplay.disable_in_game_hints = on,
        HintAction::DontShowAgain(on) => {
            let id = hint.to_lowercase();
            gameplay.ignored_hints.retain(|h| *h != id);
            if on {
                gameplay.ignored_hints.push(id);
            }
        }
    }
}

#[cfg(test)]
#[path = "hints_tests.rs"]
mod tests;
