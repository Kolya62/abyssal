// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The startup loading screen on the client thread: content loads on a
//! loader thread while the screen animates; the percentage, fonts, texts
//! and the readout strings arrive through a channel.
//! Rules: docs/specs/loading-screen.md §1–§3, §7, §9, §12–§13.

use abyssal_core::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use abyssal_config::Settings;
use abyssal_font::{FontDef, ResolvedFont};
use abyssal_l10n::{TextLibrary, TextStore};
use abyssal_platform::GameInstall;
use abyssal_ui::screens::intro::{IntroConditions, IntroSequence, SkipInput, intro_queue};
use abyssal_ui::screens::loading::{
    CloseInput, LoadingScreen, PointerState, StartupProgress, should_close,
};
use abyssal_ui::{InputEvent, Key, MouseButton, UiDrawList};
use crossbeam_channel::{Sender, TryRecvError};

use super::Content;
use super::render::Frame;
use super::sound::{SoundContent, SoundSystem};
use super::video::{ClientVideo, Videos};

/// Font slots by name.
type Fonts = Arc<HashMap<&'static str, FontDef>>;

/// An unattended run (screenshots, scripted input) whose loading has not
/// finished by then fails with an error (watchdog).
pub const UNATTENDED_TIMEOUT: Duration = Duration::from_secs(120);

/// What the loader thread reports.
pub enum LoadEvent {
    /// Fonts and texts are available (first UI style and text files).
    Ui {
        /// Font slots.
        fonts: Fonts,
        /// Text files of all enabled packages.
        texts: Arc<TextLibrary>,
    },
    /// The readout's fixed strings (ADR 0018).
    Readout(Vec<String>),
    /// Loading finished.
    Done(Box<anyhow::Result<Content>>),
}

/// Progress reports from `load_content_with` (any thread).
pub struct Reporter {
    tx: Sender<LoadEvent>,
    state: Arc<AtomicU32>,
    counts: Vec<AtomicUsize>,
    totals: Vec<usize>,
    ranges: Vec<(f32, f32)>,
}

impl Reporter {
    /// A reporter writing the state into `state`.
    pub fn new(tx: Sender<LoadEvent>, state: Arc<AtomicU32>) -> Self {
        Self {
            tx,
            state,
            counts: Vec::new(),
            totals: Vec::new(),
            ranges: Vec::new(),
        }
    }

    /// The selected packages' listed file counts, core first, then the
    /// regular packages from the top of the mod list (§3.1).
    pub fn set_packages(&mut self, files: &[usize]) {
        let regular = files.len().saturating_sub(1);
        let map = StartupProgress { regular };
        self.totals = files.to_vec();
        self.counts = files.iter().map(|_| AtomicUsize::new(0)).collect();
        self.ranges = (0..files.len())
            .map(|j| {
                if j == 0 {
                    map.core_range()
                } else {
                    // Regular packages load bottom of the list first.
                    map.regular_range(regular - j)
                }
            })
            .collect();
        self.set_state(StartupProgress::state(0.01));
    }

    /// A file of selected package `j` loaded.
    pub fn file_loaded(&self, j: usize) {
        if let Some(c) = self.counts.get(j) {
            c.fetch_add(1, Ordering::Relaxed);
        }
        let mut p = 0.01;
        for ((count, total), (start, end)) in self.counts.iter().zip(&self.totals).zip(&self.ranges)
        {
            let done = count.load(Ordering::Relaxed);
            p += (end - start) * StartupProgress::file_fraction(done.min(*total), *total);
        }
        self.set_state(StartupProgress::state(p.min(1.0)));
    }

    /// Sets the state (never lower: files finish on several threads).
    pub fn set_state(&self, state: f32) {
        // Positive floats order like their bits.
        self.state
            .fetch_max(state.max(0.0).to_bits(), Ordering::Relaxed);
    }

    /// Fonts and texts became available.
    pub fn early(&self, fonts: &Fonts, texts: &Arc<TextLibrary>) {
        let _ = self.tx.send(LoadEvent::Ui {
            fonts: Arc::clone(fonts),
            texts: Arc::clone(texts),
        });
    }
}

/// How the startup screen behaves.
#[derive(Debug, Clone, Copy)]
pub struct StartupOptions {
    /// Wait for a key at 100 % (the menu; `play --sub` does not, §13).
    pub wait_for_key: bool,
    /// Screenshots or scripted input: never wait, never ask, time out.
    pub unattended: bool,
    /// Start the menu music during the screen (§9).
    pub start_sound: bool,
    /// Test hook (`ABYSSAL_LOADING_SCREENSHOT=1`): stay at 100 % and let
    /// the screenshot count these frames.
    pub hold_for_screenshot: bool,
    /// `--skip-intro` / `-skipintro` (`video-playback.md` §7.5).
    pub skip_intro: bool,
    /// An Abyssal-only start that skips the main menu (`--sub`, `--save`):
    /// no intro videos (`video-playback.md` §7.5).
    pub quick_start: bool,
    /// Test hook (`ABYSSAL_INTRO_SCREENSHOT=1`): play the intros in an
    /// unattended run and let the screenshot count their frames.
    pub intro_screenshot: bool,
}

/// What the screen hands to the next one.
pub struct Started {
    /// The content.
    pub content: Content,
    /// Settings (the picker may have set the language).
    pub settings: Settings,
    /// The window size now.
    pub size: (u32, u32),
    /// The sound system if it was started here.
    pub sound: Option<SoundSystem>,
    /// The screen itself: in-game loads reuse it (`loading-screen.md`
    /// §2.3), and the test mode keeps it up until its round is shown
    /// (ADR 0021 §8).
    pub screen: LoadingScreen,
}

/// Resolves a font slot for the screen.
fn resolve_font(
    fonts: &HashMap<&'static str, FontDef>,
    slot: &str,
    language: &str,
    size: (u32, u32),
    settings: &Settings,
    root: &std::path::Path,
) -> Option<Arc<ResolvedFont>> {
    fonts.get(slot).map(|def| {
        Arc::new(ResolvedFont::resolve(
            def,
            language,
            size.0,
            size.1,
            settings.graphics.text_scale,
            root,
        ))
    })
}

fn tips(store: &TextStore) -> Vec<String> {
    store
        .variants("loadingscreentip")
        .into_iter()
        .map(abyssal_l10n::unescape)
        .collect()
}

/// Runs the startup loading screen until it closes. `Ok(None)`: the
/// window closed.
#[allow(clippy::too_many_arguments)]
pub fn startup(
    install: GameInstall,
    mut settings: Settings,
    settings_path: PathBuf,
    mut size: (u32, u32),
    rate_hz: super::GuiRate,
    input: &super::input_queue::InputQueue,
    frames: &mut super::frames::FrameIn,
    options: StartupOptions,
    closing: &AtomicBool,
) -> anyhow::Result<Option<Started>> {
    let root = install.root.clone();
    let mut screen = LoadingScreen::new(&root, size);
    let state = Arc::new(AtomicU32::new(0f32.to_bits()));
    let (tx, rx) = crossbeam_channel::unbounded();
    {
        let state = Arc::clone(&state);
        let settings = settings.clone();
        std::thread::Builder::new()
            .name("loader".into())
            .spawn(move || {
                let readout = super::readout::read(&install.root);
                let _ = tx.send(LoadEvent::Readout(readout));
                let mut reporter = Reporter::new(tx.clone(), state);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    super::load_content_with(&install, &settings, Some(&mut reporter))
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("content loading panicked")));
                let _ = tx.send(LoadEvent::Done(Box::new(result)));
            })?;
    }
    let rate = rate_hz.clone();
    let wait = options.wait_for_key && !options.unattended;
    let language = |s: &Settings| {
        abyssal_l10n::fluent::effective_language(s.language.as_deref())
            .original
            .to_owned()
    };
    let mut ui_data: Option<(Fonts, Arc<TextLibrary>)> = None;
    let mut content: Option<Content> = None;
    let mut error: Option<String> = None;
    let mut sound: Option<SoundSystem> = None;
    let mut held: HashSet<String> = HashSet::default();
    let mut clicked = false;
    let mut mouse = input.pointer_at();
    let mut focused = true;
    // Intro videos (`video-playback.md` §7): queued now, or after the
    // first-launch language picker when it may be shown (§7.1).
    let mut videos = Videos::new(settings.language.as_deref());
    let mut intro: IntroSequence<ClientVideo> = IntroSequence::default();
    let mut intro_pending =
        options.start_sound && !intro_queue(intro_conditions(&settings, options), 0.0).is_empty();
    let picker_possible = settings.language.is_none()
        && (abyssal_l10n::fluent::detected_system_language().is_none()
            || std::env::var_os("ABYSSAL_LANGUAGE_PICKER").is_some());
    let mut skip_key = false;
    let mut mouse_held = false;
    let started = Instant::now();
    let mut last = Instant::now();
    let mut next = Instant::now();
    loop {
        // The window is closing (also after a screenshot): unattended runs
        // do not read the input channel, so this is how they stop.
        if closing.load(Ordering::Relaxed) {
            return Ok(None);
        }
        // Input: only the close rule and the picker use it (§8). Scripted
        // input is left for the next screen.
        if !options.unattended {
            loop {
                match input.try_recv() {
                    Ok(InputEvent::Resized(w, h)) if w > 0 && h > 0 => {
                        size = (w, h);
                        screen.resize(size);
                    }
                    Ok(InputEvent::Key {
                        key,
                        pressed,
                        code,
                        repeat,
                    }) => {
                        // §7.3 step 2: Escape, Space or Enter skips an intro.
                        // Space arrives as a named key, not a character, so
                        // it is recognised by its physical key code.
                        if pressed && !repeat && is_skip_key(&key, code.as_deref()) {
                            skip_key = true;
                        }
                        let name = code.unwrap_or_else(|| format!("{key:?}"));
                        if pressed {
                            held.insert(name);
                        } else {
                            held.remove(&name);
                        }
                    }
                    Ok(InputEvent::Button {
                        button: MouseButton::Left,
                        pressed,
                    }) => {
                        mouse_held = pressed;
                        if !pressed {
                            clicked = true;
                        }
                    }
                    Ok(InputEvent::PointerMoved(p)) => mouse = p,
                    Ok(InputEvent::Focused(f)) => {
                        focused = f;
                        if let Some(s) = sound.as_mut() {
                            s.set_focused(f);
                        }
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(None),
                }
            }
        }
        // Loader events.
        loop {
            match rx.try_recv() {
                Ok(LoadEvent::Readout(strings)) => screen.set_readout_strings(strings),
                Ok(LoadEvent::Ui { fonts, texts }) => {
                    apply_ui(
                        &mut screen,
                        &fonts,
                        &texts,
                        &language(&settings),
                        size,
                        &settings,
                        &root,
                    );
                    ui_data = Some((fonts, texts));
                }
                Ok(LoadEvent::Done(result)) => match *result {
                    Ok(c) => {
                        // First launch without a usable language (§7):
                        // never in unattended runs.
                        if settings.language.is_none()
                            && !options.unattended
                            && (abyssal_l10n::fluent::detected_system_language().is_none()
                                || std::env::var_os("ABYSSAL_LANGUAGE_PICKER").is_some())
                        {
                            screen.show_picker(c.texts.languages());
                        }
                        if options.start_sound && !screen.picker_shown() {
                            start_sound(&mut sound, &mut settings, c.sounds.clone());
                        }
                        content = Some(c);
                    }
                    Err(e) => error = Some(format!("{e:#}")),
                },
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        if let Some(e) = &error {
            // §12: the screen stays with the error until a key or click
            // quits (unattended: at once); not while intros play.
            if options.unattended || (!intro.active() && (clicked || !held.is_empty())) {
                anyhow::bail!("{e}");
            }
        }
        // Picker clicks (§7).
        if screen.picker_shown()
            && let Some(id) = screen.picker_click(PointerState { mouse, clicked })
        {
            settings.language = Some(id);
            if let Err(e) = settings.save(&settings_path) {
                tracing::error!("{e}");
            }
            if let Some((fonts, files)) = &ui_data {
                let lang = language(&settings);
                apply_ui(&mut screen, fonts, files, &lang, size, &settings, &root);
                screen.repick_tip(&tips(&files.store(&lang)));
            }
            clicked = false;
            if options.start_sound
                && let Some(c) = content.as_mut()
            {
                start_sound(&mut sound, &mut settings, c.sounds.clone());
            }
        }
        // §7.1: queue the intros once no language picker can come first.
        if intro_pending
            && !screen.picker_shown()
            && (!picker_possible || content.is_some() || settings.language.is_some())
        {
            intro_pending = false;
            let queue = intro_queue(
                intro_conditions(&settings, options),
                settings.audio.sound_volume,
            );
            if !queue.is_empty() {
                if sound.is_none() {
                    // The sound system starts before content loading ends
                    // (§7.1); the content's sounds follow when loaded.
                    let early = content
                        .as_ref()
                        .map(|c| c.sounds.clone())
                        .unwrap_or_default();
                    start_sound(&mut sound, &mut settings, early);
                }
                intro = IntroSequence::new(queue);
            }
        }
        if intro.active() {
            let input = SkipInput {
                key_pressed: skip_key,
                mouse_held,
                focused,
            };
            let root = &root;
            let now = started.elapsed().as_secs_f64();
            if let Some(failure) =
                intro.update(now, input, |e| videos.open(root.join(e.path), e.gain))
            {
                // §7.4: intros off for this session (saved only when the
                // settings are saved), queue emptied.
                settings.diagnostics.enable_splash_screen = false;
                let path = root.join(failure.path).display().to_string();
                tracing::error!(
                    "{}",
                    videos.message(
                        "video-open-failed",
                        &[("path", &path), ("reason", &failure.reason)]
                    )
                );
                tracing::error!(
                    "{}",
                    videos.message("video-intro-failed", &[("path", &path)])
                );
            }
            if let Some(v) = intro.current() {
                videos.report(v);
            }
            if intro.active() {
                // The close rule and the error exit ignore input used to
                // skip intros.
                clicked = false;
            }
        }
        skip_key = false;
        videos.service(sound.as_ref().and_then(SoundSystem::engine));
        let mut s = f32::from_bits(state.load(Ordering::Relaxed));
        if content.is_some() && !screen.picker_shown() {
            s = 100.0;
        }
        screen.state = s;
        let now = Instant::now();
        let dt = now.duration_since(last);
        last = now;
        // §7.2: the music is not updated while intros are active.
        if let Some(snd) = sound.as_mut().filter(|_| !intro.active()) {
            snd.update(dt.as_secs_f32());
        }
        // One tick at most per frame; the close rule runs in ticks (§2.1).
        if screen.clock.frame(dt.as_secs_f64()) {
            let close = should_close(
                screen.state,
                wait,
                CloseInput {
                    key_held: !held.is_empty(),
                    clicked,
                    focused,
                },
            );
            clicked = false;
            // §7.2: the screen cannot close while intros are active.
            if close
                && !intro.active()
                && !options.hold_for_screenshot
                && error.is_none()
                && let Some(content) = content.take()
            {
                return Ok(Some(Started {
                    content,
                    settings,
                    size,
                    sound,
                    screen,
                }));
            }
        }
        if options.unattended && started.elapsed() > UNATTENDED_TIMEOUT {
            anyhow::bail!(
                "loading did not finish in {} s",
                UNATTENDED_TIMEOUT.as_secs()
            );
        }
        let mut list = UiDrawList::new(size);
        // §7.2: while intros are active only the intro is drawn.
        if intro.active() && settings.diagnostics.enable_splash_screen {
            intro.draw(&mut list);
            frames.write(Frame {
                ui: list,
                world: None,
                loading: !options.intro_screenshot,
                videos: intro
                    .current()
                    .and_then(ClientVideo::source)
                    .into_iter()
                    .collect(),
            });
            next += rate.tick();
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(w) => std::thread::sleep(w),
                None => next = now,
            }
            continue;
        }
        screen.draw(&mut list, mouse);
        if let Some(e) = &error {
            draw_error(
                &mut list,
                &ui_data,
                &language(&settings),
                size,
                &settings,
                &root,
                e,
            );
        }
        frames.write(Frame {
            ui: list,
            world: None,
            // Screenshots count only the next screen's frames, unless the
            // test hook holds this one at 100 %.
            loading: !(options.hold_for_screenshot && screen.state >= 100.0),
            videos: Vec::new(),
        });
        next += rate.tick();
        let now = Instant::now();
        match next.checked_duration_since(now) {
            Some(w) => std::thread::sleep(w),
            None => next = now,
        }
    }
}

/// Whether intros may be queued (`video-playback.md` §7.1, §7.5).
fn intro_conditions(settings: &Settings, options: StartupOptions) -> IntroConditions {
    IntroConditions {
        enabled: settings.diagnostics.enable_splash_screen,
        skip_requested: options.skip_intro,
        unattended: options.unattended && !options.intro_screenshot,
        quick_start: options.quick_start || !options.start_sound,
    }
}

/// Starts the sound system with `sounds`, or gives an already started one
/// (started early for the intros) its content.
fn start_sound(sound: &mut Option<SoundSystem>, settings: &mut Settings, sounds: SoundContent) {
    match sound {
        Some(s) => s.set_content(sounds),
        None => *sound = Some(SoundSystem::start(&mut settings.audio, sounds)),
    }
}

/// How an in-game load ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundLoad {
    /// The round was shown: the flow runs it.
    Shown,
    /// The flow left the load (the build failed: main menu).
    Left,
    /// The window closed.
    Closed,
}

/// The in-game loading screen of a round build (`loading-screen.md` §2.3,
/// ADR 0021 §4 "Progress", §5): no percentage while the build job runs,
/// 100 once the round is installed, then the close rule (a key in the
/// campaign; never in unattended runs, whose input is left for the game).
/// `open` = open it anew (new tip and background); the test mode keeps the
/// startup screen as it is.
pub fn round(
    screens: &mut super::flow::Screens,
    flow: &mut super::flow::Flow,
    screen: &mut LoadingScreen,
    open: bool,
    wait_for_key: bool,
    closing: &AtomicBool,
) -> RoundLoad {
    use super::flow::FlowState;
    let unattended = screens.view.unattended;
    let wait = wait_for_key && !unattended;
    if open {
        open_screen(screens, screen, wait);
    }
    let rate = screens.rate_hz.clone();
    let mut held: HashSet<String> = HashSet::default();
    let mut clicked = false;
    let mut focused = true;
    let mut mouse = screens.input.pointer_at();
    let mut last = Instant::now();
    let mut next = Instant::now();
    loop {
        if closing.load(Ordering::Relaxed) {
            return RoundLoad::Closed;
        }
        flow.poll();
        let ready = match flow.state() {
            FlowState::LoadingRound { ready, .. } => ready,
            _ => return RoundLoad::Left,
        };
        if !unattended {
            loop {
                match screens.input.try_recv() {
                    Ok(InputEvent::Resized(w, h)) if w > 0 && h > 0 => {
                        screens.size = (w, h);
                        screen.resize(screens.size);
                    }
                    Ok(InputEvent::Key {
                        key, pressed, code, ..
                    }) => {
                        let name = code.unwrap_or_else(|| format!("{key:?}"));
                        if pressed {
                            held.insert(name);
                        } else {
                            held.remove(&name);
                        }
                    }
                    Ok(InputEvent::Button {
                        button: MouseButton::Left,
                        pressed: false,
                    }) => clicked = true,
                    Ok(InputEvent::PointerMoved(p)) => mouse = p,
                    Ok(InputEvent::Focused(f)) => focused = f,
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return RoundLoad::Closed,
                }
            }
        }
        if ready {
            // The round is installed and the scene follows at once
            // (`loading-screen.md` §2.3 step 4).
            screen.state = 100.0;
        }
        let now = Instant::now();
        let dt = now.duration_since(last);
        last = now;
        if let Some(s) = &mut screens.sound {
            s.update(dt.as_secs_f32());
        }
        if screen.clock.frame(dt.as_secs_f64()) && ready {
            let close = should_close(
                screen.state,
                wait,
                CloseInput {
                    key_held: !held.is_empty(),
                    clicked,
                    focused,
                },
            );
            clicked = false;
            if close {
                return match flow.command(super::flow::FlowCommand::RoundShown) {
                    Ok(()) => RoundLoad::Shown,
                    Err(e) => {
                        tracing::warn!("{e}");
                        RoundLoad::Left
                    }
                };
            }
        }
        let mut list = UiDrawList::new(screens.size);
        screen.draw(&mut list, mouse);
        screens.frames.write(Frame {
            ui: list,
            world: None,
            loading: true,
            videos: Vec::new(),
        });
        next += rate.tick();
        let now = Instant::now();
        match next.checked_duration_since(now) {
            Some(w) => std::thread::sleep(w),
            None => next = now,
        }
    }
}

/// Shows the screen until `job` is done; `None` if the window closed.
pub fn wait_for<T>(
    screens: &mut super::flow::Screens,
    screen: &mut LoadingScreen,
    closing: &AtomicBool,
    job: std::thread::JoinHandle<T>,
) -> Option<std::thread::Result<T>> {
    open_screen(screens, screen, false);
    let rate = screens.rate_hz.clone();
    let (mut last, mut mouse) = (Instant::now(), screens.input.pointer_at());
    while !job.is_finished() {
        if closing.load(Ordering::Relaxed) {
            return None;
        }
        // Scripted input is for the next screen.
        while !screens.view.unattended {
            match screens.input.try_recv() {
                Ok(InputEvent::Resized(w, h)) if w > 0 && h > 0 => {
                    screens.size = (w, h);
                    screen.resize(screens.size);
                }
                Ok(InputEvent::PointerMoved(p)) => mouse = p,
                Err(TryRecvError::Empty) => break,
                Ok(_) => {}
                Err(TryRecvError::Disconnected) => return None,
            }
        }
        let dt = last.elapsed();
        last = Instant::now();
        if let Some(s) = &mut screens.sound {
            s.update(dt.as_secs_f32());
        }
        screen.clock.frame(dt.as_secs_f64());
        let mut list = UiDrawList::new(screens.size);
        screen.draw(&mut list, mouse);
        screens.frames.write(Frame {
            ui: list,
            world: None,
            loading: true,
            videos: Vec::new(),
        });
        std::thread::sleep(rate.tick());
    }
    Some(job.join())
}

/// Opens the screen anew for a round that is built outside the flow.
pub fn open_for_round(screens: &super::flow::Screens, screen: &mut LoadingScreen) {
    open_screen(screens, screen, false);
}

fn open_screen(screens: &super::flow::Screens, screen: &mut LoadingScreen, wait: bool) {
    let language = abyssal_l10n::fluent::effective_language(screens.settings.language.as_deref())
        .original
        .to_owned();
    let content = &screens.content;
    apply_ui(
        screen,
        &content.fonts,
        &content.texts,
        &language,
        screens.size,
        &screens.settings,
        &content.install_root,
    );
    // Open first: opening clears the previous tip (loading-screen §2.3),
    // then the round's new tip is picked.
    screen.open_for_round(wait, None);
    screen.repick_tip(&tips(&content.texts.store(&language)));
}

/// Fonts, status texts and tips for `language`.
fn apply_ui(
    screen: &mut LoadingScreen,
    fonts: &HashMap<&'static str, FontDef>,
    texts: &TextLibrary,
    language: &str,
    size: (u32, u32),
    settings: &Settings,
    root: &std::path::Path,
) {
    screen.set_fonts(
        resolve_font(fonts, "LargeFont", language, size, settings, root),
        resolve_font(fonts, "Font", language, size, settings, root),
    );
    let store = texts.store(language);
    let text = |key: &str| {
        store
            .get(key)
            .map(abyssal_l10n::unescape)
            .unwrap_or_default()
    };
    screen.set_status_texts(&text("loading"), &text("pressanykey"));
    screen.offer_tips(&tips(&store));
}

/// A loading error, under the status line (§12; Abyssal shows the text
/// itself instead of a message box).
fn draw_error(
    list: &mut UiDrawList,
    ui: &Option<(Fonts, Arc<TextLibrary>)>,
    language: &str,
    size: (u32, u32),
    settings: &Settings,
    root: &std::path::Path,
    error: &str,
) {
    let Some((fonts, _)) = ui else { return };
    let Some(font) = resolve_font(fonts, "Font", language, size, settings, root) else {
        return;
    };
    let (w, h) = (size.0 as f32, size.1 as f32);
    list.rect([0.04 * w, 0.4 * h, 0.5 * w, 0.2 * h], [0.0, 0.0, 0.0, 0.8]);
    list.text(
        font,
        error.to_owned(),
        [0.05 * w, 0.41 * h],
        [1.0, 0.4, 0.4, 1.0],
    );
}

/// An intro skip key (`video-playback.md` §7.3 step 2): Escape, Enter or
/// Space (by its physical code or as a typed space).
fn is_skip_key(key: &Key, code: Option<&str>) -> bool {
    matches!(key, Key::Escape | Key::Enter)
        || matches!(key, Key::Character(c) if c == " ")
        || code == Some("Space")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_startup(
        root: &std::path::Path,
        options: StartupOptions,
        closing: &AtomicBool,
    ) -> anyhow::Result<Option<Started>> {
        let install = GameInstall {
            root: root.to_path_buf(),
            source: abyssal_platform::InstallSource::Explicit,
        };
        let (_tx, rx) = crossbeam_channel::unbounded();
        let (mut frames, _out) = crate::play::frames::frames();
        startup(
            install,
            Settings::default(),
            std::env::temp_dir().join("abyssal-loading-test.toml"),
            (640, 360),
            crate::play::GuiRate::new(240),
            &crate::play::input_queue::InputQueue::new(rx),
            &mut frames,
            options,
            closing,
        )
    }

    const UNATTENDED: StartupOptions = StartupOptions {
        wait_for_key: true,
        unattended: true,
        start_sound: false,
        hold_for_screenshot: true,
        skip_intro: false,
        quick_start: false,
        intro_screenshot: false,
    };

    #[test]
    fn space_escape_and_enter_skip_an_intro() {
        use abyssal_ui::Key;
        // winit reports Space as a named key: our key name is `Other`, the
        // physical code is "Space".
        assert!(is_skip_key(
            &Key::Other("Named(Space)".into()),
            Some("Space")
        ));
        assert!(is_skip_key(&Key::Escape, Some("Escape")));
        assert!(is_skip_key(&Key::Enter, None));
        assert!(!is_skip_key(&Key::Character("a".into()), Some("KeyA")));
    }

    /// A broken install ends an unattended start with an error at once
    /// instead of a screen that never closes.
    #[test]
    fn broken_install_fails_fast_when_unattended() {
        let started = Instant::now();
        let result = run_startup(
            std::path::Path::new("/nonexistent-abyssal-install"),
            UNATTENDED,
            &AtomicBool::new(false),
        );
        assert!(result.is_err());
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    /// The closing flag stops the screen even when it holds at 100 % and
    /// reads no input (the hang after a loading-screen screenshot).
    #[test]
    fn closing_stops_a_held_screen() {
        let closing = AtomicBool::new(true);
        let started = Instant::now();
        let result = run_startup(std::path::Path::new("/nonexistent"), UNATTENDED, &closing);
        assert!(matches!(result, Ok(None)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// With the install: an unattended `play` start reaches the next
    /// screen within seconds, and a held one stops when closing.
    #[test]
    #[ignore = "needs ABYSSAL_GAME_DIR"]
    fn install_startup_finishes_promptly() {
        let dir = std::env::var("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR");
        let started = Instant::now();
        let options = StartupOptions {
            hold_for_screenshot: false,
            ..UNATTENDED
        };
        let result = run_startup(std::path::Path::new(&dir), options, &AtomicBool::new(false));
        assert!(matches!(result, Ok(Some(_))), "{:?}", result.err());
        assert!(started.elapsed() < Duration::from_secs(60));
    }

    #[test]
    fn reporter_maps_files_to_1_to_70() {
        let (tx, _rx) = crossbeam_channel::unbounded();
        let state = Arc::new(AtomicU32::new(0));
        let mut r = Reporter::new(tx, Arc::clone(&state));
        r.set_packages(&[4, 2, 2]);
        let get = || f32::from_bits(state.load(Ordering::Relaxed));
        assert!((get() - 1.69).abs() < 1e-4);
        for _ in 0..4 {
            r.file_loaded(0);
        }
        // Core done: p = 0.34.
        assert!((get() - StartupProgress::state(0.34)).abs() < 1e-3);
        for j in [1, 1, 2, 2] {
            r.file_loaded(j);
        }
        assert!((get() - 70.0).abs() < 1e-3);
        // Never decreases.
        r.set_state(10.0);
        assert!((get() - 70.0).abs() < 1e-3);
    }
}
