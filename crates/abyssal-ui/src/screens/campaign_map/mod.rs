// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The map tab of the campaign interface: the map with fog of war,
//! locations and connections, panning, zooming and hovering, the panel of
//! the chosen destination with its missions and the Start button, and the
//! news ticker. The client builds a [`MapModel`] from the campaign and
//! applies the returned [`MapAction`]s.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md`;
//! `docs/specs/campaign-ui/README.md` S1 (the interface around it: the
//! original has no tab buttons, NPCs and the end-round button open a tab).
//!
//! Not done: the original's debug drawing and debug teleport, and the
//! missions that finish between rounds do not run to the end of their
//! connection before they vanish.

mod art;
mod column;
mod draw;
mod fog;
pub mod model;
mod outpost;
mod overlay;
mod panel;
mod shortcuts;
#[cfg(test)]
mod tests;
mod ticker;
mod view;

use std::sync::Arc;

use abyssal_content::campaign_map::CampaignMapContent;

pub use art::icon;
pub use model::{
    ConnectionModel, DepthWarning, FactionModel, LocationModel, MapAction, MapModel, MapState,
    MissionMark, MissionRow, PanelModel, RadiationModel, WayRow, depth_warning,
};
pub use ticker::News;

use crate::color::Color;
use crate::draw::{DrawCmd, UiDrawList};
use crate::hud::character::paint;
use crate::hud::inventory::Icon;
use crate::hud::machines::frame::item_frame_margin;
use crate::hud::tab_menu::draw_bar;
use crate::input::{InputEvent, Key, MouseButton};
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::text::{Alignment, parse_rich};
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

use art::Art;
use draw::{Drawn, Radiation, Scene, Tip};
use fog::Tiles;
pub use outpost::{Gauge, OutpostModel};
use overlay::Overlay;
use panel::Panel;
use shortcuts::{Deed, Shortcuts};
use view::{HOVER_DELAY, Pan, Target, View, ViewInput};

/// A component the screen draws itself.
#[derive(Debug, Clone, PartialEq)]
enum Custom {
    /// The map area.
    Map,
    /// The news ticker.
    Ticker,
    /// A sprite covering its component.
    Cover(Icon, Color),
    /// A sprite fitted into its component.
    Icon(Icon, Color),
    /// A reputation bar.
    Reputation { n: f32, min: f32, max: f32 },
}

/// The fixed parts of the tab.
#[derive(Debug, Clone)]
struct Built {
    map: NodeId,
    ticker: NodeId,
    /// The ticker's title.
    title: NodeId,
    panel_frame: NodeId,
    /// What the panels stand in.
    container: NodeId,
    /// The panel and its destination.
    panel: Option<(usize, Panel)>,
}

/// What a message box asks.
#[derive(Debug, Clone, PartialEq)]
struct Question {
    header: String,
    text: String,
    /// The buttons, in order.
    answers: Vec<Answer>,
}

/// A button of a [`Question`].
#[derive(Debug, Clone, PartialEq)]
struct Answer {
    label: String,
    /// What it confirms; `None`: it only closes the box.
    confirms: Option<u32>,
    enabled: bool,
}

impl Answer {
    fn new(label: String, confirms: Option<u32>) -> Self {
        Self {
            label,
            confirms,
            enabled: true,
        }
    }
}

/// Held buttons and keys that the GUI does not keep.
#[derive(Debug, Clone, Default)]
struct Held {
    middle: bool,
    /// Left, right, up, down.
    keys: [bool; 4],
    /// Left and right Alt.
    alt: [bool; 2],
    wheel: f32,
    last_mouse: [f32; 2],
}

/// Output of one update.
#[derive(Debug, Clone, Default)]
pub struct MapOutput {
    /// What the client must do.
    pub actions: Vec<MapAction>,
    /// UI sounds to play.
    pub sounds: Vec<UiSound>,
}

/// The campaign map screen.
pub struct CampaignMapScreen {
    ui: Ui,
    content: Arc<CampaignMapContent>,
    art: Art,
    /// Binding codes of left, right, up and down.
    bindings: [String; 4],
    open: bool,
    forced: bool,
    built: Option<Built>,
    custom: Vec<(NodeId, Custom)>,
    view: Option<View>,
    tiles: Tiles,
    /// Locations whose fog was cleared by showing the party there.
    reached: Vec<usize>,
    news: Vec<News>,
    /// Number of `randomnews` texts, once counted.
    random_news: Option<usize>,
    mission_icons: Vec<(String, [usize; 2], f32)>,
    radiation: Radiation,
    radiation_shown: Option<f32>,
    /// Speed at which the last radiation step appears.
    radiation_speed: f32,
    moves: Vec<(usize, usize)>,
    revision: Option<u64>,
    resized: bool,
    overlay: Option<Overlay>,
    /// The list of the shortcuts, when it is open.
    shortcuts: Option<Shortcuts>,
    on_shortcut: Option<usize>,
    /// What is known of the economy of the location under the mouse.
    told: Option<(usize, Option<OutpostModel>)>,
    on_bubble: bool,
    tip: Option<Tip>,
    question: Option<(Question, MessageBox)>,
    held: Held,
    escape: bool,
}

impl std::fmt::Debug for CampaignMapScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CampaignMapScreen")
            .field("open", &self.open)
            .field("forced", &self.forced)
            .finish_non_exhaustive()
    }
}

impl CampaignMapScreen {
    /// A closed screen with its own GUI tree. `bindings`: the codes of the
    /// movement keys left, right, up and down.
    pub fn new(
        res: UiResources,
        screen: (u32, u32),
        content: Arc<CampaignMapContent>,
        bindings: [String; 4],
    ) -> Result<Self, abyssal_font::FontError> {
        let mut ui = Ui::new(res, screen)?;
        let art = Art::new(&content.look, ui.textures());
        Ok(Self {
            ui,
            content,
            art,
            bindings,
            open: false,
            forced: false,
            built: None,
            custom: Vec::new(),
            view: None,
            tiles: Tiles::default(),
            reached: Vec::new(),
            news: Vec::new(),
            random_news: None,
            mission_icons: Vec::new(),
            radiation: Radiation::default(),
            radiation_shown: None,
            radiation_speed: 0.0,
            moves: Vec::new(),
            revision: None,
            resized: false,
            overlay: None,
            shortcuts: None,
            on_shortcut: None,
            told: None,
            on_bubble: false,
            tip: None,
            question: None,
            held: Held::default(),
            escape: false,
        })
    }

    /// The GUI tree (tests, texture sizes).
    pub fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// Width of a map tile in map units (for [`MapModel::columns`]).
    pub fn tile_width(&self) -> f32 {
        self.art.tile_size()[0] * self.content.look.tile_scale
    }

    /// The screen is shown.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The map must be used: it cannot be closed (`round-flow.md` §7.6).
    pub fn is_forced(&self) -> bool {
        self.open && self.forced
    }

    /// The screen or one of its message boxes takes the input.
    pub fn blocks_input(&self) -> bool {
        self.open || self.question.is_some()
    }

    /// Whether `ev` belongs to the screen only: presses, typing and the
    /// mouse. Releases still reach the world so nothing stays held. Escape
    /// goes past a map that cannot be closed, to the pause menu.
    pub fn captures(&self, ev: &InputEvent) -> bool {
        self.blocks_input()
            && match ev {
                InputEvent::Key {
                    key: Key::Escape, ..
                } => self.question.is_some() || !self.forced,
                InputEvent::PointerMoved(_)
                | InputEvent::Wheel(_)
                | InputEvent::Text(_)
                | InputEvent::Button { pressed: true, .. }
                | InputEvent::Key { pressed: true, .. } => true,
                _ => false,
            }
    }

    /// Shows the map; `forced`: until a transition starts.
    pub fn open(&mut self, forced: bool) {
        self.forced |= forced;
        if !self.open {
            self.open = true;
            self.revision = None;
            self.escape = false;
            self.held = Held {
                last_mouse: self.ui.mouse_pos(),
                ..Held::default()
            };
        }
    }

    /// Hides the map.
    pub fn close(&mut self) {
        self.open = false;
        self.forced = false;
        self.question = None;
        self.clear();
        if let Some(v) = &mut self.view {
            v.leave();
        }
    }

    /// The location under the mouse, when nobody has told yet what is known
    /// of its economy.
    pub fn looked_at(&self) -> Option<usize> {
        let at = self.view.as_ref()?.hovered?;
        let told = self.told.as_ref().is_some_and(|(i, _)| *i == at);
        (!told).then_some(at)
    }

    /// Tells it; `None`: nothing is known.
    pub fn tell_outpost(&mut self, location: usize, outpost: Option<OutpostModel>) {
        self.told = Some((location, outpost));
        // A box without it is made anew.
        self.hide_overlay();
    }

    fn clear(&mut self) {
        self.ui.clear();
        self.built = None;
        self.overlay = None;
        self.custom.clear();
        self.revision = None;
        self.tip = None;
    }

    /// The party moved between two locations: the camera follows when the
    /// map is shown next.
    pub fn follow(&mut self, moves: impl IntoIterator<Item = (usize, usize)>) {
        self.moves.extend(moves);
    }

    /// What outlives the screen.
    pub fn state(&self) -> MapState {
        MapState {
            camera: self
                .view
                .as_ref()
                .map(|v| (v.offset, v.zoom, v.target, v.indicator.unwrap_or_default())),
            news: self.news.clone(),
            mission_icons: self.mission_icons.clone(),
            radiation: self.radiation_shown,
        }
    }

    /// Continues from an earlier screen's state.
    pub fn set_state(&mut self, state: MapState) {
        self.view = state.camera.map(|(offset, zoom, target, indicator)| {
            let mut v = View::new([-offset[0], -offset[1]]);
            (v.zoom, v.target, v.indicator) = (zoom, target, Some(indicator));
            v
        });
        self.news = state.news;
        self.mission_icons = state.mission_icons;
        self.radiation_shown = state.radiation;
    }

    /// Asks a yes/no question; "yes" gives [`MapAction::Confirmed`].
    pub fn ask(&mut self, id: u32, header: &str, text: &str, [yes, no]: [String; 2]) {
        self.show(Question {
            header: header.to_owned(),
            text: text.to_owned(),
            answers: vec![Answer::new(yes, Some(id)), Answer::new(no, None)],
        });
    }

    /// Tells the player something; the box has one button.
    pub fn tell(&mut self, header: &str, text: &str, ok: String) {
        self.show(Question {
            header: header.to_owned(),
            text: text.to_owned(),
            answers: vec![Answer::new(ok, None)],
        });
    }

    /// Asks which of two things to do; each gives its
    /// [`MapAction::Confirmed`]. A disabled one cannot be chosen.
    pub fn choose(&mut self, text: &str, answers: [(u32, String, bool); 2]) {
        self.show(Question {
            header: String::new(),
            text: text.to_owned(),
            answers: answers
                .into_iter()
                .map(|(id, label, enabled)| Answer {
                    enabled,
                    ..Answer::new(label, Some(id))
                })
                .collect(),
        });
    }

    /// An open box with an answer that confirms `id`.
    pub fn asks(&self, id: u32) -> bool {
        self.question
            .as_ref()
            .is_some_and(|(q, _)| q.answers.iter().any(|a| a.confirms == Some(id)))
    }

    /// Takes a question back that no longer makes sense.
    pub fn withdraw(&mut self, id: u32) {
        if self.asks(id)
            && let Some((_, b)) = self.question.take()
        {
            b.close(&mut self.ui);
        }
    }

    fn show(&mut self, q: Question) {
        self.hide_overlay();
        if let Some((_, old)) = self.question.take() {
            old.close(&mut self.ui);
        }
        let labels: Vec<String> = q.answers.iter().map(|a| a.label.clone()).collect();
        let b = MessageBox::build(&mut self.ui, &q.header, &q.text, &labels, None);
        for (i, a) in q.answers.iter().enumerate() {
            b.set_button_enabled(&mut self.ui, i, a.enabled);
        }
        self.question = Some((q, b));
    }

    /// A message box is open.
    pub fn asking(&self) -> bool {
        self.question.is_some()
    }

    /// Follows the pointer, also while the screen is closed, so that it
    /// opens with the cursor in place.
    pub fn track_pointer(&mut self, ev: &InputEvent) {
        if matches!(ev, InputEvent::PointerMoved(_) | InputEvent::PointerLeft) {
            self.ui.input(ev);
        }
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        self.track_pointer(ev);
        match ev {
            InputEvent::Resized(w, h) if *w > 0 && *h > 0 && self.ui.screen() != (*w, *h) => {
                self.ui.resize((*w, *h));
                self.resized = true;
            }
            InputEvent::Focused(false) => {
                self.held.middle = false;
                self.held.keys = [false; 4];
                self.held.alt = [false; 2];
            }
            // Releases count whenever they come.
            InputEvent::Button {
                button: MouseButton::Middle,
                pressed: false,
            } => self.held.middle = false,
            InputEvent::Key {
                code: Some(code),
                pressed: false,
                ..
            } => self.key(code, false),
            _ => {}
        }
        if !self.blocks_input()
            || matches!(ev, InputEvent::PointerMoved(_) | InputEvent::PointerLeft)
        {
            return;
        }
        match ev {
            InputEvent::Button {
                button: MouseButton::Middle,
                pressed: true,
            } => self.held.middle = true,
            InputEvent::Wheel(lines) => self.held.wheel += lines,
            InputEvent::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } => self.escape = true,
            InputEvent::Key {
                code: Some(code),
                pressed: true,
                ..
            } => self.key(code, true),
            _ => {}
        }
        self.ui.input(ev);
    }

    fn key(&mut self, code: &str, down: bool) {
        for (held, name) in self.held.keys.iter_mut().zip(&self.bindings) {
            if name.eq_ignore_ascii_case(code) {
                *held = down;
            }
        }
        for (held, name) in self.held.alt.iter_mut().zip(["LeftAlt", "RightAlt"]) {
            if name.eq_ignore_ascii_case(code) {
                *held = down;
            }
        }
    }

    // ---- building --------------------------------------------------------

    /// Builds the tab's frames (§2).
    fn build(&mut self, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        ui.clear();
        self.overlay = None;
        self.custom.clear();
        let g = ui.scale().scale;
        let canvas = ui.canvas();
        let full = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
        let root = ui.frame(
            Some(canvas),
            Layout::rel(full, 1.0).anchor(Anchor::Center),
            StyleRef::Named("InnerGlow"),
        );
        ui.set_color(root, Color::BLACK);
        let tab = ui.frame(
            Some(root),
            Layout::rel(0.9, 0.9).anchor(Anchor::Center),
            StyleRef::Default,
        );
        let size = ui.rect(tab);
        let margin = item_frame_margin(ui);
        let container = ui.frame(
            Some(tab),
            Layout::abs(size.w - margin[0], size.h - margin[1]).anchor(Anchor::Center),
            StyleRef::None,
        );
        let map_frame = ui.frame(Some(container), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_color(map_frame, Color::BLACK.mul_alpha(0.9));
        let map = ui.custom(Some(map_frame), Layout::rel(1.0, 1.0));
        ui.set_focusable(map, true);
        let strip = ui.frame(
            Some(map),
            Layout::abs(ui.rect(map).w, scale_i(40, g)).anchor(Anchor::BottomCenter),
            StyleRef::Named("ChatBox"),
        );
        let ticker = ui.custom(Some(strip), Layout::rel(0.98, 1.0).anchor(Anchor::Center));
        let header = ui.image(
            Some(strip),
            Layout::rel(0.1, 1.0).anchor(Anchor::CenterLeft),
            StyleRef::Named("GUISlopedHeaderRight"),
        );
        let title = ui.text(
            Some(header),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            &t.game("breakingnews"),
            Alignment::LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        let w = (ui.text_width(title) * 1.3) as i32;
        ui.set_limits(header, [w, 0], [i32::MAX; 2]);
        ui.set_focusable(title, false);
        let glow = ui.frame(
            Some(map_frame),
            Layout::rel(1.0, 1.0),
            StyleRef::Named("InnerGlow"),
        );
        ui.set_color(glow, Color::BLACK.mul_alpha(0.9));
        ui.set_focusable(glow, false);
        let panel_frame = ui.frame(
            Some(container),
            Layout::rel(0.35, 0.75)
                .anchor(Anchor::CenterRight)
                .offset(scale_i(10, g), 0),
            StyleRef::Default,
        );
        ui.set_color(panel_frame, Color::BLACK.mul_alpha(0.8));
        ui.set_visible(panel_frame, false);
        self.custom.push((map, Custom::Map));
        self.custom.push((ticker, Custom::Ticker));
        self.built = Some(Built {
            map,
            ticker,
            title,
            panel_frame,
            container,
            panel: None,
        });
        // An open question stays open.
        if let Some((q, _)) = self.question.take() {
            self.show(q);
        }
    }

    /// Fills the panel for the selected destination (§7.1). The list keeps
    /// its position while the destination stays.
    fn fill_panel(&mut self, model: &MapModel, scroll: Option<f32>, t: &dyn MenuTexts) {
        let Some(built) = &mut self.built else { return };
        let chosen = model
            .selected
            .and_then(|s| Some((s, model.locations.get(s)?)));
        self.ui.set_visible(built.panel_frame, chosen.is_some());
        let Some((destination, l)) = chosen else {
            return;
        };
        let c = model
            .selected_connection
            .and_then(|c| model.connections.get(c));
        let indicator = draw::rgba(self.content.look.indicator_color);
        let p = panel::build(
            &mut self.ui,
            built.panel_frame,
            l,
            c,
            &model.panel,
            indicator,
            t,
        );
        if let Some(s) = scroll {
            self.ui.set_list_scroll(p.list, s);
        }
        self.custom.extend(p.custom.iter().cloned());
        built.panel = Some((destination, p));
    }

    /// Takes a new model: rebuilds the tab, the fog and the panel.
    fn refresh(&mut self, model: &MapModel, t: &dyn MenuTexts) {
        let scroll = self
            .built
            .as_ref()
            .and_then(|b| b.panel.as_ref())
            .filter(|(to, _)| Some(*to) == model.selected)
            .map(|(_, p)| self.ui.list_scroll(p.list).0);
        self.build(t);
        let size = self
            .art
            .tile_size()
            .map(|s| s * self.content.look.tile_scale);
        self.tiles = Tiles::new(size, model, &self.reached);
        self.fill_panel(model, scroll, t);
        if let Some(old) = self.shortcuts.take()
            && model.selected.is_none()
        {
            self.open_shortcuts(model, old.chosen, t);
        }
        if let Some(r) = model.radiation {
            let shown = self.radiation_shown.unwrap_or(r.amount);
            if r.amount > shown {
                self.radiation.hidden = r.amount - shown;
                let look = self.content.look.radiation.as_ref();
                let time = look.map_or(1.0, |l| l.animation_speed.max(0.01));
                self.radiation_speed = self.radiation.hidden / time;
            }
            self.radiation_shown = Some(r.amount);
        }
        self.revision = Some(model.revision);
        self.told = None;
        self.ui.recompute();
    }

    // ---- update ----------------------------------------------------------

    /// One frame.
    pub fn update(&mut self, dt: f32, model: &MapModel, t: &dyn MenuTexts) -> MapOutput {
        let mut out = MapOutput::default();
        if !self.blocks_input() {
            self.escape = false;
            return out;
        }
        if self.open && (self.revision != Some(model.revision) || self.resized) {
            self.resized = false;
            self.refresh(model, t);
        }
        let events = self.ui.update(dt);
        let escape = std::mem::take(&mut self.escape);
        let wheel = std::mem::take(&mut self.held.wheel);
        let asked = self.answer(&events, escape, &mut out);
        if self.open && !asked {
            let secondary = events
                .iter()
                .any(|e| matches!(e, UiEvent::SecondaryClicked(_)));
            if (escape || secondary) && !self.forced {
                out.sounds = self.ui.take_sounds();
                self.close();
                out.actions.push(MapAction::Closed);
                return out;
            }
        }
        if self.open {
            self.map(dt, wheel, &events, model, t, &mut out);
            if !asked {
                self.panel_events(&events, model, &mut out);
                self.shortcut_events(&events, model, &mut out);
            }
        }
        self.held.last_mouse = self.ui.mouse_pos();
        out.sounds.extend(self.ui.take_sounds());
        out
    }

    /// The open message box. True while one was open this frame.
    fn answer(&mut self, events: &[UiEvent], escape: bool, out: &mut MapOutput) -> bool {
        let Some((q, b)) = &self.question else {
            return false;
        };
        let clicked = b.clicked(events);
        if let Some(id) = clicked.and_then(|i| q.answers.get(i)?.confirms) {
            out.actions.push(MapAction::Confirmed(id));
        }
        if (clicked.is_some() || escape)
            && let Some((_, b)) = self.question.take()
        {
            b.close(&mut self.ui);
        }
        true
    }

    /// Opens the list of the shortcuts, with a place chosen.
    fn open_shortcuts(&mut self, model: &MapModel, chosen: Option<usize>, t: &dyn MenuTexts) {
        self.close_shortcuts();
        let (Some(built), Some(ways)) = (&self.built, &model.shortcuts) else {
            return;
        };
        let here = model.current.and_then(|c| model.locations.get(c));
        let Some(here) = here else { return };
        let ui = &mut self.ui;
        let frame = ui.frame(
            Some(built.container),
            Shortcuts::layout(),
            StyleRef::Default,
        );
        ui.set_color(frame, Color::BLACK);
        ui.recompute();
        let mut s = Shortcuts::build(ui, frame, &here.name, ways, t);
        ui.recompute();
        if let Some(to) = chosen {
            s.choose(ui, to);
        }
        self.custom.extend(s.custom.iter().cloned());
        self.shortcuts = Some(s);
    }

    fn close_shortcuts(&mut self) {
        if let Some(s) = self.shortcuts.take() {
            self.custom.retain(|c| !s.custom.contains(c));
            self.ui.remove(s.frame);
        }
    }

    /// The list of the shortcuts.
    fn shortcut_events(&mut self, events: &[UiEvent], model: &MapModel, out: &mut MapOutput) {
        if model.selected.is_some() || model.shortcuts.is_none() {
            // The panel of a destination takes its place.
            self.close_shortcuts();
        }
        let Some(s) = &mut self.shortcuts else { return };
        match s.update(&mut self.ui, events) {
            Some(Deed::Chosen(to)) => self.look_at(model, to),
            Some(Deed::Taken(to)) => out.actions.push(MapAction::Shortcut(to)),
            Some(Deed::Closed) => self.close_shortcuts(),
            None => {}
        }
    }

    fn look_at(&mut self, model: &MapModel, location: usize) {
        let limits = self.content.look.zoom;
        let g = self.ui.scale().scale;
        if let (Some(v), Some(l)) = (&mut self.view, model.locations.get(location)) {
            v.look_at(l.position, limits, g);
        }
    }

    fn panel_events(&mut self, events: &[UiEvent], model: &MapModel, out: &mut MapOutput) {
        let Some((_, p)) = self.built.as_ref().and_then(|b| b.panel.as_ref()) else {
            return;
        };
        out.actions.extend(p.actions(&mut self.ui, events));
        self.ui.set_enabled(p.start, model.can_start);
        p.show_limit(&mut self.ui, model.panel.full, model.panel.playing);
    }

    /// The map area (§3.3).
    fn map(
        &mut self,
        dt: f32,
        wheel: f32,
        events: &[UiEvent],
        model: &MapModel,
        t: &dyn MenuTexts,
        out: &mut MapOutput,
    ) {
        let Some(built) = &self.built else { return };
        let (map, ticker) = (built.map, built.ticker);
        let area = self.ui.rect(map);
        let position = |i: usize| model.locations.get(i).map(|l| l.position);
        let Some(displayed) = model.displayed else {
            return;
        };
        let Some(here) = position(displayed) else {
            return;
        };
        if model.selected == Some(displayed) {
            out.actions.push(MapAction::Select(None));
        }
        self.update_news(dt, self.ui.rect(ticker).w as f32, t);
        if !model.locations[displayed].discovered && !self.reached.contains(&displayed) {
            self.reached.push(displayed);
            out.actions.push(MapAction::Discover(displayed));
        }
        self.update_radiation(dt);
        self.update_mission_icons(dt, model);
        let look = &self.content.look;
        let input = ViewInput {
            dt,
            limits: look.zoom,
            gui_scale: self.ui.scale().scale,
            indicator: indicator(model, displayed, here),
            selected: model.selected_connection.is_some(),
            boxes: self.question.is_some(),
        };
        let view = self
            .view
            .get_or_insert_with(|| View::new(model.current.and_then(position).unwrap_or(here)));
        for (a, b) in self.moves.drain(..) {
            if let (Some(a), Some(b)) = (position(a), position(b)) {
                view.follow(a, b);
            }
        }
        if !view.advance(&input) {
            view.leave();
            self.hide_overlay();
            return;
        }
        let mouse_on = self.ui.mouse_on();
        self.hover(
            (area, displayed),
            model,
            mouse_on.is_none_or(|m| m == map),
            events,
            dt,
            t,
        );
        let mouse = self.ui.mouse_pos();
        let on_map = mouse_on == Some(map);
        let Some(view) = &mut self.view else { return };
        let dragging = self.held.middle || (view.hovered.is_none() && self.ui.primary_held());
        let axis = |a: bool, b: bool| f32::from(u8::from(b)) - f32::from(u8::from(a));
        let [left, right, up, down] = self.held.keys;
        let boxes = input.boxes;
        view.pan(
            &input,
            Pan {
                keys: if boxes {
                    [0.0; 2]
                } else {
                    [axis(left, right), axis(up, down)]
                },
                wheel: if on_map { wheel } else { 0.0 },
                drag: if on_map && dragging {
                    [0, 1].map(|k| mouse[k] - self.held.last_mouse[k])
                } else {
                    [0.0; 2]
                },
            },
        );
        let clicked = events
            .iter()
            .any(|e| matches!(e, UiEvent::MouseClicked { on, .. } if *on == Some(map)));
        if let Some(i) = self.on_shortcut.filter(|_| clicked && on_map) {
            // Its own mark opens the list, another one chooses that place.
            let other = Some(i).filter(|i| model.current != Some(*i));
            out.actions.push(MapAction::Select(None));
            self.open_shortcuts(model, other, t);
            self.look_at(model, i);
            return;
        }
        if model.teleport && clicked && on_map {
            let double = |e: &UiEvent| matches!(e, UiEvent::MouseClicked { double: true, .. });
            match view.hovered {
                Some(to) if events.iter().any(double) => {
                    let load = self.held.alt.contains(&true);
                    out.actions.push(MapAction::Teleport { to, load });
                    return;
                }
                Some(_) => {}
                None => out.actions.push(MapAction::Select(None)),
            }
        }
        if let Some(to) = view.hovered.filter(|_| clicked && on_map)
            && to != displayed
            && model.selected != Some(to)
            && let Some(c) = model
                .connections
                .iter()
                .find(|c| c.ends.contains(&to) && c.ends.contains(&displayed))
        {
            if c.locked {
                self.show(Question {
                    header: String::new(),
                    text: t.game("LockedPathTooltip"),
                    answers: vec![Answer::new(t.game("OK"), None)],
                });
            } else {
                view.sweep = 0.0;
                out.actions.push(MapAction::Select(Some(to)));
            }
        }
    }

    /// The location under the mouse and its information (§6.1).
    fn hover(
        &mut self,
        (area, displayed): (Rect, usize),
        model: &MapModel,
        on_map: bool,
        events: &[UiEvent],
        dt: f32,
        t: &dyn MenuTexts,
    ) {
        let mouse = self.ui.mouse_pos();
        let Some(view) = &mut self.view else { return };
        if let Some(h) = view.hovered.filter(|_| view.hover_time > HOVER_DELAY)
            && let Some(l) = model.locations.get(h)
        {
            if self.overlay.as_ref().is_none_or(|o| o.location != h) {
                if let Some(old) = self.overlay.take() {
                    self.custom.retain(|c| !old.custom.contains(c));
                    self.ui.remove(old.canvas);
                }
                let told = self.told.as_ref().filter(|(i, _)| *i == h);
                let outpost = told.and_then(|(_, o)| o.as_ref());
                let o = Overlay::build(&mut self.ui, h, l, outpost, t);
                self.custom.extend(o.custom.iter().cloned());
                self.overlay = Some(o);
            }
            if let Some(o) = &mut self.overlay {
                let (new, gone) = o.clicked(&mut self.ui, events, t);
                self.custom.retain(|c| !gone.contains(c));
                self.custom.extend(new);
                o.place(&mut self.ui, view.screen(area, l.position), area);
            }
        }
        // The box stays while the mouse is on it or on its location.
        let keep = self.overlay.as_ref().is_some_and(|o| {
            let on_box = o.under_mouse(&self.ui);
            let near = model.locations.get(o.location).is_some_and(|l| {
                let p = view.screen(area, l.position);
                let half = self.content.look.icon_size / 2.0;
                let r = self.ui.rect(o.frame).to_f32();
                let (x0, y0) = (r[0].min(p[0] - half), r[1].min(p[1] - half));
                let x1 = (r[0] + r[2]).max(p[0] + half);
                let y1 = (r[1] + r[3]).max(p[1] + half);
                (x0..x1).contains(&mouse[0]) && (y0..y1).contains(&mouse[1])
            });
            on_box || (near && view.hovered == Some(o.location))
        });
        if !keep {
            view.hovered = None;
        }
        let inside = self.ui.pointer().is_some();
        let mut found = false;
        let on_mark = self.on_bubble || self.on_shortcut.is_some();
        if on_map && inside && !on_mark && self.question.is_none() {
            let icon = self.content.look.icon_size;
            let near = |i: usize| {
                model
                    .connections
                    .iter()
                    .any(|c| c.ends.contains(&i) && c.ends.contains(&displayed))
            };
            let targets: Vec<Target> = model
                .locations
                .iter()
                .enumerate()
                .filter(|(i, _)| !self.tiles.in_fog(*i) || near(*i))
                .map(|(location, l)| Target {
                    location,
                    position: l.position,
                    size: icon * if location == displayed { 1.2 } else { 1.0 },
                })
                .collect();
            found = view.hover(area, mouse, &targets, dt);
        }
        if (!found && self.overlay.is_none()) || (on_mark && view.hover_time <= HOVER_DELAY) {
            view.leave();
        }
        if view.hovered.is_none() {
            view.hover_time = 0.0;
            self.hide_overlay();
        }
    }

    fn hide_overlay(&mut self) {
        if let Some(o) = self.overlay.take() {
            self.custom.retain(|c| !o.custom.contains(c));
            self.ui.remove(o.canvas);
        }
    }

    fn update_news(&mut self, dt: f32, width: f32, t: &dyn MenuTexts) {
        let key = |k: usize| format!("randomnews{k}");
        let count = *self
            .random_news
            .get_or_insert_with(|| (1..).find(|k| t.game_opt(&key(*k)).is_none()).unwrap_or(1));
        let gap = scale_i(60, self.ui.scale().scale) as f32;
        let ui = &mut self.ui;
        ticker::update(
            &mut self.news,
            dt,
            width,
            gap,
            &mut |s| news_width(ui, s),
            &mut || t.game_opt(&key(fastrand::usize(..count))),
        );
    }

    fn update_radiation(&mut self, dt: f32) {
        if let Some(l) = &self.content.look.radiation {
            // One more than the sheet's frames, as the original counts.
            let frames = self
                .ui
                .resources()
                .styles
                .sprite_sheet("RadiationAnimSpriteSheet")
                .map_or(17, |s| s.columns * s.rows + 1) as f32;
            self.radiation.frame =
                (self.radiation.frame + l.border_animation_speed * dt).rem_euclid(frames);
        }
        self.radiation.hidden = (self.radiation.hidden - self.radiation_speed * dt).max(0.0);
    }

    /// Missions with a time limit creep towards their destination (§5.6).
    fn update_mission_icons(&mut self, dt: f32, model: &MapModel) {
        let mut icons = Vec::new();
        for m in model.connections.iter().flat_map(|c| &c.missions) {
            let Some(to) = m.moves_to else { continue };
            let known = self
                .mission_icons
                .iter()
                .find(|(id, l, _)| *id == m.mission && *l == m.locations)
                .map(|(_, _, u)| *u);
            // The icon of an ended mission goes when it has arrived.
            if m.ended && known.is_none_or(|u| u >= to) {
                continue;
            }
            let at = known.map_or(0.0, |u| (u + 0.1 * dt).min(to));
            icons.push((m.mission.clone(), m.locations, at));
        }
        self.mission_icons = icons;
    }

    // ---- drawing ---------------------------------------------------------

    /// Draws the map, or a message box alone, without the cursor.
    pub fn draw(&mut self, list: &mut UiDrawList, model: &MapModel, t: &dyn MenuTexts) {
        if !self.blocks_input() {
            return;
        }
        let area = self.built.as_ref().map(|b| self.ui.rect(b.map));
        if let (Some(v), Some(area)) = (&mut self.view, area) {
            v.prepare(area, model.size);
        }
        let mouse = self.ui.pointer().filter(|_| {
            self.question.is_none()
                && self
                    .built
                    .as_ref()
                    .is_some_and(|b| self.ui.mouse_on().is_none_or(|m| m == b.map))
        });
        let panel = self
            .built
            .as_ref()
            .filter(|b| self.ui.is_visible(b.panel_frame))
            .map(|b| self.ui.rect(b.panel_frame).x);
        let in_news = self.locations_in_news();
        let shortcuts = self.shortcuts.as_ref().map(|s| s.looked_at(&self.ui));
        let Self {
            ui,
            custom,
            content,
            art,
            view,
            tiles,
            radiation,
            mission_icons,
            news,
            ..
        } = self;
        let mut drawn = Drawn::default();
        ui.draw_layers(list, &mut |ui, id, list| {
            let r = ui.rect(id);
            let Some((_, what)) = custom.iter().find(|(c, _)| *c == id) else {
                return;
            };
            match what {
                Custom::Map => {
                    let Some(view) = view else { return };
                    if r.is_empty() || model.locations.is_empty() {
                        return;
                    }
                    let scene = Scene {
                        area: r,
                        look: &content.look,
                        art,
                        model,
                        tiles,
                        view,
                        radiation: *radiation,
                        icons: mission_icons,
                        in_news: &in_news,
                        mouse: mouse.filter(|m| r.contains(*m)),
                        panel,
                        shortcuts,
                        texts: t,
                    };
                    drawn = draw::draw(ui, list, &scene);
                }
                Custom::Ticker => draw_news(ui, list, r, news),
                Custom::Cover(icon, color) => {
                    let [_, _, w, h] = icon.source;
                    let s = (r.w as f32 / w.max(1.0)).max(r.h as f32 / h.max(1.0));
                    let c = r.center().map(|v| v as f32);
                    list.clip(Some(r.to_f32()));
                    art::sprite(list, icon, c, [0.5; 2], [s; 2], 0.0, *color);
                }
                Custom::Icon(icon, color) => overlay::draw_icon(list, icon, r, *color),
                Custom::Reputation { n, min, max } => draw_bar(ui, list, r, *n, *min, *max),
            }
        });
        self.on_bubble = drawn.on_bubble;
        self.on_shortcut = drawn.on_shortcut;
        self.tip = drawn.tip.filter(|_| self.overlay.is_none());
        if let Some(tip) = &self.tip {
            self.ui.draw_tooltip_at(
                list,
                tip.target,
                &tip.text,
                crate::ui::TooltipPlacement::BelowCenter,
            );
        }
        self.ui.draw_tooltip_layer(list);
    }

    /// Draws the mouse cursor while the screen has the mouse: after
    /// everything that may lie above the map.
    pub fn draw_cursor(&mut self, list: &mut UiDrawList) {
        if let Some(at) = self.ui.pointer().filter(|_| self.blocks_input()) {
            let kind = self.ui.cursor_kind();
            self.ui.draw_cursor_at(list, at, kind);
        }
    }

    /// Texts and icons that stick out of their component or run into each
    /// other (`AGENTS.md` §5): the layout tests expect none.
    pub fn layout_problems(&self) -> Vec<String> {
        let ui = &self.ui;
        let mut out = Vec::new();
        let mut check = |what: &str, id: NodeId, parent: NodeId| {
            let (r, p) = (ui.rect(id), ui.rect(parent));
            let w = ui.text_width(id);
            // Wrapped lines end with their space, which nobody sees.
            let room = if ui.text_line_count(id) > 1 {
                p.right() - r.x
            } else {
                r.w
            };
            if w > room as f32 + 1.0 {
                out.push(format!("{what}: {w} px of text in {r:?}"));
            }
            let inside = r.x >= p.x - 1
                && r.y >= p.y - 1
                && r.right() <= p.right() + 1
                && r.bottom() <= p.bottom() + 1;
            if !inside {
                out.push(format!("{what}: {r:?} outside {p:?}"));
            }
        };
        if let Some(b) = &self.built
            && let Some(header) = ui.node_parent(b.title)
        {
            check("news title", b.title, header);
        }
        if let Some((_, p)) = self.built.as_ref().and_then(|b| b.panel.as_ref()) {
            for (id, parent) in &p.texts {
                check("panel", *id, *parent);
            }
            check("start button", p.start, p.start);
            for r in &p.rows {
                for id in r.texts.iter().chain(&r.tick).chain(&r.skulls) {
                    check("mission", *id, r.frame);
                }
            }
        }
        for (id, parent) in self.shortcuts.iter().flat_map(|s| &s.texts) {
            check("shortcuts", *id, *parent);
        }
        if let Some(o) = &self.overlay {
            let screen = ui.screen();
            let r = ui.rect(o.frame);
            for id in &o.texts {
                check("location box", *id, o.frame);
            }
            if r.x < 0 || r.y < 0 || r.right() > screen.0 as i32 || r.bottom() > screen.1 as i32 {
                out.push(format!("location box: {r:?} on a screen of {screen:?}"));
            }
        }
        if let Some((_, b)) = &self.question {
            let problems = b.layout_problems(ui);
            out.extend(problems.into_iter().map(|p| format!("question: {p}")));
        }
        // Stacked texts must not cover each other.
        let rows = self
            .built
            .as_ref()
            .and_then(|b| b.panel.as_ref())
            .map(|(_, p)| {
                let level = std::iter::once(&p.level_rows);
                p.rows
                    .iter()
                    .map(|r| &r.texts)
                    .chain(level)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for texts in rows {
            for w in texts.windows(2) {
                let (a, b) = (ui.rect(w[0]), ui.rect(w[1]));
                // An icon and its text share a row.
                if a.bottom() > b.y && a.right() > b.x {
                    out.push(format!(
                        "texts overlap: {:?} {:?}",
                        ui.rect(w[0]),
                        ui.rect(w[1])
                    ));
                }
            }
        }
        out
    }

    /// The mark of a location's shortcut on the screen (tests).
    pub fn shortcut_on_screen(&self, model: &MapModel, location: usize) -> Option<[f32; 2]> {
        let at = self.location_on_screen(model, location)?;
        let z = self.view.as_ref()?.zoom;
        Some(at.map(|v| v + 20.0 * z))
    }

    /// The open list of the shortcuts: the row of a place, the button to go
    /// and the one to leave (tests).
    pub fn shortcut_list(&self, to: usize) -> Option<[Option<Rect>; 3]> {
        let s = self.shortcuts.as_ref()?;
        Some(s.places(to).map(|id| id.map(|id| self.ui.rect(id))))
    }

    /// Screen position of a location (tests).
    pub fn location_on_screen(&self, model: &MapModel, location: usize) -> Option<[f32; 2]> {
        let area = self.ui.rect(self.built.as_ref()?.map);
        let l = model.locations.get(location)?;
        Some(self.view.as_ref()?.screen(area, l.position))
    }

    /// Centre of the Start button (tests).
    pub fn start_button(&self) -> Option<[i32; 2]> {
        let (_, p) = self.built.as_ref()?.panel.as_ref()?;
        Some(self.ui.rect(p.start).center())
    }

    /// Centres of the tick boxes by mission ([`MissionRow::id`]) (tests).
    pub fn tick_boxes(&self) -> Vec<((usize, usize), [i32; 2])> {
        let panel = self.built.as_ref().and_then(|b| b.panel.as_ref());
        let rows = panel.map_or(&[][..], |(_, p)| &p.rows);
        rows.iter()
            .filter_map(|r| Some((r.id?, self.ui.rect(r.tick?).center())))
            .collect()
    }

    /// Centre of the open question's first button (tests).
    pub fn first_answer(&self) -> Option<[i32; 2]> {
        self.answer_button(0)
    }

    /// Centre of a button of the open question (tests).
    pub fn answer_button(&self, index: usize) -> Option<[i32; 2]> {
        let (_, b) = self.question.as_ref()?;
        b.buttons().get(index).map(|b| self.ui.rect(*b).center())
    }

    /// Header and text of the open question (tests).
    pub fn question_text(&self) -> Option<(&str, &str)> {
        let (q, _) = self.question.as_ref()?;
        Some((&q.header, &q.text))
    }

    /// The location box is shown for this location (tests).
    pub fn information(&self) -> Option<usize> {
        self.overlay.as_ref().map(|o| o.location)
    }

    /// The button of the log in that box, the open log, and texts that do
    /// not fit (tests).
    pub fn information_parts(&self) -> (Option<Rect>, Option<Rect>, Vec<String>) {
        let Some(o) = &self.overlay else {
            return (None, None, Vec::new());
        };
        let (button, log) = o.log();
        let place = |id: Option<NodeId>| id.map(|id| self.ui.rect(id));
        (place(button), place(log), self.ui.text_problems())
    }

    /// Locations a visible news text is about (§5.7 "News pulse").
    fn locations_in_news(&mut self) -> Vec<usize> {
        let Some(b) = &self.built else {
            return Vec::new();
        };
        let ticker = self.ui.rect(b.ticker).w as f32;
        let ui = &mut self.ui;
        self.news
            .iter()
            .filter_map(|n| {
                let l = n.location?;
                n.visible(news_width(ui, &n.text), ticker).then_some(l)
            })
            .collect()
    }
}

/// Where the party's marker belongs (§3.3 step 4): above its location, or
/// a bit along the connection it travels.
fn indicator(model: &MapModel, displayed: usize, here: [f32; 2]) -> [f32; 2] {
    let ends = model.level.and_then(|[a, b]| {
        Some((
            a,
            model.locations.get(a)?.position,
            model.locations.get(b)?.position,
        ))
    });
    let Some((start, a, b)) = ends else {
        return [here[0], here[1] + 35.0];
    };
    let along = (view::dist(a, b) * 0.2).min(100.0);
    let d = view::dir(a, b);
    if displayed == start {
        [a[0] + d[0] * along, a[1] + d[1] * along]
    } else {
        [b[0] - d[0] * along, b[1] - d[1] * along]
    }
}

fn news_width(ui: &mut Ui, text: &str) -> f32 {
    paint::measure(ui, "SubHeadingFont", &parse_rich(text).0)[0]
}

fn draw_news(ui: &mut Ui, list: &mut UiDrawList, r: Rect, news: &[News]) {
    let Some(font) = paint::font(ui, "SubHeadingFont") else {
        return;
    };
    list.clip(Some(r.to_f32()));
    for n in news {
        let Some(offset) = n.offset else { continue };
        let x = r.right() as f32 + offset;
        let (plain, ranges) = parse_rich(&n.text);
        let [w, h] = paint::measure(ui, "SubHeadingFont", &plain);
        if x > r.right() as f32 || x + w < r.x as f32 {
            continue;
        }
        let colors = ui.rich_text_colors(&plain, &ranges, &plain, Color::WHITE);
        list.cmds.push(DrawCmd::Text {
            font: Arc::clone(&font),
            text: plain,
            origin: [x, (r.center()[1] as f32 - h / 2.0).trunc()],
            color: Color::WHITE.to_f32(),
            scale: 1.0,
            align: abyssal_font::LineAlign::Left,
            colors,
        });
    }
}
