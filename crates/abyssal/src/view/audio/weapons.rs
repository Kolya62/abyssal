// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Weapon sounds and status-effect sounds of the submarine view.
//!
//! Rules: `docs/specs/world-audio.md` §6.6–§6.7 (ranged weapon, melee
//! weapon and turret `OnUse`, projectile `OnSuccess`/`OnImpact`, turret move
//! channel), §7.1 (status-effect sounds: the boom of explosions, casings,
//! reloads, impact sounds of rounds), §8.5 (limb damage sound), §9
//! (structure damage sound of hits), with the playback forms of §4–§5.
//!
//! Inputs: the simulation's [`WeaponEvent`]s of the tick and its effect
//! hooks (`Presentation` with `play_sound`). Items created at runtime
//! (weapons, rounds) join the item sound list when they appear.
//!
//! Not modelled (hooks): the second generic turret `OnUse` on sender-less triggers, the duration entries' sound restarts
//! and the 1 s decode delay of effect sounds (a sound still decoding is
//! skipped), status-effect volume properties (the round sound's volume is
//! used).

use abyssal_core::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_audio::VoiceId;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::round_sound::{ActionType, RoundSound, SelectionMode, parse_round_sound};
use abyssal_sim::sim::characters::health::LimbSound;
use abyssal_sim::sim::effects::HookKind;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::sim::weapons::attack::HitKind;
use abyssal_sim::sim::weapons::turret::ChargeView;
use abyssal_sim::{EntityId, Simulation};

use super::bank::{Decoder, WorldSounds};
use super::items::{ComponentState, ItemEnv};
use super::out::{Output, Play};
use super::{Cx, ItemState, effective_gain, play_damage, play_round};

/// Resolves a content path to a file.
pub type PathResolve = dyn Fn(&str) -> Option<PathBuf> + Send;

/// Range of limb and structure damage sounds (§2.3).
// Matches original behaviour: default damage sound range.
const DAMAGE_RANGE: f32 = 2000.0;
/// A looping effect sound fades when not re-applied for this long (§7.1).
// Matches original behaviour: 0.1 s keep-alive of looping effect sounds.
const LOOP_KEEP_ALIVE: f64 = 0.1;
/// Turret move channel thresholds (rad/s, §6.7).
// Matches original behaviour: start above 0.1, stop below 0.05.
const MOVE_START: f32 = 0.1;
const MOVE_STOP: f32 = 0.05;

/// The sounds of one status effect (one channel per effect object).
#[derive(Debug)]
struct EffectSounds {
    sounds: Vec<RoundSound>,
    looping: bool,
    mode: SelectionMode,
    channel: Option<VoiceId>,
    last_applied: f64,
}

/// A one-shot effect sound that is still being decoded: it plays a moment
/// late instead of never.
#[derive(Debug)]
struct Waiting {
    effect: usize,
    sound: RoundSound,
    position: [f32; 2],
    until: f64,
}

/// Longest wait for a sound's file (s).
const LATEST: f64 = 1.0;

/// A turret's move sounds and channel.
#[derive(Debug, Default)]
struct TurretSounds {
    start: Option<RoundSound>,
    moving: Option<RoundSound>,
    end: Option<RoundSound>,
    channel: Option<(VoiceId, PathBuf)>,
}

/// The sound of a weapon that is winding up.
#[derive(Debug)]
struct ChargeSound {
    sound: Option<RoundSound>,
    looping: bool,
    /// Pitch without charge and at full charge.
    pitch: [f32; 2],
    channel: Option<VoiceId>,
}

/// Pitch slide of a charge without its own.
const CHARGE_PITCH: [f32; 2] = [0.5, 1.5];

impl ChargeSound {
    fn read(prefabs: &MapPrefabs, c: &ChargeView, resolve: &PathResolve) -> Self {
        let el = prefabs
            .items
            .get(c.prefab)
            .and_then(|p| p.components.get(c.component))
            .map(|c| &c.element);
        let own = el.and_then(|e| e.child("chargesound"));
        let pitch = el
            .and_then(|e| e.attr("chargesoundwinduppitchslide"))
            .and_then(|v| abyssal_xml::values::parse_vec2(v).ok())
            .unwrap_or(CHARGE_PITCH);
        Self {
            sound: own.and_then(|s| parse_round_sound(s, resolve, &mut Vec::new())),
            // Only a turret's sound may play once.
            looping: c.pivot.is_none()
                || own
                    .and_then(|s| s.attr("loop"))
                    .and_then(|v| abyssal_xml::values::parse_bool(v.trim()).ok())
                    .unwrap_or(true),
            pitch: pitch.map(|p| p.clamp(0.25, 4.0)),
            channel: None,
        }
    }
}

/// Weapon and effect sound state.
pub struct WeaponAudio {
    resolve: Box<PathResolve>,
    effects: HashMap<usize, EffectSounds>,
    waiting: Vec<Waiting>,
    known: HashSet<EntityId>,
    turrets: HashMap<EntityId, TurretSounds>,
    charges: HashMap<EntityId, ChargeSound>,
}

impl std::fmt::Debug for WeaponAudio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WeaponAudio")
            .field("effects", &self.effects.len())
            .field("turrets", &self.turrets.len())
            .finish_non_exhaustive()
    }
}

impl WeaponAudio {
    /// Effect sound files resolve through `resolve` (install-relative
    /// content paths).
    pub fn new(resolve: Box<PathResolve>) -> Self {
        Self {
            resolve,
            effects: HashMap::default(),
            waiting: Vec::new(),
            known: HashSet::default(),
            turrets: HashMap::default(),
            charges: HashMap::default(),
        }
    }

    /// The content path resolver (rope sounds use it too).
    pub(super) fn resolve(&self) -> &PathResolve {
        &*self.resolve
    }
}

/// Everything a weapon sound play needs.
pub(super) struct Play2<'a, 'c> {
    pub cx: &'a Cx<'c>,
    pub out: &'a mut dyn Output,
    pub decoder: &'a mut Decoder,
    pub rng: &'a mut fastrand::Rng,
    pub sounds: &'a WorldSounds,
}

/// One tick of weapon and effect sounds.
pub(super) fn tick(
    state: &mut WeaponAudio,
    items: &mut Vec<ItemState>,
    sim: &Simulation,
    prefabs: &MapPrefabs,
    events: &[WeaponEvent],
    time: f64,
    p: &mut Play2<'_, '_>,
) {
    register_items(state, items, sim, prefabs, p.decoder);
    for e in events {
        match e {
            WeaponEvent::Fired {
                item,
                prefab,
                component,
                position,
                ..
            } => {
                // §6.6: a successful use / a turret launch plays OnUse.
                item_play(
                    items,
                    sim,
                    prefabs,
                    *item,
                    *prefab,
                    *component,
                    ActionType::OnUse,
                    *position,
                    p,
                );
            }
            WeaponEvent::Swing { item, .. } => {
                let Some(prefab) = item_prefab(sim, *item) else {
                    continue;
                };
                if let Some(k) = component_named(prefabs, prefab, "meleeweapon") {
                    let at = sim.item_audio(*item).map_or([0.0; 2], |a| a.position);
                    item_play(
                        items,
                        sim,
                        prefabs,
                        *item,
                        prefab,
                        k,
                        ActionType::OnUse,
                        at,
                        p,
                    );
                }
            }
            WeaponEvent::Impact {
                prefab,
                position,
                target,
                limb_sound,
                ..
            } => {
                // §6.7 projectile: OnSuccess, then OnImpact, at the hit.
                if let Some(k) = component_named(prefabs, *prefab, "projectile") {
                    for kind in [ActionType::OnSuccess, ActionType::OnImpact] {
                        one_shot_group(prefabs, *prefab, k, kind, *position, p);
                    }
                }
                // A struck wall's sound comes with the wall events.
                if let (HitKind::Limb { .. }, Some(sound)) = (target, limb_sound) {
                    limb_damage(sound, *position, p);
                }
            }
            WeaponEvent::LimbSound { position, sound } => limb_damage(sound, *position, p),
            _ => {}
        }
    }
    effect_sounds(state, sim, time, p);
    turret_move(state, sim, prefabs, p);
    charging(state, &sim.charging_weapons(), prefabs, p);
}

/// §8.5: the armour's own sound, else `LimbSlash` when bleeding dominates,
/// else `LimbBlunt`; D = max(damage, bleeding).
fn limb_sound_type(s: &LimbSound) -> &str {
    match &s.armour {
        Some(kind) => kind,
        None if s.bleeding > s.damage => "LimbSlash",
        None => "LimbBlunt",
    }
}

fn limb_damage(sound: &LimbSound, position: [f32; 2], p: &mut Play2<'_, '_>) {
    play_damage(
        limb_sound_type(sound),
        sound.damage.max(sound.bleeding),
        position,
        DAMAGE_RANGE,
        None,
        p.cx,
        p.sounds,
        p.out,
        p.decoder,
        p.rng,
    );
}

pub(super) fn item_prefab(sim: &Simulation, id: EntityId) -> Option<usize> {
    let world = sim.world();
    let e = world.resource::<abyssal_sim::sim::EntityIndex>().get(id)?;
    world.get::<abyssal_sim::sim::ItemRef>(e).map(|r| r.prefab)
}

fn component_named(prefabs: &MapPrefabs, prefab: usize, name: &str) -> Option<usize> {
    prefabs
        .items
        .get(prefab)?
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(name))
}

pub(super) fn structure_tags(sim: &Simulation, prefabs: &MapPrefabs, id: EntityId) -> Vec<String> {
    let world = sim.world();
    world
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(id)
        .and_then(|e| world.get::<abyssal_sim::sim::StructureRef>(e))
        .and_then(|s| prefabs.structures.get(s.prefab))
        .map(|p| p.tags.clone())
        .unwrap_or_default()
}

/// Items created after the view started join the item sound list; removed
/// ones leave it.
fn register_items(
    state: &mut WeaponAudio,
    items: &mut Vec<ItemState>,
    sim: &Simulation,
    prefabs: &MapPrefabs,
    decoder: &mut Decoder,
) {
    let world = sim.world();
    let index = world.resource::<abyssal_sim::sim::EntityIndex>();
    if state.known.is_empty() {
        state.known.extend(items.iter().map(|i| i.id));
    }
    items.retain(|i| index.get(i.id).is_some());
    state.known.retain(|id| index.get(*id).is_some());
    for &e in &world.resource::<abyssal_sim::sim::EntityOrder>().items {
        let (Some(id), Some(item)) = (
            world.get::<abyssal_sim::sim::GameId>(e),
            world.get::<abyssal_sim::sim::ItemRef>(e),
        ) else {
            continue;
        };
        if !state.known.insert(id.0) {
            continue;
        }
        let Some(prefab) = prefabs.items.get(item.prefab) else {
            continue;
        };
        if prefab.sounds.is_empty() || items.iter().any(|i| i.id == id.0) {
            continue;
        }
        for c in &prefab.sounds.components {
            for g in &c.groups {
                for s in &g.sounds {
                    decoder.request(&s.sound.path);
                }
            }
        }
        items.push(ItemState {
            id: id.0,
            prefab: item.prefab,
            components: prefab
                .sounds
                .components
                .iter()
                .map(|c| ComponentState::new(Arc::new(c.clone())))
                .collect(),
            intact: true,
            door: None,
            hull: None,
        });
    }
}

/// Plays a type on an item's component through its sound state (§6.3).
#[allow(clippy::too_many_arguments)]
fn item_play(
    items: &mut [ItemState],
    sim: &Simulation,
    prefabs: &MapPrefabs,
    id: EntityId,
    prefab: usize,
    k: usize,
    kind: ActionType,
    position: [f32; 2],
    p: &mut Play2<'_, '_>,
) {
    let Some(prefab_def) = prefabs.items.get(prefab) else {
        return;
    };
    let Some(item) = items.iter_mut().find(|i| i.id == id) else {
        return;
    };
    let condition = sim.item_audio(id).map_or((100.0, 100.0), |a| a.condition);
    let Some(c) = item.components.iter_mut().find(|c| c.defs.component == k) else {
        return;
    };
    let gain = |s: &RoundSound| effective_gain(sim, prefab_def, id, k, condition, s);
    let env = ItemEnv {
        item_id: id.0,
        position,
        hull: item.hull,
        sub: sim.item_audio(id).map(|a| a.sub),
        gain: &gain,
    };
    if kind == ActionType::OnUse {
        c.used = true;
    }
    c.play(kind, None, &env, p.cx, p.out, p.decoder, p.rng);
}

/// A one-shot of a component's sound group at a position (form A), for
/// items whose sound state is gone (spent rounds).
fn one_shot_group(
    prefabs: &MapPrefabs,
    prefab: usize,
    k: usize,
    kind: ActionType,
    position: [f32; 2],
    p: &mut Play2<'_, '_>,
) {
    let Some(group) = prefabs
        .items
        .get(prefab)
        .and_then(|d| d.sounds.components.iter().find(|c| c.component == k))
        .and_then(|c| c.group(kind))
    else {
        return;
    };
    if group.sounds.is_empty() {
        return;
    }
    let picks: Vec<usize> = match group.mode {
        SelectionMode::All => (0..group.sounds.len()).collect(),
        _ => vec![p.rng.usize(..group.sounds.len())],
    };
    for i in picks {
        let s = &group.sounds[i].sound;
        play_round(s, None, position, None, p.cx, p.out, p.decoder, p.rng);
    }
}

/// §7.1: the `<Sound>` children of status effects applied this tick.
fn effect_sounds(state: &mut WeaponAudio, sim: &Simulation, time: f64, p: &mut Play2<'_, '_>) {
    // What waited for its file.
    for w in std::mem::take(&mut state.waiting) {
        if let Some(data) = p.decoder.get(&w.sound.path) {
            let s = &w.sound;
            let id = p.out.play(Play {
                pitch: super::round_pitch(s, p.rng),
                muffled: !s.dont_muffle && p.cx.muffled(w.position, s.range, None),
                mute_music: s.mute_background_music,
                ..Play::at(data, w.position, s.range, s.volume)
            });
            if let Some(e) = state.effects.get_mut(&w.effect) {
                e.channel = id.or(e.channel);
            }
        } else if time < w.until {
            state.waiting.push(w);
        }
    }
    for hook in sim.effect_hooks() {
        let heard = matches!(
            hook.kind,
            HookKind::Alarm
                | HookKind::Presentation {
                    play_sound: true,
                    ..
                }
        );
        if !heard || hook.effect.sounds.is_empty() {
            continue;
        }
        let key = Arc::as_ptr(&hook.effect) as usize;
        let entry = state.effects.entry(key).or_insert_with(|| {
            let mut errors = Vec::new();
            let sounds: Vec<RoundSound> = hook
                .effect
                .sounds
                .iter()
                .filter_map(|el| parse_round_sound(el, &*state.resolve, &mut errors))
                .collect();
            for e in errors {
                tracing::debug!("status effect sound (line {}): {e}", hook.effect.line);
            }
            let looping = hook
                .effect
                .sounds
                .iter()
                .rev()
                .find_map(|el| el.attr("loop"))
                .and_then(|v| abyssal_xml::values::parse_bool(v.trim()).ok())
                .unwrap_or(false);
            let mode = hook
                .effect
                .sounds
                .iter()
                .rev()
                .find_map(|el| el.attr("selectionmode"))
                .and_then(SelectionMode::parse)
                .unwrap_or_default();
            for s in &sounds {
                p.decoder.request(&s.path);
            }
            EffectSounds {
                sounds,
                looping,
                mode,
                channel: None,
                last_applied: f64::NEG_INFINITY,
            }
        });
        entry.last_applied = time;
        if entry.sounds.is_empty() {
            continue;
        }
        // One channel per effect object: a playing sound suppresses the
        // next play (and keeps a loop alive), unless the effect forces its
        // sounds: then the new one takes over.
        if hook.effect.force_play_sounds {
            if let Some(v) = entry.channel.take().filter(|&v| p.out.playing(v)) {
                p.out.fade_out(v);
            }
        } else if entry.channel.is_some_and(|v| p.out.playing(v)) {
            if entry.looping
                && let Some(v) = entry.channel
            {
                p.out.set_position(v, hook.position);
            }
            continue;
        }
        let picks: Vec<usize> = match entry.mode {
            SelectionMode::All => (0..entry.sounds.len()).collect(),
            _ => vec![p.rng.usize(..entry.sounds.len())],
        };
        for i in picks {
            let s = entry.sounds[i].clone();
            if p.cx.listener.distance_2d(hook.position) > s.range {
                continue;
            }
            let Some(data) = p.decoder.get(&s.path) else {
                if !entry.looping {
                    state.waiting.push(Waiting {
                        effect: key,
                        sound: s,
                        position: hook.position,
                        until: time + LATEST,
                    });
                }
                continue;
            };
            let id = p.out.play(Play {
                looping: entry.looping,
                pitch: super::round_pitch(&s, p.rng),
                muffled: !s.dont_muffle && p.cx.muffled(hook.position, s.range, None),
                mute_music: s.mute_background_music,
                ..Play::at(data, hook.position, s.range, s.volume)
            });
            if id.is_some() {
                entry.channel = id;
            }
        }
    }
    // Looping keep-alive.
    for e in state.effects.values_mut() {
        if e.looping
            && time - e.last_applied > LOOP_KEEP_ALIVE
            && let Some(v) = e.channel.take()
        {
            p.out.fade_out(v);
        }
    }
}

/// §6.7: weapons that wind up whine, higher the more they are charged; a
/// charged turret falls silent.
fn charging(
    state: &mut WeaponAudio,
    now: &[ChargeView],
    prefabs: &MapPrefabs,
    p: &mut Play2<'_, '_>,
) {
    let whines = |c: &&ChargeView| c.pivot.is_none() || c.ratio < 1.0;
    for c in now.iter().filter(whines) {
        let entry = state
            .charges
            .entry(c.item)
            .or_insert_with(|| ChargeSound::read(prefabs, c, &*state.resolve));
        let Some(s) = &entry.sound else {
            continue;
        };
        let pitch = entry.pitch[0] + (entry.pitch[1] - entry.pitch[0]) * c.ratio;
        if let Some(v) = entry.channel.filter(|&v| p.out.playing(v)) {
            p.out.set_pitch(v, pitch);
            p.out.set_position(v, c.muzzle);
        } else if p.cx.listener.distance_2d(c.muzzle) <= s.range
            && let Some(data) = p.decoder.get(&s.path)
        {
            entry.channel = p.out.play(Play {
                looping: entry.looping,
                pitch: super::round_pitch(s, p.rng),
                muffled: !s.dont_muffle && p.cx.muffled(c.muzzle, s.range, None),
                ..Play::at(data, c.muzzle, s.range, s.volume)
            });
        } else {
            p.decoder.request(&s.path);
        }
    }
    for (id, entry) in &mut state.charges {
        if !now.iter().filter(whines).any(|c| c.item == *id)
            && let Some(v) = entry.channel.take()
        {
            p.out.fade_out(v);
        }
    }
}

/// §6.7: the turret move channel (start, loop, end) by barrel speed.
fn turret_move(
    state: &mut WeaponAudio,
    sim: &Simulation,
    prefabs: &MapPrefabs,
    p: &mut Play2<'_, '_>,
) {
    let world = sim.world();
    let order = world.resource::<abyssal_sim::sim::EntityOrder>();
    let mut seen = HashSet::default();
    for &e in &order.items {
        let Some(w) = world.get::<abyssal_sim::sim::weapons::Weapon>(e) else {
            continue;
        };
        let (Some(t), Some(def)) = (w.turret.as_ref(), w.defs.defs.turret.as_ref()) else {
            continue;
        };
        let Some(id) = world.get::<abyssal_sim::sim::GameId>(e).map(|g| g.0) else {
            continue;
        };
        seen.insert(id);
        let resolve = &state.resolve;
        let ts = state.turrets.entry(id).or_insert_with(|| {
            let el = prefabs
                .items
                .get(w.prefab)
                .and_then(|pf| pf.components.get(def.component))
                .map(|c| c.element.clone());
            let mut errors = Vec::new();
            let mut sound = |name: &str| {
                el.as_ref()
                    .and_then(|el| el.child(name))
                    .and_then(|s| parse_round_sound(s, &**resolve, &mut errors))
            };
            TurretSounds {
                start: sound("startmovesound"),
                moving: sound("movesound"),
                end: sound("endmovesound"),
                channel: None,
            }
        });
        if ts.start.is_none() && ts.moving.is_none() && ts.end.is_none() {
            continue;
        }
        let at = sim.item_audio(id).map_or([0.0; 2], |a| a.position);
        let speed = t.omega.abs();
        let playing = ts.channel.as_ref().is_some_and(|(v, _)| p.out.playing(*v));
        if speed > MOVE_START {
            if ts.channel.is_none() && ts.start.is_some() {
                let s = ts.start.clone();
                if let Some(s) = s {
                    start_move(p, &s, false, at, speed, &mut ts.channel);
                }
            } else if !playing
                || ts
                    .channel
                    .as_ref()
                    .is_some_and(|(_, path)| Some(path) != ts.moving.as_ref().map(|m| &m.path))
            {
                if let Some((v, _)) = ts.channel.take() {
                    p.out.fade_out(v);
                }
                let s = ts.moving.clone();
                if let Some(s) = s {
                    start_move(p, &s, true, at, speed, &mut ts.channel);
                }
            } else if let (Some((v, _)), Some(m)) = (&ts.channel, &ts.moving) {
                p.out.set_gain(*v, speed.clamp(0.5, 1.0) * m.volume);
            }
        } else if speed < MOVE_STOP {
            let end_playing = ts
                .channel
                .as_ref()
                .is_some_and(|(_, path)| ts.end.as_ref().is_some_and(|e| &e.path == path));
            if let Some(end) = ts
                .end
                .clone()
                .filter(|_| !end_playing && ts.channel.is_some())
            {
                if let Some((v, _)) = ts.channel.take() {
                    p.out.fade_out(v);
                }
                start_move(p, &end, false, at, speed, &mut ts.channel);
            } else if !playing {
                ts.channel = None;
            }
        }
    }
    // Removed turrets release their channel at once.
    let gone: Vec<EntityId> = state
        .turrets
        .keys()
        .filter(|id| !seen.contains(id))
        .copied()
        .collect();
    for id in gone {
        if let Some(ts) = state.turrets.remove(&id)
            && let Some((v, _)) = ts.channel
        {
            p.out.stop(v);
        }
    }
}

/// Starts a turret move-channel sound (gain clamp(|ω|, 0.5, 1) × volume).
fn start_move(
    p: &mut Play2<'_, '_>,
    s: &RoundSound,
    looping: bool,
    at: [f32; 2],
    speed: f32,
    channel: &mut Option<(VoiceId, PathBuf)>,
) {
    if let Some(data) = p.decoder.get(&s.path) {
        let v = p.out.play(Play {
            looping,
            pitch: super::round_pitch(s, p.rng),
            muffled: p.cx.muffled(at, s.range, None),
            ..Play::at(data, at, s.range, s.volume * speed.clamp(0.5, 1.0))
        });
        *channel = v.map(|v| (v, s.path.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::super::out::FakeOut;
    use super::*;
    use abyssal_content::prefabs::{PrefabFile, PrefabKind};

    /// A winding turret whines higher and higher, falls silent when it is
    /// charged and when it stops (`world-audio.md` §6.7).
    #[test]
    fn a_charging_turret_whines() {
        let doc = abyssal_xml::Document::parse(
            r#"<Items><Item identifier="gun"><Sprite texture="g.png" sourcerect="0,0,9,9"/>
              <Turret maxchargetime="1" ChargeSoundWindupPitchSlide="0.3,1.0">
                <ChargeSound file="whine.ogg" range="1000" volume="0.5" frequencymultiplier="1"/></Turret></Item></Items>"#,
        )
        .expect("xml");
        let none = |_: &str| -> Option<PathBuf> { None };
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        }]);
        let mut state = WeaponAudio::new(Box::new(|p: &str| Some(PathBuf::from(p))));
        let mut decoder = Decoder::default();
        decoder.insert(
            std::path::Path::new("whine.ogg"),
            abyssal_audio::SoundData {
                channels: 1,
                rate: 44_100,
                samples: vec![0.0; 16],
            },
        );
        let graph = super::super::muffle::HullGraph::default();
        let cx = Cx {
            listener: super::super::Listener::new([0.0, 0.0], 1.0),
            graph: &graph,
            hearing: None,
            controlled: None,
            dt: 1.0 / 60.0,
        };
        let (mut out, mut rng) = (FakeOut::default(), fastrand::Rng::with_seed(1));
        let sounds = WorldSounds::default();
        let mut tick = |out: &mut FakeOut, ratio: Option<f32>| {
            let now: Vec<ChargeView> = ratio
                .map(|ratio| ChargeView {
                    item: EntityId(7),
                    prefab: 0,
                    component: 0,
                    ratio,
                    muzzle: [100.0, 0.0],
                    angle: 0.0,
                    pivot: Some([90.0, 0.0]),
                })
                .into_iter()
                .collect();
            let mut p = Play2 {
                cx: &cx,
                out,
                decoder: &mut decoder,
                rng: &mut rng,
                sounds: &sounds,
            };
            charging(&mut state, &now, &prefabs, &mut p);
        };
        tick(&mut out, Some(0.0));
        tick(&mut out, Some(0.5));
        assert_eq!(out.started.len(), 1);
        let voice = out.started[0].0;
        assert!((out.live[&voice].pitch - 0.65).abs() < 1e-4);
        tick(&mut out, Some(1.0));
        assert_eq!(out.faded, [voice], "charged");
        tick(&mut out, Some(0.2));
        tick(&mut out, None);
        assert_eq!((out.started.len(), out.faded.len()), (2, 2), "stopped");
    }
}
