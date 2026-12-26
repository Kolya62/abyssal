// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The end of the campaign: the ending slideshow, then the credits. When
//! they are over the flow builds the first round of the next run.
//!
//! Rules: `docs/specs/round-flow.md` §15, `docs/specs/net-campaign.md` §13.5.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use abyssal_config::Settings;
use abyssal_ui::screens::campaign_end::CampaignEndUi;
use abyssal_ui::screens::dlc_ending::{DLC_ENDING_VIDEO, DlcEndingPhase, DlcEndingVideo};
use abyssal_ui::screens::pause_menu::SessionMode;
use abyssal_ui::screens::xml_layout::XmlContext;
use abyssal_ui::{InputEvent, Key, MouseButton, UiDrawList, UiResources};
use abyssal_world::round::RoundBuilderImpl;
use crossbeam_channel::TryRecvError;

use super::Content;
use super::flow::{Flow, FlowCommand, FlowState, Screens};
use super::online::link::{Link, Over};
use super::render::Frame;
use super::sound::SoundSystem;
use super::summary::SummaryExit;
use super::video::{ClientVideo, Videos};
use crate::view::cinematics::{STORY_MUSIC, SlidePlayer, slide_texts};

/// The slideshow of the ending and its music.
const SLIDESHOW: &str = "campaignending";
const MUSIC: &str = "ending";

/// What the ending shows.
pub struct Ending {
    /// The video before it, and its file.
    film: Option<Film>,
    slides: Option<SlidePlayer>,
    credits: CampaignEndUi,
    /// The mouse, for the cursor over the credits.
    pointer: Option<InputEvent>,
    /// Any key or click since the last frame.
    key: bool,
    time: f64,
    unit: f32,
}

impl std::fmt::Debug for Ending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ending").finish_non_exhaustive()
    }
}

fn resources(content: &Content, settings: &Settings, language: &str) -> UiResources {
    let g = &settings.graphics;
    UiResources {
        styles: Arc::clone(&content.styles),
        fonts: Arc::clone(&content.fonts),
        install_root: Arc::from(content.install_root.as_path()),
        language: language.to_owned(),
        hud_scale: g.hud_scale,
        inventory_scale: g.inventory_scale,
        text_scale: g.text_scale,
    }
}

impl Ending {
    /// The ending from its first slide; `submarine` is the main
    /// submarine's name.
    pub fn new(
        content: &Content,
        settings: &Settings,
        size: (u32, u32),
        submarine: Option<&str>,
        story: Option<usize>,
    ) -> anyhow::Result<Self> {
        let mut shows = content.slideshows.iter();
        let show = match story {
            Some(i) => shows.nth(i),
            None => shows.find(|s| s.identifier.eq_ignore_ascii_case(SLIDESHOW)),
        };
        let slides = show.and_then(|s| {
            let texts = slide_texts(s, [submarine, None], content, settings, size);
            SlidePlayer::new(s, texts)
        });
        let g = &settings.graphics;
        Ok(Self {
            film: story.map(|_| Film::new(content, settings)),
            slides,
            credits: Self::credits(content, settings, size)?,
            pointer: None,
            key: false,
            time: 0.0,
            unit: abyssal_font::GuiScale::new(size.0, size.1, g.hud_scale, g.inventory_scale).scale,
        })
    }

    fn credits(
        content: &Content,
        settings: &Settings,
        size: (u32, u32),
    ) -> anyhow::Result<CampaignEndUi> {
        let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref())
            .original
            .to_owned();
        let texts = content.texts.store(&language);
        let close = texts
            .get_pinned("close")
            .map_or_else(|| "close".to_owned(), abyssal_l10n::unescape);
        let resolver = abyssal_platform::CaseInsensitiveResolver::new();
        let root = &content.install_root;
        let resolve = |p: &str| resolver.resolve(&root.join(p)).map(|r| r.path);
        let v = abyssal_core::TARGET_GAME_VERSION;
        let xml = XmlContext {
            language: &language,
            game_version: [v.major, v.minor, v.build, v.revision],
            dismissed: &[],
            resolve: &resolve,
        };
        Ok(CampaignEndUi::new(
            resources(content, settings, &language),
            size,
            content.credits.as_ref(),
            &xml,
            &close,
        )?)
    }

    /// The window has another size: the credits are laid out again.
    fn resize(&mut self, content: &Content, settings: &Settings, size: (u32, u32)) {
        match Self::credits(content, settings, size) {
            Ok(c) => self.credits = c,
            Err(e) => tracing::error!("credits: {e}"),
        }
        if let Some(p) = &self.pointer {
            self.credits.event(p);
        }
        let g = &settings.graphics;
        self.unit =
            abyssal_font::GuiScale::new(size.0, size.1, g.hud_scale, g.inventory_scale).scale;
    }

    /// The slideshow runs (any key goes on).
    pub fn slideshow(&self) -> bool {
        self.slides.as_ref().is_some_and(|s| !s.finished())
    }

    /// Input.
    pub fn event(&mut self, ev: &InputEvent) {
        match ev {
            InputEvent::Key {
                pressed: true,
                repeat: false,
                ..
            }
            | InputEvent::Button {
                button: MouseButton::Left,
                pressed: false,
            } => self.key = true,
            InputEvent::PointerMoved(_) => self.pointer = Some(ev.clone()),
            _ => {}
        }
        // The credits learn where the mouse is before they are shown.
        if !self.slideshow() || matches!(ev, InputEvent::PointerMoved(_)) {
            self.credits.event(ev);
        }
    }

    /// One frame; true when everything was shown.
    pub fn update(&mut self, dt: f32) -> bool {
        self.time += f64::from(dt);
        let key = std::mem::take(&mut self.key);
        if let Some(f) = &mut self.film {
            if f.update(dt) {
                return false;
            }
            self.film = None;
        }
        if self.slideshow() {
            if let Some(s) = &mut self.slides {
                s.update(dt, key);
            }
            return false;
        }
        self.credits.update(dt)
    }

    /// Draws the ending; `cursor`: nothing else draws one.
    pub fn draw(&mut self, list: &mut UiDrawList, cursor: bool) {
        let screen = [0.0, 0.0, list.screen.0 as f32, list.screen.1 as f32];
        list.rect(screen, [0.0, 0.0, 0.0, 1.0]);
        if let Some(f) = &mut self.film {
            f.screen.draw(list);
        } else if self.slideshow() {
            if let Some(s) = &mut self.slides {
                s.draw(list, self.time, self.unit);
            }
            if cursor {
                self.credits.draw_cursor(list);
            }
        } else {
            self.credits.draw(list, cursor);
        }
    }

    /// The parts, for the layout tests.
    #[cfg(test)]
    pub fn parts(&mut self) -> (Option<&mut SlidePlayer>, &mut CampaignEndUi) {
        (self.slides.as_mut(), &mut self.credits)
    }
}

/// The video of the Home & Harbor DLC (`video-playback.md` §8).
struct Film {
    screen: DlcEndingVideo<ClientVideo>,
    videos: Videos,
    path: std::path::PathBuf,
}

impl Film {
    fn new(content: &Content, settings: &Settings) -> Self {
        let folder = content.install_root.join("DLC/Home & Harbor");
        Self {
            screen: DlcEndingVideo::new(),
            videos: Videos::new(settings.language.as_deref()),
            path: folder.join(DLC_ENDING_VIDEO),
        }
    }

    /// One frame; false when it is over, or cannot be shown.
    fn update(&mut self, dt: f32) -> bool {
        let (videos, path) = (&mut self.videos, &self.path);
        let open = || videos.open(path.clone(), 1.0);
        if let Some(reason) = self.screen.update(f64::from(dt), false, open) {
            tracing::error!("{}: {reason}", self.path.display());
        }
        self.screen.phase() != DlcEndingPhase::AfterVideo
    }
}

/// Shows the end of the DLC's story; the round was left and is being saved.
pub fn run_story(
    screens: &mut Screens,
    flow: &mut Flow,
    slides: usize,
    closing: &AtomicBool,
) -> SummaryExit {
    play(screens, &mut Behind::Flow(flow), closing, Some(slides))
}

/// Shows the ending while the flow is in `CampaignEnd`.
pub fn run(screens: &mut Screens, flow: &mut Flow, closing: &AtomicBool) -> SummaryExit {
    screens.steam.campaign_completed();
    play(screens, &mut Behind::Flow(flow), closing, None)
}

/// Shows the ending to a client whose server has ended the campaign (`net-campaign.md` §13.5). The
/// session goes on behind it; a round that begins ends it.
pub fn run_online(screens: &mut Screens, link: &mut Link, closing: &AtomicBool) -> SummaryExit {
    link.tell_steam(&mut screens.steam);
    screens.steam.campaign_completed();
    play(screens, &mut Behind::Server(link), closing, None)
}

/// What goes on behind the ending.
enum Behind<'a> {
    /// The campaign of one player.
    Flow(&'a mut Flow),
    /// A server.
    Server(&'a mut Link),
}

impl Behind<'_> {
    /// Lets it go on. Returns whether the ending is still to be shown.
    fn go_on(&mut self, story: bool) -> bool {
        match self {
            Self::Flow(flow) => {
                flow.poll();
                for e in flow.take_events() {
                    tracing::debug!("flow: {e:?}");
                }
                story || flow.state() == FlowState::CampaignEnd
            }
            Self::Server(link) => {
                let over = link.frame(None);
                !(over == Some(Over::Lost) || link.loading() || link.round_ready())
            }
        }
    }

    fn submarine(&self) -> Option<String> {
        match self {
            Self::Flow(flow) => flow.summary().map(|s| s.header.sub.clone()),
            Self::Server(link) => {
                let campaign = link.session.campaign()?.session()?;
                Some(campaign.archive.session.submarine.clone())
            }
        }
    }

    fn mode(&self) -> SessionMode {
        match self {
            // The last level is no friendly outpost: nothing can be saved here.
            Self::Flow(_) => SessionMode::SinglePlayerCampaign {
                friendly_outpost: false,
                crew_dead: false,
                saving_disallowed: true,
            },
            Self::Server(link) => SessionMode::Multiplayer {
                campaign: true,
                server_owner: link.hosting(),
                // The round is over.
                manage_round: false,
                friendly_outpost: false,
                saving_disallowed: true,
            },
        }
    }

    /// The player leaves the ending.
    fn leave(&mut self, how: Way) {
        let command: FlowCommand<RoundBuilderImpl> = match (&self, how) {
            (Self::Flow(_), Way::On) => FlowCommand::CampaignEndFinished,
            (Self::Flow(_), Way::Menu) => FlowCommand::Quit,
            (Self::Flow(_), Way::Again) => FlowCommand::Reload,
            (Self::Server(_), _) => FlowCommand::Quit,
        };
        match self {
            Self::Flow(flow) => {
                if let Err(e) = flow.command(command) {
                    tracing::warn!("{e}");
                }
            }
            // On is back to the lobby.
            Self::Server(link) if how == Way::Menu => link.leave(),
            Self::Server(_) => {}
        }
    }
}

/// How the player leaves the ending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// It is over.
    On,
    /// To the main menu.
    Menu,
    /// Back to the last save.
    Again,
}

fn play(
    screens: &mut Screens,
    behind: &mut Behind<'_>,
    closing: &AtomicBool,
    story: Option<usize>,
) -> SummaryExit {
    let mut sound = screens.sound.take().unwrap_or_else(|| {
        let mut audio = screens.settings.audio.clone();
        SoundSystem::start(&mut audio, screens.content.sounds.clone())
    });
    // Whatever the round left playing gives way at once.
    let music = if story.is_some() { STORY_MUSIC } else { MUSIC };
    sound.force_music(music, None);
    sound.refresh_music();
    let exit = show(screens, &mut sound, behind, closing, story);
    sound.release_music();
    screens.sound = Some(sound);
    exit
}

fn show(
    screens: &mut Screens,
    sound: &mut SoundSystem,
    behind: &mut Behind<'_>,
    closing: &AtomicBool,
    story: Option<usize>,
) -> SummaryExit {
    let leave = |behind: &mut Behind<'_>, how: Way| {
        // The round of a story is left already.
        if story.is_none() {
            behind.leave(how);
        }
        SummaryExit::Left
    };
    let submarine = behind.submarine();
    let ending = Ending::new(
        &screens.content,
        &screens.settings,
        screens.size,
        submarine.as_deref(),
        story,
    );
    let pause = crate::view::pause::PauseView::new(
        &screens.content,
        &screens.settings,
        Some(screens.settings_path.clone()),
        screens.system.clone(),
        screens.size,
        behind.mode(),
    );
    let (mut ending, mut pause) = match (ending, pause) {
        (Ok(e), Ok(p)) => (e, p),
        (Err(e), _) | (_, Err(e)) => {
            tracing::error!("the end of the campaign: {e}");
            return leave(behind, Way::On);
        }
    };
    if let Some(ev) = screens.input.pointer() {
        ending.event(&ev);
        pause.event(&ev);
    }
    // Nobody watches a scripted run: it goes on after a moment.
    let unattended = screens.view.unattended;
    let mut shown = 0.0f32;
    let rate = screens.rate_hz.clone();
    let mut last = Instant::now();
    let mut next = Instant::now();
    loop {
        if closing.load(Ordering::Relaxed) {
            return SummaryExit::Closed;
        }
        if !behind.go_on(story.is_some()) {
            return SummaryExit::Left;
        }
        loop {
            match screens.input.try_recv() {
                Ok(ev) => {
                    let covered = pause.captures(&ev);
                    let was_open = pause.blocks_input();
                    pause.event(&ev);
                    if let InputEvent::Resized(w, h) = ev
                        && w > 0
                        && h > 0
                    {
                        screens.size = (w, h);
                        ending.resize(&screens.content, &screens.settings, screens.size);
                    }
                    if !covered || matches!(ev, InputEvent::PointerMoved(_)) {
                        ending.event(&ev);
                    }
                    if matches!(
                        ev,
                        InputEvent::Key {
                            key: Key::Escape,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    ) {
                        if was_open {
                            pause.escape(false);
                        } else {
                            pause.toggle();
                        }
                    }
                    if matches!(ev, InputEvent::Focused(false)) && !unattended {
                        pause.focus_lost(false);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return SummaryExit::Closed,
            }
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;
        let frame = pause.update(dt, sound, &screens.proxy);
        sound.update(dt);
        for s in ending.credits.take_sounds() {
            sound.play_ui(s);
        }
        if frame.quit_game {
            let _ = screens.proxy.send_event(super::UserEvent::Exit(None));
            return SummaryExit::Closed;
        }
        let mut how = if frame.quit_to_menu {
            Some(Way::Menu)
        } else if frame.retry {
            Some(Way::Again)
        } else {
            frame.server_lobby.then_some(Way::On)
        };
        if how.is_none() && !pause.pauses_game() {
            shown += dt;
            if ending.update(dt) || (unattended && shown > 2.0) {
                how = Some(Way::On);
            }
        }
        if let Some(how) = how {
            screens.settings = pause.settings().clone();
            return leave(behind, how);
        }
        let mut list = UiDrawList::new(screens.size);
        let mut videos = Vec::new();
        if let Some(f) = &ending.film {
            videos.extend(f.screen.video().and_then(ClientVideo::source));
            f.videos.service(sound.engine());
        }
        ending.draw(&mut list, !pause.blocks_input());
        pause.draw(&mut list);
        pause.draw_cursor(&mut list);
        screens.frames.write(Frame {
            ui: list,
            world: None,
            loading: false,
            videos,
        });
        next += rate.tick();
        let now = Instant::now();
        match next.checked_duration_since(now) {
            Some(w) => std::thread::sleep(w),
            None => next = now,
        }
    }
}

#[cfg(test)]
#[path = "ending_tests.rs"]
mod tests;
