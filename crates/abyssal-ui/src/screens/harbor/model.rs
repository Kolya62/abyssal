// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the management window of the player's outposts shows. Texts are
//! ready to be shown; those named "rich" have colours and icons in them.

use std::sync::Arc;

use crate::color::Color;
use crate::draw::UiImage;
use crate::hud::inventory::Icon;
use crate::screens::crew_hiring::Person;

/// The tabs, in their order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    /// The overview.
    #[default]
    Overview,
    /// Modules and devices.
    Building,
    /// Resources and goods.
    Resources,
    /// The inhabitants.
    Dwellers,
    /// Technologies.
    Research,
}

impl Tab {
    /// Every tab.
    pub const ALL: [Self; 5] = [
        Self::Overview,
        Self::Building,
        Self::Resources,
        Self::Dwellers,
        Self::Research,
    ];

    /// The key of its name.
    pub fn key(self) -> &'static str {
        match self {
            Self::Overview => "outpostbuilderui.overview",
            Self::Building => "outpostbuilderui.outpostmodules",
            Self::Resources => "outpostbuilderui.resources",
            Self::Dwellers => "outpostui.dwellers",
            Self::Research => "research",
        }
    }
}

/// A number in the top row: people, research, fuel, food.
#[derive(Debug, Clone, PartialEq)]
pub struct Meter {
    /// The style of its icon.
    pub icon: &'static str,
    /// Rich.
    pub text: String,
    /// Rich.
    pub tooltip: String,
}

/// The button that ends the building work.
#[derive(Debug, Clone, PartialEq)]
pub struct Reload {
    /// Something is ready.
    pub ready: bool,
    /// Why, or why not.
    pub tooltip: String,
}

/// A resource with a number, in the overview.
#[derive(Debug, Clone, PartialEq)]
pub struct Figure {
    /// Its icon.
    pub icon: Option<Icon>,
    /// How much there is.
    pub amount: String,
    /// What the last work shift changed; rich.
    pub change: String,
    /// Rich.
    pub tooltip: String,
}

/// Something the outpost is known for now.
#[derive(Debug, Clone, PartialEq)]
pub struct Happening {
    /// Its icon and colour.
    pub icon: Option<(Icon, Color)>,
    /// Its name.
    pub name: String,
    /// What it means.
    pub text: String,
}

/// A line of the log.
#[derive(Debug, Clone, PartialEq)]
pub struct LogLine {
    /// Rich.
    pub text: String,
    /// How long ago; rich.
    pub ago: String,
}

/// The overview.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overview {
    /// The player's outposts by name; shown when there are several.
    pub outposts: Vec<String>,
    /// The one that is shown.
    pub shown: usize,
    /// What is wrong; rich, with what it is about.
    pub alerts: Vec<(Topic, String)>,
    /// The resources.
    pub resources: Vec<Figure>,
    /// What is being built; rich.
    pub building: String,
    /// People, beds, happiness.
    pub people: Vec<Figure>,
    /// The technology being researched; rich.
    pub research: String,
    /// What the outpost is known for.
    pub happenings: Vec<Happening>,
    /// The log, the newest line first.
    pub log: Vec<LogLine>,
}

/// What an alert is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// Resources: only among all alerts.
    Resources,
    /// Also in the panel of the inhabitants.
    Dwellers,
    /// Also in the panel of the research.
    Research,
}

/// How far a technology is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// It is known.
    Finished,
    /// Something is missing for it.
    Blocked,
    /// It can be researched.
    Open,
}

/// A technology.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// Tells it apart.
    pub id: String,
    /// The column: its category.
    pub column: usize,
    /// The tier and the row in it.
    pub at: (usize, usize),
    /// Its name.
    pub name: String,
    /// What it is.
    pub text: String,
    /// What it brings; rich.
    pub brings: Vec<String>,
    /// How far it is.
    pub stage: Stage,
    /// The points go to it.
    pub active: bool,
    /// Points it has and points it takes.
    pub points: (i32, i32),
    /// What it needs, and whether that is there.
    pub needs: Vec<(String, bool)>,
    /// What it builds on, by [`Card::id`].
    pub after: Vec<String>,
}

/// A row or a column of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    /// Its name.
    pub name: String,
    /// Its colour.
    pub color: Color,
    /// The picture behind a column.
    pub picture: Option<Icon>,
    /// What a tier needs; rich.
    pub needs: String,
    /// Rows of a tier.
    pub rows: usize,
}

/// The technologies.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tree {
    /// The columns.
    pub columns: Vec<Band>,
    /// The tiers, from the top.
    pub tiers: Vec<Band>,
    /// The technologies.
    pub cards: Vec<Card>,
    /// Cards that have one line together.
    pub groups: Vec<Vec<String>>,
    /// Lines (`from->to`) that are moved, and those that go right.
    pub lines: Vec<(String, [f32; 2], bool)>,
}

/// A resource in the summary.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    /// Tells it apart.
    pub id: String,
    /// Its icon.
    pub icon: Option<Icon>,
    /// Its name.
    pub name: String,
    /// How much there is, in words and as a number.
    pub amount: String,
    /// What the last work shift changed; rich.
    pub change: String,
    /// Rich.
    pub tooltip: String,
}

/// Something a workstation or a device makes.
#[derive(Debug, Clone, PartialEq)]
pub struct Making {
    /// The item, if it is one.
    pub icon: Option<(Icon, Color)>,
    /// Rich.
    pub text: String,
    /// Rich.
    pub tooltip: String,
    /// It is not made now: there is enough.
    pub idle: bool,
    /// It is one of several.
    pub deeper: bool,
}

/// Items turned into others.
#[derive(Debug, Clone, PartialEq)]
pub struct RecipeRow {
    /// Tells it apart.
    pub hash: u32,
    /// It is used.
    pub on: bool,
    /// What goes in.
    pub input: (Option<(Icon, Color)>, String),
    /// How much of that there is.
    pub owned: String,
    /// What comes out.
    pub output: (Option<(Icon, Color)>, String),
    /// Rich.
    pub tooltip: String,
}

/// A workstation or a device that makes something.
#[derive(Debug, Clone, PartialEq)]
pub struct Works {
    /// Tells it apart.
    pub id: i32,
    /// The item it is.
    pub icon: Option<(Icon, Color)>,
    /// Its name.
    pub name: String,
    /// Who works there, for the tooltip; empty: nobody.
    pub people: Vec<String>,
    /// People can work there.
    pub station: bool,
    /// How many recipes it manages in a shift.
    pub limit: Option<String>,
    /// What it makes.
    pub makes: Vec<Making>,
    /// Its recipes.
    pub recipes: Vec<RecipeRow>,
}

/// What stands behind a resource.
#[derive(Debug, Clone, PartialEq)]
pub struct Behind {
    /// The resource, by [`Listed::id`].
    pub id: String,
    /// Workstations that make it.
    pub stations: Vec<Works>,
    /// Other devices.
    pub others: Vec<Works>,
    /// The name of the last section.
    pub history: String,
    /// What happened to it.
    pub log: Vec<LogLine>,
}

/// Items of one kind in the outpost's cabinets.
#[derive(Debug, Clone, PartialEq)]
pub struct Good {
    /// Its icon.
    pub icon: Option<(Icon, Color)>,
    /// How many.
    pub count: String,
    /// Rich.
    pub tooltip: String,
}

/// Goods that count for one resource.
#[derive(Debug, Clone, PartialEq)]
pub struct Shelf {
    /// The resource; empty: the rest.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its icon.
    pub icon: Option<Icon>,
    /// The goods by name.
    pub goods: Vec<Good>,
}

/// Resources and goods.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stores {
    /// The summary.
    pub list: Vec<Listed>,
    /// The same resources in detail.
    pub behind: Vec<Behind>,
    /// What is in the cabinets.
    pub shelves: Vec<Shelf>,
}

/// A module in the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Block {
    /// It stands there: its index.
    Placed(usize),
    /// The nth order.
    Ordered(usize),
}

/// A side of a module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// Left.
    Left,
    /// Right.
    Right,
    /// Top.
    Top,
    /// Bottom.
    Bottom,
}

impl Edge {
    /// The one across.
    pub fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        }
    }
}

/// A place in the plan: x, y, width, height in units of the outpost, y down.
pub type Place = [f32; 4];

/// A door of a module in the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Gate {
    /// The gap.
    pub gap: u16,
    /// Where it is.
    pub place: Place,
    /// The side it is on.
    pub edge: Edge,
    /// A module can be joined there.
    pub free: bool,
}

/// A picture of a module and the place it takes, from the middle of the
/// module's rooms.
#[derive(Debug, Clone, PartialEq)]
pub struct Portrait {
    /// As it is seen.
    pub plain: Arc<UiImage>,
    /// As the plan shows it.
    pub lines: Arc<UiImage>,
    /// Its place.
    pub place: Place,
}

/// A device that can be exchanged.
#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    /// The item.
    pub id: u16,
    /// Where it is.
    pub place: Place,
    /// Its picture.
    pub icon: Option<(Icon, Color)>,
    /// Its name.
    pub name: String,
    /// What can stand there; the first one is there now.
    pub choices: Vec<Swap>,
}

/// Something that can stand in the place of a device.
#[derive(Debug, Clone, PartialEq)]
pub struct Swap {
    /// The client's name for it.
    pub item: usize,
    /// Its name.
    pub name: String,
    /// Its drawing.
    pub drawing: Option<Icon>,
    /// What it costs, or why it cannot be had.
    pub price: String,
    /// It can be had.
    pub open: bool,
    /// The text of the button.
    pub button: String,
    /// It costs nothing.
    pub owned: bool,
}

/// What the panel tells about a module.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct About {
    /// Its name.
    pub name: String,
    /// Its category.
    pub category: String,
    /// What is in it: names and numbers.
    pub features: Vec<(String, String)>,
    /// What it asks for: what, how much, and whether it is there.
    pub needs: Vec<(String, String, bool)>,
    /// Materials.
    pub materials: Vec<Material>,
    /// What it is.
    pub text: String,
    /// How far its building is.
    pub progress: String,
    /// The button: its text, and why it does not work.
    pub button: Option<(String, Option<String>)>,
}

/// A material.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// Its picture.
    pub icon: Option<(Icon, Color)>,
    /// How many.
    pub count: String,
    /// The crew has them.
    pub enough: bool,
    /// Its name.
    pub name: String,
}

/// A module of the plan.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// What it is.
    pub what: Block,
    /// Around its rooms.
    pub place: Place,
    /// Its doors.
    pub gates: Vec<Gate>,
    /// The hallway to it.
    pub hallway: Option<Place>,
    /// It is going to be taken down.
    pub leaves: bool,
    /// It can be moved.
    pub moves: bool,
    /// Its picture, when it is ready.
    pub portrait: Option<Portrait>,
    /// Devices that can be exchanged.
    pub devices: Vec<Device>,
    /// What the panel tells.
    pub about: About,
}

/// A module for sale.
#[derive(Debug, Clone, PartialEq)]
pub struct Sale {
    /// Tells it apart.
    pub id: String,
    /// It is a secret still: only "???" is shown.
    pub secret: bool,
    /// How long it takes to build.
    pub steps: String,
    /// What it costs, and whether the crew has as much.
    pub price: (String, bool),
    /// The technology it needs that nobody knows.
    pub research: Option<String>,
    /// It can be bought.
    pub open: bool,
    /// There are as many as can be: not a bad thing.
    pub full: bool,
    /// Why not, or its name.
    pub tooltip: String,
    /// The size of its rooms.
    pub size: [f32; 2],
    /// Its openings: the middle from the middle of its rooms, the size, the
    /// side.
    pub openings: Vec<([f32; 2], [f32; 2], Edge)>,
    /// Its picture, when it is ready.
    pub portrait: Option<Portrait>,
    /// What the panel tells.
    pub about: About,
}

/// Modules of one category.
#[derive(Debug, Clone, PartialEq)]
pub struct Kind {
    /// Tells it apart.
    pub id: String,
    /// Its name.
    pub name: String,
    /// How many there are, and how many there can be.
    pub count: Option<(usize, i32)>,
    /// Some technology for it is known.
    pub known: bool,
    /// Its modules.
    pub sales: Vec<Sale>,
}

/// The plan of the outpost and what can be bought for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Yard {
    /// The modules that stand there, then the ordered ones.
    pub drawn: Vec<Drawn>,
    /// What is for sale.
    pub kinds: Vec<Kind>,
    /// The catalogs of furniture and devices.
    pub catalogs: Vec<Book>,
}

/// A catalog that can be taken into the hands.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Book {
    /// Its name.
    pub name: String,
    /// What it is, or why it cannot be had.
    pub tooltip: String,
    /// The style of its button; empty: a button with text.
    pub style: String,
    /// It can be had.
    pub open: bool,
}

/// Somebody who lives in the outpost.
#[derive(Debug, Clone, PartialEq)]
pub struct Resident {
    /// The character.
    pub id: u16,
    /// Who they are.
    pub person: Person,
    /// Where they work: its number, name and colour.
    pub station: Option<(i32, String, Color)>,
    /// Why they cannot work now.
    pub off_work: Option<String>,
}

/// Somebody of the crew.
#[derive(Debug, Clone, PartialEq)]
pub struct Mate {
    /// Their place in the crew's records.
    pub record: usize,
    /// Who they are.
    pub person: Person,
    /// They cannot leave the crew: the player, or the last one.
    pub stays: bool,
}

/// The skill a workstation asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    /// Its name, as [`Person::skills`] has it.
    pub name: String,
    /// Its picture.
    pub icon: Option<(Icon, Color)>,
    /// What it is.
    pub tooltip: String,
}

/// A workstation.
#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    /// Its number.
    pub id: i32,
    /// Its name.
    pub name: String,
    /// Its colour.
    pub color: Color,
    /// Who works there.
    pub workers: Vec<u16>,
    /// How many can.
    pub places: i32,
    /// Where it is.
    pub place: Place,
    /// The skill it asks for.
    pub skill: Option<Want>,
}

/// The people.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Household {
    /// Who lives there.
    pub residents: Vec<Resident>,
    /// The crew.
    pub crew: Vec<Mate>,
    /// How many there are, and how many there can be.
    pub crew_size: (usize, usize),
    /// The workstations.
    pub posts: Vec<Post>,
    /// The rooms of the outpost.
    pub rooms: Vec<Place>,
}

/// Answers what the plan cannot know: where there is room.
pub trait Planner {
    /// Where a module for sale would stand at a gap; why it cannot.
    fn place(
        &self,
        sale: &str,
        gap: u16,
        opening: usize,
        hallway: f32,
    ) -> Option<(Place, Result<(), String>)>;

    /// Where a module and what hangs on it would stand when it is dragged by
    /// so much, how far it goes, and whether it can stay there.
    fn drag(&self, what: Block, by: [f32; 2]) -> (Vec<(Block, Place)>, [f32; 2], bool);
}

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HarborModel {
    /// Grows with every change: the window is built again.
    pub revision: u64,
    /// The outpost's name, or the window's when the player is at none of
    /// their own.
    pub title: String,
    /// The player is at an outpost of their own.
    pub at_home: bool,
    /// The numbers in the top row, from the right.
    pub meters: Vec<Meter>,
    /// The crew's money, and rich what waits to be collected.
    pub money: Option<(i32, Option<String>)>,
    /// Why a tab cannot be opened, by [`Tab`]; `None`: it can.
    pub locks: [Option<String>; 5],
    /// Nothing is being researched although points come in.
    pub research_idle: Option<String>,
    /// The button at the bottom; only at home.
    pub reload: Option<Reload>,
    /// Work shifts of this round and seconds until the next.
    pub shifts: (i32, i32),
    /// The overview.
    pub overview: Overview,
    /// The technologies.
    pub tree: Tree,
    /// Resources and goods.
    pub stores: Stores,
    /// The plan.
    pub yard: Yard,
    /// The people.
    pub household: Household,
}

/// What the player wants.
#[derive(Debug, Clone, PartialEq)]
pub enum HarborAction {
    /// The window was closed.
    Closed,
    /// Another outpost is to be shown in the overview.
    Show(usize),
    /// The outpost gets this name.
    Rename(String),
    /// The points go to this technology.
    Research(String),
    /// Nothing is researched.
    StopResearch,
    /// A recipe of a workstation is used, or not any more.
    Recipe {
        /// The workstation.
        station: i32,
        /// The recipe.
        hash: u32,
        /// It is used.
        on: bool,
    },
    /// A module is bought for a gap.
    Build {
        /// The module, by [`Sale::id`].
        sale: String,
        /// The gap it joins.
        gap: u16,
        /// Its opening.
        opening: usize,
        /// The length of the hallway; below 0 to the left or down.
        hallway: f32,
    },
    /// A module is moved, y down.
    Move(Block, [f32; 2]),
    /// An order is given up; a module is to go, or to stay after all.
    TakeBack(Block),
    /// Somebody gets another workstation, or none.
    Assign {
        /// Who.
        who: u16,
        /// The workstation.
        station: Option<i32>,
    },
    /// A catalog is taken into the hands.
    Catalog(usize),
    /// An inhabitant joins the crew.
    ToCrew(u16),
    /// A crew member, by record, stays in the outpost.
    ToOutpost(usize),
    /// A device becomes another.
    Exchange {
        /// The device.
        device: u16,
        /// What it becomes, by [`Swap::item`].
        item: usize,
    },
    /// The work is to be ended: the outpost is saved and loaded again.
    Reload,
}
