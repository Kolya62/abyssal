// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Weapon data of item prefabs: attacks, explosions, holdables, ranged and
//! melee weapons, throwables, projectiles, turrets and turret ammunition.
//!
//! Rules: `docs/specs/attacks-and-explosions.md` §2 (attack data), §7
//! (explosion data); `docs/specs/handheld-weapons.md` §2 (holdable parts),
//! §3.1 (ranged), §4.1 (melee), §5.1 (throwables);
//! `docs/specs/projectiles.md` §2–§3; `docs/specs/turrets.md` §2.
//!
//! Every getter follows the lenient attribute rules (`xml-reading.md` §4):
//! a missing or unparsable value is the default. Content errors the
//! original reports (legacy damage attributes, afflictions without an
//! identifier, items with a projectile but no body) are collected in
//! [`WeaponDefs::errors`]; parsing never fails. Affliction identifiers are
//! checked against the affliction registry by the simulation (the registry
//! is not known here).

use abyssal_xml::Element;
use abyssal_xml::values::identifier_list;

use super::attrs::{bool_or, color_or, f32_or, i32_or, str_or, vec2_or};
use super::item::ItemPrefab;

/// One `<Affliction>` template of an attack (`afflictions.md` §10).
#[derive(Debug, Clone, PartialEq)]
pub struct AttackAfflictionDef {
    /// Identifier (lower-case); empty when only a legacy `name` was given.
    pub identifier: String,
    /// Legacy `name` (lower-case), looked up by name when set.
    pub legacy_name: Option<String>,
    /// `strength` (legacy `amount` when absent), as written.
    pub strength: f32,
    /// `probability` (1).
    pub probability: f32,
    /// `dividebylimbcount` (true in attacks).
    pub divide_by_limb_count: bool,
    /// `multiplybymaxvitality` (false).
    pub multiply_by_max_vitality: bool,
}

/// An `<Attack>` (also the attack part of an `<Explosion>`), §2.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackDef {
    /// `StructureDamage`.
    pub structure_damage: f32,
    /// `LevelWallDamage` (absent: the structure damage).
    pub level_wall_damage: Option<f32>,
    /// `ItemDamage`.
    pub item_damage: f32,
    /// `Penetration`.
    pub penetration: f32,
    /// `DamageRange` (px; 0 = filled in by projectiles and melee weapons).
    pub damage_range: f32,
    /// `Range` (px).
    pub range: f32,
    /// `Duration` (0.25 s).
    pub duration: f32,
    /// `SeverLimbsProbability`.
    pub sever_limbs_probability: f32,
    /// `TargetImpulse`.
    pub target_impulse: f32,
    /// `TargetForce` (treated as part of the impulse, §6.1).
    pub target_force: f32,
    /// `TargetImpulseWorld`.
    pub target_impulse_world: [f32; 2],
    /// `TargetForceWorld`.
    pub target_force_world: [f32; 2],
    /// Legacy `Stun` seconds.
    pub stun: f32,
    /// `OnlyHumans`.
    pub only_humans: bool,
    /// `CreateWallDamageProjectiles`.
    pub create_wall_damage_projectiles: bool,
    /// `EmitStructureDamageParticles` (true).
    pub emit_structure_damage_particles: bool,
    /// `StructureSoundType` (client).
    pub structure_sound_type: String,
    /// Affliction templates in document order.
    pub afflictions: Vec<AttackAfflictionDef>,
    /// `<StatusEffect>` children (compiled by the simulation).
    pub status_effects: Vec<Element>,
    /// `<Conditional>` children (melee weapons check them).
    pub conditionals: Vec<Element>,
}

impl AttackDef {
    /// Parses an attack element; content errors go to `errors`.
    pub fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        for legacy in ["damage", "bluntdamage", "burndamage", "bleedingdamage"] {
            if el.attr(legacy).is_some() {
                errors.push(format!(
                    "attack: legacy attribute \"{legacy}\" is not supported (use afflictions)"
                ));
            }
        }
        let afflictions = el
            .children_named("affliction")
            .filter_map(|a| {
                let identifier = str_or(a, "identifier").trim().to_lowercase();
                let legacy_name = a.attr("name").map(|n| n.trim().to_lowercase());
                if legacy_name.is_some() {
                    errors.push(format!(
                        "attack: affliction defined by name \"{}\" (use identifiers)",
                        legacy_name.as_deref().unwrap_or_default()
                    ));
                }
                if identifier.is_empty() && legacy_name.is_none() {
                    errors.push("attack: affliction without an identifier".to_owned());
                    return None;
                }
                let strength = match a.attr("strength") {
                    Some(_) => f32_or(a, "strength", 0.0),
                    None => f32_or(a, "amount", 0.0),
                };
                Some(AttackAfflictionDef {
                    identifier,
                    legacy_name,
                    strength,
                    probability: f32_or(a, "probability", 1.0),
                    divide_by_limb_count: bool_or(a, "dividebylimbcount", true),
                    multiply_by_max_vitality: bool_or(a, "multiplybymaxvitality", false),
                })
            })
            .collect();
        Self {
            structure_damage: f32_or(el, "structuredamage", 0.0),
            level_wall_damage: el
                .attr("levelwalldamage")
                .map(|_| f32_or(el, "levelwalldamage", 0.0)),
            item_damage: f32_or(el, "itemdamage", 0.0),
            penetration: f32_or(el, "penetration", 0.0),
            damage_range: f32_or(el, "damagerange", 0.0),
            range: f32_or(el, "range", 0.0),
            duration: f32_or(el, "duration", 0.25),
            sever_limbs_probability: f32_or(el, "severlimbsprobability", 0.0),
            target_impulse: f32_or(el, "targetimpulse", 0.0),
            target_force: f32_or(el, "targetforce", 0.0),
            target_impulse_world: vec2_or(el, "targetimpulseworld", [0.0; 2]),
            target_force_world: vec2_or(el, "targetforceworld", [0.0; 2]),
            stun: f32_or(el, "stun", 0.0),
            only_humans: bool_or(el, "onlyhumans", false),
            create_wall_damage_projectiles: bool_or(el, "createwalldamageprojectiles", false),
            emit_structure_damage_particles: bool_or(el, "emitstructuredamageparticles", true),
            structure_sound_type: str_or(el, "structuresoundtype").to_owned(),
            afflictions,
            status_effects: el.children_named("statuseffect").cloned().collect(),
            conditionals: el.children_named("conditional").cloned().collect(),
        }
    }

    /// Level wall damage: the attribute, else the structure damage (§2).
    pub fn level_wall_damage(&self) -> f32 {
        self.level_wall_damage.unwrap_or(self.structure_damage)
    }

    /// The attack has anything to apply to characters (afflictions or the
    /// legacy stun).
    pub fn hits_characters(&self) -> bool {
        !self.afflictions.is_empty() || self.stun > 0.0
    }
}

/// An `<Explosion>` (§7): an attack with an area and client effects.
#[derive(Debug, Clone, PartialEq)]
pub struct ExplosionDef {
    /// The attack part (attributes and children on the same element).
    pub attack: AttackDef,
    /// `force`.
    pub force: f32,
    /// `showeffects` (default true; legacy `abilityexplosion` inverts it).
    pub show_effects: bool,
    /// `sparks`.
    pub sparks: bool,
    /// `shockwave`.
    pub shockwave: bool,
    /// `flames`.
    pub flames: bool,
    /// `underwaterbubble`.
    pub underwater_bubble: bool,
    /// `smoke`.
    pub smoke: bool,
    /// `debris` (false).
    pub debris: bool,
    /// `flash`.
    pub flash: bool,
    /// `flashduration` (0.05 s).
    pub flash_duration: f32,
    /// `flashrange` (absent: 2 × range).
    pub flash_range: Option<f32>,
    /// `flashcolor` (light yellow).
    pub flash_color: [u8; 4],
    /// `playtinnitus`.
    pub play_tinnitus: bool,
    /// `applyfireeffects` (default: flames and show effects).
    pub apply_fire_effects: bool,
    /// `ignorefireeffectsfortags` (lower-case).
    pub ignore_fire_effects_for_tags: Vec<String>,
    /// `ignorecover`.
    pub ignore_cover: bool,
    /// `onlyinside`.
    pub only_inside: bool,
    /// `onlyoutside`.
    pub only_outside: bool,
    /// `ignoreuser`.
    pub ignore_user: bool,
    /// `DistanceFalloff` (true).
    pub distance_falloff: bool,
    /// `PlayDamageSounds`.
    pub play_damage_sounds: bool,
    /// `empstrength`.
    pub emp_strength: f32,
    /// `ballastfloradamage`.
    pub ballast_flora_damage: f32,
    /// `itemrepairstrength`.
    pub item_repair_strength: f32,
    /// `decal`.
    pub decal: String,
    /// `decalsize` (1).
    pub decal_size: f32,
    /// `camerashake` (show effects ? 0.1 × range : 0).
    pub camera_shake: f32,
    /// `camerashakerange` (show effects ? range : 0).
    pub camera_shake_range: f32,
    /// `screencolor` (transparent).
    pub screen_color: [u8; 4],
    /// `screencolorrange` (show effects ? 0.1 × range : 0).
    pub screen_color_range: f32,
    /// `screencolorduration` (0.1 s).
    pub screen_color_duration: f32,
}

/// Default flash colour: light yellow.
// Matches original behaviour: XNA `LightYellow` (255, 255, 224).
pub const LIGHT_YELLOW: [u8; 4] = [255, 255, 224, 255];

impl ExplosionDef {
    /// Parses an explosion element; content errors go to `errors`.
    pub fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        let attack = AttackDef::parse(el, errors);
        let show = match el.attr("showeffects") {
            Some(_) => bool_or(el, "showeffects", true),
            None => !bool_or(el, "abilityexplosion", false),
        };
        let b = |name: &str, default: bool| bool_or(el, name, default);
        let flames = b("flames", show);
        let range = attack.range;
        Self {
            force: f32_or(el, "force", 0.0),
            show_effects: show,
            sparks: b("sparks", show),
            shockwave: b("shockwave", show),
            flames,
            underwater_bubble: b("underwaterbubble", show),
            smoke: b("smoke", show),
            debris: b("debris", false),
            flash: b("flash", show),
            flash_duration: f32_or(el, "flashduration", 0.05),
            flash_range: el.attr("flashrange").map(|_| f32_or(el, "flashrange", 0.0)),
            flash_color: color_or(el, "flashcolor", LIGHT_YELLOW),
            play_tinnitus: b("playtinnitus", show),
            apply_fire_effects: b("applyfireeffects", flames && show),
            ignore_fire_effects_for_tags: identifier_list(str_or(el, "ignorefireeffectsfortags"))
                .map(str::to_lowercase)
                .collect(),
            ignore_cover: b("ignorecover", false),
            only_inside: b("onlyinside", false),
            only_outside: b("onlyoutside", false),
            ignore_user: b("ignoreuser", false),
            distance_falloff: b("distancefalloff", true),
            play_damage_sounds: b("playdamagesounds", false),
            emp_strength: f32_or(el, "empstrength", 0.0),
            ballast_flora_damage: f32_or(el, "ballastfloradamage", 0.0),
            item_repair_strength: f32_or(el, "itemrepairstrength", 0.0),
            decal: str_or(el, "decal").to_owned(),
            decal_size: f32_or(el, "decalsize", 1.0),
            camera_shake: f32_or(el, "camerashake", if show { range * 0.1 } else { 0.0 }),
            camera_shake_range: f32_or(el, "camerashakerange", if show { range } else { 0.0 }),
            screen_color: color_or(el, "screencolor", [0; 4]),
            screen_color_range: f32_or(
                el,
                "screencolorrange",
                if show { range * 0.1 } else { 0.0 },
            ),
            screen_color_duration: f32_or(el, "screencolorduration", 0.1),
            attack,
        }
    }

    /// The flash range: the attribute, else 2 × range (§7).
    pub fn flash_range(&self) -> f32 {
        self.flash_range.unwrap_or(self.attack.range * 2.0)
    }
}

/// The holdable part of a component (`holdable.md` §2.1): hold and aim
/// poses, handles, swing noise, equip rotation and wall attaching.
#[derive(Debug, Clone, PartialEq)]
pub struct HoldableDef {
    /// Component index.
    pub component: usize,
    /// Element name (lower-case).
    pub name: String,
    /// `holdpos` (px from the shoulder).
    pub hold_pos: [f32; 2],
    /// `aimpos` (px from the shoulder).
    pub aim_pos: [f32; 2],
    /// `holdangle` (degrees).
    pub hold_angle: f32,
    /// `aimangle` (degrees).
    pub aim_angle: f32,
    /// `swingamount` (px).
    pub swing_amount: [f32; 2],
    /// `swingspeed`.
    pub swing_speed: f32,
    /// `swingwhenholding`, `swingwhenaiming`, `swingwhenusing`.
    pub swing_when: [bool; 3],
    /// `handle1` (px from the item centre; right hand).
    pub handle1: [f32; 2],
    /// `handle2` (px; left hand); `None` = a copy of `handle1` (§2.3).
    pub handle2: Option<[f32; 2]>,
    /// `aimable` (true).
    pub aimable: bool,
    /// `controlpose`.
    pub control_pose: bool,
    /// `usehandrotationforholdangle`.
    pub use_hand_rotation_for_hold_angle: bool,
    /// `DisableWhenRangedWeaponEquipped`.
    pub disable_when_ranged_weapon_equipped: bool,
    /// `equiprotationdegrees` (90).
    pub equip_rotation: f32,
    /// `equiprotationduration` (0.15 s).
    pub equip_rotation_duration: f32,
    /// `cameraaimoffset`.
    pub camera_aim_offset: f32,
    /// `canbeunheld` (true).
    pub can_be_unheld: bool,
    /// `canpush` (true).
    pub can_push: bool,
    /// `blocksplayers`.
    pub blocks_players: bool,
    /// Wall attaching (`holdable.md` §8).
    pub attach: AttachDef,
}

/// The wall-attaching attributes of a holdable (`holdable.md` §2.1, §8).
#[derive(Debug, Clone, PartialEq)]
pub struct AttachDef {
    /// `attachable`.
    pub attachable: bool,
    /// `attached` (the prefab's value).
    pub attached: bool,
    /// `attachedbydefault` (true; false with `attachasidentifier`).
    pub attached_by_default: bool,
    /// `reattachable` (true).
    pub reattachable: bool,
    /// `attachestofloor`.
    pub attaches_to_floor: bool,
    /// `limitedattachable`.
    pub limited_attachable: bool,
    /// `maxattachedpersub` (−1 = none).
    pub max_per_sub: i32,
    /// `maxattachedperhull`.
    pub max_per_hull: i32,
    /// `maxattachedperoutpostmodule`.
    pub max_per_outpost_module: i32,
    /// `maxattachedperoutpost`.
    pub max_per_outpost: i32,
    /// `allowattachinsidedoors` (true).
    pub allow_inside_doors: bool,
    /// `allowattachinginotherteamssubs` (true).
    pub allow_in_other_teams_subs: bool,
    /// `disallowattachingovertags` (lower-case tags or identifiers).
    pub disallow_over_tags: Vec<String>,
    /// `disallowattachingoversize` (px).
    pub disallow_over_size: [f32; 2],
    /// `allowingamespritedepthediting`.
    pub depth_editing: bool,
    /// `allowingameflipping`.
    pub flipping: bool,
    /// `minspritedepth` (0.6).
    pub min_sprite_depth: f32,
    /// `maxspritedepth` (0.9).
    pub max_sprite_depth: f32,
    /// `spritedepthwhendropped` (0.55).
    pub sprite_depth_when_dropped: f32,
    /// `msgwhendropped` (as written).
    pub msg_when_dropped: String,
    /// `attachasidentifier` (lower-case; empty = none).
    pub attach_as: String,
    /// `attachtags` (lower-case).
    pub attach_tags: Vec<String>,
}

impl AttachDef {
    fn parse(el: &Element) -> Self {
        let attach_as = str_or(el, "attachasidentifier").trim().to_lowercase();
        let list = |name: &str| -> Vec<String> {
            identifier_list(str_or(el, name))
                .map(str::to_lowercase)
                .collect()
        };
        Self {
            attachable: bool_or(el, "attachable", false),
            attached: bool_or(el, "attached", false),
            attached_by_default: bool_or(el, "attachedbydefault", true) && attach_as.is_empty(),
            reattachable: bool_or(el, "reattachable", true),
            attaches_to_floor: bool_or(el, "attachestofloor", false),
            limited_attachable: bool_or(el, "limitedattachable", false),
            max_per_sub: i32_or(el, "maxattachedpersub", -1),
            max_per_hull: i32_or(el, "maxattachedperhull", -1),
            max_per_outpost_module: i32_or(el, "maxattachedperoutpostmodule", -1),
            max_per_outpost: i32_or(el, "maxattachedperoutpost", -1),
            allow_inside_doors: bool_or(el, "allowattachinsidedoors", true),
            allow_in_other_teams_subs: bool_or(el, "allowattachinginotherteamssubs", true),
            disallow_over_tags: list("disallowattachingovertags"),
            disallow_over_size: vec2_or(el, "disallowattachingoversize", [0.0; 2]),
            depth_editing: bool_or(el, "allowingamespritedepthediting", false),
            flipping: bool_or(el, "allowingameflipping", false),
            min_sprite_depth: f32_or(el, "minspritedepth", 0.6),
            max_sprite_depth: f32_or(el, "maxspritedepth", 0.9),
            sprite_depth_when_dropped: f32_or(el, "spritedepthwhendropped", 0.55),
            msg_when_dropped: str_or(el, "msgwhendropped").to_owned(),
            attach_as,
            attach_tags: list("attachtags"),
        }
    }
}

impl HoldableDef {
    fn parse(el: &Element, component: usize, default_aim: [f32; 2]) -> Self {
        Self {
            component,
            name: el.name.to_lowercase(),
            hold_pos: vec2_or(el, "holdpos", [0.0; 2]),
            aim_pos: vec2_or(el, "aimpos", default_aim),
            hold_angle: f32_or(el, "holdangle", 0.0),
            aim_angle: f32_or(el, "aimangle", 0.0),
            swing_amount: vec2_or(el, "swingamount", [0.0; 2]),
            swing_speed: f32_or(el, "swingspeed", 0.0),
            swing_when: [
                bool_or(el, "swingwhenholding", false),
                bool_or(el, "swingwhenaiming", false),
                bool_or(el, "swingwhenusing", false),
            ],
            handle1: vec2_or(el, "handle1", [0.0; 2]),
            handle2: el
                .attr("handle2")
                .is_some()
                .then(|| vec2_or(el, "handle2", [0.0; 2])),
            aimable: bool_or(el, "aimable", true),
            control_pose: bool_or(el, "controlpose", false),
            use_hand_rotation_for_hold_angle: bool_or(el, "usehandrotationforholdangle", false),
            disable_when_ranged_weapon_equipped: bool_or(
                el,
                "disablewhenrangedweaponequipped",
                false,
            ),
            equip_rotation: f32_or(el, "equiprotationdegrees", 90.0),
            equip_rotation_duration: f32_or(el, "equiprotationduration", 0.15),
            camera_aim_offset: f32_or(el, "cameraaimoffset", 0.0),
            can_be_unheld: bool_or(el, "canbeunheld", true),
            can_push: bool_or(el, "canpush", true),
            blocks_players: bool_or(el, "blocksplayers", false),
            attach: AttachDef::parse(el),
        }
    }

    /// The left hand's handle (px): `handle2`, else `handle1` (§2.3).
    pub fn handle2_or_1(&self) -> [f32; 2] {
        self.handle2.unwrap_or(self.handle1)
    }
}

/// `<RangedWeapon>` (handheld §3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct RangedWeaponDef {
    /// Component index.
    pub component: usize,
    /// `BarrelPos` (px from the item centre).
    pub barrel_pos: [f32; 2],
    /// `Reload` (≥ 0).
    pub reload: f32,
    /// `ReloadSkillRequirement`.
    pub reload_skill_requirement: f32,
    /// `ReloadNoSkill`.
    pub reload_no_skill: f32,
    /// `Spread` (degrees).
    pub spread: f32,
    /// `UnskilledSpread` (degrees).
    pub unskilled_spread: f32,
    /// `LaunchImpulse`.
    pub launch_impulse: f32,
    /// `Penetration`.
    pub penetration: f32,
    /// `WeaponDamageModifier` (1).
    pub weapon_damage_modifier: f32,
    /// `ProjectileCount` (1).
    pub projectile_count: i32,
    /// `MaxChargeTime`.
    pub max_charge_time: f32,
    /// `DualWieldReloadTimePenaltyMultiplier` (1).
    pub dual_wield_reload_penalty: f32,
    /// `DualWieldAccuracyPenalty` (degrees).
    pub dual_wield_accuracy_penalty: f32,
    /// `suitableprojectiles` (identifiers or tags, lower-case).
    pub suitable_projectiles: Vec<String>,
    /// `HoldTrigger` (bot hint).
    pub hold_trigger: bool,
}

/// `<MeleeWeapon>` (handheld §4.1).
#[derive(Debug, Clone, PartialEq)]
pub struct MeleeWeaponDef {
    /// Component index.
    pub component: usize,
    /// `Reload` (0.5).
    pub reload: f32,
    /// `Range` (bot estimate).
    pub range: f32,
    /// `AllowHitMultiple`.
    pub allow_hit_multiple: bool,
    /// `HitOnlyCharacters`.
    pub hit_only_characters: bool,
    /// `Swing` (true).
    pub swing: bool,
    /// `SwingPos` ("2,0").
    pub swing_pos: [f32; 2],
    /// `SwingForce` ("3,−1").
    pub swing_force: [f32; 2],
    /// The weapon's `<Attack>`.
    pub attack: Option<AttackDef>,
}

/// `<Throwable>` (handheld §5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ThrowableDef {
    /// Component index.
    pub component: usize,
    /// `ThrowForce` (1).
    pub throw_force: f32,
    /// `characterusable`.
    pub character_usable: bool,
}

/// `<Projectile>` (projectiles §2).
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectileDef {
    /// Component index.
    pub component: usize,
    /// `LaunchImpulse` (10).
    pub launch_impulse: f32,
    /// `ImpulseSpread`.
    pub impulse_spread: f32,
    /// `LaunchRotation` (degrees).
    pub launch_rotation: f32,
    /// `Spread` (degrees).
    pub spread: f32,
    /// `StaticSpread`.
    pub static_spread: bool,
    /// `Hitscan`.
    pub hitscan: bool,
    /// `HitScanCount` (1).
    pub hit_scan_count: i32,
    /// `HitScanMaxRange` (50 000 px, capped).
    pub hit_scan_max_range: f32,
    /// `MaxTargetsToHit` (1).
    pub max_targets_to_hit: i32,
    /// `MaxStructuresToHit` (−1).
    pub max_structures_to_hit: i32,
    /// `MaxCharactersToHit` (−1).
    pub max_characters_to_hit: i32,
    /// `RemoveOnHit`.
    pub remove_on_hit: bool,
    /// `DoesStick`.
    pub does_stick: bool,
    /// `StickToCharacters`.
    pub stick_to_characters: bool,
    /// `StickToStructures`.
    pub stick_to_structures: bool,
    /// `StickToItems`.
    pub stick_to_items: bool,
    /// `StickToDoors`.
    pub stick_to_doors: bool,
    /// `StickToDeflective`.
    pub stick_to_deflective: bool,
    /// `StickToLightTargets`.
    pub stick_to_light_targets: bool,
    /// `GoThroughLightTargets`.
    pub go_through_light_targets: bool,
    /// `LightTargetMassThreshold` (−1 = half the projectile's mass).
    pub light_target_mass_threshold: f32,
    /// `StickDuration`.
    pub stick_duration: f32,
    /// `MaxJointTranslation` (−1).
    pub max_joint_translation: f32,
    /// `JointBreakPoint` (1000).
    pub joint_break_point: f32,
    /// `Prismatic` (true).
    pub prismatic: bool,
    /// `FriendlyFire` (true).
    pub friendly_fire: bool,
    /// `DamageUser`.
    pub damage_user: bool,
    /// `DamageDoors`.
    pub damage_doors: bool,
    /// `DeactivationTime`.
    pub deactivation_time: f32,
    /// `IgnoreProjectilesWhileActive`.
    pub ignore_projectiles_while_active: bool,
    /// `IgnoreProjectilesOfSameTypeWhileActive`.
    pub ignore_same_type_while_active: bool,
    /// `characterusable`.
    pub character_usable: bool,
    /// The projectile's `<Attack>` (the last one wins).
    pub attack: Option<AttackDef>,
    /// It has an engine (`PropelledProjectile`, Home & Harbor).
    pub propulsion: Option<Propulsion>,
}

/// How a torpedo flies (`docs/specs/home-harbor/08-devices.md` §1).
#[derive(Debug, Clone, PartialEq)]
pub struct Propulsion {
    /// `TrackingSpeed`: how fast it turns to where the launcher points
    /// (rad/s); 0: not at all.
    pub tracking: f32,
    /// `Oscillation`.
    pub oscillation: f32,
    /// `OscillationFrequency` (Hz).
    pub frequency: f32,
    /// `Acceleration` (m/s²).
    pub acceleration: f32,
    /// `MaxSpeed` (m/s).
    pub max_speed: f32,
}

/// Matches original behaviour: no body is faster (m/s).
const MAX_BODY_SPEED: f32 = 64.0;

impl Propulsion {
    fn parse(el: &Element) -> Self {
        Self {
            tracking: f32_or(el, "trackingspeed", 0.0).to_radians().max(0.0),
            oscillation: f32_or(el, "oscillation", 0.0),
            frequency: f32_or(el, "oscillationfrequency", 1.0).max(0.0),
            acceleration: f32_or(el, "acceleration", 0.0).clamp(0.0, MAX_BODY_SPEED * 60.0),
            max_speed: f32_or(el, "maxspeed", MAX_BODY_SPEED).clamp(0.0, MAX_BODY_SPEED),
        }
    }
}

/// Whether a component is a projectile, with an engine or without.
pub fn is_projectile(component: &str) -> bool {
    ["projectile", "propelledprojectile"]
        .iter()
        .any(|n| component.eq_ignore_ascii_case(n))
}

/// The line a turret points with (`LineDrawer`, Home & Harbor;
/// `docs/specs/home-harbor/08-devices.md` §2).
#[derive(Debug, Clone, PartialEq)]
pub struct LineDef {
    /// Component index.
    pub component: usize,
    /// The component it is inside, if any.
    pub parent: Option<usize>,
    /// It is on from the start.
    pub on: bool,
    /// Characters stop it.
    pub blocked_by_characters: bool,
    /// Walls, the level and doors stop it.
    pub blocked_by_walls: bool,
    /// How far it reaches (px).
    pub range: f32,
    /// It ends at the gunner's cursor.
    pub stops_at_cursor: bool,
    /// Nobody sees it when nobody uses the turret.
    pub hidden_unused: bool,
    /// Its width (px).
    pub width: f32,
    /// Where it starts, from the muzzle.
    pub offset: [f32; 2],
    /// How far it is turned from the barrel (rad).
    pub rotation: f32,
    /// Its colour.
    pub color: [u8; 4],
}

impl LineDef {
    /// The line of this element is on from the start.
    pub fn starts_on(el: &Element) -> bool {
        bool_or(el, "ison", bool_or(el, "isactive", true))
    }

    /// Reads a `LineDrawer`.
    pub fn parse(el: &Element, component: usize, parent: Option<usize>) -> Self {
        Self {
            component,
            parent,
            on: Self::starts_on(el),
            blocked_by_characters: bool_or(el, "blockedbycharacters", false),
            blocked_by_walls: bool_or(el, "blockedbywalls", true),
            range: f32_or(el, "range", 100.0).clamp(0.0, HITSCAN_MAX_RANGE),
            stops_at_cursor: bool_or(el, "stopatcursor", false),
            hidden_unused: bool_or(el, "hidewhennotused", false),
            width: f32_or(el, "width", 3.0).clamp(0.0, 100.0),
            offset: vec2_or(el, "offset", [0.0; 2]),
            rotation: f32_or(el, "rotation", 0.0).to_radians(),
            color: color_or(el, "color", [255; 4]),
        }
    }
}

/// Hitscan rays never reach further than this (px).
// Matches original behaviour: hitscan absolute max range (projectiles §2).
pub const HITSCAN_MAX_RANGE: f32 = 50_000.0;

/// Auto-operate settings of a turret (turrets §2.1, §12).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AutoAim {
    /// `RandomAimAmount` (degrees).
    pub random_amount: f32,
    /// `RandomAimMinTime`, `RandomAimMaxTime` (s).
    pub random_time: [f32; 2],
    /// `RandomMovement`.
    pub random_movement: bool,
    /// `AimDelay`.
    pub aim_delay: bool,
    /// `TargetCharacters`.
    pub characters: bool,
    /// `TargetMonsters`.
    pub monsters: bool,
    /// `TargetHumans`.
    pub humans: bool,
    /// `TargetSubmarines`.
    pub submarines: bool,
    /// `TargetItems`.
    pub items: bool,
    /// `FriendlyTag`: species or group it leaves alone.
    pub friendly_tag: String,
    /// `FriendlyTeamType` (or the older `FriendlyTeam`): whose friend it is;
    /// empty = its submarine's team.
    pub team: String,
    /// `AICurrentTargetPriorityMultiplier` (1.1).
    pub current_priority: f32,
    /// `AIMinAimDistance` (px, −1 = none): bots aim no closer.
    pub min_distance: f32,
    /// `AIMaxActiveProjectiles` (−1 = no limit): bots wait for these to end.
    pub max_active: i32,
    /// `AIKeepAimingWhenProjectilesActive`: bots go on aiming without power
    /// or ammunition while a shot is under way.
    pub keep_aiming: bool,
}

/// The barrel position of a turret that was loaded mirrored (turrets §3.5);
/// `limits` in degrees, `width` = the item's width without its scale (px).
/// One that turns all the way round keeps its barrel.
pub fn mirrored_barrel(barrel: [f32; 2], limits: [f32; 2], width: f32) -> [f32; 2] {
    if limits[0].abs() < 0.05 && (limits[1] - 360.0).abs() < 0.05 {
        barrel
    } else {
        [width - barrel[0], barrel[1]]
    }
}

/// `<Turret>` (turrets §2.1). Angles in degrees as written.
#[derive(Debug, Clone, PartialEq)]
pub struct TurretParams {
    /// Component index.
    pub component: usize,
    /// `Reload` (5).
    pub reload: f32,
    /// `ReloadWhenOutOfPower`.
    pub reload_when_out_of_power: f32,
    /// `ShotsPerBurst` (1).
    pub shots_per_burst: i32,
    /// `DelayBetweenBursts`.
    pub delay_between_bursts: f32,
    /// `ProjectileCount` (1).
    pub projectile_count: i32,
    /// `LaunchImpulse`.
    pub launch_impulse: f32,
    /// `Spread` (degrees).
    pub spread: f32,
    /// `DamageMultiplier` (1).
    pub damage_multiplier: f32,
    /// `MaxChargeTime`.
    pub max_charge_time: f32,
    /// `SingleChargedShot`.
    pub single_charged_shot: bool,
    /// `FiringRotationSpeedModifier` (1).
    pub firing_rotation_speed_modifier: f32,
    /// `RotationLimits` (degrees, "0,0").
    pub rotation_limits: [f32; 2],
    /// `BaseRotation` (degrees).
    pub base_rotation: f32,
    /// `BarrelPos` (px from the base sprite's top-left).
    pub barrel_pos: [f32; 2],
    /// `FiringOffset` (px, barrel frame).
    pub firing_offset: [f32; 2],
    /// `AlternatingFiringOffset`.
    pub alternating_firing_offset: bool,
    /// `FixedFiringPos` when the attribute is present.
    pub fixed_firing_pos: Option<[f32; 2]>,
    /// `SpringStiffnessLowSkill` / `HighSkill` (5 / 2).
    pub spring_stiffness: [f32; 2],
    /// `SpringDampingLowSkill` / `HighSkill` (50 / 10).
    pub spring_damping: [f32; 2],
    /// `RotationSpeedLowSkill` / `HighSkill` (1 / 5 rad/s).
    pub rotation_speed: [f32; 2],
    /// `LaunchWithoutProjectile`.
    pub launch_without_projectile: bool,
    /// `LaunchWithoutRequiredItemsInLoaders` (true).
    pub launch_without_required_items_in_loaders: bool,
    /// `MaxActiveProjectiles` (−1).
    pub max_active_projectiles: i32,
    /// `AIRange` (3500 px).
    pub ai_range: f32,
    /// `MaxAngleOffset` (10°, clamped to 0…180).
    pub max_angle_offset: f32,
    /// `AutoOperate`.
    pub auto_operate: bool,
    /// How it aims by itself (§12).
    pub auto: AutoAim,
    /// `AllowAutoOperateWithWiring`.
    pub allow_auto_operate_with_wiring: bool,
    /// `PowerConsumption`: energy per shot (§10).
    pub power_consumption: f32,
    /// `RecoilDistance` (client, px).
    pub recoil_distance: f32,
    /// `RecoilTime` (client, 0.1 s).
    pub recoil_time: f32,
    /// `RetractionDelay` (client).
    pub retraction_delay: f32,
    /// `RetractionDurationMultiplier` (client, 1).
    pub retraction_duration_multiplier: f32,
    /// Component indices of the light components nested in the turret
    /// (its child lights, §11 `toggle_light`/`set_light`).
    pub child_lights: Vec<usize>,
}

/// `<TurretAmmo>` (turrets §2.2, `docs/specs/home-harbor/08-devices.md`
/// §3): what the ammunition changes about its turret.
#[derive(Debug, Clone, PartialEq)]
pub struct TurretAmmoDef {
    /// Component index.
    pub component: usize,
    /// `ReloadMultiplier`.
    pub reload_multiplier: f32,
    /// `MaxChargeTimeMultiplier`.
    pub max_charge_time_multiplier: f32,
    /// `PowerConsumptionMultiplier`.
    pub power_consumption_multiplier: f32,
    /// How much more the turret's cutter does to walls.
    pub structure_multiplier: f32,
    /// What it changes about the turret's discharger.
    pub arcs: ArcTuning,
    /// How the turret's line looks.
    pub line: LineLook,
    /// Colours of the turret's lights by light identifier (lower case).
    pub lights: Vec<(String, [u8; 4])>,
}

impl Default for TurretAmmoDef {
    fn default() -> Self {
        Self::parse(&Element::default(), 0)
    }
}

/// What ammunition changes about a discharger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcTuning {
    /// Factors: branches, main arc, duration, range along walls.
    pub range: f32,
    /// Of the main arc's length.
    pub raycast: f32,
    /// Of the time it lasts.
    pub duration: f32,
    /// Of the range across walls.
    pub walls: f32,
    /// Variance of the main arc and of its branches.
    pub variance: [Option<f32>; 2],
    /// The two colours of the arcs.
    pub colors: [Option<[u8; 4]>; 2],
    /// Colour of the sparks.
    pub sparks: Option<[u8; 4]>,
    /// Size of the arcs.
    pub scale: Option<[f32; 2]>,
}

/// What ammunition changes about a line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LineLook {
    /// Another colour.
    pub color: Option<[u8; 4]>,
    /// Factor of the width.
    pub width: f32,
    /// The particle whose picture is drawn instead.
    pub particle: Option<String>,
}

fn color_of(el: &Element, name: &str) -> Option<[u8; 4]> {
    el.attr(name).map(abyssal_xml::color::parse_color_or_white)
}

impl TurretAmmoDef {
    fn parse(el: &Element, component: usize) -> Self {
        let factor = |name: &str| f32_or(el, name, 1.0);
        let last = |name: &str| el.children.iter().rfind(|c| c.is(name));
        let (line, arcs) = (last("line"), last("discharge"));
        let of_arcs = |name: &str| arcs.and_then(|a| color_of(a, name));
        let number = |name: &str| {
            arcs.filter(|a| a.attr(name).is_some())
                .map(|a| f32_or(a, name, 0.0))
        };
        let lights = el.children.iter().filter(|c| c.is("lightcolor"));
        Self {
            component,
            reload_multiplier: factor("reloadmultiplier"),
            max_charge_time_multiplier: factor("maxchargetimemultiplier"),
            power_consumption_multiplier: factor("powerconsumptionmultiplier"),
            structure_multiplier: factor("structurefixamountmultiplier"),
            arcs: ArcTuning {
                range: factor("dischargerangemultiplier"),
                raycast: factor("dischargeraycastrangemultiplier"),
                duration: factor("dischargedurationmultiplier"),
                walls: factor("dischargewallrangemultiplier"),
                variance: [number("mainarcvariance"), number("childarcvariance")],
                colors: [of_arcs("color1"), of_arcs("color2")],
                sparks: of_arcs("sparkcolor"),
                scale: arcs
                    .filter(|a| a.attr("electricityscale").is_some())
                    .map(|a| vec2_or(a, "electricityscale", [1.0; 2])),
            },
            line: LineLook {
                color: line.and_then(|l| color_of(l, "color")),
                width: line.map_or(1.0, |l| f32_or(l, "widthmultiplier", 1.0)),
                particle: line
                    .map(|l| str_or(l, "lineparticle").trim().to_lowercase())
                    .filter(|p| !p.is_empty()),
            },
            lights: lights
                .map(|c| (str_or(c, "id").trim().to_lowercase(), c))
                .filter(|(id, _)| !id.is_empty())
                .map(|(id, c)| (id, color_of(c, "color").unwrap_or([255; 4])))
                .collect(),
        }
    }

    /// The colour of the light with this identifier.
    pub fn light(&self, id: &str) -> Option<[u8; 4]> {
        let mut all = self.lights.iter().rev();
        all.find(|(l, _)| l.eq_ignore_ascii_case(id.trim()))
            .map(|(_, c)| *c)
    }
}

/// The weapon components of one item prefab.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WeaponDefs {
    /// Holdable components (`Holdable`, `MeleeWeapon`, `Throwable`) in
    /// component order.
    pub holdables: Vec<HoldableDef>,
    /// The first `RangedWeapon`.
    pub ranged: Option<RangedWeaponDef>,
    /// The first `MeleeWeapon`.
    pub melee: Option<MeleeWeaponDef>,
    /// The first `Throwable`.
    pub throwable: Option<ThrowableDef>,
    /// The first `Projectile`.
    pub projectile: Option<ProjectileDef>,
    /// The first `Turret`.
    pub turret: Option<TurretParams>,
    /// The first `LineDrawer`.
    pub line: Option<LineDef>,
    /// `TurretAmmo`.
    pub turret_ammo: Option<TurretAmmoDef>,
    /// Content errors (reported, never fatal).
    pub errors: Vec<String>,
}

/// Components that are holdables (`holdable.md` §2.2). `RangedWeapon`,
/// `RepairTool`, `Sprayer`, … are not: their items carry a separate
/// `<Holdable>`.
const HOLDABLE_FAMILY: &[&str] = &["holdable", "meleeweapon", "throwable"];

impl WeaponDefs {
    /// Reads the weapon components of a parsed item prefab.
    pub fn parse(prefab: &ItemPrefab) -> Self {
        let mut defs = Self::default();
        for (k, c) in prefab.components.iter().enumerate() {
            let el = &c.element;
            let name = c.name.to_ascii_lowercase();
            if HOLDABLE_FAMILY.contains(&name.as_str()) {
                // Throwables aim at (0.45, 0.1) m by default (§5.1).
                let default_aim = if name == "throwable" {
                    [45.0, 10.0]
                } else {
                    [0.0; 2]
                };
                defs.holdables.push(HoldableDef::parse(el, k, default_aim));
            }
            match name.as_str() {
                "rangedweapon" if defs.ranged.is_none() => {
                    defs.ranged = Some(parse_ranged(el, k));
                }
                "meleeweapon" if defs.melee.is_none() => {
                    let attack = last_attack(el, &mut defs.errors);
                    defs.melee = Some(MeleeWeaponDef {
                        component: k,
                        reload: f32_or(el, "reload", 0.5).max(0.0),
                        range: f32_or(el, "range", 0.0),
                        allow_hit_multiple: bool_or(el, "allowhitmultiple", false),
                        hit_only_characters: bool_or(el, "hitonlycharacters", false),
                        swing: bool_or(el, "swing", true),
                        swing_pos: vec2_or(el, "swingpos", [2.0, 0.0]),
                        swing_force: vec2_or(el, "swingforce", [3.0, -1.0]),
                        attack,
                    });
                }
                "throwable" if defs.throwable.is_none() => {
                    defs.throwable = Some(ThrowableDef {
                        component: k,
                        throw_force: f32_or(el, "throwforce", 1.0),
                        // A holdable: character-usable by default
                        // (`holdable.md` §2.1).
                        character_usable: bool_or(el, "characterusable", true),
                    });
                }
                "linedrawer" if defs.line.is_none() => {
                    let mut all = prefab.components.iter();
                    let parent = all.position(|o| o.element.children.contains(el));
                    defs.line = Some(LineDef::parse(el, k, parent));
                }
                "projectile" | "propelledprojectile" if defs.projectile.is_none() => {
                    if !prefab.has_body {
                        defs.errors.push(
                            "projectile component on an item without a body: never launched"
                                .to_owned(),
                        );
                    }
                    let attack = last_attack(el, &mut defs.errors);
                    defs.projectile = Some(ProjectileDef {
                        propulsion: (name == "propelledprojectile").then(|| Propulsion::parse(el)),
                        ..parse_projectile(el, k, attack)
                    });
                }
                "turret" if defs.turret.is_none() => {
                    defs.turret = Some(TurretParams {
                        child_lights: prefab
                            .lights
                            .iter()
                            .filter(|l| l.parent == Some(k))
                            .map(|l| l.component)
                            .collect(),
                        ..parse_turret(el, k)
                    });
                }
                "turretammo" if defs.turret_ammo.is_none() => {
                    for child in &el.children {
                        if (child.is("particleemittercolor") || child.is("lightcolor"))
                            && str_or(child, "id").trim().is_empty()
                        {
                            defs.errors
                                .push(format!("turret ammo: <{}> without an id", child.name));
                        }
                    }
                    defs.turret_ammo = Some(TurretAmmoDef::parse(el, k));
                }
                _ => {}
            }
        }
        defs
    }

    /// No weapon component at all.
    pub fn is_empty(&self) -> bool {
        self.ranged.is_none()
            && self.melee.is_none()
            && self.throwable.is_none()
            && self.projectile.is_none()
            && self.turret.is_none()
            && self.turret_ammo.is_none()
    }

    /// The item's holdable (`holdable.md` §2.2): the first `Holdable`,
    /// `MeleeWeapon` or `Throwable` in component order; the hold data comes
    /// only from it.
    pub fn holdable(&self) -> Option<&HoldableDef> {
        self.holdables.first()
    }

    /// The holdable whose aim pose is used: the item's holdable (§2.2).
    pub fn aim_holdable(&self) -> Option<&HoldableDef> {
        self.holdable()
    }

    /// Every attack of the prefab (projectile, melee weapon).
    pub fn attacks(&self) -> impl Iterator<Item = &AttackDef> {
        self.projectile
            .as_ref()
            .and_then(|p| p.attack.as_ref())
            .into_iter()
            .chain(self.melee.as_ref().and_then(|m| m.attack.as_ref()))
    }
}

/// The last `<Attack>` child (any case) of a component (projectiles §2).
fn last_attack(el: &Element, errors: &mut Vec<String>) -> Option<AttackDef> {
    let mut attack = None;
    for child in el.children_named("attack") {
        attack = Some(AttackDef::parse(child, errors));
    }
    attack
}

fn parse_ranged(el: &Element, component: usize) -> RangedWeaponDef {
    RangedWeaponDef {
        component,
        barrel_pos: vec2_or(el, "barrelpos", [0.0; 2]),
        reload: f32_or(el, "reload", 1.0).max(0.0),
        reload_skill_requirement: f32_or(el, "reloadskillrequirement", 0.0),
        reload_no_skill: f32_or(el, "reloadnoskill", 1.0),
        spread: f32_or(el, "spread", 0.0),
        unskilled_spread: f32_or(el, "unskilledspread", 0.0),
        launch_impulse: f32_or(el, "launchimpulse", 0.0),
        penetration: f32_or(el, "penetration", 0.0),
        weapon_damage_modifier: f32_or(el, "weapondamagemodifier", 1.0),
        projectile_count: i32_or(el, "projectilecount", 1),
        max_charge_time: f32_or(el, "maxchargetime", 0.0),
        dual_wield_reload_penalty: f32_or(el, "dualwieldreloadtimepenaltymultiplier", 1.0),
        dual_wield_accuracy_penalty: f32_or(el, "dualwieldaccuracypenalty", 0.0),
        suitable_projectiles: identifier_list(str_or(el, "suitableprojectiles"))
            .map(str::to_lowercase)
            .collect(),
        hold_trigger: bool_or(el, "holdtrigger", false),
    }
}

fn parse_projectile(el: &Element, component: usize, attack: Option<AttackDef>) -> ProjectileDef {
    ProjectileDef {
        component,
        launch_impulse: f32_or(el, "launchimpulse", 10.0),
        impulse_spread: f32_or(el, "impulsespread", 0.0),
        launch_rotation: f32_or(el, "launchrotation", 0.0),
        spread: f32_or(el, "spread", 0.0),
        static_spread: bool_or(el, "staticspread", false),
        hitscan: bool_or(el, "hitscan", false),
        hit_scan_count: i32_or(el, "hitscancount", 1),
        hit_scan_max_range: f32_or(el, "hitscanmaxrange", HITSCAN_MAX_RANGE).min(HITSCAN_MAX_RANGE),
        max_targets_to_hit: i32_or(el, "maxtargetstohit", 1),
        max_structures_to_hit: i32_or(el, "maxstructurestohit", -1),
        max_characters_to_hit: i32_or(el, "maxcharacterstohit", -1),
        remove_on_hit: bool_or(el, "removeonhit", false),
        does_stick: bool_or(el, "doesstick", false),
        stick_to_characters: bool_or(el, "sticktocharacters", false),
        stick_to_structures: bool_or(el, "sticktostructures", false),
        stick_to_items: bool_or(el, "sticktoitems", false),
        stick_to_doors: bool_or(el, "sticktodoors", false),
        stick_to_deflective: bool_or(el, "sticktodeflective", false),
        stick_to_light_targets: bool_or(el, "sticktolighttargets", false),
        go_through_light_targets: bool_or(el, "gothroughlighttargets", false),
        light_target_mass_threshold: f32_or(el, "lighttargetmassthreshold", -1.0),
        stick_duration: f32_or(el, "stickduration", 0.0),
        max_joint_translation: f32_or(el, "maxjointtranslation", -1.0),
        joint_break_point: f32_or(el, "jointbreakpoint", 1000.0),
        prismatic: bool_or(el, "prismatic", true),
        friendly_fire: bool_or(el, "friendlyfire", true),
        damage_user: bool_or(el, "damageuser", false),
        damage_doors: bool_or(el, "damagedoors", false),
        deactivation_time: f32_or(el, "deactivationtime", 0.0),
        ignore_projectiles_while_active: bool_or(el, "ignoreprojectileswhileactive", false),
        ignore_same_type_while_active: bool_or(el, "ignoreprojectilesofsametypewhileactive", false),
        character_usable: bool_or(el, "characterusable", false),
        attack,
        propulsion: None,
    }
}

/// The turret parameters of a `<Turret>` element (a prefab's, or a
/// prefab's merged with a saved instance's attributes,
/// `turrets.md` §2.1).
pub fn parse_turret(el: &Element, component: usize) -> TurretParams {
    TurretParams {
        component,
        reload: f32_or(el, "reload", 5.0),
        reload_when_out_of_power: f32_or(el, "reloadwhenoutofpower", 0.0),
        shots_per_burst: i32_or(el, "shotsperburst", 1),
        delay_between_bursts: f32_or(el, "delaybetweenbursts", 0.0),
        projectile_count: i32_or(el, "projectilecount", 1),
        launch_impulse: f32_or(el, "launchimpulse", 0.0),
        spread: f32_or(el, "spread", 0.0),
        damage_multiplier: f32_or(el, "damagemultiplier", 1.0),
        max_charge_time: f32_or(el, "maxchargetime", 0.0),
        single_charged_shot: bool_or(el, "singlechargedshot", false),
        firing_rotation_speed_modifier: f32_or(el, "firingrotationspeedmodifier", 1.0),
        rotation_limits: vec2_or(el, "rotationlimits", [0.0; 2]),
        base_rotation: f32_or(el, "baserotation", 0.0),
        barrel_pos: vec2_or(el, "barrelpos", [0.0; 2]),
        firing_offset: vec2_or(el, "firingoffset", [0.0; 2]),
        alternating_firing_offset: bool_or(el, "alternatingfiringoffset", false),
        fixed_firing_pos: el
            .attr("fixedfiringpos")
            .map(|_| vec2_or(el, "fixedfiringpos", [0.0; 2])),
        spring_stiffness: [
            f32_or(el, "springstiffnesslowskill", 5.0),
            f32_or(el, "springstiffnesshighskill", 2.0),
        ],
        spring_damping: [
            f32_or(el, "springdampinglowskill", 50.0),
            f32_or(el, "springdampinghighskill", 10.0),
        ],
        rotation_speed: [
            f32_or(el, "rotationspeedlowskill", 1.0),
            f32_or(el, "rotationspeedhighskill", 5.0),
        ],
        launch_without_projectile: bool_or(el, "launchwithoutprojectile", false),
        launch_without_required_items_in_loaders: bool_or(
            el,
            "launchwithoutrequireditemsinloaders",
            true,
        ),
        max_active_projectiles: i32_or(el, "maxactiveprojectiles", -1),
        ai_range: f32_or(el, "airange", 3500.0),
        max_angle_offset: f32_or(el, "maxangleoffset", 10.0).clamp(0.0, 180.0),
        auto_operate: bool_or(el, "autooperate", false),
        auto: AutoAim {
            random_amount: f32_or(el, "randomaimamount", 0.0),
            random_time: [
                f32_or(el, "randomaimmintime", 0.0),
                f32_or(el, "randomaimmaxtime", 0.0),
            ],
            random_movement: bool_or(el, "randommovement", false),
            aim_delay: bool_or(el, "aimdelay", false),
            characters: bool_or(el, "targetcharacters", true),
            monsters: bool_or(el, "targetmonsters", true),
            humans: bool_or(el, "targethumans", true),
            submarines: bool_or(el, "targetsubmarines", true),
            friendly_tag: str_or(el, "friendlytag").trim().to_owned(),
            items: bool_or(el, "targetitems", true),
            team: match str_or(el, "friendlyteam").trim() {
                // The old attribute's "none" meant the submarine's own team.
                old if !old.is_empty() && !old.eq_ignore_ascii_case("none") => old.to_owned(),
                _ => str_or(el, "friendlyteamtype").trim().to_owned(),
            },
            current_priority: f32_or(el, "aicurrenttargetprioritymultiplier", 1.1),
            min_distance: f32_or(el, "aiminaimdistance", -1.0),
            max_active: i32_or(el, "aimaxactiveprojectiles", -1),
            keep_aiming: bool_or(el, "aikeepaimingwhenprojectilesactive", false),
        },
        allow_auto_operate_with_wiring: bool_or(el, "allowautooperatewithwiring", false),
        power_consumption: f32_or(el, "powerconsumption", 0.0),
        recoil_distance: f32_or(el, "recoildistance", 0.0),
        recoil_time: f32_or(el, "recoiltime", 0.1),
        retraction_delay: f32_or(el, "retractiondelay", 0.0),
        retraction_duration_multiplier: f32_or(el, "retractiondurationmultiplier", 1.0),
        child_lights: Vec::new(),
    }
}

/// An explosion built in code with the legacy argument list (range, force,
/// damage, structure damage, item damage, EMP strength, ballast flora
/// damage), as the `explosion` console command and breaking structures
/// make it (`attacks-and-explosions.md` §7, `debug-console.md` §10.4): one
/// `internaldamage` affliction of `damage` when it is > 0, probability 1,
/// not divided by the limb count; level wall damage = structure damage;
/// damage range = min(range, 1 000 000); sever probability 1; duration 0;
/// sparks, shockwave, flames, smoke, bubbles and debris on; flash, tinnitus,
/// fire effects, camera shake and screen colour off. Returned as XML for
/// [`ExplosionDef::parse`].
pub fn code_built_explosion(
    range: f32,
    force: f32,
    damage: f32,
    structure: f32,
    item: f32,
    emp: f32,
    ballast_flora: f32,
) -> String {
    let affliction = if damage > 0.0 {
        format!(
            r#"<Affliction identifier="internaldamage" strength="{damage}" probability="1" dividebylimbcount="false"/>"#
        )
    } else {
        String::new()
    };
    format!(
        concat!(
            r#"<Explosion range="{range}" force="{force}" structuredamage="{structure}" "#,
            r#"levelwalldamage="{structure}" itemdamage="{item}" empstrength="{emp}" "#,
            r#"ballastfloradamage="{flora}" damagerange="{damage_range}" "#,
            r#"severlimbsprobability="1" duration="0" sparks="true" shockwave="true" "#,
            r#"flames="true" smoke="true" underwaterbubble="true" debris="true" flash="false" "#,
            r#"playtinnitus="false" applyfireeffects="false" camerashake="0" "#,
            r#"screencolorrange="0">{affliction}</Explosion>"#
        ),
        range = range,
        force = force,
        structure = structure,
        item = item,
        emp = emp,
        flora = ballast_flora,
        damage_range = range.min(1_000_000.0),
        affliction = affliction,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::item::parse_item;
    use crate::prefabs::sprite::TextureContext;

    fn item(xml: &str) -> ItemPrefab {
        let doc = abyssal_xml::Document::parse(xml).expect("xml");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let ctx = TextureContext {
            folder: "",
            resolve: &none,
        };
        parse_item(&doc.root, "x".into(), ctx)
    }

    #[test]
    fn revolver_like_item() {
        let p = item(
            r#"<Item identifier="gun"><Body width="72" height="40" density="25"/>
              <Holdable aimpos="70,5" handle1="-25,-7"/>
              <RangedWeapon barrelpos="29,11" spread="0.1" unskilledspread="6" reload="0.5"
                 DualWieldReloadTimePenaltyMultiplier="1.75" DualWieldAccuracyPenalty="8">
                <RequiredSkill identifier="weapons" level="40"/>
              </RangedWeapon>
              <ItemContainer capacity="1"/></Item>"#,
        );
        let d = WeaponDefs::parse(&p);
        let r = d.ranged.as_ref().expect("ranged");
        assert_eq!(r.component, 1);
        assert_eq!(r.barrel_pos, [29.0, 11.0]);
        assert_eq!((r.reload, r.spread, r.unskilled_spread), (0.5, 0.1, 6.0));
        assert_eq!(r.dual_wield_reload_penalty, 1.75);
        assert_eq!(r.projectile_count, 1);
        // `holdable.md` §2.2: the `RangedWeapon` is not a holdable.
        assert_eq!(d.holdables.len(), 1);
        assert_eq!(d.aim_holdable().map(|h| h.aim_pos), Some([70.0, 5.0]));
        assert!(d.errors.is_empty());
    }

    #[test]
    fn holdable_family_is_three_components() {
        // `holdable.md` §16 15c: a `<RangedWeapon>` before the `<Holdable>`
        // does not provide hold data; items with only non-holdable
        // components have no holdable.
        let p = item(
            r#"<Item identifier="g"><RangedWeapon aimpos="1,1" holdpos="2,2"/>
              <Holdable aimpos="70,5" handle1="-25,-7"/></Item>"#,
        );
        let d = WeaponDefs::parse(&p);
        let h = d.holdable().expect("holdable");
        assert_eq!((h.name.as_str(), h.component), ("holdable", 1));
        assert_eq!(h.aim_pos, [70.0, 5.0]);
        for c in [
            "RangedWeapon",
            "RepairTool",
            "IdCard",
            "Rope",
            "Sprayer",
            "LevelResource",
        ] {
            let p = item(&format!(
                r#"<Item identifier="x"><{c} aimpos="5,5"/></Item>"#
            ));
            assert!(WeaponDefs::parse(&p).holdable().is_none(), "{c}");
        }
    }

    #[test]
    fn projectile_attack_defaults_and_last_attack_wins() {
        let p = item(
            r#"<Item identifier="round"><Body width="29" height="10" density="30"/>
              <Projectile hitscan="true" removeonhit="true">
                <Attack structuredamage="1"/>
                <attack structuredamage="10" targetforce="10" itemdamage="10" penetration="0.1">
                  <Affliction identifier="GunshotWound" strength="24"/>
                  <Affliction identifier="stun" amount="0.3" probability="0.5"/>
                  <StatusEffect type="OnUse" target="This"/>
                </attack>
              </Projectile></Item>"#,
        );
        let d = WeaponDefs::parse(&p);
        let pr = d.projectile.as_ref().expect("projectile");
        assert!(pr.hitscan && pr.remove_on_hit);
        assert_eq!(pr.launch_impulse, 10.0);
        assert_eq!(pr.max_targets_to_hit, 1);
        assert_eq!(pr.hit_scan_max_range, HITSCAN_MAX_RANGE);
        let a = pr.attack.as_ref().expect("attack");
        assert_eq!(a.structure_damage, 10.0);
        assert_eq!(a.level_wall_damage(), 10.0);
        assert_eq!(a.duration, 0.25);
        assert_eq!(a.afflictions.len(), 2);
        assert_eq!(a.afflictions[0].identifier, "gunshotwound");
        assert!(a.afflictions[0].divide_by_limb_count);
        assert_eq!(a.afflictions[1].strength, 0.3);
        assert_eq!(a.afflictions[1].probability, 0.5);
        assert_eq!(a.status_effects.len(), 1);
        assert!(d.errors.is_empty());
    }

    #[test]
    fn legacy_attack_attributes_are_errors() {
        let p = item(
            r#"<Item identifier="m"><Body width="10" height="10"/>
              <MeleeWeapon><Attack damage="5" bleedingdamage="1">
                <Affliction name="Burn" strength="1"/><Affliction strength="1"/>
              </Attack></MeleeWeapon></Item>"#,
        );
        let d = WeaponDefs::parse(&p);
        assert_eq!(d.errors.len(), 4, "{:?}", d.errors);
        let m = d.melee.expect("melee");
        assert_eq!(m.reload, 0.5);
        assert_eq!(m.swing_pos, [2.0, 0.0]);
        assert_eq!(m.swing_force, [3.0, -1.0]);
        assert_eq!(m.attack.expect("attack").afflictions.len(), 1);
    }

    #[test]
    fn projectile_without_body_is_an_error() {
        let d = WeaponDefs::parse(&item(r#"<Item identifier="p"><Projectile/></Item>"#));
        assert_eq!(d.errors.len(), 1);
    }

    #[test]
    fn explosion_defaults_follow_show_effects() {
        let doc = abyssal_xml::Document::parse(
            r#"<Explosion range="1000" structuredamage="0" camerashake="5" shockwave="true"
                 flames="false" smoke="false"/>"#,
        )
        .expect("xml");
        let mut errors = Vec::new();
        let e = ExplosionDef::parse(&doc.root, &mut errors);
        assert!(errors.is_empty());
        assert!(e.show_effects && e.flash && e.sparks && e.shockwave);
        assert!(!e.flames && !e.apply_fire_effects);
        assert_eq!(e.flash_range(), 2000.0);
        assert_eq!(e.flash_color, LIGHT_YELLOW);
        assert_eq!(e.camera_shake, 5.0);
        assert_eq!(e.camera_shake_range, 1000.0);
        assert!(e.distance_falloff);
        let doc =
            abyssal_xml::Document::parse(r#"<Explosion range="200" abilityexplosion="true"/>"#)
                .expect("xml");
        let e = ExplosionDef::parse(&doc.root, &mut errors);
        assert!(!e.show_effects && !e.flash && e.camera_shake == 0.0);
    }

    #[test]
    fn turret_values() {
        let p = item(
            r#"<Item identifier="t"><Turret barrelpos="126,82" firingoffset="0,-190" reload="0.25"
                 launchimpulse="80" rotationlimits="180,360" powerconsumption="1000"
                 SpringStiffnessLowSkill="2" SpringStiffnessHighSkill="50" fixedfiringpos="0,0"/></Item>"#,
        );
        let t = WeaponDefs::parse(&p).turret.expect("turret");
        assert_eq!(t.barrel_pos, [126.0, 82.0]);
        assert_eq!(t.firing_offset, [0.0, -190.0]);
        assert_eq!(t.rotation_limits, [180.0, 360.0]);
        assert_eq!(t.spring_stiffness, [2.0, 50.0]);
        assert_eq!(t.spring_damping, [50.0, 10.0]);
        assert_eq!(t.fixed_firing_pos, Some([0.0, 0.0]));
        assert!(t.launch_without_required_items_in_loaders);
        assert_eq!(t.max_angle_offset, 10.0);
    }
}
