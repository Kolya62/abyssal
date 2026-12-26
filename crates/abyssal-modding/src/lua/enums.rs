// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The enumerations scripts name.

/// An enumeration of the original: its values by name.
#[derive(Debug)]
pub struct Enumeration {
    /// The type with its namespace.
    pub name: &'static str,
    /// Names and numbers.
    pub values: &'static [(&'static str, i32)],
    /// Values can be put together (`Head|InnerClothes`).
    pub flags: bool,
}

impl PartialEq for Enumeration {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Enumeration {
    /// The number of a name.
    pub fn value(&self, name: &str) -> Option<i32> {
        { self.values.iter() }
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| *v)
    }

    /// The name of a number; several names for values put together, else the number.
    pub fn text(&self, value: i32) -> String {
        if let Some((name, _)) = self.values.iter().find(|(_, v)| *v == value) {
            return (*name).to_owned();
        }
        let parts: Vec<_> = { self.values.iter() }
            .filter(|(_, v)| self.flags && *v != 0 && value & v == *v)
            .map(|(name, _)| *name)
            .collect();
        if parts.is_empty() {
            value.to_string()
        } else {
            parts.join(", ")
        }
    }
}

macro_rules! enumeration {
    ($(#[$doc:meta])* $id:ident = $name:literal, $flags:literal: $($value:ident = $number:expr),* $(,)?) => {
        $(#[$doc])*
        pub static $id: Enumeration = Enumeration {
            name: $name,
            values: &[$((stringify!($value), $number)),*],
            flags: $flags,
        };
    };
}

enumeration! {
    /// The limbs of a body.
    LIMB_TYPE = "Barotrauma.LimbType", false:
    None = 0, LeftHand = 1, RightHand = 2, LeftArm = 3, RightArm = 4, LeftForearm = 5,
    RightForearm = 6, LeftLeg = 7, RightLeg = 8, LeftFoot = 9, RightFoot = 10, Head = 11,
    Torso = 12, Tail = 13, Legs = 14, RightThigh = 15, LeftThigh = 16, Waist = 17, Jaw = 18,
}

enumeration! {
    /// The slots of a character's inventory.
    SLOT_TYPE = "Barotrauma.InvSlotType", true:
    None = 0, Any = 1, RightHand = 2, LeftHand = 4, Head = 8, InnerClothes = 16,
    OuterClothes = 32, Headset = 64, Card = 128, Bag = 256, HealthInterface = 512,
    RightHandProsthetic = 1024, LeftHandProsthetic = 2048, RightLegProsthetic = 4096,
    LeftLegProsthetic = 8192,
}

enumeration! {
    /// The teams.
    TEAM = "Barotrauma.CharacterTeamType", false:
    None = 0, Team1 = 1, Team2 = 2, FriendlyNPC = 3,
}

enumeration! {
    /// Whether a sonar sends pings.
    SONAR_MODE = "Barotrauma.Items.Components.Sonar+Mode", false:
    Active = 0, Passive = 1,
}

enumeration! {
    /// When a patch is called.
    HOOK_TYPE = "Barotrauma.LuaCsHook+HookMethodType", false:
    Before = 0, After = 1,
}

/// All of them.
pub static ALL: [&Enumeration; 5] = [&LIMB_TYPE, &SLOT_TYPE, &TEAM, &SONAR_MODE, &HOOK_TYPE];
