// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Faction reputation in the campaign metadata: the value, setting it, the
//! change rule with multipliers and per-round limits, the round-start
//! snapshot, recovery per world step, the stealing loss and the campaign
//! end reset.
//!
//! Rules: `docs/specs/reputation.md` §1–§7; `docs/specs/missions.md`
//! Appendix B.

use abyssal_formats::save::session::{Campaign, MetaValue};

use crate::level::math::nearly_equal;
use crate::map::MapContent;
use crate::map::content::FactionDef;

// Matches original behaviour: reputation constants (`reputation.md` §4).
/// Loss per point of damage to an outpost NPC.
pub const LOSS_PER_NPC_DAMAGE: f32 = 0.025;
/// Round limit of the NPC damage loss.
pub const MAX_LOSS_FROM_NPC_DAMAGE: f32 = 20.0;
/// Loss per point of damage to outpost walls.
pub const LOSS_PER_WALL_DAMAGE: f32 = 0.025;
/// Round limit of the wall damage loss.
pub const MAX_LOSS_FROM_WALL_DAMAGE: f32 = 10.0;
/// Stealing loss per unit of the item's minimum price.
pub const LOSS_PER_STOLEN_ITEM_PRICE: f32 = 0.0025;
/// Smallest stealing loss.
pub const MIN_LOSS_PER_STOLEN_ITEM: f32 = 0.025;
/// Largest stealing loss.
pub const MAX_LOSS_PER_STOLEN_ITEM: f32 = 1.0;
/// Loss for uprooting a plant.
pub const LOSS_PER_UPROOTED_PLANT: f32 = 2.0;
/// Normalised value below which a faction is hostile.
pub const HOSTILE_THRESHOLD: f32 = 0.2;

/// The metadata key of a faction's reputation.
pub fn key(faction: &str) -> String {
    format!("reputation.faction.{faction}")
}

/// The reputation identifier (the saved-stat identifier of the
/// multiplier, `reputation.md` §3 step 2).
pub fn identifier(faction: &str) -> String {
    format!("faction.{faction}")
}

/// The min, max and initial values of a faction's record (integers in the
/// original's record).
fn bounds(f: &FactionDef) -> (f32, f32, f32) {
    (
        f.min_reputation.trunc(),
        f.max_reputation.trunc(),
        f.initial_reputation.trunc(),
    )
}

/// The value (§1): the stored float, default the initial value, never above
/// the maximum.
pub fn value(campaign: &Campaign, f: &FactionDef) -> f32 {
    let (_, max, initial) = bounds(f);
    let stored = match campaign.metadata.get(&key(&f.identifier)) {
        Some(MetaValue::Float(v)) => Some(*v),
        Some(MetaValue::Int(v)) => Some(*v as f32),
        _ => None,
    };
    stored.unwrap_or(initial).min(max)
}

/// The normalised value (inverse lerp between min and max).
pub fn normalized(campaign: &Campaign, f: &FactionDef) -> f32 {
    let (min, max, _) = bounds(f);
    if max == min {
        return 0.0;
    }
    (value(campaign, f) - min) / (max - min)
}

/// A faction is hostile (§1).
pub fn is_hostile(campaign: &Campaign, f: &FactionDef) -> bool {
    normalized(campaign, f) < HOSTILE_THRESHOLD
}

/// One applied change (for the notification, §5).
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Faction identifier.
    pub faction: String,
    /// Value before.
    pub old: f32,
    /// Value after.
    pub new: f32,
}

impl Change {
    /// The notification's increase: the change of the integer parts (§5).
    pub fn increase(&self) -> i32 {
        self.new.trunc() as i32 - self.old.trunc() as i32
    }
}

/// Sets a value directly (§2). Returns the change, or `None` when nearly
/// equal.
pub fn set(campaign: &mut Campaign, f: &FactionDef, v: f32) -> Option<Change> {
    let old = value(campaign, f);
    if nearly_equal(old, v) {
        return None;
    }
    let (min, max, _) = bounds(f);
    campaign
        .metadata
        .set(&key(&f.identifier), MetaValue::Float(v.clamp(min, max)));
    Some(Change {
        faction: f.identifier.clone(),
        old,
        new: value(campaign, f),
    })
}

/// The largest saved-stat value of a type for a reputation among the
/// campaign's crew records (`reputation.md` §3 step 2).
fn max_saved_stat(campaign: &Campaign, stat: &str, identifier: &str) -> f32 {
    campaign
        .crew
        .characters
        .iter()
        .map(|c| {
            c.saved_stats
                .stats
                .iter()
                .filter(|s| {
                    s.stat_type.eq_ignore_ascii_case(stat)
                        && s.identifier.eq_ignore_ascii_case(identifier)
                })
                .map(|s| s.value)
                .sum::<f32>()
        })
        .fold(None, |m: Option<f32>, v| Some(m.map_or(v, |m| m.max(v))))
        .unwrap_or(0.0)
}

/// The change multiplier M(c) (`missions.md` Appendix B). Live talent
/// stats are 0 until talents exist; the saved stats come from the crew
/// records.
pub fn multiplier(campaign: &Campaign, f: &FactionDef, c: f32) -> f32 {
    let stat = if c > 0.0 {
        "ReputationGainMultiplier"
    } else if c < 0.0 {
        "ReputationLossMultiplier"
    } else {
        return 1.0;
    };
    if campaign.crew.characters.is_empty() {
        return 1.0;
    }
    let live = 0.0;
    let saved = max_saved_stat(campaign, stat, &identifier(&f.identifier));
    (1.0 + live) * (1.0 + saved)
}

fn over_limit(new: f32, change: f32, start: f32, limit: f32) -> bool {
    let total = new - start;
    total.abs() > limit && sign(total) == sign(change)
}

fn sign(v: f32) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// Adds `c` with the per-round limit `limit` measured from `round_start`
/// (§3; `f32::MAX` = no limit).
pub fn add(
    campaign: &mut Campaign,
    f: &FactionDef,
    c: f32,
    limit: f32,
    round_start: f32,
) -> Option<Change> {
    let prev = value(campaign, f);
    if over_limit(prev, c, round_start, limit) {
        return None;
    }
    let mut new = prev + c * multiplier(campaign, f, c);
    if over_limit(new, new - prev, round_start, limit) {
        new = round_start + limit * sign(c) as f32;
    }
    set(campaign, f, new)
}

/// The round-start snapshot (§6): every faction's current value.
pub fn snapshot(campaign: &Campaign, content: &MapContent) -> Vec<(String, f32)> {
    content
        .factions
        .iter()
        .map(|f| (f.identifier.clone(), value(campaign, f)))
        .collect()
}

/// A faction's round-start value from a snapshot (the initial value when
/// missing).
pub fn start_value(snapshot: &[(String, f32)], f: &FactionDef) -> f32 {
    snapshot
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(&f.identifier))
        .map_or(f.initial_reputation.trunc(), |(_, v)| *v)
}

/// Recovery of one world step (§4.6), every faction in campaign order.
pub fn recover(campaign: &mut Campaign, content: &MapContent) -> Vec<Change> {
    let mut out = Vec::new();
    for f in &content.factions {
        if f.recovery_per_world_step <= 0.0 {
            continue;
        }
        let v = value(campaign, f);
        if v >= f.recovery_threshold {
            continue;
        }
        let new = (v + f.recovery_per_world_step).min(f.recovery_threshold);
        out.extend(set(campaign, f, new));
    }
    out
}

/// The stealing loss of an item (§4.3): its minimum store price (`None`
/// when it has none) × 0.0025, clamped to 0.025…1.0.
pub fn stealing_loss(min_price: Option<i32>) -> f32 {
    (min_price.unwrap_or(0) as f32 * LOSS_PER_STOLEN_ITEM_PRICE)
        .clamp(MIN_LOSS_PER_STOLEN_ITEM, MAX_LOSS_PER_STOLEN_ITEM)
}

/// Campaign end (`campaign-map.md` §10.6 step 4): every faction back to its
/// initial value.
pub fn reset_all(campaign: &mut Campaign, content: &MapContent) {
    for f in &content.factions {
        let initial = f.initial_reputation.trunc();
        set(campaign, f, initial);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_formats::save::session::{CharacterInfo, SavedStat};

    fn faction() -> FactionDef {
        FactionDef {
            identifier: "coalition".into(),
            primary_percentage: 0.0,
            secondary_percentage: 0.0,
            start_outpost: false,
            initial_reputation: 50.0,
            min_reputation: -100.0,
            max_reputation: 100.0,
            menu_order: 0,
            recovery_threshold: -50.0,
            recovery_per_world_step: 1.0,
        }
    }

    #[test]
    fn npc_damage_limit_is_measured_from_the_round_start() {
        let f = faction();
        let mut c = Campaign::default();
        let start = value(&c, &f);
        assert_eq!(start, 50.0);
        let hit = |c: &mut Campaign| {
            add(
                c,
                &f,
                -8.0 / LOSS_PER_NPC_DAMAGE * LOSS_PER_NPC_DAMAGE,
                MAX_LOSS_FROM_NPC_DAMAGE,
                start,
            )
        };
        hit(&mut c);
        assert_eq!(value(&c, &f), 42.0);
        hit(&mut c);
        assert_eq!(value(&c, &f), 34.0);
        // 34 − 8 = 26 is 24 below the start: capped at 50 − 20.
        let ch = hit(&mut c).expect("capped change");
        assert_eq!(ch.new, 30.0);
        assert_eq!(ch.increase(), -4);
        // Over the limit in the same direction: ignored.
        assert!(hit(&mut c).is_none());
        // The other direction still applies.
        add(&mut c, &f, 5.0, MAX_LOSS_FROM_NPC_DAMAGE, start);
        assert_eq!(value(&c, &f), 35.0);
    }

    #[test]
    fn values_clamp_and_nearly_equal_is_a_no_op() {
        let f = faction();
        let mut c = Campaign::default();
        assert!(set(&mut c, &f, 50.0).is_none());
        set(&mut c, &f, 500.0);
        assert_eq!(value(&c, &f), 100.0);
        set(&mut c, &f, -500.0);
        assert_eq!(value(&c, &f), -100.0);
        assert!(is_hostile(&c, &f));
    }

    #[test]
    fn notification_uses_the_integer_parts() {
        let ch = Change {
            faction: "x".into(),
            old: 50.9,
            new: 49.95,
        };
        assert_eq!(ch.increase(), -1);
        let ch = Change {
            faction: "x".into(),
            old: 50.2,
            new: 50.9,
        };
        assert_eq!(ch.increase(), 0);
    }

    #[test]
    fn stealing_loss_examples() {
        assert_eq!(stealing_loss(None), 0.025);
        assert_eq!(stealing_loss(Some(100)), 0.25);
        assert_eq!(stealing_loss(Some(1000)), 1.0);
    }

    #[test]
    fn recovery_up_to_the_threshold() {
        let mut f = faction();
        f.recovery_threshold = 30.0;
        f.recovery_per_world_step = 5.0;
        let content = MapContent {
            factions: vec![f.clone()],
            ..MapContent::default()
        };
        let mut c = Campaign::default();
        set(&mut c, &f, 10.0);
        recover(&mut c, &content);
        assert_eq!(value(&c, &f), 15.0);
        set(&mut c, &f, 28.0);
        recover(&mut c, &content);
        assert_eq!(value(&c, &f), 30.0);
        set(&mut c, &f, 40.0);
        recover(&mut c, &content);
        assert_eq!(value(&c, &f), 40.0);
    }

    #[test]
    fn saved_stats_multiply_gains() {
        let f = faction();
        let mut c = Campaign::default();
        let mut info = CharacterInfo::default();
        info.saved_stats.stats.push(SavedStat {
            stat_type: "ReputationGainMultiplier".into(),
            identifier: "faction.coalition".into(),
            value: 0.5,
            ..SavedStat::default()
        });
        c.crew.characters.push(info);
        add(&mut c, &f, 10.0, f32::MAX, 50.0);
        assert_eq!(value(&c, &f), 65.0);
        // Losses use the loss stat (none): × 1.
        add(&mut c, &f, -10.0, f32::MAX, 50.0);
        assert_eq!(value(&c, &f), 55.0);
    }
}
