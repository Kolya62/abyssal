// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The camera's own moments: the slideshow and the pan at the start of a
//! campaign round, and the pan with the destination's picture at its end.
//!
//! Rules: `docs/specs/camera.md` §10 (pans), `docs/specs/round-flow.md`
//! §6.2 (start), §6.3 (slideshow), §8 step 11 (end),
//! `docs/specs/world-rendering.md` §5.5 (the sight fades in).

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use abyssal_config::Settings;
use abyssal_content::jobs::Team;
use abyssal_content::prefabs::SpriteDef;
use abyssal_content::slideshows::{Slide, Slideshow};
use abyssal_font::{ResolvedFont, TextRenderer};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::{InputEvent, Key, MouseButton, TextureKey, UiDrawList};
use abyssal_world::campaign::TransitionKind;
use abyssal_world::round::RoundView;

use super::camera::GameCamera;
use crate::play::Content;
use crate::play::flow::ViewAction;
use crate::play::sound::SoundSystem;

// Matches original behaviour: the pans of camera.md §10.2.
const PAN_TIME: f32 = 5.0;
const FIRST_ROUND_WAIT: f32 = 1.0;
const LATER_ROUND_ZOOM: f32 = 0.5;
const PLAY_ZOOM: f32 = 1.0;
const END_ZOOM: f32 = 0.5;
const HOLD_TIME: f32 = 0.1;
/// Share of the pan after which the sight fades in.
const SIGHT_START: f32 = 0.8;
/// How much of the screen's width the start outpost takes.
const INTRO_WIDTH: f32 = 0.8;
/// Pictures are this much larger than the screen and drift in the margin.
const DRIFT_SCALE: f32 = 1.1;
const DRIFT_SPEED: f64 = 0.02;
/// The end's music plays this long (s).
const END_MUSIC: f32 = 18.0;
/// Scripted runs skip the opening unless this variable is set.
const SHOW_IN_SCRIPTS: &str = "ABYSSAL_OPENING";

/// A texture and the part of it to draw (`None`: all).
type Picture = (Arc<Path>, Option<[f32; 4]>);

/// Where the camera is during a pan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    /// Position (the target's space).
    pub position: [f32; 2],
    /// Zoom.
    pub zoom: f32,
}

/// `smoothstep` of the original's vector maths.
pub(super) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    a + (b - a) * (3.0 * x * x - 2.0 * x * x * x)
}

/// A camera pan (`camera.md` §10.1).
#[derive(Debug, Clone, PartialEq)]
struct Pan {
    /// Start, relative to the target.
    from: [f32; 2],
    zoom: [f32; 2],
    /// Seconds since the pan began to move (negative: waiting).
    time: f32,
}

impl Pan {
    fn new(from: Shot, target: [f32; 2], end_zoom: f32, wait: f32) -> Self {
        Self {
            from: [from.position[0] - target[0], from.position[1] - target[1]],
            zoom: [from.zoom, end_zoom],
            time: -wait,
        }
    }

    fn progress(&self) -> f32 {
        (self.time / PAN_TIME).clamp(0.0, 1.0)
    }

    fn done(&self) -> bool {
        self.time > PAN_TIME + HOLD_TIME
    }

    /// The camera now: from the start, which moves along with `target`, to
    /// `end`.
    fn shot(&self, target: [f32; 2], end: [f32; 2]) -> Shot {
        let p = self.progress();
        let at = |i: usize| smooth(self.from[i] + target[i], end[i], p);
        Shot {
            position: [at(0), at(1)],
            zoom: smooth(self.zoom[0], self.zoom[1], p),
        }
    }

    /// Strength of the line of sight.
    fn sight(&self) -> f32 {
        ((self.progress() - SIGHT_START) / (1.0 - SIGHT_START)).clamp(0.0, 1.0)
    }
}

/// The running slideshow.
#[derive(Debug)]
struct Slides {
    show: Slideshow,
    index: usize,
    timer: f32,
}

impl Slides {
    fn slide(&self) -> Option<&Slide> {
        self.show.slides.get(self.index).or(self.show.slides.last())
    }

    /// The last text was read: the world goes on underneath.
    fn last_text_shown(&self) -> bool {
        self.index >= self.show.slides.len()
    }

    fn finished(&self) -> bool {
        self.last_text_shown() && self.slide().is_none_or(|s| self.timer >= s.fade_out)
    }

    fn update(&mut self, dt: f32, key: bool) {
        self.timer += dt;
        let Some(s) = self.slide().filter(|_| key && !self.last_text_shown()) else {
            return;
        };
        let [delay, fade] = s.text_fade_in;
        if self.timer > delay + s.fade_in[1] {
            self.index += 1;
            self.timer = 0.0;
        } else {
            self.timer = delay + fade;
        }
    }

    /// Alpha of the picture and of the text.
    fn alphas(&self) -> [f32; 2] {
        let Some(s) = self.slide() else {
            return [0.0; 2];
        };
        let ramp = |[delay, time]: [f32; 2]| {
            ((self.timer - delay) / time.max(f32::EPSILON)).clamp(0.0, 1.0)
        };
        if self.last_text_shown() {
            return [1.0 - ramp([0.0, s.fade_out]); 2];
        }
        [ramp(s.fade_in), ramp(s.text_fade_in)]
    }
}

/// What the slideshow draws its texts with.
struct SlideText {
    renderer: TextRenderer,
    font: Arc<ResolvedFont>,
    /// Texts of the slides and the "press any key" line.
    slides: Vec<String>,
    press_key: String,
    /// `CommandBackground`.
    background: Option<Picture>,
}

impl std::fmt::Debug for SlideText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlideText")
            .field("slides", &self.slides)
            .finish_non_exhaustive()
    }
}

/// The texts of a slideshow in the player's language.
pub struct SlideTexts {
    /// `Font`; without it the pictures come alone.
    pub font: Option<Arc<ResolvedFont>>,
    /// The text of each slide.
    pub slides: Vec<String>,
    /// `pressanykey`.
    pub press_key: String,
    /// The sprite behind the text.
    pub background: Option<Picture>,
}

/// A slideshow being shown (`round-flow.md` §6.3).
#[derive(Debug)]
pub struct SlidePlayer {
    slides: Slides,
    text: Option<SlideText>,
}

impl SlidePlayer {
    /// The slideshow from its first slide; `None` when it has no slides.
    pub fn new(show: &Slideshow, texts: SlideTexts) -> Option<Self> {
        if show.slides.is_empty() {
            return None;
        }
        let text = TextRenderer::new()
            .map_err(|e| tracing::warn!("slideshow text: {e}"))
            .ok()
            .zip(texts.font)
            .map(|(renderer, font)| SlideText {
                renderer,
                font,
                slides: texts.slides,
                press_key: texts.press_key,
                background: texts.background,
            });
        Some(Self {
            slides: Slides {
                show: show.clone(),
                index: 0,
                timer: 0.0,
            },
            text,
        })
    }

    /// One frame; `key`: any key or a click.
    pub fn update(&mut self, dt: f32, key: bool) {
        self.slides.update(dt, key);
    }

    /// The last text was read.
    pub fn last_text_shown(&self) -> bool {
        self.slides.last_text_shown()
    }

    /// Everything has faded out.
    pub fn finished(&self) -> bool {
        self.slides.finished()
    }

    /// Draws the slides; `time` is the real time (s), `unit` the GUI scale.
    pub fn draw(&mut self, list: &mut UiDrawList, time: f64, unit: f32) {
        if !self.finished() {
            draw_slides(&self.slides, self.text.as_mut(), list, time, unit);
        }
    }

    /// Whether every text lies on the screen (layout tests).
    #[cfg(test)]
    pub fn texts_fit(&mut self, screen: (u32, u32)) -> bool {
        let Some(t) = &mut self.text else {
            return false;
        };
        let (w, h) = (screen.0 as f32, screen.1 as f32);
        t.slides.iter().all(|s| {
            let s = t.renderer.wrap(&t.font, s, (w / 3.0).trunc());
            s.is_ok_and(|s| {
                let size = t.renderer.measure(&t.font, &s);
                // The sprite behind it is twice as high.
                size.is_ok_and(|(tw, th)| tw <= w / 3.0 + 1.0 && th * 2.0 <= h)
            })
        })
    }
}

/// The start of a campaign round.
#[derive(Debug)]
pub struct Opening {
    slides: Option<SlidePlayer>,
    /// `None` until the slideshow's last text was shown.
    pan: Option<Pan>,
    start: Shot,
    wait: f32,
}

/// The end of a campaign round.
#[derive(Debug)]
pub struct Closing {
    pan: Pan,
    action: ViewAction,
    picture: Option<SpriteDef>,
}

/// The end of the story of the Home & Harbor DLC: the camera goes to what
/// ends it, the picture gets dark; the world goes on meanwhile
/// (`docs/specs/home-harbor/07-events.md` §6).
#[derive(Debug, Clone, PartialEq)]
pub struct Story {
    from: Shot,
    to: [f32; 2],
    zoom: f32,
    time: f32,
    action: ViewAction,
}

// Matches original behaviour: seconds of the pan, until it is dark, and
// until the end screen.
const STORY_PAN: f32 = 6.0;
const STORY_DARK: f32 = 10.0;
const STORY_END: f32 = 14.0;
/// Its music, which goes on in the end screen.
pub const STORY_MUSIC: &str = "dlcending";
/// Items with this tag are what it looks at.
const STORY_FOCUS: &str = "endingfocus";

/// A running moment.
#[derive(Debug)]
pub enum Cinematic {
    /// The end of the DLC's story.
    Story(Story),
    /// Round start.
    Opening(Box<Opening>),
    /// Round end.
    Closing(Closing),
}

/// Submarine borders in the drawn frame: left, top, width, height.
pub type Borders = [f32; 4];

fn centre([x, y, w, h]: Borders) -> [f32; 2] {
    [x + w / 2.0, y - h / 2.0]
}

impl Cinematic {
    /// The first round of a campaign: the slideshow over the start outpost
    /// (`borders`, else the main submarine), then the pan.
    pub fn first_round(
        show: Option<(&Slideshow, SlideTexts)>,
        borders: Borders,
        screen_width: u32,
    ) -> Self {
        let zoom = INTRO_WIDTH * screen_width as f32 / borders[2].max(borders[3]).max(1.0);
        let slides = show.and_then(|(s, t)| SlidePlayer::new(s, t));
        Self::Opening(Box::new(Opening {
            slides,
            pan: None,
            start: Shot {
                position: centre(borders),
                zoom,
            },
            wait: FIRST_ROUND_WAIT,
        }))
    }

    /// The start of a loaded campaign: a pan from where the camera is.
    pub fn later_round(camera: [f32; 2]) -> Self {
        Self::Opening(Box::new(Opening {
            slides: None,
            pan: None,
            start: Shot {
                position: camera,
                zoom: LATER_ROUND_ZOOM,
            },
            wait: 0.0,
        }))
    }

    /// The end of a round: the camera goes to the submarine while the
    /// destination's `picture` fades in; then `action`.
    pub fn closing(
        camera: Shot,
        submarine: [f32; 2],
        picture: Option<SpriteDef>,
        action: ViewAction,
    ) -> Self {
        Self::Closing(Closing {
            pan: Pan::new(camera, submarine, END_ZOOM, 0.0),
            action,
            picture,
        })
    }

    /// The simulation stands still.
    pub fn pauses(&self) -> bool {
        match self {
            Self::Opening(o) => o.pan.is_none(),
            Self::Closing(_) => true,
            Self::Story(_) => false,
        }
    }

    /// One frame. `key`: any key or click; `escape` ends the opening pan;
    /// `target` is the character (opening) or the submarine (closing) and
    /// `end` where the pan ends. The first pan step of an opening waits
    /// for the slideshow.
    pub fn update(
        &mut self,
        dt: f32,
        key: bool,
        escape: bool,
        target: [f32; 2],
        end: [f32; 2],
    ) -> Shot {
        match self {
            Self::Opening(o) => {
                if let Some(s) = &mut o.slides {
                    s.update(dt, key);
                }
                let waiting = o.slides.as_ref().is_some_and(|s| !s.last_text_shown());
                if waiting {
                    return o.start;
                }
                let begun = o.pan.is_some();
                let pan = o
                    .pan
                    .get_or_insert_with(|| Pan::new(o.start, target, PLAY_ZOOM, o.wait));
                if begun {
                    pan.time += dt;
                    if escape {
                        pan.time = pan.time.max(PAN_TIME);
                    }
                }
                pan.shot(target, end)
            }
            Self::Closing(c) => {
                c.pan.time += dt;
                c.pan.shot(target, end)
            }
            Self::Story(s) => {
                s.time += dt;
                let p = (s.time / STORY_PAN).clamp(0.0, 1.0);
                let at = |i: usize| smooth(s.from.position[i], s.to[i], p);
                Shot {
                    position: [at(0), at(1)],
                    zoom: smooth(s.from.zoom, s.zoom, p),
                }
            }
        }
    }

    /// The moment is over.
    pub fn done(&self) -> bool {
        match self {
            Self::Opening(o) => {
                o.pan.as_ref().is_some_and(Pan::done)
                    && o.slides.as_ref().is_none_or(SlidePlayer::finished)
            }
            Self::Closing(c) => c.pan.done(),
            Self::Story(s) => s.time >= STORY_END,
        }
    }

    /// What the view does after a closing moment.
    pub fn action(&self) -> Option<ViewAction> {
        match self {
            Self::Opening(_) => None,
            Self::Closing(c) => Some(c.action),
            Self::Story(s) => Some(s.action),
        }
    }

    /// Strength of the line of sight, 0 = everything is visible.
    pub fn sight(&self) -> f32 {
        match self {
            Self::Opening(o) => o.pan.as_ref().map_or(0.0, Pan::sight),
            Self::Closing(_) => 0.0,
            Self::Story(s) => 1.0 - (s.time / STORY_PAN).clamp(0.0, 1.0),
        }
    }

    /// Draws the slideshow or the destination's picture; `time` is the
    /// real time (s), `unit` the GUI scale.
    pub fn draw(&mut self, list: &mut UiDrawList, time: f64, unit: f32) {
        match self {
            Self::Opening(o) => {
                if let Some(s) = &mut o.slides {
                    s.draw(list, time, unit);
                }
            }
            Self::Story(s) => {
                let a = (s.time / STORY_DARK).clamp(0.0, 1.0);
                let (w, h) = (list.screen.0 as f32, list.screen.1 as f32);
                list.rect([0.0, 0.0, w, h], [0.0, 0.0, 0.0, a]);
            }
            Self::Closing(c) => {
                let a = c.pan.progress();
                let (w, h) = (list.screen.0 as f32, list.screen.1 as f32);
                let full = [0.0, 0.0, w, h];
                match &c.picture {
                    Some(p) => {
                        list.rect(full, [0.0, 0.0, 0.0, a]);
                        picture(list, p, 1.0, [0.0; 2], [1.0, 1.0, 1.0, a]);
                    }
                    None => list.rect(full, [1.0, 1.0, 1.0, a]),
                }
            }
        }
    }
}

/// Plays the moments of a round and keeps the input from the world
/// meanwhile.
#[derive(Debug)]
pub struct Director {
    now: Option<Cinematic>,
    /// Any key or click, and Escape, since the last frame.
    key: bool,
    escape: bool,
    leave: Option<ViewAction>,
    /// The destination's picture of the closing moment that ended.
    picture: Option<SpriteDef>,
    started: Instant,
}

impl Director {
    /// The start of a round; only the first one after a campaign was begun
    /// or loaded has an opening (`round-flow.md` §6.2). `drift` is the
    /// submarine's since the scene was built.
    pub fn begin(
        round: &RoundView<'_>,
        content: &Content,
        settings: &Settings,
        size: (u32, u32),
        camera: &mut GameCamera,
        scripted: bool,
        drift: [f32; 2],
    ) -> Self {
        let mut out = Self {
            now: None,
            key: false,
            escape: false,
            leave: None,
            picture: None,
            started: Instant::now(),
        };
        let Some(session) = round.session.as_deref() else {
            return out;
        };
        if round.campaign.summary.is_some()
            || (scripted && std::env::var_os(SHOW_IN_SCRIPTS).is_none())
        {
            return out;
        }
        out.now = Some(if session.first_round {
            let borders = intro_borders(round, content, drift);
            let intro = Cinematic::first_round(
                content
                    .slideshows
                    .iter()
                    .find(|s| s.identifier.eq_ignore_ascii_case("campaignstart"))
                    .map(|s| {
                        let outpost = round
                            .level
                            .start_outpost
                            .and_then(|o| round.records.submarines.get(o))
                            .map(|s| s.name.as_str());
                        let names = [Some(round.info.sub_name.as_str()), outpost];
                        (s, slide_texts(s, names, content, settings, size))
                    }),
                borders,
                size.0,
            );
            // The camera may zoom out this far for the rest of the round
            // (`camera.md` §10.3).
            if let Cinematic::Opening(o) = &intro {
                camera.min_zoom = camera.min_zoom.min(o.start.zoom);
            }
            intro
        } else {
            Cinematic::later_round(camera.position)
        });
        out
    }

    /// Takes the keyboard and the buttons while a moment runs.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        if self.now.is_none() {
            return false;
        }
        match ev {
            InputEvent::Key {
                key,
                pressed: true,
                repeat: false,
                ..
            } => {
                self.key = true;
                self.escape |= *key == Key::Escape;
            }
            InputEvent::Button {
                button: MouseButton::Left,
                pressed: false,
            } => self.key = true,
            _ => {}
        }
        matches!(
            ev,
            InputEvent::Key { .. } | InputEvent::Button { .. } | InputEvent::Wheel(_)
        )
    }

    /// A moment runs: no HUD, nobody is controlled.
    pub fn active(&self) -> bool {
        self.now.is_some()
    }

    /// The simulation stands still.
    pub fn pauses(&self) -> bool {
        self.now.as_ref().is_some_and(Cinematic::pauses)
    }

    /// Strength of the line of sight.
    pub fn sight(&self) -> f32 {
        self.now.as_ref().map_or(1.0, Cinematic::sight)
    }

    /// The round is to end with `action`: starts the closing pan and its
    /// music. Returns the action when there is nothing to show.
    pub fn end_round(
        &mut self,
        action: ViewAction,
        round: &RoundView<'_>,
        content: &Content,
        camera: &GameCamera,
        sound: &mut SoundSystem,
        drift: [f32; 2],
    ) -> Option<ViewAction> {
        let ViewAction::EndRound(kind) = action else {
            return Some(action);
        };
        if kind == TransitionKind::End || self.leave.is_some() {
            return Some(action);
        }
        if matches!(self.now, Some(Cinematic::Closing(_))) {
            return None;
        }
        let alive = abyssal_sim::sim::characters::snapshot(round.sim.world())
            .iter()
            .any(|c| c.alive && c.info.as_ref().is_some_and(|i| i.team == Team::Team1));
        sound.force_music(if alive { "endround" } else { "crewdead" }, Some(END_MUSIC));
        sound.refresh_music();
        let main = drawn_sub(round.sim, round.info.main_sub, drift).unwrap_or(camera.position);
        let from = Shot {
            position: camera.position,
            zoom: camera.zoom,
        };
        self.now = Some(Cinematic::closing(
            from,
            main,
            destination_picture(round, content, kind),
            action,
        ));
        None
    }

    /// The story of the DLC ends with the slideshow `slides` (its place in
    /// the content).
    pub fn end_story(
        &mut self,
        slides: usize,
        round: &RoundView<'_>,
        camera: &GameCamera,
        sound: &mut SoundSystem,
        drift: [f32; 2],
        zoom: f32,
    ) {
        if self.leave.is_some() || matches!(self.now, Some(Cinematic::Story(_))) {
            return;
        }
        sound.force_music(STORY_MUSIC, None);
        sound.refresh_music();
        let focus = round.sim.items_with_tag(STORY_FOCUS);
        let to = { focus.first() }.and_then(|i| round.sim.item_world_position(*i));
        let to = to.map(|p| [p[0] - drift[0], p[1] - drift[1]]);
        self.now = Some(Cinematic::Story(Story {
            from: Shot {
                position: camera.position,
                zoom: camera.zoom,
            },
            to: to.unwrap_or(camera.position),
            zoom,
            time: 0.0,
            action: ViewAction::StoryEnding(slides),
        }));
    }

    /// Moves the camera; call after the ticks of a frame.
    pub fn frame(
        &mut self,
        dt: f32,
        round: &RoundView<'_>,
        controlled: Option<EntityId>,
        drift: [f32; 2],
        camera: &mut GameCamera,
    ) {
        let (key, escape) = (
            std::mem::take(&mut self.key),
            std::mem::take(&mut self.escape),
        );
        let Some(now) = &mut self.now else { return };
        let sim: &Simulation = round.sim;
        let sub = drawn_sub(sim, round.info.main_sub, drift);
        let character = controlled
            .and_then(|id| sim.camera_inputs(id))
            .map(|c| [c.position[0] - drift[0], c.position[1] - drift[1]]);
        let (target, end) = match now {
            Cinematic::Opening(_) => {
                let t = character.or(sub).unwrap_or(camera.position);
                (t, t)
            }
            Cinematic::Closing(c) => {
                let t = sub.unwrap_or(camera.position);
                // Leaving, the camera ends at the submarine's keel.
                let below = match c.action {
                    ViewAction::EndRound(TransitionKind::Leave) => sim
                        .physics()
                        .submarine_borders(round.info.main_sub)
                        .map_or(0.0, |b| (b.h / 2) as f32),
                    _ => 0.0,
                };
                (t, [t[0], t[1] - below])
            }
            Cinematic::Story(_) => ([0.0; 2], [0.0; 2]),
        };
        let shot = now.update(dt, key, escape, target, end);
        camera.place(shot.position, shot.zoom);
        if now.done() {
            self.leave = now.action();
            if let Some(Cinematic::Closing(c)) = self.now.take() {
                self.picture = c.picture;
            }
        }
    }

    /// The action of a closing moment that is over.
    pub fn take_leave(&mut self) -> Option<ViewAction> {
        self.leave.take()
    }

    /// The picture the summary goes on with.
    pub fn take_picture(&mut self) -> Option<SpriteDef> {
        self.picture.take()
    }

    /// Draws over the world; `unit` is the GUI scale.
    pub fn draw(&mut self, list: &mut UiDrawList, unit: f32) {
        let time = self.started.elapsed().as_secs_f64();
        if let Some(now) = &mut self.now {
            now.draw(list, time, unit);
        }
    }
}

/// Where a submarine is drawn.
fn drawn_sub(sim: &Simulation, sub: usize, drift: [f32; 2]) -> Option<[f32; 2]> {
    let p = sim.physics().submarine_world_position(sub)?;
    Some([p[0] - drift[0], p[1] - drift[1]])
}

/// The start outpost, else the main submarine, with everything docked to
/// it, in the drawn frame.
fn intro_borders(round: &RoundView<'_>, content: &Content, drift: [f32; 2]) -> Borders {
    let sub = round.level.start_outpost.unwrap_or(round.info.main_sub);
    let b = abyssal_sim::outpost::dock::docked_borders(round.records, &content.prefabs, sub);
    let at = drawn_sub(round.sim, sub, drift).unwrap_or_default();
    [
        b.x as f32 + at[0],
        b.y as f32 + at[1],
        b.w as f32,
        b.h as f32,
    ]
}

/// The picture of the place the trip leads to: the selected location, else
/// the current one (`round-flow.md` §8 step 11a).
fn destination_picture(
    round: &RoundView<'_>,
    content: &Content,
    kind: TransitionKind,
) -> Option<SpriteDef> {
    let map = &round.session.as_deref()?.map;
    // Going back drops the selected destination.
    let selected = map
        .selected_location
        .filter(|_| !matches!(kind, TransitionKind::Back | TransitionKind::BackEmpty));
    let l = map.locations.get(selected.or(map.current_location)?)?;
    content
        .campaign_map
        .location_type(&l.location_type)?
        .portrait(l.portrait_id)
        .cloned()
}

/// The texts of `show` with the names of the submarine and of the start
/// outpost.
pub fn slide_texts(
    show: &Slideshow,
    names: [Option<&str>; 2],
    content: &Content,
    settings: &Settings,
    size: (u32, u32),
) -> SlideTexts {
    let own = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref());
    let language = own.language().original.to_owned();
    let texts = content.texts.store(&language);
    let get = |key: &str| {
        texts
            .get(key)
            .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
    };
    let [submarine, outpost] = names.map(|n| n.unwrap_or("Unknown"));
    let slides = show
        .slides
        .iter()
        .map(|s| {
            get(&s.text)
                .replace("[submarine]", submarine)
                .replace("[location]", outpost)
        })
        .collect();
    let font = content.fonts.get("Font").map(|def| {
        Arc::new(ResolvedFont::resolve(
            def,
            &language,
            size.0,
            size.1,
            settings.graphics.text_scale,
            &content.install_root,
        ))
    });
    let background = content
        .styles
        .style("CommandBackground")
        .and_then(|s| s.sprites_for(abyssal_ui::State::None).next())
        .and_then(|s| {
            let source = s.sprite.source.map(|r| r.map(|v| v as f32));
            Some((s.sprite.texture.clone()?, source))
        });
    SlideTexts {
        font,
        slides,
        press_key: get("pressanykey"),
        background,
    }
}

/// A sprite that covers the screen `zoom` times, shifted by `drift` of its
/// margin (−0.5…0.5).
pub fn picture(
    list: &mut UiDrawList,
    sprite: &SpriteDef,
    zoom: f32,
    drift: [f32; 2],
    color: [f32; 4],
) {
    let Some(file) = &sprite.texture else { return };
    let [_, _, w, h] = sprite.source;
    let screen = [list.screen.0 as f32, list.screen.1 as f32];
    if w <= 0.0 || h <= 0.0 {
        list.quad(
            TextureKey::File(Arc::clone(file)),
            [0.0, 0.0, screen[0], screen[1]],
            None,
            color,
        );
        return;
    }
    let scale = (screen[0] / w).max(screen[1] / h) * zoom;
    let size = [w * scale, h * scale];
    let at = |i: usize| (screen[i] - size[i]) / 2.0 + drift[i] * (size[i] - screen[i]);
    list.quad(
        TextureKey::File(Arc::clone(file)),
        [at(0), at(1), size[0], size[1]],
        Some(sprite.source),
        color,
    );
}

fn draw_slides(
    s: &Slides,
    text: Option<&mut SlideText>,
    list: &mut UiDrawList,
    time: f64,
    unit: f32,
) {
    let Some(slide) = s.slide() else { return };
    let [a, text_alpha] = s.alphas();
    let t = time * DRIFT_SPEED;
    let noise = |plane: f64| abyssal_core::perlin::noise01(t, t, plane) as f32 - 0.5;
    let drift = [noise(0.0), noise(0.5)];
    let (w, h) = (list.screen.0 as f32, list.screen.1 as f32);
    // The slide before stays below the new one; the first comes out of
    // black, later ones out of nothing.
    let running = !s.last_text_shown();
    let before = (running && s.index > 0)
        .then(|| s.show.slides[s.index - 1].portrait.as_ref())
        .flatten();
    let tint = if running && s.index == 0 {
        [a, a, a, 1.0]
    } else {
        [1.0, 1.0, 1.0, a]
    };
    match &slide.portrait {
        Some(p) => {
            if let Some(b) = before {
                picture(list, b, DRIFT_SCALE, drift, [1.0; 4]);
            }
            if before.is_none_or(|b| b.texture != p.texture) {
                picture(list, p, DRIFT_SCALE, drift, tint);
            }
        }
        None => list.rect([0.0, 0.0, w, h], tint),
    }
    let Some(text) = text.filter(|_| text_alpha > 0.0) else {
        return;
    };
    let index = s.index.min(text.slides.len().saturating_sub(1));
    let Some(content) = text.slides.get(index).filter(|t| !t.is_empty()) else {
        return;
    };
    let wrapped = text
        .renderer
        .wrap(&text.font, content, (w / 3.0).trunc())
        .unwrap_or_else(|_| content.clone());
    let mut size = |s: &str| {
        text.renderer
            .measure(&text.font, s)
            .map_or([0.0; 2], |(w, h)| [w, h])
    };
    let block = size(&wrapped);
    let key = size(&text.press_key);
    let middle = [(w / 2.0).trunc(), (h / 2.0).trunc()];
    if let Some((file, source)) = &text.background {
        let bg_size = [(w / 2.0).trunc(), block[1] * 2.0];
        list.quad(
            TextureKey::File(Arc::clone(file)),
            [
                middle[0] - bg_size[0] / 2.0,
                middle[1] - bg_size[1] / 2.0,
                bg_size[0],
                bg_size[1],
            ],
            *source,
            [1.0, 1.0, 1.0, text_alpha],
        );
    }
    let mut line = |at: [f32; 2], s: &str, alpha: f32| {
        let shadow = [at[0] + 1.0, at[1] + 1.0];
        let font = Arc::clone(&text.font);
        list.text(
            Arc::clone(&font),
            s.to_owned(),
            shadow,
            [0.0, 0.0, 0.0, alpha],
        );
        list.text(font, s.to_owned(), at, [1.0, 1.0, 1.0, alpha]);
    };
    let at = [middle[0] - block[0] / 2.0, middle[1] - block[1] / 2.0];
    line(at, &wrapped, text_alpha);
    if s.timer > slide.press_key_delay {
        let below = middle[1] + block[1] / 2.0 + 40.0 * unit;
        line(
            [middle[0] - key[0] / 2.0, below - key[1] / 2.0],
            &text.press_key,
            text_alpha * (s.timer - slide.press_key_delay).min(1.0),
        );
    }
}

#[cfg(test)]
#[path = "cinematics_tests.rs"]
mod tests;
