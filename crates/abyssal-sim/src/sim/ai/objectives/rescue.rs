// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! First aid: who needs it, bringing the unconscious to safety, choosing and
//! applying medicine, CPR.
//!
//! Rules: docs/specs/ai-objectives.md §8 (the loop is in [`super::loops`]).

use std::collections::BTreeMap;

use bevy_ecs::prelude::{Entity, World};

use super::get_item::{GetItem, ItemPriority};
use super::goto::{GoTo, GoToTarget};
use super::lerp;
use super::safety::{Choice, FindSafety};
use crate::sim::EntityOrder;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::ai::summary::Summary;
use crate::sim::ai::{Line, conduct, hulls, items};
use crate::sim::characters::health::treatment::Patient;
use crate::sim::characters::{AnimState, Character, Ragdoll, drag};
use crate::sim::inventory::Inventories;

// Matches original behaviour: `ai-objectives.md` §8.
const HEALTHY: f32 = 75.0;
/// The bot itself, or somebody with the order to rescue.
const HEALTHY_STRICT: f32 = 90.0;
/// The priority of the worst case.
pub const EMERGENCY: f32 = 90.0;
const TREAT_DELAY: f32 = 0.5;
const AFTER_TREATMENT: f32 = 2.0;
const CLOSE_ENOUGH: f32 = 100.0;
const FAR: f32 = 5000.0;
const HULL_SEARCH: f32 = 1.0;
/// Available oxygen below this suffocates.
const LOW_OXYGEN: f32 = 30.0;
/// Named in a line at most.
const NAMED: usize = 4;

/// The character's profession is healing.
pub fn is_medic(world: &World, e: Entity) -> bool {
    crate::sim::info::info_of(world, e)
        .and_then(|i| i.job.as_ref())
        .is_some_and(|j| j.identifier().eq_ignore_ascii_case("medicaldoctor"))
}

/// How well a character is (0…100, §8.1); 100 without a health model.
pub fn vitality_factor(world: &World, e: Entity) -> f32 {
    Patient::read(world, e).map_or(100.0, |p| p.vitality_factor())
}

fn threshold(cx: &Cx<'_>, target: Entity) -> f32 {
    if target == cx.me() || cx.orders.has("rescue") {
        HEALTHY_STRICT
    } else {
        HEALTHY
    }
}

fn name_of(world: &World, e: Entity) -> String {
    crate::sim::info::info_of(world, e).map_or_else(
        || {
            let species = world.get::<Character>(e).map(|c| c.species.to_lowercase());
            format!("@character.{}", species.unwrap_or_default())
        },
        |i| i.display_name().to_owned(),
    )
}

/// Another crew bot that is awake and busy with saving itself or others, or
/// fighting.
fn busy(world: &World, others: &[Summary], me: Entity, target: Entity) -> bool {
    target != me
        && others
            .iter()
            .any(|s| s.e == target && !s.controlled && s.hands_full)
        && world
            .get::<Character>(target)
            .is_some_and(|c| c.enabled && !c.incapacitated)
}

/// Who judges, and what it knows of the wounded.
#[derive(Debug, Clone, Copy)]
pub struct Eyes {
    /// The bot.
    pub me: Entity,
    /// It has the order to rescue.
    pub ordered: bool,
    /// It thinks the wounded one's room unsafe.
    pub danger: bool,
    /// The wounded one hurt it lately.
    pub grudge: bool,
}

impl Eyes {
    fn of(cx: &Cx<'_>, hull: Option<Entity>, t: Entity) -> Self {
        Self {
            me: cx.me(),
            ordered: cx.orders.has("rescue"),
            danger: cx.brain.is_unsafe(hull),
            grudge: cx.brain.attacks.grudge(t) > 0.0,
        }
    }
}

/// Somebody the bot should treat (§8.1).
pub fn valid(cx: &mut Cx<'_>, t: Entity) -> bool {
    use crate::sim::scripting::{instead_of_rescue, rescue_target};
    if let Some(instead) = instead_of_rescue(cx.world, t) {
        return instead;
    }
    let own = wants_treatment(cx, t);
    rescue_target(cx.world, t, own)
}

fn wants_treatment(cx: &mut Cx<'_>, t: Entity) -> bool {
    let hull = cx.world.get::<Character>(t).and_then(|c| c.hull);
    let eyes = Eyes::of(cx, hull, t);
    match judge(cx.world, cx.others, eyes, t) {
        Verdict::Treat => true,
        Verdict::Minor => {
            let started = cx.world.resource::<crate::sim::TickCount>().0 as f64 * crate::sim::STEP;
            if !first_word(cx, t) {
                return false;
            }
            if started > 5.0 {
                let name = name_of(cx.world, t);
                let key = format!("notreatableafflictions{name}");
                cx.say_line(&Line {
                    identifier: "dialogignoreminorinjuries",
                    key: &key,
                    fallback: None,
                    args: &[("targetname", name)],
                    delay: 1.0,
                    interval: 10.0,
                });
            }
            false
        }
        Verdict::No => false,
    }
}

/// The bot would speak of `t`'s small wounds now, and has not yet: once for
/// each character, never of itself. Who was seen in the first seconds of a
/// round counts as spoken of (§8.1).
fn first_word(cx: &mut Cx<'_>, t: Entity) -> bool {
    let first = t != cx.me()
        && cx.on_player_team()
        && !cx.brain.treating
        && !cx.brain.minor_wounds.contains(&t);
    if first {
        cx.brain.minor_wounds.push(t);
    }
    first
}

/// A wounded character the bot tells the crew about.
pub fn valid_for_report(cx: &Cx<'_>, t: Entity) -> bool {
    let hull = cx.world.get::<Character>(t).and_then(|c| c.hull);
    judge(cx.world, cx.others, Eyes::of(cx, hull, t), t) == Verdict::Treat
}

/// Another bot would treat the character it is told about.
pub fn accepts(world: &World, others: &[Summary], who: &Summary, t: Entity) -> bool {
    let eyes = Eyes {
        me: who.e,
        ordered: who.rescues,
        danger: false,
        grudge: false,
    };
    judge(world, others, eyes, t) == Verdict::Treat
}

/// What a bot thinks of a character's wounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// None of its business.
    No,
    /// Too little to bother.
    Minor,
    /// Needs treatment.
    Treat,
}

/// The rules of §8.1 "Valid target".
pub fn judge(w: &World, others: &[Summary], eyes: Eyes, t: Entity) -> Verdict {
    let me = eyes.me;
    let Some(ch) = w.get::<Character>(t) else {
        return Verdict::No;
    };
    let team = |e| crate::sim::info::team_of(w, e);
    if !ch.alive
        || ch.removed
        || !ch.enabled
        // A psychosis hides them, or something else does.
        || crate::sim::presentation::is_invisible(w, t)
        || conduct::is_instigator(w, t)
        || team(t) != team(me)
        || !hulls::friendly(w, me, t)
    {
        return Verdict::No;
    }
    if !eyes.ordered && ((t != me && !is_medic(w, me)) || eyes.danger) {
        return Verdict::No;
    }
    let sub = conduct::sub_of(w, t);
    let reachable = match conduct::sub_of(w, me) {
        Some(s) => ch.hull.is_some() && conduct::subs_connected(w, Some(s), sub),
        None => sub.is_none(),
    };
    if !reachable
        || busy(w, others, me, t)
        || ch
            .hull
            .is_some_and(|h| !hulls::enemies_in(w, me, h).is_empty())
        || eyes.grudge
    {
        return Verdict::No;
    }
    let Some(p) = Patient::read(w, t) else {
        return Verdict::No;
    };
    let v = p.vitality_factor();
    let treatable = !p.treatable(false).is_empty();
    let healthy = if t == me || eyes.ordered {
        HEALTHY_STRICT
    } else {
        HEALTHY
    };
    if treatable && v < healthy {
        Verdict::Treat
    } else if treatable || v < 100.0 {
        Verdict::Minor
    } else {
        Verdict::No
    }
}

/// Another active medic is aboard: others leave the wounded to it.
fn medic_aboard(cx: &Cx<'_>) -> bool {
    let me = cx.me();
    cx.others.iter().any(|s| {
        s.e != me
            && conduct::fellow(cx.world, me, s.e)
            && is_medic(cx.world, s.e)
            && conduct::subs_connected(cx.world, cx.body.sub, conduct::sub_of(cx.world, s.e))
    })
}

/// How urgent the loop's targets are, 0…100 (§8.1, inverted).
pub fn urgency(o: &Objective, cx: &Cx<'_>, targets: &[Entity]) -> f32 {
    let me = cx.me();
    if targets.is_empty() || (!o.is_order && !is_medic(cx.world, me) && medic_aboard(cx)) {
        return 0.0;
    }
    let mut worst = targets
        .iter()
        .map(|&t| vitality_factor(cx.world, t))
        .fold(100.0, f32::min);
    if targets.contains(&me) {
        if Patient::read(cx.world, me).is_some_and(|p| p.bleeding() > 10.0) {
            worst = 0.0;
        }
        worst /= 2.0;
    }
    100.0 - worst
}

/// Rescue one character (§8.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Rescue {
    /// Who.
    pub target: Entity,
    goto: Option<u64>,
    /// The go-to leads to the safe room.
    dragging: bool,
    get: Option<u64>,
    tank: Option<u64>,
    ignore_oxygen: bool,
    safe: Option<Entity>,
    search: Box<FindSafety>,
    search_timer: f32,
    timer: f32,
    did_cpr: bool,
}

impl Rescue {
    /// New.
    pub fn new(target: Entity) -> Self {
        Self {
            target,
            goto: None,
            dragging: false,
            get: None,
            tank: None,
            ignore_oxygen: false,
            safe: None,
            search: Box::default(),
            search_timer: 0.0,
            timer: 0.0,
            did_cpr: false,
        }
    }

    /// Reset.
    pub fn reset(&mut self) {
        *self = Self {
            did_cpr: self.did_cpr,
            ..Self::new(self.target)
        };
    }

    /// Priority (§8.2).
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        if o.abandon {
            return o.priority;
        }
        let (w, me) = (&*cx.world, cx.me());
        let Some(hull) = w.get::<Character>(self.target).map(|c| c.hull) else {
            o.abandon = true;
            return 0.0;
        };
        if cx.body.hull.is_some() && hull.is_some_and(|h| !hulls::enemies_in(w, me, h).is_empty()) {
            o.abandon = true;
            return 0.0;
        }
        let Some(p) = items::world_pos(w, self.target) else {
            return 0.0;
        };
        let ruin = cx.body.sub.is_some_and(|s| {
            crate::sim::events::world::submarine_type(w, s)
                .is_some_and(|t| t.eq_ignore_ascii_case("ruin"))
        });
        let up = if cx.body.sub.is_some() && !ruin {
            2.0
        } else {
            1.0
        };
        let d = (p[0] - cx.body.world[0]).abs() + up * (p[1] - cx.body.world[1]).abs();
        let near = if cx.body.hull.is_some() && hull == cx.body.hull {
            1.0
        } else {
            lerp(1.0, 0.1, (d / FAR).clamp(0.0, 1.0))
        };
        let need = 1.0 - vitality_factor(w, self.target) / 100.0;
        EMERGENCY * (o.devotion / 100.0 + need * near * o.modifier).clamp(0.0, 1.0)
    }

    /// Completed: well enough.
    pub fn completed(&self, cx: &Cx<'_>) -> bool {
        vitality_factor(cx.world, self.target) >= threshold(cx, self.target)
    }

    /// Says so and lets go.
    pub fn on_completed(&mut self, cx: &mut Cx<'_>) {
        self.let_go(cx);
        if self.target == cx.me() || !cx.speaks() {
            return;
        }
        let name = name_of(cx.world, self.target);
        let key = format!("targethealed{name}");
        cx.say_line(&Line {
            identifier: if self.did_cpr {
                "DialogTargetResuscitated"
            } else {
                "DialogTargetHealed"
            },
            key: &key,
            fallback: None,
            args: &[("targetname", name)],
            delay: 1.0,
            interval: 60.0,
        });
    }

    fn let_go(&self, cx: &mut Cx<'_>) {
        let me = cx.me();
        drag::release(cx.world, me);
        set_cpr(cx.world, me, false);
    }

    /// Act (§8.2).
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let (me, t) = (cx.me(), self.target);
        let Some(ch) = cx.world.get::<Character>(t).cloned() else {
            o.abandon = true;
            return;
        };
        if ch.removed || !ch.alive {
            self.let_go(cx);
            o.abandon = true;
            return;
        }
        let other = cx
            .world
            .get::<crate::sim::interaction::Interactor>(t)
            .and_then(|s| s.selected_by)
            .filter(|&b| b != me);
        if let Some(b) = other {
            let skill = |e| crate::sim::info::skill_level(cx.world, e, "medical");
            o.abandon = crate::sim::ai::reactions::is_player(cx.world, b) || skill(me) < skill(b);
            return;
        }
        let near = t == me || within_reach(cx.world, me, t);
        if t != me && ch.incapacitated {
            let held = drag::selected(cx.world, me) == Some(t);
            if ((!self.ignore_oxygen && held) || near) && self.help_breathing(o, cx, &ch) {
                return;
            }
            if cx.body.sub.is_some() && ch.hull.is_some_and(|h| !self.safe_for(cx, h)) {
                self.bring_out(o, cx, &ch, held, near);
            }
        }
        if !o.subs.is_empty() {
            return;
        }
        if !near {
            self.go_to_patient(o, cx);
            return;
        }
        if t != me && drag::selected(cx.world, me) != Some(t) {
            self.announce(
                cx,
                "DialogFoundWoundedTarget",
                "foundwoundedtarget",
                ch.hull,
            );
        }
        self.treat(o, cx);
    }

    /// The room is safe for the patient.
    fn safe_for(&self, cx: &Cx<'_>, hull: Entity) -> bool {
        let g = crate::sim::ai::gear::Facts::read(cx.world, self.target, true);
        let pos = items::world_pos(cx.world, self.target).unwrap_or_default();
        let flags = hulls::SafetyFlags {
            oxygen: g.ignores_oxygen,
            ..hulls::SafetyFlags::default()
        };
        let o = crate::sim::ai::body::origin(cx.world, cx.body.sub);
        let pos = [pos[0] - o[0], pos[1] - o[1]];
        let safety = hulls::safety(
            cx.world,
            self.target,
            Some(hull),
            None,
            pos,
            g.pressure_protected,
            flags,
        );
        safety >= hulls::SAFE
    }

    /// Step 2, the suit: what is empty or burns lungs goes out of it; one
    /// without air comes off or gets a tank. True while a tank is on its
    /// way.
    fn help_breathing(&mut self, o: &mut Objective, cx: &mut Cx<'_>, ch: &Character) -> bool {
        use crate::sim::ai::gear::{MASK_TAG, SUIT_TAG};
        let (me, t) = (cx.me(), self.target);
        let worn = |w: &World, tag: &str| {
            items::worn(w, t)
                .into_iter()
                .filter(|&i| items::has_tag(w, i, tag))
                .collect::<Vec<_>>()
        };
        let suits = worn(cx.world, SUIT_TAG);
        let gear = suits
            .first()
            .copied()
            .or_else(|| worn(cx.world, MASK_TAG).first().copied());
        if let Some(g) = gear {
            for i in items::contained(cx.world, g) {
                if items::condition_pct(cx.world, i) <= 0.0
                    || items::has_tag(cx.world, i, "weldingfuel")
                {
                    items::drop_item(cx.world, me, i);
                }
            }
        }
        let Some(&suit) = suits.first() else {
            return false;
        };
        let air = cx
            .world
            .get_resource::<crate::sim::characters::health::Healths>()
            .and_then(|h| h.0.get(&ch.id))
            .map_or(100.0, |h| h.oxygen_available);
        let lethal = ch
            .hull
            .and_then(|h| cx.world.get::<crate::sim::water::HullState>(h))
            .is_none_or(|h| h.lethal > 0.0);
        let take_off = air < LOW_OXYGEN && !lethal;
        if take_off {
            for s in suits {
                items::drop_item(cx.world, me, s);
            }
            return false;
        }
        let filled = |w: &World, g: Entity| {
            items::contained(w, g)
                .into_iter()
                .any(|i| items::has_tag(w, i, "oxygensource") && items::condition_pct(w, i) > 0.0)
        };
        if self.tank.is_some() {
            return o.has_sub(self.tank.unwrap_or_default());
        }
        if self.ignore_oxygen || suits.iter().any(|&s| filled(cx.world, s)) {
            return false;
        }
        let spare = |w: &World, who: Entity| {
            items::inventory_items(w, who).into_iter().find(|&i| {
                items::has_tag(w, i, "oxygensource")
                    && items::condition_pct(w, i) > 1.0
                    && super::stowing::holder(w, i).is_none_or(|c| !items::has_tag(w, c, "diving"))
            })
        };
        let Some(tank) = spare(cx.world, t).or_else(|| spare(cx.world, me)) else {
            return false;
        };
        // From one pocket into the suit: both are within reach.
        if !items::contain(cx.world, me, suit, tank) {
            self.ignore_oxygen = true;
        }
        false
    }

    /// Step 2, the room: takes hold of the patient and drags it to a safe
    /// one.
    fn bring_out(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        ch: &Character,
        held: bool,
        near: bool,
    ) {
        if !held {
            if ch.hull.is_some_and(|h| cx.brain.visible.contains(&h)) {
                self.announce(
                    cx,
                    "DialogFoundUnconsciousTarget",
                    "foundunconscioustarget",
                    ch.hull,
                );
            }
            if near {
                drag::select(cx.world, cx.body.e, self.target);
            } else if self.goto.is_none() {
                self.go_to_patient(o, cx);
            }
            return;
        }
        if self.safe.is_none() {
            if self.search_timer > 0.0 {
                self.search_timer -= cx.dt;
                return;
            }
            let choice = Choice {
                other_subs: true,
                visible: false,
            };
            let Some(found) = self.search.best_hull(cx, choice) else {
                return;
            };
            self.safe = found;
            self.search_timer = HULL_SEARCH * cx.rand(0.9, 1.1);
        }
        let Some(safe) = self.safe.filter(|s| cx.body.hull != Some(*s)) else {
            return;
        };
        if self.dragging && self.goto.is_some_and(|g| o.has_sub(g)) {
            return;
        }
        o.subs.clear();
        let uid = cx.uid();
        let mut g = GoTo::new(GoToTarget::Entity(safe), 0.0);
        g.cannot_reach = Some("dialogcannotreachplace");
        g.priority = Some(0.0);
        self.dragging = true;
        self.goto = Some(o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false));
    }

    fn go_to_patient(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let uid = cx.uid();
        let mut g = GoTo::new(GoToTarget::Entity(self.target), CLOSE_ENOUGH);
        g.cannot_reach = Some("dialogcannotreachpatient");
        g.priority = Some(0.0);
        g.allow_outside = true;
        self.dragging = false;
        self.goto = Some(o.add_sub(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))), false));
    }

    fn announce(&self, cx: &mut Cx<'_>, line: &str, key: &str, hull: Option<Entity>) {
        let name = name_of(cx.world, self.target);
        let key = format!("{key}{name}");
        let hull = hull.and_then(|h| items::id_of(cx.world, h));
        crate::sim::ai::say_line(
            cx.world,
            cx.body.id,
            &Line {
                identifier: line,
                key: &key,
                fallback: None,
                args: &[("targetname", name)],
                delay: 1.0,
                interval: 60.0,
            },
            hull,
        );
    }

    /// Choosing and applying a treatment (§8.3).
    fn treat(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let (me, t) = (cx.me(), self.target);
        cx.brain.steering.reset();
        cx.brain.steering.reset_path();
        // The patient holds still.
        if t != me && !crate::sim::ai::reactions::is_player(cx.world, t) {
            cx.brain.hold_still = Some(t);
        }
        if self.timer > 0.0 {
            self.timer -= cx.dt;
            return;
        }
        self.timer = TREAT_DELAY;
        let unconscious = cx
            .world
            .get::<Character>(t)
            .is_some_and(|c| c.incapacitated);
        let Some(p) = Patient::read(cx.world, t) else {
            o.abandon = true;
            return;
        };
        let cpr = if p.oxygen() < 0.0 {
            -100.0 * p.oxygen()
        } else {
            0.0
        };
        let mut best: Option<(f32, Entity, Option<usize>)> = None;
        for a in p.by_severity() {
            for (item, worth) in p.suitable(a.place) {
                if worth <= 0.0 {
                    continue;
                }
                let found = find_medicine(cx.world, me, &item).or_else(|| {
                    unconscious
                        .then(|| find_medicine(cx.world, t, &item))
                        .flatten()
                });
                let Some(found) = found else {
                    continue;
                };
                let total = worth * p.worth(&a, &item);
                if total > best.map_or(0.0, |b| b.0) {
                    best = Some((total, found, p.limb_of(&a)));
                }
            }
        }
        let everything = p.suitable(None);
        if let Some((_, item, limb)) = best.filter(|b| b.0 > cpr) {
            if t != me {
                drag::select(cx.world, me, t);
            }
            set_cpr(cx.world, me, false);
            if let Err(e) = crate::sim::medical::apply_treatment(cx.world, Some(me), t, item, limb)
            {
                tracing::debug!("a bot's treatment was refused: {e:?}");
            }
            self.timer = AFTER_TREATMENT;
            return;
        }
        let home = cx
            .body
            .sub
            .is_some_and(|s| conduct::may_use(cx.world, me, s));
        if home {
            if everything.values().any(|&v| v > cpr) && !self.fetch(o, cx, &everything, cpr) {
                return;
            }
        } else if !unconscious {
            self.cannot_treat(cx);
            o.abandon = true;
            return;
        }
        if t != me {
            if cpr > 0.0 {
                drag::select(cx.world, me, t);
                set_cpr(cx.world, me, true);
                self.did_cpr = true;
            } else {
                self.let_go(cx);
            }
        }
    }

    /// Step 4: gets something that helps; false when nothing exists and the
    /// bot gives up.
    fn fetch(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        worth: &BTreeMap<String, f32>,
        cpr: f32,
    ) -> bool {
        let mut list: Vec<(&String, f32)> = worth
            .iter()
            .filter(|(_, v)| **v > cpr)
            .map(|(k, v)| (k, *v))
            .collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        list.retain(|(k, _)| {
            cx.world
                .resource::<EntityOrder>()
                .items
                .iter()
                .any(|&i| items::identifier(cx.world, i).is_some_and(|x| x.eq_ignore_ascii_case(k)))
        });
        if list.is_empty() {
            if cpr <= 0.0 {
                self.cannot_treat(cx);
                o.abandon = true;
                return false;
            }
            return true;
        }
        if self.target != cx.me() && cx.speaks() {
            let name = name_of(cx.world, self.target);
            let key = format!("listrequiredtreatments{name}");
            let names: Vec<&str> = list.iter().take(NAMED).map(|(k, _)| k.as_str()).collect();
            // The client joins the names with the language's "or" texts.
            let treatments = format!("#or:{}", names.join("|"));
            cx.say_line(&Line {
                identifier: "DialogListRequiredTreatments",
                key: &key,
                fallback: None,
                args: &[("targetname", name), ("treatmentlist", treatments)],
                delay: 2.0,
                interval: 60.0,
            });
        }
        let carried: Vec<String> = items::inventory_items(cx.world, cx.me())
            .into_iter()
            .filter_map(|i| items::identifier(cx.world, i))
            .collect();
        let wanted: Vec<(String, f32)> = worth
            .iter()
            .filter(|(k, v)| **v > 0.0 && !carried.iter().any(|c| c.eq_ignore_ascii_case(k)))
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        let tags: Vec<&str> = wanted.iter().map(|(k, _)| k.as_str()).collect();
        let mut g = GetItem::tags(&tags, true);
        g.item_priority = ItemPriority::Medicine(std::sync::Arc::new(wanted.clone()));
        g.spawn_if_missing =
            !cx.on_player_team() && !crate::sim::npcs::team1_outpost_level(cx.world);
        o.remove_sub(self.get);
        let uid = cx.uid();
        self.get = Some(o.add_sub(
            Objective::new(uid, "getitem", Kind::GetItem(Box::new(g))),
            false,
        ));
        true
    }

    fn cannot_treat(&self, cx: &mut Cx<'_>) {
        if !cx.speaks() {
            return;
        }
        let name = name_of(cx.world, self.target);
        let line = if self.target == cx.me() {
            "dialogcannottreatself"
        } else {
            "dialogcannottreatpatient"
        };
        cx.say_line(&Line {
            identifier: line,
            key: "cannottreatpatient",
            fallback: None,
            args: &[("name", name)],
            delay: 0.0,
            interval: 20.0,
        });
    }

    /// Child callbacks.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        let uid = Some(child.uid);
        if uid == self.goto {
            self.goto = None;
            if !done {
                if self.dragging {
                    // As good as it gets.
                    self.safe = cx.body.hull;
                } else {
                    o.abandon = true;
                }
            }
            return true;
        }
        if uid == self.get {
            self.get = None;
            if !done {
                self.cannot_treat(cx);
                o.abandon = true;
            }
            return true;
        }
        false
    }
}

/// The bot can lay hands on the character.
fn within_reach(world: &World, me: Entity, t: Entity) -> bool {
    let spaces = crate::sim::interaction::reach::Spaces::capture(world);
    crate::sim::interaction::reach::who(world, me, &spaces).is_some_and(|who| {
        crate::sim::interaction::reach::can_interact_character(world, &who, t, &spaces)
    })
}

/// The CPR animation on or off.
fn set_cpr(world: &mut World, e: Entity, on: bool) {
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
        if on {
            rd.anim.state = AnimState::Cpr;
        } else if rd.anim.state == AnimState::Cpr {
            rd.anim.state = AnimState::None;
        }
    }
}

/// A medical item in a character's inventory (§8.4): in its slots first,
/// then in the containers it carries, the largest first.
fn find_medicine(world: &World, who: Entity, identifier: &str) -> Option<Entity> {
    let id = items::id_of(world, who)?;
    let store = world.get_resource::<Inventories>()?;
    let direct: Vec<Entity> = store
        .get(store.character_inventory(id)?)?
        .all_items()
        .into_iter()
        .filter_map(|i| items::entity_of(world, i))
        .collect();
    let is =
        |e: Entity| items::identifier(world, e).is_some_and(|i| i.eq_ignore_ascii_case(identifier));
    if let Some(&i) = direct.iter().find(|&&i| is(i)) {
        return Some(i);
    }
    let slots = |e: Entity| {
        items::id_of(world, e)
            .and_then(|i| store.owned_by(i).first().copied())
            .and_then(|i| store.get(i))
            .map_or(0, |i| i.slots.len())
    };
    let mut bags = direct;
    bags.sort_by_key(|&b| std::cmp::Reverse(slots(b)));
    fn within(
        world: &World,
        bag: Entity,
        is: &dyn Fn(Entity) -> bool,
        depth: u8,
    ) -> Option<Entity> {
        let inner = items::contained(world, bag);
        inner.iter().copied().find(|&i| is(i)).or_else(|| {
            (depth > 0)
                .then(|| inner.iter().find_map(|&i| within(world, i, is, depth - 1)))
                .flatten()
        })
    }
    bags.into_iter().find_map(|b| within(world, b, &is, 8))
}
