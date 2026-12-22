// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a character's info remembers about talents: the unlocked ones,
//! refund points, resets and permanent stats.
//! Rules: docs/specs/talents/01-experience.md §1, §6;
//! docs/specs/talents/02-trees-and-unlocking.md §9.1, §11.

use super::stats::{SavedStats, StatChange, StatType};
use super::{TalentContent, TalentTree};
use crate::jobs::CharacterInfo;

/// A set of identifiers (letter case ignored) in the order the original's
/// hash set gives them: insertion order, but a new identifier takes the
/// place that was freed last (§11).
#[derive(Debug, Clone, Default)]
pub struct IdentifierSet {
    slots: Vec<Option<String>>,
    free: Vec<usize>,
}

impl PartialEq for IdentifierSet {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl IdentifierSet {
    /// The identifiers in order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.slots.iter().flatten().map(String::as_str)
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    /// None at all.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether one is in the set.
    pub fn contains(&self, id: &str) -> bool {
        self.iter().any(|x| x.eq_ignore_ascii_case(id))
    }

    /// Adds one; false when it was there.
    pub fn insert(&mut self, id: &str) -> bool {
        if self.contains(id) {
            return false;
        }
        match self.free.pop() {
            Some(i) => self.slots[i] = Some(id.to_owned()),
            None => self.slots.push(Some(id.to_owned())),
        }
        true
    }

    /// Takes one out; false when it was not there.
    pub fn remove(&mut self, id: &str) -> bool {
        let at = self
            .slots
            .iter()
            .position(|x| x.as_ref().is_some_and(|x| x.eq_ignore_ascii_case(id)));
        if let Some(i) = at {
            self.slots[i] = None;
            self.free.push(i);
        }
        at.is_some()
    }

    /// Empties the set; the order starts anew.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.free.clear();
    }
}

impl<S: AsRef<str>> FromIterator<S> for IdentifierSet {
    fn from_iter<I: IntoIterator<Item = S>>(iter: I) -> Self {
        let mut out = Self::default();
        for id in iter {
            out.insert(id.as_ref());
        }
        out
    }
}

/// The most additional, refund and reset points (§1).
pub const MAX_POINTS: i32 = 100;

/// The talent side of a character's info.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TalentRecord {
    /// Unlocked talents, those outside the job's tree too.
    pub unlocked: IdentifierSet,
    /// Extra talents a reset takes away.
    pub resettable: IdentifierSet,
    /// Resets the player may do.
    pub refund_points: i32,
    /// Resets done.
    pub reset_count: i32,
    /// Missions completed since the last death.
    pub missions_since_death: i32,
    /// Permanent stats.
    pub saved: SavedStats,
}

/// What a reset leaves to do with the character's body (§6.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reset {
    /// Talents outside the tree that are given again.
    pub keep: Vec<String>,
    /// How many times the experience is reduced.
    pub reduction: i32,
}

impl TalentRecord {
    /// Unlocked talents of a tree, in unlocking order.
    pub fn in_tree<'a>(&'a self, tree: Option<&'a TalentTree>) -> impl Iterator<Item = &'a str> {
        self.unlocked
            .iter()
            .filter(move |t| tree.is_some_and(|x| x.has_talent(t)))
    }

    /// Unlocked talents that are not in the tree.
    pub fn extra<'a>(&'a self, tree: Option<&'a TalentTree>) -> impl Iterator<Item = &'a str> {
        self.unlocked
            .iter()
            .filter(move |t| !tree.is_some_and(|x| x.has_talent(t)))
    }

    /// Whether a permanent stat forbids a talent (`02` §4 step 4).
    pub fn locked(&self, talent: &str) -> bool {
        self.saved.matching(StatType::LockedTalents, talent) >= 1.0
    }

    /// Adds a refund point.
    pub fn add_refund_point(&mut self) {
        self.refund_points = self.refund_points.saturating_add(1).min(MAX_POINTS);
    }

    /// The first half of a reset (§6.1 steps 1–3, 5): takes a refund point
    /// and forgets talents and permanent stats. `None` without a point.
    pub fn reset(&mut self, tree: Option<&TalentTree>) -> Option<Reset> {
        if self.refund_points <= 0 {
            return None;
        }
        // Without a tree no extra talent survives.
        let keep = match tree {
            Some(_) => self
                .extra(tree)
                .filter(|t| !self.resettable.contains(t))
                .map(str::to_owned)
                .collect(),
            None => Vec::new(),
        };
        self.unlocked.clear();
        self.saved.clear();
        let reduction = self.reset_count;
        self.refund_points -= 1;
        self.reset_count = (self.reset_count + 1).min(MAX_POINTS);
        Some(Reset { keep, reduction })
    }

    /// Loads one saved talent (`02` §9.1): `migrate` = the save is older
    /// than a migration of the talent, by version.
    pub fn load_talent(
        &mut self,
        content: &TalentContent,
        id: &str,
        resettable: bool,
        saved_version: Option<&str>,
    ) {
        if let (Some(p), Some(version)) = (content.talent(id), saved_version) {
            for m in &p.migrations {
                if compare_versions(&m.version, version).is_gt() {
                    m.kind.apply(&mut self.saved);
                }
            }
        }
        self.unlocked.insert(id);
        if resettable {
            self.resettable.insert(id);
        }
    }
}

/// Compares two versions the way .NET does: a missing part comes before 0.
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |v: &str| -> Vec<i64> {
        v.trim()
            .split('.')
            .map(|p| p.trim().parse().unwrap_or(-1))
            .collect()
    };
    let (a, b) = (parts(a), parts(b));
    let at = |v: &[i64], i: usize| v.get(i).copied().unwrap_or(-1);
    (0..4)
        .map(|i| at(&a, i).cmp(&at(&b, i)))
        .find(|o| o.is_ne())
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// What a talent's migration does (`02` §1).
#[derive(Debug, Clone, PartialEq)]
pub enum MigrationKind {
    /// `AddStat`.
    AddStat {
        /// Stat type.
        stat: StatType,
        /// Identifier.
        identifier: String,
        /// Added value.
        value: f32,
        /// Lost on death.
        remove_on_death: bool,
    },
    /// `UpdateStatIdentifier`.
    Rename {
        /// Identifier before.
        old: String,
        /// Identifier after.
        new: String,
    },
}

/// One `<Migrations>` entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Migration {
    /// Saves older than this version need it.
    pub version: String,
    /// What it does.
    pub kind: MigrationKind,
}

impl MigrationKind {
    fn apply(&self, stats: &mut SavedStats) {
        match self {
            Self::AddStat {
                stat,
                identifier,
                value,
                remove_on_death,
            } => {
                let c = StatChange {
                    remove_on_death: *remove_on_death,
                    ..StatChange::add(*value)
                };
                stats.change(*stat, identifier, c);
            }
            Self::Rename { old, new } => stats.rename(old, new),
        }
    }
}

// Matches original behaviour: base 450, +500 per level
// (`talents/01-experience.md` §2.1).
/// What the step from `level` to the next one costs.
pub fn step_cost(level: i32) -> i32 {
    450i32.saturating_add(level.max(0).saturating_mul(500))
}

impl CharacterInfo {
    /// Talent points not yet spent (`01` §2.2).
    pub fn available_talent_points(&self, tree: Option<&TalentTree>) -> i32 {
        (self.total_talent_points() - self.talents.in_tree(tree).count() as i32).max(0)
    }

    /// Sets the experience (`01` §3.2): negative values are ignored.
    pub fn set_experience(&mut self, value: i32) {
        if value >= 0 {
            self.experience = value;
        }
    }

    /// The experience a reset takes (`01` §6.3): each round takes the cost
    /// of the next level, or nothing when there is not that much.
    pub fn reduce_experience(&mut self, rounds: i32) {
        for _ in 0..rounds {
            let level = self.level();
            if level <= 0 {
                break;
            }
            self.set_experience(self.experience - step_cost(level));
        }
    }

    /// Adds talent points besides those of the levels, within 0…100.
    pub fn add_talent_points(&mut self, amount: i32) {
        self.additional_talent_points = self
            .additional_talent_points
            .saturating_add(amount)
            .clamp(0, MAX_POINTS);
    }

    /// Experience still needed to reach a level.
    pub fn experience_needed_for(&self, level: i32) -> i32 {
        if self.level() >= level {
            return 0;
        }
        let needed = crate::jobs::info::experience_for_level(level) - i64::from(self.experience);
        i32::try_from(needed).unwrap_or(i32::MAX)
    }

    /// Progress to the next level: points in this level, the points it
    /// needs, and their ratio.
    pub fn level_progress(&self) -> (i32, i32, f32) {
        let level = self.level();
        let from = crate::jobs::info::experience_for_level(level) as i32;
        let (have, need) = (self.experience - from, step_cost(level));
        (have, need, have as f32 / need as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(experience: i32) -> CharacterInfo {
        CharacterInfo {
            experience,
            ..CharacterInfo::with_job("human", "A", None)
        }
    }

    /// `08-examples.md` §1.
    #[test]
    fn levels_and_progress() {
        let rows = [
            (0, 0, 0, 450),
            (449, 0, 449, 450),
            (450, 1, 0, 950),
            (1399, 1, 949, 950),
            (1400, 2, 0, 1450),
            (7250, 5, 0, 2950),
            (27000, 10, 0, 5450),
        ];
        for (xp, level, have, need) in rows {
            let i = info(xp);
            assert_eq!(i.level(), level);
            let p = i.level_progress();
            assert_eq!((p.0, p.1), (have, need), "{xp}");
        }
        assert_eq!(info(3000).experience_needed_for(5), 4250);
        assert_eq!(info(7250).experience_needed_for(5), 0);
    }

    /// `08-examples.md` §2.
    #[test]
    fn a_reset_takes_experience_by_the_next_step() {
        for (before, resets, after, level) in [
            (7250, 0, 7250, 5),
            (7250, 1, 4300, 3),
            (1400, 1, 1400, 2),
            (8000, 2, 2600, 2),
        ] {
            let mut i = info(before);
            i.reduce_experience(resets);
            assert_eq!((i.experience, i.level()), (after, level), "{before}");
        }
    }

    #[test]
    fn a_freed_place_is_used_again() {
        let mut s: IdentifierSet = ["a", "b", "c", "B"].into_iter().collect();
        assert_eq!(s.len(), 3);
        assert!(s.remove("A") && s.remove("b") && !s.remove("b"));
        assert!(s.insert("d") && s.insert("e") && s.insert("f"));
        assert_eq!(s.iter().collect::<Vec<_>>(), ["e", "d", "c", "f"]);
    }

    #[test]
    fn versions() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        assert_eq!(compare_versions("1.0.10.0", "1.0.9.0"), Greater);
        assert_eq!(compare_versions("1.0", "1.0.0"), Less);
        assert_eq!(compare_versions("1.15.40.0", "1.15.40.0"), Equal);
    }
}
