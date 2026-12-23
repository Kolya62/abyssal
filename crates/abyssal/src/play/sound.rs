// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client's sound: the output device, volumes from the settings, UI
//! sounds and the music player.
//! Rules: `docs/specs/audio.md` §3 (volumes), §4 (UI sounds), §5 (music),
//! §6 (devices); `docs/specs/world-audio.md` §14 (game screen music: the
//! type and the noise loop chosen by `view/music.rs`, `default` memory,
//! intensity layers in slots 3–5, muting by world sounds, overrides).

use abyssal_core::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Weak};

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
    /// Every other sounds-file entry with its file, in package then
    /// document order (decoded when the world needs them).
    pub world: Vec<crate::view::audio::bank::WorldEntry>,
    /// What the last round decoded.
    pub decoded: crate::view::audio::bank::KeptSounds,
}

/// The game screen's music state (`world-audio.md` §14.1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameMusic {
    /// Music type chosen by the in-game rules.
    pub kind: String,
    /// Intensity 0…100.
    pub intensity: f32,
    /// Type of the biome's noise loop (§14.2), if one plays here.
    pub noise: Option<String>,
}

/// The types and intensity ranges of the loaded clips.
#[derive(Debug, Clone, Default)]
pub struct MusicTypes(Vec<(String, [f32; 2])>);

impl MusicTypes {
    /// From type (lower case) and intensity range pairs.
    pub fn new(clips: impl IntoIterator<Item = (String, [f32; 2])>) -> Self {
        Self(clips.into_iter().collect())
    }

    /// Some clip has this type.
    pub fn has(&self, kind: &str) -> bool {
        self.0.iter().any(|(k, _)| k == kind)
    }

    /// Some clip of this type fits the intensity.
    pub fn suits(&self, kind: &str, intensity: f32) -> bool {
        self.0
            .iter()
            .any(|(k, r)| k == kind && (r[0]..=r[1]).contains(&intensity))
    }
}

/// Music forced by an event of the game (§14.1), for some seconds or until
/// it is taken back.
#[derive(Debug, Clone, PartialEq)]
struct Override {
    kind: String,
    left: Option<f32>,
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

/// Slot 0 plays the main track, 1 the biome noise loop, 2 the type
/// ambience, 3–5 the intensity layers (§5.1).
const MAIN: usize = 0;
const NOISE: usize = 1;
const AMBIENCE: usize = 2;
const LAYERS: std::ops::Range<usize> = 3..6;

/// The music player (§5, `world-audio.md` §14).
#[derive(Debug, Default)]
struct MusicPlayer {
    clips: Vec<MusicEntry>,
    /// The files of the clips that play: all of
    /// them together are hundreds of megabytes.
    bytes: HashMap<PathBuf, Weak<[u8]>>,
    slots: [Slot; 6],
    timer: f32,
    /// Remembered decode positions for `continuefromprevioustime` (§5.7).
    positions: HashMap<String, u64>,
    /// The game screen's state; `None` on menu screens.
    game: Option<GameMusic>,
    /// The remembered `default` clip (`world-audio.md` §14.5).
    previous_default: Option<usize>,
    /// A world sound mutes the music (`world-audio.md` §14.4).
    muted: bool,
    /// Beats every other type (§14.1).
    forced: Option<Override>,
    /// The game screen was reached: menus play `default` (§5.2).
    played: bool,
}

impl MusicPlayer {
    /// The music type and intensity: a forced one, the game screen's, else
    /// the menus' (§5.2 rules 1–4; no editor or lobby exists yet).
    fn music_type(&self) -> (String, f32) {
        let (kind, intensity) = match &self.game {
            Some(g) => (g.kind.as_str(), g.intensity),
            None if self.played => ("default", 0.0),
            None => ("menu", 0.0),
        };
        let kind = self.forced.as_ref().map_or(kind, |f| &f.kind);
        (kind.to_owned(), intensity)
    }

    /// Clips of a type whose intensity range contains `intensity`.
    fn suitable(&self, kind: &str, intensity: f32) -> Vec<usize> {
        self.clips
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.clip.kind == kind
                    && c.clip.intensity[0] <= intensity
                    && intensity <= c.clip.intensity[1]
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Picks a slot's target (§5.4): keep a playing suitable clip, else
    /// (type `default` in the main slot) the remembered clip without a
    /// suitability check, else a random other one (any one if there is no
    /// other).
    fn choose(&mut self, slot: usize, kind: &str, intensity: f32) {
        let suitable = self.suitable(kind, intensity);
        let s = &self.slots[slot];
        if suitable.is_empty() {
            self.slots[slot].target = None;
            return;
        }
        let keep = s.target.is_some()
            && s.voice.is_some()
            && s.current.is_some_and(|c| suitable.contains(&c));
        if keep {
            return;
        }
        if slot == MAIN && kind == "default" {
            let pick = match self.previous_default {
                Some(p) => p,
                None => {
                    let p = suitable[fastrand::usize(..suitable.len())];
                    self.previous_default = Some(p);
                    p
                }
            };
            self.slots[slot].target = Some(pick);
            return;
        }
        let others: Vec<usize> = suitable
            .iter()
            .copied()
            .filter(|i| Some(*i) != s.current)
            .collect();
        let pool = if others.is_empty() {
            &suitable
        } else {
            &others
        };
        self.slots[slot].target = Some(pool[fastrand::usize(..pool.len())]);
    }

    /// Slot 1 (`world-audio.md` §14.2): the biome's loop, kept while it
    /// fits.
    fn choose_noise(&mut self, intensity: f32) {
        let suitable = self
            .game
            .as_ref()
            .and_then(|g| g.noise.clone())
            .map(|kind| self.suitable(&kind, intensity))
            .unwrap_or_default();
        let s = &mut self.slots[NOISE];
        if suitable.is_empty() {
            s.target = None;
        } else if s.target.is_none() || !s.current.is_some_and(|c| suitable.contains(&c)) {
            s.target = Some(suitable[fastrand::usize(..suitable.len())]);
        }
    }

    /// Slots 3–5 (`world-audio.md` §14.3): intensity layers at the current
    /// intensity (or the main track's forced one) unless it mutes them.
    fn choose_layers(&mut self, intensity: f32) {
        let main = self.slots[MAIN].target.and_then(|t| self.clips.get(t));
        let suitable = match (&self.game, main) {
            (None, _) => Vec::new(),
            (Some(_), Some(m)) if m.clip.mute_intensity => Vec::new(),
            (Some(_), m) => {
                let at = m.and_then(|m| m.clip.force_intensity).unwrap_or(intensity);
                self.suitable("intensity", at)
            }
        };
        for slot in LAYERS {
            if self.slots[slot]
                .target
                .is_some_and(|t| !suitable.contains(&t))
            {
                self.slots[slot].target = None;
            }
        }
        for clip in suitable {
            if self.slots.iter().any(|s| s.target == Some(clip)) {
                continue;
            }
            if let Some(slot) = LAYERS.clone().find(|&k| self.slots[k].target.is_none()) {
                self.slots[slot].target = Some(clip);
            }
        }
    }

    /// Re-evaluates the targets and restarts the timer (§5.3, §5.4).
    fn evaluate(&mut self) {
        let (kind, intensity) = self.music_type();
        if self.game.is_none() {
            // Menus forget the remembered clip at every evaluation (§5.4).
            self.previous_default = None;
        }
        self.choose(MAIN, &kind, intensity);
        self.choose(AMBIENCE, &format!("{kind}ambience"), intensity);
        self.choose_noise(intensity);
        self.choose_layers(intensity);
        let extra = self.slots[MAIN]
            .target
            .and_then(|t| self.clips.get(t))
            .map_or(0.0, |c| c.clip.minimum_play.max(0.0));
        self.timer = MUSIC_INTERVAL + extra;
    }

    fn release(&mut self, engine: &AudioEngine, slot: usize) {
        if let Some(voice) = self.slots[slot].voice.take() {
            if let Some(clip) = self.slots[slot].current.and_then(|c| self.clips.get(c))
                && let Some(pos) = engine.stream_position(voice)
            {
                self.positions
                    .insert(clip.clip.identifier.to_lowercase(), pos);
            }
            engine.stop(voice);
        }
    }

    fn bytes_of(&mut self, path: &PathBuf) -> Option<Arc<[u8]>> {
        if let Some(b) = self.bytes.get(path).and_then(Weak::upgrade) {
            return Some(b);
        }
        self.bytes.retain(|_, b| b.strong_count() > 0);
        match std::fs::read(path) {
            Ok(b) => {
                let b: Arc<[u8]> = Arc::from(b);
                self.bytes.insert(path.clone(), Arc::downgrade(&b));
                Some(b)
            }
            Err(e) => {
                tracing::error!("{}: {e}", path.display());
                None
            }
        }
    }

    fn start(&mut self, engine: &AudioEngine, slot: usize, index: usize) {
        let Some(entry) = self.clips.get(index).cloned() else {
            return;
        };
        let Some(bytes) = self.bytes_of(&entry.path) else {
            return;
        };
        // Slots other than the main one always loop; the main one loops for
        // `default` or a type with a single clip (§5.6).
        let kind = &entry.clip.kind;
        let same_type = self.clips.iter().filter(|c| &c.clip.kind == kind).count();
        let looping = slot != MAIN || kind == "default" || same_type <= 1;
        let start = if entry.clip.continue_previous {
            self.positions
                .get(&entry.clip.identifier.to_lowercase())
                .copied()
                .unwrap_or(0)
        } else if entry.clip.random_start {
            abyssal_audio::ogg_length_frames(&bytes)
                .filter(|n| *n > 0)
                .map_or(0, |n| fastrand::u64(..n))
        } else {
            0
        };
        tracing::info!(
            "music: {} ({}, from frame {start}, looping {looping})",
            entry.clip.identifier,
            entry.path.display()
        );
        // Slot 1 plays in the `default` category (§5.1).
        let category = if slot == NOISE {
            Category::Default
        } else {
            Category::Music
        };
        let s = &mut self.slots[slot];
        s.voice = engine.play_stream(bytes, category, 0.0, looping, start);
        s.current = Some(index);
        s.gain = 0.0;
    }

    /// Target gain of a slot (§5.8): the clip's `volume`, ducked by
    /// sqrt(1 / slots with a target) with `duckvolume`; 0 while a world
    /// sound mutes the music.
    fn target_gain(&self, index: usize) -> f32 {
        let Some(c) = self.clips.get(index) else {
            return 0.0;
        };
        if self.muted {
            return 0.0;
        }
        let active = self
            .slots
            .iter()
            .filter(|s| s.target.is_some())
            .count()
            .max(1);
        if c.clip.duck {
            c.clip.volume * (1.0 / active as f32).sqrt()
        } else {
            c.clip.volume
        }
    }

    /// One fixed 60 Hz step (§5.3, §5.5).
    fn step(&mut self, engine: Option<&AudioEngine>) {
        if let Some(left) = self.forced.as_mut().and_then(|f| f.left.as_mut()) {
            *left -= STEP;
            if *left <= 0.0 {
                self.forced = None;
            }
        }
        self.timer -= STEP;
        if self.timer <= 0.0 {
            self.evaluate();
        }
        let Some(engine) = engine else { return };
        for slot in 0..self.slots.len() {
            self.step_slot(engine, slot);
        }
    }

    fn step_slot(&mut self, engine: &AudioEngine, slot: usize) {
        // A stream that ended without looping forces an evaluation (§5.6).
        if let Some(voice) = self.slots[slot].voice
            && engine.stream_finished(voice)
        {
            self.release(engine, slot);
            self.timer = 0.0;
            return;
        }
        let (target, current, voice) = {
            let s = &self.slots[slot];
            (s.target, s.current, s.voice)
        };
        match target {
            Some(t) if current == Some(t) && voice.is_some() => {
                let goal = self.target_gain(t);
                let s = &mut self.slots[slot];
                s.gain += (goal - s.gain) * FADE_PER_STEP;
                if let Some(v) = s.voice {
                    engine.set_voice_gain(v, s.gain);
                }
            }
            Some(t) if voice.is_none() => self.start(engine, slot, t),
            _ => {
                // No target, or a different one: fade the old track out
                // first (a sequential switch, not a crossfade).
                let s = &mut self.slots[slot];
                if let Some(v) = s.voice {
                    s.gain += (0.0 - s.gain) * FADE_PER_STEP;
                    engine.set_voice_gain(v, s.gain);
                    if s.gain < STOP_GAIN {
                        self.release(engine, slot);
                    }
                }
            }
        }
    }

    /// The device was reopened: every channel is gone (§6.4); looping
    /// tracks start again from the beginning (§5.6).
    fn device_changed(&mut self) {
        for s in &mut self.slots {
            s.voice = None;
            s.current = None;
        }
    }

    /// New content: a playing clip that no longer exists stops at once
    /// (§5.11); indices are remapped by identifier.
    fn set_clips(&mut self, clips: Vec<MusicEntry>, engine: Option<&AudioEngine>) {
        let id_of = |list: &[MusicEntry], i: Option<usize>| {
            i.and_then(|i| list.get(i))
                .map(|c| (c.clip.identifier.to_lowercase(), c.path.clone()))
        };
        let find = |key: &Option<(String, PathBuf)>| {
            key.as_ref().and_then(|(id, path)| {
                clips
                    .iter()
                    .position(|c| c.clip.identifier.to_lowercase() == *id && &c.path == path)
            })
        };
        for slot in 0..self.slots.len() {
            let current = id_of(&self.clips, self.slots[slot].current);
            let target = id_of(&self.clips, self.slots[slot].target);
            let new_current = find(&current);
            if current.is_some() && new_current.is_none() {
                if let (Some(engine), Some(v)) = (engine, self.slots[slot].voice.take()) {
                    engine.stop(v);
                }
                self.slots[slot].voice = None;
            }
            self.slots[slot].current = new_current;
            self.slots[slot].target = find(&target);
        }
        let previous = id_of(&self.clips, self.previous_default);
        self.previous_default = find(&previous);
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

    /// After a device loss the engine moved to the default device; its
    /// name replaces the setting in memory (`audio.md` §6.5). True if it
    /// changed.
    pub fn check_device(&mut self, settings: &mut AudioSettings) -> bool {
        let Some(engine) = &self.engine else {
            return false;
        };
        let current = engine.current_device();
        if current.is_empty() || abyssal_audio::device_matches(&settings.output_device, &current) {
            return false;
        }
        tracing::warn!("audio device lost; now using {current:?}");
        settings.output_device = current;
        true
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

    /// The audio engine, if a device is open (world sounds share it).
    pub fn engine(&self) -> Option<&AudioEngine> {
        self.engine.as_ref()
    }

    /// The game screen's music state, `None` on menu screens
    /// (`world-audio.md` §14.1). A change of type is noticed at the next
    /// re-evaluation (§5.3).
    pub fn set_game_music(&mut self, game: Option<GameMusic>) {
        self.music.played |= game.is_some();
        self.music.game = game;
    }

    /// Forces a music type for `seconds` (`None`: for good), as the end of a
    /// round does (§14.1). Heard from the next re-evaluation on.
    pub fn force_music(&mut self, kind: &str, seconds: Option<f32>) {
        self.music.forced = Some(Override {
            kind: kind.to_owned(),
            left: seconds,
        });
    }

    /// Ends the forced music type.
    pub fn release_music(&mut self) {
        self.music.forced = None;
    }

    /// The music type changed for a reason that should be heard at once:
    /// re-evaluates on the next step (§5.3).
    pub fn refresh_music(&mut self) {
        self.music.timer = 0.0;
    }

    /// What the loaded clips can play.
    pub fn music_types(&self) -> MusicTypes {
        MusicTypes::new(
            self.music
                .clips
                .iter()
                .map(|c| (c.clip.kind.clone(), c.clip.intensity)),
        )
    }

    /// The world is gone: its sounds end, the music plays on.
    pub fn leave_world(&mut self) {
        self.music.muted = false;
        if let Some(e) = &self.engine {
            e.fade_out_world();
        }
    }

    /// Whether a playing world sound mutes the music (§14.4).
    pub fn set_music_muted(&mut self, muted: bool) {
        self.music.muted = muted;
    }

    /// The content changed (mods applied).
    pub fn set_content(&mut self, content: SoundContent) {
        self.ui = content.gui;
        self.music.set_clips(content.music, self.engine.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(kind: &str, range: [f32; 2]) -> MusicEntry {
        let clip = MusicClip {
            identifier: format!("{kind}{}", range[0]),
            kind: kind.to_owned(),
            intensity: range,
            ..MusicClip::default()
        };
        MusicEntry {
            clip,
            path: PathBuf::from(kind),
        }
    }

    fn player() -> MusicPlayer {
        let all = [0.0, 100.0];
        MusicPlayer {
            clips: vec![
                clip("menu", all),
                clip("default", all),
                clip("coldcaverns", all),
                clip("intensity", all),
                clip("intensity", [50.0, 65.0]),
                clip("endround", all),
            ],
            ..MusicPlayer::default()
        }
    }

    fn targets(p: &mut MusicPlayer) -> [Option<usize>; 6] {
        p.evaluate();
        std::array::from_fn(|i| p.slots[i].target)
    }

    /// The noise loop, the layers of the current intensity, and the forced
    /// type of the end of a round, which gives way after its time.
    #[test]
    fn a_round_plays_loop_layers_and_the_end() {
        let mut p = player();
        assert_eq!(targets(&mut p)[..2], [Some(0), None], "menu");
        p.played = true;
        assert_eq!(targets(&mut p)[0], Some(1), "menus after a round");
        p.game = Some(GameMusic {
            kind: "default".to_owned(),
            intensity: 0.0,
            noise: Some("coldcaverns".to_owned()),
        });
        assert_eq!(
            targets(&mut p)[..5],
            [Some(1), Some(2), None, Some(3), None]
        );
        if let Some(g) = &mut p.game {
            g.intensity = 55.0;
            g.noise = None;
        }
        assert_eq!(
            targets(&mut p)[..5],
            [Some(1), None, None, Some(3), Some(4)]
        );
        p.forced = Some(Override {
            kind: "endround".to_owned(),
            left: Some(1.0),
        });
        assert_eq!(targets(&mut p)[0], Some(5));
        for _ in 0..61 {
            p.step(None);
        }
        assert_eq!(targets(&mut p)[0], Some(1));
    }
}
