// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which talents a character may take, and how the menu shows them.
//! Rules: docs/specs/talents/02-trees-and-unlocking.md §3–§7.

use super::record::IdentifierSet;
use super::{OptionStage, Showcase, SubTree, TalentTree};
use crate::jobs::CharacterInfo;

impl OptionStage {
    /// How many of the stage's talents are in the set.
    pub fn count(&self, x: &IdentifierSet) -> u32 {
        self.talents.iter().filter(|t| x.contains(t)).count() as u32
    }

    /// Enough talents are chosen for the next stage.
    pub fn complete(&self, x: &IdentifierSet) -> bool {
        self.count(x) >= self.required_talents
    }

    /// No more talents may be chosen.
    pub fn full(&self, x: &IdentifierSet) -> bool {
        self.count(x) >= self.max_chosen_talents
    }

    fn has(&self, talent: &str) -> bool {
        self.talents.iter().any(|t| t.eq_ignore_ascii_case(talent))
    }

    /// The showcase an identifier of the row stands for.
    pub fn showcase(&self, id: &str) -> Option<&Showcase> {
        self.showcases
            .iter()
            .find(|s| s.identifier.eq_ignore_ascii_case(id))
    }
}

impl SubTree {
    fn complete(&self, x: &IdentifierSet) -> bool {
        self.stages.iter().all(|s| s.complete(x))
    }

    fn full(&self, x: &IdentifierSet) -> bool {
        self.stages.iter().all(|s| s.full(x))
    }

    fn touched(&self, x: &IdentifierSet) -> bool {
        self.stages.iter().any(|s| s.count(x) > 0)
    }

    fn has(&self, talent: &str) -> bool {
        self.stages.iter().any(|s| s.has(talent))
    }
}

fn listed(list: &[String], id: &str) -> bool {
    list.iter().any(|x| x.eq_ignore_ascii_case(id))
}

/// How a row of the talent menu looks (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageState {
    /// No such row for this character.
    Invalid,
    /// Out of reach.
    Locked,
    /// Finished.
    Unlocked,
    /// Points can be spent here once the selection is applied.
    Available,
    /// Points can be spent here now, or a choice is pending.
    Highlighted,
}

impl TalentTree {
    /// Whether a talent belongs to the tree (showcase names do not).
    pub fn has_talent(&self, talent: &str) -> bool {
        self.subtrees.iter().any(|s| s.has(talent))
    }

    /// The sub-tree is not held back by another one (§3).
    pub fn requirements_met(&self, sub: &SubTree, x: &IdentifierSet) -> bool {
        self.subtrees.iter().all(|other| {
            let required = listed(&sub.requires, &other.identifier) && !other.complete(x);
            let blocked =
                listed(&other.blocks, &sub.identifier) && other.touched(x) && !other.full(x);
            !required && !blocked
        })
    }

    /// Whether a character may take a talent beside a selection (§4).
    pub fn viable(&self, info: &CharacterInfo, talent: &str, x: &IdentifierSet) -> bool {
        if info.job.is_none() || info.total_talent_points() - x.len() as i32 <= 0 {
            return false;
        }
        if info.talents.locked(talent) {
            return false;
        }
        if info.talents.unlocked.contains(talent) && self.has_talent(talent) {
            return true;
        }
        for sub in &self.subtrees {
            if sub.has(talent) && sub.full(x) {
                return false;
            }
            for stage in &sub.stages {
                if stage.has(talent) {
                    return !stage.full(x) && self.requirements_met(sub, x);
                }
                if !stage.complete(x) {
                    break;
                }
            }
        }
        false
    }

    /// The part of a selection that can be unlocked, in the order it can be
    /// (§5).
    pub fn check_selection(&self, info: &CharacterInfo, s: &IdentifierSet) -> IdentifierSet {
        let mut accepted = IdentifierSet::default();
        loop {
            let before = accepted.len();
            for t in s.iter() {
                if !accepted.contains(t) && self.viable(info, t, &accepted) {
                    accepted.insert(t);
                }
            }
            if accepted.len() == before {
                return accepted;
            }
        }
    }

    /// The state of a stage (§6).
    pub fn stage_state(
        &self,
        info: &CharacterInfo,
        subtree: &str,
        stage: usize,
        s: &IdentifierSet,
    ) -> StageState {
        let sub = self
            .subtrees
            .iter()
            .find(|x| x.identifier.eq_ignore_ascii_case(subtree));
        let Some((sub, row)) = sub.and_then(|x| Some((x, x.stages.get(stage)?))) else {
            return StageState::Invalid;
        };
        if info.job.is_none() {
            return StageState::Invalid;
        }
        let owned = &info.talents.unlocked;
        if row.complete(owned) {
            return StageState::Unlocked;
        }
        if !self.requirements_met(sub, s) {
            return StageState::Locked;
        }
        if row.count(s) > 0 {
            return StageState::Highlighted;
        }
        let previous = stage.checked_sub(1).map(|i| &sub.stages[i]);
        if previous.is_some_and(|p| !p.complete(s)) {
            return StageState::Locked;
        }
        if info.total_talent_points() - s.len() as i32 <= 0 {
            return StageState::Locked;
        }
        if previous.is_none_or(|p| p.complete(owned)) {
            StageState::Highlighted
        } else {
            StageState::Available
        }
    }

    /// The state of one talent's icon (§6).
    pub fn talent_state(
        &self,
        info: &CharacterInfo,
        talent: &str,
        s: &IdentifierSet,
    ) -> StageState {
        if info.talents.unlocked.contains(talent) {
            StageState::Unlocked
        } else if s.contains(talent) {
            StageState::Highlighted
        } else if self.viable(info, talent, s) {
            StageState::Available
        } else {
            StageState::Locked
        }
    }

    /// The state of a showcase's icon (§6).
    pub fn showcase_state(
        &self,
        info: &CharacterInfo,
        showcase: &Showcase,
        s: &IdentifierSet,
    ) -> StageState {
        let states: Vec<_> = showcase
            .talents
            .iter()
            .map(|t| self.talent_state(info, t, s))
            .collect();
        let chosen = states
            .iter()
            .find(|s| matches!(s, StageState::Highlighted | StageState::Unlocked));
        match chosen {
            Some(c) => *c,
            None if states.iter().all(|s| *s == StageState::Locked) => StageState::Locked,
            None => StageState::Available,
        }
    }

    /// Nothing in the tree is left to choose (§7.3).
    pub fn all_unlocked(&self, info: &CharacterInfo) -> bool {
        let owned = &info.talents.unlocked;
        self.subtrees.iter().flat_map(|s| &s.stages).all(|stage| {
            let open = stage
                .talents
                .iter()
                .filter(|t| !info.talents.locked(t))
                .count() as u32;
            stage.count(owned) >= stage.max_chosen_talents.min(open)
        })
    }

    /// What a click on a talent does to the selection
    /// (`06-ui.md` §2.1 steps 3–6). `row` = the clicked talent's stage;
    /// false = nothing to refresh.
    pub fn click(
        &self,
        info: &CharacterInfo,
        row: &OptionStage,
        talent: &str,
        s: &mut IdentifierSet,
    ) -> bool {
        let owned = &info.talents.unlocked;
        if row.max_chosen_talents == 1 {
            let others = row
                .talents
                .iter()
                .chain(row.showcases.iter().map(|c| &c.identifier));
            for t in others {
                if !t.eq_ignore_ascii_case(talent) && !owned.contains(t) {
                    s.remove(t);
                }
            }
        }
        if owned.contains(talent) {
            return false;
        }
        if s.contains(talent) {
            s.remove(talent);
        } else if self.viable(info, talent, s) {
            s.insert(talent);
        }
        *s = self.check_selection(info, s);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::stats::{StatChange, StatType};
    use super::super::{PrefabSource, TalentContent};
    use super::*;
    use crate::jobs::{Job, JobPrefab};

    /// The fixture tree of the README's test plan.
    fn tree() -> Arc<TalentTree> {
        let stages = |p: &str| {
            format!(
                r#"<TalentOptions><TalentOption identifier="{p}1"/><TalentOption identifier="{p}2"/></TalentOptions>
                   <TalentOptions><TalentOption identifier="{p}3"/></TalentOptions>"#
            )
        };
        let xml = format!(
            r#"<TalentTrees><TalentTree jobidentifier="cook">
              <SubTree identifier="base" type="primary">
                <TalentOptions requiredtalents="2" maxchosentalents="3">
                  <TalentOption identifier="a"/><TalentOption identifier="b"/><TalentOption identifier="c"/></TalentOptions>
                <TalentOptions requiredtalents="1" maxchosentalents="2">
                  <TalentOption identifier="d"/><TalentOption identifier="e"/></TalentOptions>
              </SubTree>
              <SubTree identifier="x" requires="base" blocks="y,z">{}</SubTree>
              <SubTree identifier="y" requires="base" blocks="x,z">{}</SubTree>
              <SubTree identifier="z" requires="base" blocks="x,y">
                <TalentOptions><ShowCaseTalent identifier="show"><T identifier="s1"/><T identifier="s2"/></ShowCaseTalent></TalentOptions>
              </SubTree>
            </TalentTree></TalentTrees>"#,
            stages("x"),
            stages("y")
        );
        let doc = abyssal_xml::Document::parse(&xml).unwrap();
        let c = TalentContent::build(
            &[],
            &[PrefabSource {
                root: &doc.root,
                priority: 0,
            }],
        );
        assert!(c.errors.is_empty(), "{:?}", c.errors);
        Arc::clone(&c.trees[0])
    }

    fn cook(points: i32, unlocked: &[&str]) -> CharacterInfo {
        let job = Job {
            prefab: Arc::new(JobPrefab::new("cook")),
            variant: 0,
            skills: Vec::new(),
        };
        let mut i = CharacterInfo::with_job("human", "A", Some(job));
        i.additional_talent_points = points;
        i.talents.unlocked = unlocked.iter().collect();
        i
    }

    fn set(ids: &[&str]) -> IdentifierSet {
        ids.iter().collect()
    }

    #[test]
    fn viability_follows_stages_points_locks_and_blocks() {
        let t = tree();
        let i = cook(20, &[]);
        assert!(t.viable(&i, "a", &set(&[])));
        assert!(!t.viable(&i, "d", &set(&["a"])), "needs two of the first");
        assert!(t.viable(&i, "D", &set(&["a", "b"])));
        assert!(!t.viable(&i, "x1", &set(&["a", "b"])), "base incomplete");
        assert!(t.viable(&i, "x1", &set(&["a", "b", "d"])));
        assert!(!t.viable(&i, "show", &set(&["a", "b", "d"])));
        // One specialisation at a time, until it is full.
        assert!(!t.viable(&i, "y1", &set(&["a", "b", "d", "x1"])));
        assert!(!t.viable(&i, "x2", &set(&["a", "b", "d", "x1"])), "one of");
        assert!(t.viable(&i, "y1", &set(&["a", "b", "d", "x1", "x3"])));
        assert!(!t.viable(&i, "x2", &set(&["a", "b", "d", "x1", "x3"])));
        // Points and jobs.
        assert!(!t.viable(&cook(1, &[]), "b", &set(&["a"])));
        assert!(!t.viable(&CharacterInfo::with_job("h", "", None), "a", &set(&[])));
        // Unlocked talents stay viable where they are out of reach now.
        assert!(t.viable(&cook(20, &["x3"]), "x3", &set(&[])));
        let mut locked = cook(20, &[]);
        let change = StatChange::add(1.0);
        locked
            .talents
            .saved
            .change(StatType::LockedTalents, "a", change);
        assert!(!t.viable(&locked, "a", &set(&[])));
    }

    #[test]
    fn a_selection_is_accepted_in_a_possible_order() {
        let t = tree();
        let s = set(&["x1", "d", "b", "a"]);
        let ok = t.check_selection(&cook(20, &[]), &s);
        assert_eq!(ok.iter().collect::<Vec<_>>(), ["b", "a", "d", "x1"]);
        assert_eq!(t.check_selection(&cook(3, &[]), &s).len(), 3);
        assert!(t.check_selection(&cook(20, &[]), &set(&[])).is_empty());
    }

    #[test]
    fn states_of_rows_and_icons() {
        use StageState::{Available, Highlighted, Invalid, Locked, Unlocked};
        let t = tree();
        let i = cook(4, &["a", "b"]);
        let own = set(&["a", "b"]);
        let state = |sub: &str, n: usize, s: &IdentifierSet| t.stage_state(&i, sub, n, s);
        assert_eq!(state("nope", 0, &own), Invalid);
        assert_eq!(state("base", 0, &own), Unlocked);
        assert_eq!(state("base", 1, &own), Highlighted);
        assert_eq!(state("x", 0, &own), Locked);
        let more = set(&["a", "b", "d"]);
        assert_eq!(state("base", 1, &more), Highlighted);
        assert_eq!(state("x", 0, &more), Highlighted, "first stage");
        assert_eq!(state("x", 1, &more), Locked);
        let i = cook(5, &["a", "b", "d"]);
        let s = set(&["a", "b", "d", "x1"]);
        assert_eq!(t.stage_state(&i, "x", 0, &s), Highlighted);
        assert_eq!(t.stage_state(&i, "x", 1, &s), Available);
        assert_eq!(t.stage_state(&i, "y", 0, &s), Locked);
        assert_eq!(t.talent_state(&i, "a", &s), Unlocked);
        assert_eq!(t.talent_state(&i, "x1", &s), Highlighted);
        assert_eq!(t.talent_state(&i, "x3", &s), Available);
        assert_eq!(t.talent_state(&i, "y1", &s), Locked);
        let show = &t.subtrees[3].stages[0].showcases[0];
        assert_eq!(t.showcase_state(&i, show, &s), Locked);
        assert_eq!(t.showcase_state(&i, show, &more), Available);
        assert_eq!(t.showcase_state(&i, show, &set(&["s2"])), Highlighted);
    }

    #[test]
    fn everything_unlocked() {
        let t = tree();
        let all = ["a", "b", "c", "d", "e", "x1", "x3", "y1", "y3", "s1"];
        let mut i = cook(0, &all);
        assert!(t.all_unlocked(&i));
        i.talents.unlocked.remove("s1");
        assert!(!t.all_unlocked(&i));
        for id in ["s1", "s2"] {
            let change = StatChange::add(1.0);
            i.talents.saved.change(StatType::LockedTalents, id, change);
        }
        assert!(t.all_unlocked(&i), "nothing left that is not locked");
    }

    /// `06-ui.md` test plan 1.
    #[test]
    fn clicks() {
        let t = tree();
        let i = cook(5, &["a", "b"]);
        let base = &t.subtrees[0].stages;
        let x = &t.subtrees[1].stages;
        let mut s = set(&["a", "b"]);
        assert!(!t.click(&i, &base[0], "a", &mut s), "unlocked");
        assert!(t.click(&i, &base[1], "d", &mut s));
        assert!(t.click(&i, &x[0], "x1", &mut s));
        assert!(t.click(&i, &x[0], "x2", &mut s));
        assert!(s.contains("x2") && !s.contains("x1"), "the choice moves");
        // Without the primary stage the specialisation falls away too.
        assert!(t.click(&i, &base[1], "d", &mut s));
        assert_eq!(s.iter().collect::<Vec<_>>(), ["a", "b"]);
        let broke = cook(2, &["a", "b"]);
        t.click(&broke, &base[0], "c", &mut s);
        assert_eq!(s.len(), 2, "no points");
    }
}
