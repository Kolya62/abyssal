// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The health container of one character: the affliction map, max and min
//! vitality, admission, resistance, vitality, reductions, stun and kill.
//!
//! Rules: `docs/specs/character-health.md` §3 (state, map order), §4 (max
//! and min vitality), §5 (admission, scaling, stacking, resistance, limb
//! damage), §6 (vitality, states), §7.5 (reductions), §10.1 (stun setter),
//! §11 (kill, cause of death, revive), §15.1–§15.2 (readers).
//!
//! The container is plain data: the character and its body are passed in
//! as a [`BodyView`] and what the body must do (kill, impulses, pull
//! joints) comes back in a [`HealthOut`].

use abyssal_content::afflictions::{AfflictionClass, AfflictionPrefab, AfflictionPrefabs};
use abyssal_content::characters::{HealthConfig, HealthParams, LimbHealthParams, LimbType};
use abyssal_core::random::{MtRandom, value};

use super::instance::{Affliction, SetResult};
use abyssal_content::damage_modifier::DamageModifier;

use crate::EntityId;

/// One tick (s): stuns shorter than this are ignored when not stunned.
pub const STEP: f32 = 1.0 / 60.0;
/// The stun setter's clamp (`character-health.md` §10.1 step 8).
pub const MAX_STUN: f32 = 30.0;

/// Why a character died (`character-health.md` §11.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CauseOfDeathType {
    /// No affliction explains it.
    Unknown,
    /// Imploded or below the level's max depth.
    Pressure,
    /// Oxygen out of water.
    Suffocation,
    /// Oxygen in water.
    Drowning,
    /// The affliction with the largest vitality decrease.
    Affliction,
    /// Left the game.
    Disconnected,
}

/// Cause of death.
#[derive(Debug, Clone, PartialEq)]
pub struct CauseOfDeath {
    /// Type.
    pub kind: CauseOfDeathType,
    /// The affliction (registry index) for health-caused deaths.
    pub affliction: Option<usize>,
    /// Killer: the affliction's source.
    pub killer: Option<EntityId>,
}

/// One limb as health sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct LimbView {
    /// Role.
    pub limb_type: LimbType,
    /// Limb health index (`None` when the ragdoll's index is out of range).
    pub health_index: Option<usize>,
    /// Severed.
    pub severed: bool,
    /// Hidden.
    pub hidden: bool,
    /// Ignores collisions.
    pub ignore_collisions: bool,
    /// Body mass (kg).
    pub mass: f32,
    /// World position (px).
    pub position: [f32; 2],
    /// Position in the limb's physics space (sim units); the mirrored
    /// hit point is formed there (§5.5 step 2).
    pub sim_position: [f32; 2],
    /// Facing of the limb (−1 only for mirroring limbs facing left).
    pub dir: f32,
    /// Body angle (rad).
    pub angle: f32,
}

/// The damage modifiers of each limb in limb order (own first, then worn,
/// `character-health.md` §5.5.1).
pub type LimbModifiers = std::sync::Arc<Vec<Vec<std::sync::Arc<DamageModifier>>>>;

/// What a limb hit brings besides the afflictions (§5.5 steps 1–2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LimbHit {
    /// Armour penetration (0 without a target limb).
    pub penetration: f32,
    /// The hit position (world px); the armour sector test looks from the
    /// limb towards it. `None` = no position (only full sectors apply).
    pub point: Option<[f32; 2]>,
    /// The item that dealt the damage (projectile, melee weapon).
    pub source: Option<EntityId>,
}

/// The last damage a character took (§5.5 step 6).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LastDamage {
    /// The attack result.
    pub result: AttackResult,
    /// The limb that was hit.
    pub limb: usize,
    /// Game time of the hit (s).
    pub time: f64,
    /// The attacker.
    pub attacker: Option<EntityId>,
    /// The damage source item ("last damage source"); impacts clear it.
    pub source: Option<EntityId>,
}

/// The character and body state health reads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BodyView {
    /// Limbs in limb order.
    pub limbs: Vec<LimbView>,
    /// Main limb index.
    pub main_limb: Option<usize>,
    /// The ragdoll is in water.
    pub in_water: bool,
    /// The head is under water.
    pub head_in_water: bool,
    /// Ragdolled (the stun then reads 1).
    pub ragdolled: bool,
    /// Damage modifiers per limb.
    pub modifiers: LimbModifiers,
    /// Game time (s), for the last-damage stamp.
    pub time: f64,
}

/// Something health asks the character or body to do, or reports.
#[derive(Debug, Clone, PartialEq)]
pub enum HealthEffect {
    /// A linear impulse on a limb (sim units), the resulting speed capped.
    Impulse {
        /// Limb index.
        limb: usize,
        /// Impulse.
        impulse: [f32; 2],
        /// Velocity cap (m/s); `None` = uncapped.
        cap: Option<f32>,
    },
    /// The husk appendage should be attached (true) or removed (false).
    HuskAppendage {
        /// Affliction registry index.
        affliction: usize,
        /// Attach or remove.
        attach: bool,
    },
    /// The character turns into a husk on death (`afflictions.md` §7.2).
    HuskTransformation {
        /// Affliction registry index.
        affliction: usize,
    },
    /// A hit did damage: the `OnDamaged` effects are due (§5.5 step 6).
    Damaged(Box<LastDamage>),
    /// A husk infection wants to tell the character something (§7.2).
    HuskMessage(super::instance::HuskStage),
    /// An affliction has grown so much that it weighs on whoever gave it
    /// (§7.4).
    Weighs {
        /// Who.
        source: EntityId,
        /// The flat karma change.
        change: f32,
    },
    /// An affliction that Steam has an achievement for has come or gone
    /// (`achievements.md` §3.1).
    Achievement(&'static str),
    /// The character imploded (`character-health.md` §12.3): each
    /// non-severed limb gets an impulse 50 × (centre of mass − limb).
    Implode,
    /// An affliction's status effects are due (`afflictions.md` §5.4):
    /// the active effect's (OnActive with dt) or a periodic effect's
    /// (OnActive with delta time 1).
    StatusEffects(AfflictionEffectRequest),
}

/// Which affliction status effects to apply (`afflictions.md` §5.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AfflictionEffectRequest {
    /// Affliction registry index.
    pub affliction: usize,
    /// Index of the `<Effect>` (`Some`) or `<PeriodicEffect>` (`None`
    /// with `periodic`).
    pub effect: Option<usize>,
    /// Index of the periodic effect.
    pub periodic: Option<usize>,
    /// Index of the status effect within a periodic effect (each one is
    /// applied when the timer fires).
    pub status_effect: Option<usize>,
    /// The affliction's limb (body limb index).
    pub limb: Option<usize>,
    /// The affliction's source.
    pub source: Option<EntityId>,
    /// Delta time.
    pub dt: f32,
}

/// What a health call asks of the character and body.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HealthOut {
    /// The character was killed (apply `Character.Kill`'s body part).
    pub killed: Option<CauseOfDeath>,
    /// The stun changed sign: release the pull joints.
    pub reset_pull_joints: bool,
    /// Body effects and hooks, in order.
    pub effects: Vec<HealthEffect>,
}

/// One affliction template of an attack, status effect or code path
/// (`afflictions.md` §10).
#[derive(Debug, Clone, PartialEq)]
pub struct AttackAffliction {
    /// Registry index.
    pub prefab: usize,
    /// Strength as written (not clamped).
    pub strength: f32,
    /// Chance to apply.
    pub probability: f32,
    /// Scale the strength by max vitality / 100 in limb damage.
    pub multiply_by_max_vitality: bool,
    /// Source character.
    pub source: Option<EntityId>,
}

impl AttackAffliction {
    /// A template of `strength` that always applies.
    pub fn new(prefab: usize, strength: f32) -> Self {
        Self {
            prefab,
            strength,
            probability: 1.0,
            multiply_by_max_vitality: false,
            source: None,
        }
    }
}

/// A limb hit whose afflictions are rolled but not admitted yet: the
/// attacker's talents may still change them (`character-health.md` §5.5
/// step 3).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RolledHit {
    /// The afflictions, and whether the armour's chance lets them through.
    pub afflictions: Vec<(AttackAffliction, bool)>,
    /// The damage modifiers that took part.
    pub modifiers: Vec<std::sync::Arc<DamageModifier>>,
    /// What was rolled, and its multiplier; only when mods ask.
    pub templates: Vec<AttackAffliction>,
    pub multiplier: f32,
}

/// What a limb hit did (`character-health.md` §5.5 step 4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AttackResult {
    /// Σ nominal vitality decrease (M = 100).
    pub damage: f32,
    /// The kept afflictions (registry index, strength).
    pub afflictions: Vec<(usize, f32)>,
    /// The damage modifiers collected for the afflictions (applied or
    /// not; sounds, particles, deflection).
    pub applied_modifiers: Vec<std::sync::Arc<DamageModifier>>,
}

/// A rolled hit that waits until mods have had their say (`lua-mods.md` §4).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HeldHit {
    /// The limb.
    pub limb: usize,
    /// What it does.
    pub rolled: RolledHit,
    /// Who dealt it.
    pub attacker: Option<EntityId>,
    /// Recalculate the vitality at once.
    pub recalc: bool,
    /// Penetration, hit point and source.
    pub hit: LimbHit,
}

/// How a hit on a limb looks (`character-health.md` §5.5 step 4).
#[derive(Debug, Clone, PartialEq)]
pub struct HitLook {
    /// The limb.
    pub limb: usize,
    /// Nominal vitality decrease of the wounds that make particles.
    pub damage: f32,
    /// The same of the bleeding (0: does not bleed).
    pub bleeding: f32,
    /// Product of the armour's factors for wounds.
    pub damage_factor: f32,
    /// Product of the armour's factors for bleeding.
    pub bleeding_factor: f32,
    /// The armour's particle instead of the species' own.
    pub particle: Option<String>,
}

/// How a hit on a limb sounds (`world-audio.md` §8.5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LimbSound {
    /// Nominal vitality decrease of the wounds.
    pub damage: f32,
    /// The same of the bleeding (0: does not bleed).
    pub bleeding: f32,
    /// The armour's own damage sound type instead of a blow or a cut.
    pub armour: Option<String>,
}

/// One slot of the affliction map.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub aff: Affliction,
    /// Limb health index, `None` for the whole body.
    pub limb: Option<usize>,
}

/// Registry indices the container looks up by identifier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Known {
    pub bloodloss: usize,
    pub stun: usize,
    pub pressure: usize,
    pub oxygenlow: usize,
    pub organdamage: Option<usize>,
    pub internaldamage: Option<usize>,
    pub blunttrauma: Option<usize>,
    pub burn: Option<usize>,
    pub bleeding: Option<usize>,
    pub invertcontrols: Option<usize>,
}

/// Lower-cased stat and flag names the engine reads.
pub(crate) mod names {
    pub const MAXIMUM_HEALTH_MULTIPLIER: &str = "maximumhealthmultiplier";
    pub const BUFF_DURATION_MULTIPLIER: &str = "buffdurationmultiplier";
    pub const DEBUFF_DURATION_MULTIPLIER: &str = "debuffdurationmultiplier";
    pub const HOLD_BREATH_MULTIPLIER: &str = "holdbreathmultiplier";
    pub const MOVEMENT_SPEED: &str = "movementspeed";
    pub const SWIMMING_SPEED: &str = "swimmingspeed";
    pub const WALKING_SPEED: &str = "walkingspeed";
    pub const ALWAYS_STAY_CONSCIOUS: &str = "alwaysstayconscious";
    pub const CAN_NOT_DIE_TO_AFFLICTIONS: &str = "cannotdietoafflictions";
    pub const IMMUNE_TO_PRESSURE: &str = "immunetopressure";
}

/// The health container (`character-health.md` §3).
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterHealth {
    pub(crate) entries: Vec<Option<Entry>>,
    free: Vec<usize>,
    /// Slots of the four irremovable afflictions: bloodloss, stun,
    /// pressure, oxygenlow.
    pub(crate) irremovable: [usize; 4],
    pub(crate) known: Known,
    /// Limb healths.
    pub limbs: Vec<LimbHealthParams>,
    /// Health parameters.
    pub params: HealthParams,
    /// Vitality after the last calculation.
    pub vitality: f32,
    /// Max vitality (§4.1).
    pub max_vitality: f32,
    /// A `paralysis` affliction is at max strength.
    pub paralysed: bool,
    /// Seconds the stun has been > 0.
    pub stun_timer: f32,
    /// Vitality ≥ max at the start of the last update.
    pub was_in_full_health: bool,
    /// Scripted/cheat flag: no afflictions except buffs, no damage, no kill.
    pub unkillable: bool,
    /// God mode: no health changes at all.
    pub god_mode: bool,
    /// This machine is a multiplayer client: the server says who dies.
    pub told_when_dead: bool,
    /// Dead.
    pub dead: bool,
    /// Why, once dead.
    pub cause_of_death: Option<CauseOfDeath>,
    /// Species identifier.
    pub species: String,
    /// Needs air (husks may switch it off).
    pub needs_air: bool,
    /// `needsair` of the character file.
    pub needs_air_default: bool,
    /// Needs water.
    pub needs_water: bool,
    /// Machine.
    pub is_machine: bool,
    /// The species uses a husk appendage (`usehuskappendage`).
    pub uses_husk_appendage: bool,
    /// How much of a stun is not felt (0–1): a rule of duels.
    pub stun_resist: f32,
    /// The job's vitality modifier; `None` without a job.
    pub job_vitality_modifier: Option<f32>,
    /// NPC prefab health multiplier.
    pub prefab_health_multiplier: f32,
    /// Campaign crew / non-crew multiplier.
    pub campaign_multiplier: f32,
    /// Health multiplier from stacked status effect values.
    pub health_multiplier: f32,
    stacked: (f32, f32),
    /// Oxygen the character can currently breathe (0…100).
    pub oxygen_available: f32,
    /// Breathing may take hull oxygen (items switch it off per tick).
    pub use_hull_oxygen: bool,
    /// Pressure timer (§12.2).
    pub pressure_timer: f32,
    /// Pressure protection (metres).
    pub pressure_protection: f32,
    protection_time: f64,
    /// Character stats from talents (lower-cased name, value).
    pub stats: Vec<(String, f32)>,
    /// The sums of the info's permanent stats, by lower-cased name.
    pub saved_stats: Vec<(String, f32)>,
    /// Stats of the worn items, refreshed every tick (a combat suit's faster
    /// walk, an abyss suit's slower one).
    pub worn_stats: Vec<(String, f32)>,
    /// Character ability flags from talents (lower-cased).
    pub flags: Vec<String>,
    /// Talent ability resistances: identifier or type, the talent,
    /// multiplier.
    pub ability_resistances: Vec<(String, String, f32)>,
    /// Speed multipliers pushed during the last update.
    pub speed_multipliers: Vec<f32>,
    /// Speech impediment set during the last update (hook).
    pub speech_impediment: f32,
    /// A game session exists and runs (husk stun on activation).
    pub game_running: bool,
    /// Attack results since the client last drained them (oldest first,
    /// at most [`RECENT_ATTACKS`]); the client's "attacked" reaction
    /// (`character-hud.md` §6.4) reads them.
    pub(crate) recent_attacks: Vec<RecentAttack>,
    /// Bleeding hits since the character pass last looked (§5.5 step 4,
    /// blood decals, `decals.md` §7): limb, bleeding damage, hit point
    /// (`None` = the limb's position). At most [`RECENT_ATTACKS`].
    pub(crate) pending_blood: Vec<(usize, f32, Option<[f32; 2]>)>,
    /// Mods want a say in hits, which wait here for it.
    pub(crate) watched: bool,
    pub(crate) held: Vec<HeldHit>,
    /// Afflictions a mod takes care of in this tick.
    pub(crate) resting: Vec<u64>,
    /// Hits of this tick for the client's particles.
    pending_hits: Vec<HitLook>,
    /// The last damage taken (§5.5 step 6).
    pub last_damage: Option<LastDamage>,
    next_id: u64,
}

/// How many undrained attack results a container keeps.
pub const RECENT_ATTACKS: usize = 16;

/// One attack result as the client's damage reactions see it
/// (`character-health.md` §5.5 step 6, `character-hud.md` §6.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecentAttack {
    /// The result's damage (Σ nominal vitality decrease, M = 100).
    pub damage: f32,
    /// The attacker.
    pub attacker: Option<EntityId>,
}

/// Why a container could not be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the required affliction \"{0}\" is missing")]
pub struct MissingAffliction(pub &'static str);

impl CharacterHealth {
    /// A container for a character (§2, §3): the four irremovable
    /// afflictions are created first, at strength 0.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        reg: &AfflictionPrefabs,
        config: &HealthConfig,
        species: &str,
        needs_air: bool,
        needs_water: bool,
        is_machine: bool,
        rng: &mut MtRandom,
    ) -> Result<Self, MissingAffliction> {
        let find = |id: &'static str| reg.index(id).ok_or(MissingAffliction(id));
        let known = Known {
            bloodloss: find("bloodloss")?,
            stun: find("stun")?,
            pressure: find("pressure")?,
            oxygenlow: find("oxygenlow")?,
            organdamage: reg.index("organdamage"),
            internaldamage: reg.index("internaldamage"),
            blunttrauma: reg.index("blunttrauma"),
            burn: reg.index("burn"),
            bleeding: reg.index("bleeding"),
            invertcontrols: reg.index("invertcontrols"),
        };
        let mut params = config.params.clone();
        if is_machine {
            params.does_bleed = false;
        }
        let mut h = Self {
            entries: Vec::new(),
            free: Vec::new(),
            irremovable: [0; 4],
            known,
            limbs: config.limbs.clone(),
            vitality: params.vitality,
            max_vitality: params.vitality,
            params,
            paralysed: false,
            stun_timer: 0.0,
            was_in_full_health: true,
            unkillable: false,
            god_mode: false,
            told_when_dead: false,
            dead: false,
            cause_of_death: None,
            species: species.to_owned(),
            needs_air,
            needs_air_default: needs_air,
            needs_water,
            is_machine,
            uses_husk_appendage: false,
            stun_resist: 0.0,
            job_vitality_modifier: None,
            prefab_health_multiplier: 1.0,
            campaign_multiplier: 1.0,
            health_multiplier: 1.0,
            stacked: (1.0, 1.0),
            oxygen_available: 100.0,
            use_hull_oxygen: true,
            pressure_timer: 0.0,
            pressure_protection: 0.0,
            protection_time: f64::NEG_INFINITY,
            stats: Vec::new(),
            saved_stats: Vec::new(),
            worn_stats: Vec::new(),
            flags: Vec::new(),
            ability_resistances: Vec::new(),
            speed_multipliers: Vec::new(),
            speech_impediment: 0.0,
            game_running: true,
            recent_attacks: Vec::new(),
            pending_blood: Vec::new(),
            pending_hits: Vec::new(),
            watched: false,
            held: Vec::new(),
            resting: Vec::new(),
            last_damage: None,
            next_id: 0,
        };
        for (i, prefab) in [known.bloodloss, known.stun, known.pressure, known.oxygenlow]
            .into_iter()
            .enumerate()
        {
            let aff = h.instance(reg, prefab, 0.0, None, rng);
            h.irremovable[i] = h.insert(Entry { aff, limb: None });
        }
        Ok(h)
    }

    // -----------------------------------------------------------------
    // Map
    // -----------------------------------------------------------------

    pub(super) fn instance(
        &mut self,
        reg: &AfflictionPrefabs,
        prefab: usize,
        strength: f32,
        source: Option<EntityId>,
        rng: &mut MtRandom,
    ) -> Affliction {
        self.next_id += 1;
        Affliction::new(
            prefab,
            &reg.prefabs[prefab],
            strength,
            source,
            self.next_id,
            rng,
        )
    }

    /// Inserts into the first freed slot (most recently freed first) or at
    /// the end, like the original's dictionary (§3).
    pub(super) fn insert(&mut self, entry: Entry) -> usize {
        match self.free.pop() {
            Some(slot) => {
                self.entries[slot] = Some(entry);
                slot
            }
            None => {
                self.entries.push(Some(entry));
                self.entries.len() - 1
            }
        }
    }

    fn remove_slot(&mut self, slot: usize) {
        if self.entries.get(slot).is_some_and(Option::is_some) {
            self.entries[slot] = None;
            self.free.push(slot);
        }
    }

    /// Occupied slots in map order.
    pub(crate) fn slots(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.as_ref().map(|_| i))
            .collect()
    }

    pub(crate) fn entry(&self, slot: usize) -> Option<&Entry> {
        self.entries.get(slot).and_then(Option::as_ref)
    }

    pub(crate) fn aff_mut(&mut self, slot: usize) -> Option<&mut Affliction> {
        self.entries
            .get_mut(slot)
            .and_then(Option::as_mut)
            .map(|e| &mut e.aff)
    }

    /// The afflictions in map order: (instance, limb health).
    pub fn afflictions(&self) -> impl Iterator<Item = (&Affliction, Option<usize>)> {
        self.entries.iter().flatten().map(|e| (&e.aff, e.limb))
    }

    pub(crate) fn is_irremovable(&self, slot: usize) -> bool {
        self.irremovable.contains(&slot)
    }

    /// Strength of an irremovable affliction.
    fn irremovable_strength(&self, i: usize) -> f32 {
        self.entry(self.irremovable[i])
            .map_or(0.0, |e| e.aff.strength)
    }

    /// Writes a strength through the property setter (§5.1.1) and handles
    /// a husk deactivation.
    pub(crate) fn set_strength(
        &mut self,
        reg: &AfflictionPrefabs,
        slot: usize,
        value: f32,
        out: &mut HealthOut,
    ) {
        let running = self.game_running;
        let Some(aff) = self.aff_mut(slot) else {
            return;
        };
        let prefab = &reg.prefabs[aff.prefab];
        if aff.set_strength(prefab, value, running) == SetResult::HuskDeactivated {
            self.husk_deactivate(reg, slot, out);
        }
    }

    // -----------------------------------------------------------------
    // Readers
    // -----------------------------------------------------------------

    /// Stun affliction strength (seconds left).
    pub fn stun(&self) -> f32 {
        self.irremovable_strength(1)
    }

    /// Bloodloss strength.
    pub fn bloodloss(&self) -> f32 {
        self.irremovable_strength(0)
    }

    /// `Character.Stun` (§10.1): 1 while ragdolled, else the stun strength.
    pub fn stun_read(&self, body: &BodyView) -> f32 {
        if body.ragdolled { 1.0 } else { self.stun() }
    }

    /// Writes the stun strength directly (synchronising with the body's
    /// stun), clamped to the prefab's range.
    pub(crate) fn set_stun_strength(&mut self, reg: &AfflictionPrefabs, value: f32) {
        let slot = self.irremovable[1];
        if let Some(aff) = self.aff_mut(slot) {
            let p = &reg.prefabs[aff.prefab];
            let v = value.min(p.max_strength).max(0.0);
            if v.is_finite() {
                aff.strength = v;
                aff.effect = p.effect_at(v);
            }
        }
    }

    /// Oxygen amount −100…100 (§9.2): 100 − `oxygenlow`; 100 when the
    /// character does not need oxygen, is unkillable or in god mode.
    pub fn oxygen(&self, in_water: bool) -> f32 {
        if !self.needs_oxygen(in_water) || self.unkillable || self.god_mode {
            return 100.0;
        }
        100.0 - self.irremovable_strength(3)
    }

    /// Writes the oxygen amount (§9.2).
    pub fn set_oxygen(&mut self, reg: &AfflictionPrefabs, value: f32, in_water: bool) {
        if value.is_nan() || !self.needs_oxygen(in_water) || self.unkillable || self.god_mode {
            return;
        }
        let v = value.clamp(-100.0, 100.0);
        let mut out = HealthOut::default();
        let slot = self.irremovable[3];
        self.set_strength(reg, slot, (100.0 - v).clamp(0.0, 200.0), &mut out);
    }

    /// Needs oxygen: needs air, or needs water and is not in water (§9.1).
    pub fn needs_oxygen(&self, in_water: bool) -> bool {
        self.needs_air || (self.needs_water && !in_water)
    }

    /// Min vitality (§4.2): −M with a job, else the attribute.
    pub fn min_vitality(&self) -> f32 {
        if self.job_vitality_modifier.is_some() {
            -self.max_vitality
        } else {
            self.params.min_vitality
        }
    }

    /// Vitality as read: the min vitality while dead.
    pub fn vitality_read(&self) -> f32 {
        if self.dead {
            self.params.min_vitality
        } else {
            self.vitality
        }
    }

    /// A stat: character stats plus active affliction stat values.
    pub fn stat(&self, reg: &AfflictionPrefabs, stat: &str) -> f32 {
        let worn: f32 = self
            .worn_stats
            .iter()
            .filter(|(s, _)| s == stat)
            .map(|(_, v)| *v)
            .sum();
        worn + self.own_stat(reg, stat)
    }

    /// The sum of the permanent stats of a type.
    pub fn saved_stat(&self, stat: &str) -> f32 {
        self.saved_stats
            .iter()
            .find(|(s, _)| s == stat)
            .map_or(0.0, |(_, v)| *v)
    }

    /// A stat value without the worn items'.
    pub fn own_stat(&self, reg: &AfflictionPrefabs, stat: &str) -> f32 {
        let own: f32 = self
            .stats
            .iter()
            .filter(|(s, _)| s == stat)
            .map(|(_, v)| *v)
            .sum();
        own + self.saved_stat(stat)
            + self
                .entries
                .iter()
                .flatten()
                .map(|e| e.aff.stat_value(&reg.prefabs[e.aff.prefab], stat))
                .sum::<f32>()
    }

    /// Ability flag from talents or an active affliction effect.
    pub fn has_flag(&self, reg: &AfflictionPrefabs, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
            || self
                .entries
                .iter()
                .flatten()
                .any(|e| e.aff.has_flag(&reg.prefabs[e.aff.prefab], flag))
    }

    /// Unconscious (§6.4).
    pub fn unconscious(&self, reg: &AfflictionPrefabs) -> bool {
        self.dead || (self.vitality <= 0.0 && !self.has_flag(reg, names::ALWAYS_STAY_CONSCIOUS))
    }

    /// Incapacitated: unconscious or paralysed.
    pub fn incapacitated(&self, reg: &AfflictionPrefabs) -> bool {
        self.unconscious(reg) || self.paralysed
    }

    /// Critical: vitality < 0.
    pub fn critical(&self) -> bool {
        self.vitality < 0.0
    }

    /// Total resistance to `prefab` for limb type `limb` (§5.4).
    pub fn resistance(
        &self,
        reg: &AfflictionPrefabs,
        prefab: &AfflictionPrefab,
        limb: Option<LimbType>,
    ) -> f32 {
        let sum: f32 = self
            .entries
            .iter()
            .flatten()
            .map(|e| e.aff.resistance(&reg.prefabs[e.aff.prefab], prefab, limb))
            .sum();
        let ability = self
            .ability_resistances
            .iter()
            .filter(|(k, _, _)| prefab.matches(k))
            .map(|(_, _, v)| *v)
            .product::<f32>()
            .max(0.0);
        1.0 - (1.0 - sum) * ability
    }

    /// Σ strengths at or above activation of afflictions matching `id` (by
    /// identifier or type; any when `None`), optionally whole body only
    /// (§15.2).
    pub fn strength_of(&self, reg: &AfflictionPrefabs, id: Option<&str>, whole_body: bool) -> f32 {
        self.entries
            .iter()
            .flatten()
            .filter(|e| !whole_body || e.limb.is_none())
            .filter(|e| {
                let p = &reg.prefabs[e.aff.prefab];
                e.aff.strength >= p.activation_threshold && id.is_none_or(|id| p.matches(id))
            })
            .map(|e| e.aff.strength)
            .sum()
    }

    /// Movement penalty of a limb (§15.1).
    pub fn limb_damage(
        &self,
        reg: &AfflictionPrefabs,
        limb: &LimbView,
        affliction_type: Option<&str>,
    ) -> f32 {
        if limb.severed {
            return 1.0;
        }
        let half = self.max_vitality / 2.0;
        if half <= 0.0 {
            return 0.0;
        }
        self.limb_strength(reg, limb, affliction_type).min(half) / half
    }

    /// The summed strength of a limb's own damage (§15.1).
    pub fn limb_strength(
        &self,
        reg: &AfflictionPrefabs,
        limb: &LimbView,
        affliction_type: Option<&str>,
    ) -> f32 {
        if self.limbs.len() <= 1 {
            return 0.0;
        }
        let Some(index) = limb.health_index else {
            return 0.0;
        };
        let types: &[&str] = match affliction_type {
            Some(t) => &[t][..],
            None => &["damage", "bleeding", "burn"][..],
        };
        self.entries
            .iter()
            .flatten()
            .filter(|e| e.limb == Some(index))
            .filter(|e| {
                let p = &reg.prefabs[e.aff.prefab];
                e.aff.strength >= p.activation_threshold && types.iter().any(|t| p.is_type(t))
            })
            .map(|e| e.aff.strength)
            .sum()
    }

    /// The combined speed multiplier of the last update:
    /// max(0, greatest positive − (1 − greatest negative)), with what status
    /// effects stacked: the greatest above and the smallest below 1.
    pub fn speed_multiplier(&self, [greatest, smallest]: [f32; 2]) -> f32 {
        let high = self
            .speed_multipliers
            .iter()
            .copied()
            .filter(|m| *m >= 1.0)
            .fold(greatest, f32::max);
        let low = self
            .speed_multipliers
            .iter()
            .copied()
            .filter(|m| *m <= 1.0)
            .fold(smallest, f32::min);
        (high - (1.0 - low)).max(0.0)
    }

    // -----------------------------------------------------------------
    // Max vitality, health multiplier
    // -----------------------------------------------------------------

    /// Max vitality (§4.1).
    pub fn compute_max_vitality(&self, reg: &AfflictionPrefabs) -> f32 {
        let base = self.params.vitality + self.job_vitality_modifier.unwrap_or(0.0);
        base * self.prefab_health_multiplier
            * self.campaign_multiplier
            * (1.0 + self.stat(reg, names::MAXIMUM_HEALTH_MULTIPLIER))
            * self.health_multiplier
    }

    /// Stacks a health multiplier for this tick (status effects, §4.1).
    pub fn stack_health_multiplier(&mut self, value: f32) {
        if value >= 1.0 {
            self.stacked.0 = self.stacked.0.max(value);
        }
        if value <= 1.0 {
            self.stacked.1 = self.stacked.1.min(value);
        }
    }

    /// Applies the stacked values right before the health update (§4.1).
    pub fn apply_stacked_health_multiplier(&mut self) {
        self.health_multiplier = self.stacked.0 - (1.0 - self.stacked.1);
        self.stacked = (1.0, 1.0);
    }

    /// Pressure protection setter: keeps the larger value and stamps the
    /// time (§12.1).
    pub fn set_pressure_protection(&mut self, value: f32, time: f64) {
        self.pressure_protection = self.pressure_protection.max(value);
        self.protection_time = time;
    }

    pub(crate) fn protection_time(&self) -> f64 {
        self.protection_time
    }

    // -----------------------------------------------------------------
    // Vitality, kill
    // -----------------------------------------------------------------

    /// `CalculateVitality` (§6.1).
    pub fn calculate_vitality(&mut self, reg: &AfflictionPrefabs) {
        let m = self.max_vitality;
        self.vitality = m;
        self.paralysed = false;
        if self.unkillable || self.god_mode {
            return;
        }
        let mut vitality = m;
        let mut paralysed = false;
        for slot in 0..self.entries.len() {
            let Some(e) = self.entries[slot].as_mut() else {
                continue;
            };
            let p = &reg.prefabs[e.aff.prefab];
            let mut d = e.aff.vitality_decrease(p, m);
            if let Some(l) = e.limb.and_then(|l| self.limbs.get(l)) {
                d *= l.multiplier(&p.identifier, &p.affliction_type);
            }
            vitality -= d;
            let aff = &mut e.aff;
            aff.dps = aff.dps.max(d - aff.previous_decrease);
            if aff.dps_timer >= 1.0 {
                aff.dps = d - aff.previous_decrease;
                aff.previous_decrease = d;
                aff.dps_timer = 0.0;
            }
            if aff.strength >= p.max_strength && p.is_type("paralysis") {
                paralysed = true;
            }
        }
        self.vitality = vitality;
        self.paralysed = paralysed;
    }

    /// What an affliction would take from the vitality at another strength,
    /// with its limb's multiplier.
    pub fn decrease_at(
        &self,
        reg: &AfflictionPrefabs,
        affliction: &Affliction,
        limb: Option<usize>,
        strength: f32,
    ) -> f32 {
        let p = &reg.prefabs[affliction.prefab];
        let mut a = affliction.clone();
        a.strength = strength;
        let d = a.vitality_decrease(p, self.max_vitality);
        match limb.and_then(|l| self.limbs.get(l)) {
            Some(l) => d * l.multiplier(&p.identifier, &p.affliction_type),
            None => d,
        }
    }

    /// `RecalculateVitality`: calculate, then kill at or below min vitality
    /// unless an affliction says the character cannot die (§6.1).
    pub fn recalculate_vitality(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        out: &mut HealthOut,
    ) {
        self.calculate_vitality(reg);
        if self.vitality <= self.min_vitality()
            && !self.has_flag(reg, names::CAN_NOT_DIE_TO_AFFLICTIONS)
        {
            self.kill_by_afflictions(reg, rng, out);
        }
    }

    /// The cause of death from merged afflictions (§11.1): same prefab on
    /// several limb healths summed into one copy (copies draw periodic
    /// timers), the largest vitality decrease wins (first unconditionally,
    /// later ones only when strictly larger).
    pub fn cause_of_death(&mut self, reg: &AfflictionPrefabs, rng: &mut MtRandom) -> CauseOfDeath {
        let mut merged: Vec<Affliction> = Vec::new();
        for slot in self.slots() {
            let Some(e) = self.entry(slot) else { continue };
            let (prefab, strength, source) = (e.aff.prefab, e.aff.strength, e.aff.source);
            if let Some(m) = merged.iter_mut().find(|m| m.prefab == prefab) {
                let total = m.strength + strength;
                m.set_strength_raw(&reg.prefabs[prefab], total);
            } else {
                let copy = self.instance(reg, prefab, strength, source, rng);
                merged.push(copy);
            }
        }
        let m = self.max_vitality;
        let mut best: Option<(&Affliction, f32)> = None;
        for a in &merged {
            let d = a.vitality_decrease(&reg.prefabs[a.prefab], m);
            if best.is_none_or(|(_, b)| d > b) {
                best = Some((a, d));
            }
        }
        match best {
            None => CauseOfDeath {
                kind: CauseOfDeathType::Unknown,
                affliction: None,
                killer: None,
            },
            // `oxygenlow` too: the original's Suffocation/Drowning rule
            // compares the merged copy with the live instance by reference
            // and never matches, so 1.15.40.0 records Affliction.
            Some((a, _)) => CauseOfDeath {
                kind: CauseOfDeathType::Affliction,
                affliction: Some(a.prefab),
                killer: a.source,
            },
        }
    }

    /// Health's kill (§11.1): the cause from afflictions, then
    /// [`CharacterHealth::kill`].
    pub fn kill_by_afflictions(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        out: &mut HealthOut,
    ) {
        if self.unkillable || self.god_mode || self.dead {
            return;
        }
        let cause = self.cause_of_death(reg, rng);
        self.kill(reg, cause, out);
        self.was_in_full_health = false;
    }

    /// `Character.Kill` (§11.2), health part: dead before effects; husk
    /// afflictions above their transformation threshold report a
    /// transformation unless an active effect blocks it (§7.2 on death).
    pub fn kill(&mut self, reg: &AfflictionPrefabs, cause: CauseOfDeath, out: &mut HealthOut) {
        if self.dead || self.unkillable || self.god_mode || self.told_when_dead {
            return;
        }
        self.dead = true;
        self.cause_of_death = Some(cause.clone());
        out.killed = Some(cause);
        for slot in self.slots() {
            let Some(e) = self.entry(slot) else { continue };
            let p = &reg.prefabs[e.aff.prefab];
            let (Some(h), Some(state)) = (&p.husk, &e.aff.husk) else {
                continue;
            };
            if !state.subscribed || e.aff.strength < h.transform_threshold_on_death {
                continue;
            }
            let blocked = self.entries.iter().flatten().any(|o| {
                o.aff
                    .effect
                    .and_then(|i| reg.prefabs[o.aff.prefab].effects.get(i))
                    .is_some_and(|eff| eff.block_transformation.iter().any(|b| p.matches(b)))
            });
            if !blocked {
                out.effects.push(HealthEffect::HuskTransformation {
                    affliction: e.aff.prefab,
                });
            }
        }
    }

    // -----------------------------------------------------------------
    // Stun
    // -----------------------------------------------------------------

    /// `Character.SetStun` (§10.1) for single player / authority.
    pub fn set_stun(
        &mut self,
        reg: &AfflictionPrefabs,
        new: f32,
        allow_decrease: bool,
        body: &BodyView,
        out: &mut HealthOut,
    ) {
        let current = self.stun_read(body);
        if new < STEP && current <= 0.0 {
            return;
        }
        if self.god_mode {
            self.set_stun_strength(reg, 0.0);
            return;
        }
        if new > 0.0 && self.params.stun_immunity && !self.emp_exception(reg) {
            return;
        }
        let new = if new > 0.0 {
            (new - new * self.stun_resist).max(0.0)
        } else {
            new
        };
        if (new <= current && !allow_decrease) || !new.is_finite() {
            return;
        }
        if (new > 0.0) != (current > 0.0) {
            out.reset_pull_joints = true;
        }
        let slot = self.irremovable[1];
        self.set_strength(reg, slot, new.clamp(0.0, MAX_STUN), out);
    }

    /// Stun-immune characters can be stunned while EMP-vulnerable and EMP'd
    /// (§5.2 rule 5).
    fn emp_exception(&self, reg: &AfflictionPrefabs) -> bool {
        self.params.emp_vulnerability > 0.0
            && self
                .entries
                .iter()
                .flatten()
                .filter(|e| e.limb.is_none())
                .any(|e| reg.prefabs[e.aff.prefab].is_type("emp") && e.aff.strength > 0.0)
    }

    // -----------------------------------------------------------------
    // Admission
    // -----------------------------------------------------------------

    /// `ApplyAffliction` (§5.1): a limb-specific prefab goes on the limb's
    /// health, or on every limb health when no limb is given; others on the
    /// whole body. Vitality is recalculated (with the kill check).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_affliction(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
        limb: Option<usize>,
        template: &AttackAffliction,
        allow_stacking: bool,
    ) {
        if self.god_mode {
            return;
        }
        let p = &reg.prefabs[template.prefab];
        if self.unkillable && !p.is_buff {
            return;
        }
        if p.limb_specific {
            match limb {
                Some(l) => {
                    let (health, limb_type) = body
                        .limbs
                        .get(l)
                        .map_or((None, None), |v| (v.health_index, Some(v.limb_type)));
                    self.add(
                        reg,
                        rng,
                        body,
                        out,
                        health,
                        limb_type,
                        template,
                        allow_stacking,
                        true,
                    );
                }
                None => {
                    for h in 0..self.limbs.len() {
                        self.add(
                            reg,
                            rng,
                            body,
                            out,
                            Some(h),
                            None,
                            template,
                            allow_stacking,
                            true,
                        );
                    }
                }
            }
        } else {
            self.add(
                reg,
                rng,
                body,
                out,
                None,
                None,
                template,
                allow_stacking,
                true,
            );
        }
    }

    /// The admission filters of §5.2 (true = dropped).
    fn filtered(&self, reg: &AfflictionPrefabs, p: &AfflictionPrefab, body: &BodyView) -> bool {
        (self.is_machine && !p.affect_machines)
            || (!self.params.does_bleed && p.class == AfflictionClass::Bleeding)
            || (!self.needs_oxygen(body.in_water)
                && reg.index(&p.identifier) == Some(self.known.oxygenlow))
            || (self.params.stun_immunity && p.is_type("stun") && !self.emp_exception(reg))
            || (self.params.poison_immunity && (p.is_type("poison") || p.is_type("paralysis")))
            || (self.params.emp_vulnerability <= 0.0 && p.is_type("emp"))
            || (!p.targets.is_empty()
                && !p
                    .targets
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case(&self.species)))
            || self
                .params
                .immunities
                .iter()
                .any(|i| i.eq_ignore_ascii_case(&p.identifier))
    }

    /// `AddAffliction` (§5.2–§5.3) on limb health `health` (`None` = whole
    /// body; a limb-specific prefab without one is dropped).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
        health: Option<usize>,
        limb_type: Option<LimbType>,
        template: &AttackAffliction,
        allow_stacking: bool,
        recalc: bool,
    ) {
        let p = &reg.prefabs[template.prefab];
        let health = if p.limb_specific {
            match health {
                Some(h) if h < self.limbs.len() => Some(h),
                _ => return,
            }
        } else {
            None
        };
        if self.filtered(reg, p, body) {
            return;
        }
        let r = self.resistance(reg, p, limb_type);
        let m = template.strength * (100.0 / self.max_vitality) * (1.0 - r);
        if p.is_type("stun") && m < STEP && self.stun_read(body) <= 0.0 {
            return;
        }
        let existing = self.slots().into_iter().find(|&s| {
            self.entry(s)
                .is_some_and(|e| e.aff.prefab == template.prefab && e.limb == health)
        });
        if let Some(slot) = existing {
            let current = self.entry(slot).map_or(0.0, |e| e.aff.strength);
            let mut new = if allow_stacking { m + current } else { m };
            new = new.min(p.max_strength);
            self.set_strength(reg, slot, new, out);
            if slot == self.irremovable[1] {
                self.set_stun(reg, new, true, body, out);
            }
            if let Some(aff) = self.aff_mut(slot) {
                aff.duration = p.duration;
                if template.source.is_some() {
                    aff.source = template.source;
                }
            }
            if recalc || health.is_none() {
                self.recalculate_vitality(reg, rng, out);
            }
            return;
        }
        if m <= 0.0 {
            return;
        }
        let aff = self.instance(
            reg,
            template.prefab,
            m.min(p.max_strength),
            template.source,
            rng,
        );
        self.insert(Entry { aff, limb: health });
        let honour = crate::sim::feats::of_affliction(reg, template.prefab, true);
        out.effects.extend(honour.map(HealthEffect::Achievement));
        if recalc {
            self.recalculate_vitality(reg, rng, out);
        }
    }

    // -----------------------------------------------------------------
    // Damage from attacks
    // -----------------------------------------------------------------

    /// The closest limb to a world point (first minimum in limb order).
    pub fn closest_limb(body: &BodyView, point: [f32; 2]) -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (i, l) in body.limbs.iter().enumerate() {
            let d = (l.position[0] - point[0]).powi(2) + (l.position[1] - point[1]).powi(2);
            if best.is_none_or(|(_, b)| d < b) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }

    /// `DamageLimb` for health (§5.5 steps 2–5) without penetration or hit
    /// position (see [`Self::damage_limb_hit`]).
    #[allow(clippy::too_many_arguments)]
    pub fn damage_limb(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
        limb: usize,
        templates: &[AttackAffliction],
        stun: f32,
        damage_multiplier: f32,
        attacker: Option<EntityId>,
        recalc: bool,
    ) -> AttackResult {
        self.damage_limb_hit(
            reg,
            rng,
            body,
            out,
            limb,
            templates,
            stun,
            damage_multiplier,
            attacker,
            recalc,
            &LimbHit::default(),
        )
    }

    /// `DamageLimb` for health (§5.5 steps 2–6): the legacy stun, limb
    /// damage (one unsynced draw per template, probability, damage
    /// modifiers of the limb with armour sectors and penetration,
    /// multipliers), the attack result (copies draw periodic timers),
    /// `ApplyDamage` and the last-damage record.
    #[allow(clippy::too_many_arguments)]
    pub fn damage_limb_hit(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
        limb: usize,
        templates: &[AttackAffliction],
        stun: f32,
        damage_multiplier: f32,
        attacker: Option<EntityId>,
        recalc: bool,
        hit: &LimbHit,
    ) -> AttackResult {
        self.set_stun(reg, stun, false, body, out);
        let rolled = self.roll_hit(reg, rng, body, limb, templates, damage_multiplier, hit);
        self.land_hit(reg, rng, body, out, limb, rolled, attacker, recalc, hit)
    }

    /// The second half of [`Self::damage_limb_hit`]: what is left of a
    /// rolled hit harms the character.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn land_hit(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
        limb: usize,
        rolled: RolledHit,
        attacker: Option<EntityId>,
        recalc: bool,
        hit: &LimbHit,
    ) -> AttackResult {
        let held = HeldHit {
            limb,
            rolled,
            attacker,
            recalc,
            hit: *hit,
        };
        if self.watched {
            let (result, _) = self.attack_result(reg, rng, held.rolled.clone(), attacker);
            self.held.push(held);
            return result;
        }
        self.harm(reg, rng, body, out, held, true)
    }

    /// The end of [`Self::land_hit`]; without `counts` mods have kept the health from harm.
    pub(crate) fn harm(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
        held: HeldHit,
        counts: bool,
    ) -> AttackResult {
        let (limb, attacker, hit) = (held.limb, held.attacker, held.hit);
        let (result, kept) = self.attack_result(reg, rng, held.rolled, attacker);
        if counts {
            self.apply_damage(reg, rng, body, out, limb, &kept, held.recalc);
        }
        if self.recent_attacks.len() >= RECENT_ATTACKS {
            self.recent_attacks.remove(0);
        }
        self.recent_attacks.push(RecentAttack {
            damage: result.damage,
            attacker,
        });
        self.note_hit(reg, &result, limb, None);
        // §5.5 step 6.
        if result.damage > 0.0 {
            let last = LastDamage {
                result: result.clone(),
                limb,
                time: body.time,
                attacker,
                source: hit.source,
            };
            out.effects
                .push(HealthEffect::Damaged(Box::new(last.clone())));
            self.last_damage = Some(last);
        }
        result
    }

    /// `DamageLimb` step 3 (§5.5): one unsynced draw per template and the
    /// limb's damage modifiers.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn roll_hit(
        &self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        limb: usize,
        templates: &[AttackAffliction],
        damage_multiplier: f32,
        hit: &LimbHit,
    ) -> RolledHit {
        let mods: &[std::sync::Arc<DamageModifier>] =
            body.modifiers.get(limb).map_or(&[], Vec::as_slice);
        // Step 2: the hit point mirrored through the limb centre, formed in
        // sim units from the f32 world offset; the sector test vector is
        // limb − mirrored point (it points towards the hit).
        let (dir, angle, w) = body.limbs.get(limb).map_or((1.0, 0.0, [0.0; 2]), |l| {
            let w = hit.point.map_or([0.0; 2], |q| {
                let v = [l.position[0] - q[0], l.position[1] - q[1]];
                let s = l.sim_position;
                let mirrored = [s[0] + v[0] / 100.0, s[1] + v[1] / 100.0];
                [s[0] - mirrored[0], s[1] - mirrored[1]]
            });
            (l.dir, l.angle, w)
        });
        let mut out = RolledHit::default();
        if self.watched {
            out.templates = templates.to_vec();
            out.multiplier = damage_multiplier;
        }
        for t in templates {
            let u = value(rng);
            let p = &reg.prefabs[t.prefab];
            // §5.5 step 3: scan the modifiers.
            let mut found = false;
            let mut blocked = false;
            let mut collected: Vec<&std::sync::Arc<DamageModifier>> = Vec::new();
            for m in mods {
                if !m.matches(&p.identifier, &p.affliction_type) {
                    continue;
                }
                found = true;
                if u > t.probability * m.probability_multiplier {
                    blocked = true;
                    continue;
                }
                if m.sector_hit(dir, angle, w) {
                    collected.push(m);
                }
            }
            if !found && u > t.probability {
                continue;
            }
            let mut k = if p.affected_by_attack_multipliers {
                damage_multiplier
            } else {
                1.0
            };
            if self.params.emp_vulnerability > 0.0 && p.is_type("emp") {
                k *= self.params.emp_vulnerability;
            }
            if (p.is_type("poison") || p.is_type("paralysis")) && !self.params.poison_immunity {
                k *= self.params.poison_vulnerability;
            }
            for m in &collected {
                k *= m.multiplier(hit.penetration);
            }
            if t.multiply_by_max_vitality {
                k *= self.max_vitality / 100.0;
            }
            out.modifiers.extend(collected.into_iter().cloned());
            let strength = if abyssal_content::afflictions::nearly_equal(k, 1.0) {
                t.strength
            } else {
                t.strength * k
            };
            let affliction = AttackAffliction {
                strength,
                ..t.clone()
            };
            out.afflictions.push((affliction, !blocked));
        }
        out
    }

    /// `DamageLimb` step 4 (§5.5): the attack result (its copies draw their
    /// periodic timers) and the kept afflictions.
    fn attack_result(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        rolled: RolledHit,
        attacker: Option<EntityId>,
    ) -> (AttackResult, Vec<AttackAffliction>) {
        let kept: Vec<AttackAffliction> = rolled
            .afflictions
            .into_iter()
            .filter(|(_, admitted)| *admitted)
            .map(|(a, _)| AttackAffliction {
                source: a.source.or(attacker),
                ..a
            })
            .collect();
        let mut result = AttackResult {
            applied_modifiers: rolled.modifiers,
            ..AttackResult::default()
        };
        for k in &kept {
            // The result holds fresh copies; they draw their periodic timers.
            let _copy = self.instance(reg, k.prefab, k.strength, k.source, rng);
            let p = &reg.prefabs[k.prefab];
            result.damage += p.nominal_decrease(k.strength);
            result.afflictions.push((k.prefab, k.strength));
        }
        (result, kept)
    }

    /// A cosmetic hit (`animation.md` §16.8, eating a dead body): only
    /// steps 3–4 of `DamageLimb` with multiplier 1 and no attacker. The
    /// health does not change; the result feeds the client's particles and
    /// blood decal.
    pub fn cosmetic_hit(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        limb: usize,
        templates: &[AttackAffliction],
        hit: &LimbHit,
    ) -> AttackResult {
        let rolled = self.roll_hit(reg, rng, body, limb, templates, 1.0, hit);
        let result = self.attack_result(reg, rng, rolled, None).0;
        self.note_hit(reg, &result, limb, hit.point);
        result
    }

    /// §5.5 step 4: what the client shows of a hit, and the blood decal
    /// (`decals.md` §7) of a positive bleeding damage on a character that
    /// bleeds.
    fn note_hit(
        &mut self,
        reg: &AfflictionPrefabs,
        result: &AttackResult,
        limb: usize,
        point: Option<[f32; 2]>,
    ) {
        let bleeds = |i: usize| reg.prefabs[i].class == AfflictionClass::Bleeding;
        let (damage, bleeding) = self.visible_harm(reg, result);
        let mut look = HitLook {
            limb,
            damage,
            bleeding,
            damage_factor: 1.0,
            bleeding_factor: 1.0,
            particle: None,
        };
        for m in &result.applied_modifiers {
            if m.matches_type("damage") {
                look.damage_factor *= m.damage_multiplier;
            } else if m.matches_type("bleeding") {
                look.bleeding_factor *= m.damage_multiplier;
            }
            if look.particle.is_none() && m.damage_multiplier > 0.0 && !m.damage_particle.is_empty()
            {
                look.particle = Some(m.damage_particle.clone());
            }
        }
        if look.damage > 0.0 || look.bleeding > 0.0 {
            if self.pending_hits.len() >= RECENT_ATTACKS {
                self.pending_hits.remove(0);
            }
            self.pending_hits.push(look);
        }
        if !self.params.does_bleed {
            return;
        }
        let bleeding: f32 = result
            .afflictions
            .iter()
            .filter(|&&(i, _)| bleeds(i))
            .map(|&(i, s)| {
                let p = &reg.prefabs[i];
                p.vitality_decrease(p.effect_at(s), s, self.max_vitality)
            })
            .sum();
        if bleeding > 0.0 {
            if self.pending_blood.len() >= RECENT_ATTACKS {
                self.pending_blood.remove(0);
            }
            self.pending_blood.push((limb, bleeding, point));
        }
    }

    /// Nominal vitality decrease of a hit's wounds and of its bleeding, as
    /// far as they show particles.
    fn visible_harm(&self, reg: &AfflictionPrefabs, result: &AttackResult) -> (f32, f32) {
        let nominal = |which: &dyn Fn(usize) -> bool| -> f32 {
            result
                .afflictions
                .iter()
                .filter(|&&(i, _)| reg.prefabs[i].damage_particles && which(i))
                .map(|&(i, s)| reg.prefabs[i].nominal_decrease(s))
                .sum()
        };
        let bleeding = if self.params.does_bleed {
            nominal(&|i| reg.prefabs[i].class == AfflictionClass::Bleeding)
        } else {
            0.0
        };
        (nominal(&|i| reg.prefabs[i].is_type("damage")), bleeding)
    }

    /// How a hit sounds (`world-audio.md` §8.5): the first of its damage
    /// modifiers with a sound of its own decides. `None` when nothing of it
    /// landed.
    pub(crate) fn heard(
        &self,
        reg: &AfflictionPrefabs,
        result: &AttackResult,
    ) -> Option<LimbSound> {
        if result.afflictions.is_empty() {
            return None;
        }
        let (damage, bleeding) = self.visible_harm(reg, result);
        let armour = result
            .applied_modifiers
            .iter()
            .find(|m| !m.damage_sound.is_empty())
            .map(|m| m.damage_sound.clone());
        Some(LimbSound {
            damage,
            bleeding,
            armour,
        })
    }

    /// Takes the bleeding hits noted since the last call.
    pub(crate) fn take_blood(&mut self) -> Vec<(usize, f32, Option<[f32; 2]>)> {
        std::mem::take(&mut self.pending_blood)
    }

    /// Takes the hits to show noted since the last call.
    pub(crate) fn take_hits(&mut self) -> Vec<HitLook> {
        std::mem::take(&mut self.pending_hits)
    }

    /// The result damage after resistances on a limb type (§5.5 step 6,
    /// the severance gate): Σ vitality decrease at strength × (1 − R)
    /// (M = 100).
    pub fn damage_after_resistances(
        &self,
        reg: &AfflictionPrefabs,
        result: &AttackResult,
        limb_type: Option<LimbType>,
    ) -> f32 {
        result
            .afflictions
            .iter()
            .map(|&(index, strength)| {
                let p = &reg.prefabs[index];
                let r = self.resistance(reg, p, limb_type);
                p.vitality_decrease(p.effect_at(strength), strength * (1.0 - r), 100.0)
            })
            .sum()
    }

    /// Clears the last damage source (an impact, `ragdoll.md` §8.3).
    pub fn clear_last_damage_source(&mut self) {
        if let Some(l) = self.last_damage.as_mut() {
            l.source = None;
        }
    }

    /// Drains the attack results recorded since the last call.
    pub fn take_recent_attacks(&mut self) -> Vec<RecentAttack> {
        std::mem::take(&mut self.recent_attacks)
    }

    /// `ApplyDamage(limb, result)` (§5.5 step 5).
    #[allow(clippy::too_many_arguments)]
    fn apply_damage(
        &mut self,
        reg: &AfflictionPrefabs,
        rng: &mut MtRandom,
        body: &BodyView,
        out: &mut HealthOut,
        limb: usize,
        afflictions: &[AttackAffliction],
        recalc: bool,
    ) {
        if self.unkillable || self.god_mode {
            return;
        }
        let Some(view) = body.limbs.get(limb) else {
            return;
        };
        let Some(health) = view.health_index else {
            tracing::error!(
                "{}: limb {limb} has a health index outside the limb healths",
                self.species
            );
            return;
        };
        let limb_type = view.limb_type;
        for a in afflictions {
            let p = &reg.prefabs[a.prefab];
            let slot = p.limb_specific.then_some(health);
            self.add(reg, rng, body, out, slot, Some(limb_type), a, true, recalc);
        }
    }

    // -----------------------------------------------------------------
    // Reductions, removal
    // -----------------------------------------------------------------

    /// `ReduceAffliction` (§7.5): `amount` spread over the afflictions whose
    /// identifier or type is `id` (all when `None`), optionally on one limb
    /// health, walking from the last; a consumed entry's surplus goes to the
    /// entries before it (with the original's restart when the first entry
    /// is consumed). Vitality is recalculated without the kill check.
    pub fn reduce(
        &mut self,
        reg: &AfflictionPrefabs,
        amount: f32,
        id: Option<&str>,
        limb_health: Option<usize>,
        out: &mut HealthOut,
    ) {
        let mut set: Vec<usize> = self
            .slots()
            .into_iter()
            .filter(|&s| {
                self.entry(s).is_some_and(|e| {
                    let p = &reg.prefabs[e.aff.prefab];
                    id.is_none_or(|id| p.matches(id))
                        && limb_health.is_none_or(|l| e.limb == Some(l))
                })
            })
            .collect();
        if set.is_empty() {
            return;
        }
        let mut r = amount / set.len() as f32;
        let mut i = set.len();
        while i > 0 {
            i -= 1;
            let slot = set[i];
            let s = self.entry(slot).map_or(0.0, |e| e.aff.strength);
            if s < r {
                self.set_strength(reg, slot, 0.0, out);
                set.remove(i);
                self.gone(reg, slot, out);
                let surplus = r - s;
                if i == 0 {
                    // Matches original behaviour: consuming the first entry
                    // restarts the walk over the remaining entries.
                    i = set.len();
                    if i == 0 {
                        break;
                    }
                }
                r += surplus / i as f32;
            } else {
                self.set_strength(reg, slot, s - r, out);
            }
        }
        self.calculate_vitality(reg);
    }

    /// The affliction in a slot has no strength left.
    pub(super) fn gone(&self, reg: &AfflictionPrefabs, slot: usize, out: &mut HealthOut) {
        let honour = { self.entry(slot) }
            .and_then(|e| crate::sim::feats::of_affliction(reg, e.aff.prefab, false));
        out.effects.extend(honour.map(HealthEffect::Achievement));
    }

    /// Removes every affliction of a type (a talent reset takes the
    /// `talentbuff` ones, `talents/01-experience.md` §6.2).
    pub fn remove_type(&mut self, reg: &AfflictionPrefabs, kind: &str, out: &mut HealthOut) {
        for slot in self.slots() {
            let hit = self
                .entry(slot)
                .is_some_and(|e| reg.prefabs[e.aff.prefab].is_type(kind));
            if hit {
                self.set_strength(reg, slot, 0.0, out);
                if !self.is_irremovable(slot) {
                    self.remove_slot(slot);
                }
            }
        }
        self.calculate_vitality(reg);
    }

    /// Removes every affliction (§11.5): irremovable ones set to 0, the
    /// others set to 0 and removed; vitality recalculated without kill.
    pub fn remove_all(&mut self, reg: &AfflictionPrefabs, out: &mut HealthOut) {
        for slot in self.slots() {
            self.set_strength(reg, slot, 0.0, out);
            if !self.is_irremovable(slot) {
                self.remove_slot(slot);
            }
        }
        self.calculate_vitality(reg);
    }

    /// Removes negative afflictions (§11.5): not buffs and not genetic
    /// material types; irremovable ones are zeroed.
    pub fn remove_negative(&mut self, reg: &AfflictionPrefabs, out: &mut HealthOut) {
        for slot in self.slots() {
            let Some(e) = self.entry(slot) else { continue };
            let p = &reg.prefabs[e.aff.prefab];
            if self.is_irremovable(slot) {
                self.set_strength(reg, slot, 0.0, out);
            } else if !p.is_buff
                && !p.is_type("geneticmaterialbuff")
                && !p.is_type("geneticmaterialdebuff")
            {
                self.set_strength(reg, slot, 0.0, out);
                self.remove_slot(slot);
            }
        }
        self.calculate_vitality(reg);
    }

    /// `Revive` (§11.4), health part.
    pub fn revive(
        &mut self,
        reg: &AfflictionPrefabs,
        remove_injuries: bool,
        body: &BodyView,
        out: &mut HealthOut,
    ) {
        if remove_injuries {
            self.remove_all(reg, out);
        }
        self.dead = false;
        self.cause_of_death = None;
        self.set_oxygen(reg, 100.0, body.in_water);
        self.calculate_vitality(reg);
    }

    pub(crate) fn remove_queued(&mut self, slots: &[usize]) {
        for &s in slots {
            self.remove_slot(s);
        }
    }
}
