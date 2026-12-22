// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Diving gear rules: whether a hull needs diving gear, whether a
//! character has it, and the bot's per-decision gear facts.
//!
//! Rules: docs/specs/ai-human.md §4.2 step 1 (protected from pressure),
//! §4.3 (ignore oxygen), §7.1 (does a hull need gear), §7.2 (does the
//! character have gear); docs/specs/ai-objectives.md §12 (suitable pressure
//! protection, minimum oxygen).
//!
//! Without a level the real-world depth is 1 (`character-health.md`
//! constant), so every vanilla suit is suitable for the depth.
//! The wearable's pressure protection is read from the `PressureProtection`
//! value its `OnWearing` effects assign to the character.

use abyssal_content::prefabs::inventory::slot;
use abyssal_content::status_effects::{ActionType, TargetFlags};
use bevy_ecs::prelude::{Entity, World};

use super::hulls;
use super::items;
use crate::sim::characters::health::{AfflictionRegistry, DEPTH_WITHOUT_LEVEL, Healths};
use crate::sim::effects::ItemFx;
use crate::sim::inventory::Inventories;
use crate::sim::water::{GapState, HullState};

/// Tag of a diving suit.
pub const SUIT_TAG: &str = "deepdiving";
/// Tag of a diving mask.
pub const MASK_TAG: &str = "lightdiving";
/// Tag of an oxygen source.
pub const OXYGEN_TAG: &str = "oxygensource";
/// Tag of a suit that may stay on indoors.
pub const INDOORS_TAG: &str = "divinggear_wearableindoors";

// Matches original behaviour: gear thresholds (ai-human.md §7.1, §7.2,
// ai-objectives.md §12).
/// Minimum oxygen (percent) of a gear search in the bot's own sub.
pub const MIN_OXYGEN: f32 = 10.0;
const TINY_OXYGEN: f32 = 0.01;
const SUIT_DEPTH_MARGIN: f32 = 500.0;
const OUTSIDE_GAP_OPEN: f32 = 0.55;
const GEAR_SEARCH_DEPTH: usize = 5;
const WATER_SUIT: f32 = 90.0;
const WATER_AIR: f32 = 60.0;
const WET_ROOM_WATER: f32 = 10.0;
const LOW_HULL_OXYGEN: f32 = 31.0;
/// Oxygen amount below which a character is "low on oxygen" (§7.4).
pub const LOW_OXYGEN_AMOUNT: f32 = 100.0;

/// Suit or mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GearKind {
    /// Diving suit (`deepdiving`).
    Suit,
    /// Diving mask (`lightdiving`).
    Mask,
}

impl GearKind {
    /// The item tag.
    pub fn tag(self) -> &'static str {
        match self {
            Self::Suit => SUIT_TAG,
            Self::Mask => MASK_TAG,
        }
    }

    /// The other kind (find safety's retries, §14.3 step 2).
    pub fn flip(self) -> Self {
        match self {
            Self::Suit => Self::Mask,
            Self::Mask => Self::Suit,
        }
    }
}

/// What §7.1 reads of a hull.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HullFacts {
    /// Water percentage.
    pub water: f32,
    /// Oxygen percentage.
    pub oxygen: f32,
    /// Lethal pressure.
    pub lethal: f32,
    /// Wet room.
    pub wet_room: bool,
    /// Some hull of its depth-5 connected set has an open gap to outside.
    pub gaps_to_outside: bool,
}

/// The result of §7.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Need {
    /// Diving gear is needed.
    pub gear: bool,
    /// A suit is needed (a mask does not do).
    pub suit: bool,
}

impl Need {
    /// The gear kind to fetch.
    pub fn kind(self) -> GearKind {
        if self.suit {
            GearKind::Suit
        } else {
            GearKind::Mask
        }
    }
}

/// §7.1 on plain facts. `needs_air` = the character needs air and its
/// low-oxygen resistance is below 1; `order_here` = the current order
/// operates an item in this hull.
pub fn need(hull: Option<&HullFacts>, needs_air: bool, immune: bool, order_here: bool) -> Need {
    match hull {
        None => {
            let suit = !immune;
            Need {
                gear: needs_air || suit,
                suit,
            }
        }
        Some(h) if h.water > WATER_SUIT || h.lethal > 0.0 || h.gaps_to_outside => {
            let suit = !immune && (h.lethal > 0.0 || h.gaps_to_outside || order_here);
            Need {
                gear: needs_air || suit,
                suit,
            }
        }
        Some(h)
            if h.water > WATER_AIR
                || (h.wet_room && h.water > WET_ROOM_WATER)
                || h.oxygen < LOW_HULL_OXYGEN =>
        {
            Need {
                gear: needs_air,
                suit: false,
            }
        }
        Some(_) => Need::default(),
    }
}

/// A gear item as §7.2 examines it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Candidate {
    /// Equipped in the kind's slots.
    pub equipped: bool,
    /// Suitable for the depth (masks always).
    pub suitable: bool,
    /// Condition percentages of the oxygen sources that count (the
    /// restricted slot's, when the container has one).
    pub tanks: Vec<f32>,
}

/// What a §7.2 query requires.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Check {
    /// An oxygen source above `min_oxygen` is required.
    pub oxygen: bool,
    /// Minimum oxygen (condition percent, strict).
    pub min_oxygen: f32,
    /// Suits must be suitable for the depth.
    pub suitable: bool,
}

impl Check {
    /// The defaults: oxygen required (above 0 %), suitable suits.
    pub const DEFAULT: Self = Self {
        oxygen: true,
        min_oxygen: 0.0,
        suitable: true,
    };

    /// No oxygen requirement (wearing the gear at all).
    pub const WORN: Self = Self {
        oxygen: false,
        min_oxygen: 0.0,
        suitable: false,
    };
}

/// §7.2 on plain candidates (inventory order): only the first equipped
/// (and, when asked, suitable) item is examined.
pub fn first_passes(candidates: &[Candidate], check: Check) -> bool {
    let Some(first) = candidates
        .iter()
        .find(|c| c.equipped && (!check.suitable || c.suitable))
    else {
        return false;
    };
    !check.oxygen || first.tanks.iter().any(|&t| t > check.min_oxygen)
}

/// The minimum oxygen of gear searches (§7.2, `ai-objectives.md` §12):
/// 10 % inside a sub of the bot's team unless a source with ≥ 10 % is
/// already carried, else 0.01 %.
pub fn min_oxygen(in_own_sub: bool, carries_good_tank: bool) -> f32 {
    if in_own_sub && !carries_good_tank {
        MIN_OXYGEN
    } else {
        TINY_OXYGEN
    }
}

/// Find safety's priority rules for gear (§14.2 inside, steps 1–2).
/// `Some(p)` decides the priority; `None` falls through to the later rules.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PriorityFacts {
    /// Low on oxygen (oxygen amount < 100).
    pub low_oxygen: bool,
    /// Head in water.
    pub head_in_water: bool,
    /// Wears a suit (no oxygen requirement).
    pub wears_suit: bool,
    /// Has diving gear with an oxygen source.
    pub has_gear_with_oxygen: bool,
    /// A find-diving-gear objective is active.
    pub gear_search: bool,
    /// The hull's need.
    pub need: Need,
    /// Has the needed suit (min oxygen).
    pub has_suit: bool,
    /// Has the needed gear (min oxygen).
    pub has_gear: bool,
    /// Failed to find a suit for the depth before.
    pub failed_depth: bool,
}

/// §14.2 inside steps 1–2.
pub fn safety_gear_priority(f: &PriorityFacts) -> Option<f32> {
    let suffocating_in_suit = f.low_oxygen && !f.head_in_water && f.wears_suit;
    let drowning = !f.gear_search && f.low_oxygen && f.head_in_water && !f.has_gear_with_oxygen;
    if suffocating_in_suit || drowning {
        return Some(100.0);
    }
    let lacking = if f.need.suit {
        !f.has_suit
    } else {
        f.need.gear && !f.has_gear
    };
    if lacking {
        if f.need.suit && f.failed_depth && f.wears_suit {
            return Some(0.0);
        }
        return Some(100.0);
    }
    None
}

// ---------------------------------------------------------------------------
// World adapters.

/// The hull facts of §7.1.
pub fn hull_facts(world: &World, hull: Entity) -> Option<HullFacts> {
    let h = world.get::<HullState>(hull)?;
    let volume = h.volume();
    let pct = |v: f32| {
        if volume > 0.0 {
            v / volume * 100.0
        } else {
            0.0
        }
    };
    Some(HullFacts {
        water: pct(h.water),
        oxygen: pct(h.oxygen),
        lethal: h.lethal,
        wet_room: h.is_wet_room,
        gaps_to_outside: gaps_to_outside(world, hull),
    })
}

/// §7.1 "gaps to outside": some hull of the depth-5 connected set
/// (closed gaps skipped) has an open (> 0.55) gap that is not room to room.
pub fn gaps_to_outside(world: &World, hull: Entity) -> bool {
    hulls::connected(world, hull, GEAR_SEARCH_DEPTH, true)
        .into_iter()
        .any(|h| {
            world.get::<HullState>(h).is_some_and(|hs| {
                hs.gaps.iter().any(|&g| {
                    world
                        .get::<GapState>(g)
                        .is_some_and(|gs| !gs.is_room_to_room() && gs.open > OUTSIDE_GAP_OPEN)
                })
            })
        })
}

/// The real-world depth at a character's world y (`ai-objectives.md`
/// §12; `level-generation.md` §25; no level or no body: 1 m).
pub fn depth(world: &World, character: Entity) -> f32 {
    if world
        .get_resource::<crate::sim::level::LevelState>()
        .is_none()
    {
        return DEPTH_WITHOUT_LEVEL;
    }
    let Some(rd) = world.get::<crate::sim::characters::Ragdoll>(character) else {
        return DEPTH_WITHOUT_LEVEL;
    };
    let Some(physics) = world.get_resource::<crate::sim::Physics>() else {
        return DEPTH_WITHOUT_LEVEL;
    };
    let Some(body) = rd
        .collider()
        .map(|c| c.body)
        .or_else(|| rd.limbs.first().map(|l| l.body))
        .and_then(|b| physics.0.solver().body(b))
    else {
        return DEPTH_WITHOUT_LEVEL;
    };
    let offset = rd.sub.map_or(0.0, |s| {
        let frames = world.get_resource::<crate::sim::SubFrames>();
        frames.map_or(0.0, |f| {
            f.world.get(s).copied().unwrap_or([0.0; 2])[1]
                - f.hidden.get(s).copied().unwrap_or([0.0; 2])[1]
        })
    });
    crate::sim::level::depth_at(world, body.position().y * 100.0 + offset)
}

/// The pressure protection a wearable gives its wearer: the largest
/// `PressureProtection` its `OnWearing` effects assign to the character.
pub fn wearable_protection(world: &World, item: Entity) -> f32 {
    let Some(fx) = world.get::<ItemFx>(item) else {
        return 0.0;
    };
    fx.effects
        .effects
        .iter()
        .filter(|e| {
            e.action == ActionType::OnWearing && e.targets.0 & TargetFlags::CHARACTER.0 != 0
        })
        .flat_map(|e| e.property_effects.iter())
        .filter(|p| p.name.eq_ignore_ascii_case("pressureprotection"))
        .filter_map(|p| p.value.number())
        .fold(0.0, f32::max)
}

/// Suitable pressure protection (`ai-objectives.md` §12): suits need the
/// real-world depth at the bot (`depth`) + 500; masks are always suitable.
pub fn suitable(world: &World, item: Entity, kind: GearKind, depth: f32) -> bool {
    match kind {
        GearKind::Mask => true,
        GearKind::Suit => wearable_protection(world, item) >= depth + SUIT_DEPTH_MARGIN,
    }
}

/// Condition percentages of the oxygen sources inside `item` that count
/// (§7.2): those of the slot restricted to oxygen sources when the
/// container has one, else all.
pub fn tanks(world: &World, item: Entity) -> Vec<f32> {
    let (Some(id), Some(store)) = (
        items::id_of(world, item),
        world.get_resource::<Inventories>(),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &inv in store.owned_by(id) {
        let Some(i) = store.get(inv) else {
            continue;
        };
        let restricted = oxygen_slot(store, inv);
        for (k, s) in i.slots.iter().enumerate() {
            if restricted.is_some_and(|r| r != k) {
                continue;
            }
            for &t in s {
                if let Some(e) = items::entity_of(world, t)
                    && items::has_tag(world, e, OXYGEN_TAG)
                {
                    out.push(items::condition_pct(world, e));
                }
            }
        }
    }
    out
}

/// The slot of a container restricted to oxygen sources (a sub-container
/// list naming `oxygensource`), if any.
pub fn oxygen_slot(store: &Inventories, inv: crate::sim::inventory::InvId) -> Option<usize> {
    let c = store.get(inv)?.container()?;
    c.rules.iter().position(|r| {
        r.list.is_some()
            && c.list(r.list).iter().any(|d| {
                d.identifiers
                    .iter()
                    .any(|i| i.eq_ignore_ascii_case(OXYGEN_TAG))
            })
    })
}

/// Slot types a gear kind must be equipped in.
fn slots_of(kind: GearKind) -> Option<u32> {
    match kind {
        GearKind::Suit => Some(slot::OUTER_CLOTHES | slot::INNER_CLOTHES),
        GearKind::Mask => None,
    }
}

/// The candidates of a kind in the character's inventory (recursive,
/// inventory order).
pub fn candidates(world: &World, character: Entity, kind: GearKind) -> Vec<Candidate> {
    let (Some(cid), Some(store)) = (
        items::id_of(world, character),
        world.get_resource::<Inventories>(),
    ) else {
        return Vec::new();
    };
    items::inventory_items(world, character)
        .into_iter()
        .filter(|&i| items::matches(world, i, kind.tag()))
        .map(|i| Candidate {
            equipped: items::id_of(world, i)
                .is_some_and(|iid| store.has_equipped(cid, iid, slots_of(kind))),
            suitable: suitable(world, i, kind, depth(world, character)),
            tanks: tanks(world, i),
        })
        .collect()
}

/// §7.2 for one kind, or for "diving gear" (suit or mask) with `None`.
pub fn has(world: &World, character: Entity, kind: Option<GearKind>, check: Check) -> bool {
    match kind {
        Some(k) => first_passes(&candidates(world, character, k), check),
        None => {
            has(world, character, Some(GearKind::Suit), check)
                || has(world, character, Some(GearKind::Mask), check)
        }
    }
}

/// The first worn item of a kind (no oxygen or depth requirement).
pub fn worn_of(world: &World, character: Entity, kind: GearKind) -> Option<Entity> {
    let cid = items::id_of(world, character)?;
    let store = world.get_resource::<Inventories>()?;
    items::inventory_items(world, character)
        .into_iter()
        .filter(|&i| items::matches(world, i, kind.tag()))
        .find(|&i| {
            items::id_of(world, i).is_some_and(|iid| store.has_equipped(cid, iid, slots_of(kind)))
        })
}

/// Carries an oxygen source with at least this condition percentage.
pub fn carries_tank(world: &World, character: Entity, min: f32) -> bool {
    items::inventory_items(world, character)
        .into_iter()
        .any(|i| items::has_tag(world, i, OXYGEN_TAG) && items::condition_pct(world, i) >= min)
}

/// What a character needs of air and pressure protection (`ai-pathfinding.md`
/// §4.8, §7.1 step 3.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Air {
    /// Needs air.
    pub needs_air: bool,
    /// Its low-oxygen resistance is 1: it cannot suffocate.
    pub breathless: bool,
    /// Pressure protection (m).
    pub protection: f32,
    /// Immune to pressure or protected at this depth.
    pub protected: bool,
}

impl Air {
    /// Reads the facts of any character; one without health needs air.
    pub fn read(world: &World, character: Entity) -> Self {
        let health = items::id_of(world, character)
            .and_then(|id| world.get_resource::<Healths>()?.0.get(&id));
        let (Some(h), Some(r)) = (health, world.get_resource::<AfflictionRegistry>()) else {
            return Self {
                needs_air: true,
                breathless: false,
                protection: 0.0,
                protected: false,
            };
        };
        let resistance =
            r.0.prefabs
                .get(h.known.oxygenlow)
                .map_or(0.0, |p| h.resistance(&r.0, p, None));
        let immune = !h.needs_air || h.has_flag(&r.0, "immunetopressure") || h.god_mode;
        Self {
            needs_air: h.needs_air,
            breathless: !h.needs_air || resistance >= 1.0,
            protection: h.pressure_protection,
            protected: immune || h.pressure_protection >= depth(world, character),
        }
    }
}

/// The bot's own gear facts for one decision.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Facts {
    /// Needs air and its low-oxygen resistance is below 1.
    pub needs_air: bool,
    /// Immune to pressure (no air needed, the ability flag, god mode).
    pub immune: bool,
    /// Protected from pressure (immune, or protection ≥ the depth).
    pub pressure_protected: bool,
    /// Ignores oxygen (§4.3): diving gear with an oxygen source.
    pub ignores_oxygen: bool,
    /// Oxygen amount < 100.
    pub low_oxygen: bool,
    /// Oxygen available to breathe (0…100).
    pub oxygen_available: f32,
    /// Wears a suit (any oxygen).
    pub wears_suit: bool,
    /// Minimum oxygen of gear searches (§7.2).
    pub min_oxygen: f32,
}

impl Facts {
    /// Reads the facts of a character in `sub` (`own_sub` = a sub of its
    /// team).
    pub fn read(world: &World, character: Entity, own_sub: bool) -> Self {
        let id = items::id_of(world, character);
        let health = id.and_then(|id| world.get_resource::<Healths>()?.0.get(&id));
        let reg = world.get_resource::<AfflictionRegistry>();
        let suit_for_depth = has(
            world,
            character,
            Some(GearKind::Suit),
            Check {
                oxygen: false,
                ..Check::DEFAULT
            },
        );
        let (needs_air, immune, protected, low_oxygen, available) = match (health, reg) {
            (Some(h), Some(r)) => {
                // Matches original behaviour: the ability flag name.
                let immune = !h.needs_air || h.has_flag(&r.0, "immunetopressure") || h.god_mode;
                let resistance =
                    r.0.prefabs
                        .get(h.known.oxygenlow)
                        .map_or(0.0, |p| h.resistance(&r.0, p, None));
                let in_water = world
                    .get::<crate::sim::characters::Ragdoll>(character)
                    .is_some_and(|rd| rd.in_water);
                (
                    h.needs_air && resistance < 1.0,
                    immune,
                    immune || h.pressure_protection >= depth(world, character) || suit_for_depth,
                    h.oxygen(in_water) < LOW_OXYGEN_AMOUNT,
                    h.oxygen_available,
                )
            }
            _ => (true, false, suit_for_depth, false, 100.0),
        };
        Self {
            needs_air,
            immune,
            pressure_protected: protected,
            ignores_oxygen: has(world, character, None, Check::DEFAULT),
            low_oxygen,
            oxygen_available: available,
            wears_suit: worn_of(world, character, GearKind::Suit).is_some(),
            min_oxygen: min_oxygen(own_sub, carries_tank(world, character, MIN_OXYGEN)),
        }
    }

    /// The gear check with the search minimum.
    pub fn check(&self) -> Check {
        Check {
            min_oxygen: self.min_oxygen,
            ..Check::DEFAULT
        }
    }
}

/// Refreshes the bot's gear facts and the hull of the item its current
/// order operates (once per decision, before the safety flags).
pub(crate) fn refresh(m: &super::manager::Manager, cx: &mut super::objective::Cx<'_>) {
    // Only in a submarine of the bot's own team (§7.2).
    let team = crate::sim::info::team_of(cx.world, cx.me());
    let own_sub = cx
        .body
        .sub
        .is_some_and(|s| super::conduct::sub_team(cx.world, s) == team);
    cx.brain.gear = Facts::read(cx.world, cx.me(), own_sub);
    cx.brain.order_item_hull = match m.current_order_objective().map(|o| &o.kind) {
        Some(super::objective::Kind::Operate(op)) => {
            super::objectives::item_hull(cx.world, op.item)
        }
        _ => None,
    };
    cx.brain.combat_active = m
        .objectives
        .iter()
        .any(|o| matches!(o.kind, super::objective::Kind::Combat(_)) && o.priority > 0.0);
    cx.brain.returning = m
        .objectives
        .iter()
        .any(|o| matches!(o.kind, super::objective::Kind::Return(_)));
    cx.brain.out_on_duty = m.current_objective().is_some_and(|c| {
        use super::objective::Kind;
        c.any_active(&|o| matches!(o.kind, Kind::Rescue(_) | Kind::Trip(_)))
    });
}

/// §7.1 for the bot at a hull (`None` = outside).
pub fn bot_need(cx: &super::objective::Cx<'_>, hull: Option<Entity>) -> Need {
    let facts = hull.and_then(|h| hull_facts(cx.world, h));
    let order_here = hull.is_some() && cx.brain.order_item_hull == hull;
    need(
        facts.as_ref(),
        cx.brain.gear.needs_air,
        cx.brain.gear.immune,
        order_here,
    )
}

/// The bot lacks what `need` asks for (§7.2 with the search minimum;
/// suits need the depth unless a suit search for the depth failed).
pub fn lacks(cx: &super::objective::Cx<'_>, need: Need) -> bool {
    let mut check = cx.brain.gear.check();
    if need.suit {
        check.suitable = !cx.brain.failed_suit_depth;
        !has(cx.world, cx.me(), Some(GearKind::Suit), check)
    } else {
        need.gear && !has(cx.world, cx.me(), None, check)
    }
}

#[cfg(test)]
mod tests {
    use bevy_ecs::prelude::{Entity, World};

    use super::*;
    use crate::entities::{Gap, Hull, Rect};
    use crate::sim::ai::brain::Brain;
    use crate::sim::ai::hulls::SafetyFlags;
    use crate::sim::ai::objectives::safety::{accumulate, retry, retry_tick};
    use crate::sim::ai::steering::Steering;
    use crate::sim::ai::unequip::{self, Decision, TreeVerdict, container_score};
    use crate::sim::water::{GapState, HullState};

    fn hull(water: f32, oxygen: f32) -> HullFacts {
        HullFacts {
            water,
            oxygen,
            ..HullFacts::default()
        }
    }

    const SUIT: Need = Need {
        gear: true,
        suit: true,
    };
    const MASK: Need = Need {
        gear: true,
        suit: false,
    };

    #[test]
    fn needs_gear_branches() {
        // No hull: a suit unless immune.
        assert_eq!(need(None, true, false, false), SUIT);
        assert_eq!(need(None, true, true, false), MASK);
        assert_eq!(need(None, false, true, false), Need::default());
        // Water above 90 % alone asks for a mask; the operate-order rule
        // turns it into a suit.
        assert_eq!(need(Some(&hull(91.0, 100.0)), true, false, false), MASK);
        assert_eq!(need(Some(&hull(91.0, 100.0)), true, false, true), SUIT);
        assert_eq!(need(Some(&hull(91.0, 100.0)), true, true, true), MASK);
        // Lethal pressure and gaps to outside: a suit.
        let lethal = HullFacts {
            lethal: 50.0,
            ..hull(0.0, 100.0)
        };
        assert_eq!(need(Some(&lethal), true, false, false), SUIT);
        let open = HullFacts {
            gaps_to_outside: true,
            ..hull(0.0, 100.0)
        };
        assert_eq!(need(Some(&open), true, false, false), SUIT);
        assert_eq!(need(Some(&open), false, false, false), SUIT);
        // A mask for much water, a wet room above 10 %, oxygen below 31 %.
        assert_eq!(need(Some(&hull(61.0, 100.0)), true, false, false), MASK);
        assert_eq!(
            need(Some(&hull(60.0, 100.0)), true, false, false),
            Need::default()
        );
        let wet = |w: f32| HullFacts {
            wet_room: true,
            ..hull(w, 100.0)
        };
        assert_eq!(need(Some(&wet(10.0)), true, false, false), Need::default());
        assert_eq!(need(Some(&wet(11.0)), true, false, false), MASK);
        assert_eq!(need(Some(&hull(0.0, 30.0)), true, false, false), MASK);
        assert_eq!(
            need(Some(&hull(0.0, 31.0)), true, false, false),
            Need::default()
        );
        // Low oxygen does not matter to a character that needs no air.
        assert_eq!(
            need(Some(&hull(0.0, 10.0)), false, false, false),
            Need::default()
        );
        assert_eq!(MASK.kind(), GearKind::Mask);
        assert_eq!(SUIT.kind(), GearKind::Suit);
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn spawn_hull(world: &mut World, r: Rect, oxygen_pct: f32) -> Entity {
        let volume = r.w as f32 * r.h as f32;
        world
            .spawn(HullState::from_record(
                &Hull {
                    water: 0.0,
                    oxygen: volume * oxygen_pct / 100.0,
                    is_wet_room: false,
                    room_name: String::new(),
                    ambient_light: [0; 4],
                    ballast_flora: None,
                    paint: String::new(),
                },
                &r,
                0,
            ))
            .id()
    }

    fn outer_gap(world: &mut World, h: Entity, open: f32) -> Entity {
        let mut g = GapState::from_record(
            &Gap {
                horizontal: true,
                open,
            },
            &rect(0, 0, 10, 100),
            0,
            false,
            0,
        );
        g.links = vec![h];
        let e = world.spawn(g).id();
        if let Some(mut hs) = world.get_mut::<HullState>(h) {
            hs.gaps.push(e);
        }
        e
    }

    #[test]
    fn gaps_to_outside_open_threshold() {
        let mut world = World::new();
        let a = spawn_hull(&mut world, rect(0, 0, 500, 200), 100.0);
        let b = spawn_hull(&mut world, rect(500, 0, 500, 200), 100.0);
        // a ↔ b through an open door; b has a hull breach.
        let mut door = GapState::from_record(
            &Gap {
                horizontal: true,
                open: 1.0,
            },
            &rect(495, 0, 10, 200),
            0,
            false,
            0,
        );
        door.links = vec![a, b];
        let d = world.spawn(door).id();
        for h in [a, b] {
            world.get_mut::<HullState>(h).expect("hull").gaps.push(d);
        }
        let breach = outer_gap(&mut world, b, 0.55);
        assert!(!gaps_to_outside(&world, a), "0.55 is not open enough");
        world.get_mut::<GapState>(breach).expect("gap").open = 0.56;
        assert!(gaps_to_outside(&world, a), "0.56 through the open door");
        assert!(gaps_to_outside(&world, b));
        // A closed door hides the breach (closed gaps are skipped).
        world.get_mut::<GapState>(d).expect("door").open = 0.0;
        assert!(!gaps_to_outside(&world, a));
        let f = hull_facts(&world, b).expect("facts");
        assert!(f.gaps_to_outside && (f.oxygen - 100.0).abs() < 0.01);
    }

    fn cand(equipped: bool, suitable: bool, tanks: &[f32]) -> Candidate {
        Candidate {
            equipped,
            suitable,
            tanks: tanks.to_vec(),
        }
    }

    #[test]
    fn has_gear_first_item_and_tanks() {
        let search = Check {
            min_oxygen: MIN_OXYGEN,
            ..Check::DEFAULT
        };
        // A worn suit with a 50 % tank passes; with an empty tank or none
        // it does not.
        assert!(first_passes(&[cand(true, true, &[50.0])], search));
        assert!(!first_passes(&[cand(true, true, &[0.0])], Check::DEFAULT));
        assert!(!first_passes(&[cand(true, true, &[])], Check::DEFAULT));
        // The minimum is strict: exactly 10 % fails the search check.
        assert!(!first_passes(&[cand(true, true, &[10.0])], search));
        assert!(first_passes(&[cand(true, true, &[10.5])], search));
        // Without the oxygen requirement any worn one counts.
        assert!(first_passes(&[cand(true, false, &[])], Check::WORN));
        // Not worn → no.
        assert!(!first_passes(&[cand(false, true, &[90.0])], search));
        // Only the first matching item is examined.
        let two = [cand(true, true, &[0.0]), cand(true, true, &[90.0])];
        assert!(!first_passes(&two, Check::DEFAULT));
        // An unsuitable suit is skipped when suitability is required.
        let depth = [cand(true, false, &[90.0]), cand(true, true, &[90.0])];
        assert!(first_passes(&depth, Check::DEFAULT));
        assert!(!first_passes(
            &depth[..1],
            Check {
                suitable: true,
                ..Check::DEFAULT
            }
        ));
        // Minimum oxygen of searches (§7.2).
        assert_eq!(min_oxygen(true, false), MIN_OXYGEN);
        assert_eq!(min_oxygen(true, true), 0.01);
        assert_eq!(min_oxygen(false, false), 0.01);
    }

    #[test]
    fn find_safety_gear_priorities() {
        let base = PriorityFacts::default();
        assert_eq!(safety_gear_priority(&base), None);
        // Suffocating in a suit.
        let f = PriorityFacts {
            low_oxygen: true,
            wears_suit: true,
            has_suit: true,
            has_gear: true,
            ..base
        };
        assert_eq!(safety_gear_priority(&f), Some(100.0));
        // Head under water in a suit is not "suffocating in a suit"; with
        // gear with oxygen it is not drowning either.
        let f2 = PriorityFacts {
            head_in_water: true,
            has_gear_with_oxygen: true,
            ..f
        };
        assert_eq!(safety_gear_priority(&f2), None);
        // Drowning without gear, unless a gear search runs.
        let drown = PriorityFacts {
            low_oxygen: true,
            head_in_water: true,
            ..base
        };
        assert_eq!(safety_gear_priority(&drown), Some(100.0));
        assert_eq!(
            safety_gear_priority(&PriorityFacts {
                gear_search: true,
                ..drown
            }),
            None
        );
        // The hull needs more gear than worn.
        let mask_needed = PriorityFacts { need: MASK, ..base };
        assert_eq!(safety_gear_priority(&mask_needed), Some(100.0));
        assert_eq!(
            safety_gear_priority(&PriorityFacts {
                has_gear: true,
                ..mask_needed
            }),
            None
        );
        // A suit needed: a mask does not do.
        let suit_needed = PriorityFacts {
            need: SUIT,
            has_gear: true,
            ..base
        };
        assert_eq!(safety_gear_priority(&suit_needed), Some(100.0));
        // After a failed suit search for the depth, some suit worn → 0.
        assert_eq!(
            safety_gear_priority(&PriorityFacts {
                failed_depth: true,
                wears_suit: true,
                ..suit_needed
            }),
            Some(0.0)
        );
    }

    #[test]
    fn find_safety_retries_and_accumulation() {
        let (mut n, mut t) = (0u32, 0.0f32);
        assert_eq!(retry(&mut n, &mut t, GearKind::Suit), Some(GearKind::Mask));
        assert_eq!(retry(&mut n, &mut t, GearKind::Mask), Some(GearKind::Suit));
        assert_eq!(retry(&mut n, &mut t, GearKind::Suit), None, "two retries");
        assert_eq!(t, 5.0);
        for _ in 0..299 {
            retry_tick(&mut n, &mut t, 1.0 / 60.0);
        }
        assert_eq!(n, 2, "the timer still runs");
        for _ in 0..2 {
            retry_tick(&mut n, &mut t, 1.0 / 60.0);
        }
        assert_eq!(n, 0, "the expired timer resets the count");
        assert!(retry(&mut n, &mut t, GearKind::Suit).is_some());
        // Accumulation: +(100 − s)/s at or below 40, −10/s above, 0 at 100.
        assert!((accumulate(0.0, 36.0, false, 1.0) - 64.0).abs() < 1e-4);
        assert!((accumulate(50.0, 60.0, false, 1.0) - 40.0).abs() < 1e-4);
        assert_eq!(accumulate(50.0, 100.0, false, 1.0 / 60.0), 0.0);
        assert!(accumulate(50.0, 100.0, true, 1.0 / 60.0) > 49.0);
        assert_eq!(accumulate(99.0, 0.0, false, 1.0), 100.0);
    }

    #[test]
    fn unequip_decisions() {
        let base = unequip::Facts {
            hull_has_oxygen: true,
            oxygen_available: 100.0,
            ..unequip::Facts::default()
        };
        let both = Decision {
            suit: true,
            mask: true,
        };
        let none = Decision::default();
        // The hull needs gear: nothing changes.
        assert_eq!(
            unequip::decide(&unequip::Facts {
                hull_needs_gear: true,
                ..base
            }),
            None
        );
        // A keep-on reason keeps both.
        assert_eq!(
            unequip::decide(&unequip::Facts { keep: true, ..base }),
            Some(none)
        );
        // Safe again: both come off; idle removes both.
        assert_eq!(unequip::decide(&base), Some(both));
        assert_eq!(
            unequip::decide(&unequip::Facts {
                idle_current: true,
                ..base
            }),
            Some(both)
        );
        // A player-team bot with a wait order keeps the suit.
        assert_eq!(
            unequip::decide(&unequip::Facts {
                player_wait: true,
                ..base
            }),
            Some(Decision {
                suit: false,
                mask: true
            })
        );
        // A go-to needing gear on its path forbids both.
        assert_eq!(
            unequip::decide(&unequip::Facts {
                tree: TreeVerdict::PathNeedsGear,
                ..base
            }),
            Some(none)
        );
        // Mimic: removed exactly when the followed one has no gear.
        assert_eq!(
            unequip::decide(&unequip::Facts {
                tree: TreeVerdict::Mimic {
                    followed_has_gear: true
                },
                ..base
            }),
            Some(none)
        );
        // Suffocating in a suit with oxygen in the hull: the suit comes off
        // even in a hull that needs gear, unless find safety is current
        // with oxygen available.
        let suff = unequip::Facts {
            suffocating: true,
            hull_needs_gear: true,
            keep: true,
            ..base
        };
        assert_eq!(
            unequip::decide(&suff),
            Some(Decision {
                suit: true,
                mask: true
            })
        );
        assert_eq!(
            unequip::decide(&unequip::Facts {
                find_safety_current: true,
                ..suff
            }),
            Some(none)
        );
        assert_eq!(
            unequip::decide(&unequip::Facts {
                find_safety_current: true,
                oxygen_available: 0.5,
                ..suff
            }),
            Some(Decision {
                suit: true,
                mask: true
            })
        );
        // §7.5 scores.
        assert_eq!(
            container_score(false, true, true, true, false, true, true),
            0.0
        );
        assert_eq!(
            container_score(true, true, true, false, false, false, false),
            10.0
        );
        assert_eq!(
            container_score(true, true, false, true, false, true, false),
            0.0
        );
        assert_eq!(
            container_score(true, false, false, true, false, true, false),
            5.0
        );
        assert_eq!(
            container_score(true, false, false, false, true, true, false),
            2.0
        );
        assert_eq!(
            container_score(true, false, false, false, false, false, false),
            1.0
        );
        assert_eq!(
            container_score(true, false, false, false, false, true, true),
            0.5
        );
        assert_eq!(
            container_score(true, false, false, false, false, true, false),
            0.0
        );
    }

    fn brain(ignores_oxygen: bool) -> Brain {
        let mut b = Brain::new(
            Steering::new(0.0, 0.0),
            0.0,
            0.0,
            0.0,
            abyssal_content::jobs::IdleBehavior::default(),
        );
        b.gear.ignores_oxygen = ignores_oxygen;
        b.flags = SafetyFlags {
            oxygen: ignores_oxygen,
            ..SafetyFlags::default()
        };
        b
    }

    /// §4.4: each bot refreshes a hull with its own flags; a suited bot's
    /// "safe" does not make a low-oxygen hull safe for an unsuited one.
    #[test]
    fn hull_safety_is_per_bot() {
        let mut world = World::new();
        let h = spawn_hull(&mut world, rect(0, 0, 600, 200), 25.0);
        let me = world.spawn_empty().id();
        let other = world.spawn_empty().id();
        let pos = [300.0, -100.0];
        let mut suited = brain(true);
        let mut unsuited = brain(false);
        suited.refresh(&world, me, h, pos);
        unsuited.refresh(&world, other, h, pos);
        assert!(!suited.is_unsafe(Some(h)), "oxygen ignored with a tank");
        assert!(unsuited.is_unsafe(Some(h)), "safety 39 ≤ 40");
        // The cache keeps the value for 0.5 s whatever the flags.
        suited.flags.oxygen = false;
        suited.refresh(&world, me, h, pos);
        assert!(!suited.is_unsafe(Some(h)), "cached");
        for k in &mut suited.known {
            k.2 -= 0.5;
        }
        suited.refresh(&world, me, h, pos);
        assert!(suited.is_unsafe(Some(h)), "recomputed with the new flags");
        // Oxygen recovers: each bot clears it only on its own refresh.
        world.get_mut::<HullState>(h).expect("hull").oxygen = 600.0 * 200.0;
        for k in &mut unsuited.known {
            k.2 = 0.0;
        }
        unsuited.refresh(&world, other, h, pos);
        assert!(!unsuited.is_unsafe(Some(h)));
        assert!(suited.is_unsafe(Some(h)), "no refresh, still stale");
    }
}
