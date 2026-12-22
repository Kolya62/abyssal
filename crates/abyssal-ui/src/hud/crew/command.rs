// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The command interface (order wheel): categories, shortcut nodes, order
//! and option nodes, manual assignment, navigation, clickless selection
//! and hotkeys.
//! Rules: docs/specs/crew-and-orders.md §7.
//!
//! Not built yet: the target minimap (§7.8; an order with several
//! matching items targets the first one), contextual orders (§7.6) and
//! the expand node of more than ten assignment candidates (§7.9 step 5).

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::inventory::Icon;
use crate::hud::inventory::layout::smooth_step;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::{Ui, UiSound};

use super::layout::{
    WheelSizes, assignment_offsets, bearing, category_offsets, option_offsets, shortcut_offsets,
};
use super::{CrewAction, CrewInput, CrewModel, IssueTarget, Tip, draw_style};

/// Node move/scale animation (s, §7.3).
pub const ANIM_TIME: f32 = 0.2;
/// Clickless activation time (s, §7.11).
pub const CLICKLESS_ACTIVATE: f32 = 0.75;
/// Length of an event's flash on a node (s).
pub const FLASH_TIME: f32 = 1.5;
/// Clickless highlight and quick-release time (s).
pub const CLICKLESS_HIGHLIGHT: f32 = 0.15;

/// An order option for the wheel.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionDef {
    /// Option identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Option sprite.
    pub icon: Option<Icon>,
}

/// An order prefab as the wheel shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct OrderDef {
    /// Identifier.
    pub id: String,
    /// Display name (`OrderName.<id>`).
    pub name: String,
    /// Category index into [`WheelData::categories`].
    pub category: Option<usize>,
    /// Symbol.
    pub icon: Option<Icon>,
    /// Order colour.
    pub color: Color,
    /// Visible options (more than one = "has options").
    pub options: Vec<OptionDef>,
    /// `mustmanuallyassign`.
    pub manual: bool,
    /// `targetallcharacters`.
    pub crew_wide: bool,
    /// A report.
    pub report: bool,
    /// `hidden`.
    pub hidden: bool,
    /// `mustsettarget`.
    pub must_set_target: bool,
    /// Has a target type, target items or required items.
    pub needs_items: bool,
    /// `appropriatejobs`.
    pub appropriate_jobs: Vec<String>,
    /// `preferredjobs`.
    pub preferred_jobs: Vec<String>,
}

impl OrderDef {
    /// More than one visible option.
    pub fn has_options(&self) -> bool {
        self.options.len() > 1
    }
}

/// An order category for the wheel.
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryDef {
    /// Enum name (`Emergency`, …).
    pub name: String,
    /// Tooltip (title and description).
    pub tooltip: String,
    /// Icon.
    pub icon: Option<Icon>,
    /// Colour.
    pub color: Color,
}

/// Texts of the wheel (game texts).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WheelTexts {
    /// `commandui.return`.
    pub back: String,
    /// `commandui.quickassigntooltip` with the primary mouse label.
    pub quick: String,
    /// `commandui.manualassigntooltip` with the secondary mouse label.
    pub manual: String,
    /// `commandui.novalidtargets`.
    pub no_targets: String,
    /// `nocharactercanhear`.
    pub nobody_hears: String,
    /// `thischaractercanthear`.
    pub cant_hear: String,
}

/// Content data of the wheel, built once by the client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WheelData {
    /// Categories with at least one non-report order, in UI order.
    pub categories: Vec<CategoryDef>,
    /// Every order prefab.
    pub orders: Vec<OrderDef>,
    /// Texts.
    pub texts: WheelTexts,
    /// Appropriate orders of each job (`Jobs.xml`).
    pub job_orders: Vec<(String, Vec<String>)>,
    /// The cancel (block) icon.
    pub cancel: Option<Icon>,
}

impl WheelData {
    /// An order by identifier.
    pub fn order(&self, id: &str) -> Option<usize> {
        self.orders.iter().position(|o| o.id == id)
    }

    /// The orders of a category node (§7.5): not reports, not hidden,
    /// sorted by identifier.
    pub fn category_orders(&self, category: usize, assault: bool) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.orders.len())
            .filter(|&i| {
                let o = &self.orders[i];
                o.category == Some(category)
                    && !o.report
                    && if o.id == "assaultenemy" {
                        assault
                    } else {
                        !o.hidden
                    }
            })
            .collect();
        v.sort_by(|a, b| self.orders[*a].id.cmp(&self.orders[*b].id));
        v
    }
}

/// What a node stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// The start node (root centre).
    Start,
    /// A category.
    Category(usize),
    /// An order, an option of it, and a target.
    Order {
        /// Order index.
        order: usize,
        /// Option index.
        option: Option<usize>,
        /// Target item.
        target: Option<u16>,
    },
    /// A crew member to give the pending order to.
    Assign {
        /// The character.
        character: u16,
        /// The pending order.
        order: usize,
        /// Its option.
        option: Option<usize>,
        /// Its target.
        target: Option<u16>,
    },
    /// The shortcut centre.
    ShortcutCentre,
}

/// One node.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// What it is.
    pub kind: NodeKind,
    /// Target offset from the frame centre.
    pub offset: [i32; 2],
    /// Offset the move started from.
    pub from: [i32; 2],
    /// Target size.
    pub size: i32,
    /// Size the scale started from.
    pub from_size: i32,
    /// Animation time.
    pub t: f32,
    /// Hotkey digit (1…9, 0).
    pub hotkey: Option<u8>,
    /// Enlarged hotkey badge (return node).
    pub big_badge: bool,
    /// Block tooltip when it cannot be used.
    pub blocked: Option<String>,
    /// Icon.
    pub icon: Option<Icon>,
    /// Colour (hover colour; normal = × 0.75).
    pub color: Color,
    /// Tooltip.
    pub tooltip: String,
    /// Name label (assignment nodes).
    pub label: Option<String>,
    /// The context character's head (start node portrait).
    pub head: Option<Icon>,
    /// Seconds left of an event's flash ([`CommandWheel::highlight`]).
    pub flash: f32,
}

/// An order an event points at (`UIHighlightAction`, `event-actions.md`
/// §11.6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderHighlight {
    /// Order identifier.
    pub order: String,
    /// Option identifier (empty: the order without an option).
    pub option: String,
    /// Category to point at while the order is not shown.
    pub category: String,
    /// The target items asked for; `None` = no target tag.
    pub targets: Option<Vec<u16>>,
    /// Flash every match, not only the first.
    pub multiple: bool,
}

impl Node {
    pub(super) fn new(kind: NodeKind, offset: [i32; 2], size: i32) -> Self {
        Self {
            kind,
            offset,
            from: [0, 0],
            size,
            from_size: size,
            t: 0.0,
            hotkey: None,
            big_badge: false,
            blocked: None,
            icon: None,
            color: Color::WHITE,
            tooltip: String::new(),
            label: None,
            head: None,
            flash: 0.0,
        }
    }

    /// Current offset and size (animated).
    pub fn current(&self) -> ([f32; 2], f32) {
        let s = smooth_step(self.t / ANIM_TIME);
        let lerp = |a: f32, b: f32| a + (b - a) * s;
        (
            [
                lerp(self.from[0] as f32, self.offset[0] as f32),
                lerp(self.from[1] as f32, self.offset[1] as f32),
            ],
            lerp(self.from_size as f32, self.size as f32),
        )
    }

    fn move_to(&mut self, offset: [i32; 2], size: i32) {
        let (cur, cs) = self.current();
        self.from = [cur[0] as i32, cur[1] as i32];
        self.from_size = cs as i32;
        self.offset = offset;
        self.size = size;
        self.t = 0.0;
    }

    /// Screen rectangle around `centre`.
    pub fn rect(&self, centre: [f32; 2]) -> Rect {
        let (o, s) = self.current();
        Rect::new(
            (centre[0] + o[0] - s / 2.0) as i32,
            (centre[1] + o[1] - s / 2.0) as i32,
            s as i32,
            s as i32,
        )
    }
}

/// The command interface's state.
#[derive(Debug, Clone, Default)]
pub struct CommandWheel {
    /// Open.
    pub open: bool,
    /// The character context.
    pub context: Option<u16>,
    /// Centre node.
    pub centre: Option<Node>,
    /// Return node.
    pub ret: Option<Node>,
    /// Return node history.
    pub history: Vec<Node>,
    /// Option nodes.
    pub options: Vec<Node>,
    /// Shortcut nodes.
    pub shortcuts: Vec<Node>,
    /// The shortcut centre.
    pub shortcut_centre: Option<Node>,
    /// Clickless selection: node index among `options` (or `usize::MAX`
    /// for the return node) and time on it.
    pub selection: Option<(usize, f32, bool)>,
    /// Clickless selection active.
    pub clickless: bool,
    /// The press that opened the interface.
    pub opening_click: bool,
    /// Closed during this update.
    pub closed_this_update: bool,
    sizes: Option<WheelSizes>,
}

impl CommandWheel {
    /// Flashes the nodes an event points at: the order on one of its
    /// targets, else the order with the option, else the order, else its
    /// category. With `multiple` a rule without a match ends the search.
    /// Returns whether something was found.
    pub fn highlight(&mut self, data: &WheelData, h: &OrderHighlight) -> bool {
        if !self.open {
            return false;
        }
        let parts = |n: &Node| match n.kind {
            NodeKind::Order {
                order,
                option,
                target,
            } => {
                let o = data.orders.get(order)?;
                let chosen = option.and_then(|k| o.options.get(k));
                let chosen = chosen.map_or("", |k| k.id.as_str());
                let same = o.id.eq_ignore_ascii_case(&h.order);
                same.then(|| (chosen.eq_ignore_ascii_case(&h.option), target))
            }
            _ => None,
        };
        let on_target = |n: &Node| {
            let wanted = h.targets.as_deref().unwrap_or_default();
            parts(n).is_some_and(|(o, t)| o && t.is_some_and(|t| wanted.contains(&t)))
        };
        let with_option = |n: &Node| parts(n).is_some_and(|(o, _)| o);
        let any_option = |n: &Node| parts(n).is_some();
        let category = |n: &Node| {
            let NodeKind::Category(c) = n.kind else {
                return false;
            };
            let name = data.categories.get(c).map(|c| c.name.as_str());
            name.is_some_and(|n| n.eq_ignore_ascii_case(&h.category))
        };
        let rules: [&dyn Fn(&Node) -> bool; 4] = [&on_target, &with_option, &any_option, &category];
        for (k, rule) in rules.into_iter().enumerate() {
            if k == 0 && h.targets.is_none() {
                continue;
            }
            let mut found = false;
            for n in self.options.iter_mut().chain(&mut self.shortcuts) {
                if !rule(n) {
                    continue;
                }
                found = true;
                if n.flash <= 0.0 {
                    n.flash = FLASH_TIME;
                }
                if !h.multiple {
                    break;
                }
            }
            // The targets are looked for apart from the other rules.
            if found || (h.multiple && k > 0) {
                return found;
            }
        }
        false
    }

    fn sizes(&self) -> WheelSizes {
        self.sizes.unwrap_or(WheelSizes::new(1.0))
    }

    /// Opens the interface (§7.1–§7.2) with an optional character context.
    pub fn open(&mut self, g: f32, context: Option<u16>, data: &WheelData, model: &CrewModel) {
        self.close();
        self.closed_this_update = false;
        self.open = true;
        self.context = context;
        let sizes = WheelSizes::new(g);
        self.sizes = Some(sizes);
        let mut start = Node::new(NodeKind::Start, [0, 0], sizes.node);
        if let Some(m) = context.and_then(|c| model.member(c)) {
            start.icon = m.job_icon.clone();
            start.head = m.head.clone();
            start.color = m.job_color;
            start.tooltip = if m.job_name.is_empty() {
                m.name.clone()
            } else {
                format!("{} ({})", m.name, m.job_name)
            };
        } else {
            start.color = Color::rgba(180, 196, 137, 250);
        }
        self.centre = Some(start);
        self.build_level(data, model);
    }

    /// Closes it (§7.12, no sound).
    pub fn close(&mut self) {
        if self.open {
            self.closed_this_update = true;
        }
        self.open = false;
        self.context = None;
        self.centre = None;
        self.ret = None;
        self.history.clear();
        self.options.clear();
        self.shortcuts.clear();
        self.shortcut_centre = None;
        self.selection = None;
    }

    fn can_hear(&self, model: &CrewModel) -> bool {
        match self.context {
            Some(c) => model.member(c).is_some_and(|m| m.hears_c),
            None => model
                .members
                .iter()
                .any(|m| Some(m.id) != model.controlled && m.alive && m.hears_c),
        }
    }

    fn build_level(&mut self, data: &WheelData, model: &CrewModel) {
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "layout").entered();
        let kind = self.centre.as_ref().map(|c| c.kind.clone());
        let sizes = self.sizes();
        let d = sizes.distance as f32;
        self.options.clear();
        match kind {
            Some(NodeKind::Start) | None => {
                self.build_shortcuts(data, model);
                for (k, off) in category_offsets(data.categories.len(), d)
                    .into_iter()
                    .enumerate()
                {
                    let c = &data.categories[k];
                    let mut n = Node::new(NodeKind::Category(k), off, sizes.node);
                    n.icon = c.icon.clone();
                    n.color = c.color;
                    n.tooltip = c.tooltip.clone();
                    n.hotkey = Some(((k + 1) % 10) as u8);
                    self.options.push(n);
                }
            }
            Some(NodeKind::Category(c)) => {
                let orders = data.category_orders(c, model.assault_available);
                let b = self.return_bearing();
                let hears = self.can_hear(model);
                for (k, (off, &o)) in option_offsets(orders.len(), b, d)
                    .into_iter()
                    .zip(&orders)
                    .enumerate()
                {
                    let def = &data.orders[o];
                    let mut n = self.order_node(data, model, o, None, off);
                    if def.must_set_target && def.needs_items && model.targets(&def.id).is_empty() {
                        n.blocked = Some(data.texts.no_targets.clone());
                    } else if !hears {
                        n.blocked = Some(if self.context.is_some() {
                            data.texts.cant_hear.clone()
                        } else {
                            data.texts.nobody_hears.clone()
                        });
                    }
                    if n.blocked.is_none() {
                        n.hotkey = Some(((k + 1) % 10) as u8);
                    }
                    self.options.push(n);
                }
            }
            Some(NodeKind::Order { order, target, .. }) => {
                let def = &data.orders[order];
                let b = self.return_bearing();
                let hears = self.can_hear(model);
                let offsets = option_offsets(def.options.len(), b, d);
                for (k, off) in offsets.into_iter().enumerate() {
                    let opt = &def.options[k];
                    let mut n = Node::new(
                        NodeKind::Order {
                            order,
                            option: Some(k),
                            target,
                        },
                        off,
                        sizes.node,
                    );
                    n.icon = opt.icon.clone().or_else(|| def.icon.clone());
                    n.color = def.color;
                    n.tooltip = opt.name.clone();
                    if self.context.is_none() && !def.manual && !def.crew_wide {
                        n.tooltip =
                            format!("{}\n{}\n{}", n.tooltip, data.texts.quick, data.texts.manual);
                    }
                    if hears {
                        n.hotkey = Some(((k + 1) % 10) as u8);
                    } else {
                        n.blocked = Some(if self.context.is_some() {
                            data.texts.cant_hear.clone()
                        } else {
                            data.texts.nobody_hears.clone()
                        });
                    }
                    self.options.push(n);
                }
            }
            Some(NodeKind::Assign { .. } | NodeKind::ShortcutCentre) => {}
        }
        self.set_return_hotkey();
    }

    fn order_node(
        &self,
        data: &WheelData,
        _model: &CrewModel,
        order: usize,
        option: Option<usize>,
        offset: [i32; 2],
    ) -> Node {
        let def = &data.orders[order];
        let mut n = Node::new(
            NodeKind::Order {
                order,
                option,
                target: None,
            },
            offset,
            self.sizes().node,
        );
        n.icon = option
            .and_then(|k| def.options.get(k))
            .and_then(|o| o.icon.clone())
            .or_else(|| def.icon.clone());
        n.color = def.color;
        n.tooltip = def.name.clone();
        let quick = !def.has_options()
            && !(def.must_set_target && def.needs_items)
            && self.context.is_none()
            && !def.manual
            && !def.crew_wide;
        if quick {
            n.tooltip = format!("{}\n{}\n{}", n.tooltip, data.texts.quick, data.texts.manual);
        }
        n
    }

    /// Shortcut nodes (§7.4.2): reports and job orders; reactor and
    /// steering candidates come from the model.
    fn build_shortcuts(&mut self, data: &WheelData, model: &CrewModel) {
        self.shortcuts.clear();
        self.shortcut_centre = None;
        let context_orders: Vec<(String, String)> = self
            .context
            .and_then(|c| model.member(c))
            .map(|m| {
                m.orders
                    .iter()
                    .map(|o| (o.identifier.clone(), o.option.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let dup = |id: &str, opt: &str| {
            context_orders
                .iter()
                .any(|(i, o)| i == id && (opt.is_empty() || o == opt))
        };
        let delegable = |id: &str| !model.controlled_orders.iter().any(|o| o == id);
        let mut picks: Vec<(usize, Option<usize>, Option<u16>)> = Vec::new();
        let push = |id: &str, option: Option<&str>, target: Option<u16>, picks: &mut Vec<_>| {
            if picks.len() >= 4 {
                return;
            }
            if let Some(o) = data.order(id) {
                let opt =
                    option.and_then(|op| data.orders[o].options.iter().position(|x| x.id == op));
                if !picks.iter().any(|(p, _, _)| *p == o) {
                    picks.push((o, opt, target));
                }
            }
        };
        if let Some(t) = model.shortcut_reactor
            && delegable("operatereactor")
            && !dup("operatereactor", "powerup")
        {
            push("operatereactor", Some("powerup"), Some(t), &mut picks);
        }
        if let Some(t) = model.shortcut_steer
            && delegable("steer")
            && !dup("steer", "")
        {
            push("steer", None, Some(t), &mut picks);
        }
        let active = |id: &str| model.active_reports.iter().any(|r| r == id);
        if delegable("fightintruders") && active("reportintruders") && !dup("fightintruders", "") {
            push("fightintruders", None, None, &mut picks);
        }
        if delegable("fixleaks") && !dup("fixleaks", "") && active("reportbreach") {
            push("fixleaks", None, None, &mut picks);
        }
        if active("reportbrokendevices") && delegable("repairsystems") && !dup("repairsystems", "")
        {
            push("repairsystems", None, None, &mut picks);
        }
        if !dup("extinguishfires", "") && active("reportfire") {
            push("extinguishfires", None, None, &mut picks);
        }
        if let Some(m) = self.context.and_then(|c| model.member(c)) {
            if let Some((_, orders)) = data.job_orders.iter().find(|(j, _)| *j == m.job) {
                for id in orders {
                    if let Some(o) = data.order(id) {
                        let def = &data.orders[o];
                        if dup(id, "")
                            || def.report
                            || def.category.is_none()
                            || (def.must_set_target && model.targets(id).is_empty())
                        {
                            continue;
                        }
                        push(id, None, None, &mut picks);
                    }
                }
            }
            if !m.orders.is_empty() {
                push("dismissed", None, None, &mut picks);
            }
        }
        picks.retain(|(o, _, _)| !data.orders[*o].hidden || data.orders[*o].id == "dismissed");
        if picks.is_empty() {
            return;
        }
        let sizes = self.sizes();
        let mut centre = Node::new(
            NodeKind::ShortcutCentre,
            [0, (1.35 * sizes.distance as f32) as i32],
            sizes.ret,
        );
        centre.color = Color::rgba(230, 114, 114, 255);
        self.shortcut_centre = Some(centre);
        for ((o, opt, target), off) in picks
            .into_iter()
            .zip(shortcut_offsets(4, sizes.distance))
            .take(4)
        {
            let _ = off;
            let mut n = self.order_node(data, model, o, opt, [0, 0]);
            n.kind = NodeKind::Order {
                order: o,
                option: opt,
                target,
            };
            n.size = sizes.assignment;
            n.from_size = sizes.assignment;
            self.shortcuts.push(n);
        }
        let offsets = shortcut_offsets(self.shortcuts.len(), sizes.distance);
        for (n, off) in self.shortcuts.iter_mut().zip(offsets) {
            n.offset = off;
        }
    }

    fn return_bearing(&self) -> f32 {
        match (&self.ret, &self.shortcut_centre) {
            (Some(r), _) => bearing([0, 0], r.offset),
            (None, Some(s)) => bearing([0, 0], s.offset),
            _ => 90.0,
        }
    }

    fn set_return_hotkey(&mut self) {
        let k = self.options.len() + 1;
        if let Some(r) = &mut self.ret {
            r.hotkey = Some((k % 10) as u8);
            r.big_badge = true;
        }
    }

    /// Navigate forward from option node `index` (§7.10).
    fn forward(&mut self, index: usize, data: &WheelData, model: &CrewModel, shortcut: bool) {
        let sizes = self.sizes();
        let mut node = if shortcut {
            self.shortcuts.remove(index)
        } else {
            self.options.remove(index)
        };
        self.options.clear();
        if let Some(mut r) = self.ret.take() {
            r.hotkey = None;
            self.history.push(r);
        }
        if let Some(mut c) = self.centre.take() {
            let off = node.offset;
            c.move_to(
                [
                    (off[0] as f32 * -0.65) as i32,
                    (off[1] as f32 * -0.65) as i32,
                ],
                sizes.ret,
            );
            c.tooltip = data.texts.back.clone();
            self.ret = Some(c);
        }
        node.hotkey = None;
        node.blocked = None;
        node.move_to([0, 0], sizes.node);
        self.centre = Some(node);
        self.shortcut_centre = None;
        self.shortcuts.clear();
        self.build_level(data, model);
    }

    /// Navigate backward (§7.10).
    fn backward(&mut self, data: &WheelData, model: &CrewModel) {
        let sizes = self.sizes();
        self.options.clear();
        let Some(mut r) = self.ret.take() else {
            return;
        };
        r.hotkey = None;
        r.big_badge = false;
        r.move_to([0, 0], sizes.node);
        self.centre = Some(r);
        if let Some(h) = self.history.pop() {
            self.ret = Some(h);
        }
        self.build_level(data, model);
    }

    /// Assignment nodes for the pending order (§7.9).
    fn assignment(&mut self, from: Node, data: &WheelData, model: &CrewModel) {
        let NodeKind::Order {
            order,
            option,
            target,
        } = from.kind.clone()
        else {
            return;
        };
        let def = &data.orders[order];
        let mut candidates: Vec<&super::MemberModel> = model
            .members
            .iter()
            .filter(|m| m.alive && !m.removed && m.player_team)
            .filter(|m| !(def.id == "follow" && Some(m.id) == model.controlled))
            .filter(|m| def.id != "dismissed" || !m.orders.is_empty())
            .collect();
        if candidates.is_empty() || self.centre.is_none() {
            return;
        }
        if def.id == "dismissed" {
            candidates.sort_by(|a, b| a.name.cmp(&b.name));
        } else {
            let has = |jobs: &[String], m: &super::MemberModel| jobs.contains(&m.job);
            candidates.sort_by_key(|m| {
                (
                    !has(&def.appropriate_jobs, m),
                    m.orders.iter().any(|o| o.identifier == def.id),
                    !has(&def.preferred_jobs, m),
                    Some(m.id) == model.controlled,
                )
            });
        }
        let sizes = self.sizes();
        self.options.clear();
        if let Some(mut r) = self.ret.take() {
            r.hotkey = None;
            self.history.push(r);
        }
        if let Some(mut c) = self.centre.take() {
            c.move_to([0, (0.65 * sizes.distance as f32) as i32], sizes.ret);
            c.tooltip = data.texts.back.clone();
            self.ret = Some(c);
        }
        let mut centre = from;
        centre.hotkey = None;
        centre.blocked = None;
        centre.move_to([0, 0], sizes.node);
        self.centre = Some(centre);
        self.shortcut_centre = None;
        self.shortcuts.clear();
        let offsets = assignment_offsets(candidates.len().min(10), sizes.distance);
        for (k, (m, off)) in candidates.iter().zip(offsets).enumerate() {
            let mut n = Node::new(
                NodeKind::Assign {
                    character: m.id,
                    order,
                    option,
                    target,
                },
                off,
                sizes.assignment,
            );
            n.icon = m
                .orders
                .first()
                .and_then(|o| o.icon.clone())
                .or_else(|| m.job_icon.clone());
            n.color = m.job_color;
            n.label = Some(m.name.to_uppercase());
            n.tooltip = m.name.clone();
            if m.hears_c || Some(m.id) == model.controlled {
                n.hotkey = Some(((k + 1) % 10) as u8);
            } else {
                n.blocked = Some(data.texts.cant_hear.clone());
            }
            self.options.push(n);
        }
        self.set_return_hotkey();
    }

    /// Primary action of an option or shortcut node.
    fn activate(
        &mut self,
        index: usize,
        shortcut: bool,
        secondary: bool,
        data: &WheelData,
        model: &CrewModel,
        actions: &mut Vec<CrewAction>,
    ) {
        let list = if shortcut {
            &self.shortcuts
        } else {
            &self.options
        };
        let Some(node) = list.get(index).cloned() else {
            return;
        };
        if node.blocked.is_some() || !model.can_issue {
            return;
        }
        match node.kind.clone() {
            NodeKind::Category(_) if !secondary => self.forward(index, data, model, shortcut),
            NodeKind::Order {
                order,
                option,
                target,
            } => {
                let def = &data.orders[order];
                let targets = model.targets(&def.id);
                let target = target
                    .or_else(|| (def.must_set_target && !targets.is_empty()).then(|| targets[0]));
                let option_set = option.is_some() || !def.has_options();
                let manual_allowed = self.context.is_none() && !def.crew_wide && option_set;
                if secondary {
                    if manual_allowed {
                        let node = if shortcut {
                            self.shortcuts.remove(index)
                        } else {
                            self.options.remove(index)
                        };
                        let mut n = node;
                        n.kind = NodeKind::Order {
                            order,
                            option,
                            target,
                        };
                        self.assignment(n, data, model);
                    }
                    return;
                }
                if !option_set {
                    // The option level keeps the order's target.
                    if let Some(n) = if shortcut {
                        self.shortcuts.get_mut(index)
                    } else {
                        self.options.get_mut(index)
                    } {
                        n.kind = NodeKind::Order {
                            order,
                            option,
                            target,
                        };
                    }
                    self.forward(index, data, model, shortcut);
                    for o in &mut self.options {
                        if let NodeKind::Order { target: t, .. } = &mut o.kind {
                            *t = target;
                        }
                    }
                    return;
                }
                if def.manual && self.context.is_none() && !def.crew_wide {
                    let node = if shortcut {
                        self.shortcuts.remove(index)
                    } else {
                        self.options.remove(index)
                    };
                    let mut n = node;
                    n.kind = NodeKind::Order {
                        order,
                        option,
                        target,
                    };
                    self.assignment(n, data, model);
                    return;
                }
                let recipient = if def.crew_wide {
                    IssueTarget::CrewWide
                } else {
                    match self.context {
                        Some(c) => IssueTarget::Character(c),
                        None => IssueTarget::Quick,
                    }
                };
                actions.push(CrewAction::Issue {
                    order: def.id.clone(),
                    option: option
                        .and_then(|k| def.options.get(k))
                        .map(|o| o.id.clone())
                        .unwrap_or_default(),
                    target,
                    recipient,
                });
                self.close();
            }
            NodeKind::Assign {
                character,
                order,
                option,
                target,
            } if !secondary => {
                let def = &data.orders[order];
                let targets = model.targets(&def.id);
                let target = target
                    .or_else(|| (def.must_set_target && !targets.is_empty()).then(|| targets[0]));
                actions.push(CrewAction::Issue {
                    order: def.id.clone(),
                    option: option
                        .and_then(|k| def.options.get(k))
                        .map(|o| o.id.clone())
                        .unwrap_or_default(),
                    target,
                    recipient: IssueTarget::Character(character),
                });
                self.close();
            }
            _ => {}
        }
    }

    /// Input while open (§7.11). `centre` = the frame centre.
    pub fn update(
        &mut self,
        input: &CrewInput,
        centre: [f32; 2],
        data: &WheelData,
        model: &CrewModel,
        actions: &mut Vec<CrewAction>,
        mouse_on: &mut bool,
    ) {
        for n in self
            .options
            .iter_mut()
            .chain(self.shortcuts.iter_mut())
            .chain(self.centre.iter_mut())
            .chain(self.ret.iter_mut())
            .chain(self.shortcut_centre.iter_mut())
        {
            n.t = (n.t + input.dt).min(ANIM_TIME);
            n.flash = (n.flash - input.dt).max(0.0);
        }
        if !self.open {
            return;
        }
        *mouse_on = true;
        let k = &input.keys;
        let on_option = self
            .options
            .iter()
            .position(|n| n.rect(centre).contains(input.mouse));
        let on_shortcut = self
            .shortcuts
            .iter()
            .position(|n| n.rect(centre).contains(input.mouse));
        let on_return = self
            .ret
            .as_ref()
            .is_some_and(|r| r.rect(centre).contains(input.mouse));
        // Mouse clicks on nodes.
        if input.primary_clicked && !self.clickless {
            if let Some(i) = on_option {
                actions.push(CrewAction::Sound(UiSound::Select));
                self.activate(i, false, false, data, model, actions);
                return;
            }
            if let Some(i) = on_shortcut {
                actions.push(CrewAction::Sound(UiSound::Select));
                self.activate(i, true, false, data, model, actions);
                return;
            }
            if on_return {
                actions.push(CrewAction::Sound(UiSound::Select));
                self.backward(data, model);
                return;
            }
        }
        if input.secondary_clicked {
            if let Some(i) = on_option {
                self.activate(i, false, true, data, model, actions);
                return;
            }
            if let Some(i) = on_shortcut {
                self.activate(i, true, true, data, model, actions);
                return;
            }
        }
        // Step 1: closing.
        let can_toggle = true;
        if input.secondary_clicked
            || k.escape
            || !model.can_issue
            || (k.command_hit
                && self.selection.is_none()
                && !self.clickless
                && can_toggle
                && !self.opening_click)
        {
            self.close();
            return;
        }
        if !k.command_held {
            // Step 2: quick release closes.
            if self.clickless
                && !self.opening_click
                && self
                    .selection
                    .is_some_and(|(_, t, _)| t < CLICKLESS_HIGHLIGHT)
            {
                self.close();
                return;
            }
            self.clickless = false;
            self.opening_click = false;
            self.selection = None;
        } else {
            // Step 3: clickless selection by bearing.
            let c = self.centre.as_ref().map(|c| c.rect(centre));
            if c.is_some_and(|c| c.contains(input.mouse)) {
                self.selection = None;
            } else if !self.options.is_empty() || self.ret.is_some() {
                self.clickless = true;
                let mouse_b = flip_bearing([centre[0], centre[1]], input.mouse);
                let mut best: Option<(usize, f32)> = None;
                for (i, n) in self.options.iter().enumerate() {
                    let b = flip_bearing([0.0, 0.0], [n.offset[0] as f32, n.offset[1] as f32]);
                    let diff = (b - mouse_b).abs();
                    if best.is_none_or(|(_, d)| diff < d) {
                        best = Some((i, diff));
                    }
                }
                if let Some(r) = &self.ret {
                    let b = flip_bearing([0.0, 0.0], [r.offset[0] as f32, r.offset[1] as f32]);
                    let diff = (b - mouse_b).abs();
                    if best.is_none_or(|(_, d)| diff < d) {
                        best = Some((usize::MAX, diff));
                    }
                }
                if let Some((i, _)) = best {
                    let focusable =
                        i == usize::MAX || self.options.get(i).is_some_and(|n| n.blocked.is_none());
                    match &mut self.selection {
                        Some((s, t, highlighted)) if *s == i && focusable => {
                            *t += input.dt;
                            if *t >= CLICKLESS_HIGHLIGHT {
                                *highlighted = true;
                            }
                            if *t >= CLICKLESS_ACTIVATE {
                                self.selection = None;
                                if i == usize::MAX {
                                    self.backward(data, model);
                                } else {
                                    self.activate(i, false, k.shift_held, data, model, actions);
                                }
                                return;
                            }
                        }
                        _ => self.selection = Some((i, 0.0, false)),
                    }
                }
            }
        }
        // Step 4: digit hotkeys.
        for (digit, hit) in k.digits.iter().enumerate() {
            if !*hit {
                continue;
            }
            let d = digit as u8;
            if let Some(i) = self.options.iter().position(|n| n.hotkey == Some(d)) {
                self.selection = None;
                self.activate(i, false, k.shift_held, data, model, actions);
                return;
            }
            if self.ret.as_ref().is_some_and(|r| r.hotkey == Some(d)) {
                self.backward(data, model);
                return;
            }
        }
    }

    /// Draws the interface (§7.2–§7.3).
    pub fn draw(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        data: &WheelData,
        tip: &mut Option<Tip>,
        mouse: [f32; 2],
    ) {
        if !self.open {
            return;
        }
        let (w, h) = ui.screen();
        let centre = [w as f32 / 2.0, h as f32 / 2.0];
        let bg = ui
            .resources()
            .styles
            .style("CommandBackground")
            .map_or(Color::WHITE, |s| s.color);
        draw_style(
            ui,
            list,
            "CommandBackground",
            State::None,
            Rect::new(0, 0, w as i32, h as i32),
            Some(bg.mul_alpha(0.8)),
        );
        let selected = self.selection.and_then(|(i, _, hl)| hl.then_some(i));
        // Connectors.
        if let Some(c) = &self.centre {
            let crect = c.rect(centre);
            let assign = self
                .options
                .iter()
                .any(|n| matches!(n.kind, NodeKind::Assign { .. }));
            let mut targets: Vec<(&Node, usize)> = Vec::new();
            if !assign {
                targets.extend(self.options.iter().enumerate().map(|(i, n)| (n, i)));
            }
            if let Some(r) = &self.ret {
                targets.push((r, usize::MAX));
            }
            if let Some(s) = &self.shortcut_centre {
                targets.push((s, usize::MAX - 1));
            }
            for (n, i) in targets {
                let r = n.rect(centre);
                let hot = r.contains(mouse) || selected == Some(i);
                let color = if hot {
                    n.color
                } else {
                    n.color.mul_alpha(0.75)
                };
                connector(
                    list,
                    crect,
                    r,
                    c.size as f32 * 0.5,
                    n.size as f32 * 0.5,
                    if hot { 4.0 } else { 2.0 },
                    color,
                );
            }
            if let Some(s) = &self.shortcut_centre {
                let sr = s.rect(centre);
                for n in &self.shortcuts {
                    let r = n.rect(centre);
                    let hot = r.contains(mouse);
                    let color = if hot {
                        n.color
                    } else {
                        n.color.mul_alpha(0.75)
                    };
                    connector(
                        list,
                        sr,
                        r,
                        s.size as f32 * 0.45,
                        n.size as f32 * 0.5,
                        if hot { 4.0 } else { 2.0 },
                        color,
                    );
                }
            }
        }
        let draw_node =
            |ui: &mut Ui, list: &mut UiDrawList, n: &Node, hot: bool, tip: &mut Option<Tip>| {
                let r = n.rect(centre);
                let color = if hot {
                    n.color
                } else {
                    n.color.mul_alpha(0.75)
                };
                if n.flash > 0.0
                    && let Some(glow) = paint::slot_icon(ui, "UIGlowCircular")
                {
                    // Matches original behaviour: up from almost full
                    // brightness, then out.
                    let k = (n.flash / FLASH_TIME * 0.8 * std::f32::consts::PI).sin();
                    let orange = Color::rgba(255, 165, 0, 255);
                    paint::icon_quad(list, &glow, r.to_f32(), orange.mul_alpha(k));
                }
                match &n.kind {
                    NodeKind::Start if n.icon.is_none() => {
                        draw_style(
                            ui,
                            list,
                            "CommandStartNode",
                            State::None,
                            r,
                            Some(if hot {
                                n.color
                            } else {
                                n.color.mul_alpha(0.75)
                            }),
                        );
                    }
                    NodeKind::Start => {
                        draw_style(
                            ui,
                            list,
                            "CommandNodeContainer",
                            State::None,
                            r,
                            Some(color),
                        );
                        // The head (as the portrait, CHUD §5: flipped),
                        // fitted into 0.7 × the node around (x + 0.35 w,
                        // centre y), then the job icon over it.
                        if let Some(h) = &n.head {
                            let [sx, sy, sw, sh] = h.source;
                            let fit = 0.7 * r.w.min(r.h) as f32;
                            if sw > 0.0 && sh > 0.0 {
                                let k = (fit / sw).min(fit / sh);
                                let (dw, dh) = (sw * k, sh * k);
                                let c = [
                                    r.x as f32 + 0.35 * r.w as f32,
                                    r.y as f32 + r.h as f32 / 2.0,
                                ];
                                paint::texture_quad(
                                    list,
                                    &h.texture,
                                    [sx + sw, sy, -sw, sh],
                                    [c[0] - dw / 2.0, c[1] - dh / 2.0, dw, dh],
                                    Color::WHITE,
                                );
                            }
                        }
                        if let Some(i) = &n.icon {
                            let jr = [
                                r.x as f32 + 0.5 * r.w as f32,
                                r.y as f32 + 0.1 * r.h as f32,
                                0.6 * r.w as f32,
                                0.8 * r.h as f32,
                            ];
                            paint::icon_fit(list, i, jr, n.color, 1.0);
                        }
                    }
                    NodeKind::ShortcutCentre => {
                        draw_style(ui, list, "CommandShortcutNode", State::None, r, None);
                    }
                    NodeKind::Assign { .. } => {
                        if let Some(i) = &n.icon {
                            paint::icon_fit(list, i, r.to_f32(), color, 1.2);
                        } else {
                            draw_style(ui, list, "CommandIdleNode", State::None, r, Some(color));
                        }
                        if let Some(label) = &n.label {
                            let s = paint::measure(ui, "SmallFont", label);
                            paint::text(
                                ui,
                                list,
                                "SmallFont",
                                label,
                                [
                                    r.x as f32 + (r.w as f32 - s[0]) / 2.0,
                                    r.y as f32 - 0.25 * r.h as f32 - s[1],
                                ],
                                color,
                                1.0,
                            );
                        }
                    }
                    _ => {
                        if let Some(i) = &n.icon {
                            paint::icon_fit(list, i, r.to_f32(), color, 1.0);
                        }
                    }
                }
                if n.blocked.is_some()
                    && let Some(c) = &data.cancel
                {
                    let red = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
                    paint::icon_fit(
                        list,
                        c,
                        r.to_f32(),
                        if hot { red } else { red.mul_alpha(0.75) },
                        0.9,
                    );
                }
                if let Some(d) = n.hotkey {
                    let rel = if n.big_badge { 0.4 } else { 0.25 };
                    let s = (r.w as f32 * rel) as i32;
                    let br = Rect::new(r.x + (r.w - s) / 2, r.bottom() - s / 2, s, s);
                    draw_style(ui, list, "CommandHotkeyContainer", State::None, br, None);
                    let t = d.to_string();
                    let ts = paint::measure(ui, "Font", &t);
                    paint::text(
                        ui,
                        list,
                        "Font",
                        &t,
                        [
                            br.x as f32 + (br.w as f32 - ts[0]) / 2.0,
                            br.y as f32 + (br.h as f32 - ts[1]) / 2.0,
                        ],
                        Color::BLACK,
                        1.0,
                    );
                }
                if r.contains(mouse) {
                    let text = n.blocked.clone().unwrap_or_else(|| n.tooltip.clone());
                    *tip = Some(Tip(r, text));
                }
            };
        if let Some(s) = &self.shortcut_centre {
            draw_node(ui, list, s, false, tip);
        }
        for n in &self.shortcuts {
            let hot = n.rect(centre).contains(mouse);
            draw_node(ui, list, n, hot, tip);
        }
        if let Some(r) = &self.ret {
            let hot = r.rect(centre).contains(mouse) || selected == Some(usize::MAX);
            draw_node(ui, list, r, hot, tip);
        }
        if let Some(c) = &self.centre {
            draw_node(ui, list, c, false, tip);
        }
        for (i, n) in self.options.iter().enumerate() {
            let hot = n.rect(centre).contains(mouse) || selected == Some(i);
            draw_node(ui, list, n, hot, tip);
        }
    }
}

/// Bearing with y flipped (counter-clockwise from the right, degrees
/// 0…360).
fn flip_bearing(from: [f32; 2], to: [f32; 2]) -> f32 {
    let d = (-(to[1] - from[1])).atan2(to[0] - from[0]).to_degrees();
    if d < 0.0 { d + 360.0 } else { d }
}

fn connector(list: &mut UiDrawList, a: Rect, b: Rect, ma: f32, mb: f32, width: f32, color: Color) {
    let ca = [a.x as f32 + a.w as f32 / 2.0, a.y as f32 + a.h as f32 / 2.0];
    let cb = [b.x as f32 + b.w as f32 / 2.0, b.y as f32 + b.h as f32 / 2.0];
    let d = [cb[0] - ca[0], cb[1] - ca[1]];
    let len = d[0].hypot(d[1]);
    if len <= ma + mb {
        return;
    }
    let u = [d[0] / len, d[1] / len];
    let s = [ca[0] + u[0] * ma, ca[1] + u[1] * ma];
    let e = [cb[0] - u[0] * mb, cb[1] - u[1] * mb];
    paint::line(list, s, e, width, color);
}
