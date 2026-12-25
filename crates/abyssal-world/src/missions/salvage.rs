// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Salvage missions: items to find, pick up or bring on board.
//!
//! Rules: `docs/specs/missions.md` §7.1, §6.3 (`Characters`), Appendix A.2.

use std::sync::Arc;

use abyssal_content::jobs::InfoIdCounter;
use abyssal_content::missions::MissionPrefab;
use abyssal_content::status_effects::StatusEffectDef;
use abyssal_core::random::{MtRandom, random_index};
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::Element;

use super::elements::{flag, float, int, item_prefab, text};
use super::people::{People, Rules};
use super::place::{Place, unsynced_index};
use super::positions;
use super::told::{Brought, Salvaged};

// Matches original behaviour: an item of the level is the wanted one this
// close to the drawn position (§7.1, squared px).
const EXISTING_DISTANCE_SQUARED: f32 = 1000.0;

const MAIN_PATH: u32 = 1;
const SIDE_PATH: u32 = 2;
const CAVE: u32 = 4;
const RUIN: u32 = 8;
const WRECK: u32 = 16;
const BEACON: u32 = 32;
const ABYSS: u32 = 64;
const ABYSS_CAVE: u32 = 128;
const OUTPOST: u32 = 256;

/// How far an item has come (ordered).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Retrieval {
    /// Not found.
    #[default]
    None,
    /// Interacted with.
    Interact,
    /// In somebody's inventory.
    PickedUp,
    /// On board.
    RetrievedToSub,
}

impl Retrieval {
    /// The state with this number.
    fn from_number(n: u8) -> Option<Self> {
        [
            Self::None,
            Self::Interact,
            Self::PickedUp,
            Self::RetrievedToSub,
        ]
        .into_iter()
        .find(|s| *s as u8 == n)
    }

    fn parse(s: &str) -> Option<Self> {
        [
            ("none", Self::None),
            ("interact", Self::Interact),
            ("pickedup", Self::PickedUp),
            ("retrievedtosub", Self::RetrievedToSub),
        ]
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(s))
        .map(|(_, r)| r)
    }
}

/// One item to salvage.
#[derive(Debug, Clone)]
pub struct Target {
    element: Element,
    /// Parent target index.
    parent: Option<usize>,
    /// Position type flags.
    spawn_type: u32,
    existing_tag: String,
    container_tag: String,
    required: Retrieval,
    continue_before: bool,
    hide_after_retrieved: bool,
    hide_when_found: bool,
    hide_when_not_found: bool,
    point_to_sub: bool,
    require_container: bool,
    remove_item: bool,
    label: String,
    effects: Vec<Vec<Arc<StatusEffectDef>>>,
    /// The item.
    pub item: Option<EntityId>,
    /// How far it has come.
    pub state: Retrieval,
    container: Option<EntityId>,
    placing_failed: bool,
    /// It was in the level before the mission.
    existing: bool,
    /// The status effects that ran at the start: which list, which of it.
    executed: Vec<(u8, u8)>,
}

impl Target {
    fn read(el: &Element, parent: Option<(usize, &Target)>, mission: &str) -> Self {
        let p = parent.map(|(_, t)| t);
        let inherited = |name: &str, f: fn(&Target) -> bool| flag(el, name, p.is_some_and(f));
        let spawn_type = positions::parse_types(text(el, "spawntype"))
            .or_else(|| {
                // `None` alone is a valid place: nowhere in particular.
                text(el, "spawntype")
                    .eq_ignore_ascii_case("none")
                    .then_some(0)
            })
            .or(p.map(|p| p.spawn_type))
            .unwrap_or(CAVE | RUIN);
        let named = ["itemidentifier", "itemtag", "existingitemtag"]
            .iter()
            .any(|a| !text(el, a).is_empty());
        if !named {
            tracing::error!("salvage mission \"{mission}\": a target without an item");
        }
        let mut effects: Vec<Vec<Arc<StatusEffectDef>>> = super::escort::effects(el)
            .into_iter()
            .map(|e| vec![e])
            .collect();
        effects.extend(
            el.children_named("chooserandom")
                .map(super::escort::effects)
                .filter(|e| !e.is_empty()),
        );
        Self {
            parent: parent.map(|(i, _)| i),
            spawn_type,
            existing_tag: text(el, "existingitemtag").to_owned(),
            container_tag: text(el, "containertag").to_owned(),
            required: Retrieval::parse(text(el, "requireretrieval"))
                .or(p.map(|p| p.required))
                .unwrap_or(Retrieval::RetrievedToSub),
            continue_before: flag(el, "allowcontinuebeforeretrieved", p.is_some()),
            hide_after_retrieved: inherited("hidelabelafterretrieved", |p| p.hide_after_retrieved),
            hide_when_found: inherited("hidelabelwhenfound", |p| p.hide_when_found),
            hide_when_not_found: inherited("hidelabelwhennotfound", |p| p.hide_when_not_found),
            point_to_sub: inherited("pointtosub", |p| p.point_to_sub),
            require_container: flag(el, "requireinsideoriginalcontainer", false),
            remove_item: flag(el, "removeitem", true),
            label: text(el, "sonarlabel").to_owned(),
            effects,
            element: el.clone(),
            item: None,
            state: Retrieval::None,
            container: None,
            placing_failed: false,
            existing: false,
            executed: Vec::new(),
        }
    }

    /// The target needs nothing more.
    fn retrieved(&self) -> bool {
        self.placing_failed
            || match self.required {
                Retrieval::None => true,
                r => self.state >= r,
            }
    }

    /// Sets a further state; true when that retrieved the target.
    fn advance(&mut self, to: Retrieval) -> bool {
        if to <= self.state {
            return false;
        }
        let before = self.retrieved();
        self.state = to;
        !before && self.retrieved()
    }
}

/// Loads a target element with its children (§7.1 "Loading a target").
fn load(
    el: &Element,
    parent: Option<usize>,
    out: &mut Vec<Target>,
    rng: &mut MtRandom,
    mission: &str,
) {
    let mut el = el;
    if el.is("chooserandom") {
        if el.child("statuseffect").is_some() {
            return;
        }
        let Some(i) = random_index(rng, el.children.len()) else {
            return;
        };
        el = &el.children[i];
    }
    let amount = int(el, "amount", 1);
    let (min, max) = (
        int(el, "minamount", amount),
        int(el, "maxamount", amount).min(i32::from(u8::MAX)),
    );
    let n = if min < max {
        rng.next_range(min, max + 1)
    } else {
        min.min(i32::from(u8::MAX))
    };
    for _ in 0..n {
        let t = Target::read(el, parent.map(|p| (p, &out[p])), mission);
        let index = out.len();
        out.push(t);
        for c in &el.children {
            if c.is("target") || c.is("chooserandom") {
                load(c, Some(index), out, rng, mission);
            }
        }
    }
}

/// Tags of the wrecks a mission is for (`wrecktags`).
pub fn wreck_tags(prefab: &MissionPrefab) -> Vec<String> {
    abyssal_xml::values::identifier_list(text(&prefab.element, "wrecktags"))
        .map(str::to_owned)
        .collect()
}

/// The targets of a mission (§7.1 "Configuration"); `seed` = the text of
/// its generator.
pub fn targets(prefab: &MissionPrefab, seed: &str) -> Vec<Target> {
    let mut rng = MtRandom::new(abyssal_core::random::string_to_int(seed))
        .unwrap_or_else(|_| MtRandom::from_u32(0));
    let el = &prefab.element;
    let mut out = Vec::new();
    for c in &el.children {
        if c.is("target") || c.is("chooserandom") {
            load(c, None, &mut out, &mut rng, &prefab.identifier);
        }
    }
    if out.is_empty() {
        out.push(Target::read(el, None, &prefab.identifier));
    }
    out
}

/// The key of the state of a target's status effect.
fn effect_key(prefab: &MissionPrefab, target: usize, list: usize) -> u64 {
    (u64::from(prefab.numeric_id) << 16) | ((target as u64) << 8) | list as u64
}

/// A message about the items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// The first item is in somebody's hands.
    PickedUp,
    /// Some items are retrieved.
    Partial,
    /// All of them.
    All,
}

/// A salvage mission during a round.
#[derive(Debug, Clone, Default)]
pub struct Salvage {
    /// The targets.
    pub targets: Vec<Target>,
    required_share: f32,
    shown: Vec<Message>,
    /// Tags a wreck must have (`wrecktags`).
    wreck_tags: Vec<String>,
    /// The people and creatures that came with the items.
    pub people: People,
}

impl Salvage {
    /// Something that has to come into the submarine is not there.
    pub fn missing_in_sub(&self) -> bool {
        self.targets
            .iter()
            .any(|t| t.required == Retrieval::RetrievedToSub && !t.retrieved())
    }

    /// What a client expects before the server tells of the items.
    pub fn expected(prefab: &MissionPrefab, seed: &str) -> Self {
        Self {
            targets: targets(prefab, seed),
            required_share: float(&prefab.element, "requireddeliveryamount", 0.98),
            wreck_tags: wreck_tags(prefab),
            ..Self::default()
        }
    }

    /// What clients are told of the start.
    pub(super) fn brought(&self) -> Brought {
        let target = |t: &Target| {
            Some(Salvaged {
                item: t.item?,
                existing: t.existing,
                parent: { t.parent }.and_then(|p| self.targets.get(p)?.item),
                effects: t.executed.clone(),
            })
        };
        Brought::Salvage {
            people: self.people.all.clone(),
            targets: self.targets.iter().map(target).collect(),
        }
    }

    /// The server's items and people are here.
    pub(super) fn receive(
        &mut self,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        people: Vec<EntityId>,
        targets: Vec<Option<Salvaged>>,
    ) {
        self.people.all = people;
        for (i, (t, told)) in self.targets.iter_mut().zip(targets).enumerate() {
            let Some(told) = told else { continue };
            t.item = Some(told.item);
            (t.existing, t.container) = (told.existing, told.parent);
            for &(k, j) in &told.effects {
                let effect = t
                    .effects
                    .get(usize::from(k))
                    .and_then(|l| l.get(usize::from(j)));
                if let Some(effect) = effect {
                    sim.apply_mission_effect(told.item, effect, effect_key(prefab, i, k.into()));
                }
            }
            t.executed = told.effects;
            sim.hang_still(told.item);
        }
    }

    /// How far every item is, as clients are told.
    pub(super) fn told_states(&self) -> Vec<u8> {
        self.targets.iter().map(|t| t.state as u8).collect()
    }

    /// The server says how far every item is; the messages that go with it.
    pub(super) fn told(&mut self, sim: &Simulation, states: &[u8]) -> Vec<Message> {
        let (mut retrieved, mut picked) = (false, false);
        for (t, &state) in self.targets.iter_mut().zip(states) {
            let Some(state) = Retrieval::from_number(state) else {
                tracing::warn!("a salvage state {state} does not exist");
                continue;
            };
            let before = (t.retrieved(), t.state);
            t.state = state;
            retrieved |= !before.0 && t.retrieved();
            picked |= before.1 != Retrieval::PickedUp && state == Retrieval::PickedUp;
        }
        let mut messages = Vec::new();
        if retrieved {
            messages.push(if self.delivered(sim) {
                Message::All
            } else {
                Message::Partial
            });
        }
        if picked {
            messages.push(Message::PickedUp);
        }
        messages.retain(|m| !self.shown.contains(m));
        self.shown.extend(&messages);
        messages
    }

    /// Places the items (§7.1 "Start"); `taken` = items other salvage
    /// missions look for.
    pub fn start(
        prefab: &MissionPrefab,
        seed: &str,
        sim: &mut Simulation,
        ids: &mut InfoIdCounter,
        s: &Place<'_>,
        taken: &[EntityId],
    ) -> Self {
        let mut out = Self::expected(prefab, seed);
        // The characters come first: what they carry can be a target.
        let first = out.targets.first().map_or(0, |t| t.spawn_type);
        let sub =
            (0..s.records.submarines.len()).find(|&x| s.valid_sub(Some(x), first, &out.wreck_tags));
        if let (Some(sub), Some(c)) = (sub, prefab.element.child("characters")) {
            out.people = People::create(prefab, c, sub, sim, ids, s, Rules::default());
        }
        for i in 0..out.targets.len() {
            let types = out.targets[i].spawn_type;
            let at = if types == 0 {
                [0.0; 2]
            } else {
                s.item_position(sim, types, &[RUIN, CAVE, WRECK, OUTPOST])
            };
            let (item, existing) = out.find_or_create(i, prefab, sim, s, at, taken).unzip();
            let t = &mut out.targets[i];
            t.item = item;
            t.existing = existing == Some(true);
            let Some(item) = item else { continue };
            if t.required == Retrieval::Interact {
                sim.watch_item(item);
            }
            for (k, list) in t.effects.iter().enumerate() {
                let pick = {
                    let mut u = sim.world_mut().resource_mut::<Unsynced>();
                    random_index(&mut u.0, list.len())
                };
                if let Some(j) = pick {
                    sim.apply_mission_effect(item, &list[j], effect_key(prefab, i, k));
                    if let (Ok(k), Ok(j)) = (u8::try_from(k), u8::try_from(j)) {
                        t.executed.push((k, j));
                    }
                }
            }
        }
        // Items inside other items.
        for i in 0..out.targets.len() {
            let Some(p) = out.targets[i].parent else {
                continue;
            };
            let (Some(item), Some(parent)) = (out.targets[i].item, out.targets[p].item) else {
                tracing::error!(
                    "salvage mission \"{}\": an item or its container is missing",
                    prefab.identifier
                );
                continue;
            };
            let ok = sim.put_in_container(parent, 0, item, None);
            if !ok {
                tracing::error!(
                    "salvage mission \"{}\": an item does not fit into its container",
                    prefab.identifier
                );
            }
            let t = &mut out.targets[i];
            t.placing_failed = !ok;
            t.container = Some(parent);
        }
        out
    }

    /// The item of the level a target means, if it is there (§7.1 "Start"
    /// step 2).
    fn existing(
        &self,
        index: usize,
        sim: &Simulation,
        s: &Place<'_>,
        at: [f32; 2],
        taken: &[EntityId],
    ) -> Option<EntityId> {
        let t = &self.targets[index];
        if t.existing_tag.is_empty() {
            return None;
        }
        // Quirk of vanilla data: two targets of one mission may mean the
        // same item (`lostinruins`), so only other missions' are left out.
        sim.items_with_tag(&t.existing_tag)
            .into_iter()
            .filter(|i| !taken.contains(i))
            .find(|&i| {
                let Some(state) = sim.mission_item(i) else {
                    return false;
                };
                let p = state.position;
                match t.spawn_type {
                    CAVE | MAIN_PATH | SIDE_PATH | ABYSS_CAVE => {
                        (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) < EXISTING_DISTANCE_SQUARED
                    }
                    ABYSS => s
                        .level
                        .is_some_and(|l| p[1] < l.abyss.start as f32 && p[1] > l.abyss.end as f32),
                    RUIN | WRECK | OUTPOST | BEACON => {
                        state.sub.is_some()
                            && s.valid_sub(state.sub, t.spawn_type, &self.wreck_tags)
                    }
                    _ => true,
                }
            })
    }

    fn find_or_create(
        &self,
        index: usize,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        s: &Place<'_>,
        at: [f32; 2],
        taken: &[EntityId],
    ) -> Option<(EntityId, bool)> {
        let t = &self.targets[index];
        let found = self.existing(index, sim, s, at, taken);
        let id = match found {
            Some(i) => i,
            None => {
                let mut el = Element::default();
                for (from, to) in [("itemidentifier", "identifier"), ("itemtag", "tag")] {
                    el.attributes
                        .push((to.to_owned(), text(&t.element, from).to_owned()));
                }
                if el.attributes.iter().all(|(_, v)| v.is_empty()) {
                    tracing::error!(
                        "salvage mission \"{}\": no item with the tag \"{}\"",
                        prefab.identifier,
                        t.existing_tag
                    );
                    return None;
                }
                let kind = item_prefab(sim, &el, &prefab.identifier)?;
                sim.spawn_level_item(kind, at)?
            }
        };
        let loose = sim.mission_item(id).is_some_and(|i| !i.contained);
        if !t.container_tag.is_empty() && loose {
            let fitting: Vec<EntityId> = sim
                .items_with_tag(&t.container_tag)
                .into_iter()
                .filter(|&c| c != id && sim.can_be_used(c))
                .filter(|&c| {
                    let sub = sim.mission_item(c).and_then(|c| c.sub);
                    s.valid_sub(sub, t.spawn_type, &self.wreck_tags)
                })
                .filter(|&c| sim.container_can_take(c, id))
                .collect();
            if let Some(i) = unsynced_index(sim, fitting.len()) {
                sim.combine_items(fitting[i], id, None);
            }
        }
        Some((id, found.is_some()))
    }

    /// One update: the new mission state (if it changes) and the messages.
    pub fn update(&mut self, sim: &Simulation, state: i32, s: &Place<'_>) -> (i32, Vec<Message>) {
        let mut out = state;
        let mut messages = Vec::new();
        let mut any = false;
        for i in 0..self.targets.len() {
            if i > 0 {
                let before = &self.targets[i - 1];
                if !before.continue_before && !before.retrieved() {
                    break;
                }
            }
            let t = &mut self.targets[i];
            // Quirk: a target without its item ends the whole update.
            let Some((id, item)) = t.item.and_then(|i| Some((i, sim.mission_item(i)?))) else {
                return (out, messages);
            };
            let on_board = item.sub.is_some_and(|x| s.own_subs.contains(&x));
            let carried = item.holder.filter(|&h| {
                sim.character_brief(h)
                    .is_some_and(|b| b.team == abyssal_content::jobs::Team::Team1)
            });
            let done = match t.state {
                Retrieval::None => {
                    let mut done = false;
                    if sim.was_touched(id) {
                        done |= t.advance(Retrieval::Interact);
                    }
                    if carried.is_some() {
                        done |= t.advance(Retrieval::PickedUp);
                        messages.push(Message::PickedUp);
                    }
                    if on_board {
                        done |= t.advance(Retrieval::RetrievedToSub);
                    }
                    done
                }
                // Quirk: an item that was interacted with goes no further.
                Retrieval::Interact => false,
                Retrieval::PickedUp | Retrieval::RetrievedToSub => {
                    if on_board {
                        t.advance(Retrieval::RetrievedToSub)
                    } else {
                        t.state = Retrieval::PickedUp;
                        false
                    }
                }
            };
            if done {
                any = true;
                out = out.max(i as i32 + 1);
            }
        }
        if any {
            messages.push(if self.delivered(sim) {
                Message::All
            } else {
                Message::Partial
            });
        }
        messages.retain(|m| !self.shown.contains(m));
        self.shown.extend(&messages);
        if self.targets.iter().all(Target::retrieved) {
            out = self.targets.len() as i32 + 1;
        }
        (out, messages)
    }

    /// Enough of the items got as far as they should (§7.1 "Completion").
    pub fn delivered(&self, sim: &Simulation) -> bool {
        let counted = self
            .targets
            .iter()
            .filter(|t| {
                t.state >= t.required
                    && (!t.require_container
                        || t.item
                            .and_then(|i| sim.mission_item(i))
                            .is_some_and(|i| i.container.is_some() && i.container == t.container))
            })
            .count();
        if self.required_share < 1.0 {
            counted as f32 / self.targets.len() as f32 >= self.required_share
        } else {
            counted == self.targets.len()
        }
    }

    /// The end (§7.1): removes the items; true = failed.
    pub fn end(&mut self, sim: &mut Simulation, completed: bool, allow_retry: bool) -> bool {
        let failed = !completed && self.targets.iter().any(|t| t.state >= Retrieval::PickedUp);
        let removed: Vec<EntityId> = self
            .targets
            .iter()
            .filter(|t| t.remove_item)
            .filter_map(|t| t.item)
            .collect();
        for t in &mut self.targets {
            let inside = t
                .item
                .and_then(|i| sim.mission_item(i))
                .and_then(|i| i.container)
                .is_some_and(|c| removed.contains(&c));
            if t.remove_item || inside || (!completed && allow_retry) {
                if let Some(i) = t.item.take() {
                    sim.remove_mission_item(i);
                }
                t.state = Retrieval::None;
            }
        }
        failed
    }

    /// The markers (§7.1 "Sonar labels"): which target, its own label tag
    /// and where it is.
    pub fn labels(&self, sim: &Simulation) -> Vec<(usize, String, [f32; 2])> {
        let mut out = Vec::new();
        let controlled = sim
            .controlled()
            .and_then(|c| sim.character_brief(c))
            .and_then(|b| b.sub);
        for (k, t) in self.targets.iter().enumerate() {
            let hidden = (t.hide_after_retrieved && t.retrieved())
                || (t.hide_when_not_found && t.state == Retrieval::None)
                || (t.hide_when_found && t.state != Retrieval::None);
            if !hidden && let Some(item) = t.item.and_then(|i| sim.mission_item(i)) {
                let in_labelled = self
                    .targets
                    .iter()
                    .any(|o| !o.label.is_empty() && o.item.is_some() && o.item == item.container);
                match item
                    .sub
                    .filter(|_| t.point_to_sub && t.state == Retrieval::None)
                {
                    Some(sub) => {
                        if controlled != Some(sub)
                            && let Some(p) = sim.physics().submarine_world_position(sub)
                        {
                            out.push((k, t.label.clone(), p));
                        }
                    }
                    None if in_labelled => {}
                    None => out.push((k, t.label.clone(), item.position)),
                }
            }
            if !t.continue_before && !t.retrieved() {
                break;
            }
        }
        out
    }

    /// Where the targets are that are not retrieved and that the player
    /// does not carry, with their submarine (HUD icons).
    pub fn open(&self, sim: &Simulation) -> Vec<([f32; 2], Option<usize>)> {
        self.targets
            .iter()
            .filter(|t| !t.retrieved())
            .filter_map(|t| sim.mission_item(t.item?))
            .filter(|i| i.holder.is_none() || i.holder != sim.controlled())
            .map(|i| (i.position, i.sub))
            .collect()
    }

    /// The items the round looks for (other missions leave them alone).
    pub fn items(&self) -> impl Iterator<Item = EntityId> {
        self.targets.iter().filter_map(|t| t.item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefab(xml: &str) -> MissionPrefab {
        let doc = abyssal_xml::Document::parse(xml).unwrap();
        let c = abyssal_content::missions::MissionContent::build(&[
            abyssal_content::missions::MissionSource {
                root: &doc.root,
                priority: 0,
                package: Default::default(),
                folder: String::new(),
                resolve: &|_| None,
            },
        ]);
        (*c.prefabs[0]).clone()
    }

    #[test]
    fn targets_follow_the_seed() {
        let p = prefab(
            r#"<Missions><SalvageMission identifier="s"><ChooseRandom>
              <Target itemidentifier="a" spawntype="Cave" requireretrieval="PickedUp" minamount="1" maxamount="3">
                <Target itemidentifier="b" minamount="2" maxamount="2"/></Target>
              <Target itemidentifier="c" amount="2"/></ChooseRandom>
              <Target itemidentifier="d"><ChooseRandom><StatusEffect type="OnSpawn"/></ChooseRandom></Target>
            </SalvageMission></Missions>"#,
        );
        // The same draws by hand: one pick, then one amount for the first.
        let mut rng = MtRandom::new(abyssal_core::random::string_to_int("ab")).unwrap();
        let first = random_index(&mut rng, 2) == Some(0);
        let expected = if first { 3 * rng.next_range(1, 4) } else { 2 };
        let t = targets(&p, "ab");
        assert_eq!(t.len() as i32, expected + 1);
        assert!(!t.last().unwrap().effects.is_empty());
        let seeds: Vec<usize> = ["a", "b", "c", "d", "e", "f"]
            .iter()
            .map(|s| targets(&p, s).len())
            .collect();
        assert!(seeds.iter().any(|n| *n != seeds[0]), "{seeds:?}");
        // Children inherit from their parent and let the next ones go on.
        let nested = ["a", "b", "c", "d", "e", "f"]
            .iter()
            .map(|s| targets(&p, s))
            .find(|t| t.iter().any(|t| t.parent.is_some()))
            .unwrap();
        let child = nested.iter().find(|t| t.parent.is_some()).unwrap();
        assert_eq!(
            (child.spawn_type, child.required),
            (CAVE, Retrieval::PickedUp)
        );
        assert!(child.continue_before && !nested[0].continue_before);
    }

    #[test]
    fn states_only_go_forward() {
        let p = prefab(
            r#"<Missions><SalvageMission identifier="s" itemidentifier="x" requireretrieval="PickedUp"/></Missions>"#,
        );
        let mut t = targets(&p, "").remove(0);
        assert!(!t.advance(Retrieval::Interact));
        assert!(t.advance(Retrieval::PickedUp), "retrieved now");
        assert!(!t.advance(Retrieval::RetrievedToSub), "was already");
        assert!(!t.advance(Retrieval::PickedUp));
        assert_eq!(t.state, Retrieval::RetrievedToSub);
    }
}
