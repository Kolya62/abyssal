// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Driven loops and timers of the game screen: water ambience, random
//! ambience, hull creaks, water flow through gaps and fire loops.
//! Rules: `docs/specs/world-audio.md` §10, §11, §12; `docs/specs/fire.md`
//! §14.3 (fire contributions).

use abyssal_audio::{Category, VoiceId};

use super::Cx;
use super::bank::{Decoder, WorldSounds};
use super::out::{Output, Play};

/// Range of the flow and fire loops and of the flow search box.
// Matches original behaviour: flow and fire loops use range 1500.
const LOOP_RANGE: f32 = 1500.0;
/// Flow and fire loops stop below this on both sides.
// Matches original behaviour: 0.05 stop threshold.
const STOP_VOLUME: f32 = 0.05;
/// Fake pan offset per volume unit of flow and fire loops.
// Matches original behaviour: 100 px per unit of (right − left).
const PAN_OFFSET: f32 = 100.0;

/// The fake position of a flow or fire loop (§11 step 5, §12).
pub fn fake_position(listener: [f32; 2], left: f32, right: f32) -> [f32; 2] {
    [listener[0] + (right - left) * PAN_OFFSET, listener[1]]
}

// ---------------------------------------------------------------- water

/// A loaded submarine as the water ambience reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubMotion {
    /// World position.
    pub position: [f32; 2],
    /// Velocity (m/s).
    pub velocity: [f32; 2],
}

/// What the water ambience reads from the controlled character.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterListener {
    /// Submarine it is in.
    pub sub: Option<usize>,
    /// Head in water.
    pub head_in_water: bool,
    /// Speed of its first limb (m/s).
    pub limb_speed: f32,
    /// Alive.
    pub alive: bool,
    /// Pressure timer 0…100.
    pub pressure: f32,
}

/// Targets of the three water ambience loops: in, moving, out (§10.1),
/// before the prefab volumes and the level's `waterambiencevolume`.
pub fn water_mix(
    controlled: Option<&WaterListener>,
    subs: &[SubMotion],
    view_centre: [f32; 2],
) -> (f32, f32, f32) {
    // Matches original behaviour: base 0.8, 1 + limb speed with the head in
    // water; movement full at 10 m/s; distance falloff per 1000 px.
    let mut a = 0.8;
    if let Some(c) = controlled
        && c.head_in_water
        && c.limb_speed.is_finite()
    {
        a = 1.0 + c.limb_speed;
    }
    let (mut moving, mut inside) = (0.0_f32, 0.0_f32);
    for (i, s) in subs.iter().enumerate() {
        let speed = (s.velocity[0].powi(2) + s.velocity[1].powi(2)).sqrt();
        let mut m = if speed == 0.0 {
            0.0
        } else {
            (speed / 10.0).clamp(0.0, 1.0)
        };
        if controlled.is_none_or(|c| c.sub != Some(i)) {
            let d = ((view_centre[0] - s.position[0]).powi(2)
                + (view_centre[1] - s.position[1]).powi(2))
            .sqrt();
            let f = (d / 1000.0).max(1.0);
            m /= f;
            inside = inside.max(1.0 / f);
        } else {
            inside = 1.0;
        }
        if let Some(c) = controlled
            && c.alive
            && c.pressure > 0.0
        {
            inside -= c.pressure / 100.0;
        }
        moving = moving.max(m);
        if !moving.is_finite() {
            moving = 0.0;
        }
        if !inside.is_finite() {
            inside = 0.0;
        }
    }
    (
        a * (1.0 - moving) * inside,
        a * moving * inside,
        1.0 - inside,
    )
}

#[derive(Debug, Default)]
struct AmbienceChannel {
    voice: Option<VoiceId>,
    gain: f32,
    pitch: f32,
}

/// The three water ambience loops.
#[derive(Debug, Default)]
pub struct WaterAmbience {
    channels: [AmbienceChannel; 3],
}

/// Element names of the water ambience loops: in, moving, out.
const WATER_KINDS: [&str; 3] = ["waterambiencein", "waterambiencemoving", "waterambienceout"];

impl WaterAmbience {
    /// One step (§10.1). `mix` from [`water_mix`]; `pressure` = the alive
    /// controlled character's pressure timer (0 otherwise).
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        mix: (f32, f32, f32),
        level_volume: f32,
        pressure: f32,
        dt: f32,
        sounds: &WorldSounds,
        out: &mut dyn Output,
        decoder: &mut Decoder,
    ) {
        let raw = [mix.0, mix.1, mix.2];
        for (k, c) in self.channels.iter_mut().enumerate() {
            let Some(entry) = sounds.single(WATER_KINDS[k]) else {
                continue;
            };
            let target = raw[k] * entry.sound.volume * level_volume;
            let playing = c.voice.is_some_and(|v| out.playing(v));
            if !playing {
                c.voice = None;
                if target < 0.01 {
                    continue;
                }
                let Some(data) = decoder.get(&entry.path) else {
                    continue;
                };
                c.voice = out.play(Play {
                    category: Category::WaterAmbience,
                    looping: true,
                    position: None,
                    ..Play::at(data, [0.0; 2], entry.sound.range, target)
                });
                c.gain = target;
                c.pitch = 1.0;
                continue;
            }
            let Some(v) = c.voice else { continue };
            // Matches original behaviour: linear 1 per second, dithering by
            // ±dt around a constant target; stop below 0.01.
            let diff = target - c.gain;
            c.gain += dt
                * if diff > 0.0 {
                    1.0
                } else if diff < 0.0 {
                    -1.0
                } else {
                    0.0
                };
            if c.gain < 0.01 {
                out.fade_out(v);
                c.voice = None;
                continue;
            }
            out.set_gain(v, c.gain);
            c.pitch = if pressure > 0.0 {
                // Matches original behaviour: clamp(P / 200, 0.75, 1).
                (pressure / 200.0).clamp(0.75, 1.0)
            } else {
                (c.pitch + dt).min(1.0)
            };
            out.set_pitch(v, c.pitch);
        }
    }
}

// ------------------------------------------------------ random ambience

/// The random ambience timer (§10.2).
#[derive(Debug, Default)]
pub struct RandomAmbience {
    timer: f32,
}

impl RandomAmbience {
    /// One step: when the timer runs out, a random `ambient` near the
    /// listener (form B) and a new interval of 20–40 s.
    pub fn step(
        &mut self,
        cx: &Cx<'_>,
        sounds: &WorldSounds,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        self.timer -= cx.dt;
        if self.timer > 0.0 {
            return;
        }
        let angle = rng.f32() * std::f32::consts::TAU;
        let p = cx.listener.position;
        // Matches original behaviour: 100 px from the listener, gain
        // 0.5–1, range 1000, next in 20–40 s.
        let at = [p[0] + angle.cos() * 100.0, p[1] + angle.sin() * 100.0];
        let gain = 0.5 + rng.f32() * 0.5;
        super::play_tag(
            "ambient",
            at,
            Some(gain),
            Some(1000.0),
            None,
            cx,
            sounds,
            out,
            decoder,
            rng,
        );
        self.timer = 20.0 + rng.f32() * 20.0;
    }
}

// ---------------------------------------------------------- hull creaks

/// Creak volume from the depth below the level top in metres (§10.3).
pub fn creak_volume(depth_m: f32) -> f32 {
    // Matches original behaviour: clamp((depth − 800) / 1500, 0.4, 1).
    ((depth_m - 800.0) / 1500.0).clamp(0.4, 1.0)
}

/// The hull creak (§10.3).
#[derive(Debug, Default)]
pub struct HullCreak {
    timer: f32,
    voice: Option<VoiceId>,
    hull: Option<usize>,
}

impl HullCreak {
    /// One step. `hull` = the controlled character's hull when it belongs
    /// to a submarine with submarine info that is not an outpost, with its
    /// world centre; `volume` = [`creak_volume`].
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        hull: Option<(usize, [f32; 2])>,
        hull_centre: &dyn Fn(usize) -> Option<[f32; 2]>,
        volume: f32,
        cx: &Cx<'_>,
        sounds: &WorldSounds,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        if let (Some(v), Some(h)) = (self.voice, self.hull)
            && out.playing(v)
        {
            if let Some(c) = hull_centre(h) {
                out.set_position(v, c);
            }
            out.set_gain(v, volume);
        }
        self.timer -= cx.dt;
        if self.timer > 0.0 {
            return;
        }
        match hull {
            Some((h, centre)) => {
                self.hull = Some(h);
                self.voice = super::play_tag(
                    "hull",
                    centre,
                    Some(volume),
                    Some(1500.0),
                    Some(h),
                    cx,
                    sounds,
                    out,
                    decoder,
                    rng,
                );
                // Matches original behaviour: next creak in 45–90 s.
                self.timer = 45.0 + rng.f32() * 45.0;
            }
            None => self.timer = 5.0,
        }
    }
}

// ----------------------------------------------------------------- flow

/// A gap as the flow sounds read it (§11).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlowGap {
    /// World centre.
    pub centre: [f32; 2],
    /// Open amount.
    pub open: f32,
    /// Smoothed flow force (`hull-water.md` §5.3).
    pub force: [f32; 2],
    /// Leads outside (not room-to-room).
    pub outside: bool,
    /// Room-to-room between linked hulls (skipped).
    pub linked_rooms: bool,
}

/// Left/right targets per flow level for this step (§11 steps 1–2).
pub fn flow_targets(gaps: &[FlowGap], listener: [f32; 2], levels: usize) -> Vec<[f32; 2]> {
    let mut targets = vec![[0.0_f32; 2]; levels];
    if levels == 0 {
        return targets;
    }
    for g in gaps {
        let dx = g.centre[0] - listener[0];
        let dy = g.centre[1] - listener[1];
        if dx.abs() > LOOP_RANGE || dy.abs() > LOOP_RANGE {
            continue;
        }
        // Matches original behaviour: open ≥ 0.01, |force|² ≥ 100.
        if g.open < 0.01 || g.force[0].powi(2) + g.force[1].powi(2) < 100.0 {
            continue;
        }
        // Matches original behaviour: F = |fx| + 2.5 |fy|, × 2 outside.
        let mut flow = g.force[0].abs() + 2.5 * g.force[1].abs();
        if g.outside {
            flow *= 2.0;
        }
        if flow < 10.0 || g.linked_rooms {
            continue;
        }
        // Matches original behaviour: 400 flow units per level.
        let level = ((flow / 400.0).clamp(0.0, levels as f32).floor() as usize).min(levels - 1);
        let falloff = (dx * dx + dy * dy).sqrt() / LOOP_RANGE;
        if falloff >= 0.99 {
            continue;
        }
        let g = (flow / 100.0).clamp(0.0, 1.0);
        let side = usize::from(dx >= 0.0);
        targets[level][side] += g - falloff;
    }
    targets
}

#[derive(Debug, Default, Clone)]
struct FlowLevel {
    volume: [f32; 2],
    voice: Option<VoiceId>,
}

/// The flow loops, one per strength level (§11).
#[derive(Debug, Default)]
pub struct FlowSounds {
    levels: Vec<FlowLevel>,
}

impl FlowSounds {
    /// One step with this step's targets (from [`flow_targets`]).
    pub fn step(
        &mut self,
        targets: &[[f32; 2]],
        cx: &Cx<'_>,
        sounds: &WorldSounds,
        out: &mut dyn Output,
        decoder: &mut Decoder,
    ) {
        let flows = sounds.flow();
        self.levels.resize(flows.len(), FlowLevel::default());
        for (k, level) in self.levels.iter_mut().enumerate() {
            let target = targets.get(k).copied().unwrap_or([0.0; 2]);
            for side in 0..2 {
                // Matches original behaviour: falls 1/s, rises 10/s.
                let v = &mut level.volume[side];
                let diff = target[side] - *v;
                *v += diff.clamp(-cx.dt, 10.0 * cx.dt);
            }
            let [left, right] = level.volume;
            if left < STOP_VOLUME && right < STOP_VOLUME {
                if let Some(v) = level.voice.take() {
                    out.stop(v);
                }
                continue;
            }
            let at = fake_position(cx.listener.position, left, right);
            if !level.voice.is_some_and(|v| out.playing(v)) {
                level.voice = decoder.get(&flows[k].path).and_then(|data| {
                    out.play(Play {
                        looping: true,
                        ..Play::at(data, at, LOOP_RANGE, 1.0)
                    })
                });
            }
            if let Some(v) = level.voice {
                out.set_gain(v, left.max(right));
                out.set_position(v, at);
            }
        }
    }

    /// Current left/right volumes per level (tests).
    #[cfg(test)]
    pub fn volumes(&self) -> Vec<[f32; 2]> {
        self.levels.iter().map(|l| l.volume).collect()
    }
}

// ----------------------------------------------------------------- fire

/// A fire's world rect (top-left, Y up, and size).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireRect {
    /// World top-left.
    pub position: [f32; 2],
    /// Width and height.
    pub size: [f32; 2],
}

/// Left/right contributions of the fires to the `fire`, `firemedium` and
/// `firelarge` loops (`fire.md` §14.3).
pub fn fire_contributions(fires: &[FireRect], listener: [f32; 2]) -> [[f32; 2]; 3] {
    let mut out = [[0.0_f32; 2]; 3];
    // Matches original behaviour: 1000 px contribution range, medium above
    // 100 px of width, large above 200 px.
    const RANGE: f32 = 1000.0;
    for f in fires {
        let [left, top] = f.position;
        let [w, h] = f.size;
        let y = top + h / 2.0;
        let centre = left + w / 2.0;
        if (centre - listener[0]).abs() > RANGE || (y - listener[1]).abs() > RANGE {
            continue;
        }
        let inside = (listener[0] - centre).abs() < w / 2.0;
        let mut add = |side: usize, edge: f32| {
            let dx = if inside { 0.0 } else { edge - listener[0] };
            let counted = if side == 0 { dx <= 0.0 } else { dx >= 0.0 };
            if !counted {
                return;
            }
            let d = (dx * dx + (y - listener[1]).powi(2)).sqrt() / RANGE;
            if d >= 0.99 {
                return;
            }
            let f = 1.0 - d;
            out[0][side] += f;
            if w > 100.0 && w <= 200.0 {
                out[1][side] += f * (w - 100.0) / 100.0;
            }
            if w > 200.0 {
                out[2][side] += f * (w - 200.0) / 200.0;
            }
        };
        add(0, left + w);
        add(1, left);
    }
    out
}

/// Element names of the fire loops by size class.
const FIRE_KINDS: [&str; 3] = ["fire", "firemedium", "firelarge"];

/// The three fire loops (§12).
#[derive(Debug, Default)]
pub struct FireSounds {
    voices: [Option<VoiceId>; 3],
}

impl FireSounds {
    /// One step with this step's contributions (recomputed from zero).
    pub fn step(
        &mut self,
        contributions: &[[f32; 2]; 3],
        cx: &Cx<'_>,
        sounds: &WorldSounds,
        out: &mut dyn Output,
        decoder: &mut Decoder,
        rng: &mut fastrand::Rng,
    ) {
        for (k, voice) in self.voices.iter_mut().enumerate() {
            let [left, right] = contributions[k];
            if left < STOP_VOLUME && right < STOP_VOLUME {
                if let Some(v) = voice.take() {
                    out.fade_out(v);
                }
                continue;
            }
            let at = fake_position(cx.listener.position, left, right);
            if !voice.is_some_and(|v| out.playing(v)) {
                *voice = sounds.tag(FIRE_KINDS[k], rng).and_then(|e| {
                    let data = decoder.get(&e.path)?;
                    out.play(Play {
                        looping: true,
                        ..Play::at(data, at, LOOP_RANGE, 1.0)
                    })
                });
            }
            if let Some(v) = *voice {
                out.set_gain(v, left.max(right));
                out.set_position(v, at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::bank::WorldEntry;
    use super::super::muffle::HullGraph;
    use super::super::out::FakeOut;
    use super::*;
    use abyssal_audio::SoundData;
    use abyssal_audio::spatial::Listener;
    use abyssal_content::sounds::WorldSound;
    use std::path::PathBuf;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn entry(kind: &str, volume: f32) -> WorldEntry {
        WorldEntry {
            sound: WorldSound {
                identifier: kind.to_owned(),
                kind: kind.to_owned(),
                file: kind.to_owned(),
                volume,
                range: 1000.0,
                voice_pool: false,
                damage_type: "none".to_owned(),
                damage_range: [0.0; 2],
                required_tag: String::new(),
                ignore_muffling: false,
            },
            path: PathBuf::from(kind),
        }
    }

    fn setup(kinds: &[(&str, f32)]) -> (WorldSounds, Decoder) {
        let mut dec = Decoder::default();
        let mut list = Vec::new();
        for (k, v) in kinds {
            list.push(entry(k, *v));
            dec.insert(
                std::path::Path::new(k),
                SoundData {
                    channels: 1,
                    rate: 44100,
                    samples: vec![0.0; 4],
                },
            );
        }
        (WorldSounds::new(list), dec)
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

    #[test]
    fn worked_example_5_water_ambience() {
        let sub = SubMotion {
            position: [0.0; 2],
            velocity: [5.0, 0.0],
        };
        let dry = WaterListener {
            sub: Some(0),
            head_in_water: false,
            limb_speed: 0.0,
            alive: true,
            pressure: 0.0,
        };
        let (i, m, o) = water_mix(Some(&dry), &[sub], [0.0; 2]);
        // × prefab volumes 0.4 / 0.4 / 0.6.
        assert!(close(i * 0.4, 0.16) && close(m * 0.4, 0.16) && close(o * 0.6, 0.0));
        let swimming = WaterListener {
            head_in_water: true,
            limb_speed: 2.0,
            ..dry
        };
        let (i, m, _) = water_mix(Some(&swimming), &[sub], [0.0; 2]);
        assert!(close(i * 0.4, 0.6) && close(m * 0.4, 0.6));
        // A sub the character is not in, 3000 px away: inside 1/3.
        let (i, m, o) = water_mix(None, &[sub], [3000.0, 0.0]);
        assert!(close(i, 0.8 * (1.0 - 0.5 / 3.0) / 3.0), "{i}");
        assert!(close(m, 0.8 * (0.5 / 3.0) / 3.0));
        assert!(close(o, 1.0 - 1.0 / 3.0));
        // Pressure subtracts once per submarine.
        let pressed = WaterListener {
            pressure: 50.0,
            ..dry
        };
        // Sub 0: 1 − 0.5; sub 1 (at the view centre): max(0.5, 1) − 0.5.
        let (_, _, o) = water_mix(Some(&pressed), &[sub, sub], [0.0; 2]);
        assert!(close(o, 0.5), "{o}");
    }

    #[test]
    fn water_ambience_slope_stop_and_pitch() {
        let graph = HullGraph::default();
        let cx = cx(&graph);
        let (sounds, mut dec) = setup(&[
            ("waterambiencein", 0.4),
            ("waterambiencemoving", 0.4),
            ("waterambienceout", 0.6),
        ]);
        let mut out = FakeOut::default();
        let mut w = WaterAmbience::default();
        w.step(
            (1.0, 0.0, 0.0),
            1.0,
            0.0,
            cx.dt,
            &sounds,
            &mut out,
            &mut dec,
        );
        // Starts at its full target, no fade-in; the others stay off.
        assert_eq!(out.started.len(), 1);
        assert!(close(out.started[0].1.gain, 0.4));
        let id = out.started[0].0;
        w.step(
            (0.0, 0.0, 0.0),
            1.0,
            0.0,
            cx.dt,
            &sounds,
            &mut out,
            &mut dec,
        );
        assert!(close(out.gain(id), 0.4 - cx.dt));
        for _ in 0..30 {
            w.step(
                (0.0, 0.0, 0.0),
                1.0,
                0.0,
                cx.dt,
                &sounds,
                &mut out,
                &mut dec,
            );
        }
        assert!(out.faded.contains(&id));
        // Pressure drops the pitch to 0.75 at once.
        w.step(
            (1.0, 0.0, 0.0),
            1.0,
            0.0,
            cx.dt,
            &sounds,
            &mut out,
            &mut dec,
        );
        let id = out.started.last().unwrap().0;
        w.step(
            (1.0, 0.0, 0.0),
            1.0,
            80.0,
            cx.dt,
            &sounds,
            &mut out,
            &mut dec,
        );
        assert_eq!(out.live[&id].pitch, 0.75);
    }

    #[test]
    fn worked_example_4_flow() {
        let gap = FlowGap {
            centre: [-600.0, 0.0],
            open: 1.0,
            force: [150.0, -40.0],
            outside: true,
            linked_rooms: false,
        };
        let t = flow_targets(&[gap], [0.0, 0.0], 3);
        assert!(close(t[1][0], 0.6) && t[1][1] == 0.0 && t[0] == [0.0; 2]);
        // Filters: closed, weak, linked rooms, too far.
        for g in [
            FlowGap { open: 0.005, ..gap },
            FlowGap {
                force: [5.0, 5.0],
                ..gap
            },
            FlowGap {
                linked_rooms: true,
                ..gap
            },
            FlowGap {
                centre: [-1600.0, 0.0],
                ..gap
            },
            FlowGap {
                centre: [-1490.0, 0.0],
                ..gap
            },
        ] {
            assert!(
                flow_targets(&[g], [0.0; 2], 3)
                    .iter()
                    .all(|s| *s == [0.0; 2])
            );
        }
        // Volume rises 10/s: 0.6 after 0.06 s; the loop plays at x − 60.
        let graph = HullGraph::default();
        let cx = cx(&graph);
        let (sounds, mut dec) = setup(&[("flow", 0.6)]);
        let mut list = sounds.entries().to_vec();
        list.push(WorldEntry {
            path: PathBuf::from("flow"),
            ..entry("flow", 1.0)
        });
        list.push(WorldEntry {
            path: PathBuf::from("flow"),
            ..entry("flow", 1.0)
        });
        let sounds = WorldSounds::new(list);
        let mut out = FakeOut::default();
        let mut f = FlowSounds::default();
        for _ in 0..4 {
            f.step(&t, &cx, &sounds, &mut out, &mut dec);
        }
        assert!(close(f.volumes()[1][0], 0.6), "{:?}", f.volumes());
        let (id, play) = out.started[0].clone();
        let id = &id;
        assert!(play.looping && !play.muffled && play.range == 1500.0);
        let at = out.live[id].position.unwrap();
        assert!(close(at[0], -60.0) && at[1] == 0.0, "{at:?}");
        assert!(close(out.live[id].gain, 0.6));
        // Falls 1/s; stops at once below 0.05.
        let zero = vec![[0.0; 2]; 3];
        for _ in 0..32 {
            f.step(&zero, &cx, &sounds, &mut out, &mut dec);
        }
        assert!(out.live.contains_key(id));
        for _ in 0..3 {
            f.step(&zero, &cx, &sounds, &mut out, &mut dec);
        }
        assert!(out.stopped.contains(id));
    }

    #[test]
    fn fire_contributions_and_loops() {
        // A 150-px fire 500 px to the left of the listener.
        let fire = FireRect {
            position: [-650.0, 0.0],
            size: [150.0, 0.0],
        };
        let c = fire_contributions(&[fire], [0.0, 0.0]);
        assert!(close(c[0][0], 0.5) && c[0][1] == 0.0);
        assert!(close(c[1][0], 0.25) && c[2] == [0.0; 2]);
        // Standing in it: both sides count, offset 0.
        let wide = FireRect {
            position: [-200.0, 0.0],
            size: [400.0, 0.0],
        };
        let c = fire_contributions(&[wide], [0.0, 0.0]);
        assert!(close(c[0][0], 1.0) && close(c[0][1], 1.0) && close(c[2][0], 1.0));
        let graph = HullGraph::default();
        let cx = cx(&graph);
        let (sounds, mut dec) = setup(&[("fire", 1.0), ("firemedium", 1.0), ("firelarge", 1.0)]);
        let mut out = FakeOut::default();
        let mut rng = fastrand::Rng::with_seed(1);
        let mut f = FireSounds::default();
        let c = fire_contributions(&[fire], [0.0, 0.0]);
        f.step(&c, &cx, &sounds, &mut out, &mut dec, &mut rng);
        assert_eq!(out.started.len(), 2);
        let id = out.started[0].0;
        let at = out.live[&id].position.unwrap();
        assert!(close(at[0], -50.0) && at[1] == 0.0, "{at:?}");
        f.step(&[[0.0; 2]; 3], &cx, &sounds, &mut out, &mut dec, &mut rng);
        assert_eq!(out.faded.len(), 2);
    }

    #[test]
    fn worked_example_6_creak_volume() {
        assert!(close(creak_volume(1550.0), 0.5));
        assert!(close(creak_volume(500.0), 0.4));
        assert!(close(creak_volume(0.0), 0.4));
        assert!(close(creak_volume(5000.0), 1.0));
    }

    #[test]
    fn random_ambience_timer() {
        let graph = HullGraph::default();
        let cx = cx(&graph);
        let (sounds, mut dec) = setup(&[("ambient", 1.0)]);
        let mut out = FakeOut::default();
        let mut rng = fastrand::Rng::with_seed(9);
        let mut a = RandomAmbience::default();
        a.step(&cx, &sounds, &mut out, &mut dec, &mut rng);
        assert_eq!(out.started.len(), 1);
        let p = out.started[0].1.position.unwrap();
        assert!(close((p[0].powi(2) + p[1].powi(2)).sqrt(), 100.0));
        assert!(out.started[0].1.gain >= 0.5 && out.started[0].1.range == 1000.0);
        for _ in 0..(19 * 60) {
            a.step(&cx, &sounds, &mut out, &mut dec, &mut rng);
        }
        assert_eq!(out.started.len(), 1);
        for _ in 0..(21 * 60) {
            a.step(&cx, &sounds, &mut out, &mut dec, &mut rng);
        }
        assert_eq!(out.started.len(), 2);
    }
}
