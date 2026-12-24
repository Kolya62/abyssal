// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The plan of the player's outpost: where its modules and the ordered ones
//! are, where another one has room, and moving them.
//!
//! Rules: `docs/specs/home-harbor/05-building.md` §4, §5.

use abyssal_content::home_harbor::modules::{Module, ModulePlan, Opening};
use abyssal_content::outposts::modules::Sides;
use abyssal_sim::outpost::geometry::BRect;
use abyssal_sim::{EntityId, Rect};

use super::orders::{self, LONGEST_HALLWAY, Order};
use super::shop;
use crate::round::{RoundContent, RoundView};

/// Matches original behaviour: modules side by side may overlap this much on
/// each side, the hulls of moved ones that much, and a hallway is wider than
/// its door by this on each side.
const BESIDE: i32 = 16;
const HULLS: i32 = 32;
const WIDER: i32 = 10;
/// The original looks at its plan on the screen, where some pixels of the
/// outpost are less than one. Generated modules touch by that much.
const TINY: i32 = 8;

/// What a box of the plan is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// A module that stands there, by its index.
    Placed(usize),
    /// The nth order.
    Ordered(usize),
    /// One that is being looked at.
    New,
}

/// How a box hangs on another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Join {
    /// The gap it hangs on.
    pub gap: EntityId,
    /// The index of the module that has the gap.
    pub owner: usize,
    /// Where that gap is.
    pub at: BRect,
    /// Its own gap.
    pub own: [f32; 2],
    /// The hallway goes left or right.
    pub horizontal: bool,
    /// The side of the owner it is on.
    pub side: Sides,
}

/// A module in the plan, in the outpost's coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// What it is.
    pub what: What,
    /// Around its hulls.
    pub hulls: BRect,
    /// Around its walls, where it stands already.
    pub walls: Option<BRect>,
    /// What it hangs on.
    pub join: Option<Join>,
    /// Nothing may stand above it.
    pub alone: bool,
}

fn centre(r: &BRect) -> [f32; 2] {
    [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0]
}

impl Block {
    /// From the gap it hangs on to its own.
    pub fn hallway(&self) -> Option<([f32; 2], [f32; 2])> {
        self.join.map(|j| (centre(&j.at), j.own))
    }

    /// The hallway as the plan shows it: up to the middle of the module.
    fn passage(&self) -> Option<BRect> {
        let j = self.join?;
        let c = centre(&self.hulls);
        let mut r = j.at;
        if j.horizontal {
            (r.x, r.w) = (r.x.min(c[0] as i32), (r.x - c[0] as i32).abs());
        } else {
            (r.y, r.h) = (r.y.min(c[1] as i32), (r.y - c[1] as i32).abs());
        }
        Some(r.shrunk(-WIDER))
    }

    /// The line of that hallway.
    fn line(&self) -> Option<([f32; 2], [f32; 2])> {
        let j = self.join?;
        let (from, c) = (centre(&j.at), centre(&self.hulls));
        let to = if j.horizontal {
            [c[0], from[1]]
        } else {
            [from[0], c[1]]
        };
        Some((from, to))
    }

    fn shift(&mut self, by: [f32; 2], with_owner: bool) {
        self.hulls = self.hulls.moved(by);
        self.walls = self.walls.map(|w| w.moved(by));
        if let Some(j) = &mut self.join {
            j.own = [j.own[0] + by[0], j.own[1] + by[1]];
            if with_owner {
                j.at = j.at.moved(by);
            }
        }
    }
}

/// The whole plan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Its modules; the first one is where submarines dock.
    pub blocks: Vec<Block>,
    /// The gaps of the modules: id, module, where.
    gaps: Vec<(EntityId, usize, BRect)>,
}

/// Where a gap of a module is, `rect` being where its file has it.
fn gap_at(rect: &Rect, moved: [f32; 2]) -> BRect {
    BRect::from_rect(rect).moved(moved)
}

/// A module file's plan and one of its openings.
fn opening_of(content: &RoundContent, order: &Order) -> Option<(ModulePlan, Opening, bool)> {
    let mut all = content.map.home_harbor.modules.iter();
    let m = all.find(|m| m.identifier.eq_ignore_ascii_case(&order.module))?;
    let plan = plan_of(content, m)?;
    let opening = *plan.openings.get(usize::try_from(order.opening).ok()?)?;
    Some((plan, opening, m.nothing_above))
}

/// The plan in a module's file.
pub fn plan_of(content: &RoundContent, m: &Module) -> Option<ModulePlan> {
    ModulePlan::read(&orders::file_of(content, m)?.1.root())
}

/// The plan of the outpost the round is at; `None` when it is not the
/// player's.
pub fn plan(view: &RoundView<'_>, content: &RoundContent) -> Option<Plan> {
    let outpost = shop::outpost(view)?;
    let placed = shop::placed(view);
    let mut out = Plan::default();
    let position = |index: usize| {
        let m = placed.iter().find(|m| m.index == index)?;
        let by = outpost.orders.moved(index);
        Some([m.moved[0] + by[0], m.moved[1] + by[1]])
    };
    for m in placed {
        let Some(p) = position(m.index) else { continue };
        for (id, rect) in &m.gaps {
            out.gaps.push((*id, m.index, gap_at(rect, p)));
        }
    }
    for m in placed {
        let Some(p) = position(m.index) else { continue };
        let own = m.this_gap.and_then(|g| out.gap(g)).map(|(_, r)| centre(&r));
        let join = m.previous_gap.zip(own).and_then(|(gap, own)| {
            let (owner, at) = out.gap(gap)?;
            Some(Join {
                gap,
                owner,
                at,
                own,
                horizontal: at.w < at.h,
                side: m.own_side.opposite(),
            })
        });
        out.blocks.push(Block {
            what: What::Placed(m.index),
            hulls: m.hulls.moved(p),
            walls: Some(m.walls.moved(p)),
            join,
            alone: orders::definition(content, &m.file).is_some_and(|d| d.nothing_above),
        });
    }
    for (k, order) in outpost.orders.modules.iter().enumerate() {
        let gap = u16::try_from(order.gap).ok().map(EntityId);
        let block = opening_of(content, order).and_then(|(plan, opening, alone)| {
            out.block(&plan, &opening, gap?, order.hallway, alone)
        });
        out.blocks.extend(block.map(|b| Block {
            what: What::Ordered(k),
            ..b
        }));
    }
    Some(out)
}

impl Plan {
    /// A gap: its module and where it is.
    pub fn gap(&self, id: EntityId) -> Option<(usize, BRect)> {
        let found = self.gaps.iter().find(|(g, _, _)| *g == id);
        found.map(|(_, m, r)| (*m, *r))
    }

    /// The gaps of one module.
    pub fn gaps_of(&self, module: usize) -> impl Iterator<Item = (EntityId, BRect)> {
        let all = self.gaps.iter().filter(move |(_, m, _)| *m == module);
        all.map(|(g, _, r)| (*g, *r))
    }

    /// A module at a gap of the outpost.
    pub fn block(
        &self,
        plan: &ModulePlan,
        opening: &Opening,
        gap: EntityId,
        hallway: f32,
        alone: bool,
    ) -> Option<Block> {
        let (owner, at) = self.gap(gap)?;
        let side = orders::sides(opening.side).opposite();
        let horizontal = matches!(side, Sides::LEFT | Sides::RIGHT);
        let mut own = centre(&at);
        own[usize::from(!horizontal)] += hallway;
        let [x, y, w, h] = opening.rect;
        // The opening is measured from the middle of the hulls.
        let middle = [own[0] - (x + w / 2) as f32, own[1] - (y - h / 2) as f32];
        let [_, _, w, h] = plan.hull_bounds;
        Some(Block {
            what: What::New,
            hulls: BRect {
                x: middle[0] as i32 - w / 2,
                y: middle[1] as i32 - h / 2,
                w,
                h,
            },
            walls: None,
            join: Some(Join {
                gap,
                owner,
                at,
                own,
                horizontal,
                side,
            }),
            alone,
        })
    }

    fn placed(&self, index: usize) -> Option<&Block> {
        { self.blocks.iter() }.find(|b| b.what == What::Placed(index))
    }

    /// Whether a block hangs on another.
    fn hangs(a: &Block, on: &Block) -> bool {
        a.join.is_some_and(|j| on.what == What::Placed(j.owner))
    }

    /// A block's hallway goes through others, or theirs through it; those
    /// in `along` move with it.
    fn blocked(&self, b: &Block, along: &[What]) -> bool {
        let others = || {
            let all = self.blocks.iter();
            all.filter(|o| o.what != b.what && !along.contains(&o.what))
        };
        let through = b
            .passage()
            .is_some_and(|p| others().any(|o| !Self::hangs(b, o) && p.intersects(&o.hulls)));
        let crossed = || {
            others().any(|o| {
                let p = o.passage().filter(|_| !Self::hangs(o, b));
                p.is_some_and(|p| p.intersects(&b.hulls.shrunk(TINY)))
            })
        };
        let crossing = || {
            let owner = b.join.map(|j| j.owner);
            others().any(|o| {
                let theirs = o.join.map(|j| j.owner);
                let apart = theirs.is_some()
                    && (theirs != owner || matches!(o.what, What::Ordered(_)))
                    && !Self::hangs(b, o);
                match (b.line(), o.line().filter(|_| apart)) {
                    (Some(a), Some(b)) => cross(a, b),
                    _ => false,
                }
            })
        };
        through || crossed() || crossing()
    }

    /// Whether a block stands in others, or its hallway goes through them.
    fn collides(&self, b: &Block) -> bool {
        let stands_in = |o: &Block| {
            let near =
                matches!(o.what, What::Placed(_)) && (Self::hangs(b, o) || (Self::hangs(o, b)));
            let less = if near { BESIDE } else { TINY };
            b.hulls.shrunk(less).intersects(&o.hulls.shrunk(less))
        };
        self.blocked(b, &[]) || { self.blocks.iter() }.any(|o| o.what != b.what && stands_in(o))
    }

    /// It reaches farther down than where submarines dock.
    fn below_dock(&self, b: &Block) -> bool {
        let first = self.blocks.first();
        first.is_some_and(|f| b.hulls.y < f.hulls.y)
    }

    /// It is above something nothing may be above, or the other way round:
    /// true for the first.
    fn above(&self, b: &Block) -> Option<bool> {
        let over = |a: &BRect, r: &BRect| {
            a.top() > r.top() && a.right() > r.x + BESIDE && a.x < r.right() - BESIDE
        };
        for o in self.blocks.iter().filter(|o| o.what != b.what) {
            if o.alone && over(&b.hulls, &o.hulls) {
                return Some(true);
            }
            if b.alone && over(&o.hulls, &b.hulls) {
                return Some(false);
            }
        }
        None
    }

    /// Whether there is room for a block.
    pub fn check(&self, b: &Block) -> Result<(), NoRoom> {
        match self.above(b) {
            Some(true) => Err(NoRoom::Above),
            Some(false) => Err(NoRoom::Below),
            None if self.below_dock(b) => Err(NoRoom::Dock),
            None if self.collides(b) => Err(NoRoom::Overlaps),
            None => Ok(()),
        }
    }

    /// A module and everything that hangs on it.
    pub fn with_others(&self, what: What) -> Vec<What> {
        let mut out = vec![what];
        let mut k = 0;
        while let Some(at) = out.get(k).copied() {
            k += 1;
            let hang = { self.blocks.iter() }
                .filter(|b| b.join.is_some_and(|j| at == What::Placed(j.owner)));
            out.extend(hang.map(|b| b.what));
        }
        out
    }

    /// How far a block can be moved when it is dragged by `by`: only along
    /// its hallway, which gets neither longer than can be nor shorter than
    /// none.
    pub fn along(&self, what: What, by: [f32; 2]) -> [f32; 2] {
        let block = self.blocks.iter().find(|b| b.what == what);
        let Some((b, j)) = block.and_then(|b| Some((b, b.join?))) else {
            return [0.0; 2];
        };
        let k = usize::from(!j.horizontal);
        let Some((from, to)) = b.hallway() else {
            return [0.0; 2];
        };
        let now = to[k] - from[k];
        let outward = matches!(j.side, Sides::RIGHT | Sides::TOP);
        let range = if outward {
            (0.0, LONGEST_HALLWAY)
        } else {
            (-LONGEST_HALLWAY, 0.0)
        };
        let mut out = [0.0; 2];
        out[k] = (now + by[k]).clamp(range.0.min(now), range.1.max(now)) - now;
        out
    }

    /// The plan with a block moved, and whatever hangs on it, and whether
    /// that is allowed.
    pub fn moved(&self, what: What, by: [f32; 2]) -> (Self, Result<(), NoRoom>) {
        let along = self.with_others(what);
        let mut new = self.clone();
        for b in &mut new.blocks {
            if along.contains(&b.what) {
                b.shift(by, b.what != what);
            }
        }
        for (_, m, r) in &mut new.gaps {
            if along.contains(&What::Placed(*m)) {
                *r = r.moved(by);
            }
        }
        let result = new.check_moved(what, &along, by);
        (new, result)
    }

    fn check_moved(&self, what: What, along: &[What], by: [f32; 2]) -> Result<(), NoRoom> {
        let (goes, stays): (Vec<&Block>, Vec<&Block>) =
            { self.blocks.iter() }.partition(|b| along.contains(&b.what));
        for b in &goes {
            if self.above(b).is_some() {
                return Err(NoRoom::Above);
            }
            let ordered = matches!(b.what, What::Ordered(_));
            if (by[1] < 0.0 || what == b.what && ordered) && self.below_dock(b) {
                return Err(NoRoom::Dock);
            }
            let first = b.what == what;
            let hits = if first || ordered {
                self.collides(b)
            } else {
                self.blocked(b, along)
            };
            let walls = stays.iter().any(|s| walls_overlap(b, s));
            if hits || walls {
                return Err(NoRoom::Overlaps);
            }
            // Orders stand in nothing that is moved.
            let ordered = { stays.iter() }.filter(|o| matches!(o.what, What::Ordered(_)));
            if ordered
                .into_iter()
                .any(|o| o.hulls.shrunk(TINY).intersects(&b.hulls))
            {
                return Err(NoRoom::Overlaps);
            }
        }
        Ok(())
    }

    /// Where a module stands, as far as the plan knows.
    pub fn module(&self, index: usize) -> Option<&Block> {
        self.placed(index)
    }
}

/// Why there is no room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoRoom {
    /// It would stand in something.
    Overlaps,
    /// It would reach below the first module.
    Dock,
    /// It would be above something that needs a free sky.
    Above,
    /// It needs a free sky itself.
    Below,
}

/// Modules that stand there overlap, or the hallway of one crosses the
/// other.
fn walls_overlap(a: &Block, b: &Block) -> bool {
    let (Some(mut wa), Some(mut wb)) = (a.walls, b.walls) else {
        return false;
    };
    let through = |x: &Block, wall: &BRect, y: &Block| {
        let hangs = Plan::hangs(x, y);
        let line = x.hallway().filter(|_| !hangs);
        line.zip(x.join).is_some_and(|((from, to), j)| {
            let half = [j.at.w, j.at.h].map(|v| v as f32 * 0.45);
            let (low, high) = (
                [from[0].min(to[0]), from[1].min(to[1])],
                [from[0].max(to[0]), from[1].max(to[1])],
            );
            let k = usize::from(j.horizontal);
            let (mut low, mut high) = (low, high);
            low[k] -= half[k];
            high[k] += half[k];
            low[0] < wall.right() as f32
                && high[0] > wall.x as f32
                && low[1] < wall.top() as f32
                && high[1] > wall.y as f32
        })
    };
    if through(a, &wb, b) || through(b, &wa, a) {
        return true;
    }
    if Plan::hangs(a, b) || Plan::hangs(b, a) {
        wa = wa.shrunk(BESIDE);
        wb = wb.shrunk(BESIDE);
    }
    let (ha, hb) = (a.hulls.shrunk(HULLS), b.hulls.shrunk(HULLS));
    ha.intersects(&hb) || ha.intersects(&wb) || hb.intersects(&wa)
}

/// Whether two lines, each along an axis, cross.
fn cross(a: ([f32; 2], [f32; 2]), b: ([f32; 2], [f32; 2])) -> bool {
    (0..2).all(|k| {
        let (a0, a1) = (a.0[k].min(a.1[k]), a.0[k].max(a.1[k]));
        let (b0, b1) = (b.0[k].min(b.1[k]), b.0[k].max(b.1[k]));
        a0 <= b1 && b0 <= a1
    })
}

/// Moves a module, or lengthens the hallway of an ordered one. What stands
/// there moves when the outpost is saved.
pub fn shift(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    what: What,
    by: [f32; 2],
) -> Result<(), NoRoom> {
    let plan = plan(view, content).ok_or(NoRoom::Overlaps)?;
    let by = plan.along(what, by).map(f32::round);
    if by == [0.0; 2] {
        return Ok(());
    }
    plan.moved(what, by).1?;
    let along = plan.with_others(what);
    let Some(o) = shop::outpost_mut(view) else {
        return Err(NoRoom::Overlaps);
    };
    if let What::Ordered(k) = what
        && let Some(order) = o.orders.modules.get_mut(k)
    {
        order.hallway += by[0] + by[1];
    }
    for w in along {
        if let What::Placed(index) = w {
            let m = o.orders.moves.entry(index).or_default();
            *m = [m[0] + by[0], m[1] + by[1]];
        }
    }
    Ok(())
}

/// Whether a module that stands there can be moved at all: there has to be
/// a door between it and the one before.
pub fn can_move(view: &RoundView<'_>, index: usize) -> bool {
    let m = shop::placed(view).iter().find(|m| m.index == index);
    let gap = m.and_then(|m| m.previous_gap);
    gap.is_some_and(|g| orders::has_door(view, g))
}
