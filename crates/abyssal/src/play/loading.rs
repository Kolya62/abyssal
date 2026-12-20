// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The startup loading screen on the client thread: content loads on a
//! loader thread while the screen animates; the percentage, fonts, texts
//! and the readout strings arrive through a channel.
//! Rules: docs/specs/loading-screen.md §1–§3, §7, §9, §12–§13.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use abyssal_config::Settings;
use abyssal_font::{FontDef, ResolvedFont};
use abyssal_l10n::{TextFile, TextStore};
use abyssal_platform::GameInstall;
use abyssal_ui::screens::loading::{
    CloseInput, LoadingScreen, PointerState, StartupProgress, should_close,
};
use abyssal_ui::{InputEvent, MouseButton, UiDrawList};
use crossbeam_channel::{Receiver, Sender, TryRecvError};

use super::Content;
use super::render::Frame;
use super::sound::SoundSystem;

/// An unattended run (screenshots, scripted input) whose loading has not
/// finished by then fails with an error (watchdog).
pub const UNATTENDED_TIMEOUT: Duration = Duration::from_secs(120);

/// What the loader thread reports.
pub enum LoadEvent {
    /// Fonts and texts are available (first UI style and text files).
    Ui {
        /// Font slots.
        fonts: HashMap<&'static str, FontDef>,
        /// Text files of all enabled packages.
        text_files: Vec<TextFile>,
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
    pub fn early(&self, fonts: &HashMap<&'static str, FontDef>, text_files: &[TextFile]) {
        let _ = self.tx.send(LoadEvent::Ui {
            fonts: fonts.clone(),
            text_files: text_files.to_vec(),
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
    rate_hz: u32,
    input: &Receiver<InputEvent>,
    frames: &mut triple_buffer::Input<Frame>,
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
    let tick = Duration::from_secs_f64(1.0 / f64::from(rate_hz.max(1)));
    let wait = options.wait_for_key && !options.unattended;
    let language = |s: &Settings| {
        abyssal_l10n::fluent::effective_language(s.language.as_deref())
            .original
            .to_owned()
    };
    let mut ui_data: Option<(HashMap<&'static str, FontDef>, Vec<TextFile>)> = None;
    let mut content: Option<Content> = None;
    let mut error: Option<String> = None;
    let mut sound: Option<SoundSystem> = None;
    let mut held: HashSet<String> = HashSet::new();
    let mut clicked = false;
    let mut mouse = [0.0f32; 2];
    let mut focused = true;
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
                Ok(LoadEvent::Ui { fonts, text_files }) => {
                    apply_ui(
                        &mut screen,
                        &fonts,
                        &text_files,
                        &language(&settings),
                        size,
                        &settings,
                        &root,
                    );
                    ui_data = Some((fonts, text_files));
                }
                Ok(LoadEvent::Done(result)) => match *result {
                    Ok(mut c) => {
                        // First launch without a usable language (§7):
                        // never in unattended runs.
                        if settings.language.is_none()
                            && !options.unattended
                            && (abyssal_l10n::fluent::detected_system_language().is_none()
                                || std::env::var_os("ABYSSAL_LANGUAGE_PICKER").is_some())
                        {
                            let entries = abyssal_l10n::languages(&c.text_files)
                                .into_iter()
                                .map(|(id, info)| (id, info.translated_name))
                                .collect();
                            screen.show_picker(entries);
                        }
                        if options.start_sound && !screen.picker_shown() {
                            sound = Some(SoundSystem::start(
                                &mut settings.audio,
                                std::mem::take(&mut c.sounds),
                            ));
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
            // quits (unattended: at once).
            if options.unattended || clicked || !held.is_empty() {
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
                screen.repick_tip(&tips(&TextStore::build(files, &lang)));
            }
            clicked = false;
            if options.start_sound
                && let Some(c) = content.as_mut()
            {
                sound = Some(SoundSystem::start(
                    &mut settings.audio,
                    std::mem::take(&mut c.sounds),
                ));
            }
        }
        let mut s = f32::from_bits(state.load(Ordering::Relaxed));
        if content.is_some() && !screen.picker_shown() {
            s = 100.0;
        }
        screen.state = s;
        let now = Instant::now();
        let dt = now.duration_since(last);
        last = now;
        if let Some(snd) = sound.as_mut() {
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
            if close
                && !options.hold_for_screenshot
                && error.is_none()
                && let Some(content) = content.take()
            {
                return Ok(Some(Started {
                    content,
                    settings,
                    size,
                    sound,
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
        });
        next += tick;
        let now = Instant::now();
        match next.checked_duration_since(now) {
            Some(w) => std::thread::sleep(w),
            None => next = now,
        }
    }
}

/// Fonts, status texts and tips for `language`.
fn apply_ui(
    screen: &mut LoadingScreen,
    fonts: &HashMap<&'static str, FontDef>,
    text_files: &[TextFile],
    language: &str,
    size: (u32, u32),
    settings: &Settings,
    root: &std::path::Path,
) {
    screen.set_fonts(
        resolve_font(fonts, "LargeFont", language, size, settings, root),
        resolve_font(fonts, "Font", language, size, settings, root),
    );
    let store = TextStore::build(text_files, language);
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
    ui: &Option<(HashMap<&'static str, FontDef>, Vec<TextFile>)>,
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
        let (mut frames, _out) = triple_buffer::triple_buffer(&Frame::default());
        startup(
            install,
            Settings::default(),
            std::env::temp_dir().join("abyssal-loading-test.toml"),
            (640, 360),
            240,
            &rx,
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
    };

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
