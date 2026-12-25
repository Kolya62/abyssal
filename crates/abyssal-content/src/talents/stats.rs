// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The names of stats, ability flags and item stats, and the permanent stat
//! values of a character.
//! Rules: docs/specs/talents/05-stats-and-effects.md §2–§5.

use std::sync::LazyLock;

use crate::status_effects::nearly_equal;

macro_rules! named {
    ($(#[$meta:meta])* $name:ident { $($(#[$vm:meta])* $v:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u8)]
        #[allow(missing_docs)]
        pub enum $name { $($(#[$vm])* $v),* }

        impl $name {
            /// Every value in the order of its number.
            pub const ALL: &'static [Self] = &[$(Self::$v),*];

            /// The name as the data and the saves write it.
            pub fn name(self) -> &'static str {
                match self { $(Self::$v => stringify!($v)),* }
            }

            /// The value of a name (letter case ignored).
            pub fn parse(name: &str) -> Option<Self> {
                let name = name.trim();
                Self::ALL.iter().copied().find(|v| v.name().eq_ignore_ascii_case(name))
            }
        }
    };
}

named! {
    /// A stat type (§3). The numbers are those the network sends.
    StatType {
        None, ElectricalSkillBonus, HelmSkillBonus, MechanicalSkillBonus, MedicalSkillBonus,
        WeaponsSkillBonus, HelmSkillOverride, MedicalSkillOverride, WeaponsSkillOverride,
        ElectricalSkillOverride, MechanicalSkillOverride, MaximumHealthMultiplier, MovementSpeed,
        WalkingSpeed, SwimmingSpeed, PropulsionSpeed, BuffDurationMultiplier,
        DebuffDurationMultiplier, MedicalItemEffectivenessMultiplier, FlowResistance,
        AttackMultiplier, TeamAttackMultiplier, RangedAttackSpeed, RangedAttackMultiplier,
        TurretAttackSpeed, TurretPowerCostReduction, TurretChargeSpeed, MeleeAttackSpeed,
        MeleeAttackMultiplier, RangedSpreadReduction, RepairSpeed, MechanicalRepairSpeed,
        ElectricalRepairSpeed, DeconstructorSpeedMultiplier, RepairToolStructureRepairMultiplier,
        RepairToolStructureDamageMultiplier, RepairToolDeattachTimeMultiplier,
        MaxRepairConditionMultiplierMechanical, MaxRepairConditionMultiplierElectrical,
        IncreaseFabricationQuality, GeneticMaterialRefineBonus,
        GeneticMaterialTaintedProbabilityReductionOnCombine, SkillGainSpeed, ExtraLevelGain,
        HelmSkillGainSpeed, WeaponsSkillGainSpeed, MedicalSkillGainSpeed,
        ElectricalSkillGainSpeed, MechanicalSkillGainSpeed, MedicalItemApplyingMultiplier,
        BuffItemApplyingMultiplier, PoisonMultiplier, TinkeringDuration, TinkeringStrength,
        TinkeringDamage, ReputationGainMultiplier, ReputationLossMultiplier,
        MissionMoneyGainMultiplier, ExperienceGainMultiplier, MissionExperienceGainMultiplier,
        ExtraMissionCount, ExtraSpecialSalesCount, StoreSellMultiplier,
        StoreBuyMultiplierAffiliated, StoreBuyMultiplier, ShipyardBuyMultiplierAffiliated,
        ShipyardBuyMultiplier, MaxAttachableCount, ExplosionRadiusMultiplier,
        ExplosionDamageMultiplier, FabricationSpeed, BallastFloraDamageMultiplier,
        HoldBreathMultiplier, Apprenticeship, CPRBoost, LockedTalents, HireCostMultiplier,
        InventoryExtraStackSize, SoundRangeMultiplier, SightRangeMultiplier,
        DualWieldingPenaltyReduction, NaturalMeleeAttackMultiplier, NaturalRangedAttackMultiplier,
        AimWobble,
    }
}

named! {
    /// An ability flag (§4.1), in the order of its bit.
    AbilityFlag {
        MustWalk, ImmuneToPressure, IgnoredByEnemyAI, MoveNormallyWhileDragging, CanTinker,
        CanTinkerFabricatorsAndDeconstructors, TinkeringPowersDevices, GainSkillPastMaximum,
        RetainExperienceForNewCharacter, AllowSecondOrderedTarget, AlwaysStayConscious,
        CanNotDieToAfflictions,
    }
}

named! {
    /// A stat of one item (§5.1).
    ItemStat {
        None, DetoriationSpeed, BatteryCapacity, EngineSpeed, EngineMaxSpeed, PumpSpeed,
        ReactorMaxOutput, ReactorFuelConsumption, DeconstructorSpeed, FabricationSpeed,
        ExtraStackSize,
    }
}

fn lower(names: impl Iterator<Item = &'static str>) -> Vec<String> {
    names.map(str::to_ascii_lowercase).collect()
}

impl StatType {
    /// The lower-case name, as afflictions and wearables key their stats.
    pub fn key(self) -> &'static str {
        static KEYS: LazyLock<Vec<String>> =
            LazyLock::new(|| lower(StatType::ALL.iter().map(|s| s.name())));
        &KEYS[self as usize]
    }

    /// Parses a name of the talent data: it may use the old name of
    /// `BuffItemApplyingMultiplier`.
    pub fn parse_talent(name: &str) -> Option<Self> {
        // Matches original behaviour: the renamed medical stat.
        if name
            .trim()
            .eq_ignore_ascii_case("MedicalItemDurationMultiplier")
        {
            return Some(Self::BuffItemApplyingMultiplier);
        }
        Self::parse(name)
    }
}

impl AbilityFlag {
    /// The lower-case name, as afflictions key their flags.
    pub fn key(self) -> &'static str {
        static KEYS: LazyLock<Vec<String>> =
            LazyLock::new(|| lower(AbilityFlag::ALL.iter().map(|s| s.name())));
        &KEYS[self as usize]
    }
}

impl ItemStat {
    /// Parses a name of the talent data (`PumpMaxFlow` is the old name of
    /// `PumpSpeed`).
    pub fn parse_talent(name: &str) -> Option<Self> {
        if name.trim().eq_ignore_ascii_case("PumpMaxFlow") {
            return Some(Self::PumpSpeed);
        }
        Self::parse(name)
    }
}

/// Whether two stat identifiers belong together (§2.2): equal, or one
/// continues the other after a `~`. Letter case is ignored.
pub fn stat_identifiers_match(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let (short, long) = (short.as_bytes(), long.as_bytes());
    long[..short.len()].eq_ignore_ascii_case(short)
        && long.get(short.len()).is_none_or(|c| *c == b'~')
}

/// The identifier that stands for every target of a stat.
pub const ALL_TARGETS: &str = "all";

/// One permanent stat value (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct SavedStat {
    /// Identifier as first written.
    pub identifier: String,
    /// Value.
    pub value: f32,
    /// Lost when the character respawns in multiplayer.
    pub remove_on_death: bool,
}

/// The permanent stat values of a character (§2). Types keep the order they
/// were first used in, the values of a type too.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedStats(Vec<(StatType, Vec<SavedStat>)>);

/// How [`SavedStats::change`] writes a value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatChange {
    /// The amount.
    pub value: f32,
    /// See [`SavedStat::remove_on_death`] (new entries only).
    pub remove_on_death: bool,
    /// The most a sum may reach.
    pub max: f32,
    /// Replace the value instead of adding to it.
    pub set: bool,
}

impl StatChange {
    /// Adds `value` without a limit; it survives death.
    pub fn add(value: f32) -> Self {
        Self {
            value,
            remove_on_death: false,
            max: f32::MAX,
            set: false,
        }
    }
}

impl SavedStats {
    /// Every value in save order.
    pub fn iter(&self) -> impl Iterator<Item = (StatType, &SavedStat)> {
        self.0.iter().flat_map(|(t, l)| l.iter().map(|s| (*t, s)))
    }

    fn of(&self, stat: StatType) -> &[SavedStat] {
        self.0
            .iter()
            .find(|(t, _)| *t == stat)
            .map_or(&[], |(_, l)| l.as_slice())
    }

    /// The sum of a type over every identifier.
    pub fn total(&self, stat: StatType) -> f32 {
        self.of(stat).iter().map(|s| s.value).sum()
    }

    /// The sum of a type over the identifiers that match (§2.2).
    pub fn matching(&self, stat: StatType, identifier: &str) -> f32 {
        self.of(stat)
            .iter()
            .filter(|s| stat_identifiers_match(&s.identifier, identifier))
            .map(|s| s.value)
            .sum()
    }

    /// The sum for one identifier and for all targets.
    pub fn with_all(&self, stat: StatType, identifier: &str) -> f32 {
        self.matching(stat, ALL_TARGETS) + self.matching(stat, identifier)
    }

    /// Changes a value (§2.3). Returns whether it is another one now.
    pub fn change(&mut self, stat: StatType, identifier: &str, c: StatChange) -> bool {
        let list = match self.0.iter().position(|(t, _)| *t == stat) {
            Some(i) => &mut self.0[i].1,
            None => {
                self.0.push((stat, Vec::new()));
                let last = self.0.len() - 1;
                &mut self.0[last].1
            }
        };
        match list
            .iter_mut()
            .find(|s| s.identifier.eq_ignore_ascii_case(identifier))
        {
            Some(s) => {
                let old = s.value;
                s.value = if c.set {
                    c.value
                } else {
                    (old + c.value).min(c.max)
                };
                !nearly_equal(old, s.value)
            }
            None => {
                list.push(SavedStat {
                    identifier: identifier.to_owned(),
                    value: c.value.min(c.max),
                    remove_on_death: c.remove_on_death,
                });
                true
            }
        }
    }

    /// Sets every value of an identifier to 0 (§2.5); what stands before a
    /// `*` matches the start of an identifier. Returns whether any changed.
    pub fn reset(&mut self, identifier: &str) -> bool {
        let start = identifier.split_once('*').map(|(s, _)| s);
        let hit = |id: &str| {
            id.eq_ignore_ascii_case(identifier)
                || start.is_some_and(|s| {
                    id.len() >= s.len()
                        && id.as_bytes()[..s.len()].eq_ignore_ascii_case(s.as_bytes())
                })
        };
        let mut changed = false;
        for s in self.0.iter_mut().flat_map(|(_, l)| l) {
            if hit(&s.identifier) && !nearly_equal(s.value, 0.0) {
                s.value = 0.0;
                changed = true;
            }
        }
        changed
    }

    /// Gives every value with the identifier `old` the identifier `new` (a
    /// talent migration, `02-trees-and-unlocking.md` §1).
    pub fn rename(&mut self, old: &str, new: &str) {
        for s in self.0.iter_mut().flat_map(|(_, l)| l) {
            if s.identifier.eq_ignore_ascii_case(old) {
                new.clone_into(&mut s.identifier);
            }
        }
    }

    /// The types that have been used, with their values.
    pub fn kinds(&self) -> impl Iterator<Item = (StatType, &[SavedStat])> {
        self.0.iter().map(|(t, l)| (*t, l.as_slice()))
    }

    /// Makes these the values of a type.
    pub fn replace(&mut self, stat: StatType, values: Vec<SavedStat>) {
        match self.0.iter_mut().find(|(t, _)| *t == stat) {
            Some((_, l)) => *l = values,
            None => self.0.push((stat, values)),
        }
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_numbers() {
        assert_eq!(StatType::ALL.len(), 84);
        assert_eq!(StatType::AimWobble as u8, 83);
        assert_eq!(StatType::LockedTalents as u8, 75);
        assert_eq!(StatType::MovementSpeed.key(), "movementspeed");
        assert_eq!(
            StatType::parse_talent("medicalitemdurationmultiplier"),
            Some(StatType::BuffItemApplyingMultiplier)
        );
        assert_eq!(StatType::parse("nonsense"), None);
        assert_eq!(1u32 << AbilityFlag::CanNotDieToAfflictions as u8, 0x800);
        assert_eq!(
            ItemStat::parse_talent("pumpmaxflow"),
            Some(ItemStat::PumpSpeed)
        );
    }

    #[test]
    fn identifiers_match_up_to_a_tilde() {
        let yes = [
            ("all~networking", "all"),
            ("ALL", "all"),
            ("tool", "Tool~x"),
        ];
        assert!(yes.iter().all(|(a, b)| stat_identifiers_match(a, b)));
        let no = [("all", "allx"), ("weapon", "weapons"), ("a~b", "a~c")];
        assert!(!no.iter().any(|(a, b)| stat_identifiers_match(a, b)));
    }

    #[test]
    fn changing_and_resetting() {
        let t = StatType::None;
        let mut s = SavedStats::default();
        let add = StatChange {
            max: 5.0,
            remove_on_death: true,
            ..StatChange::add(3.0)
        };
        assert!(s.change(t, "Kills", add) && s.change(t, "kills", add));
        assert_eq!(s.matching(t, "kills"), 5.0);
        // At the limit nothing changes; setting ignores the limit; the flag
        // stays as it was first written.
        assert!(!s.change(t, "kills", add));
        let set = StatChange {
            set: true,
            remove_on_death: false,
            value: 9.0,
            max: 5.0,
        };
        assert!(s.change(t, "kills", set));
        assert_eq!(s.total(t), 9.0);
        assert!(s.iter().all(|(_, e)| e.remove_on_death));
        s.change(StatType::MovementSpeed, "quest_a", StatChange::add(1.0));
        s.change(t, "quest_b", StatChange::add(1.0));
        assert!(s.reset("QUEST_*") && !s.reset("quest_*"));
        let order: Vec<_> = s.iter().map(|(t, e)| (t, e.value)).collect();
        assert_eq!(order, [(t, 9.0), (t, 0.0), (StatType::MovementSpeed, 0.0)]);
        s.clear();
        assert_eq!(s.iter().count(), 0);
    }
}
