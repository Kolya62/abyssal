// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! World (positional) sound of the submarine view: client-side only, it
//! reads the simulation after each tick (snapshots, accessors, event
//! outboxes) and keeps every channel, loop and timer itself.
//! Rules: `docs/specs/world-audio.md` (status in its last section).
//!
//! Everything here is in the simulation's world space: the listener is
//! the controlled character's position or the camera centre shifted back by
//! the submarine drift the view draws with.

pub mod ambience;
pub mod bank;
pub mod characters;
pub mod health;
pub mod items;
pub mod level_objects;
pub mod muffle;
pub mod out;
pub mod repair;
pub mod ropes;
pub mod voices;
pub mod weapons;

use abyssal_core::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_audio::spatial::Listener;
use abyssal_audio::{AudioEngine, VoiceId};
use abyssal_content::characters::{CharacterPrefabs, LimbType};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::round_sound::{
    ActionType, CharacterSoundState, CharacterSounds, RoundSound, limb_sound,
    parse_character_sounds,
};
use abyssal_sim::sim::ai::enemy::{EnemyEvent, EnemyState};
use abyssal_sim::sim::characters::health::HealthEvent;
use abyssal_sim::sim::item_contacts::ItemContact;
use abyssal_sim::sim::pets::Pet;
use abyssal_sim::sim::{CharacterEvent, CharacterSnapshot, MachineEvent};
use abyssal_sim::{EntityId, Simulation};

use ambience::{
    FireRect, FireSounds, FlowGap, FlowSounds, HullCreak, RandomAmbience, SubMotion, WaterAmbience,
    WaterListener,
};
use bank::{Decoder, WorldEntry, WorldSounds};
use characters::{CharacterVoice, StepTimes};
use items::{ComponentState, ItemEnv, property_gain};
use muffle::{GapDoor, GapNode, Hearing, HullGraph, HullNode, WorldRect, should_muffle};
use out::{EngineOut, Output, Play, Voices};

/// Default range of damage sounds (§2.3).
// Matches original behaviour: damage sounds default to range 2000, gain 1.
pub(super) const DAMAGE_RANGE: f32 = 2000.0;
/// Range of splash sounds and body impact damage sounds (§13, §8.5).
// Matches original behaviour: 800.
const SPLASH_RANGE: f32 = 800.0;
/// Display px per metre.
const PX_PER_M: f32 = 100.0;

/// The controlled character, for the `onlyinsamesub` rule.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Controlled {
    /// Submarine it is in.
    pub sub: Option<usize>,
}

/// What every play request reads (§3, §4.5).
pub struct Cx<'a> {
    /// The listener (last set by the frame, §3.1).
    pub listener: Listener,
    /// Hulls and gaps.
    pub graph: &'a HullGraph,
    /// The controlled character's hearing, if any.
    pub hearing: Option<Hearing>,
    /// The controlled character, if any.
    pub controlled: Option<Controlled>,
    /// Step length (s).
    pub dt: f32,
}

impl Cx<'_> {
    /// The muffle decision (§4.5).
    pub fn muffled(&self, position: [f32; 2], range: f32, guess: Option<usize>) -> bool {
        should_muffle(self.graph, self.hearing.as_ref(), position, range, guess)
    }
}

/// A pitch drawn from a round sound's range (§5.3); values outside
/// 0.25…4 are reported (the mixer clamps them).
pub fn round_pitch(s: &RoundSound, rng: &mut fastrand::Rng) -> f32 {
    let [a, b] = s.pitch;
    let p = a + (b - a) * rng.f32();
    if !(abyssal_audio::PITCH_RANGE.0..=abyssal_audio::PITCH_RANGE.1).contains(&p) {
        tracing::error!("{}: frequency multiplier {p} outside 0.25…4", s.file);
    }
    p
}

/// Form A (§5.5): a round sound at a position, range-gated, muffled unless
/// `dontmuffle`, random pitch.
#[allow(clippy::too_many_arguments)]
pub fn play_round(
    s: &RoundSound,
    gain: Option<f32>,
    position: [f32; 2],
    guess: Option<usize>,
    cx: &Cx<'_>,
    out: &mut dyn Output,
    decoder: &mut Decoder,
    rng: &mut fastrand::Rng,
) -> Option<VoiceId> {
    if cx.listener.distance_2d(position) > s.range {
        return None;
    }
    let data = decoder.get(&s.path)?;
    out.play(Play {
        pitch: round_pitch(s, rng),
        muffled: !s.dont_muffle && cx.muffled(position, s.range, guess),
        mute_music: s.mute_background_music,
        ..Play::at(data, position, s.range, gain.unwrap_or(s.volume))
    })
}

/// Form B (§2.1): a random entry of a tag at a position with its own
/// `volume`/`range` unless given; range-gated and muffled.
#[allow(clippy::too_many_arguments)]
pub fn play_tag(
    tag: &str,
    position: [f32; 2],
    gain: Option<f32>,
    range: Option<f32>,
    guess: Option<usize>,
    cx: &Cx<'_>,
    sounds: &WorldSounds,
    out: &mut dyn Output,
    decoder: &mut Decoder,
    rng: &mut fastrand::Rng,
) -> Option<VoiceId> {
    let entry = sounds.tag(tag, rng)?;
    let range = range.unwrap_or(entry.sound.range);
    if cx.listener.distance_2d(position) > range {
        return None;
    }
    let data = decoder.get(&entry.path)?;
    out.play(Play {
        muffled: cx.muffled(position, range, guess),
        ..Play::at(data, position, range, gain.unwrap_or(entry.sound.volume))
    })
}

/// Form C for damage sounds (§2.3 step 6): no range gate; muffled unless
/// `ignoremuffling`.
#[allow(clippy::too_many_arguments)]
pub fn play_damage(
    kind: &str,
    damage: f32,
    position: [f32; 2],
    range: f32,
    tags: Option<&[String]>,
    cx: &Cx<'_>,
    sounds: &WorldSounds,
    out: &mut dyn Output,
    decoder: &mut Decoder,
    rng: &mut fastrand::Rng,
) -> Option<VoiceId> {
    play_damage_gain(
        kind, damage, position, range, 1.0, tags, cx, sounds, out, decoder, rng,
    )
}

/// [`play_damage`] with a gain (the depth `Pressure` sound, §9).
#[allow(clippy::too_many_arguments)]
pub fn play_damage_gain(
    kind: &str,
    damage: f32,
    position: [f32; 2],
    range: f32,
    gain: f32,
    tags: Option<&[String]>,
    cx: &Cx<'_>,
    sounds: &WorldSounds,
    out: &mut dyn Output,
    decoder: &mut Decoder,
    rng: &mut fastrand::Rng,
) -> Option<VoiceId> {
    let entry = sounds.damage(kind, damage, tags, rng)?;
    let data = decoder.get(&entry.path)?;
    let muffled = !entry.sound.ignore_muffling && cx.muffled(position, range, None);
    out.play(Play {
        muffled,
        ..Play::at(data, position, range, gain)
    })
}

/// Form C for splashes (§13): gain 1, range 800, muffled, not gated.
pub fn play_splash(
    position: [f32; 2],
    strength: f32,
    cx: &Cx<'_>,
    sounds: &WorldSounds,
    out: &mut dyn Output,
    decoder: &mut Decoder,
    rng: &mut fastrand::Rng,
) -> Option<VoiceId> {
    let entry = sounds.splash(strength, rng)?;
    let data = decoder.get(&entry.path)?;
    out.play(Play {
        muffled: cx.muffled(position, SPLASH_RANGE, None),
        ..Play::at(data, position, SPLASH_RANGE, 1.0)
    })
}

/// Sound state of one item with component sounds.
struct ItemState {
    id: EntityId,
    prefab: usize,
    components: Vec<ComponentState>,
    intact: bool,
    door: Option<(usize, bool)>,
    hull: Option<usize>,
}

/// Sound state of one character.
struct CharacterState {
    voice: CharacterVoice,
    steps: StepTimes,
}

/// Resolves a content path (`raw`) of a package (by name) to a file.
pub type PackageResolve = dyn Fn(&str, &str) -> Option<PathBuf> + Send;

/// What could be heard in a tick and nobody else asks for.
#[derive(Debug, Default)]
pub struct TickSounds {
    enemies: Vec<EnemyEvent>,
    ropes: Vec<abyssal_sim::sim::ropes::RopeEvent>,
    level: Vec<abyssal_sim::sim::sub_level::LevelSound>,
}

impl TickSounds {
    /// Takes the events of the last tick.
    pub fn take(sim: &mut Simulation) -> Self {
        Self {
            enemies: sim.take_enemy_events(),
            ropes: sim.take_rope_events(),
            level: sim.drain_level_sounds(),
        }
    }
}

/// What the view tells the world sounds each tick.
pub struct TickInputs<'a> {
    /// The rooms and openings as the tick left them.
    pub flow: &'a abyssal_sim::sim::FlowView,
    /// Every character as the tick left it.
    pub people: &'a [CharacterSnapshot],
    /// The controlled character.
    pub controlled: Option<EntityId>,
    /// Camera view centre in simulation world space.
    pub view_centre: [f32; 2],
    /// Item and structure prefabs.
    pub prefabs: &'a MapPrefabs,
    /// Character prefabs.
    pub characters: &'a CharacterPrefabs,
    /// The weapon events of the tick (`Simulation::take_weapon_events`).
    pub weapon_events: &'a [abyssal_sim::sim::weapons::WeaponEvent],
    /// The interaction events of the tick
    /// (`Simulation::take_interaction_events`).
    pub interaction_events: &'a [abyssal_sim::sim::interaction::InteractionEvent],
    /// Doors that just refused to open.
    pub failed_doors: &'a [EntityId],
    /// The wall events of the tick (`Simulation::drain_wall_events`).
    pub wall_events: &'a [abyssal_sim::sim::WallEvent],
    /// Steps, impacts, severing, health and what items ran into.
    pub bodies: super::body_particles::BodyEvents<'a>,
}

/// The world sounds of the submarine view.
pub struct WorldAudio {
    decoder: Decoder,
    sounds: WorldSounds,
    voices: Voices,
    rng: fastrand::Rng,
    listener: Listener,
    items: Vec<ItemState>,
    /// The component sounds of each item prefab met so far.
    item_defs: HashMap<usize, Vec<Arc<abyssal_content::round_sound::ComponentSounds>>>,
    /// When the list of items last changed, as far as `items` knows.
    order_changed: Option<abyssal_sim::sim::audio::ItemsVersion>,
    doors: Vec<EntityId>,
    characters: HashMap<EntityId, CharacterState>,
    species: HashMap<String, Arc<CharacterSounds>>,
    resolve: Box<PackageResolve>,
    water: WaterAmbience,
    random: RandomAmbience,
    creak: HullCreak,
    flow: FlowSounds,
    fire: FireSounds,
    /// Heartbeat and drowning of the controlled character.
    health: health::HealthSounds,
    weapons: weapons::WeaponAudio,
    /// Rope snap and reel sounds (`ropes.md` §12).
    ropes: ropes::RopeAudio,
    time: f64,
    /// The connection panel's rewiring loop (`wiring.md` §5.10).
    rewire: Option<VoiceId>,
    /// Item repair loops (`repair.md` §9).
    repair: repair::RepairLoops,
    /// The line of the player's turret, while torpedoes follow it.
    line: repair::RepairLoops,
    /// Level objects and level flashes.
    level: level_objects::LevelObjectVoices,
    impacts: characters::ImpactTimes,
    /// Weak radios of players who talk (`net-voice.md` §6.2).
    noises: voices::Noises,
}

impl WorldAudio {
    /// Registers the items with sounds and starts decoding the sounds they
    /// and the sounds files use. `resolve` turns a character file's sound
    /// paths into files through its package (`%ModDir%`); `kept` holds the sounds of
    /// the round before.
    pub fn new(
        world_sounds: Vec<WorldEntry>,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        resolve: Box<PackageResolve>,
        kept: bank::KeptSounds,
    ) -> Self {
        let mut decoder = Decoder::with(kept);
        let sounds = WorldSounds::new(world_sounds);
        for e in sounds.entries() {
            decoder.request(&e.path);
        }
        let mut audio = Self {
            decoder,
            sounds,
            voices: Voices::default(),
            rng: fastrand::Rng::new(),
            listener: Listener::default(),
            items: Vec::new(),
            item_defs: HashMap::default(),
            order_changed: None,
            doors: Vec::new(),
            characters: HashMap::default(),
            species: HashMap::default(),
            resolve,
            water: WaterAmbience::default(),
            random: RandomAmbience::default(),
            creak: HullCreak::default(),
            flow: FlowSounds::default(),
            fire: FireSounds::default(),
            health: health::HealthSounds::default(),
            weapons: weapons::WeaponAudio::new(Box::new(|_| None)),
            ropes: ropes::RopeAudio::default(),
            time: 0.0,
            rewire: None,
            repair: repair::RepairLoops::default(),
            line: repair::RepairLoops::default(),
            level: level_objects::LevelObjectVoices::default(),
            impacts: characters::ImpactTimes::default(),
            noises: voices::Noises::default(),
        };
        audio.refresh_items(sim, prefabs, None);
        tracing::info!(
            "world sounds: {} sounds-file entries, {} items with sounds",
            audio.sounds.entries().len(),
            audio.items.len()
        );
        audio
    }

    /// Follows the items of the world: those bought, made or spawned since
    /// the last call get their sounds, those that are gone fall silent.
    fn refresh_items(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        engine: Option<&AudioEngine>,
    ) {
        let version = sim.items_version();
        if self.order_changed == Some(version) {
            return;
        }
        self.order_changed = Some(version);
        let now = sim.item_kinds();
        // Ids are used again: the prefab tells a new item from the old one.
        let there: abyssal_core::collections::HashSet<_> = now.iter().copied().collect();
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        self.items.retain_mut(|i| {
            let stays = there.contains(&(i.id, i.prefab));
            if !stays {
                for c in &mut i.components {
                    c.stop_loop(&mut out);
                }
            }
            stays
        });
        let known: abyssal_core::collections::HashSet<_> =
            self.items.iter().map(|i| i.id).collect();
        self.doors.clear();
        for (id, kind) in now {
            if sim.door_audio(id).is_some() {
                self.doors.push(id);
            }
            if known.contains(&id) {
                continue;
            }
            let Some(prefab) = prefabs.items.get(kind) else {
                continue;
            };
            let decoder = &mut self.decoder;
            let defs = self.item_defs.entry(kind).or_insert_with(|| {
                for error in &prefab.sounds.errors {
                    tracing::warn!("item {}: {error}", prefab.identifier);
                }
                for c in &prefab.sounds.components {
                    for s in c.groups.iter().flat_map(|g| &g.sounds) {
                        decoder.request(&s.sound.path);
                    }
                    if let Some(p) = &c.power_on {
                        decoder.request(&p.path);
                    }
                }
                let components = prefab.sounds.components.iter();
                components.map(|c| Arc::new(c.clone())).collect()
            });
            if defs.is_empty() {
                continue;
            }
            let door = prefab
                .door
                .as_ref()
                .and_then(|d| sim.door_audio(id).map(|state| (d.component, state.open)));
            self.items.push(ItemState {
                id,
                prefab: kind,
                components: defs.iter().cloned().map(ComponentState::new).collect(),
                intact: sim.item_audio(id).is_none_or(|a| a.condition.0 > 0.0),
                door,
                hull: None,
            });
        }
    }

    /// Per rendered frame: places the listener (§3.1), takes finished
    /// decodes and ended voices. Returns whether a playing world sound
    /// mutes the background music (§14.4).
    pub fn frame(&mut self, listener: Listener, engine: Option<&AudioEngine>) -> bool {
        self.listener = listener;
        if let Some(engine) = engine {
            engine.set_listener_position(listener);
        }
        self.decoder.poll();
        self.voices.poll(engine);
        self.voices.mutes_music()
    }

    /// Hulls and gaps in world space, with the doors of the gaps.
    fn graph(
        &self,
        sim: &Simulation,
        flow: &abyssal_sim::sim::FlowView,
    ) -> (HullGraph, HashMap<EntityId, usize>) {
        let offset = |sub: usize| flow.sub_world.get(sub).copied().unwrap_or([0.0; 2]);
        let rect = |sub: usize, r: &abyssal_sim::Rect| {
            let o = offset(sub);
            WorldRect {
                left: o[0] + r.x as f32,
                top: o[1] + r.y as f32,
                width: r.w as f32,
                height: r.h as f32,
            }
        };
        let mut door_of_gap: HashMap<EntityId, GapDoor> = HashMap::default();
        for &d in &self.doors {
            if let Some(a) = sim.door_audio(d)
                && let Some(gap) = a.gap
            {
                door_of_gap.insert(
                    gap,
                    GapDoor {
                        open: a.open,
                        amount: a.amount,
                        broken: a.broken,
                    },
                );
            }
        }
        let graph = HullGraph {
            hulls: flow
                .hulls
                .iter()
                .map(|h| HullNode {
                    rect: rect(h.sub, &h.rect),
                    gaps: h.gaps.clone(),
                })
                .collect(),
            gaps: flow
                .gaps
                .iter()
                .map(|g| GapNode {
                    rect: rect(g.sub, &g.rect),
                    horizontal: g.horizontal,
                    links: g.links.clone(),
                    open: g.open,
                    door: door_of_gap.get(&g.id).copied(),
                })
                .collect(),
        };
        let index = flow
            .hulls
            .iter()
            .enumerate()
            .map(|(i, h)| (h.id, i))
            .collect();
        (graph, index)
    }

    /// One simulation tick's sounds (§15 step 2a and the client parts of
    /// 2b), right after `Simulation::tick`.
    pub fn tick(
        &mut self,
        sim: &Simulation,
        heard: TickSounds,
        inputs: &TickInputs<'_>,
        engine: Option<&AudioEngine>,
    ) {
        let dt = abyssal_sim::sim::STEP as f32;
        self.time += f64::from(dt);
        let (character_events, health_events) = (inputs.bodies.characters, inputs.bodies.health);
        let TickSounds {
            enemies: enemy_events,
            ropes: rope_events,
            level: level_sounds,
        } = heard;
        self.refresh_items(sim, inputs.prefabs, engine);
        let flow = inputs.flow;
        let (graph, hull_index) = self.graph(sim, flow);
        let snapshots = inputs.people;
        let controlled = inputs
            .controlled
            .and_then(|id| snapshots.iter().find(|c| c.id == id));
        let hearing = controlled.map(|c| Hearing {
            hull: c.hull.and_then(|h| hull_index.get(&h).copied()),
            position: c.collider.position,
            head_in_water: c
                .limbs
                .iter()
                .any(|l| l.limb_type == LimbType::Head && l.in_water),
            low_pass: sim.hearing(c.id),
        });
        let cx = Cx {
            listener: self.listener,
            graph: &graph,
            hearing,
            controlled: controlled.map(|c| Controlled { sub: c.submarine }),
            dt,
        };
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        let rng = &mut self.rng;
        let decoder = &mut self.decoder;
        let sounds = &self.sounds;

        // Ambience (§10.1–§10.3), flow (§11), fire (§12).
        let physics = sim.physics();
        let subs: Vec<SubMotion> = (0..sim
            .world()
            .resource::<abyssal_sim::sim::SubFrames>()
            .world
            .len())
            .map(|i| {
                let v = physics.submarine_velocity(i);
                SubMotion {
                    position: physics.submarine_world_position(i).unwrap_or([0.0; 2]),
                    velocity: [v.x, v.y],
                }
            })
            .collect();
        let water_listener = controlled.map(|c| WaterListener {
            sub: c.submarine,
            head_in_water: hearing.is_some_and(|h| h.head_in_water),
            limb_speed: c.limbs.first().map_or(0.0, |l| speed_m(&l.body)),
            alive: c.alive,
            // No pressure timer is exposed yet.
            pressure: 0.0,
        });
        let mix = ambience::water_mix(water_listener.as_ref(), &subs, inputs.view_centre);
        // No level: `waterambiencevolume` 1.
        self.water
            .step(mix, 1.0, 0.0, dt, sounds, &mut out, decoder);
        self.random.step(&cx, sounds, &mut out, decoder, rng);
        let creak_hull = cx
            .hearing
            .and_then(|h| h.hull)
            .map(|h| (h, graph.hulls[h].rect.center()));
        let centre = |h: usize| graph.hulls.get(h).map(|n| n.rect.center());
        // Depth below the level top of the controlled character's sub
        // (§10.3); no level: depth 0 → creak volume 0.4.
        let depth = sim
            .level()
            .zip(controlled.and_then(|c| c.submarine))
            .and_then(|(l, s)| {
                let p = physics.submarine_world_position(s)?;
                Some((p[1] - l.height).abs() / 100.0)
            })
            .unwrap_or(0.0);
        let volume = ambience::creak_volume(depth);
        self.creak.step(
            creak_hull, &centre, volume, &cx, sounds, &mut out, decoder, rng,
        );
        // Submarine collisions with the level and depth sounds (§9).
        for ev in &level_sounds {
            use abyssal_sim::sim::sub_level::LevelSound;
            match ev {
                LevelSound::Collision {
                    position,
                    damage,
                    range,
                    slash,
                    structure,
                } => {
                    let tags = structure
                        .map(|id| weapons::structure_tags(sim, inputs.prefabs, id))
                        .unwrap_or_default();
                    let kind = if *slash {
                        "StructureSlash"
                    } else {
                        "StructureBlunt"
                    };
                    play_damage(
                        kind,
                        *damage,
                        *position,
                        *range,
                        Some(&tags),
                        &cx,
                        sounds,
                        &mut out,
                        decoder,
                        rng,
                    );
                }
                LevelSound::Pressure {
                    position,
                    damage,
                    gain,
                    range,
                } => {
                    play_damage_gain(
                        "Pressure", *damage, *position, *range, *gain, None, &cx, sounds, &mut out,
                        decoder, rng,
                    );
                }
                LevelSound::WallStrain {
                    structure,
                    position,
                    damage,
                    range,
                } => {
                    let tags = weapons::structure_tags(sim, inputs.prefabs, *structure);
                    play_damage(
                        "StructureBlunt",
                        *damage,
                        *position,
                        *range,
                        Some(&tags),
                        &cx,
                        sounds,
                        &mut out,
                        decoder,
                        rng,
                    );
                }
                LevelSound::LevelWallBroken { position } => {
                    play_tag(
                        "icebreak", *position, None, None, None, &cx, sounds, &mut out, decoder,
                        rng,
                    );
                }
            }
        }
        // Breaches and struck walls (`wall-damage.md` §6.7 step 4, §4.2
        // step 4).
        for e in inputs.wall_events {
            use abyssal_sim::sim::WallEvent;
            match e {
                WallEvent::Breach(b) => {
                    play_tag(
                        "ricochet", b.position, None, None, None, &cx, sounds, &mut out, decoder,
                        rng,
                    );
                }
                WallEvent::Thud {
                    structure,
                    impact,
                    position,
                } => {
                    let tags = weapons::structure_tags(sim, inputs.prefabs, *structure);
                    play_damage(
                        "StructureBlunt",
                        *impact,
                        *position,
                        DAMAGE_RANGE,
                        Some(&tags),
                        &cx,
                        sounds,
                        &mut out,
                        decoder,
                        rng,
                    );
                }
                WallEvent::AttackSound {
                    structure,
                    prefab,
                    kind,
                    damage,
                    position,
                } => {
                    let tags = weapons::structure_tags(sim, inputs.prefabs, *structure);
                    let own = inputs
                        .prefabs
                        .structures
                        .get(*prefab)
                        .map_or("", |p| p.damage_sound.as_str());
                    play_damage(
                        if own.is_empty() { kind } else { own },
                        *damage,
                        *position,
                        DAMAGE_RANGE,
                        Some(&tags),
                        &cx,
                        sounds,
                        &mut out,
                        decoder,
                        rng,
                    );
                }
                _ => {}
            }
        }
        // Heartbeat and drowning (`character-health.md` §9.3).
        let own = controlled.and_then(|c| {
            let h = c.health.as_ref().filter(|h| h.alive)?;
            Some((
                health::HealthHearing {
                    id: c.id,
                    oxygen: h.oxygen,
                    unconscious: h.unconscious,
                    female: c
                        .info
                        .as_ref()
                        .is_some_and(|i| i.head_tags.iter().any(|t| t == "female")),
                },
                c.collider.position,
            ))
        });
        for tag in self.health.step(own.map(|(h, _)| h), dt) {
            if let Some((_, at)) = own {
                play_tag(
                    tag, at, None, None, None, &cx, sounds, &mut out, decoder, rng,
                );
            }
        }
        // An explosion that hurt the head makes the ears ring (§7).
        for e in inputs.weapon_events {
            if let abyssal_sim::sim::weapons::WeaponEvent::Tinnitus { character, volume } = e
                && own.as_ref().is_some_and(|(h, _)| h.id == *character)
            {
                let at = self.listener.position;
                let gain = Some(*volume);
                play_tag(
                    "tinnitus", at, gain, None, None, &cx, sounds, &mut out, decoder, rng,
                );
            }
        }
        let gaps: Vec<FlowGap> = flow
            .gaps
            .iter()
            .zip(&graph.gaps)
            .map(|(g, node)| FlowGap {
                centre: node.rect.center(),
                open: g.open,
                force: g.smoothed_force,
                outside: g.links.len() < 2,
                linked_rooms: linked_rooms(flow, &g.links),
            })
            .collect();
        let mut targets =
            ambience::flow_targets(&gaps, self.listener.position, sounds.flow().len());
        // A flood only the player hears (`afflictions.md` §7.3 item 1).
        if sim.imagines_flood()
            && let Some(quietest) = targets.first_mut()
        {
            *quietest = quietest.map(|v| v.max(1.0));
        }
        self.flow.step(&targets, &cx, sounds, &mut out, decoder);
        let fires: Vec<FireRect> = sim
            .fires()
            .iter()
            .map(|f| FireRect {
                position: f.position,
                size: f.size,
            })
            .collect();
        let contributions = ambience::fire_contributions(&fires, self.listener.position);
        self.fire
            .step(&contributions, &cx, sounds, &mut out, decoder, rng);

        // Items (§6).
        let pings: Vec<EntityId> = sim
            .machine_events()
            .iter()
            .filter_map(|e| match e {
                MachineEvent::SonarPing { item, .. } => Some(*item),
                _ => None,
            })
            .collect();
        // `holdable.md` §11: a successful use of a holdable component plays
        // its `OnUse` (weapon components play theirs from the weapon
        // events).
        let used: Vec<(EntityId, usize)> = inputs
            .interaction_events
            .iter()
            .filter_map(|e| match e {
                abyssal_sim::sim::interaction::InteractionEvent::Used {
                    item,
                    component,
                    secondary: false,
                    ..
                } => sim
                    .world()
                    .get::<abyssal_sim::sim::GameId>(*item)
                    .map(|g| (g.0, *component)),
                _ => None,
            })
            .collect();
        // `medical-treatment.md` §2.1 step 4.3: a treatment plays the
        // component's success/failure sounds, then its `OnUse` sounds.
        let treated: Vec<(EntityId, usize, bool)> = inputs
            .interaction_events
            .iter()
            .filter_map(|e| match e {
                abyssal_sim::sim::interaction::InteractionEvent::Treated {
                    item,
                    component,
                    success,
                    ..
                } => sim
                    .world()
                    .get::<abyssal_sim::sim::GameId>(*item)
                    .map(|g| (g.0, *component, *success)),
                _ => None,
            })
            .collect();
        // Doors that were just moved with a crowbar.
        let forced: Vec<EntityId> = inputs
            .interaction_events
            .iter()
            .filter_map(|e| match e {
                abyssal_sim::sim::interaction::InteractionEvent::DoorToggled {
                    item,
                    forced: true,
                    ..
                } => sim.world().get::<abyssal_sim::sim::GameId>(*item),
                _ => None,
            })
            .map(|g| g.0)
            .collect();
        // `prosthetics.md` §8: the install sound of a fitted prosthesis.
        let fitted: Vec<(EntityId, usize)> = sim
            .prosthetic_events()
            .iter()
            .map(|e| match e {
                abyssal_sim::sim::characters::prosthetics::ProstheticEvent::Fitted {
                    item,
                    component,
                    ..
                } => (*item, *component),
            })
            .collect();
        for item in &mut self.items {
            let Some(audio) = sim.item_audio(item.id) else {
                continue;
            };
            let Some(prefab) = inputs.prefabs.items.get(item.prefab) else {
                continue;
            };
            item.hull = graph.hull_at(audio.position, item.hull);
            let intact = audio.condition.0 > 0.0;
            let broke = item.intact && !intact;
            item.intact = intact;
            let door_change = item.door.and_then(|(component, was_open)| {
                let state = sim.door_audio(item.id)?;
                item.door = Some((component, state.open));
                (state.open != was_open && !state.broken).then_some((component, state.open))
            });
            let pinged = pings.contains(&item.id);
            let id = item.id;
            for c in &mut item.components {
                let k = c.defs.component;
                let gain = |s: &RoundSound| effective_gain(sim, prefab, id, k, audio.condition, s);
                let env = ItemEnv {
                    item_id: id.0,
                    position: audio.position,
                    hull: item.hull,
                    sub: Some(audio.sub),
                    gain: &gain,
                };
                if broke {
                    c.play(
                        ActionType::OnBroken,
                        None,
                        &env,
                        &cx,
                        &mut out,
                        decoder,
                        rng,
                    );
                    c.stop_type(ActionType::OnActive, &mut out);
                }
                if let Some((component, open)) = door_change
                    && component == k
                {
                    // doors.md §5: the crowbar's sound when it was forced,
                    // else OnOpen / OnClose when the door has them, else
                    // OnUse.
                    let kind = if forced.contains(&id) {
                        ActionType::OnPicked
                    } else if open && c.defs.group(ActionType::OnOpen).is_some() {
                        ActionType::OnOpen
                    } else if !open && c.defs.group(ActionType::OnClose).is_some() {
                        ActionType::OnClose
                    } else {
                        c.used = true;
                        ActionType::OnUse
                    };
                    c.play(kind, None, &env, &cx, &mut out, decoder, rng);
                }
                if inputs.failed_doors.contains(&id)
                    && item.door.is_some_and(|(component, _)| component == k)
                {
                    let kind = ActionType::OnFailure;
                    c.play(kind, None, &env, &cx, &mut out, decoder, rng);
                }
                if let Some(&(_, _, success)) =
                    treated.iter().find(|(i, kk, _)| *i == id && *kk == k)
                {
                    let kind = if success {
                        ActionType::OnSuccess
                    } else {
                        ActionType::OnFailure
                    };
                    for kind in [kind, ActionType::OnUse] {
                        c.play(kind, None, &env, &cx, &mut out, decoder, rng);
                    }
                }
                if fitted.contains(&(id, k)) {
                    c.play(
                        ActionType::OnEquippedAsProsthetic,
                        None,
                        &env,
                        &cx,
                        &mut out,
                        decoder,
                        rng,
                    );
                }
                // §6.6: every use that succeeds (tools, sprayers, scooters,
                // instruments, buttons and levers). A loop plays while the
                // uses go on and stops on the first update without.
                if used.contains(&(id, k))
                    && prefab
                        .components
                        .get(k)
                        .is_some_and(|d| sounds_on_use(&d.name))
                {
                    c.used = true;
                    c.play(ActionType::OnUse, None, &env, &cx, &mut out, decoder, rng);
                }
                if pinged
                    && prefab
                        .components
                        .get(k)
                        .is_some_and(|d| d.name.eq_ignore_ascii_case("sonar"))
                {
                    // sonar.md §4: each ping uses the item; its OnUse plays.
                    c.used = true;
                    c.play(ActionType::OnUse, None, &env, &cx, &mut out, decoder, rng);
                }
                let active = sim.component_active(id, k);
                c.drive(active, !intact, &env, &cx, &mut out, decoder, rng);
                if let Some(power) = sim.component_power(id, k) {
                    let consumes = power.power_consumption > 0.0 || power.current_consumption > 0.0;
                    c.power_on(
                        consumes,
                        power.voltage,
                        power.min_voltage,
                        &env,
                        &cx,
                        &mut out,
                        decoder,
                        rng,
                    );
                }
            }
        }

        // Characters (§8).
        self.characters
            .retain(|id, _| snapshots.iter().any(|c| c.id == *id));
        for c in snapshots {
            let sounds_of = species_sounds(
                &mut self.species,
                inputs.characters,
                &c.species,
                &*self.resolve,
            );
            let state = self
                .characters
                .entry(c.id)
                .or_insert_with(|| CharacterState {
                    voice: CharacterVoice::new(sounds_of.interval, rng),
                    steps: StepTimes::default(),
                });
            if c.alive && state.voice.count_down(dt) {
                // §8.3: enemy AI characters try an idle or attack sound;
                // a refused play leaves the timer due (retried next
                // update). Human AI species with sounds are not modelled.
                let wanted = match sim.enemy_state(c.id) {
                    Some(EnemyState::Attack) if rng.bool() => Some(CharacterSoundState::Attack),
                    Some(EnemyState::PlayDead | EnemyState::Freeze | EnemyState::Hiding) | None => {
                        None
                    }
                    // An unhappy or hungry pet (`pets.md` §9).
                    Some(_) if sim.pet(c.id).is_some_and(Pet::complains) => {
                        Some(CharacterSoundState::Unhappy)
                    }
                    Some(_) => Some(CharacterSoundState::Idle),
                };
                if let Some(wanted) = wanted {
                    state.voice.play(
                        wanted,
                        1.0,
                        0.0,
                        &sounds_of,
                        c.info.as_ref().map(|i| i.head_tags.as_slice()),
                        c.collider.position,
                        c.hull.and_then(|h| hull_index.get(&h).copied()),
                        &cx,
                        &mut out,
                        decoder,
                        rng,
                    );
                }
            }
        }
        for e in character_events {
            match e {
                CharacterEvent::Step {
                    character,
                    limb,
                    climbing,
                } => {
                    let Some(c) = snapshots.iter().find(|c| c.id == *character) else {
                        continue;
                    };
                    let Some(state) = self.characters.get_mut(character) else {
                        continue;
                    };
                    let mut sx = SoundCx {
                        sounds: &self.sounds,
                        decoder: &mut self.decoder,
                        rng: &mut self.rng,
                    };
                    let step = Step {
                        limb: *limb,
                        climbing: *climbing,
                        time: self.time,
                    };
                    step_sound(
                        c,
                        step,
                        state,
                        flow,
                        &hull_index,
                        inputs,
                        &cx,
                        &mut out,
                        &mut sx,
                    );
                }
                // `doors.md` §9: a limb hit by a closing door.
                CharacterEvent::PushedByDoor { point, .. } => {
                    play_damage(
                        "LimbBlunt",
                        1.0,
                        *point,
                        SPLASH_RANGE,
                        None,
                        &cx,
                        &self.sounds,
                        &mut out,
                        &mut self.decoder,
                        &mut self.rng,
                    );
                }
                CharacterEvent::ImpactDamage {
                    character, amount, ..
                } => {
                    let Some(c) = snapshots.iter().find(|c| c.id == *character) else {
                        continue;
                    };
                    // §8.5: LimbBlunt with D = the strongest impact so far,
                    // at the collider, range 800.
                    let strongest = sim
                        .character(*character)
                        .map_or(0.0, |(ch, _)| ch.strongest_impact);
                    let damage = strongest.max(amount / 10.0);
                    play_damage(
                        "LimbBlunt",
                        damage,
                        c.collider.position,
                        SPLASH_RANGE,
                        None,
                        &cx,
                        &self.sounds,
                        &mut out,
                        &mut self.decoder,
                        &mut self.rng,
                    );
                }
                // Restored severing has no sound (`ragdoll.md` §9.5 step 6).
                CharacterEvent::Severed {
                    character,
                    joint,
                    point,
                    disable_effects: false,
                    ..
                } => {
                    let Some(c) = snapshots.iter().find(|c| c.id == *character) else {
                        continue;
                    };
                    let Some(ragdoll) = inputs.characters.ragdoll(&c.species) else {
                        continue;
                    };
                    let Some(kind) = ragdoll
                        .joints
                        .get(*joint)
                        .map(|j| j.break_sound.trim())
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
                    else {
                        continue;
                    };
                    let damage_range = self
                        .species
                        .get(&c.species.to_ascii_lowercase())
                        .and_then(|s| {
                            s.sounds
                                .iter()
                                .find(|s| s.state == CharacterSoundState::Damage)
                        })
                        .map(|s| s.sound.range);
                    // §8.5: 2 × the first Damage sound's range, else 10 ×
                    // the collider's diagonal.
                    let range = match damage_range {
                        Some(r) => 2.0 * r,
                        None => ragdoll.colliders.first().map_or(DAMAGE_RANGE, |k| {
                            let (w, h) = (2.0 * k.radius, k.height + 2.0 * k.radius);
                            10.0 * (w * w + h * h).sqrt()
                        }),
                    };
                    play_damage(
                        kind,
                        1.0,
                        *point,
                        range,
                        None,
                        &cx,
                        &self.sounds,
                        &mut out,
                        &mut self.decoder,
                        &mut self.rng,
                    );
                }
                CharacterEvent::Severed { .. } => {}
                // A limb that falls into the water (§8.5).
                CharacterEvent::Splash {
                    character,
                    at,
                    velocity,
                    ..
                } => {
                    let due = velocity[1] < 0.0
                        && self
                            .characters
                            .get_mut(character)
                            .is_some_and(|s| s.steps.splash_due(self.time));
                    if due {
                        let strength = velocity[1].abs() + self.rng.f32() * -5.0;
                        play_splash(
                            *at,
                            strength,
                            &cx,
                            &self.sounds,
                            &mut out,
                            &mut self.decoder,
                            &mut self.rng,
                        );
                    }
                }
            }
        }
        for c in inputs.bodies.items {
            match c {
                ItemContact::Impact { item, .. } => {
                    if !self.impacts.due(*item, self.time) {
                        continue;
                    }
                    let tag = weapons::item_prefab(sim, *item)
                        .and_then(|p| inputs.prefabs.items.get(p)?.sounds.impact_tag.as_deref());
                    if let (Some(tag), Some(a)) = (tag, sim.item_audio(*item)) {
                        play_tag(
                            tag,
                            a.position,
                            None,
                            None,
                            None,
                            &cx,
                            &self.sounds,
                            &mut out,
                            &mut self.decoder,
                            &mut self.rng,
                        );
                    }
                }
                ItemContact::Splash { at, velocity, .. } => {
                    let strength = velocity[1].abs() - 5.0 - 5.0 * self.rng.f32();
                    play_splash(
                        *at,
                        strength,
                        &cx,
                        &self.sounds,
                        &mut out,
                        &mut self.decoder,
                        &mut self.rng,
                    );
                }
            }
        }
        for e in health_events {
            match e {
                HealthEvent::Died { character, .. } => {
                    let Some(c) = snapshots.iter().find(|c| c.id == *character) else {
                        continue;
                    };
                    let sounds_of = species_sounds(
                        &mut self.species,
                        inputs.characters,
                        &c.species,
                        &*self.resolve,
                    );
                    if let Some(state) = self.characters.get_mut(character) {
                        state.voice.play(
                            CharacterSoundState::Die,
                            1.0,
                            0.0,
                            &sounds_of,
                            c.info.as_ref().map(|i| i.head_tags.as_slice()),
                            c.collider.position,
                            c.hull.and_then(|h| hull_index.get(&h).copied()),
                            &cx,
                            &mut out,
                            &mut self.decoder,
                            &mut self.rng,
                        );
                    }
                }
                HealthEvent::Imploded { character } => {
                    if let Some(c) = snapshots.iter().find(|c| c.id == *character) {
                        play_tag(
                            "implode",
                            c.collider.position,
                            None,
                            None,
                            c.hull.and_then(|h| hull_index.get(&h).copied()),
                            &cx,
                            &self.sounds,
                            &mut out,
                            &mut self.decoder,
                            &mut self.rng,
                        );
                    }
                }
                _ => {}
            }
        }
        // Attack sounds (min gap 3 s) and damage sounds (min gap 2 s) of
        // §8.3.
        for e in &enemy_events {
            let mut factor = 1.0;
            let (character, wanted, gap) = match *e {
                EnemyEvent::AttackSound { character } => {
                    (character, CharacterSoundState::Attack, 3.0)
                }
                EnemyEvent::PetSound {
                    character,
                    happy,
                    interval,
                } => {
                    factor = interval;
                    let state = if happy {
                        CharacterSoundState::Happy
                    } else {
                        CharacterSoundState::Unhappy
                    };
                    (character, state, 0.0)
                }
                EnemyEvent::IdleSound { character } => (character, CharacterSoundState::Idle, 0.0),
                EnemyEvent::Damaged {
                    character,
                    damage,
                    attacker,
                } => {
                    let enough = if attacker {
                        damage > 0.01
                    } else {
                        damage > 1.0
                    };
                    if !enough || sim.enemy_state(character) == Some(EnemyState::PlayDead) {
                        continue;
                    }
                    (character, CharacterSoundState::Damage, 2.0)
                }
            };
            let Some(c) = snapshots.iter().find(|c| c.id == character && c.alive) else {
                continue;
            };
            let sounds_of = species_sounds(
                &mut self.species,
                inputs.characters,
                &c.species,
                &*self.resolve,
            );
            if let Some(state) = self.characters.get_mut(&character) {
                state.voice.play(
                    wanted,
                    factor,
                    gap,
                    &sounds_of,
                    c.info.as_ref().map(|i| i.head_tags.as_slice()),
                    c.collider.position,
                    c.hull.and_then(|h| hull_index.get(&h).copied()),
                    &cx,
                    &mut out,
                    &mut self.decoder,
                    &mut self.rng,
                );
            }
        }
        // Weapons and status-effect sounds (§6.7, §7, §8.5, §9).
        let mut play = weapons::Play2 {
            cx: &cx,
            out: &mut out,
            decoder: &mut self.decoder,
            rng: &mut self.rng,
            sounds: &self.sounds,
        };
        weapons::tick(
            &mut self.weapons,
            &mut self.items,
            sim,
            inputs.prefabs,
            inputs.weapon_events,
            self.time,
            &mut play,
        );
        self.ropes.tick(
            sim,
            inputs.prefabs,
            &rope_events,
            self.weapons.resolve(),
            &mut play,
        );
    }

    /// Content path resolution of status-effect sounds (install-relative
    /// paths; the effects do not know their package).
    pub fn set_effect_resolve(&mut self, resolve: Box<weapons::PathResolve>) {
        self.weapons = weapons::WeaponAudio::new(resolve);
    }

    /// Damage sounds of the view's debug explosion (`wall-damage.md` §4.2
    /// step 4; the debug attack's structure sound type is
    /// `StructureBlunt`): one per hit wall at the hit point, range 2000,
    /// the wall's prefab tags.
    pub fn wall_hits(
        &mut self,
        hits: &[(EntityId, f32)],
        at: [f32; 2],
        tags_of: &dyn Fn(EntityId) -> Vec<String>,
        engine: Option<&AudioEngine>,
    ) {
        let graph = HullGraph::default();
        let cx = Cx {
            listener: self.listener,
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: abyssal_sim::sim::STEP as f32,
        };
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        for (id, amount) in hits {
            let tags = tags_of(*id);
            play_damage(
                "StructureBlunt",
                *amount,
                at,
                DAMAGE_RANGE,
                Some(&tags),
                &cx,
                &self.sounds,
                &mut out,
                &mut self.decoder,
                &mut self.rng,
            );
        }
    }

    /// A damage sound (`world-audio.md` §2.3, form C) of `kind` and
    /// `damage` at a world position, e.g. the ballast flora's bursts
    /// (`ballast-flora.md` §17.2).
    pub fn damage_sound_at(
        &mut self,
        kind: &str,
        damage: f32,
        at: [f32; 2],
        range: f32,
        engine: Option<&AudioEngine>,
    ) {
        let graph = HullGraph::default();
        let cx = Cx {
            listener: self.listener,
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: abyssal_sim::sim::STEP as f32,
        };
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        play_damage(
            kind,
            damage,
            at,
            range,
            None,
            &cx,
            &self.sounds,
            &mut out,
            &mut self.decoder,
            &mut self.rng,
        );
    }

    /// A random entry of a sound tag at a world position (`world-audio.md`
    /// §2.1 form B), e.g. the sparks of hanging wires (`wiring.md` §5.10).
    pub fn play_tag_at(&mut self, tag: &str, position: [f32; 2], engine: Option<&AudioEngine>) {
        let graph = HullGraph::default();
        let cx = Cx {
            listener: self.listener,
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: abyssal_sim::sim::STEP as f32,
        };
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        play_tag(
            tag,
            position,
            None,
            None,
            None,
            &cx,
            &self.sounds,
            &mut out,
            &mut self.decoder,
            &mut self.rng,
        );
    }

    /// A random entry of a sound tag without a place, at full volume
    /// (`world-audio.md` §2.1 form A), e.g. the end of the last level.
    pub fn play_tag_everywhere(&mut self, tag: &str, engine: Option<&AudioEngine>) {
        let graph = HullGraph::default();
        let cx = Cx {
            listener: self.listener,
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: abyssal_sim::sim::STEP as f32,
        };
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        play_tag(
            tag,
            self.listener.position,
            Some(1.0),
            None,
            None,
            &cx,
            &self.sounds,
            &mut out,
            &mut self.decoder,
            &mut self.rng,
        );
    }

    /// The rewiring loop (`wiring.md` §5.10): tag `rewire` at `at`, started
    /// again whenever it ends; faded out when `at` is `None`.
    pub fn rewire_loop(&mut self, at: Option<[f32; 2]>, engine: Option<&AudioEngine>) {
        let playing = {
            let out = EngineOut {
                engine,
                voices: &mut self.voices,
            };
            self.rewire.is_some_and(|v| out.playing(v))
        };
        match at {
            Some(p) if playing => {
                let mut out = EngineOut {
                    engine,
                    voices: &mut self.voices,
                };
                if let Some(v) = self.rewire {
                    out.set_position(v, p);
                }
            }
            Some(p) => {
                let graph = HullGraph::default();
                let cx = Cx {
                    listener: self.listener,
                    graph: &graph,
                    hearing: None,
                    controlled: None,
                    dt: abyssal_sim::sim::STEP as f32,
                };
                let mut out = EngineOut {
                    engine,
                    voices: &mut self.voices,
                };
                self.rewire = play_tag(
                    "rewire",
                    p,
                    None,
                    None,
                    None,
                    &cx,
                    &self.sounds,
                    &mut out,
                    &mut self.decoder,
                    &mut self.rng,
                );
            }
            None => {
                if let Some(v) = self.rewire.take() {
                    let mut out = EngineOut {
                        engine,
                        voices: &mut self.voices,
                    };
                    out.fade_out(v);
                }
            }
        }
    }

    /// The item repair loops (`repair.md` §9): tag `repair` at every item
    /// in `fixing` (item, world position), restarted whenever it is not
    /// playing; faded out when the item leaves the list.
    pub fn repair_loops(&mut self, fixing: &[(EntityId, [f32; 2])], engine: Option<&AudioEngine>) {
        let graph = HullGraph::default();
        let cx = Cx {
            listener: self.listener,
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: abyssal_sim::sim::STEP as f32,
        };
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        let sounds = &self.sounds;
        let decoder = &mut self.decoder;
        let rng = &mut self.rng;
        let mut start = |out: &mut dyn Output, p: [f32; 2]| {
            play_tag(
                "repair", p, None, None, None, &cx, sounds, out, decoder, rng,
            )
        };
        self.repair.update(fixing, &mut out, &mut start);
    }

    /// The sound of the line that the torpedoes of the player follow
    /// (`docs/specs/home-harbor/08-devices.md` §1): it loops at the turret.
    pub fn line_loop(
        &mut self,
        line: Option<(EntityId, [f32; 2], &RoundSound)>,
        engine: Option<&AudioEngine>,
    ) {
        let graph = HullGraph::default();
        let cx = Cx {
            listener: self.listener,
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: abyssal_sim::sim::STEP as f32,
        };
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        let (decoder, rng) = (&mut self.decoder, &mut self.rng);
        let mut start = |out: &mut dyn Output, at: [f32; 2]| {
            let (_, _, sound) = line?;
            play_round(sound, None, at, None, &cx, out, decoder, rng)
        };
        let wanted = line.map(|(item, at, _)| (item, at));
        self.line.update(wanted.as_slice(), &mut out, &mut start);
    }

    /// The level's sounds (`level-objects.md` §6.2, `level-rendering.md`
    /// §10): the running sounds of the visible level objects, and `flash`,
    /// the sound of a flash that began this tick.
    pub fn level_sounds(
        &mut self,
        objects: &[crate::view::level_objects::ObjectSound<'_>],
        flash: Option<&RoundSound>,
        engine: Option<&AudioEngine>,
    ) {
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        if let Some(s) = flash {
            self.level.flash(&s.path);
        }
        self.level.update_flash(&mut out, &mut self.decoder);
        self.level.update(
            objects,
            &self.listener,
            &mut out,
            &mut self.decoder,
            &mut self.rng,
        );
    }

    /// A one-shot item sound at a world position (`world-audio.md` §5.5
    /// form A), e.g. the reactor's temperature boost sounds.
    pub fn play_at(
        &mut self,
        sound: &RoundSound,
        position: [f32; 2],
        engine: Option<&AudioEngine>,
    ) {
        let graph = HullGraph::default();
        let cx = Cx {
            listener: self.listener,
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: abyssal_sim::sim::STEP as f32,
        };
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        play_round(
            sound,
            None,
            position,
            None,
            &cx,
            &mut out,
            &mut self.decoder,
            &mut self.rng,
        );
    }
}

/// The shared sound sources of a play.
struct SoundCx<'a> {
    sounds: &'a WorldSounds,
    decoder: &'a mut Decoder,
    rng: &'a mut fastrand::Rng,
}

/// A step event.
#[derive(Clone, Copy)]
struct Step {
    limb: usize,
    climbing: bool,
    time: f64,
}

/// A footstep or ladder step (§8.4).
#[allow(clippy::too_many_arguments)]
fn step_sound(
    c: &CharacterSnapshot,
    step: Step,
    state: &mut CharacterState,
    flow: &abyssal_sim::sim::FlowView,
    hull_index: &HashMap<EntityId, usize>,
    inputs: &TickInputs<'_>,
    cx: &Cx<'_>,
    out: &mut dyn Output,
    sx: &mut SoundCx<'_>,
) -> Option<()> {
    let snapshot = c.limbs.iter().find(|l| l.index == step.limb)?;
    let position = snapshot.body.position;
    let hull = c.hull.and_then(|h| hull_index.get(&h).copied());
    if step.climbing {
        if state.steps.ladder_due(step.limb, step.time) {
            play_tag(
                "footstep_armor_heavy",
                position,
                None,
                None,
                hull,
                cx,
                sx.sounds,
                out,
                sx.decoder,
                sx.rng,
            );
        }
        return Some(());
    }
    state.steps.limb.insert(step.limb, step.time);
    let ragdoll = inputs.characters.ragdoll(&c.species)?;
    let params = ragdoll
        .limbs
        .iter()
        .find(|l| usize::try_from(l.id).ok() == Some(step.limb))?;
    // Worn items' step sounds (§8.4 step 3): every wearable sprite worn on
    // this limb type with a `sound`, with the tag's own volume and range.
    for w in &c.worn {
        let Some(prefab) = inputs.prefabs.items.get(w.prefab) else {
            continue;
        };
        for sprite in prefab.worn_parts(w.slots).flat_map(|d| &d.sprites) {
            if sprite.limb == Some(snapshot.limb_type)
                && let Some(tag) = &sprite.sound
            {
                play_tag(
                    tag, position, None, None, hull, cx, sx.sounds, out, sx.decoder, sx.rng,
                );
            }
        }
    }
    let (tag, volume) = limb_sound(&params.element)?;
    let floor_surface = c.hull.and_then(|h| {
        let h = flow.hulls.get(*hull_index.get(&h)?)?;
        let o = flow.sub_world.get(h.sub)?;
        let floor = o[1] + (h.rect.y - h.rect.h) as f32;
        Some((floor, o[1] + h.surface))
    });
    let extent = params.width.max(params.height).max(2.0 * params.radius)
        * params.scale
        * ragdoll.limb_scale;
    let in_water = characters::step_in_water(snapshot.in_water, floor_surface, position[1], extent);
    characters::limb_hit_sound(
        &tag, volume, in_water, position, hull, cx, sx.sounds, out, sx.decoder, sx.rng,
    );
    Some(())
}

/// Speed of a body in m/s from its last two positions.
fn speed_m(b: &abyssal_sim::sim::BodySnapshot) -> f32 {
    let dt = abyssal_sim::sim::STEP as f32;
    let dx = b.position[0] - b.prev_position[0];
    let dy = b.position[1] - b.prev_position[1];
    (dx * dx + dy * dy).sqrt() / dt / PX_PER_M
}

/// A room-to-room gap between linked hulls (§11 step 2): the two hulls are
/// linked to each other, or a hull linked from either is linked to both.
fn linked_rooms(flow: &abyssal_sim::sim::FlowView, links: &[usize]) -> bool {
    let [a, b] = links else { return false };
    let (Some(ha), Some(hb)) = (flow.hulls.get(*a), flow.hulls.get(*b)) else {
        return false;
    };
    if ha.linked.contains(b) || hb.linked.contains(a) {
        return true;
    }
    ha.linked.iter().chain(&hb.linked).any(|&h| {
        flow.hulls
            .get(h)
            .is_some_and(|x| x.linked.contains(a) && x.linked.contains(b))
    })
}

/// The component plays `OnUse` for a use event; the others have events of
/// their own (shots, swings, door states, pings, discharges).
fn sounds_on_use(component: &str) -> bool {
    const OWN_EVENTS: [&str; 9] = [
        "rangedweapon",
        "meleeweapon",
        "throwable",
        "projectile",
        "propelledprojectile",
        "turret",
        "door",
        "sonar",
        "dockingport",
    ];
    !OWN_EVENTS.iter().any(|n| component.eq_ignore_ascii_case(n))
}

/// Effective gain of an item sound (§5.4).
fn effective_gain(
    sim: &Simulation,
    prefab: &abyssal_content::prefabs::item::ItemPrefab,
    id: EntityId,
    component: usize,
    condition: (f32, f32),
    s: &RoundSound,
) -> f32 {
    let Some(property) = &s.volume_property else {
        return s.volume;
    };
    let item_property = |name: &str| match name.to_ascii_lowercase().as_str() {
        "condition" => Some(condition.0),
        "conditionpercentage" => Some(if condition.1 > 0.0 {
            condition.0 / condition.1 * 100.0
        } else {
            0.0
        }),
        _ => None,
    };
    let value = match &s.target_item_component {
        None => sim
            .component_property(id, component, property)
            .or_else(|| item_property(property)),
        Some(target) => prefab
            .components
            .iter()
            .enumerate()
            .filter(|(_, c)| c.name == *target)
            .find_map(|(k, _)| sim.component_property(id, k, property)),
    };
    property_gain(s.volume, value)
}

/// A species' sounds, read on first use (§8.1).
fn species_sounds(
    cache: &mut HashMap<String, Arc<CharacterSounds>>,
    prefabs: &CharacterPrefabs,
    species: &str,
    resolve: &PackageResolve,
) -> Arc<CharacterSounds> {
    let key = species.to_ascii_lowercase();
    if let Some(s) = cache.get(&key) {
        return Arc::clone(s);
    }
    let mut errors = Vec::new();
    let sounds = match prefabs.get(species) {
        Some(p) => {
            let root = p.element.child("Character").unwrap_or(&p.element);
            parse_character_sounds(root, &|raw: &str| resolve(&p.package, raw), &mut errors)
        }
        None => CharacterSounds {
            sounds: Vec::new(),
            interval: abyssal_content::round_sound::DEFAULT_SOUND_INTERVAL,
        },
    };
    for e in &errors {
        tracing::warn!("character {species}: {e}");
    }
    let sounds = Arc::new(sounds);
    cache.insert(key, Arc::clone(&sounds));
    sounds
}

#[cfg(test)]
mod install_tests {
    use abyssal_content::sounds::{SoundSet, parse_sounds};
    use abyssal_content::{ContentPath, PackageOrigin};
    use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
    use rayon::prelude::*;

    use super::*;

    /// Loads every world sound definition of the shipped packages (sounds
    /// files, item component sounds, character sounds), checks the counts
    /// of `world-audio.md` §2.6, resolves and decodes every file.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn every_world_sound_loads_and_decodes() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let discovery = abyssal_content::discover(&install, None, &[]);
        let mut shipped: Vec<_> = discovery
            .packages
            .iter()
            .filter(|p| matches!(p.origin, PackageOrigin::Vanilla | PackageOrigin::Dlc))
            .cloned()
            .collect();
        shipped.sort_by_key(|p| !p.is_core);
        let resolver = CaseInsensitiveResolver::new();
        let reports = abyssal_content::load_package_files(
            &shipped,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let resolve_in = |package: usize, raw: &str| -> Option<PathBuf> {
            let wanted = ContentPath::new(raw)
                .resolve(&shipped[package], &install.root, &discovery.packages)
                .ok()?;
            resolver.resolve(&wanted).map(|r| r.path)
        };

        // Sounds files (§2).
        let mut errors = Vec::new();
        let mut files = Vec::new();
        for report in &reports {
            for (entry, result) in &report.files {
                if !entry.kind.eq_ignore_ascii_case("sounds") {
                    continue;
                }
                let doc = result.as_ref().ok().and_then(|f| f.document.as_ref());
                let doc = doc.expect("sounds file loads");
                files.push((report.package, parse_sounds(&doc.root, &mut errors)));
            }
        }
        let set = SoundSet::build(&files, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        let count = |kind: &str| set.world_of(kind).len();
        assert_eq!(count("damagesound"), 78);
        assert_eq!(count("footstep_metal"), 16);
        assert_eq!(count("ambient"), 15);
        assert_eq!(count("zap_buzz"), 13);
        assert_eq!(count("hull"), 5);
        assert_eq!(set.ordered("flow").len(), 3);
        assert_eq!(set.ordered("splash").len(), 10);
        for kind in [
            "fire",
            "firemedium",
            "firelarge",
            "implode",
            "waterambiencein",
        ] {
            assert_eq!(count(kind), 1, "{kind}");
        }
        assert_eq!(set.gui.len(), 17);
        let world: Vec<WorldEntry> = set
            .world
            .iter()
            .map(|(w, p)| WorldEntry {
                sound: w.clone(),
                path: resolve_in(*p, &w.file)
                    .unwrap_or_else(|| panic!("sound file {} not found", w.file)),
            })
            .collect();
        let sounds = WorldSounds::new(world);
        let mut rng = fastrand::Rng::with_seed(1);
        assert!(
            sounds
                .damage("StructureBlunt", 45.0, None, &mut rng)
                .is_some()
        );
        assert!(
            sounds
                .damage("Pressure", 50.0, None, &mut rng)
                .is_some_and(|e| e.sound.ignore_muffling)
        );
        let ambience = sounds.single("waterambienceout").expect("water ambience");
        assert_eq!(ambience.sound.volume, 0.6);

        // Item component sounds (§6.1).
        let prefabs = abyssal_content::prefabs::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let mut round: Vec<PathBuf> = Vec::new();
        let mut item_errors = Vec::new();
        let mut item_sounds = 0;
        for p in &prefabs.items {
            item_errors.extend(
                p.sounds
                    .errors
                    .iter()
                    .map(|e| format!("{}: {e}", p.identifier)),
            );
            for c in &p.sounds.components {
                for g in &c.groups {
                    item_sounds += g.sounds.len();
                    round.extend(g.sounds.iter().map(|s| s.sound.path.clone()));
                }
                round.extend(c.power_on.iter().map(|s| s.path.clone()));
            }
        }
        // Only the vanilla data errors of §6.1 (empty `<sound />` elements
        // and sounds without a type); no missing files.
        let missing: Vec<_> = item_errors
            .iter()
            .filter(|e| e.contains("not found"))
            .collect();
        assert!(missing.is_empty(), "{missing:#?}");
        assert!(item_sounds > 400, "{item_sounds} item sounds");
        println!(
            "{item_sounds} item component sounds, {} data errors: {item_errors:#?}",
            item_errors.len()
        );

        // Character sounds (§8.1), resolved like the view does.
        let characters = abyssal_content::characters::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let mut character_errors = Vec::new();
        let mut character_sounds = 0;
        for species in &characters.species {
            let package = shipped
                .iter()
                .position(|p| p.name == species.package)
                .expect("species package");
            let root = species
                .element
                .child("Character")
                .unwrap_or(&species.element);
            let resolve = |raw: &str| resolve_in(package, raw);
            let s = parse_character_sounds(root, &resolve, &mut character_errors);
            character_sounds += s.sounds.len();
            round.extend(s.sounds.iter().map(|s| s.sound.path.clone()));
        }
        assert!(character_errors.is_empty(), "{character_errors:#?}");
        println!("{character_sounds} character sounds");
        assert!(
            character_sounds > 500,
            "{character_sounds} character sounds"
        );

        // Every file decodes.
        round.extend(sounds.entries().iter().map(|e| e.path.clone()));
        round.sort();
        round.dedup();
        let failed: Vec<String> = round
            .par_iter()
            .filter_map(|path| {
                let bytes = std::fs::read(path).ok()?;
                abyssal_audio::decode_ogg(&bytes)
                    .err()
                    .map(|e| format!("{}: {e}", path.display()))
            })
            .collect();
        assert!(failed.is_empty(), "{failed:#?}");
        println!("{} sound files decoded", round.len());
    }
}

#[cfg(test)]
mod new_item_tests {
    use super::*;

    /// A tool that comes into the game during the round is heard like those
    /// that were there at the start, and falls silent when it is gone.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn items_of_the_round_get_their_sounds() {
        let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let settings = abyssal_config::Settings::default();
        let content = crate::play::load_content(&install, &settings).expect("content");
        let sub = abyssal_xml::Document::parse(
            r#"<Submarine name="T" gameversion="1.15.40.0"><Hull ID="1" rect="-100,100,200,200"/></Submarine>"#,
        )
        .expect("sub");
        let mut world = abyssal_sim::World::new();
        world
            .load_submarine(&sub.root, &content.prefabs, [0.0; 2])
            .expect("loads");
        let options = abyssal_sim::SimOptions::default();
        let mut sim = Simulation::new(&world, &content.prefabs, options);
        let mut audio = WorldAudio::new(
            Vec::new(),
            &sim,
            &content.prefabs,
            Box::new(|_, _| None),
            bank::KeptSounds::default(),
        );
        let heard = |a: &WorldAudio, id| a.items.iter().filter(|i| i.id == id).count();
        let before = audio.items.len();
        let tool = sim
            .spawn_item_at("weldingtool", [0.0, 0.0], Some(0))
            .expect("a welder");
        audio.refresh_items(&sim, &content.prefabs, None);
        assert_eq!((audio.items.len(), heard(&audio, tool)), (before + 1, 1));
        sim.tick();
        audio.refresh_items(&sim, &content.prefabs, None);
        assert_eq!(heard(&audio, tool), 1, "once");
        assert!(sim.remove_item(tool));
        sim.tick();
        audio.refresh_items(&sim, &content.prefabs, None);
        assert_eq!((audio.items.len(), heard(&audio, tool)), (before, 0));
    }
}

#[cfg(test)]
mod use_sound_tests {
    use super::sounds_on_use;

    /// `world-audio.md` §6.6–§6.7: a successful use is heard, whatever the
    /// component; weapons, doors and sonars report theirs themselves.
    #[test]
    fn every_used_component_is_heard_once() {
        for c in [
            "RepairTool",
            "Sprayer",
            "Propulsion",
            "Holdable",
            "Controller",
            "Pump",
        ] {
            assert!(sounds_on_use(c), "{c}");
        }
        for c in ["RangedWeapon", "MeleeWeapon", "Turret", "Door", "Sonar"] {
            assert!(!sounds_on_use(c), "{c}");
        }
    }
}
