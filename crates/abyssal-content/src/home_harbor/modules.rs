// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Modules for the player's outposts and where they join.
//! Rules: `docs/specs/home-harbor/01-data-and-saves.md` §6.

use abyssal_xml::Element;

use super::text;
use crate::prefab_files::Candidate;
use crate::prefabs::attrs::{bool_or, i32_or, str_or};
use crate::prefabs::upgrades::ResourceCost;

/// Entities stand on this grid (display units).
const GRID: i32 = 16;

/// A module that can be built, or that describes one of other people's
/// outposts.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    /// `identifier`.
    pub identifier: String,
    /// Text keys; empty: the module file's own.
    pub name: String,
    /// Likewise.
    pub description: String,
    /// The module file, as written.
    pub file: String,
    /// 0: the price in the module's file.
    pub price: i32,
    /// `category`.
    pub category: String,
    /// How many of its category an outpost may have.
    pub max_per_category: i32,
    /// World steps until it stands.
    pub steps_to_build: i32,
    /// Can be bought.
    pub sold: bool,
    /// The outpost's second faction becomes this one.
    pub secondary_faction: String,
    /// Nothing may stand above it.
    pub nothing_above: bool,
    /// What it costs besides money.
    pub costs: Vec<ResourceCost>,
    /// The technology it needs, or empty.
    pub technology: String,
    /// The package it comes from (index of the load report).
    pub package: usize,
}

impl Module {
    pub(super) fn read(c: &Candidate<'_>, errors: &mut Vec<(usize, String)>) -> Option<Self> {
        let el = c.element;
        let file = text(el, "modulefile");
        if file.is_empty() {
            errors.push((
                c.priority,
                format!("outpost module \"{}\" names no module file", c.identifier),
            ));
            return None;
        }
        let technology = el
            .children
            .iter()
            .rfind(|e| e.is("requiredresearch"))
            .map_or_else(String::new, |e| text(e, "identifier"));
        Some(Self {
            identifier: c.identifier.clone(),
            name: text(el, "name"),
            description: text(el, "description"),
            file,
            price: i32_or(el, "price", 0),
            category: text(el, "category"),
            max_per_category: i32_or(el, "maxcountpercategory", i32::MAX),
            steps_to_build: i32_or(el, "timestepstobuild", 4),
            sold: bool_or(el, "sold", true),
            secondary_faction: text(el, "outpostsecondaryfaction"),
            nothing_above: bool_or(el, "disallowmodulesabove", false),
            costs: el
                .children
                .iter()
                .filter(|e| e.is("resourcecost"))
                .map(ResourceCost::read)
                .collect(),
            technology,
            package: c.priority,
        })
    }
}

/// The side of a module an opening is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Left.
    Left,
    /// Right.
    Right,
    /// Top.
    Top,
    /// Bottom.
    Bottom,
}

/// x, y of the top edge (up is positive), width, height.
pub type Rect = [i32; 4];

/// A gap at the edge of a module, where another can join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    /// Relative to the module's origin.
    pub rect: Rect,
    /// Its side.
    pub side: Side,
    /// The gap's id in the module's file.
    pub gap: u16,
}

/// What a module's file tells before it is built.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModulePlan {
    /// Around everything: x, lowest y, width, height.
    pub bounds: Rect,
    /// Around its hulls, likewise.
    pub hull_bounds: Rect,
    /// Where others join, in file order.
    pub openings: Vec<Opening>,
    /// The items a player can use, in file order: candidates for
    /// exchangeable items and workstations.
    pub items: Vec<String>,
}

impl ModulePlan {
    /// Reads the root of a module's file; `None` without a hull.
    pub fn read(root: &Element) -> Option<Self> {
        let with_rect = || root.children.iter().filter_map(|e| Some((e, rect(e)?)));
        let bounds = around(with_rect().map(|(_, r)| r))?;
        let hulls: Vec<Rect> = with_rect()
            .filter(|(e, _)| e.is("hull"))
            .map(|(_, r)| r)
            .collect();
        let hull_bounds = around(hulls.iter().copied())?;
        let [x, y, w, h] = hull_bounds;
        let origin = [2 * x + w, 2 * y + h].map(|twice| {
            let middle = twice as f32 / 2.0;
            (middle - middle % GRID as f32) as i32
        });
        let unused: Vec<u16> = root
            .children
            .iter()
            .filter(|e| {
                e.is("item")
                    && e.child("door")
                        .is_some_and(|d| !bool_or(d, "usebetweenoutpostmodules", true))
            })
            .flat_map(|e| str_or(e, "linked").split(','))
            .filter_map(|id| id.trim().parse().ok())
            .collect();
        let openings = root
            .children
            .iter()
            .filter(|e| e.is("gap"))
            .filter_map(|e| {
                let r = rect(e).unwrap_or_default();
                let gap = str_or(e, "id").trim().parse().unwrap_or(0);
                let side = side_of(r, &hulls)?;
                (!unused.contains(&gap)).then_some(Opening {
                    rect: [r[0] - origin[0], r[1] - origin[1], r[2], r[3]],
                    side,
                    gap,
                })
            })
            .collect();
        let items = root
            .children
            .iter()
            .filter(|e| {
                e.is("item")
                    && !bool_or(e, "noninteractable", false)
                    && !bool_or(e, "hiddeningame", false)
            })
            .map(|e| text(e, "identifier"))
            .filter(|id| !id.is_empty())
            .collect();
        Some(Self {
            bounds,
            hull_bounds,
            openings,
            items,
        })
    }
}

/// The side a gap is on, if a hull is on exactly one side of it.
fn side_of([x, y, w, h]: Rect, hulls: &[Rect]) -> Option<Side> {
    // Inside, edges excluded; a hull without a size counts as none.
    let hull_at = |[px, py]: [i32; 2]| {
        hulls
            .iter()
            .copied()
            .find(|r| px > r[0] && px < r[0] + r[2] && py < r[1] && py > r[1] - r[3])
    };
    let horizontal = w < h;
    let beside = if horizontal {
        [[x - 1, y - h / 2], [x + w + 1, y - h / 2]]
    } else {
        [[x + w / 2, y + 1], [x + w / 2, y - h - 1]]
    };
    let hull = match beside.map(hull_at) {
        [Some(a), None] | [None, Some(a)] => a,
        _ => return None,
    };
    Some(if horizontal {
        // Matches original behaviour: against half the hull's centre, not
        // the centre.
        if x + w / 2 > (hull[0] + hull[2] / 2) / 2 {
            Side::Right
        } else {
            Side::Left
        }
    } else if y - h / 2 > hull[1] - hull[3] / 2 {
        Side::Top
    } else {
        Side::Bottom
    })
}

/// The `rect` of an entity; none if missing, malformed or all zero.
fn rect(el: &Element) -> Option<Rect> {
    let mut parts = el.attr("rect")?.split(',').map(|x| x.trim().parse::<i32>());
    let r = [
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    ];
    (r != [0; 4]).then_some(r)
}

/// The smallest rectangle around some: x, lowest y, width, height.
fn around(rects: impl Iterator<Item = Rect>) -> Option<Rect> {
    let [x0, y0, x1, y1] = rects
        .map(|[x, y, w, h]| [x, y - h, x + w, y])
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })?;
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// Items taken out of an outpost for others: putting one back is free (§6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwapStorage(Vec<(String, u32)>);

impl SwapStorage {
    /// Reads the saved element; `known` tells whether an item exists.
    pub fn load(el: &Element, known: &dyn Fn(&str) -> bool, errors: &mut Vec<String>) -> Self {
        let mut out = Self::default();
        for e in &el.children {
            let id = text(e, "identifier");
            if id.is_empty() {
                continue;
            }
            if !known(&id) {
                errors.push(format!("stored outpost items: no item \"{id}\""));
                continue;
            }
            if let Ok(count @ 1..) = u32::try_from(i32_or(e, "count", 1)) {
                *out.entry(&id) = count;
            }
        }
        out
    }

    /// The element for the save.
    pub fn save(&self) -> Element {
        let element = |name: &str, attributes| Element {
            name: name.to_owned(),
            attributes,
            ..Element::default()
        };
        let mut out = element("ItemSwapStorage", Vec::new());
        let item = |(id, n): &(String, u32)| {
            let attributes = [("identifier", id.clone()), ("count", n.to_string())];
            element("Item", attributes.map(|(k, v)| (k.to_owned(), v)).into())
        };
        out.children = self.0.iter().map(item).collect();
        out
    }

    fn entry(&mut self, item: &str) -> &mut u32 {
        let at = self
            .0
            .iter()
            .position(|(i, _)| i.eq_ignore_ascii_case(item));
        let at = at.unwrap_or_else(|| {
            self.0.push((item.to_owned(), 0));
            self.0.len() - 1
        });
        &mut self.0[at].1
    }

    /// How many of an item are stored.
    pub fn count(&self, item: &str) -> u32 {
        let found = self.0.iter().find(|(i, _)| i.eq_ignore_ascii_case(item));
        found.map_or(0, |(_, n)| *n)
    }

    /// Keeps an item that was taken out, unless it costs nothing anyway.
    pub fn store(&mut self, item: &str, swap_price: i32) {
        if swap_price > 0 {
            *self.entry(item) += 1;
        }
    }

    /// Takes one for free; false: none is stored.
    pub fn take(&mut self, item: &str) -> bool {
        if self.count(item) == 0 {
            return false;
        }
        *self.entry(item) -= 1;
        self.0.retain(|(_, n)| *n > 0);
        true
    }
}
