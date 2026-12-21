// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Choosing the modules of an outpost: module counts, weighted picks,
//! attaching to any position (with replacement) and edge modules. Pure
//! logic on module infos and grid offsets; every synced draw happens here
//! in the original's order.
//!
//! Rules: `docs/specs/outpost-generation.md` §6–§9.

use abyssal_content::outposts::modules::{
    LocationTypeRef, OutpostModuleInfo, Sides, SubFile, id_eq,
};
use abyssal_content::outposts::params::{ModuleCount, OutpostGenerationParams};
use abyssal_core::random::{GameRng, random_index, randomize, value, weighted_index};

/// One placed module during selection (§8).
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedModule {
    /// The record index (placed-list length at creation; may repeat after
    /// replacement, §8.3).
    pub index: usize,
    /// Index of the module file.
    pub module: usize,
    /// Arena id of the module this one attaches to.
    pub previous: Option<usize>,
    /// The module's own joining side.
    pub own_side: Sides,
    /// Sides in use.
    pub used_sides: Sides,
    /// Grid offset (§8).
    pub grid: [f32; 2],
    /// Entries (ids) this module fulfils.
    pub fulfilled: Vec<usize>,
}

/// The selection state: an arena of records and the placed list (arena
/// ids in placed order).
#[derive(Debug, Clone, Default)]
pub struct Layout {
    /// Every record ever created.
    pub recs: Vec<PlacedModule>,
    /// The placed list.
    pub placed: Vec<usize>,
}

impl Layout {
    fn add(&mut self, rec: PlacedModule) -> usize {
        self.recs.push(rec);
        let id = self.recs.len() - 1;
        self.placed.push(id);
        id
    }
}

/// Module entries: the parameter set's module counts first (ids
/// `0..n`), then fillers (each its own id).
#[derive(Debug, Clone)]
pub struct Entries {
    /// All entries.
    pub list: Vec<ModuleCount>,
    /// Number of the parameter set's own counts.
    pub own: usize,
}

impl Entries {
    /// The parameter set's counts.
    pub fn new(params: &OutpostGenerationParams) -> Self {
        Self {
            list: params.module_counts.clone(),
            own: params.module_counts.len(),
        }
    }

    /// True for filler entries.
    pub fn is_filler(&self, e: usize) -> bool {
        e >= self.own
    }

    /// The flag of entry `e`.
    pub fn flag(&self, e: usize) -> &str {
        &self.list[e].flag
    }

    fn new_filler(&mut self) -> usize {
        self.list.push(ModuleCount::filler());
        self.list.len() - 1
    }
}

/// What module picks read besides the lists.
#[derive(Clone, Copy)]
pub struct PickContext<'a> {
    /// Module files (indices refer to this).
    pub modules: &'a [SubFile],
    /// The location type (absent for some callers).
    pub location_type: Option<LocationTypeRef<'a>>,
}

impl<'a> PickContext<'a> {
    fn info(&self, m: usize) -> &'a OutpostModuleInfo {
        &self.modules[m].info
    }

    fn weighted(&self, rng: &mut impl GameRng, list: &[usize]) -> Option<usize> {
        let weights: Vec<f32> = list.iter().map(|&m| self.info(m).commonness).collect();
        weighted_index(rng, &weights).map(|i| list[i])
    }

    /// The three-argument pick (§7.2).
    pub fn pick3(&self, rng: &mut impl GameRng, list: &[usize], flag: &str) -> Option<usize> {
        let t = self.location_type.as_ref();
        let none = flag.is_empty() || id_eq(flag, "none");
        let hallway = id_eq(flag, "hallwayhorizontal") || id_eq(flag, "hallwayvertical");
        let step1: Vec<usize> = list
            .iter()
            .copied()
            .filter(|&m| {
                let i = self.info(m);
                if none {
                    i.flags.is_empty() || i.has_flag("none")
                } else {
                    i.has_flag(flag)
                        && (hallway
                            || !(i.has_flag("hallwayhorizontal") || i.has_flag("hallwayvertical")))
                }
            })
            .collect();
        if step1.is_empty() {
            return None;
        }
        let specific: Vec<usize> = step1
            .iter()
            .copied()
            .filter(|&m| self.info(m).allowed_specifically_in(t) && !self.info(m).is_generic())
            .collect();
        if !specific.is_empty() {
            return self.weighted(rng, &specific);
        }
        let generic: Vec<usize> = step1
            .iter()
            .copied()
            .filter(|&m| self.info(m).is_generic())
            .collect();
        if !generic.is_empty() {
            return self.weighted(rng, &generic);
        }
        tracing::debug!("no module for flag {flag} suitable for the location type; any used");
        self.weighted(rng, &step1)
    }

    /// The attachment pick (§7.3).
    #[allow(clippy::too_many_arguments)]
    pub fn pick_attach(
        &self,
        rng: &mut impl GameRng,
        previous: Option<usize>,
        list: &[usize],
        flag: &str,
        side: Sides,
        allow_other_types: bool,
        ignore_attach: bool,
    ) -> Option<usize> {
        let t = self.location_type.as_ref();
        let none = flag.is_empty() || id_eq(flag, "none");
        let f: Vec<usize> = list
            .iter()
            .copied()
            .filter(|&m| {
                let i = self.info(m);
                let flagged = if none {
                    i.flags.is_empty() || (i.flags.len() == 1 && id_eq(&i.flags[0], "none"))
                } else {
                    i.has_flag(flag)
                };
                flagged && i.gap_positions.has(side) && i.can_attach_to_previous.has(side)
            })
            .collect();
        let attach = |m: usize| previous.is_none_or(|p| self.info(m).can_attach_to(self.info(p)));
        let filter = |pred: &dyn Fn(usize) -> bool| -> Vec<usize> {
            f.iter().copied().filter(|&m| pred(m)).collect()
        };
        let mut suitable = filter(&|m| self.info(m).allowed_specifically_in(t) && attach(m));
        if suitable.is_empty() {
            suitable = filter(&|m| self.info(m).allowed_in(t) && attach(m));
        }
        if suitable.is_empty() && ignore_attach {
            suitable = filter(&|m| self.info(m).allowed_specifically_in(t));
        }
        if suitable.is_empty() && ignore_attach {
            suitable = filter(&|m| self.info(m).allowed_in(t));
        }
        if suitable.is_empty() {
            if allow_other_types && !f.is_empty() {
                tracing::debug!("no module for flag {flag} in this location type; any used");
                return self.weighted(rng, &f);
            }
            return None;
        }
        self.weighted(rng, &suitable)
    }
}

/// The location facts module counts read (§6).
#[derive(Debug, Clone, Default)]
pub struct CountContext<'a> {
    /// Forced level difficulty, else the location's level difficulty.
    pub difficulty: Option<f32>,
    /// The location's factions (primary, secondary); `None` = no location.
    pub factions: Option<(&'a str, &'a str)>,
}

/// §6: selects the module entries (not onlyEntrance). Returns entry ids.
pub fn select_module_counts(
    rng: &mut impl GameRng,
    params: &OutpostGenerationParams,
    entries: &mut Entries,
    available: &[usize],
    ctx: &PickContext<'_>,
    loc: &CountContext<'_>,
    errors: &mut Vec<String>,
) -> Vec<usize> {
    if entries.own == 0 {
        return Vec::new();
    }
    let total = usize::try_from(params.total_module_count).unwrap_or(0);
    let optional = params
        .module_counts
        .iter()
        .filter(|m| m.probability < 1.0)
        .count();
    let mandatory = total.saturating_sub(optional);
    let mut list = vec![0usize];
    let mut added = true;
    while list.len() < mandatory && added {
        added = false;
        for (k, mc) in entries.list.iter().enumerate().take(entries.own) {
            if let Some(d) = loc.difficulty
                && (d < mc.min_difficulty || d > mc.max_difficulty)
            {
                continue;
            }
            if mc.probability < 1.0 && value(rng) > mc.probability {
                continue;
            }
            if !mc.required_faction.is_empty() {
                let Some((primary, secondary)) = loc.factions else {
                    continue;
                };
                if !id_eq(primary, &mc.required_faction) && !id_eq(secondary, &mc.required_faction)
                {
                    continue;
                }
            }
            let have = list.iter().filter(|&&e| e == k).count();
            if i64::try_from(have).unwrap_or(i64::MAX) >= i64::from(mc.count) {
                continue;
            }
            if !available
                .iter()
                .any(|&m| ctx.modules[m].info.has_flag(&mc.flag))
            {
                errors.push(format!("no module has the flag \"{}\"", mc.flag));
                continue;
            }
            list.push(k);
            added = true;
        }
    }
    // §6.4: all orders, then one random key per entry, stable sort.
    let orders: Vec<i32> = list.iter().map(|&e| entries.list[e].order).collect();
    let keys: Vec<f32> = list.iter().map(|_| value(rng)).collect();
    let mut idx: Vec<usize> = (0..list.len()).collect();
    idx.sort_by(|&a, &b| {
        orders[a]
            .cmp(&orders[b])
            .then_with(|| keys[a].total_cmp(&keys[b]))
    });
    let mut list: Vec<usize> = idx.into_iter().map(|i| list[i]).collect();
    while list.len() < total && params.append_to_reach_total {
        let len = i32::try_from(list.len()).unwrap_or(i32::MAX);
        let at = usize::try_from(rng.next_below(len - 1)).unwrap_or(0);
        let filler = entries.new_filler();
        list.insert(at.min(list.len()), filler);
    }
    if let Some(pos) = list.iter().position(|&e| e == 0) {
        list.remove(pos);
        list.insert(0, 0);
    }
    if list.len() > total {
        errors.push(format!(
            "too many modules ({} > {total}); removing from the end",
            list.len()
        ));
        list.truncate(total);
    }
    list
}

/// Direction of a side "from the gap toward the module" (§10.4); also the
/// grid step of a new module joining with that side (§8).
pub fn direction(side: Sides) -> [f32; 2] {
    match side {
        Sides::RIGHT => [-1.0, 0.0],
        Sides::LEFT => [1.0, 0.0],
        Sides::BOTTOM => [0.0, 1.0],
        Sides::TOP => [0.0, -1.0],
        _ => [0.0, 0.0],
    }
}

/// Inputs of the attachment steps (§8, §9).
pub struct Attach<'a, 'b, R: GameRng> {
    /// The synced stream.
    pub rng: &'b mut R,
    /// Pick context.
    pub ctx: PickContext<'a>,
    /// Entries.
    pub entries: &'b Entries,
    /// "Extend below initial module" (ruins).
    pub extend_below: bool,
    /// Allow other location types.
    pub allow_other_types: bool,
}

impl<R: GameRng> Attach<'_, '_, R> {
    fn gap(&self, layout: &Layout, r: usize) -> Sides {
        self.ctx.info(layout.recs[r].module).gap_positions
    }

    fn down_blocked(&self, layout: &Layout, r: usize, side: Sides) -> bool {
        side == Sides::BOTTOM && !self.extend_below && layout.recs[r].grid[1] <= 1.0
    }

    /// §8.1. Returns success.
    pub fn append_to(
        &mut self,
        layout: &mut Layout,
        current: usize,
        available: &mut Vec<usize>,
        pending: &mut Vec<usize>,
        try_replacing: bool,
    ) -> bool {
        if pending.is_empty() {
            return true;
        }
        let order = randomize(self.rng, 4);
        let mut remembered = Vec::new();
        for g in order.into_iter().map(|i| Sides::ORDER[i]) {
            if layout.recs[current].used_sides.has(g) || self.down_blocked(layout, current, g) {
                continue;
            }
            let mut new = None;
            if self.gap(layout, current).has(g) {
                new = self.append_one(layout, current, g.opposite(), available, pending, false);
            }
            if new.is_none() {
                'passes: for ignore in [false, true] {
                    for m in layout.placed.clone() {
                        if m == current {
                            continue;
                        }
                        for h in Sides::ORDER {
                            if !self.gap(layout, m).has(h)
                                || layout.recs[m].used_sides.has(h)
                                || self.down_blocked(layout, m, h)
                            {
                                continue;
                            }
                            new = self.append_one(
                                layout,
                                m,
                                h.opposite(),
                                available,
                                pending,
                                ignore,
                            );
                            if new.is_some() {
                                break 'passes;
                            }
                        }
                    }
                }
            }
            if let Some(n) = new {
                remembered.push(n);
            }
            if pending.is_empty() {
                return true;
            }
        }
        if remembered.is_empty()
            && try_replacing
            && layout.recs[current].previous.is_some()
            && !layout
                .placed
                .iter()
                .any(|&p| layout.recs[p].previous == Some(current))
        {
            return self.replace(layout, current, available, pending);
        }
        for &r in &remembered {
            self.append_to(layout, r, available, pending, true);
        }
        !remembered.is_empty()
    }

    /// §8.2. Returns the new record's arena id.
    fn append_one(
        &mut self,
        layout: &mut Layout,
        m: usize,
        side: Sides,
        available: &mut Vec<usize>,
        pending: &mut Vec<usize>,
        ignore_attach: bool,
    ) -> Option<usize> {
        if pending.is_empty() {
            return None;
        }
        let m_info = self.ctx.info(layout.recs[m].module);
        let allowed = |e: usize| {
            m_info
                .allow_attach_to
                .iter()
                .any(|a| id_eq(a, self.entries.flag(e)))
        };
        let mut ordered: Vec<usize> = pending.iter().copied().filter(|&e| allowed(e)).collect();
        ordered.extend(pending.iter().copied().filter(|&e| !allowed(e)));
        let mut chosen = None;
        for e in ordered {
            if let Some(module) = self.ctx.pick_attach(
                self.rng,
                Some(layout.recs[m].module),
                available,
                self.entries.flag(e),
                side,
                self.allow_other_types,
                ignore_attach,
            ) {
                chosen = Some((e, module));
                break;
            }
        }
        let (entry, module) = chosen?;
        let dir = direction(side);
        let grid = layout.recs[m].grid;
        let mut rec = PlacedModule {
            index: layout.placed.len(),
            module,
            previous: Some(m),
            own_side: side,
            used_sides: side,
            grid: [grid[0] + dir[0], grid[1] + dir[1]],
            fulfilled: Vec::new(),
        };
        layout.recs[m].used_sides = layout.recs[m].used_sides.with(side.opposite());
        for flag in &self.ctx.info(module).flags {
            if !pending.iter().any(|&p| id_eq(self.entries.flag(p), flag)) {
                continue;
            }
            if !id_eq(flag, "none") || self.entries.is_filler(entry) {
                rec.fulfilled.push(entry);
                if let Some(pos) = pending.iter().position(|&p| p == entry) {
                    pending.remove(pos);
                }
            }
        }
        let id = layout.add(rec);
        let count = layout
            .placed
            .iter()
            .filter(|&&p| layout.recs[p].module == module)
            .count();
        if i64::try_from(count).unwrap_or(i64::MAX) >= i64::from(self.ctx.info(module).max_count) {
            available.retain(|&a| a != module);
        }
        Some(id)
    }

    /// §8.3.
    fn replace(
        &mut self,
        layout: &mut Layout,
        mut current: usize,
        available: &mut Vec<usize>,
        pending: &mut Vec<usize>,
    ) -> bool {
        for _ in 0..10 {
            layout.placed.retain(|&p| p != current);
            let rec = layout.recs[current].clone();
            pending.extend(rec.fulfilled.iter().copied());
            if !available.contains(&rec.module) {
                available.push(rec.module);
            }
            let Some(previous) = rec.previous else {
                return false;
            };
            let saved = self.allow_other_types;
            self.allow_other_types = true;
            let new = self.append_one(layout, previous, rec.own_side, available, pending, true);
            self.allow_other_types = saved;
            let Some(new) = new else {
                return false;
            };
            if self.append_to(layout, new, available, pending, false) {
                return true;
            }
            current = new;
        }
        false
    }

    /// §9: attaches the edge entries (list order from §6). Entries that
    /// found no record stay in `edge`.
    pub fn attach_edges(
        &mut self,
        layout: &mut Layout,
        edge: &mut Vec<usize>,
        available: &[usize],
        errors: &mut Vec<String>,
    ) {
        let grids: Vec<[f32; 2]> = layout.placed.iter().map(|&p| layout.recs[p].grid).collect();
        let fold = |f: fn(f32, f32) -> f32, axis: usize, start: f32| {
            grids.iter().map(|g| g[axis]).fold(start, f)
        };
        let (min_x, max_x) = (fold(f32::min, 0, f32::MAX), fold(f32::max, 0, f32::MIN));
        let (min_y, max_y) = (fold(f32::min, 1, f32::MAX), fold(f32::max, 1, f32::MIN));
        for i in (0..edge.len()).rev() {
            let entry = edge[i];
            let s = self.entries.list[entry].side;
            let mut best: Option<(usize, f32)> = None;
            for &r in &layout.placed.clone() {
                let rec = &layout.recs[r];
                let gap = self.gap(layout, r);
                let free = |side: Sides| gap.has(side) && !rec.used_sides.has(side);
                let mut p = 0.0f32;
                let mut horizontal = false;
                if s.has(Sides::LEFT) && free(Sides::LEFT) && rec.grid[0] == min_x {
                    p += 1.0;
                    horizontal = true;
                }
                if s.has(Sides::RIGHT) && free(Sides::RIGHT) && rec.grid[0] == max_x {
                    p += 1.0;
                    horizontal = true;
                }
                if s.has(Sides::TOP) && free(Sides::TOP) && rec.grid[1] == max_y {
                    p += 1.0;
                }
                if s.has(Sides::BOTTOM) && free(Sides::BOTTOM) && rec.grid[1] == min_y {
                    p += rec.grid[0].trunc().abs() + 1.0;
                }
                if horizontal {
                    p -= (rec.grid[1] * 0.1).min(0.1);
                }
                if p <= 0.0 {
                    continue;
                }
                match best {
                    None => best = Some((r, p)),
                    Some((_, b)) if p > b => best = Some((r, p)),
                    // The draw happens only on an exact tie.
                    Some((_, b)) if p == b && value(self.rng) < 0.5 => best = Some((r, p)),
                    _ => {}
                }
            }
            let Some((r, _)) = best else {
                tracing::warn!("no place for the edge module {}", self.entries.flag(entry));
                continue;
            };
            let gap = self.gap(layout, r);
            let sides: Vec<Sides> = Sides::ORDER
                .into_iter()
                .filter(|&x| s.has(x) && gap.has(x))
                .collect();
            let side = match random_index(self.rng, sides.len()) {
                Some(k) => sides[k],
                None => {
                    errors.push("edge module: no suitable side".to_owned());
                    Sides::NONE
                }
            };
            let join = side.opposite();
            let flag = self.entries.flag(entry).to_owned();
            let prev_module = layout.recs[r].module;
            let module = self
                .ctx
                .pick_attach(
                    self.rng,
                    Some(prev_module),
                    available,
                    &flag,
                    join,
                    self.allow_other_types,
                    false,
                )
                .or_else(|| {
                    self.ctx.pick_attach(
                        self.rng,
                        Some(prev_module),
                        available,
                        &flag,
                        join,
                        self.allow_other_types,
                        true,
                    )
                });
            match module {
                None => errors.push(format!("no edge module for the flag \"{flag}\"")),
                Some(module) => {
                    layout.recs[r].used_sides = layout.recs[r].used_sides.with(side);
                    layout.add(PlacedModule {
                        index: layout.placed.len(),
                        module,
                        previous: Some(r),
                        own_side: join,
                        used_sides: join,
                        grid: [0.0, 0.0],
                        fulfilled: vec![entry],
                    });
                }
            }
            edge.remove(i);
        }
    }
}
