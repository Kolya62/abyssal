// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the upgrade window shows and asks for.

use crate::color::Color;
use crate::hud::inventory::Icon;
use crate::screens::service_window::Funds;

/// The three parts of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tab {
    /// Upgrade modules.
    #[default]
    Upgrades,
    /// Exchanged items.
    Customize,
    /// Repairs.
    Maintenance,
}

/// A material of an upgrade.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Material {
    /// The items that count for it: name, icon, colour. Several take turns.
    pub kinds: Vec<(String, Option<(Icon, Color)>)>,
    /// How many are needed.
    pub amount: i32,
    /// The crew has them.
    pub enough: bool,
}

/// An upgrade module in a category.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Module {
    /// The client's name for it.
    pub id: usize,
    /// Icon.
    pub icon: Option<(Icon, Color)>,
    /// Name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Price of the next level.
    pub price: i32,
    /// Shown level.
    pub level: i32,
    /// Highest level on this submarine (0: the module is not shown).
    pub max: i32,
    /// Something on the submarine takes it.
    pub applies: bool,
    /// The next level can be bought now.
    pub can_buy: bool,
    /// `increaseontooltip`: per cent per level.
    pub increase: f32,
    /// Materials of the next level.
    pub materials: Vec<Material>,
}

impl Module {
    /// Nothing more to buy.
    pub fn is_full(&self) -> bool {
        self.level >= self.max
    }
}

/// A category of upgrades.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Category {
    /// Name.
    pub name: String,
    /// It is about the walls.
    pub wall: bool,
    /// It does something on this submarine.
    pub enabled: bool,
    /// None of its modules can be used at all (tooltip).
    pub useless: bool,
    /// Its modules.
    pub modules: Vec<Module>,
    /// Items on the plan it takes (indices into [`Plan::items`]).
    pub items: Vec<usize>,
    /// How many item kinds it names: the narrower one is chosen for an
    /// item on the plan.
    pub breadth: usize,
}

/// Something a slot can become.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    /// The client's name for it.
    pub item: usize,
    /// Preview.
    pub icon: Option<Icon>,
    /// Schematic.
    pub schematic: Option<Icon>,
    /// Name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Price for the whole group; 0 when it is paid.
    pub price: i32,
    /// The price asked about, paid or not.
    pub full_price: i32,
    /// Paid before.
    pub bought: bool,
}

/// How a slot's item is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlotState {
    /// An item is installed.
    #[default]
    Installed,
    /// Nothing is.
    Empty,
    /// An exchange waits for the next journey.
    Pending,
}

/// An item that can be exchanged.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slot {
    /// The client's name for it.
    pub id: i64,
    /// "Turret 2".
    pub label: String,
    /// What is there or on its way.
    pub item: String,
    /// How it is written.
    pub state: SlotState,
    /// The item on the plan.
    pub plan: Option<usize>,
    /// It speaks for its group: others show nothing.
    pub leads: bool,
    /// What is there or on its way, with its amount.
    pub title: String,
    /// Its description.
    pub description: String,
    /// Its name alone.
    pub name: String,
    /// Preview.
    pub icon: Option<Icon>,
    /// Schematic of the installed item.
    pub schematic: Option<Icon>,
    /// Schematic of the pending one.
    pub pending_schematic: Option<Icon>,
    /// It can be taken out or called off.
    pub can_uninstall: bool,
    /// What it can become.
    pub choices: Vec<Choice>,
}

/// One of the repairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Repair {
    /// Every wall.
    Hull,
    /// Every device.
    Items,
    /// Shuttles left behind.
    Shuttles,
}

/// A repair on offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairOffer {
    /// Which.
    pub what: Repair,
    /// Price.
    pub price: i32,
    /// There is something to do and it is not paid yet.
    pub needed: bool,
}

/// An item on the plan. Places are shares of the plan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanItem {
    /// Its rectangle.
    pub rect: [f32; 4],
    /// Preview sprite and its side as a share of the plan's width.
    pub sprite: Option<(Icon, f32)>,
    /// The sprite is upside down.
    pub flipped: bool,
    /// It can be exchanged.
    pub swappable: bool,
    /// It is a docking port: repairs leave it out.
    pub port: bool,
    /// Tooltip: name, further lines.
    pub name: String,
    /// Upgrades it has or gets.
    pub upgrades: Vec<String>,
}

/// The submarine from the side. Places are shares of its size.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Size of the submarine (its shape on the screen).
    pub size: [f32; 2],
    /// Rooms standing alone.
    pub rooms: Vec<[f32; 4]>,
    /// Rooms that belong together.
    pub groups: Vec<Vec<[f32; 4]>>,
    /// Edges of the hull.
    pub edges: Vec<([f32; 2], [f32; 2])>,
    /// Items upgrades or exchanges are about.
    pub items: Vec<PlanItem>,
    /// Upgrades of the walls (tooltip).
    pub wall_upgrades: Vec<String>,
}

/// The submarine's name, class and tier in the corner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubLabel {
    /// Name.
    pub name: String,
    /// Class.
    pub class: String,
    /// Class tooltip.
    pub class_tip: String,
    /// Tier.
    pub tier: String,
    /// Tier tooltip.
    pub tier_tip: String,
    /// Description.
    pub description: String,
}

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RefitModel {
    /// Changes when anything below does.
    pub revision: u64,
    /// The campaign's money.
    pub balance: i32,
    /// Whose money that is.
    pub funds: Funds,
    /// The player may only look on (permission).
    pub refused: bool,
    /// The submarine.
    pub sub: SubLabel,
    /// The plan.
    pub plan: Plan,
    /// Categories: the usable ones first.
    pub categories: Vec<Category>,
    /// Exchangeable items.
    pub slots: Vec<Slot>,
    /// Repairs.
    pub repairs: Vec<RepairOffer>,
}

/// What the client must do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefitAction {
    /// Buy the next level of a module.
    Buy(usize),
    /// Exchange a slot's item for another.
    Swap(i64, usize),
    /// Call an exchange off, or take the item out.
    Uninstall(i64),
    /// Pay for a repair.
    Repair(Repair),
    /// The window closed itself.
    Closed,
}
