// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Action types and target types of status effects.
//! Rules: `docs/specs/status-effects.md` §3.1 (action types), §4.0 (target
//! types).

/// When an effect runs (`type` attribute). `OnDeath` is an alias of
/// [`ActionType::OnBroken`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)] // The names are the data format's.
pub enum ActionType {
    Always = 0,
    OnPicked = 1,
    OnUse = 2,
    OnSecondaryUse = 3,
    OnWearing = 4,
    OnContaining = 5,
    OnContained = 6,
    OnNotContained = 7,
    OnActive = 8,
    OnFailure = 9,
    OnBroken = 10,
    OnFire = 11,
    InWater = 12,
    NotInWater = 13,
    OnImpact = 14,
    OnEating = 15,
    OnDamaged = 16,
    OnSevered = 17,
    OnProduceSpawned = 18,
    OnOpen = 19,
    OnClose = 20,
    OnSpawn = 21,
    OnSuccess = 22,
    OnAbility = 23,
    OnInserted = 24,
    OnRemoved = 25,
    OnDeconstructing = 26,
    OnDeconstructed = 27,
    Undefined = 28,
    OnEquippedAsProsthetic = 29,
    OnTreatment = 30,
    OnLatched = 31,
}

impl ActionType {
    /// Every name of the enum, aliases included, with its value. The
    /// network writes the type as a ranged integer over
    /// `0 ..= NAMES.len() - 1` (§3.1, §14.1).
    pub const NAMES: [(&'static str, ActionType); 33] = [
        ("Always", Self::Always),
        ("OnPicked", Self::OnPicked),
        ("OnUse", Self::OnUse),
        ("OnSecondaryUse", Self::OnSecondaryUse),
        ("OnWearing", Self::OnWearing),
        ("OnContaining", Self::OnContaining),
        ("OnContained", Self::OnContained),
        ("OnNotContained", Self::OnNotContained),
        ("OnActive", Self::OnActive),
        ("OnFailure", Self::OnFailure),
        ("OnBroken", Self::OnBroken),
        ("OnDeath", Self::OnBroken),
        ("OnFire", Self::OnFire),
        ("InWater", Self::InWater),
        ("NotInWater", Self::NotInWater),
        ("OnImpact", Self::OnImpact),
        ("OnEating", Self::OnEating),
        ("OnDamaged", Self::OnDamaged),
        ("OnSevered", Self::OnSevered),
        ("OnProduceSpawned", Self::OnProduceSpawned),
        ("OnOpen", Self::OnOpen),
        ("OnClose", Self::OnClose),
        ("OnSpawn", Self::OnSpawn),
        ("OnSuccess", Self::OnSuccess),
        ("OnAbility", Self::OnAbility),
        ("OnInserted", Self::OnInserted),
        ("OnRemoved", Self::OnRemoved),
        ("OnDeconstructing", Self::OnDeconstructing),
        ("OnDeconstructed", Self::OnDeconstructed),
        ("Undefined", Self::Undefined),
        ("OnEquippedAsProsthetic", Self::OnEquippedAsProsthetic),
        ("OnTreatment", Self::OnTreatment),
        ("OnLatched", Self::OnLatched),
    ];

    /// Maximum value of the network field (`NAMES.len() − 1`, 6 bits).
    pub const NETWORK_MAX: u32 = Self::NAMES.len() as u32 - 1;

    /// Parses a name ignoring case and surrounding white space, or a
    /// number that is a declared value (enum parsing accepts both).
    pub fn parse(value: &str) -> Option<Self> {
        let v = value.trim();
        if let Some((_, t)) = Self::NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(v)) {
            return Some(*t);
        }
        let n: i64 = v.parse().ok()?;
        Self::from_value(u8::try_from(n).ok()?)
    }

    /// The type with numeric value `v`.
    pub fn from_value(v: u8) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(_, t)| *t as u8 == v)
            .map(|(_, t)| *t)
    }

    /// Bit of this type in a [`ActionMask`].
    pub const fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

/// A set of action types (one bit per value).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct ActionMask(pub u32);

impl ActionMask {
    /// Adds a type.
    pub fn insert(&mut self, t: ActionType) {
        self.0 |= t.bit();
    }

    /// Whether the set holds `t`.
    pub const fn contains(self, t: ActionType) -> bool {
        self.0 & t.bit() != 0
    }
}

/// Target type flags of an effect (`target` attribute, §4.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct TargetFlags(pub u32);

#[allow(missing_docs)] // The names are the data format's.
impl TargetFlags {
    pub const NONE: Self = Self(0);
    pub const THIS: Self = Self(1);
    pub const PARENT: Self = Self(2);
    pub const CHARACTER: Self = Self(4);
    pub const CONTAINED: Self = Self(8);
    pub const NEARBY_CHARACTERS: Self = Self(16);
    pub const NEARBY_ITEMS: Self = Self(32);
    pub const USE_TARGET: Self = Self(64);
    pub const HULL: Self = Self(128);
    pub const LIMB: Self = Self(256);
    pub const ALL_LIMBS: Self = Self(512);
    pub const LAST_LIMB: Self = Self(1024);
    pub const LINKED_ENTITIES: Self = Self(2048);
    pub const LINKED_ITEM_COMPONENT: Self = Self(4096);
    pub const PARENT_LINKED_ITEM_COMPONENT: Self = Self(8192);
    pub const UNDEFINED: Self = Self(16384);

    /// Names and flags of the data format.
    pub const NAMES: [(&'static str, Self); 15] = [
        ("This", Self::THIS),
        ("Parent", Self::PARENT),
        ("Character", Self::CHARACTER),
        ("Contained", Self::CONTAINED),
        ("NearbyCharacters", Self::NEARBY_CHARACTERS),
        ("NearbyItems", Self::NEARBY_ITEMS),
        ("UseTarget", Self::USE_TARGET),
        ("Hull", Self::HULL),
        ("Limb", Self::LIMB),
        ("AllLimbs", Self::ALL_LIMBS),
        ("LastLimb", Self::LAST_LIMB),
        ("LinkedEntities", Self::LINKED_ENTITIES),
        ("LinkedItemComponent", Self::LINKED_ITEM_COMPONENT),
        (
            "ParentLinkedItemComponent",
            Self::PARENT_LINKED_ITEM_COMPONENT,
        ),
        ("Undefined", Self::UNDEFINED),
    ];

    /// Parses one name ignoring case.
    pub fn parse_one(name: &str) -> Option<Self> {
        let n = name.trim();
        Self::NAMES
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(n))
            .map(|(_, f)| *f)
    }

    /// Whether any flag of `other` is set.
    pub const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Whether no flag is set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The union.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Either Nearby flag.
    pub const fn nearby(self) -> bool {
        self.any(Self::NEARBY_CHARACTERS.with(Self::NEARBY_ITEMS))
    }

    /// Any of the three linked flags.
    pub const fn linked(self) -> bool {
        self.any(
            Self::LINKED_ENTITIES
                .with(Self::LINKED_ITEM_COMPONENT)
                .with(Self::PARENT_LINKED_ITEM_COMPONENT),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ondeath_is_onbroken_and_the_wire_range_counts_aliases() {
        assert_eq!(ActionType::parse("ondeath"), Some(ActionType::OnBroken));
        assert_eq!(ActionType::parse(" OnBroken "), Some(ActionType::OnBroken));
        assert_eq!(ActionType::parse("onuse"), Some(ActionType::OnUse));
        assert_eq!(ActionType::parse("8"), Some(ActionType::OnActive));
        assert_eq!(ActionType::parse("OnSomething"), None);
        assert_eq!(ActionType::NETWORK_MAX, 32);
        assert_eq!(ActionType::OnLatched as u8, 31);
    }

    #[test]
    fn target_names() {
        assert_eq!(
            TargetFlags::parse_one("nearbycharacters"),
            Some(TargetFlags::NEARBY_CHARACTERS)
        );
        assert!(TargetFlags::parse_one("Self").is_none());
        let f = TargetFlags::THIS.with(TargetFlags::NEARBY_ITEMS);
        assert!(f.nearby() && f.any(TargetFlags::THIS) && !f.linked());
    }
}
