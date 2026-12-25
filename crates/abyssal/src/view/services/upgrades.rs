// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The upgrade window's side of the game screen: what it shows of the
//! submarine, and carrying out what the player asks for.
//!
//! Rules: `docs/specs/campaign-ui/03-upgrades-shipyard.md` §3–§7.

use abyssal_content::prefabs::ItemPrefab;
use abyssal_content::prefabs::upgrades::{ResourceCost, UpgradeCategory, UpgradeModule};
use abyssal_formats::save::session::Campaign;
use abyssal_formats::sub_info::SubInfo;
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_sim::sim::sonar_view::{gift_wrap, wall_corners};
use abyssal_sim::sim::trade::TradeItem;
use abyssal_sim::upgrades::{UpgradeEntry, category_accepts, item_admits};
use abyssal_sim::{EntityId, EntityKind, Submarine};
use abyssal_ui::UiSound;
use abyssal_ui::hud::inventory::HudTexts;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::new_game::{sub_description, sub_display_name};
use abyssal_ui::screens::upgrade_store::{
    Category, Choice, Material, Module, Plan, PlanItem, RefitAction, RefitModel, RefitScreen,
    Repair, RepairOffer, Slot, SlotState, SubLabel,
};
use abyssal_world::campaign::round_state::CampaignRole;
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::refit::{self, Offer, swaps};
use abyssal_world::services::shipyard;

use super::Shared;
use crate::view::inventory::{description, item_name};

/// Seconds between looks at the materials and the damage.
const INTERVAL: f32 = 0.5;
/// The upgrade NPC thanks at most this often (s).
const THANKS_INTERVAL: f32 = 300.0;
/// Side of an unscaled preview (display units).
const PREVIEW: f32 = 128.0;

/// The upgrade window and what it shows.
pub struct UpgradesView {
    pub(super) screen: RefitScreen,
    pub(super) model: RefitModel,
    clock: f32,
}

impl UpgradesView {
    pub(super) fn new(screen: RefitScreen) -> Self {
        Self {
            screen,
            model: RefitModel::default(),
            clock: 0.0,
        }
    }

    /// Shows the window.
    pub(super) fn open(&mut self, view: &mut RoundView<'_>, sh: &mut Shared) {
        let Some(content) = view.campaign.content.clone() else {
            return;
        };
        swaps::prepare(view, &content);
        self.read(view, &content, sh);
        self.screen.open();
    }

    /// One frame.
    pub(super) fn frame(
        &mut self,
        view: &mut RoundView<'_>,
        dt: f32,
        sh: &mut Shared,
    ) -> Vec<UiSound> {
        if !self.screen.is_open() {
            return Vec::new();
        }
        let Some(content) = view.campaign.content.clone() else {
            return Vec::new();
        };
        self.clock -= dt;
        if self.clock <= 0.0 || self.model.balance != abyssal_world::services::balance(view) {
            self.read(view, &content, sh);
        }
        let (actions, sounds) = self.screen.update(dt, &self.model, &sh.texts);
        let mut acted = false;
        for a in actions {
            let bought = match a {
                RefitAction::Buy(id) => {
                    let offer = offer_of(&content, id);
                    refit::buy(view, &content, offer)
                }
                RefitAction::Swap(slot, item) => swaps::swap(view, &content, slot, item),
                RefitAction::Uninstall(slot) => swaps::uninstall(view, &content, slot),
                RefitAction::Repair(what) => {
                    acted |= refit::buy_repair(view, &content, repair(what));
                    false
                }
                RefitAction::Closed => false,
            };
            acted |= bought;
            // On a server that is the server's business.
            if bought && view.campaign.role != CampaignRole::Client {
                super::npc_says(
                    view,
                    InteractionType::Upgrade,
                    "Dialog.UpgradePurchased",
                    THANKS_INTERVAL,
                );
            }
        }
        if acted {
            self.read(view, &content, sh);
        }
        sounds
    }

    fn read(&mut self, view: &RoundView<'_>, content: &RoundContent, sh: &mut Shared) {
        self.clock = INTERVAL;
        let plan = plan(view, content, sh);
        let have = refit::materials(view);
        let mut model = RefitModel {
            revision: self.model.revision,
            balance: abyssal_world::services::balance(view),
            funds: super::funds(view),
            refused: !view.campaign.rights.refit,
            sub: label(view, &sh.texts),
            categories: categories(view, content, &plan.ids, &have, sh),
            slots: slots(view, content, &plan.ids, sh),
            repairs: [Repair::Hull, Repair::Items, Repair::Shuttles]
                .map(|what| offer_repair(view, content, what))
                .to_vec(),
            plan: plan.plan,
        };
        if model != self.model {
            model.revision += 1;
        }
        self.model = model;
    }
}

fn repair(what: Repair) -> refit::Repair {
    match what {
        Repair::Hull => refit::Repair::Hull,
        Repair::Items => refit::Repair::Items,
        Repair::Shuttles => refit::Repair::Shuttles,
    }
}

fn offer_repair(view: &RoundView<'_>, content: &RoundContent, what: Repair) -> RepairOffer {
    let kind = repair(what);
    let price = refit::repair_price(view, content, kind);
    RepairOffer {
        what,
        price,
        // Shuttles come along whatever happens: none is ever left behind.
        needed: what != Repair::Shuttles && price > 0 && !refit::repair_bought(view, kind),
    }
}

/// Modules are named by their place in category × module order.
fn offer_id(content: &RoundContent, offer: Offer) -> usize {
    offer.category * content.prefabs.upgrades.modules.len() + offer.module
}

fn offer_of(content: &RoundContent, id: usize) -> Offer {
    let n = content.prefabs.upgrades.modules.len().max(1);
    Offer {
        category: id / n,
        module: id % n,
    }
}

fn category_name(c: &UpgradeCategory, t: &dyn HudTexts) -> String {
    t.text(&c.name_key()).unwrap_or_else(|| c.name.clone())
}

fn module_name(m: &UpgradeModule, t: &dyn HudTexts) -> String {
    t.text(&m.name_key()).unwrap_or_else(|| m.name.clone())
}

/// Name, class and tier of the main submarine (§6.1 step 1).
fn label(view: &RoundView<'_>, t: &dyn MenuTexts) -> SubLabel {
    let info = view
        .session
        .as_deref()
        .and_then(|s| s.current_sub())
        .and_then(shipyard::header);
    info.map_or_else(SubLabel::default, |i| sub_label(&i, t))
}

/// Name, class and tier of a submarine with their tooltips.
pub(super) fn sub_label(info: &SubInfo, t: &dyn MenuTexts) -> SubLabel {
    let class = info.class.key();
    let text = |key: String| t.game_opt(&key).unwrap_or_default();
    SubLabel {
        name: sub_display_name(t, info),
        class: t
            .game("submarineclass.classsuffixformat")
            .replace("[type]", &t.game(&format!("submarineclass.{class}"))),
        class_tip: format!(
            "{}\n\n{}",
            t.game("submarineclass.description"),
            text(format!("submarineclass.{class}.description"))
        ),
        tier: t.game(&format!("submarinetier.{}", info.tier)),
        tier_tip: t.game("submarinetier.description"),
        description: sub_description(t, info),
    }
}

// ---- the plan ----------------------------------------------------------------------------

struct Drawn {
    plan: Plan,
    /// The items of the plan.
    ids: Vec<EntityId>,
}

fn items<'a>(
    view: &'a RoundView<'_>,
    content: &'a RoundContent,
) -> impl Iterator<
    Item = (
        &'a Submarine,
        &'a abyssal_sim::MapEntity,
        &'a abyssal_sim::entities::Item,
        &'a ItemPrefab,
    ),
> {
    refit::fitted_subs(view).flat_map(move |(_, s)| {
        s.entities.iter().filter_map(move |e| match &e.kind {
            EntityKind::Item(i) => {
                let prefab = content.prefabs.items.get(i.prefab)?;
                Some((s, e, &**i, &**prefab))
            }
            _ => None,
        })
    })
}

fn plan(view: &RoundView<'_>, content: &RoundContent, sh: &mut Shared) -> Drawn {
    let mut out = Drawn {
        plan: Plan::default(),
        ids: Vec::new(),
    };
    let main = view.info.main_sub;
    let Some(sub) = view.records.submarines.get(main) else {
        return out;
    };
    let d = abyssal_sim::outpost::dock::docked_borders(view.records, &content.prefabs, main);
    let (w, h) = (d.w as f32, d.h as f32);
    if w <= 0.0 || h <= 0.0 {
        return out;
    }
    let offset = |s: &Submarine| {
        [
            s.position[0] - sub.position[0],
            s.position[1] - sub.position[1],
        ]
    };
    let point = |p: [f32; 2]| [(p[0] - d.x as f32) / w, (d.y as f32 - p[1]) / h];
    let place = |s: &Submarine, r: abyssal_sim::Rect| {
        let o = offset(s);
        let [x, y] = point([r.x as f32 + o[0], r.y as f32 + o[1]]);
        [x, y, r.w as f32 / w, r.h as f32 / h]
    };
    out.plan.size = [w, h];
    // Rooms: linked ones share an outline.
    for (_, s) in refit::fitted_subs(view) {
        let hulls: Vec<_> = s
            .entities
            .iter()
            .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
            .collect();
        let mut group: Vec<usize> = (0..hulls.len()).collect();
        for a in 0..hulls.len() {
            for b in 0..hulls.len() {
                if hulls[a].links.contains(&hulls[b].id) {
                    let (from, to) = (group[a].max(group[b]), group[a].min(group[b]));
                    for g in &mut group {
                        if *g == from {
                            *g = to;
                        }
                    }
                }
            }
        }
        for g in 0..hulls.len() {
            let members: Vec<[f32; 4]> = hulls
                .iter()
                .zip(&group)
                .filter(|(_, m)| **m == g)
                .map(|(h, _)| place(s, h.rect))
                .collect();
            match members[..] {
                [] => {}
                [one] => out.plan.rooms.push(one),
                _ => out.plan.groups.push(members),
            }
        }
    }
    // The edge around the walls.
    let mut corners = Vec::new();
    for e in &sub.entities {
        let EntityKind::Structure(s) = &e.kind else {
            continue;
        };
        if content
            .prefabs
            .structures
            .get(s.prefab)
            .is_some_and(|p| p.body)
        {
            let r = e.rect;
            let rect = [r.x as f32, r.y as f32, r.w as f32, r.h as f32];
            corners.extend(wall_corners(rect, s.rotation.to_radians()));
        }
    }
    match gift_wrap(&corners) {
        Ok(hull) => {
            let next = hull.iter().cycle().skip(1);
            out.plan.edges = hull
                .iter()
                .zip(next)
                .map(|(a, b)| (point(*a), point(*b)))
                .collect();
        }
        Err(e) => tracing::warn!("{e}"),
    }
    let campaign = view.session.as_deref().and_then(|s| s.campaign());
    out.plan.wall_upgrades = wall_upgrades(sub, campaign, content, sh);
    // What upgrades and exchanges are about.
    for (s, e, item, p) in items(view, content) {
        let slot = slot_of(view, e.id);
        let upgradable = content
            .prefabs
            .upgrades
            .categories
            .iter()
            .any(|c| category_accepts(c, p));
        if !(upgradable || slot.is_some())
            || item.non_interactable
            || item.non_player_team_interactable
            || e.hidden_in_game
        {
            continue;
        }
        // A new item shows itself while it is on its way.
        let pending = slot
            .and_then(|s| s.marks.pending.as_deref())
            .and_then(|id| content.prefabs.items.get(content.prefabs.item(id)?))
            .map(|p| &**p);
        let shown = pending.filter(|p| p.upgrade_preview.is_some()).unwrap_or(p);
        let side = PREVIEW * p.upgrade_preview_scale * e.scale / w;
        let sprite = shown.upgrade_preview.as_ref().and_then(|s| sh.sprite(s));
        let turned = item.rotation.rem_euclid(360.0);
        out.plan.items.push(PlanItem {
            rect: place(s, e.rect),
            sprite: sprite.map(|i| (i, side)),
            flipped: turned > 90.0 && turned < 270.0,
            swappable: slot.is_some(),
            port: p
                .components
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case("DockingPort")),
            name: plan_name(view, content, slot, p, pending, sh),
            upgrades: item_upgrades(s, p, &item.upgrades, campaign, content, sh),
        });
        out.ids.push(e.id);
    }
    out
}

fn slot_of<'a>(view: &'a RoundView<'_>, id: EntityId) -> Option<&'a swaps::Slot> {
    let refit = &view.session.as_deref()?.services.refit;
    refit.slots.values().find(|s| s.entity == id)
}

/// The tooltip's heading (§6.4).
fn plan_name(
    view: &RoundView<'_>,
    content: &RoundContent,
    slot: Option<&swaps::Slot>,
    p: &ItemPrefab,
    pending: Option<&ItemPrefab>,
    sh: &Shared,
) -> String {
    let name = item_name(p, &sh.texts);
    let Some(slot) = slot else { return name };
    let kind = |p: &ItemPrefab| {
        p.swappable
            .as_ref()
            .map(|s| s.swap_identifier.to_ascii_lowercase())
    };
    let number = view
        .session
        .as_deref()
        .into_iter()
        .flat_map(|s| s.services.refit.slots.values())
        .filter(|s| {
            content
                .prefabs
                .items
                .get(s.prefab)
                .is_some_and(|o| kind(o) == kind(p))
        })
        .position(|s| s.id == slot.id)
        .map_or(1, |i| i + 1);
    let mut out = sh
        .texts
        .game("weaponslotwithname")
        .replace("[number]", &number.to_string())
        .replace("[weaponname]", &name);
    if let Some(p) = pending {
        out.push('\n');
        let line = sh.texts.game("upgrades.pendingitem");
        out.push_str(&line.replace("[itemname]", &item_name(p, &sh.texts)));
    }
    out
}

fn row(content: &RoundContent, module: usize, level: i32, sh: &Shared) -> Option<String> {
    let m = content.prefabs.upgrades.modules.get(module)?;
    Some(
        sh.texts
            .game("upgradeuitooltip.upgradelistelement")
            .replace("[upgradename]", &module_name(m, &sh.texts))
            .replace("[level]", &level.to_string()),
    )
}

/// The upgrades something has and gets; `takes` says which bought ones
/// are for it.
fn upgrade_rows(
    stored: &[UpgradeEntry],
    campaign: Option<&Campaign>,
    content: &RoundContent,
    takes: &dyn Fn(&UpgradeCategory, &UpgradeModule) -> bool,
    sh: &Shared,
) -> Vec<String> {
    let mut levels: Vec<(usize, i32)> = stored
        .iter()
        .filter_map(|u| match u {
            UpgradeEntry::Known(u) => Some((u.module, u.level)),
            UpgradeEntry::Unknown(_) => None,
        })
        .collect();
    let u = &content.prefabs.upgrades;
    for p in campaign.into_iter().flat_map(|c| &c.upgrades.pending) {
        let (Some(c), Some(m)) = (u.category(&p.category), u.module_index(&p.prefab)) else {
            continue;
        };
        if !u.modules.get(m).is_some_and(|m| takes(c, m)) {
            continue;
        }
        match levels.iter_mut().find(|(k, _)| *k == m) {
            Some((_, level)) => *level += p.level,
            None => levels.push((m, p.level)),
        }
    }
    levels
        .into_iter()
        .filter_map(|(m, level)| row(content, m, level, sh))
        .collect()
}

fn item_upgrades(
    sub: &Submarine,
    p: &ItemPrefab,
    stored: &[UpgradeEntry],
    campaign: Option<&Campaign>,
    content: &RoundContent,
    sh: &Shared,
) -> Vec<String> {
    let takes = |c: &UpgradeCategory, m: &UpgradeModule| {
        category_accepts(c, p)
            && item_admits(&content.prefabs.upgrades, m, p, None, Some(sub.context))
    };
    upgrade_rows(stored, campaign, content, &takes, sh)
}

fn wall_upgrades(
    sub: &Submarine,
    campaign: Option<&Campaign>,
    content: &RoundContent,
    sh: &Shared,
) -> Vec<String> {
    let stored = sub.entities.iter().find_map(|e| match &e.kind {
        EntityKind::Structure(s)
            if content
                .prefabs
                .structures
                .get(s.prefab)
                .is_some_and(|p| p.body) =>
        {
            Some(&s.upgrades[..])
        }
        _ => None,
    });
    let takes = |c: &UpgradeCategory, _: &UpgradeModule| c.wall;
    upgrade_rows(stored.unwrap_or(&[]), campaign, content, &takes, sh)
}

// ---- categories --------------------------------------------------------------------------

/// The categories with their modules (§3.1, §3.2): by name, those of no
/// use last.
fn categories(
    view: &RoundView<'_>,
    content: &RoundContent,
    plan: &[EntityId],
    have: &[TradeItem],
    sh: &mut Shared,
) -> Vec<Category> {
    let u = &content.prefabs.upgrades;
    let mut out = Vec::new();
    for (k, c) in u.categories.iter().enumerate() {
        let mut modules: Vec<Module> = u
            .modules
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                u.resolved_categories(m)
                    .any(|o| o.identifier.eq_ignore_ascii_case(&c.identifier))
            })
            .map(|(i, m)| {
                let offer = Offer {
                    category: k,
                    module: i,
                };
                module(view, content, offer, m, have, sh)
            })
            .collect();
        if modules.is_empty() && c.show_in_customize_tab {
            continue;
        }
        modules.sort_by(|a, b| a.name.cmp(&b.name));
        let accepted: Vec<EntityId> = items(view, content)
            .filter(|(_, _, _, p)| category_accepts(c, p))
            .map(|(_, e, ..)| e.id)
            .collect();
        let swaps = swaps::has_slots(view, content, c);
        let usable = swaps || modules.iter().any(|m| m.max > 0);
        out.push(Category {
            name: category_name(c, &sh.texts),
            wall: c.wall,
            enabled: c.wall || usable && (swaps || !modules.is_empty() && !accepted.is_empty()),
            useless: !c.wall && !usable,
            modules,
            items: (0..plan.len())
                .filter(|i| accepted.contains(&plan[*i]))
                .collect(),
            breadth: c.items.len(),
        });
    }
    out.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.name.cmp(&b.name)));
    out
}

fn module(
    view: &RoundView<'_>,
    content: &RoundContent,
    offer: Offer,
    m: &UpgradeModule,
    have: &[TradeItem],
    sh: &mut Shared,
) -> Module {
    let level = refit::level(view, content, offer);
    let max = refit::max_level(view, content, offer);
    let white = abyssal_ui::Color::WHITE;
    Module {
        id: offer_id(content, offer),
        icon: m.sprite.as_ref().and_then(|s| {
            let [r, g, b, a] = s.color;
            Some((sh.sprite(s)?, abyssal_ui::Color::rgba(r, g, b, a)))
        }),
        name: module_name(m, &sh.texts),
        description: sh
            .texts
            .text(&m.description_key())
            .unwrap_or_else(|| m.description.clone()),
        price: refit::price(view, content, offer),
        level,
        max,
        applies: refit::applies(view, content, offer),
        can_buy: view.campaign.rights.refit && refit::can_buy(view, content, offer, have),
        increase: m.increase_on_tooltip,
        materials: refit::costs(m, level + 1)
            .filter_map(|c| material(content, c, have, white, sh))
            .collect(),
    }
}

/// A material; `None` when no item counts for it (§3.9).
fn material(
    content: &RoundContent,
    cost: &ResourceCost,
    have: &[TradeItem],
    white: abyssal_ui::Color,
    sh: &mut Shared,
) -> Option<Material> {
    let kinds: Vec<_> = content
        .prefabs
        .items
        .iter()
        .filter(|p| refit::is_material(&content.prefabs, cost, &p.identifier))
        .map(|p| {
            let ui = &p.inventory_ui;
            let bytes = |[r, g, b, a]: [u8; 4]| abyssal_ui::Color::rgba(r, g, b, a);
            let icon = match (&ui.icon, &p.sprite) {
                (Some(s), _) => sh.sprite(s).map(|i| (i, bytes(ui.icon_color))),
                (None, Some(s)) => sh.sprite(s).map(|i| (i, bytes(p.sprite_color))),
                _ => None,
            };
            (
                item_name(p, &sh.texts),
                icon.map(|(i, c)| (i, if c.a == 0 { white } else { c })),
            )
        })
        .collect();
    let owned = have
        .iter()
        .filter(|t| refit::is_material(&content.prefabs, cost, &t.prefab))
        .count();
    (!kinds.is_empty()).then_some(Material {
        kinds,
        amount: cost.amount,
        enough: i64::from(cost.amount) <= owned as i64,
    })
}

// ---- exchanges ---------------------------------------------------------------------------

/// The slots of the categories that offer exchanges (§4.1–§4.3).
fn slots(
    view: &RoundView<'_>,
    content: &RoundContent,
    plan: &[EntityId],
    sh: &mut Shared,
) -> Vec<Slot> {
    let mut shown: Vec<(String, &UpgradeCategory)> = content
        .prefabs
        .upgrades
        .categories
        .iter()
        .filter(|c| c.show_in_customize_tab && swaps::has_slots(view, content, c))
        .map(|c| (category_name(c, &sh.texts), c))
        .collect();
    shown.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Vec::new();
    for (name, c) in shown {
        for (i, s) in swaps::slots_of(view, c).into_iter().enumerate() {
            out.extend(slot(view, content, plan, (&name, i + 1), s, sh));
        }
    }
    out
}

fn slot(
    view: &RoundView<'_>,
    content: &RoundContent,
    plan: &[EntityId],
    (category, number): (&str, usize),
    s: &swaps::Slot,
    sh: &mut Shared,
) -> Option<Slot> {
    let prefabs = &content.prefabs;
    let own = prefabs.items.get(s.prefab)?;
    let pending = s
        .marks
        .pending
        .as_deref()
        .and_then(|id| prefabs.items.get(prefabs.item(id)?));
    let now = pending.unwrap_or(own);
    let name = item_name(now, &sh.texts);
    let empty = swaps::is_hardpoint(now);
    let t = &sh.texts;
    let kind = own.swappable.as_ref().map_or("", |w| &w.swap_identifier);
    let label = t
        .game_opt(&format!("weaponslotformat.{kind}"))
        .unwrap_or_else(|| t.game("weaponslotformat"))
        .replace("[number]", &number.to_string())
        .replace("[category]", category);
    let group = swaps::group(view, content, s.id);
    let title = if group.len() > 1 {
        group_name(view, content, &group, sh)
    } else {
        name.clone()
    };
    let leads = group.first() == Some(&s.id);
    let choices = if leads {
        swaps::choices(view, content, s.id)
    } else {
        Vec::new()
    };
    let schematic = |sh: &mut Shared, p: &ItemPrefab| {
        let sprite = p.swappable.as_ref()?.schematic.as_ref()?;
        sh.sprite(sprite)
    };
    Some(Slot {
        id: s.id,
        label,
        item: if empty { String::new() } else { name.clone() },
        state: match (pending, empty) {
            (Some(_), _) => SlotState::Pending,
            (None, true) => SlotState::Empty,
            (None, false) => SlotState::Installed,
        },
        plan: plan.iter().position(|id| *id == s.entity),
        leads,
        title,
        description: description(now, &sh.texts),
        name,
        icon: now.upgrade_preview.as_ref().and_then(|i| sh.sprite(i)),
        schematic: schematic(sh, own),
        pending_schematic: pending.and_then(|p| schematic(sh, p)),
        can_uninstall: swaps::can_uninstall(view, content, s.id),
        choices: choices
            .into_iter()
            .filter_map(|item| {
                let p = prefabs.items.get(item)?;
                let has = |id: &String| id.eq_ignore_ascii_case(&p.identifier);
                Some(Choice {
                    item,
                    icon: p.upgrade_preview.as_ref().and_then(|i| sh.sprite(i)),
                    schematic: schematic(sh, p),
                    name: item_name(p, &sh.texts),
                    description: description(p, &sh.texts),
                    price: swaps::cost(view, content, s.id, item),
                    full_price: swaps::price(view, content, item)
                        .saturating_mul(group.len() as i32),
                    bought: s.marks.available.iter().any(has),
                })
            })
            .collect(),
    })
}

/// "Railgun x2, Coilgun" (§4.3 step 2).
fn group_name(view: &RoundView<'_>, content: &RoundContent, group: &[i64], sh: &Shared) -> String {
    let mut kinds: Vec<(usize, usize)> = Vec::new();
    for s in group.iter().filter_map(|id| swaps::slot(view, *id)) {
        match kinds.iter_mut().find(|(p, _)| *p == s.prefab) {
            Some((_, n)) => *n += 1,
            None => kinds.push((s.prefab, 1)),
        }
    }
    let names: Vec<String> = kinds
        .into_iter()
        .filter_map(|(p, n)| {
            let name = item_name(content.prefabs.items.get(p)?, &sh.texts);
            Some(if n > 1 {
                let amount = sh.texts.game("campaignstore.quantity");
                format!("{name} {}", amount.replace("[amount]", &n.to_string()))
            } else {
                name
            })
        })
        .collect();
    names.join(", ")
}
