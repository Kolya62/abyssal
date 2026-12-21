// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The startup intro sequence and the full-screen letterboxed video picture
//! shared with the Home & Harbor ending.
//! Rules: `docs/specs/video-playback.md` §7 (queue, gains, skip, drop,
//! errors), §7.3 step 2 (letterbox).
//!
//! The screen logic is independent of decoding: a video is anything that
//! implements [`ScreenVideo`] (the binary wraps `abyssal-video`'s handle),
//! so the rules are tested with fakes.

use std::collections::VecDeque;

use crate::draw::{TextureKey, UiDrawList};

/// The intro videos in order with their gain factors (§7.1).
// Matches original behaviour: the three startup videos and their audio
// gains relative to B = clamp(soundvolume × 2, 0, 1).
pub const INTRO_VIDEOS: [(&str, f32); 3] = [
    ("Content/SplashScreens/Splash_UTG.webm", 0.5),
    ("Content/SplashScreens/Splash_FF.webm", 1.0),
    ("Content/SplashScreens/Splash_Daedalic.webm", 0.1),
];

/// An intro can be skipped only after this many seconds (§7.3 step 2).
pub const SKIP_DELAY: f64 = 0.5;
/// A finished intro is held until this many seconds after its start
/// (§7.3 step 3).
pub const FINISHED_HOLD: f64 = 1.5;

/// One queued intro.
#[derive(Debug, Clone, PartialEq)]
pub struct IntroEntry {
    /// Path relative to the game folder.
    pub path: &'static str,
    /// Audio gain of the video's sound.
    pub gain: f32,
}

/// Why intros would not be queued at all (§7.1, §7.5).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IntroConditions {
    /// `enablesplashscreen`.
    pub enabled: bool,
    /// `--skip-intro` or `-skipintro` on the command line.
    pub skip_requested: bool,
    /// A run with screenshots or scripted input.
    pub unattended: bool,
    /// An Abyssal-only start that skips the main menu (`--sub`, `--save`).
    pub quick_start: bool,
}

/// The intro queue at startup: empty unless the conditions allow it;
/// gains from `sound_volume` at this moment (§7.1).
pub fn intro_queue(conditions: IntroConditions, sound_volume: f32) -> Vec<IntroEntry> {
    if !conditions.enabled
        || conditions.skip_requested
        || conditions.unattended
        || conditions.quick_start
    {
        return Vec::new();
    }
    let base = if sound_volume.is_finite() {
        (sound_volume * 2.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    INTRO_VIDEOS
        .iter()
        .map(|&(path, factor)| IntroEntry {
            path,
            gain: factor * base,
        })
        .collect()
}

/// Where a screen's video is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenVideoState {
    /// Being opened on a worker: the screen is black.
    Opening,
    /// Playing (§1).
    Playing,
    /// Finished playing.
    Finished,
    /// Could not be opened or played; the reason for the message.
    Failed(String),
}

/// A video as a screen sees it.
pub trait ScreenVideo {
    /// The state now (may pick up a finished open).
    fn poll(&mut self) -> ScreenVideoState;
    /// The display size once open.
    fn display_size(&self) -> Option<(u32, u32)>;
    /// The texture that shows its picture.
    fn texture(&self) -> TextureKey;
    /// Plays it again from the first frame (`video-playback.md` §4.4; the
    /// tutorial panel's loop, §9). Videos that cannot restart ignore it.
    fn restart(&mut self) {}
}

/// The skip input of one update (§7.3 step 2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SkipInput {
    /// Escape, Space or Enter was pressed this update.
    pub key_pressed: bool,
    /// The primary mouse button is held down.
    pub mouse_held: bool,
    /// The window has focus.
    pub focused: bool,
}

/// An intro that failed: `enablesplashscreen` goes off for the session and
/// the queue is emptied (§7.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntroFailure {
    /// The intro's path.
    pub path: &'static str,
    /// What went wrong.
    pub reason: String,
}

#[derive(Debug)]
struct Current<V> {
    entry: IntroEntry,
    video: V,
    /// Seconds (caller's clock) when it started playing.
    started: Option<f64>,
    playing: bool,
}

/// The intro sequence of the startup loading screen.
#[derive(Debug)]
pub struct IntroSequence<V> {
    queue: VecDeque<IntroEntry>,
    current: Option<Current<V>>,
}

impl<V> Default for IntroSequence<V> {
    fn default() -> Self {
        Self {
            queue: VecDeque::new(),
            current: None,
        }
    }
}

impl<V: ScreenVideo> IntroSequence<V> {
    /// A sequence playing `queue` in order.
    pub fn new(queue: Vec<IntroEntry>) -> Self {
        Self {
            queue: queue.into(),
            current: None,
        }
    }

    /// "Intros active": a video is open or the queue is not empty (§7.2).
    pub fn active(&self) -> bool {
        self.current.is_some() || !self.queue.is_empty()
    }

    /// The intro being shown.
    pub fn current(&self) -> Option<&V> {
        self.current.as_ref().map(|c| &c.video)
    }

    /// The intro being shown, mutably.
    pub fn current_mut(&mut self) -> Option<&mut V> {
        self.current.as_mut().map(|c| &mut c.video)
    }

    /// One update at `now` seconds: opens the next intro with `open` when
    /// none is open, applies the skip input, drops a finished intro (§7.3).
    /// Dropping a video (here or in [`IntroSequence::abort`]) is how it is
    /// stopped. A failure empties the queue.
    pub fn update(
        &mut self,
        now: f64,
        input: SkipInput,
        mut open: impl FnMut(&IntroEntry) -> V,
    ) -> Option<IntroFailure> {
        if self.current.is_none() {
            let entry = self.queue.pop_front()?;
            let video = open(&entry);
            self.current = Some(Current {
                entry,
                video,
                started: None,
                playing: false,
            });
        }
        let current = self.current.as_mut()?;
        match current.video.poll() {
            ScreenVideoState::Opening => current.playing = false,
            ScreenVideoState::Failed(reason) => {
                let path = current.entry.path;
                self.abort();
                return Some(IntroFailure { path, reason });
            }
            ScreenVideoState::Playing => {
                current.playing = true;
                let started = *current.started.get_or_insert(now);
                if now - started > SKIP_DELAY
                    && input.focused
                    && (input.key_pressed || input.mouse_held)
                {
                    self.current = None;
                }
            }
            ScreenVideoState::Finished => {
                current.playing = false;
                let started = *current.started.get_or_insert(now);
                if now - started > FINISHED_HOLD {
                    self.current = None;
                }
            }
        }
        None
    }

    /// Drops the open intro and empties the queue (any playback error,
    /// Abyssal deviation 3 of §13).
    pub fn abort(&mut self) {
        self.current = None;
        self.queue.clear();
    }

    /// Draws the intro screen: black, and the playing intro letterboxed
    /// (§7.3 step 2). Black while opening or held after the end (§13 item 6).
    pub fn draw(&self, list: &mut UiDrawList) {
        draw_black(list);
        if let Some(c) = self.current.as_ref().filter(|c| c.playing) {
            draw_letterboxed(list, &c.video);
        }
    }
}

/// Clears the list to black and covers the screen.
pub fn draw_black(list: &mut UiDrawList) {
    list.clear = [0.0, 0.0, 0.0, 1.0];
    let (w, h) = list.screen;
    list.rect([0.0, 0.0, w as f32, h as f32], [0.0, 0.0, 0.0, 1.0]);
}

/// Draws a video's picture letterboxed over the whole screen, tint white.
pub fn draw_letterboxed(list: &mut UiDrawList, video: &impl ScreenVideo) {
    if let Some(size) = video.display_size() {
        let dst = letterbox(size, list.screen);
        list.quad(video.texture(), dst, None, [1.0; 4]);
    }
}

/// The letterbox rectangle of a `video` picture on a `screen` (§7.3 step
/// 2): full width or full height keeping the aspect, centred with integer
/// division.
// Matches original behaviour: float aspect, truncated size, integer centring.
pub fn letterbox(video: (u32, u32), screen: (u32, u32)) -> [f32; 4] {
    let (sw, sh) = (i64::from(screen.0), i64::from(screen.1));
    if video.0 == 0 || video.1 == 0 {
        return [0.0, 0.0, sw as f32, sh as f32];
    }
    let aspect = video.0 as f32 / video.1 as f32;
    let (w, h) = if sh as f32 * aspect > sw as f32 {
        (sw, (sw as f32 / aspect) as i64)
    } else {
        ((sh as f32 * aspect) as i64, sh)
    };
    let x = sw / 2 - w / 2;
    let y = sh / 2 - h / 2;
    [x as f32, y as f32, w as f32, h as f32]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn letterbox_cases() {
        assert_eq!(
            letterbox((1920, 1080), (1920, 1080)),
            [0.0, 0.0, 1920.0, 1080.0]
        );
        assert_eq!(
            letterbox((1920, 1080), (1280, 1024)),
            [0.0, 152.0, 1280.0, 720.0]
        );
        assert_eq!(
            letterbox((1920, 1080), (2560, 1080)),
            [320.0, 0.0, 1920.0, 1080.0]
        );
        // Odd sizes: truncated size, integer centring.
        assert_eq!(
            letterbox((1280, 720), (1001, 999)),
            [0.0, 218.0, 1001.0, 563.0]
        );
        assert_eq!(
            letterbox((1280, 720), (1001, 501)),
            [55.0, 0.0, 890.0, 501.0]
        );
    }

    fn conditions() -> IntroConditions {
        IntroConditions {
            enabled: true,
            ..IntroConditions::default()
        }
    }

    #[test]
    fn queue_order_and_gains() {
        let q = intro_queue(conditions(), 0.3);
        let paths: Vec<&str> = q.iter().map(|e| e.path).collect();
        assert_eq!(paths, INTRO_VIDEOS.map(|v| v.0));
        let gains: Vec<f32> = q.iter().map(|e| e.gain).collect();
        for (g, want) in gains.iter().zip([0.3, 0.6, 0.06]) {
            assert!((g - want).abs() < 1e-6, "{gains:?}");
        }
        let gains: Vec<f32> = intro_queue(conditions(), 0.8)
            .iter()
            .map(|e| e.gain)
            .collect();
        assert_eq!(gains, [0.5, 1.0, 0.1]);
    }

    #[test]
    fn nothing_queued_when_switched_off_or_skipped() {
        for c in [
            IntroConditions::default(),
            IntroConditions {
                skip_requested: true,
                ..conditions()
            },
            IntroConditions {
                unattended: true,
                ..conditions()
            },
            IntroConditions {
                quick_start: true,
                ..conditions()
            },
        ] {
            assert!(intro_queue(c, 0.5).is_empty(), "{c:?}");
        }
    }

    /// A scripted video: its state is set by the test.
    #[derive(Debug, Clone)]
    struct Fake {
        state: Rc<RefCell<ScreenVideoState>>,
        id: u64,
    }

    impl ScreenVideo for Fake {
        fn poll(&mut self) -> ScreenVideoState {
            self.state.borrow().clone()
        }
        fn display_size(&self) -> Option<(u32, u32)> {
            Some((1920, 1080))
        }
        fn texture(&self) -> TextureKey {
            TextureKey::Video(self.id)
        }
    }

    struct Harness {
        seq: IntroSequence<Fake>,
        states: Vec<Rc<RefCell<ScreenVideoState>>>,
        opened: Vec<(&'static str, f32)>,
        /// The state a video has when it is opened.
        initial: ScreenVideoState,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                seq: IntroSequence::new(intro_queue(conditions(), 0.5)),
                states: Vec::new(),
                opened: Vec::new(),
                initial: ScreenVideoState::Playing,
            }
        }

        fn update(&mut self, now: f64, input: SkipInput) -> Option<IntroFailure> {
            let states = &mut self.states;
            let opened = &mut self.opened;
            let initial = self.initial.clone();
            self.seq.update(now, input, |e| {
                let state = Rc::new(RefCell::new(initial.clone()));
                states.push(Rc::clone(&state));
                opened.push((e.path, e.gain));
                Fake {
                    state,
                    id: opened.len() as u64,
                }
            })
        }

        fn set(&self, i: usize, state: ScreenVideoState) {
            *self.states[i].borrow_mut() = state;
        }
    }

    const FOCUSED: SkipInput = SkipInput {
        key_pressed: false,
        mouse_held: false,
        focused: true,
    };
    const KEY: SkipInput = SkipInput {
        key_pressed: true,
        ..FOCUSED
    };

    #[test]
    fn skip_only_after_half_a_second() {
        let mut h = Harness::new();
        h.update(0.0, FOCUSED);
        assert_eq!(h.opened.len(), 1);
        h.update(0.4, KEY);
        assert!(h.seq.current().is_some(), "too early to skip");
        h.update(0.6, KEY);
        assert!(h.seq.current().is_none(), "skipped");
        // The next intro opens on the following update.
        h.update(0.7, FOCUSED);
        assert_eq!(h.opened.len(), 2);
        assert_eq!(h.opened[1].0, INTRO_VIDEOS[1].0);
    }

    #[test]
    fn unfocused_window_ignores_input() {
        let mut h = Harness::new();
        h.update(0.0, FOCUSED);
        h.update(
            1.0,
            SkipInput {
                focused: false,
                ..KEY
            },
        );
        assert!(h.seq.current().is_some());
    }

    #[test]
    fn held_mouse_cuts_every_intro_after_half_a_second() {
        let mut h = Harness::new();
        let held = SkipInput {
            mouse_held: true,
            ..FOCUSED
        };
        // Steps of 1/8 s (exact in binary).
        let mut t = 0.0;
        while h.seq.active() {
            h.update(t, held);
            t += 0.125;
            assert!(t < 10.0);
        }
        assert_eq!(h.opened.len(), 3);
        // Each one is dropped on the first update after 0.5 s (0.625 s),
        // and the next opens on the following update.
        assert_eq!(t, 2.25);
    }

    #[test]
    fn finished_intro_is_dropped_on_the_next_update() {
        let mut h = Harness::new();
        h.update(0.0, FOCUSED);
        h.update(5.0, FOCUSED);
        h.set(0, ScreenVideoState::Finished);
        h.update(5.1, FOCUSED);
        assert!(h.seq.current().is_none());
        h.update(5.2, FOCUSED);
        assert_eq!(h.opened.len(), 2);
    }

    #[test]
    fn short_finished_intro_is_held_until_one_and_a_half_seconds() {
        let mut h = Harness::new();
        h.update(0.0, FOCUSED);
        h.set(0, ScreenVideoState::Finished);
        h.update(1.0, FOCUSED);
        assert!(h.seq.current().is_some());
        let mut list = UiDrawList::new((1920, 1080));
        h.seq.draw(&mut list);
        // Only black while held.
        assert_eq!(list.cmds.len(), 1);
        h.update(1.6, FOCUSED);
        assert!(h.seq.current().is_none());
    }

    #[test]
    fn open_failure_empties_the_queue() {
        let mut h = Harness::new();
        h.update(0.0, FOCUSED);
        h.set(0, ScreenVideoState::Failed("file not found".into()));
        let failure = h.update(0.1, FOCUSED).expect("failure");
        assert_eq!(failure.path, INTRO_VIDEOS[0].0);
        assert_eq!(failure.reason, "file not found");
        assert!(!h.seq.active());
        assert!(h.update(0.2, FOCUSED).is_none());
        assert_eq!(h.opened.len(), 1);
    }

    #[test]
    fn opening_draws_black_and_playing_draws_the_picture() {
        let mut h = Harness::new();
        h.initial = ScreenVideoState::Opening;
        h.update(0.0, FOCUSED);
        h.update(0.1, FOCUSED);
        let mut list = UiDrawList::new((1280, 1024));
        h.seq.draw(&mut list);
        assert_eq!(list.cmds.len(), 1);
        h.set(0, ScreenVideoState::Playing);
        h.update(0.2, FOCUSED);
        let mut list = UiDrawList::new((1280, 1024));
        h.seq.draw(&mut list);
        assert_eq!(list.cmds.len(), 2);
        match &list.cmds[1] {
            crate::DrawCmd::Quad { texture, dst, .. } => {
                assert_eq!(*texture, TextureKey::Video(1));
                assert_eq!(*dst, [0.0, 152.0, 1280.0, 720.0]);
            }
            other => panic!("{other:?}"),
        }
        // The skip delay counts from when it started playing.
        h.update(0.6, KEY);
        assert!(h.seq.current().is_some());
        h.update(0.75, KEY);
        assert!(h.seq.current().is_none());
    }

    #[test]
    fn abort_drops_everything() {
        let mut h = Harness::new();
        h.update(0.0, FOCUSED);
        h.seq.abort();
        assert!(!h.seq.active());
    }
}
