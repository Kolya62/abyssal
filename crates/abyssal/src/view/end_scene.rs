// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The last level: the camera looks at the boss when it is seen, when it
//! wakes and when it dies; then everything shakes, turns, flashes and falls
//! into it. The boss's projectiles pull at the level in the same way.
//!
//! Rules: `docs/specs/missions.md` §7.14, `docs/specs/camera.md` §10.1,
//! §11, `docs/specs/level-rendering.md` §11.

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_sim::{EntityId, World};
use abyssal_world::missions::end::{EndScene, Phase};

use super::camera::GameCamera;
use super::cinematics::smooth;
use super::level_effects::{LevelEffects, Noise};

// Matches original behaviour: the numbers of missions.md §7.14.
/// Seconds from the change of the phase to the look at the boss.
const SEEN_DELAY: f32 = 3.0;
const WAKES_DELAY: f32 = 5.0;
const DIES_DELAY: f32 = 3.0;
/// It opens its eyes this long after that look began.
const EYES_DELAY: f32 = 7.0;
/// Shake of the collapse: the third power of the seconds, within these.
const SHAKE: [f32; 2] = [5.0, 200.0];
const TURN_AFTER: f32 = 5.0;
const TURN: f32 = 0.05;
const COLLAPSE_TIME: f32 = 20.0;
const ABERRATION: f32 = 5.0;
/// Aberration of a projectile's pull.
const PULL_ABERRATION: f32 = 50.0;

/// One look at the boss (`camera.md` §10.1).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Look {
    /// Zooms at its start (`None`: as it is) and end (× the UI's vertical
    /// scale).
    zoom: (Option<f32>, f32),
    pan: f32,
    /// How long the camera stays there.
    stay: f32,
}

const SEEN: Look = Look {
    zoom: (Some(1.0), 0.3),
    pan: 8.0,
    stay: 3.0,
};
const WAKES: Look = Look {
    zoom: (Some(1.0), 0.4),
    pan: 5.0,
    stay: 7.0,
};
const DIES: Look = Look {
    zoom: (None, 0.1),
    pan: 3.0,
    stay: f32::INFINITY,
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cue {
    Look(Look),
    /// The boss's sleeping lights go out.
    Eyes,
}

/// A look that runs.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Running {
    look: Look,
    /// The camera at the start, relative to the boss.
    from: [f32; 2],
    zoom: [f32; 2],
    time: f32,
}

/// What a tick wants from the rest of the view.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EndTick {
    /// Lightning struck: its sound.
    pub flash: bool,
    /// A sound to play, by tag.
    pub sound: Option<String>,
    /// The music is chosen anew.
    pub music: bool,
}

/// The scenes of the last level.
#[derive(Debug, Clone, Default)]
pub struct EndScenes {
    state: Option<i32>,
    cues: Vec<(f32, Cue)>,
    now: Option<Running>,
    /// The boss opened its eyes.
    awake: bool,
    /// Whom the player controlled before the camera went away.
    controlled: Option<EntityId>,
    /// The collapse strength a projectile left last tick.
    pull: f32,
}

impl EndScenes {
    /// The mission reached another state.
    fn changed(&mut self, scene: &EndScene<'_>, out: &mut EndTick) {
        out.music = true;
        match scene.phase {
            Phase::NoneDestroyed => self.cues.push((SEEN_DELAY, Cue::Look(SEEN))),
            Phase::AllDestroyed => {
                self.cues.push((WAKES_DELAY, Cue::Look(WAKES)));
                self.cues.push((WAKES_DELAY + EYES_DELAY, Cue::Eyes));
            }
            Phase::BossKilled => {
                if !scene.sound.is_empty() {
                    out.sound = Some(scene.sound.to_owned());
                }
                self.cues.push((DIES_DELAY, Cue::Look(DIES)));
            }
            Phase::Initial | Phase::SomeDestroyed => {}
        }
    }

    /// The boss sleeps with shut lids until the last item is destroyed;
    /// a while later it blinks again.
    pub fn eyes(&self, scene: &EndScene<'_>, sim: &mut abyssal_sim::Simulation) {
        let Some(boss) = scene.boss else { return };
        match scene.phase {
            Phase::Initial | Phase::NoneDestroyed | Phase::SomeDestroyed => {
                sim.keep_eyes_shut(boss, true);
            }
            _ if self.awake => sim.keep_eyes_shut(boss, false),
            _ => {}
        }
    }

    /// One tick, after the camera's own update. `boss`: where the boss is
    /// drawn (`None`: it is gone); `offset`: from the simulation's world to
    /// the drawn frame; `y_scale`: the UI's vertical scale.
    #[allow(clippy::too_many_arguments)] // a view tick
    pub fn tick(
        &mut self,
        scene: Option<EndScene<'_>>,
        boss: Option<[f32; 2]>,
        y_scale: f32,
        dt: f32,
        camera: &mut GameCamera,
        effects: &mut LevelEffects,
        random: &mut dyn FnMut(f32, f32) -> f32,
    ) -> EndTick {
        let mut out = EndTick::default();
        let Some(scene) = scene else { return out };
        // The state at the start of the round is no change.
        if self.state.replace(scene.state).unwrap_or(0) != scene.state {
            self.changed(&scene, &mut out);
        }
        let mut due = Vec::new();
        self.cues.retain_mut(|(t, cue)| {
            *t -= dt;
            if *t <= 0.0 {
                due.push(*cue);
            }
            *t > 0.0
        });
        for cue in due {
            match (cue, boss) {
                (Cue::Look(look), Some(at)) => {
                    let p = camera.position;
                    self.now = Some(Running {
                        look,
                        from: [p[0] - at[0], p[1] - at[1]],
                        zoom: [look.zoom.0.unwrap_or(camera.zoom), look.zoom.1 * y_scale],
                        time: 0.0,
                    });
                }
                (Cue::Eyes, _) => self.awake = true,
                (Cue::Look(_), None) => {}
            }
        }
        if let Some(c) = &scene.collapse {
            let t = c.time;
            if random(0.0, 100.0) < t {
                effects.strike();
                out.flash = true;
            }
            effects.set_aberration(ABERRATION * t);
        }
        if let (Some(run), Some(at)) = (&mut self.now, boss) {
            let p = (run.time / run.look.pan).min(1.0);
            let from = [run.from[0] + at[0], run.from[1] + at[1]];
            camera.hold(
                [0, 1].map(|i| smooth(from[i], at[i], p)),
                smooth(run.zoom[0], run.zoom[1], p),
            );
            run.time += dt;
            if run.time > run.look.pan + run.look.stay {
                self.now = None;
            }
        } else {
            self.now = None;
        }
        out
    }

    /// Shake and turn of the collapse; call before the camera's update.
    pub fn shake(scene: Option<&EndScene<'_>>, camera: &mut GameCamera, noise: &Noise<'_>) {
        let Some(t) = scene.and_then(|s| s.collapse).map(|c| c.time) else {
            return;
        };
        camera.shake = t.powi(3).clamp(SHAKE[0], SHAKE[1]);
        camera.rotation = ((t - TURN_AFTER) * TURN).max(0.0)
            + (noise(t * 0.1, t * 0.05) - 0.5) * 0.5 * (t / COLLAPSE_TIME);
    }

    /// A projectile of the boss pulls at the level around the controlled
    /// character: `strength` as its effects left it, `at` its submarine or
    /// itself.
    pub fn pulled(
        &mut self,
        strength: f32,
        at: [f32; 2],
        dt: f32,
        camera: &mut GameCamera,
        effects: &mut LevelEffects,
        noise: &Noise<'_>,
    ) {
        // Without an effect it only fades.
        let written = strength > (self.pull - dt).max(0.0) + 1e-4;
        self.pull = strength.clamp(0.0, 1.0);
        if !written {
            return;
        }
        let s = self.pull;
        let t = effects.time();
        effects.set_collapse(s, at);
        effects.set_aberration(strength * PULL_ABERRATION);
        camera.shake_at_least(s.powi(3) * 100.0);
        camera.rotation = s * (noise(t * 0.01, t * 0.05) - 0.5);
    }

    /// The camera is with the boss: nobody is controlled.
    pub fn holds_camera(&self) -> bool {
        self.now.is_some()
    }

    /// Remembers whom the player controlled when the camera went away.
    pub fn remember(&mut self, id: EntityId) {
        self.controlled = Some(id);
    }

    /// Who is controlled again now that the camera is back.
    pub fn give_back(&mut self) -> Option<EntityId> {
        if self.holds_camera() {
            return None;
        }
        self.controlled.take()
    }

    /// The boss sleeps no longer: the lights of its lids are out.
    pub fn awake(&self) -> bool {
        self.awake
    }
}

/// Where the collapse of the level draws the things outside the player's
/// submarines (`level-rendering.md` §11.2).
#[derive(Clone, Copy)]
pub struct Pull<'a> {
    /// Strength.
    pub strength: f32,
    /// Where everything goes, in the drawn frame.
    pub origin: [f32; 2],
    /// Total time (s).
    pub time: f32,
    /// The noise.
    pub noise: &'a Noise<'a>,
}

impl std::fmt::Debug for Pull<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pull")
            .field("strength", &self.strength)
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

impl Pull<'_> {
    /// How far the entity drawn at `at` is moved.
    pub fn offset(&self, id: EntityId, at: [f32; 2]) -> [f32; 2] {
        let s = self.strength;
        let id = u32::from(id.0);
        let own = 1.0 + 3.0 * ((id % 1000) as f32 / 1000.0);
        let k = s.powf(own);
        let t = self.time + id as f32;
        let shiver = [
            (self.noise)(t * 0.1, t * 0.5) - 0.5,
            (self.noise)(t * 0.1, t * 0.1) - 0.5,
        ];
        [0, 1].map(|i| (self.origin[i] - at[i]) * k + shiver[i] * 100.0 * s)
    }
}

/// Where things of a hidden layer are drawn: beyond every level.
const OUT_OF_SIGHT: [f32; 2] = [1.0e7, 1.0e7];

/// The things of the static scene that the collapse can move one by one, and
/// those an event can show (`LayerAction`, `event-actions.md` §10.10): their
/// sprites follow an entry of their own in the table of submarine offsets
/// instead of their submarine's. A hidden one is drawn far away.
#[derive(Debug, Clone, Default)]
pub struct Loose {
    /// Submarines whose parts are loose.
    subs: HashSet<usize>,
    /// Layers hidden at the start that an event may show, lower case.
    layers: HashSet<String>,
    /// The things of these layers.
    switched: HashSet<EntityId>,
    /// The parts of the living wrecks, which fade when their brain dies
    /// (`level-ruins-wrecks.md` §5.5).
    fading: HashSet<EntityId>,
    /// Game id, submarine and place in the loaded scene, by table entry
    /// (after those of the submarines).
    pub things: Vec<(EntityId, usize, [f32; 2])>,
}

impl Loose {
    /// The submarines that are not the player's; only the last level needs
    /// it (`end`).
    pub fn new(world: &World, end: bool) -> Self {
        let subs = world
            .submarines
            .iter()
            .enumerate()
            .filter(|(_, s)| end && !s.sub_type.eq_ignore_ascii_case("player"))
            .map(|(k, _)| k)
            .collect();
        Self {
            subs,
            ..Self::default()
        }
    }

    /// Things hidden with their layer at the start may appear; the layers
    /// of `factions` never change during a round.
    #[must_use]
    pub fn with_layers(mut self, world: &World, factions: &[String]) -> Self {
        self.layers = world
            .submarines
            .iter()
            .flat_map(|s| &s.entities)
            .filter(|e| e.disabled && !e.layer.is_empty())
            .map(|e| e.layer.to_lowercase())
            .filter(|l| !factions.iter().any(|f| f.eq_ignore_ascii_case(l)))
            .collect();
        self
    }

    /// The things of `ids` may fade one day.
    #[must_use]
    pub fn with_fading(mut self, ids: impl IntoIterator<Item = EntityId>) -> Self {
        self.fading = ids.into_iter().collect();
        self
    }

    /// The thing may fade.
    pub fn is_fading(&self, id: EntityId) -> bool {
        self.fading.contains(&id)
    }

    /// The table of shades that goes with [`Self::table`] for `subs`
    /// submarines: `shades` gives the shade of a fading thing. Empty while
    /// nothing is darker.
    pub fn shades(&self, subs: usize, shades: &HashMap<EntityId, f32>) -> Vec<f32> {
        if shades.is_empty() {
            return Vec::new();
        }
        let mut out = vec![0.0; subs];
        let of = |(id, _, _): &(EntityId, usize, [f32; 2])| shades.get(id).copied();
        out.extend(self.things.iter().map(|t| of(t).unwrap_or(0.0)));
        out
    }

    /// The entity belongs to a layer that events switch.
    pub fn is_switched(&self, e: &abyssal_sim::MapEntity) -> bool {
        !self.layers.is_empty()
            && !e.hidden_in_game
            && !e.layer.is_empty()
            && self.layers.contains(&e.layer.to_lowercase())
    }

    /// Adds a thing at `at` in the loaded scene; its number among the
    /// things, from 1.
    pub fn add(&mut self, id: EntityId, sub: usize, at: [f32; 2], switched: bool) -> usize {
        if switched {
            self.switched.insert(id);
        }
        self.things.push((id, sub, at));
        self.things.len()
    }

    /// The parts of submarine `k` are loose.
    pub fn is_loose(&self, k: usize) -> bool {
        self.subs.contains(&k)
    }

    /// The table of offsets of a frame: `subs`, then one entry per thing.
    /// `hidden`: the thing's layer is off now.
    pub fn table(
        &self,
        subs: &[[f32; 2]],
        pull: Option<&Pull<'_>>,
        hidden: &dyn Fn(EntityId) -> bool,
    ) -> Vec<[f32; 2]> {
        let mut out = subs.to_vec();
        out.extend(self.things.iter().map(|&(id, sub, at)| {
            if self.switched.contains(&id) && hidden(id) {
                return OUT_OF_SIGHT;
            }
            let o = subs.get(sub).copied().unwrap_or([0.0; 2]);
            let pull = pull.filter(|_| self.is_loose(sub));
            let more = pull.map_or([0.0; 2], |p| p.offset(id, [at[0] + o[0], at[1] + o[1]]));
            [o[0] + more[0], o[1] + more[1]]
        }));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_world::missions::end::Collapse;

    const DT: f32 = 1.0 / 60.0;
    const BOSS: [f32; 2] = [10_000.0, -2000.0];

    fn scene(state: i32, phase: Phase, time: Option<f32>) -> EndScene<'static> {
        EndScene {
            state,
            phase,
            boss: Some(EntityId(7)),
            collapse: time.map(|time| Collapse {
                origin: BOSS,
                time,
                strength: time / COLLAPSE_TIME,
            }),
            sound: "rumble",
        }
    }

    struct Stage {
        scenes: EndScenes,
        camera: GameCamera,
        effects: LevelEffects,
        flashes: u32,
        sounds: Vec<String>,
    }

    impl Stage {
        fn new() -> Self {
            Self {
                scenes: EndScenes::default(),
                camera: GameCamera::new([100.0, 50.0], (1920, 1080)),
                effects: LevelEffects::new(None),
                flashes: 0,
                sounds: Vec::new(),
            }
        }

        fn run(&mut self, seconds: f32, scene: &dyn Fn(f32) -> EndScene<'static>) {
            for i in 0..(seconds / DT).round() as u32 {
                let now = scene(i as f32 * DT);
                EndScenes::shake(Some(&now), &mut self.camera, &|_, _| 0.5);
                let out = self.scenes.tick(
                    Some(now),
                    Some(BOSS),
                    1.0,
                    DT,
                    &mut self.camera,
                    &mut self.effects,
                    &mut |_, _| 50.0,
                );
                self.flashes += u32::from(out.flash);
                self.sounds.extend(out.sound);
            }
        }
    }

    #[test]
    fn the_camera_visits_the_boss_and_comes_back() {
        let mut s = Stage::new();
        s.run(1.0, &|_| scene(0, Phase::Initial, None));
        s.run(2.9, &|_| scene(1, Phase::NoneDestroyed, None));
        assert!(!s.scenes.holds_camera(), "three seconds later");
        s.run(0.2, &|_| scene(1, Phase::NoneDestroyed, None));
        assert!(s.scenes.holds_camera());
        s.scenes.remember(EntityId(3));
        assert_eq!(s.scenes.give_back(), None);
        s.run(8.0, &|_| scene(1, Phase::NoneDestroyed, None));
        assert_eq!(s.camera.position, BOSS);
        assert!((s.camera.zoom - 0.3).abs() < 1e-5);
        s.run(3.1, &|_| scene(1, Phase::NoneDestroyed, None));
        assert!(!s.scenes.holds_camera());
        assert_eq!(s.scenes.give_back(), Some(EntityId(3)));
        assert!(s.sounds.is_empty());
    }

    #[test]
    fn it_wakes_and_its_death_ends_everything() {
        let mut s = Stage::new();
        s.run(11.9, &|_| scene(4, Phase::AllDestroyed, None));
        assert!(s.scenes.holds_camera() && !s.scenes.awake());
        s.run(0.2, &|_| scene(4, Phase::AllDestroyed, None));
        assert!(s.scenes.awake());
        s.run(20.0, &|t| scene(5, Phase::BossKilled, Some(t)));
        assert_eq!(s.sounds, ["rumble"]);
        assert!(s.scenes.holds_camera(), "it never comes back");
        assert!((s.camera.zoom - 0.1).abs() < 1e-5);
        assert_eq!(s.camera.shake, 200.0);
        assert!((s.camera.rotation - 0.75).abs() < 0.01);
        assert_eq!(s.flashes, 0, "fifty is more than twenty seconds");
        assert!(s.effects.aberration() > 99.0);
    }

    #[test]
    fn things_fall_into_the_origin_one_after_another() {
        let pull = |strength| Pull {
            strength,
            origin: [1000.0, 0.0],
            time: 0.0,
            noise: &|_, _| 0.5,
        };
        let (first, last) = (EntityId(1000), EntityId(999));
        let half = pull(0.5);
        assert_eq!(half.offset(first, [0.0; 2]), [500.0, 0.0]);
        let slow = half.offset(last, [0.0; 2])[0];
        assert!((62.0..64.0).contains(&slow), "{slow}");
        assert_eq!(pull(1.0).offset(last, [0.0; 2]), [1000.0, 0.0]);
    }

    /// What a layer hides is far away until it is shown; the collapse
    /// pulls nothing in submarines that are not loose.
    #[test]
    fn hidden_layers_are_out_of_sight() {
        let mut loose = Loose::default();
        assert_eq!(loose.add(EntityId(5), 0, [100.0, 0.0], true), 1);
        let subs = [[10.0, 5.0]];
        assert_eq!(loose.table(&subs, None, &|_| true)[1], OUT_OF_SIGHT);
        let pull = Pull {
            strength: 1.0,
            origin: [0.0, 0.0],
            time: 0.0,
            noise: &|_, _| 0.5,
        };
        let shown = loose.table(&subs, Some(&pull), &|_| false);
        assert_eq!(shown, [[10.0, 5.0], [10.0, 5.0]]);
    }

    /// `level-ruins-wrecks.md` §5.5: what fades has a shade of its own.
    #[test]
    fn dead_parts_get_darker_one_by_one() {
        let mut loose = Loose::default().with_fading([EntityId(5), EntityId(6)]);
        assert!(loose.is_fading(EntityId(5)) && !loose.is_fading(EntityId(7)));
        for id in [5, 6, 7] {
            loose.add(EntityId(id), 1, [0.0; 2], false);
        }
        assert!(loose.shades(2, &HashMap::default()).is_empty());
        let shades = HashMap::from_iter([(EntityId(5), 0.25), (EntityId(6), 0.5)]);
        assert_eq!(loose.shades(2, &shades), [0.0, 0.0, 0.25, 0.5, 0.0]);
        assert_eq!(loose.table(&[[0.0; 2]; 2], None, &|_| false).len(), 5);
    }

    #[test]
    fn only_loose_things_get_entries() {
        let loose = Loose {
            subs: HashSet::from_iter([1]),
            things: vec![(EntityId(1000), 1, [100.0, 0.0])],
            ..Loose::default()
        };
        let on = |_: EntityId| false;
        let subs = [[0.0, 0.0], [10.0, 5.0]];
        assert_eq!(
            loose.table(&subs, None, &on),
            [[0.0, 0.0], [10.0, 5.0], [10.0, 5.0]]
        );
        let pull = Pull {
            strength: 1.0,
            origin: [0.0, 0.0],
            time: 0.0,
            noise: &|_, _| 0.5,
        };
        // Drawn at (110, 5): it goes to the origin.
        assert_eq!(loose.table(&subs, Some(&pull), &on)[2], [-100.0, 0.0]);
        assert_eq!(loose.table(&subs, Some(&pull), &on)[1], [10.0, 5.0]);
    }

    #[test]
    fn a_projectile_pulls_until_it_is_gone() {
        let mut s = Stage::new();
        let noise = |_: f32, _: f32| 1.0;
        let pull = |s: &mut Stage, v| {
            s.scenes
                .pulled(v, [5.0, 5.0], DT, &mut s.camera, &mut s.effects, &noise);
        };
        pull(&mut s, 0.8);
        assert_eq!(s.effects.collapse(), Some((0.8, [5.0, 5.0])));
        assert!((s.effects.aberration() - 40.0).abs() < 1e-4);
        assert!((s.camera.rotation - 0.4).abs() < 1e-5);
        s.camera.rotation = 0.0;
        pull(&mut s, 0.8 - DT);
        assert_eq!(s.camera.rotation, 0.0, "it only fades now");
    }
}
