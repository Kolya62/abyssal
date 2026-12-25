// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a player of a multiplayer campaign sees whose character has died: the question what to do now
//! with its panels, and the controls at the top left that stay. What there is to choose is the
//! client's business.
//!
//! Rules: docs/specs/net-campaign.md §14.5.

mod corner;
mod panels;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use abyssal_core::collections::HashMap;

use crate::color::Color;
use crate::draw::{TextureKey, UiDrawList};
use crate::hud::character::paint;
use crate::input::InputEvent;
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::crew_hiring::Person;
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::{LobbyContent, MyCharacter};
use crate::screens::new_game::{CrewArt, HeadPainter};
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

pub use corner::ChoiceView;
use corner::Corner;
use panels::{BotsPanel, Panel, SkillsPanel};

// Matches original behaviour: places, sizes and times.
/// The frame: its share of the screen.
const FRAME: f32 = 0.3;
/// The part of it that is filled, and the space between two parts.
const INSIDE: f32 = 0.8;
const SPACING: f32 = 0.05;
/// Seconds until the background is there, and a part.
const BACKGROUND_FADE: f32 = 5.0;
const FADE: f32 = 1.0;
/// Seconds in which the foreground shrinks to this scale and grows again.
const PULSE: (f32, f32) = (25.0, 0.8);
/// How far the foreground sticks out below the screen.
const SUNK: f32 = 20.0;
/// Tells its portraits from other screens'.
const PORTRAITS: u8 = 9;

/// A skill of the dead character.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkillLoss {
    /// Its name.
    pub name: String,
    /// What it is good for.
    pub tip: Option<String>,
    /// What is left, and the change: after dying, and after coming back at once.
    pub left: [(i32, i32); 2],
}

/// The question.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeathQuestion {
    /// How they have died.
    pub cause: Option<String>,
    /// Nobody comes back from death here.
    pub permanent: bool,
    /// Not even as somebody else.
    pub ironman: bool,
    /// How much of what was learned is lost (percent).
    pub lost: i32,
    /// Players may come back during the round.
    pub may_return: bool,
    /// They may go on as a bot of the crew.
    pub may_be_bot: bool,
    /// Somebody can be hired here.
    pub hiring: bool,
    /// The skills, highest first.
    pub skills: Vec<SkillLoss>,
}

/// What the client knows in a frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeathView {
    /// The bots one can go on as.
    pub bots: Arc<Vec<Person>>,
    /// The line about the end of the round, while it is about to end.
    pub ends: Option<String>,
    /// The controls at the top left, while they are needed.
    pub choice: Option<ChoiceView>,
}

/// What the player has done.
#[derive(Debug, Clone, PartialEq)]
pub enum DeathAction {
    /// To wait for the next round (or only to watch).
    Wait,
    /// To come back in this round.
    Return,
    /// To look for somebody at the personnel manager's.
    Hire,
    /// To go on as this bot ([`Person::id`]).
    GoOnAs(usize),
    /// To go on as a new character.
    NewCharacter(Box<MyCharacter>),
}

#[derive(Debug)]
struct Open {
    question: DeathQuestion,
    age: f32,
    frame: NodeId,
    /// When a part begins to appear.
    parts: Vec<(NodeId, f32)>,
    ends: NodeId,
    wait: NodeId,
    /// Come back or go on as a bot.
    second: Option<NodeId>,
    hire: Option<NodeId>,
    skills: Option<NodeId>,
    new: Option<NodeId>,
    panel: Option<Panel>,
}

/// The question and the controls.
pub struct DeathHud {
    ui: Ui,
    heads: HeadPainter,
    pictures: HashMap<NodeId, panels::Picture>,
    open: Option<Open>,
    corner: Corner,
    /// The bots to choose from, opened from the corner.
    list: Option<BotsPanel>,
}

impl std::fmt::Debug for DeathHud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeathHud")
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

fn red(text: &str) -> String {
    format!("\u{2016}color:gui.Red\u{2016}{text}\u{2016}end\u{2016}")
}

/// How much of something is there that begins to appear at `from`.
fn faded_in(age: f32, from: f32, duration: f32) -> f32 {
    ((age - from) / duration).clamp(0.0, 1.0)
}

impl DeathHud {
    /// Without anything to see; `art` draws the portraits.
    pub fn new(
        res: UiResources,
        size: (u32, u32),
        art: Option<Arc<CrewArt>>,
    ) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(res, size)?,
            heads: HeadPainter::new(art, PORTRAITS),
            pictures: HashMap::default(),
            open: None,
            corner: Corner::default(),
            list: None,
        })
    }

    /// The question is on the screen.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Something of it has the mouse and the keyboard: the question or the list of bots.
    #[must_use]
    pub fn captures(&self) -> bool {
        self.open.is_some() || self.list.is_some()
    }

    /// Asks.
    pub fn ask(&mut self, question: DeathQuestion, t: &dyn MenuTexts) {
        self.close();
        self.build(question, 0.0, t);
    }

    /// Takes the question and everything it opened away.
    pub fn close(&mut self) {
        if let Some(mut open) = self.open.take() {
            if let Some(panel) = open.panel.take() {
                panel.close(&mut self.ui);
            }
            self.ui.remove(open.frame);
            self.ui.remove(open.ends);
        }
        if let Some(list) = self.list.take() {
            list.close(&mut self.ui);
        }
        self.pictures.clear();
    }

    /// The pointer is over one of its parts.
    #[must_use]
    pub fn mouse_on(&self) -> bool {
        self.captures() || self.corner.mouse_on(&self.ui)
    }

    /// Somebody types into it.
    #[must_use]
    pub fn has_text_focus(&self) -> bool {
        self.ui.keyboard_focus().is_some()
    }

    /// A window event. Returns whether it stops here.
    pub fn event(&mut self, ev: &InputEvent, t: &dyn MenuTexts) -> bool {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
        {
            let open = self.open.take().map(|o| (o.question, o.age));
            self.list = None;
            self.pictures.clear();
            self.corner = Corner::default();
            self.ui.clear();
            self.ui.resize((*w, *h));
            if let Some((question, age)) = open {
                self.build(question, age, t);
            }
        }
        let over = self.mouse_on();
        self.ui.input(ev);
        match ev {
            InputEvent::Button { pressed: true, .. } => over,
            InputEvent::Wheel(_) => self.captures(),
            InputEvent::Text(_) | InputEvent::Key { pressed: true, .. } => self.has_text_focus(),
            _ => false,
        }
    }

    /// Escape: closes the last thing that was opened from the question; false when there is none.
    pub fn escape(&mut self) -> bool {
        if let Some(list) = self.list.take() {
            list.close(&mut self.ui);
            return true;
        }
        let Some(open) = &mut self.open else {
            return false;
        };
        let Some(mut panel) = open.panel.take() else {
            return false;
        };
        if panel.escape(&mut self.ui) {
            open.panel = Some(panel);
        } else {
            panel.close(&mut self.ui);
        }
        true
    }

    fn build(&mut self, question: DeathQuestion, age: f32, t: &dyn MenuTexts) {
        let q = &question;
        let ui = &mut self.ui;
        let (sw, sh) = ui.screen();
        let [w, least] = [sw, sh].map(|v| (v as f32 * FRAME) as i32);
        let ends = ui.text(
            None,
            Layout::abs(sw as i32 / 2, sh as i32 / 10)
                .anchor(Anchor::TopCenter)
                .offset(0, sh as i32 / 5),
            "",
            Alignment::TOP_CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(ends, Some("LargeFont"), true, None);
        ui.set_focusable(ends, false);
        let frame = ui.frame(
            None,
            Layout::abs(w, least).anchor(Anchor::Center),
            StyleRef::Default,
        );
        let inner = [w, least].map(|v| scale_i(v, INSIDE));
        let column = ui.group(
            Some(frame),
            Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let gap = scale_i(inner[1], SPACING);
        ui.set_group(column, gap, 0.0, false);
        let mut parts = vec![(frame, 0.0)];
        let mut height = 0;
        let mut words = |ui: &mut Ui, from: f32, text: &str, large: bool| {
            let align = if large {
                Alignment::CENTER
            } else {
                Alignment::TOP_LEFT
            };
            let id = ui.text(
                Some(column),
                Layout::rel(1.0, 0.0),
                text,
                align,
                StyleRef::Default,
            );
            ui.set_text_options(id, large.then_some("LargeFont"), true, None);
            ui.fit_text_height(id);
            ui.set_fixed_size(id, true);
            ui.set_focusable(id, false);
            parts.push((id, from));
            ui.recompute();
            height += ui.rect(id).h + gap;
        };
        words(ui, 0.0, &t.game("deathprompt.header"), true);
        if let Some(cause) = &q.cause {
            words(ui, 2.0, cause, false);
        }
        if q.permanent {
            let key = if q.ironman {
                "deathprompt.ironmanexplanation"
            } else {
                "deathprompt.takeoverbotexplanation"
            };
            let gone = t.game("deathprompt.permadeathnotification");
            words(ui, 3.0, &format!("{gone}\n{}", t.game(key)), false);
        } else if q.lost > 0 {
            let lost = t.game("respawnskillpenalty");
            let lost = lost.replace("[percentage]", &red(&q.lost.to_string()));
            words(ui, 3.0, &lost, false);
        }

        // What to do now.
        let button_h = ui
            .style_height("GUIButton")
            .unwrap_or(35)
            .max(scale_i(inner[1], 0.15));
        let row = ui.frame(
            Some(column),
            Layout::abs(inner[0], button_h),
            StyleRef::None,
        );
        ui.set_fixed_size(row, true);
        ui.set_focusable(row, false);
        height += button_h;
        let mut button = |ui: &mut Ui, key: &str, share: f32, anchor: Anchor| {
            let id = ui.button(
                Some(row),
                Layout::rel(share, 1.0).anchor(anchor),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(id, true, false);
            parts.push((id, 4.0));
            id
        };
        let half = (1.0 - SPACING) / 2.0;
        let (wait, second) = if q.ironman {
            (button(ui, "spectatebutton", 0.5, Anchor::Center), None)
        } else {
            let wait = button(ui, "respawnquestionpromptwait", half, Anchor::CenterLeft);
            let second = if !q.permanent {
                let id = button(ui, "deathprompt.respawnnow", half, Anchor::CenterRight);
                ui.set_enabled(id, q.may_return);
                if !q.may_return {
                    let why = "respawnnotavailable.respawnmode.betweenrounds";
                    ui.set_tooltip(id, Some(t.game(why)));
                }
                Some(id)
            } else {
                q.may_be_bot
                    .then(|| button(ui, "deathprompt.takeoverbot", half, Anchor::CenterRight))
            };
            (wait, second)
        };

        // What to look at first.
        let small_h = ui
            .style_height("GUIButtonSmall")
            .unwrap_or(24)
            .max(scale_i(inner[1], 0.0875));
        let mut small = |ui: &mut Ui, on: bool, key: &str| {
            on.then(|| {
                let line = ui.frame(Some(column), Layout::abs(inner[0], small_h), StyleRef::None);
                ui.set_fixed_size(line, true);
                ui.set_focusable(line, false);
                let id = ui.button(
                    Some(line),
                    Layout::rel(0.6, 1.0).anchor(Anchor::CenterRight),
                    &t.game(key),
                    Alignment::CENTER,
                    StyleRef::Named("GUIButtonSmall"),
                );
                ui.set_auto_scale(id, true, false);
                parts.push((id, 5.0));
                height += gap + small_h;
                id
            })
        };
        let hire = small(
            ui,
            q.permanent && !q.ironman && q.hiring,
            "npctitle.hrmanager",
        );
        let skills = small(ui, !q.permanent, "deathprompt.showskills");
        let new = small(ui, !q.permanent, "deathprompt.newcharacter");

        // The original's frame is too low for some languages.
        if height > inner[1] {
            let more = (height as f32 / INSIDE).ceil() as i32;
            ui.set_fixed_size(column, true);
            ui.set_abs_size(frame, [w, more]);
            ui.set_abs_size(column, [inner[0], height]);
        }
        ui.recompute();
        self.open = Some(Open {
            question,
            age,
            frame,
            parts,
            ends,
            wait,
            second,
            hire,
            skills,
            new,
            panel: None,
        });
        self.show_parts();
    }

    fn show_parts(&mut self) {
        let Some(open) = &self.open else { return };
        for (id, from) in &open.parts {
            self.ui.set_fade(*id, faded_in(open.age, *from, FADE));
        }
    }

    /// One frame. `lobby`: what a new character is made of, and what the player has chosen last.
    pub fn frame(
        &mut self,
        dt: f32,
        view: &DeathView,
        lobby: &mut dyn FnMut() -> (Arc<LobbyContent>, MyCharacter),
        t: &dyn MenuTexts,
    ) -> Vec<DeathAction> {
        let mut out = Vec::new();
        self.corner.show(&mut self.ui, view.choice.as_ref(), t);
        if let Some(open) = &mut self.open {
            open.age += dt;
            let ends = view.ends.as_deref().unwrap_or_default();
            self.ui.set_text(open.ends, ends);
            if let Some(b) = open.second.filter(|_| open.question.permanent) {
                self.ui.set_enabled(b, !view.bots.is_empty());
            }
        }
        self.show_parts();
        self.follow_bots(view, t);
        let events = self.ui.update(dt);
        self.choose(&events, view, lobby, t, &mut out);
        self.use_corner(&events, view, t, &mut out);
        out
    }

    /// The lists show the bots there are.
    fn follow_bots(&mut self, view: &DeathView, t: &dyn MenuTexts) {
        let pictures = &mut self.pictures;
        if let Some(Open {
            panel: Some(Panel::Bots(bots)),
            ..
        }) = &mut self.open
        {
            bots.follow(&mut self.ui, &view.bots, pictures, t);
        }
        if let Some(list) = &mut self.list {
            list.follow(&mut self.ui, &view.bots, pictures, t);
        }
    }

    fn choose(
        &mut self,
        events: &[UiEvent],
        view: &DeathView,
        lobby: &mut dyn FnMut() -> (Arc<LobbyContent>, MyCharacter),
        t: &dyn MenuTexts,
        out: &mut Vec<DeathAction>,
    ) {
        let Some(open) = &mut self.open else { return };
        // What cannot be seen yet cannot be meant.
        let ui = &mut self.ui;
        let there = |id: NodeId| ui.fade(id) > 0.0;
        let clicked = |id: Option<NodeId>| {
            id.is_some_and(|id| there(id) && events.contains(&UiEvent::Clicked(id)))
        };
        if clicked(Some(open.wait)) {
            out.push(DeathAction::Wait);
            return self.close();
        }
        if clicked(open.hire) {
            out.push(DeathAction::Hire);
            return self.close();
        }
        if clicked(open.second) && !open.question.permanent {
            out.push(DeathAction::Return);
            return self.close();
        }
        let [bots, skills, new] = [open.second, open.skills, open.new].map(clicked);
        if bots || skills || new {
            let before = open.panel.take();
            let same = matches!(
                (&before, bots, skills),
                (Some(Panel::Bots(_)), true, _)
                    | (Some(Panel::Skills(_)), _, true)
                    | (Some(Panel::New(_)), false, false)
            );
            if let Some(panel) = before {
                panel.close(ui);
            }
            if !same {
                let frame = open.frame;
                open.panel = Some(if bots {
                    let list = BotsPanel::beside(ui, frame, &view.bots, &mut self.pictures, t);
                    Panel::Bots(list)
                } else if skills {
                    Panel::Skills(SkillsPanel::build(ui, frame, &open.question.skills, t))
                } else {
                    let (content, me) = lobby();
                    Panel::New(Box::new(panels::NewPanel::build(ui, frame, content, me, t)))
                });
            }
            return;
        }
        let done = match &mut open.panel {
            Some(Panel::Bots(p)) => match p.event(ui, events) {
                Some(Some(id)) => {
                    out.push(DeathAction::GoOnAs(id));
                    return self.close();
                }
                closed => closed.is_some(),
            },
            Some(Panel::Skills(p)) => p.closed(events),
            Some(Panel::New(p)) => match p.update(ui, events, t) {
                Some(Some(me)) => {
                    out.push(DeathAction::NewCharacter(Box::new(me)));
                    true
                }
                closed => closed.is_some(),
            },
            None => false,
        };
        if done && let Some(panel) = open.panel.take() {
            panel.close(ui);
        }
    }

    fn use_corner(
        &mut self,
        events: &[UiEvent],
        view: &DeathView,
        t: &dyn MenuTexts,
        out: &mut Vec<DeathAction>,
    ) {
        let ui = &mut self.ui;
        match self.corner.event(ui, events) {
            Some(corner::Click::Bots) if self.list.is_none() => {
                let list = BotsPanel::centred(ui, &view.bots, &mut self.pictures, t);
                self.list = Some(list);
            }
            Some(corner::Click::Hire) => out.push(DeathAction::Hire),
            Some(corner::Click::Return(true)) => out.push(DeathAction::Return),
            Some(corner::Click::Return(false)) => out.push(DeathAction::Wait),
            _ => {}
        }
        if let Some(chosen) = self.list.as_mut().and_then(|l| l.event(ui, events)) {
            out.extend(chosen.map(DeathAction::GoOnAs));
            if let Some(list) = self.list.take() {
                list.close(ui);
            }
        }
    }

    /// The sounds since the last call.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        self.ui.take_sounds()
    }

    /// Draws everything without a cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        if let Some(open) = &self.open {
            let alpha = faded_in(open.age, 0.0, BACKGROUND_FADE);
            self.draw_behind(list, open.age, alpha);
        }
        let (heads, pictures) = (&mut self.heads, &self.pictures);
        let new = match self.open.as_ref().and_then(|o| o.panel.as_ref()) {
            Some(Panel::New(p)) => Some(p),
            _ => None,
        };
        self.ui.draw_layers(list, &mut |ui, id, list| {
            if let Some(picture) = pictures.get(&id) {
                picture.draw(heads, list, ui.rect(id));
            } else if let Some(new) = new {
                new.draw_custom(ui, id, list);
            }
        });
        self.ui.draw_tooltip_layer(list);
    }

    /// The two pictures behind the question.
    fn draw_behind(&self, list: &mut UiDrawList, age: f32, alpha: f32) {
        let (sw, sh) = self.ui.screen();
        let [sw, sh] = [sw, sh].map(|v| v as f32);
        let res = self.ui.resources();
        let color = Color::WHITE.mul_alpha(alpha).to_f32();
        let sprite = |name: &str| {
            let style = res.styles.style(name)?;
            let sprite = &style.sprites_for(State::None).next()?.sprite;
            let (texture, source) = sprite.for_language(&res.language);
            let source = source?.map(|v| v as f32);
            Some((TextureKey::File(Arc::clone(texture?)), source))
        };
        if let Some((texture, src)) = sprite("DeathScreenBackground") {
            let k = (sw / src[2].max(1.0)).max(sh / src[3].max(1.0));
            let [w, h] = [src[2] * k, src[3] * k];
            let at = [(sw - w) / 2.0, (sh - h) / 2.0, w, h];
            list.quad(texture, at, Some(src), color);
        }
        if let Some((texture, src)) = sprite("DeathScreenForeground") {
            let (duration, smallest) = PULSE;
            let turn = (age / duration).min(1.0) * std::f32::consts::PI;
            let k = 1.0 + (smallest - 1.0) * turn.sin();
            // As wide as the screen, at its lower edge, and shrinking around its middle.
            let full = sw * 9.0 / 16.0;
            let fit = (sw / src[2].max(1.0)).min(full / src[3].max(1.0)) * k;
            let [w, h] = [src[2] * fit, src[3] * fit];
            let sunk = SUNK * self.ui.scale().scale;
            let middle = sh + sunk - full / 2.0;
            let at = [(sw - w) / 2.0, middle - h / 2.0, w, h];
            list.quad(texture, at, Some(src), color);
        }
    }

    /// The cursor over it.
    #[must_use]
    pub fn cursor_kind(&self) -> crate::CursorKind {
        self.ui.cursor_kind()
    }

    /// Where something can be clicked, for tests: `wait`, `second`, `hire`, `skills`, `new`, `select`,
    /// `cancel`, `apply`, `yes`, `bots`, `return` or `corner-hire`.
    #[must_use]
    pub fn place_of(&self, what: &str) -> Option<[f32; 2]> {
        let open = self.open.as_ref();
        let id = match what {
            "wait" => open.map(|o| o.wait),
            "second" => open.and_then(|o| o.second),
            "hire" => open.and_then(|o| o.hire),
            "skills" => open.and_then(|o| o.skills),
            "new" => open.and_then(|o| o.new),
            "bots" | "return" | "corner-hire" => self.corner.part(what),
            _ => {
                let panel = open.and_then(|o| o.panel.as_ref());
                let part = panel.and_then(|p| p.part(what));
                part.or_else(|| self.list.as_ref().and_then(|l| l.part(what)))
            }
        }?;
        Some(middle(self.ui.rect(id)))
    }

    /// Where a bot is in the open list, for tests.
    #[must_use]
    pub fn bot_at(&self, id: usize) -> Option<[f32; 2]> {
        let open = self.open.as_ref().and_then(|o| o.panel.as_ref());
        let list = match open {
            Some(Panel::Bots(list)) => Some(list),
            _ => self.list.as_ref(),
        };
        Some(middle(self.ui.rect(list?.row(id)?)))
    }

    /// Texts and parts that do not fit, for layout checks.
    pub fn text_problems(&mut self) -> Vec<String> {
        self.ui.update(0.0);
        let mut out = self.ui.text_problems();
        let (sw, sh) = self.ui.screen();
        let screen = Rect::new(0, 0, sw as i32, sh as i32);
        let mut frames: Vec<NodeId> = self.open.iter().map(|o| o.frame).collect();
        let panel = self.open.as_ref().and_then(|o| o.panel.as_ref());
        frames.extend(panel.map(Panel::frame));
        frames.extend(self.list.as_ref().map(BotsPanel::frame));
        for r in frames.iter().map(|f| self.ui.rect(*f)) {
            if r.x < screen.x || r.y < screen.y || r.right() > sw as i32 || r.bottom() > sh as i32 {
                out.push(format!("{r:?} sticks out of the screen"));
            }
        }
        if let Some(open) = &self.open {
            let frame = self.ui.rect(open.frame);
            for (id, _) in &open.parts {
                let r = self.ui.rect(*id);
                if r.y < frame.y || r.bottom() > frame.bottom() {
                    out.push(format!("{r:?} is outside the question {frame:?}"));
                }
            }
        }
        out
    }
}

fn middle(r: Rect) -> [f32; 2] {
    [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32]
}

/// The style's colour, or white.
fn normal(ui: &Ui) -> Color {
    paint::named(ui, "TextColorNormal", Color::WHITE)
}
