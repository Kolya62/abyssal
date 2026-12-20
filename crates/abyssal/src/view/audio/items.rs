// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item component sounds: selection modes, the single loop per component,
//! one-shots that follow the item, the per-update driver and the stop
//! rules, plus the powered components' power-on sound.
//! Rules: `docs/specs/world-audio.md` §5.4–§5.5, §6.2–§6.6, §6.7 (Powered).

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_audio::VoiceId;
use abyssal_content::round_sound::{ActionType, ComponentSounds, RoundSound, SelectionMode};

use super::bank::Decoder;
use super::out::{Output, Play};
use super::{Cx, round_pitch};

/// Below this an item sound is not started or kept (§6.3).
// Matches original behaviour: effective gain ≤ 0.0001 is silent.
const MIN_GAIN: f32 = 0.0001;
/// A loop (re)starts at this gain and fades in (§6.3).
// Matches original behaviour: item loops start at gain 0.01.
const LOOP_START_GAIN: f32 = 0.01;
/// Gain change of a playing loop per update (§6.4).
// Matches original behaviour: ≤ 0.1 per item update.
const LOOP_GAIN_STEP: f32 = 0.1;
/// Muffling of a playing loop is re-decided this often (§6.4).
// Matches original behaviour: every 0.2 s of game time.
const MUFFLE_RECHECK: f32 = 0.2;
/// Active time before `OnActive` plays (§6.2).
// Matches original behaviour: active timer > 0.02 s.
const ACTIVE_DELAY: f32 = 0.02;
/// Voltage below which a power-on sound may play again (§6.7).
// Matches original behaviour: voltage < 0.1 re-arms the power-on sound.
const POWER_OFF_VOLTAGE: f32 = 0.1;

/// The item a component belongs to, as this update sees it.
pub struct ItemEnv<'a> {
    /// The item's entity id (`ItemSpecific` selection).
    pub item_id: u16,
    /// World position.
    pub position: [f32; 2],
    /// Current hull (graph index), the hull guess.
    pub hull: Option<usize>,
    /// Submarine index.
    pub sub: Option<usize>,
    /// Effective gain of a sound for this component (§5.4).
    pub gain: &'a dyn Fn(&RoundSound) -> f32,
}

/// Effective gain from a volume property value (§5.4 steps 4–5): `None` =
/// property not found → 0; non-finite → 0.
pub fn property_gain(volume: f32, value: Option<f32>) -> f32 {
    match value {
        None => 0.0,
        Some(v) => {
            let g = v * volume;
            if g.is_finite() {
                g.clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Loop {
    kind: ActionType,
    index: usize,
}

/// Sound state of one item component.
#[derive(Debug)]
pub struct ComponentState {
    /// The component's sounds.
    pub defs: Arc<ComponentSounds>,
    current: Option<Loop>,
    channel: Option<(VoiceId, PathBuf)>,
    one_shots: Vec<VoiceId>,
    muffle_timer: f32,
    active_timer: f32,
    was_active: bool,
    /// Used this update (`OnUse` loops stop otherwise).
    pub used: bool,
    /// Secondary-used this update.
    pub secondary_used: bool,
    power_on_played: bool,
}

impl ComponentState {
    /// A component with no sound playing.
    pub fn new(defs: Arc<ComponentSounds>) -> Self {
        Self {
            defs,
            current: None,
            channel: None,
            one_shots: Vec::new(),
            muffle_timer: 0.0,
            active_timer: 0.0,
            was_active: false,
            used: false,
            secondary_used: false,
            power_on_played: false,
        }
    }

    fn sound(&self, l: &Loop) -> Option<&abyssal_content::round_sound::ItemSound> {
        self.defs.group(l.kind)?.sounds.get(l.index)
    }

    /// Whether a loop channel is playing.
    pub fn loop_playing(&self, out: &dyn Output) -> bool {
        self.channel.as_ref().is_some_and(|(v, _)| out.playing(*v))
    }

    /// The current loop's type, if any.
    #[cfg(test)]
    pub fn current_loop(&self) -> Option<ActionType> {
        self.current.as_ref().map(|l| l.kind)
    }

    /// One-shots still in flight.
    #[cfg(test)]
    pub fn one_shots(&self) -> &[VoiceId] {
        &self.one_shots
    }

    /// Plays a type (§6.3). `user` = the user's entity id.
    #[allow(clippy::too_many_arguments)]
    pub fn play(
        &mut self,
        kind: ActionType,
        user: Option<u16>,
        env: &ItemEnv<'_>,
        cx: &Cx<'_>,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        let Some(group) = self.defs.group(kind) else {
            return;
        };
        let (mode, count) = (group.mode, group.sounds.len());
        if count == 0 {
            return;
        }
        if let Some(current) = self.current.clone() {
            self.maintain_loop(&current, kind, mode, env, cx, out, decoder, rng);
            return;
        }
        if self.loop_playing(out) {
            return;
        }
        let index = match mode {
            SelectionMode::CharacterSpecific if user.is_some() => {
                usize::from(user.unwrap_or(0)) % count
            }
            SelectionMode::ItemSpecific => usize::from(env.item_id) % count,
            SelectionMode::All => {
                for i in 0..count {
                    self.play_one(kind, i, env, cx, out, decoder, rng);
                }
                return;
            }
            SelectionMode::Manual => (self.defs.manually_selected.max(0) as usize).min(count - 1),
            _ => rng.usize(..count),
        };
        self.play_one(kind, index, env, cx, out, decoder, rng);
    }

    /// §6.3 step 4: loop maintenance while a current loop exists.
    #[allow(clippy::too_many_arguments)]
    fn maintain_loop(
        &mut self,
        current: &Loop,
        called: ActionType,
        mode: SelectionMode,
        env: &ItemEnv<'_>,
        cx: &Cx<'_>,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        let Some(sound) = self.sound(current).cloned() else {
            self.stop_loop(out);
            return;
        };
        let gain = (env.gain)(&sound.sound);
        if cx.listener.distance(env.position) > sound.sound.range || gain <= MIN_GAIN {
            self.stop_loop(out);
            return;
        }
        if let Some((v, path)) = &self.channel
            && *path != sound.sound.path
        {
            out.fade_out(*v);
            self.channel = None;
        }
        if !self.loop_playing(out) {
            // Form E: restart at 0.01, no `dontmuffle` check (§4.1).
            if let Some(data) = decoder.get(&sound.sound.path) {
                let muffled = cx.muffled(env.position, sound.sound.range, env.hull);
                let id = out.play(Play {
                    looping: true,
                    pitch: round_pitch(&sound.sound, rng),
                    muffled,
                    mute_music: sound.sound.mute_background_music,
                    ..Play::at(data, env.position, sound.sound.range, LOOP_START_GAIN)
                });
                self.channel = id.map(|id| (id, sound.sound.path.clone()));
            } else {
                self.channel = None;
            }
        } else if mode == SelectionMode::Manual
            && let Some(group) = self.defs.group(called)
        {
            // Note the original compares with a clamp to `count`, not
            // `count − 1` (§6.3 step 4).
            let wanted = (self.defs.manually_selected.max(0) as usize).min(group.sounds.len());
            let index = group
                .sounds
                .iter()
                .position(|s| s.sound.path == sound.sound.path && s.kind == current.kind);
            if index != Some(wanted) {
                self.stop_loop(out);
            }
        }
    }

    /// §6.3.1: plays one sound of a type at the item.
    #[allow(clippy::too_many_arguments)]
    fn play_one(
        &mut self,
        kind: ActionType,
        index: usize,
        env: &ItemEnv<'_>,
        cx: &Cx<'_>,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        let Some(sound) = self
            .defs
            .group(kind)
            .and_then(|g| g.sounds.get(index))
            .cloned()
        else {
            return;
        };
        let s = &sound.sound;
        if cx.listener.distance_2d(env.position) > s.range {
            return;
        }
        if sound.only_in_same_sub
            && env.sub.is_some()
            && let Some(controlled) = &cx.controlled
            && controlled.sub != env.sub
        {
            return;
        }
        let gain = (env.gain)(s);
        if sound.looping {
            if let Some((v, path)) = &self.channel
                && *path != s.path
            {
                out.fade_out(*v);
                self.channel = None;
            }
            if self.loop_playing(out) || gain <= MIN_GAIN {
                return;
            }
            self.current = Some(Loop { kind, index });
            let Some(data) = decoder.get(&s.path) else {
                return;
            };
            let id = out.play(Play {
                looping: true,
                pitch: round_pitch(s, rng),
                muffled: !s.dont_muffle && cx.muffled(env.position, s.range, env.hull),
                mute_music: s.mute_background_music,
                ..Play::at(data, env.position, s.range, LOOP_START_GAIN)
            });
            self.channel = id.map(|id| (id, s.path.clone()));
        } else {
            if gain <= MIN_GAIN {
                return;
            }
            let Some(data) = decoder.get(&s.path) else {
                return;
            };
            if let Some(id) = out.play(Play {
                pitch: round_pitch(s, rng),
                muffled: !s.dont_muffle && cx.muffled(env.position, s.range, env.hull),
                mute_music: s.mute_background_music,
                ..Play::at(data, env.position, s.range, gain)
            }) {
                self.one_shots.push(id);
            }
        }
    }

    /// §6.4: per-update sound update.
    pub fn update_sounds(&mut self, env: &ItemEnv<'_>, cx: &Cx<'_>, out: &mut dyn Output) {
        if let Some((v, _)) = self.channel.clone()
            && out.playing(v)
        {
            if let Some(sound) = self.current.clone().and_then(|l| self.sound(&l).cloned()) {
                let s = &sound.sound;
                self.muffle_timer -= cx.dt;
                if self.muffle_timer <= 0.0 {
                    self.muffle_timer = MUFFLE_RECHECK;
                    let guess = cx.hearing.and_then(|h| h.hull);
                    let muffled = !s.dont_muffle && cx.muffled(env.position, s.range, guess);
                    out.set_muffled(v, muffled);
                }
                let target = (env.gain)(s);
                let gain = out.gain(v);
                let step = (target - gain).clamp(-LOOP_GAIN_STEP, LOOP_GAIN_STEP);
                out.set_gain(v, gain + step);
            }
            out.set_position(v, env.position);
        }
        self.one_shots.retain(|v| out.playing(*v));
        for v in &self.one_shots {
            out.set_position(*v, env.position);
        }
    }

    /// Stops the loop (§6.5).
    pub fn stop_loop(&mut self, out: &mut dyn Output) {
        if let Some((v, _)) = self.channel.take() {
            out.fade_out(v);
        }
        self.current = None;
    }

    /// Stops the loop if it belongs to `kind` (§6.5).
    pub fn stop_type(&mut self, kind: ActionType, out: &mut dyn Output) {
        if self.current.as_ref().is_some_and(|l| l.kind == kind) {
            self.stop_loop(out);
        }
    }

    /// §6.2: the per-update driver of one component. `broken` = condition
    /// ≤ 0 (the component runs its broken update).
    #[allow(clippy::too_many_arguments)]
    pub fn drive(
        &mut self,
        active: bool,
        broken: bool,
        env: &ItemEnv<'_>,
        cx: &Cx<'_>,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        self.play(ActionType::Always, None, env, cx, out, decoder, rng);
        self.update_sounds(env, cx, out);
        if !self.used {
            self.stop_type(ActionType::OnUse, out);
        }
        if !self.secondary_used {
            self.stop_type(ActionType::OnSecondaryUse, out);
        }
        self.used = false;
        self.secondary_used = false;
        if broken {
            self.stop_type(ActionType::OnActive, out);
        } else if active {
            if self.active_timer > ACTIVE_DELAY {
                self.play(ActionType::OnActive, None, env, cx, out, decoder, rng);
            }
            self.active_timer += cx.dt;
        } else {
            if self.was_active {
                self.stop_type(ActionType::OnActive, out);
            }
            self.active_timer = 0.0;
        }
        self.was_active = active && !broken;
    }

    /// The powered power-on sound (§6.7): `voltage`, `min_voltage` and
    /// whether the component consumes power.
    #[allow(clippy::too_many_arguments)]
    pub fn power_on(
        &mut self,
        consumes: bool,
        voltage: f32,
        min_voltage: f32,
        env: &ItemEnv<'_>,
        cx: &Cx<'_>,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        let Some(sound) = self.defs.power_on.clone() else {
            return;
        };
        if !consumes {
            return;
        }
        if voltage > min_voltage && !self.power_on_played {
            // "Played" is set even when the play is refused (§6.7).
            self.power_on_played = true;
            super::play_round(&sound, None, env.position, env.hull, cx, out, decoder, rng);
        } else if voltage < POWER_OFF_VOLTAGE {
            self.power_on_played = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::muffle::HullGraph;
    use super::super::out::FakeOut;
    use super::super::{Controlled, Cx};
    use super::*;
    use abyssal_audio::SoundData;
    use abyssal_audio::spatial::Listener;
    use abyssal_content::round_sound::{ItemSound, SoundGroup};

    fn round(file: &str, range: f32, volume: f32, property: bool) -> RoundSound {
        RoundSound {
            file: file.to_owned(),
            path: PathBuf::from(file),
            stream: false,
            range,
            volume,
            dont_muffle: false,
            mute_background_music: false,
            volume_property: property.then(|| "CurrFlow".to_owned()),
            target_item_component: None,
            pitch: [1.0, 1.0],
        }
    }

    fn group(kind: ActionType, mode: SelectionMode, sounds: Vec<(RoundSound, bool)>) -> SoundGroup {
        SoundGroup {
            kind,
            mode,
            sounds: sounds
                .into_iter()
                .map(|(sound, looping)| ItemSound {
                    sound,
                    kind,
                    looping,
                    only_in_same_sub: false,
                })
                .collect(),
        }
    }

    fn decoder(files: &[&str]) -> Decoder {
        let mut d = Decoder::default();
        for f in files {
            d.insert(
                std::path::Path::new(f),
                SoundData {
                    channels: 1,
                    rate: 44100,
                    samples: vec![0.0; 10],
                },
            );
        }
        d
    }

    fn cx(graph: &HullGraph) -> Cx<'_> {
        Cx {
            listener: Listener::new([0.0, 0.0], 1.0),
            graph,
            hearing: None,
            controlled: None,
            dt: 1.0 / 60.0,
        }
    }

    fn pump() -> Arc<ComponentSounds> {
        Arc::new(ComponentSounds {
            component: 0,
            name: "Pump".to_owned(),
            groups: vec![
                group(
                    ActionType::OnActive,
                    SelectionMode::Random,
                    vec![(round("pump.ogg", 1000.0, 0.001, true), true)],
                ),
                group(
                    ActionType::Always,
                    SelectionMode::Random,
                    vec![(round("broken.ogg", 1000.0, 0.004, true), true)],
                ),
                group(
                    ActionType::OnUse,
                    SelectionMode::Random,
                    vec![(round("use.ogg", 1000.0, 1.0, false), true)],
                ),
                group(
                    ActionType::OnBroken,
                    SelectionMode::Random,
                    vec![(round("break.ogg", 1000.0, 1.0, false), false)],
                ),
            ],
            power_on: None,
            manually_selected: 0,
        })
    }

    #[test]
    fn worked_example_7_pump_loop() {
        let graph = HullGraph::default();
        let cx = cx(&graph);
        let mut out = FakeOut::default();
        let mut dec = decoder(&["pump.ogg", "broken.ogg", "use.ogg", "break.ogg"]);
        let mut rng = fastrand::Rng::with_seed(1);
        let mut c = ComponentState::new(pump());
        // CurrFlow 600 drives the OnActive loop; the broken volume is 0.
        let flow = std::cell::Cell::new(600.0_f32);
        let broken_volume = std::cell::Cell::new(0.0_f32);
        let gain = |s: &RoundSound| {
            let v = if s.file == "broken.ogg" {
                broken_volume.get()
            } else {
                flow.get()
            };
            if s.volume_property.is_some() {
                property_gain(s.volume, Some(v))
            } else {
                s.volume
            }
        };
        let env = ItemEnv {
            item_id: 1,
            position: [100.0, 0.0],
            hull: None,
            sub: None,
            gain: &gain,
        };
        // OnActive plays on the third active update (timer > 0.02 s).
        c.drive(true, false, &env, &cx, &mut out, &mut dec, &mut rng);
        c.drive(true, false, &env, &cx, &mut out, &mut dec, &mut rng);
        assert!(out.started.is_empty());
        c.drive(true, false, &env, &cx, &mut out, &mut dec, &mut rng);
        assert_eq!(out.started.len(), 1);
        let (id, play) = out.started[0].clone();
        let id = &id;
        assert_eq!(play.gain, 0.01);
        assert!(play.looping);
        // Gain steps of 0.1 towards 0.6: 0.11, 0.21, …, 0.51, 0.6.
        let mut gains = Vec::new();
        for _ in 0..6 {
            c.drive(true, false, &env, &cx, &mut out, &mut dec, &mut rng);
            gains.push(out.gain(*id));
        }
        let expected = [0.11, 0.21, 0.31, 0.41, 0.51, 0.6];
        for (g, e) in gains.iter().zip(expected) {
            assert!((g - e).abs() < 1e-5, "{gains:?}");
        }
        // The pump breaks: OnActive stops (fade); the Always broken loop
        // may start on the next update.
        broken_volume.set(100.0);
        c.play(
            ActionType::OnBroken,
            None,
            &env,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        c.drive(true, true, &env, &cx, &mut out, &mut dec, &mut rng);
        assert!(out.faded.contains(id));
        assert_eq!(c.current_loop(), None);
        c.drive(true, true, &env, &cx, &mut out, &mut dec, &mut rng);
        assert_eq!(c.current_loop(), Some(ActionType::Always));
        assert!(out.started.iter().any(|(_, p)| p.looping && p.gain == 0.01));
    }

    #[test]
    fn single_loop_per_component_and_on_use_stop() {
        let graph = HullGraph::default();
        let cx = cx(&graph);
        let mut out = FakeOut::default();
        let mut dec = decoder(&["pump.ogg", "broken.ogg", "use.ogg"]);
        let mut rng = fastrand::Rng::with_seed(2);
        let mut c = ComponentState::new(pump());
        let gain = |s: &RoundSound| property_gain(s.volume, Some(1000.0)).max(s.volume.min(1.0));
        let env = ItemEnv {
            item_id: 1,
            position: [0.0, 0.0],
            hull: None,
            sub: None,
            gain: &gain,
        };
        // A used OnUse loop.
        c.play(
            ActionType::OnUse,
            None,
            &env,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert_eq!(c.current_loop(), Some(ActionType::OnUse));
        // While it exists, no other type plays (the Always loop included).
        let started = out.started.len();
        c.used = true;
        c.drive(false, false, &env, &cx, &mut out, &mut dec, &mut rng);
        assert_eq!(out.started.len(), started);
        assert_eq!(c.current_loop(), Some(ActionType::OnUse));
        // Not used this update: stopped.
        c.drive(false, false, &env, &cx, &mut out, &mut dec, &mut rng);
        assert_eq!(c.current_loop(), None);
    }

    #[test]
    fn loops_stop_out_of_range_and_one_shots_follow_the_item() {
        let graph = HullGraph::default();
        let cx = cx(&graph);
        let mut out = FakeOut::default();
        let mut dec = decoder(&["pump.ogg", "break.ogg"]);
        let mut rng = fastrand::Rng::with_seed(3);
        let mut c = ComponentState::new(pump());
        let gain = |s: &RoundSound| {
            if s.volume_property.is_some() {
                0.5
            } else {
                1.0
            }
        };
        let near = ItemEnv {
            item_id: 1,
            position: [10.0, 0.0],
            hull: None,
            sub: None,
            gain: &gain,
        };
        c.play(
            ActionType::OnActive,
            None,
            &near,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert!(c.loop_playing(&out));
        let far = ItemEnv {
            position: [5000.0, 0.0],
            ..near
        };
        c.play(
            ActionType::OnActive,
            None,
            &far,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert!(!c.loop_playing(&out) && c.current_loop().is_none());
        // One-shot out of range: refused by the 2-D gate.
        c.play(
            ActionType::OnBroken,
            None,
            &far,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert!(c.one_shots().is_empty());
        let near = ItemEnv {
            position: [10.0, 0.0],
            ..far
        };
        c.play(
            ActionType::OnBroken,
            None,
            &near,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        let shot = c.one_shots()[0];
        let moved = ItemEnv {
            position: [20.0, 5.0],
            ..near
        };
        c.update_sounds(&moved, &cx, &mut out);
        assert_eq!(out.live[&shot].position, Some([20.0, 5.0]));
        out.finish(shot);
        c.update_sounds(&moved, &cx, &mut out);
        assert!(c.one_shots().is_empty());
    }

    #[test]
    fn selection_modes() {
        let graph = HullGraph::default();
        let cx = cx(&graph);
        let mut dec = decoder(&["a.ogg", "b.ogg", "c.ogg"]);
        let mut rng = fastrand::Rng::with_seed(4);
        let gain = |_: &RoundSound| 1.0;
        let env = ItemEnv {
            item_id: 4,
            position: [0.0, 0.0],
            hull: None,
            sub: None,
            gain: &gain,
        };
        let three = |mode| {
            vec![group(
                ActionType::OnUse,
                mode,
                vec![
                    (round("a.ogg", 1000.0, 1.0, false), false),
                    (round("b.ogg", 1000.0, 1.0, false), false),
                    (round("c.ogg", 1000.0, 1.0, false), false),
                ],
            )]
        };
        let defs = |mode, manual| {
            Arc::new(ComponentSounds {
                component: 0,
                name: "X".to_owned(),
                groups: three(mode),
                power_on: None,
                manually_selected: manual,
            })
        };
        let mut out = FakeOut::default();
        let mut c = ComponentState::new(defs(SelectionMode::All, 0));
        c.play(
            ActionType::OnUse,
            None,
            &env,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert_eq!(out.started.len(), 3);
        let mut out = FakeOut::default();
        let mut c = ComponentState::new(defs(SelectionMode::ItemSpecific, 0));
        c.play(
            ActionType::OnUse,
            None,
            &env,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert_eq!(out.started.len(), 1);
        // Manual clamps an index beyond the list to the last sound.
        let mut out = FakeOut::default();
        let mut c = ComponentState::new(defs(SelectionMode::Manual, 9));
        c.play(
            ActionType::OnUse,
            None,
            &env,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert_eq!(out.started.len(), 1);
    }

    #[test]
    fn volume_property_gain() {
        assert_eq!(property_gain(0.001, Some(600.0)), 0.6);
        assert_eq!(property_gain(0.001, Some(5000.0)), 1.0);
        assert_eq!(property_gain(0.5, None), 0.0);
        assert_eq!(property_gain(1.0, Some(f32::NAN)), 0.0);
        assert_eq!(property_gain(1.0, Some(-3.0)), 0.0);
    }

    #[test]
    fn only_in_same_sub() {
        let graph = HullGraph::default();
        let mut cx = cx(&graph);
        cx.controlled = Some(Controlled { sub: Some(1) });
        let mut dec = decoder(&["a.ogg"]);
        let mut rng = fastrand::Rng::with_seed(5);
        let gain = |_: &RoundSound| 1.0;
        let env = ItemEnv {
            item_id: 1,
            position: [0.0, 0.0],
            hull: None,
            sub: Some(0),
            gain: &gain,
        };
        let mut sound = round("a.ogg", 1000.0, 1.0, false);
        sound.dont_muffle = true;
        let defs = Arc::new(ComponentSounds {
            component: 0,
            name: "Door".to_owned(),
            groups: vec![SoundGroup {
                kind: ActionType::OnPicked,
                mode: SelectionMode::Random,
                sounds: vec![ItemSound {
                    sound,
                    kind: ActionType::OnPicked,
                    looping: false,
                    only_in_same_sub: true,
                }],
            }],
            power_on: None,
            manually_selected: 0,
        });
        let mut out = FakeOut::default();
        let mut c = ComponentState::new(defs);
        c.play(
            ActionType::OnPicked,
            None,
            &env,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert!(out.started.is_empty());
        cx.controlled = Some(Controlled { sub: Some(0) });
        c.play(
            ActionType::OnPicked,
            None,
            &env,
            &cx,
            &mut out,
            &mut dec,
            &mut rng,
        );
        assert_eq!(out.started.len(), 1);
    }
}
