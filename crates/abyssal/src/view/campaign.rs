// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign part of the game screen: the per-tick session update
//! (reputation hooks, crew-dead timer, automatic transitions), the
//! end-round button, the campaign map with leaving from it, and reputation
//! notices.
//!
//! Rules: `docs/specs/round-flow.md` §7.1, §7.3, §7.6, §7.8;
//! `docs/specs/campaign-ui/01-campaign-map.md`;
//! `docs/specs/reputation.md` §5.

use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_l10n::TextStore;
use abyssal_sim::EntityId;
use abyssal_ui::hud::character::floating::Notice;
use abyssal_ui::hud::character::give_in::GiveInUi;
use abyssal_ui::screens::campaign_map::{CampaignMapScreen, MapAction, MapModel, OutpostModel};
use abyssal_ui::screens::round_summary::EndRoundUi;
use abyssal_ui::{InputEvent, UiDrawList, UiResources, UiSound};
use abyssal_world::campaign::leave::{self, Departure};
use abyssal_world::campaign::round_state::{
    self, CampaignRole, NoticeBox, RoundNotice, SessionSignal,
};
use abyssal_world::campaign::teleport;
use abyssal_world::campaign::transition::TransitionKind;
use abyssal_world::map::LevelType;
use abyssal_world::map::selection::{self, MissionRef};
use abyssal_world::round::RoundView;

use super::campaign_map::{MapSource, MapTexts, remember, restore};
use super::round_lines::Line;
use crate::play::flow::ViewAction;

// What the yes/no questions ask (`round-flow.md` §7.6).
const LOW_FUEL: u32 = 1;
const UNSAFE: u32 = 2;
const NO_MISSION: u32 = 3;
const LEFT_BEHIND: u32 = 4;
// What the navigation terminal's docking button asks
// (`machine-interfaces.md` §6.5).
const SKIP_TUTORIAL: u32 = 5;
const UNDOCK_LEAVES: u32 = 6;
const LEAVE_LOCATION: u32 = 7;
const UNDOCK: u32 = 8;
const DOCK_LEAVES: u32 = 9;
const SHORTCUT_UNSAFE: u32 = 10;

/// Seconds between model refreshes while the world runs behind the map (a
/// conversation is open).
const REFRESH: f32 = 1.0;

/// What the campaign tells the player this frame.
#[derive(Debug, Default)]
pub struct Notices {
    /// Messages floating above characters (`character-hud.md` §10.7);
    /// `None`: above the controlled one.
    pub messages: Vec<(Option<EntityId>, Notice)>,
    /// In-game message boxes.
    pub boxes: Vec<NoticeBox>,
    /// Lines at the top of the screen, without a sound.
    pub lines: Vec<Line>,
    /// The management window of the player's outpost opens.
    pub manage: bool,
    /// The story of the Home & Harbor DLC ends with this slideshow.
    pub ending: Option<String>,
}

/// The game screen's campaign controls.
pub struct CampaignHud {
    /// The place whose shortcut the party is about to take.
    shortcut: Option<usize>,
    end: EndRoundUi,
    give_in: GiveInUi,
    /// The player has just given in.
    gave_in: bool,
    texts: TextStore,
    language: String,
    /// The lines of the round's start were shown.
    greeted: bool,
    /// The UI style's blue (experience messages).
    blue: abyssal_ui::Color,
    /// The UI style's green, red, orange and yellow (the other messages).
    notice_colors: [abyssal_ui::Color; 4],
    map: CampaignMapScreen,
    source: MapSource,
    model: MapModel,
    own: abyssal_l10n::fluent::Localizer,
    /// The map must be read again.
    stale: bool,
    age: f32,
    /// The map screen continues from the session's memory.
    restored: bool,
    /// The wallet balance seen last (money messages).
    balance: Option<i32>,
    /// The terminal whose docking button asked something.
    terminal: Option<EntityId>,
}

fn text(t: &TextStore, key: &str) -> String {
    t.get_pinned(key)
        .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
}

/// The warning about `n` submarines that stay behind.
fn left_behind_key(n: usize) -> &'static str {
    if n == 1 {
        "LeaveSubBehind"
    } else {
        "LeaveSubsBehind"
    }
}

/// The round is played at a location, not on the way.
fn is_outpost(view: &RoundView<'_>) -> bool {
    let data = view.campaign.level.data.as_ref();
    data.is_some_and(|d| d.level_type == LevelType::Outpost)
}

impl CampaignHud {
    /// The controls of a round.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref())
            .original
            .to_owned();
        let g = &settings.graphics;
        let res = UiResources {
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let source = MapSource::new(content, &language);
        let keys = ["Left", "Right", "Up", "Down"].map(|k| settings.controls.binding(k));
        let texts = content.texts.store(&language);
        Ok(Self {
            map: CampaignMapScreen::new(res.clone(), size, source.content(), keys)?,
            source,
            model: MapModel::default(),
            own: abyssal_l10n::fluent::Localizer::new(settings.language.as_deref()),
            language,
            greeted: false,
            stale: true,
            age: 0.0,
            restored: false,
            give_in: GiveInUi::new(
                res.clone(),
                size,
                &text(&texts, "GiveInButton"),
                &text(&texts, "GiveInHelpSingleplayer"),
            )?,
            gave_in: false,
            end: EndRoundUi::new(res, size)?,
            texts,
            blue: content
                .styles
                .color("Blue")
                .unwrap_or(abyssal_ui::Color::rgba(126, 211, 224, 255)),
            notice_colors: ["Green", "Red", "Orange", "Yellow"]
                .map(|n| content.styles.color(n).unwrap_or(abyssal_ui::Color::WHITE)),
            balance: None,
            terminal: None,
            shortcut: None,
        })
    }

    /// Input; true when the controls took it.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        self.map.event(ev);
        if self.map.blocks_input() {
            // The covered buttons only follow the window and the mouse.
            let covered = match ev {
                InputEvent::Resized(..) | InputEvent::PointerMoved(_) => ev.clone(),
                _ => InputEvent::Barrier,
            };
            self.end.event(&covered);
            self.give_in.event(&covered);
            return self.map.captures(ev);
        }
        let taken = self.end.event(ev) | self.give_in.event(ev);
        if matches!(ev, InputEvent::Button { .. }) {
            tracing::debug!(target: "abyssal::campaign_hud", "{ev:?} taken {taken}");
        }
        taken
    }

    /// The pointer moved while another part has the mouse.
    pub fn track_pointer(&mut self, ev: &InputEvent) {
        self.map.track_pointer(ev);
    }

    /// After every simulation tick (round-flow §7.3 steps 6–7).
    pub fn tick(view: &mut RoundView<'_>, dt: f32) -> Option<ViewAction> {
        view.session.as_ref()?;
        let content = view.campaign.content.clone()?;
        match round_state::update(view, &content, dt) {
            SessionSignal::None => None,
            SessionSignal::Transition(kind) => Some(ViewAction::EndRound(kind)),
            SessionSignal::GameOver => Some(ViewAction::CrewDead),
        }
    }

    /// The "give in" button of an incapacitated player (`character-hud.md`
    /// §9): a click ends the character with what ails it.
    fn offer_giving_in(&mut self, view: &mut RoundView<'_>, dt: f32, hud: bool) {
        let helpless = view
            .sim
            .controlled()
            .filter(|&c| {
                view.sim
                    .character_brief(c)
                    .is_some_and(|b| b.alive && b.incapacitated)
            })
            .filter(|_| hud && !self.map.blocks_input());
        self.give_in.show(helpless.is_some());
        self.end.set_shift(self.give_in.height());
        if self.give_in.update(dt)
            && let Some(c) = helpless
        {
            view.sim.give_in(c);
            self.give_in.show(false);
            self.gave_in = true;
        }
    }

    /// The player gave in since the last call: nobody is controlled now.
    pub fn take_giving_in(&mut self) -> bool {
        std::mem::take(&mut self.gave_in)
    }

    /// Height of the "give in" button while it is shown (px).
    pub fn give_in_height(&self) -> i32 {
        self.give_in.height()
    }

    /// Every frame: the button's label and clicks (§7.6), the map and its
    /// questions. `hud`: the HUD is shown; `talking`: a conversation is
    /// open; `taught`: no tutorial objective is left. Returns the sounds to
    /// play and the action.
    pub fn frame(
        &mut self,
        view: &mut RoundView<'_>,
        dt: f32,
        hud: bool,
        talking: bool,
        taught: bool,
    ) -> (Vec<UiSound>, Option<ViewAction>) {
        self.offer_giving_in(view, dt, hud);
        // The first lessons come before the button, unless the submarine
        // is on its way already.
        let lessons = !taught && {
            let start = view.level.start_outpost;
            is_outpost(view)
                && start.is_some_and(|o| leave::connected(view, view.info.main_sub).contains(&o))
        };
        let Some(session) = view.session.as_deref_mut() else {
            self.end.set_label(None, None);
            return (self.give_in.take_sounds(), None);
        };
        if !std::mem::replace(&mut self.restored, true) {
            restore(&mut self.map, &mut session.map_memory);
        }
        let label = view
            .campaign
            .button
            .as_ref()
            .filter(|_| hud && !lessons && !self.map.blocks_input())
            .map(|(key, loc)| text(&self.texts, key).replace("[locationname]", loc));
        let warning = view
            .campaign
            .forgets_salvage
            .then(|| text(&self.texts, "SalvageTargetNotInSub"));
        self.end.set_label(label.as_deref(), warning.as_deref());
        let mut out = None;
        let clicked = self.end.update(dt);
        // Arriving at an empty location opens the map by itself, once.
        let arrived = label.is_some()
            && view.campaign.available.kind == TransitionKind::NextEmpty
            && view.campaign.remembered_kind != TransitionKind::NextEmpty;
        if arrived {
            view.campaign.remembered_kind = TransitionKind::NextEmpty;
            self.choose(view, None);
        }
        if clicked || arrived {
            out = self.click(view);
        }
        // The question about undocking ends when somebody undocks.
        if let Some(t) = self.terminal.filter(|_| self.map.asks(UNDOCK))
            && view.sim.docked_at_terminal(t).is_empty()
        {
            self.map.withdraw(UNDOCK);
        }
        // Drifting away from the exit closes the map (§7.3 step 6).
        let connection = view
            .campaign
            .level
            .data
            .as_ref()
            .is_some_and(|d| d.level_type == LevelType::LocationConnection);
        if self.map.is_open()
            && !self.pauses_game(talking)
            && connection
            && view.campaign.available.kind == TransitionKind::None
        {
            self.map.close();
        }
        self.age += dt;
        if self.map.is_open() && (self.stale || (!self.pauses_game(talking) && self.age > REFRESH))
        {
            self.read(view);
        }
        self.model.can_start = !view.campaign.looks_on
            && view
                .sim
                .controlled()
                .and_then(|c| view.sim.character_brief(c))
                .is_some_and(|b| b.alive && !b.incapacitated && !b.removed);
        let texts = MapTexts {
            game: &self.texts,
            own: &self.own,
        };
        let shown = self.map.is_open();
        let result = self.map.update(dt, &self.model, &texts);
        for a in result.actions {
            tracing::debug!(target: "abyssal::campaign_hud", "{a:?}");
            let action = self.act(view, a);
            out = out.or(action);
        }
        if shown && let Some(s) = view.session.as_deref_mut() {
            remember(&self.map, &mut s.map_memory);
        }
        let mut sounds = self.end.take_sounds();
        sounds.extend(self.give_in.take_sounds());
        sounds.extend(result.sounds);
        (sounds, out)
    }

    /// Reads the campaign for the map.
    fn read(&mut self, view: &RoundView<'_>) {
        let revision = self.model.revision + 1;
        match self
            .source
            .model(view, &mut self.map, &self.texts, revision)
        {
            Some(m) => self.model = m,
            None => {
                tracing::error!("the campaign map has nothing to show");
                self.map.close();
            }
        }
        self.stale = false;
        self.age = 0.0;
    }

    /// What the map shows is read again.
    pub fn refresh(&mut self) {
        self.stale = true;
    }

    /// Opens the map tab (`round-flow.md` §7.6; navigation terminals too).
    pub fn open_map(&mut self) {
        self.show_map(false);
    }

    fn show_map(&mut self, forced: bool) {
        self.stale = true;
        self.map.open(forced);
    }

    fn choose(&mut self, view: &mut RoundView<'_>, destination: Option<usize>) {
        if let Some(content) = view.campaign.content.clone()
            && !leave::choose_destination(view, &content, destination)
        {
            tracing::warn!("the destination {destination:?} cannot be chosen");
        }
        self.stale = true;
    }

    fn act(&mut self, view: &mut RoundView<'_>, action: MapAction) -> Option<ViewAction> {
        let decides = matches!(
            action,
            MapAction::Select(_)
                | MapAction::Tick(..)
                | MapAction::Start
                | MapAction::Shortcut(_)
                | MapAction::Teleport { .. }
        );
        if view.campaign.looks_on && decides {
            return None;
        }
        match action {
            MapAction::Select(to) => self.choose(view, to),
            MapAction::Tick((location, index), on) => {
                if let Some(s) = view.session.as_deref_mut()
                    && let Some(to) = s.map.selected_location
                {
                    let max = leave::mission_limit(s, view.sim);
                    let r = MissionRef { location, index };
                    selection::select_mission(&mut s.map, r, to, on, max);
                }
                self.stale = true;
            }
            MapAction::Discover(l) => {
                if let Some(s) = view.session.as_deref_mut() {
                    s.map.discover(l);
                }
                self.stale = true;
            }
            MapAction::Start => return self.start(view),
            MapAction::Teleport { to, load } => {
                let content = view.campaign.content.clone()?;
                self.stale = true;
                if teleport::teleport(view, &content, to, load) {
                    return self.end_round(TransitionKind::Teleport);
                }
            }
            MapAction::Shortcut(to) => {
                let content = view.campaign.content.clone()?;
                let danger = leave::dangers(view, &content);
                self.shortcut = Some(to);
                if danger.any() {
                    self.ask_unsafe(&danger, SHORTCUT_UNSAFE);
                    return None;
                }
                return self.take_shortcut(view);
            }
            MapAction::Confirmed(SHORTCUT_UNSAFE) => return self.take_shortcut(view),
            MapAction::Confirmed(LOW_FUEL) => return self.leave_or_map(view),
            MapAction::Confirmed(UNSAFE) => return self.check_missions(view),
            MapAction::Confirmed(NO_MISSION) => return self.depart(view),
            MapAction::Confirmed(LEFT_BEHIND) => {
                let kind = view.campaign.available.kind;
                return self.end_round(kind);
            }
            MapAction::Confirmed(SKIP_TUTORIAL) => self.undock(view),
            MapAction::Confirmed(UNDOCK_LEAVES) => self.ask_undock(view),
            MapAction::Confirmed(LEAVE_LOCATION) => self.open_map(),
            MapAction::Confirmed(UNDOCK | DOCK_LEAVES) => self.press_docking(view),
            MapAction::Confirmed(_) | MapAction::Closed => {}
        }
        None
    }

    /// The docking button of a navigation terminal
    /// (`machine-interfaces.md` §6.5). `taught`: no tutorial objective is
    /// left.
    pub fn dock(&mut self, view: &mut RoundView<'_>, terminal: EntityId, taught: bool) {
        self.terminal = Some(terminal);
        let sim = &view.sim;
        let me = sim.controlled().and_then(|c| sim.character_brief(c));
        let (Some(me), Some(sub)) = (me, sim.submarine_of_item(terminal)) else {
            return;
        };
        let outpost = |s: usize| {
            view.records
                .submarines
                .get(s)
                .is_some_and(|s| s.sub_type.eq_ignore_ascii_case("outpost"))
        };
        if view.session.is_none() {
            self.press_docking(view);
        } else if is_outpost(view) && sim.docked_at_terminal(terminal).into_iter().any(outpost) {
            if taught {
                self.undock(view);
            } else {
                let body = text(&self.texts, "CampaignExitTutorialOutpostPrompt")
                    .replace("[locationname]", &self.here(view));
                self.ask(SKIP_TUTORIAL, "", &body, ["yes", "no"]);
            }
        } else {
            let assist = sim.docking_assist(terminal);
            let ends = [view.level.start_outpost, view.level.end_outpost];
            let port = assist.target_sub.filter(|t| {
                !is_outpost(view)
                    && assist.mode
                    && ends.contains(&Some(*t))
                    && me
                        .sub
                        .is_some_and(|s| s == sub || sim.docked_to(sub).contains(&s))
            });
            match port {
                Some(port) if !leave::left_behind(view, sub).is_empty() => {
                    let name = view.records.submarines.get(port);
                    let name = name.map_or("", |s| s.name.as_str());
                    let header = text(&self.texts, "enterlocation").replace("[locationname]", name);
                    let n = leave::left_behind(view, sub).len();
                    let body = text(&self.texts, left_behind_key(n));
                    self.ask(DOCK_LEAVES, &header, &body, ["yes", "no"]);
                }
                _ => self.press_docking(view),
            }
        }
    }

    fn press_docking(&mut self, view: &mut RoundView<'_>) {
        if let Some(t) = self.terminal {
            let me = view.sim.controlled();
            view.sim.press_docking_button(t, me);
        }
    }

    /// The name of the place the level starts at.
    fn here(&self, view: &RoundView<'_>) -> String {
        let l = view.campaign.level.start;
        l.zip(view.session.as_deref())
            .and_then(|(l, s)| s.map.locations.get(l))
            .map_or_else(|| text(&self.texts, "unknown"), |l| l.display_name.clone())
    }

    /// Undocking from the outpost: who stays behind?
    fn undock(&mut self, view: &mut RoundView<'_>) {
        let Some(sub) = self.terminal.and_then(|t| view.sim.submarine_of_item(t)) else {
            return;
        };
        let left = leave::left_behind(view, sub);
        let header = text(&self.texts, "exitlocation").replace("[locationname]", &self.here(view));
        if left.contains(&view.info.main_sub) {
            let body = text(&self.texts, "leavesubbehind.cantleavemainsub");
            let ok = text(&self.texts, "OK");
            self.map.tell(&header, &body, ok);
        } else if !left.is_empty() {
            let body = text(&self.texts, left_behind_key(left.len()));
            self.ask(UNDOCK_LEAVES, &header, &body, ["yes", "no"]);
        } else {
            self.ask_undock(view);
        }
    }

    /// Leave the place, or only undock? Only the main submarine is asked.
    fn ask_undock(&mut self, view: &mut RoundView<'_>) {
        let sub = self.terminal.and_then(|t| view.sim.submarine_of_item(t));
        if sub != Some(view.info.main_sub) {
            self.press_docking(view);
            return;
        }
        let may_leave = !view.campaign.missions.disallow_leaving();
        let body = text(&self.texts, "campaignundockprompt");
        let label = |key: &str| text(&self.texts, &format!("campaignundockprompt.{key}"));
        let answers = [
            (LEAVE_LOCATION, label("leavelocation"), may_leave),
            (UNDOCK, label("undock"), true),
        ];
        self.map.choose(&body, answers);
    }

    fn ask(&mut self, id: u32, header: &str, body: &str, answers: [&str; 2]) {
        let answers = answers.map(|a| text(&self.texts, a));
        self.map.ask(id, header, body, answers);
    }

    /// The button's click (§7.6 "Click"): the fuel check, then leaving.
    fn click(&mut self, view: &mut RoundView<'_>) -> Option<ViewAction> {
        let a = &view.campaign.available;
        tracing::info!(
            "end-round button: {} (next level: {})",
            a.kind.name(),
            a.next.is_some()
        );
        let content = view.campaign.content.clone()?;
        if leave::low_fuel(view, &content) {
            let header = text(&self.texts, "lowfuelheader");
            let body = text(&self.texts, "lowfuelwarning");
            self.ask(LOW_FUEL, &header, &body, ["ok", "cancel"]);
            return None;
        }
        self.leave_or_map(view)
    }

    /// *Back* and *next* end the round now; otherwise the map opens.
    fn leave_or_map(&mut self, view: &mut RoundView<'_>) -> Option<ViewAction> {
        let kind = view.campaign.available.kind;
        if matches!(kind, TransitionKind::Back | TransitionKind::Next)
            && view.sim.controlled().is_some()
        {
            return self.depart(view);
        }
        self.open_map();
        None
    }

    /// The map's Start button (§7.6 "Map Start button").
    fn start(&mut self, view: &mut RoundView<'_>) -> Option<ViewAction> {
        let content = view.campaign.content.clone()?;
        let danger = leave::dangers(view, &content);
        if !danger.any() {
            return self.check_missions(view);
        }
        self.ask_unsafe(&danger, UNSAFE);
        None
    }

    /// Goes to the other end of a shortcut: the round ends.
    fn take_shortcut(&mut self, view: &mut RoundView<'_>) -> Option<ViewAction> {
        let content = view.campaign.content.clone()?;
        let to = self.shortcut.take()?;
        self.stale = true;
        teleport::teleport(view, &content, to, true)
            .then(|| self.end_round(TransitionKind::Teleport))
            .flatten()
    }

    /// Asks whether to leave with the submarine as it is.
    fn ask_unsafe(&mut self, danger: &leave::Dangers, id: u32) {
        let mut body = String::new();
        for (on, key) in [
            (danger.flooded, "leaveoutpostwarning.flooded"),
            (danger.monsters, "leaveoutpostwarning.monsters"),
        ] {
            if on {
                body.push_str(&text(&self.texts, key));
                body.push('\n');
            }
        }
        body.push('\n');
        body.push_str(&text(&self.texts, "leaveoutpostwarning.confirm"));
        let header = text(&self.texts, "warning");
        self.ask(id, &header, &body, ["yes", "no"]);
    }

    fn check_missions(&mut self, view: &mut RoundView<'_>) -> Option<ViewAction> {
        let forgot = view.session.as_deref().is_some_and(|s| {
            let c = &view.campaign;
            let here = leave::displayed_location(&s.map, &c.level, &c.available);
            here.zip(s.map.selected_location)
                .is_some_and(|(a, b)| selection::forgot_missions(&s.map, a, b))
        });
        if forgot {
            let body = text(&self.texts, "nomissionprompt");
            self.ask(NO_MISSION, "", &body, ["yes", "no"]);
            return None;
        }
        self.depart(view)
    }

    /// "End the round now" (§7.6).
    fn depart(&mut self, view: &mut RoundView<'_>) -> Option<ViewAction> {
        let content = view.campaign.content.clone()?;
        self.stale = true;
        match leave::depart(view, &content) {
            Departure::Impossible => {
                tracing::warn!("no transition is available");
                None
            }
            Departure::ChooseOnMap => {
                self.show_map(true);
                None
            }
            Departure::LeavesBehind(n, _) => {
                let key = left_behind_key(n);
                let header = text(&self.texts, "Warning");
                let body = text(&self.texts, key);
                self.ask(LEFT_BEHIND, &header, &body, ["Yes", "No"]);
                None
            }
            Departure::Ready(kind) => self.end_round(kind),
        }
    }

    fn end_round(&mut self, kind: TransitionKind) -> Option<ViewAction> {
        self.map.close();
        Some(ViewAction::EndRound(kind))
    }

    /// Notices as HUD messages with their colours: reputation changes
    /// (`reputation.md` §5: green gain, red loss), skill levels
    /// (`character-info.md` §4.6 step 6: green, orange for a whole level in
    /// one step), experience (blue) and wallet changes (`round-flow.md`
    /// §18.1: yellow gain, red loss); and the message boxes.
    pub fn notices(&mut self, view: &mut RoundView<'_>) -> Notices {
        use abyssal_ui::Color;
        let [green, red, orange, yellow] = self.notice_colors;
        let mut boxes = Vec::new();
        let (mut manage, mut ending) = (false, None);
        let plain = |text: String, color: Color| Notice {
            text,
            color,
            kind: None,
            lifetime: 3.0,
        };
        let texts = &self.texts;
        let money_notice = |change: i32| {
            let amount = abyssal_ui::screens::new_game::group_thousands(i64::from(change).abs());
            let money = text(texts, "currencyformat").replace("[credits]", &amount);
            let (key, color) = if change > 0 {
                ("moneygainformat", yellow)
            } else {
                ("moneyloseformat", red)
            };
            Notice {
                // Matches original behaviour: the number adds up, the text
                // keeps the first amount.
                kind: Some(("money".to_owned(), change)),
                ..plain(text(texts, key).replace("[money]", &money), color)
            }
        };
        let crew = view.info.crew.clone();
        let mut out: Vec<(Option<EntityId>, Notice)> = Vec::new();
        for n in view.campaign.take_notices() {
            let message = (|| {
                Some(match n {
                    RoundNotice::ManageOutpost => {
                        manage = true;
                        return None;
                    }
                    RoundNotice::Ending(slideshow) => {
                        ending = Some(slideshow);
                        return None;
                    }
                    RoundNotice::Message(m) => {
                        let ok = text(&self.texts, "OK");
                        self.map.tell(&m.header, &m.text, ok);
                        return None;
                    }
                    RoundNotice::Box(b) => {
                        boxes.push(b);
                        return None;
                    }
                    RoundNotice::Experience { character, amount } => (
                        Some(character),
                        Notice {
                            kind: Some(("exp".to_owned(), amount)),
                            ..plain(
                                format!("+[value] {}", text(&self.texts, "experienceshort")),
                                self.blue,
                            )
                        },
                    ),
                    // Always this key; without a text the message is
                    // empty (`talents/06-ui.md` §6.1).
                    RoundNotice::Talent { character, talent } => {
                        let name = self.texts.get(&format!("talentname.{talent}"));
                        let name = name.map(abyssal_l10n::unescape);
                        (Some(character), plain(name.unwrap_or_default(), yellow))
                    }
                    RoundNotice::Recipe { item } => {
                        let name = self.texts.get(&format!("entityname.{item}"));
                        let name = name.map_or(item, abyssal_l10n::unescape);
                        let line = text(&self.texts, "recipeunlockednotification");
                        let notice = plain(line.replace("[name]", &name), yellow);
                        out.extend(crew.iter().map(|&c| (Some(c), notice.clone())));
                        return None;
                    }
                    RoundNotice::Money { character, amount } => {
                        (Some(character), money_notice(amount))
                    }
                    // The reset popup tells of it.
                    RoundNotice::RefundPoint { .. } => return None,
                    RoundNotice::Skill {
                        character,
                        skill,
                        change,
                        increase,
                        big,
                    } => {
                        let name = text(&self.texts, &format!("SkillName.{skill}"));
                        let color = if big { orange } else { green };
                        let notice = if increase > 0 {
                            Notice {
                                kind: Some((skill, increase)),
                                ..plain(format!("+[value] {name}"), color)
                            }
                        } else {
                            let change = (change * 100.0).round() / 100.0;
                            plain(format!("{change:+} {name}"), color)
                        };
                        (Some(character), notice)
                    }
                    RoundNotice::Reputation(c) => {
                        let name = text(&self.texts, &format!("faction.{}", c.faction));
                        let line = text(&self.texts, "reputationgainnotification")
                            .replace("[reputationname]", &name);
                        let color = if c.increase() > 0 { green } else { red };
                        (
                            None,
                            Notice {
                                kind: Some((format!("faction.{}", c.faction), c.increase())),
                                lifetime: 5.0,
                                ..plain(line, color)
                            },
                        )
                    }
                })
            })();
            out.extend(message);
        }
        let balance = view
            .session
            .as_deref()
            .and_then(|s| s.campaign())
            .map(|c| c.wallet.balance);
        // With others the bank's money is no news, only what somebody gets.
        let alone = view.campaign.role != CampaignRole::Client;
        if let (Some(old), Some(new)) = (self.balance, balance)
            && old != new
            && alone
        {
            out.push((None, money_notice(new - old)));
        }
        self.balance = balance;
        let lines = if std::mem::replace(&mut self.greeted, true) {
            Vec::new()
        } else {
            super::round_lines::of_round(view, &self.texts, &self.language)
        };
        Notices {
            manage,
            ending,
            messages: out,
            boxes,
            lines,
        }
    }

    /// Draws the controls: the button (the HUD draws the cursor over it),
    /// or the map.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.end.draw(list);
        self.give_in.draw(list);
        let texts = MapTexts {
            game: &self.texts,
            own: &self.own,
        };
        self.map.draw(list, &self.model, &texts);
    }

    /// Draws the map's cursor while the map or a question has the mouse.
    pub fn draw_cursor(&mut self, list: &mut UiDrawList) {
        self.map.draw_cursor(list);
    }

    /// The mouse is on the end-round button, the map or a question.
    pub fn mouse_on_ui(&self) -> bool {
        self.map.blocks_input() || self.end.mouse_on_ui() || self.give_in.mouse_on_ui()
    }

    /// The map or a question is open: it has the mouse and draws the cursor.
    pub fn blocks_input(&self) -> bool {
        self.map.blocks_input()
    }

    /// The map is shown (the character's HUD is hidden behind it).
    pub fn map_open(&self) -> bool {
        self.map.is_open()
    }

    /// The map pauses the game, except during a conversation (§7.1).
    pub fn pauses_game(&self, talking: bool) -> bool {
        self.map.is_forced() || (self.map.is_open() && !talking)
    }

    /// The cursor the button asks for while the mouse is on it.
    pub fn cursor_kind(&self) -> Option<abyssal_ui::CursorKind> {
        self.end.cursor_kind().or(self.give_in.cursor_kind())
    }

    /// The location under the mouse on the map, when nothing has been told
    /// about its economy.
    pub fn looked_at(&self) -> Option<usize> {
        self.map.looked_at()
    }

    /// Tells it; `None`: nothing is known.
    pub fn tell_outpost(&mut self, location: usize, outpost: Option<OutpostModel>) {
        self.map.tell_outpost(location, outpost);
    }

    /// The map screen and its model (tests).
    #[cfg(test)]
    pub(super) fn map_parts(&mut self) -> (&mut CampaignMapScreen, &mut MapModel) {
        (&mut self.map, &mut self.model)
    }
}
