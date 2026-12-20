// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Order instances, the per-character order list and the crew-wide active
//! orders.
//! Rules: docs/specs/ai-human.md §12.2, §12.6 (steps 1–6, manual priority,
//! quick assignment); docs/specs/crew-and-orders.md §9, §10.

use std::sync::Arc;

use abyssal_content::orders::{OrderCategory, OrderPrefab};

use crate::EntityId;

/// The most orders a character holds (`crew-and-orders.md` §14).
// Matches original behaviour: max current orders and highest manual priority.
pub const MAX_CURRENT_ORDERS: usize = 3;
/// The highest manual priority.
pub const HIGHEST_MANUAL_PRIORITY: i32 = 3;

/// What an order points at (§12.2).
#[derive(Debug, Clone, PartialEq)]
pub enum OrderTarget {
    /// Nothing.
    None,
    /// An entity (item, hull, character).
    Entity(EntityId),
    /// A world position with its hull.
    Position {
        /// World position (px).
        pos: [f32; 2],
        /// Hull there.
        hull: Option<EntityId>,
    },
    /// A wall section.
    WallSection {
        /// The wall.
        wall: EntityId,
        /// Section index.
        section: usize,
    },
}

/// An order instance (§12.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    /// The prefab.
    pub prefab: Arc<OrderPrefab>,
    /// Option (empty = none).
    pub option: String,
    /// Manual priority 1–3.
    pub manual_priority: i32,
    /// Who gave it.
    pub giver: Option<EntityId>,
    /// Target.
    pub target: OrderTarget,
}

impl Order {
    /// A new order without option and target.
    pub fn new(prefab: Arc<OrderPrefab>) -> Self {
        Self {
            prefab,
            option: String::new(),
            manual_priority: HIGHEST_MANUAL_PRIORITY,
            giver: None,
            target: OrderTarget::None,
        }
    }

    /// The identifier.
    pub fn identifier(&self) -> &str {
        &self.prefab.identifier
    }

    /// Same identifier and same option (§12.2 matching).
    pub fn matches(&self, other: &Order) -> bool {
        self.identifier() == other.identifier() && self.option.eq_ignore_ascii_case(&other.option)
    }

    /// The target entity, if any.
    pub fn target_entity(&self) -> Option<EntityId> {
        match self.target {
            OrderTarget::Entity(e) => Some(e),
            OrderTarget::WallSection { wall, .. } => Some(wall),
            _ => None,
        }
    }

    /// Is this a dismissal?
    pub fn is_dismissal(&self) -> bool {
        self.prefab.is_dismissal()
    }

    /// For a dismissal: does it dismiss `order` (§12.2)?
    pub fn dismisses(&self, order: &Order) -> bool {
        if !self.is_dismissal() || self.option.is_empty() {
            return false;
        }
        let (id, option) = self.option.split_once('.').unwrap_or((&self.option, ""));
        id.eq_ignore_ascii_case(order.identifier()) && option.eq_ignore_ascii_case(&order.option)
    }

    /// The dismissal option that dismisses this order.
    pub fn dismissal_option(&self) -> String {
        if self.option.is_empty() {
            self.identifier().to_owned()
        } else {
            format!("{}.{}", self.identifier(), self.option)
        }
    }
}

/// Is an option valid for the order (§12.2)? `level_connects` = the level
/// connects two locations (steer's navigation options).
pub fn option_valid(prefab: &OrderPrefab, option: &str, level_connects: bool) -> bool {
    if option.is_empty() {
        return prefab.options.is_empty() && prefab.hidden_options.is_empty()
            || prefab.is_dismissal();
    }
    if prefab.identifier == "steer"
        && (option.eq_ignore_ascii_case("navigateback")
            || option.eq_ignore_ascii_case("navigatetodestination"))
    {
        return level_connects;
    }
    true
}

/// Applies a new order to a character's list (§12.6 steps 4–5). The list
/// is sorted by manual priority, highest first.
pub fn apply_to_list(list: &mut Vec<Order>, order: &Order) {
    // Step 4: an existing order with the same identifier leaves; the ones
    // ranked below move up.
    if !order.is_dismissal()
        && let Some(i) = list
            .iter()
            .position(|o| o.identifier() == order.identifier())
    {
        let removed = list.remove(i);
        for o in list.iter_mut() {
            if o.manual_priority < removed.manual_priority {
                o.manual_priority += 1;
            }
        }
        list.retain(|o| o.manual_priority > 0);
        sort(list);
    }
    if order.is_dismissal() {
        if order.option.is_empty() {
            list.clear();
            return;
        }
        if let Some(i) = list.iter().position(|o| order.dismisses(o)) {
            let removed = list.remove(i);
            for o in list.iter_mut() {
                if o.manual_priority < removed.manual_priority {
                    o.manual_priority += 1;
                }
            }
        }
        sort(list);
        return;
    }
    for o in list.iter_mut() {
        if o.manual_priority <= order.manual_priority {
            o.manual_priority -= 1;
        }
    }
    list.retain(|o| o.manual_priority > 0);
    list.push(order.clone());
    sort(list);
    list.truncate(MAX_CURRENT_ORDERS);
}

fn sort(list: &mut [Order]) {
    list.sort_by_key(|o| std::cmp::Reverse(o.manual_priority));
}

/// The manual priority of a newly given order (§12.6).
pub fn new_manual_priority(list: &[Order], prefab: &OrderPrefab) -> i32 {
    if prefab.assignment_priority >= 100 || list.is_empty() {
        return HIGHEST_MANUAL_PRIORITY;
    }
    let mut priority = HIGHEST_MANUAL_PRIORITY;
    for o in list {
        if o.prefab.assignment_priority > prefab.assignment_priority {
            priority -= 1;
        } else {
            break;
        }
    }
    priority.max(1)
}

/// Is an order of this category a movement order?
pub fn is_movement(prefab: &OrderPrefab) -> bool {
    prefab.category == Some(OrderCategory::Movement)
}

/// A crew member as quick assignment sees it (§12.6).
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The character.
    pub id: EntityId,
    /// On the giver's submarine.
    pub on_giver_sub: bool,
    /// Already ordered to operate this item.
    pub operating_target: bool,
    /// Has a job appropriate for the order.
    pub appropriate_job: bool,
    /// Already has this order.
    pub has_order: bool,
    /// Has a preferred job.
    pub preferred_job: bool,
    /// Is a bot.
    pub bot: bool,
    /// Current AI objective priority (0 without AI).
    pub objective_priority: f32,
    /// Skill level in the order's skill.
    pub skill: f32,
    /// Can hear the giver.
    pub can_hear: bool,
}

/// Quick assignment (§12.6): the first candidate by the sort keys that can
/// hear the giver; else `None` (the caller falls back to the giver).
pub fn quick_assign(candidates: &[Candidate]) -> Option<EntityId> {
    let mut sorted: Vec<&Candidate> = candidates.iter().collect();
    sorted.sort_by(|a, b| {
        b.on_giver_sub
            .cmp(&a.on_giver_sub)
            .then(b.operating_target.cmp(&a.operating_target))
            .then(b.appropriate_job.cmp(&a.appropriate_job))
            .then(a.has_order.cmp(&b.has_order))
            .then(b.preferred_job.cmp(&a.preferred_job))
            .then(b.bot.cmp(&a.bot))
            .then(a.objective_priority.total_cmp(&b.objective_priority))
            .then(b.skill.total_cmp(&a.skill))
    });
    sorted.into_iter().find(|c| c.can_hear).map(|c| c.id)
}

/// A crew-wide order (§10).
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveOrder {
    /// The order.
    pub order: Order,
    /// Seconds left before it fades (`None` = no fade).
    pub fade_out: Option<f32>,
}

/// Same prefab (ignore for unignore) and same target (§10).
fn active_matches(
    entry: &ActiveOrder,
    order: &Order,
    linked: &dyn Fn(EntityId, EntityId) -> bool,
) -> bool {
    let entry_id = entry.order.identifier();
    let wanted = if order.identifier() == "unignorethis" {
        "ignorethis"
    } else {
        order.identifier()
    };
    if entry_id != wanted {
        return false;
    }
    match (&entry.order.target, &order.target) {
        (OrderTarget::Entity(a), OrderTarget::Entity(b)) => a == b || linked(*a, *b),
        (
            OrderTarget::WallSection {
                wall: a,
                section: sa,
            },
            OrderTarget::WallSection {
                wall: b,
                section: sb,
            },
        ) => a == b && sa == sb,
        (
            OrderTarget::Position { hull: Some(a), .. },
            OrderTarget::Position { hull: Some(b), .. },
        ) => a == b || linked(*a, *b),
        _ => false,
    }
}

/// Adds a crew-wide order (§10 "Add"). `linked` says whether two hulls
/// are linked. Returns false when the order was not added.
pub fn add_active(
    list: &mut Vec<ActiveOrder>,
    order: Order,
    fade_out: Option<f32>,
    linked: &dyn Fn(EntityId, EntityId) -> bool,
) -> bool {
    if order.target_entity().is_none() && !matches!(order.target, OrderTarget::Position { .. }) {
        tracing::warn!("active order \"{}\" without a target", order.identifier());
        return false;
    }
    let unignore = order.identifier() == "unignorethis";
    if let Some(i) = list.iter().position(|e| active_matches(e, &order, linked)) {
        if unignore {
            list.remove(i);
        } else {
            list[i].fade_out = fade_out;
        }
        return true;
    }
    if unignore {
        return false;
    }
    list.push(ActiveOrder { order, fade_out });
    true
}

/// Counts fade-out times down and drops expired entries and those whose
/// target is gone (§10 "Update").
pub fn update_active(list: &mut Vec<ActiveOrder>, dt: f32, exists: &dyn Fn(EntityId) -> bool) {
    for e in list.iter_mut() {
        if let Some(t) = &mut e.fade_out {
            *t -= dt;
        }
    }
    list.retain(|e| {
        e.fade_out.is_none_or(|t| t > 0.0) && e.order.target_entity().is_none_or(exists)
    });
}
