// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client's sound: the output device, volumes from the settings, UI
//! sounds and the menu music player.
//! Rules: `docs/specs/audio.md` §3 (volumes), §4 (UI sounds), §5 (music),
//! §6 (devices). Only the menu music types are chosen so far (no game
//! screen yet); slots 1 and 3–5 come with the game screen.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_audio::{AudioEngine, Category, SoundData, VoiceId};
use abyssal_config::AudioSettings;
use abyssal_content::sounds::MusicClip;
use abyssal_ui::UiSound;

/// A decoded UI sound.
#[derive(Debug, Clone)]
pub struct UiSoundEntry {
    /// `guisoundtype`.
    pub kind: &'static str,
    /// Decoded samples.
    pub data: Arc<SoundData>,
    /// `volume`.
    pub volume: f32,
}

/// A music clip and its file.
#[derive(Debug, Clone)]
pub struct MusicEntry {
    /// The clip's attributes.
    pub clip: MusicClip,
    /// Resolved file.
    pub path: PathBuf,
}

/// Sounds of the enabled packages.
#[derive(Debug, Clone, Default)]
pub struct SoundContent {
    /// UI sounds.
    pub gui: Vec<UiSoundEntry>,
    /// Music clips.
    pub music: Vec<MusicEntry>,
}

/// Re-evaluation period of the music choice (§5.3).
const MUSIC_INTERVAL: f32 = 5.0;
/// Per-step fade factor at the fixed 60 Hz step (§5.5).
const FADE_PER_STEP: f32 = 1.0 / 60.0;
/// Below this gain a fading channel stops (§5.5).
const STOP_GAIN: f32 = 0.01;
/// The fixed step.
const STEP: f32 = 1.0 / 60.0;

/// One music slot (§5.1): target and current clip (indices into the
/// clips), the playing channel and its gain.
#[derive(Debug, Default)]
struct Slot {
    target: Option<usize>,
    current: Option<usize>,
    voice: Option<VoiceId>,
    gain: f32,
}

/// The music player (§5), main track slot only for now.
#[derive(Debug, Default)]
struct MusicPlayer {
    clips: Vec<MusicEntry>,
    bytes: HashMap<PathBuf, Arc<[u8]>>,
    main: Slot,
    timer: f32,
    /// Remembered decode positions for `continuefromprevioustime` (§5.7).
    positions: HashMap<String, u64>,
}

impl MusicPlayer {
    /// The music type of the menu screens (§5.2 rules 2–4; no game screen
    /// exists yet, so always `menu`).
    fn music_type(&self) -> &'static str {
        "menu"
    }

    fn suitable(&self, kind: &str) -> Vec<usize> {
        self.clips
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.clip.kind == kind && c.clip.intensity[0] <= 0.0 && 0.0 <= c.clip.intensity[1]
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Picks the main target (§5.4).
    fn evaluate(&mut self, engine: Option<&AudioEngine>) {
        let kind = self.music_type();
        let suitable = self.suitable(kind);
        if suitable.is_empty() {
            self.main.target = None;
        } else {
            let playing = self.main.voice.is_some();
            let keep = self.main.target.is_some()
                && playing
                && self.main.current.is_some_and(|c| suitable.contains(&c));
            if !keep {
                let others: Vec<usize> = suitable
                    .iter()
                    .copied()
                    .filter(|i| Some(*i) != self.main.current)
                    .collect();
                let pool = if others.is_empty() {
                    &suitable
                } else {
                    &others
                };
                self.main.target = Some(pool[fastrand::usize(..pool.len())]);
            }
        }
        let extra = self
            .main
            .target
            .and_then(|t| self.clips.get(t))
            .map_or(0.0, |c| c.clip.minimum_play.max(0.0));
        self.timer = MUSIC_INTERVAL + extra;
        let _ = engine;
    }

    fn release(&mut self, engine: &AudioEngine) {
        if let Some(voice) = self.main.voice.take() {
            if let Some(clip) = self.main.current.and_then(|c| self.clips.get(c))
                && let Some(pos) = engine.stream_position(voice)
            {
                self.positions
                    .insert(clip.clip.identifier.to_lowercase(), pos);
            }
            engine.stop(voice);
        }
    }

    fn start(&mut self, engine: &AudioEngine, index: usize) {
        let Some(entry) = self.clips.get(index).cloned() else {
            return;
        };
        let bytes = match self.bytes.get(&entry.path) {
            Some(b) => Arc::clone(b),
            None => match std::fs::read(&entry.path) {
                Ok(b) => {
                    let b: Arc<[u8]> = Arc::from(b);
                    self.bytes.insert(entry.path.clone(), Arc::clone(&b));
                    b
                }
                Err(e) => {
                    tracing::error!("{}: {e}", entry.path.display());
                    return;
                }
            },
        };
        let kind = &entry.clip.kind;
        let same_type = self.clips.iter().filter(|c| &c.clip.kind == kind).count();
        let looping = kind == "default" || same_type <= 1;
        let start = if entry.clip.continue_previous {
            self.positions
                .get(&entry.clip.identifier.to_lowercase())
                .copied()
                .unwrap_or(0)
        } else {
            // `startfromrandomtime` needs the clip length; menus do not
            // use it (UNVERIFIED gap, audio.md §5.7).
            0
        };
        tracing::info!(
            "music: {} ({}, from frame {start}, looping {looping})",
            entry.clip.identifier,
            entry.path.display()
        );
        self.main.voice = engine.play_stream(bytes, Category::Music, 0.0, looping, start);
        self.main.current = Some(index);
        self.main.gain = 0.0;
    }

    /// One fixed 60 Hz step (§5.3, §5.5).
    fn step(&mut self, engine: Option<&AudioEngine>) {
        self.timer -= STEP;
        if self.timer <= 0.0 {
            self.evaluate(engine);
        }
        let Some(engine) = engine else { return };
        // A stream that ended without looping forces an evaluation (§5.6).
        if let Some(voice) = self.main.voice
            && engine.stream_finished(voice)
        {
            self.release(engine);
            self.timer = 0.0;
            return;
        }
        match self.main.target {
            Some(t) if self.main.current == Some(t) && self.main.voice.is_some() => {
                let target = self.clips.get(t).map_or(1.0, |c| c.clip.volume);
                self.main.gain += (target - self.main.gain) * FADE_PER_STEP;
                if let Some(v) = self.main.voice {
                    engine.set_voice_gain(v, self.main.gain);
                }
            }
            Some(t) if self.main.voice.is_none() => self.start(engine, t),
            _ => {
                // No target, or a different one: fade the old track out
                // first (a sequential switch, not a crossfade).
                if let Some(v) = self.main.voice {
                    self.main.gain += (0.0 - self.main.gain) * FADE_PER_STEP;
                    engine.set_voice_gain(v, self.main.gain);
                    if self.main.gain < STOP_GAIN {
                        self.release(engine);
                    }
                }
            }
        }
    }

    /// The device was reopened: every channel is gone (§6.4); looping
    /// tracks start again from the beginning (§5.6).
    fn device_changed(&mut self) {
        self.main.voice = None;
        self.main.current = None;
    }

    /// New content: a playing clip that no longer exists stops at once
    /// (§5.11).
    fn set_clips(&mut self, clips: Vec<MusicEntry>, engine: Option<&AudioEngine>) {
        let current = self
            .main
            .current
            .and_then(|c| self.clips.get(c))
            .map(|c| c.clip.identifier.to_lowercase());
        let target = self
            .main
            .target
            .and_then(|t| self.clips.get(t))
            .map(|c| c.clip.identifier.to_lowercase());
        let find = |id: &Option<String>| {
            id.as_ref().and_then(|id| {
                clips
                    .iter()
                    .position(|c| c.clip.identifier.to_lowercase() == *id)
            })
        };
        let new_current = find(&current);
        let new_target = find(&target);
        if current.is_some()
            && (new_current.is_none()
                || new_current.and_then(|i| clips.get(i)).map(|c| &c.path)
                    != self
                        .main
                        .current
                        .and_then(|i| self.clips.get(i))
                        .map(|c| &c.path))
        {
            if let (Some(engine), Some(v)) = (engine, self.main.voice.take()) {
                engine.stop(v);
            }
            self.main.voice = None;
            self.main.current = None;
        } else {
            self.main.current = new_current;
        }
        self.main.target = new_target;
        self.clips = clips;
        self.timer = 0.0;
    }
}

/// The client's audio.
#[derive(Debug, Default)]
pub struct SoundSystem {
    engine: Option<AudioEngine>,
    ui: Vec<UiSoundEntry>,
    music: MusicPlayer,
    /// Volumes in effect (to skip repeated identical updates).
    applied: Option<[f32; 4]>,
    focused: bool,
    muted_on_focus_lost: bool,
    compression: bool,
    accumulator: f32,
    /// Listener state last sent.
    listener: Option<(bool, bool)>,
}

impl SoundSystem {
    /// Opens the output device of the settings (§6.2, §6.3) and applies the
    /// volumes. Without a working device the system stays silent.
    pub fn start(settings: &mut AudioSettings, content: SoundContent) -> Self {
        let mut system = Self {
            ui: content.gui,
            focused: true,
            ..Self::default()
        };
        system.open(settings);
        system
            .music
            .set_clips(content.music, system.engine.as_ref());
        system.apply(settings);
        system
    }

    fn open(&mut self, settings: &mut AudioSettings) {
        self.engine = None;
        let wanted =
            (!settings.output_device.is_empty()).then_some(settings.output_device.as_str());
        // Up to 3 attempts; after a failure the default device (§6.3).
        let mut result = AudioEngine::start(wanted);
        for _ in 0..2 {
            if result.is_ok() {
                break;
            }
            result = AudioEngine::start(None);
        }
        match result {
            Ok(engine) => {
                // The device in use replaces the setting in memory (§6.2).
                if !settings.output_device.eq_ignore_ascii_case(engine.device()) {
                    settings.output_device = engine.device().to_owned();
                }
                self.engine = Some(engine);
            }
            Err(e) => tracing::error!("sound disabled: {e}"),
        }
        self.applied = None;
        self.listener = None;
        self.music.device_changed();
    }

    /// Sets the category volumes and listener flags (§3.3, §3.4).
    pub fn apply(&mut self, a: &AudioSettings) {
        self.muted_on_focus_lost = a.mute_on_focus_lost;
        self.compression = a.dynamic_range_compression;
        let volumes = [
            a.sound_volume,
            a.ui_volume,
            a.music_volume,
            a.voice_chat_volume.min(1.0),
        ];
        if self.applied != Some(volumes)
            && let Some(engine) = &self.engine
        {
            engine.set_gain(Category::Default, volumes[0]);
            engine.set_gain(Category::WaterAmbience, volumes[0]);
            engine.set_gain(Category::Ui, volumes[1]);
            engine.set_gain(Category::Music, volumes[2]);
            engine.set_gain(Category::Voip, volumes[3]);
            self.applied = Some(volumes);
        }
        self.update_listener();
    }

    /// Applies new settings: reopens the device if its name changed
    /// (§6.4), then the volumes.
    pub fn apply_new(&mut self, old: &AudioSettings, new: &mut AudioSettings) {
        if old.output_device != new.output_device {
            self.open(new);
        }
        self.apply(new);
    }

    /// The window gained or lost focus.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.update_listener();
    }

    fn update_listener(&mut self) {
        let state = (self.muted_on_focus_lost && !self.focused, self.compression);
        if self.listener != Some(state)
            && let Some(engine) = &self.engine
        {
            engine.set_listener(state.0, state.1);
            self.listener = Some(state);
        }
    }

    /// Plays a UI sound type: a random active variant at its `volume`
    /// (§4.1).
    pub fn play_ui(&self, sound: UiSound) {
        let Some(engine) = &self.engine else { return };
        let variants: Vec<&UiSoundEntry> = self
            .ui
            .iter()
            .filter(|e| e.kind.eq_ignore_ascii_case(sound.type_name()))
            .collect();
        if variants.is_empty() {
            return;
        }
        let e = variants[fastrand::usize(..variants.len())];
        engine.play(Arc::clone(&e.data), Category::Ui, e.volume, false);
    }

    /// Advances the music by real time in fixed 60 Hz steps (at most
    /// 0.25 s per call, §5.3).
    pub fn update(&mut self, dt: f32) {
        self.accumulator = (self.accumulator + dt).min(0.25);
        while self.accumulator >= STEP {
            self.accumulator -= STEP;
            self.music.step(self.engine.as_ref());
        }
    }

    /// The content changed (mods applied).
    pub fn set_content(&mut self, content: SoundContent) {
        self.ui = content.gui;
        self.music.set_clips(content.music, self.engine.as_ref());
    }
}
