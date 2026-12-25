// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the machine interfaces show, filled by the client from the
//! simulation every frame, and the actions they return.

use std::sync::Arc;

use super::frame::{GuiFrameDef, HudProps};
use crate::color::Color;
use crate::draw::UiImage;
use crate::hud::inventory::{Icon, InvKey, ItemId};
use crate::rect::Rect;

/// Game texts of the shared frame machinery (§2.2).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameTexts {
    /// `item.resetuiposition`.
    pub reset_position: String,
    /// `item.lockuiposition`.
    pub lock_position: String,
    /// `item.unlockuiposition`.
    pub unlock_position: String,
}

/// The selected item's active interfaces.
#[derive(Debug, Clone)]
pub struct MachineModel {
    /// The selected item.
    pub item: ItemId,
    /// Its display name (titles).
    pub title: String,
    /// Active interfaces in active order (`HudLayer` descending).
    pub panels: Vec<PanelModel>,
    /// The item HUD area (clamp area of the layout, §1).
    pub hud_area: Rect,
    /// Disallowed areas (crew list, chat box; §2.4 step 2).
    pub disallowed: Vec<Rect>,
    /// Active language identifier (punctuation rule, §1).
    pub language: String,
    /// Frame machinery texts.
    pub texts: FrameTexts,
    /// The "item in use" warning text (§2.5) when another character has
    /// the item selected.
    pub in_use: Option<String>,
}

/// One active interface.
#[derive(Debug, Clone)]
pub struct PanelModel {
    /// Index of the component among the item's components.
    pub component: usize,
    /// Its `<GuiFrame>`.
    pub frame: GuiFrameDef,
    /// Its HUD properties.
    pub props: HudProps,
    /// What it shows.
    pub kind: PanelKind,
}

/// The interface contents of a component.
#[derive(Debug, Clone)]
pub enum PanelKind {
    /// `Reactor` (§5).
    Reactor(Box<ReactorModel>),
    /// `Fabricator` (`fabricators.md` §8).
    Fabricator(Box<FabricatorModel>),
    /// `Deconstructor` (`fabricators.md` §9).
    Deconstructor(Box<DeconstructorModel>),
    /// `Pump` (§3).
    Pump(PumpModel),
    /// `Engine` (§4).
    Engine(EngineModel),
    /// `PowerTransfer` / `RelayComponent` (§10).
    Transfer(TransferModel),
    /// `PowerContainer` (§9).
    Battery(BatteryModel),
    /// `Terminal` (§13).
    Terminal(Box<TerminalModel>),
    /// `CustomInterface` (§12).
    Custom(Box<CustomModel>),
    /// `MiniMap` (`status-monitor.md`).
    Monitor(Box<MonitorModel>),
    /// `Steering` (§6).
    Steering(Box<SteeringModel>),
    /// `Sonar` (§7, §8).
    Sonar(Box<SonarModel>),
    /// `ConnectionPanel` (`wiring.md` §5).
    ConnectionPanel(Box<super::connection_panel::ConnectionPanelModel>),
    /// `CircuitBox` (`circuit-box.md` §8).
    CircuitBox(Box<super::circuit_box::CircuitBoxModel>),
    /// `Repairable` (`repair.md` §8).
    Repair(Box<super::repair::RepairModel>),
    /// `Planter` (`growables.md` §15).
    Planter(Box<super::planter::PlanterModel>),
    /// `TurretControlPanel` (`home-harbor/08-devices.md` §5).
    GunPanel(Box<super::gun_panel::GunPanelModel>),
    /// `LaunchButton` (§6).
    Launch(Box<super::gun_panel::LaunchModel>),
    /// `SingularityReactor` (`home-harbor/10-singularity.md`).
    Singularity(Box<super::singularity::SingularityModel>),
    /// `ItemCatalog` (`home-harbor/11-catalogs.md`).
    Catalog(Box<super::catalog::CatalogModel>),
}

impl PanelKind {
    /// The component element name the interface belongs to (for
    /// `LinkUIToComponent`).
    pub fn element_name(&self) -> &'static str {
        match self {
            Self::Reactor(_) => "Reactor",
            Self::Fabricator(_) => "Fabricator",
            Self::Deconstructor(_) => "Deconstructor",
            Self::Pump(_) => "Pump",
            Self::Engine(_) => "Engine",
            Self::Transfer(_) => "PowerTransfer",
            Self::Battery(_) => "PowerContainer",
            Self::Terminal(_) => "Terminal",
            Self::Custom(_) => "CustomInterface",
            Self::Monitor(_) => "MiniMap",
            Self::Steering(_) => "Steering",
            Self::Sonar(_) => "Sonar",
            Self::ConnectionPanel(_) => "ConnectionPanel",
            Self::CircuitBox(_) => "CircuitBox",
            Self::Repair(_) => "Repairable",
            Self::Planter(_) => "Planter",
            Self::GunPanel(_) => "TurretControlPanel",
            Self::Launch(_) => "LaunchButton",
            Self::Singularity(_) => "SingularityReactor",
            Self::Catalog(_) => "ItemCatalog",
        }
    }

    /// A small tag identifying the variant (rebuild key).
    pub fn tag(&self) -> u8 {
        match self {
            Self::Reactor(_) => 1,
            Self::Fabricator(_) => 2,
            Self::Deconstructor(_) => 3,
            Self::Pump(_) => 4,
            Self::Engine(_) => 5,
            Self::Transfer(_) => 6,
            Self::Battery(_) => 7,
            Self::Terminal(_) => 8,
            Self::Custom(_) => 9,
            Self::Monitor(_) => 10,
            Self::Steering(_) => 11,
            Self::Sonar(_) => 12,
            Self::ConnectionPanel(_) => 13,
            Self::CircuitBox(_) => 14,
            Self::Repair(_) => 15,
            Self::Planter(_) => 16,
            Self::GunPanel(_) => 17,
            Self::Launch(_) => 18,
            Self::Singularity(_) => 19,
            Self::Catalog(_) => 20,
        }
    }
}

/// A sprite of the item XML (meters, bars) with its texture size.
pub type PanelSprite = Option<Icon>;

/// The reactor's own sprites (§5.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReactorSprites {
    /// `FissionRateMeter`.
    pub fission_meter: PanelSprite,
    /// `TurbineOutputMeter`.
    pub turbine_meter: PanelSprite,
    /// `MeterPointer`.
    pub pointer: PanelSprite,
    /// `SectorSprite`.
    pub sector: PanelSprite,
    /// `TempMeterFrame`.
    pub temp_frame: PanelSprite,
    /// `TempMeterBar`.
    pub temp_bar: PanelSprite,
    /// `TempRangeIndicator`.
    pub temp_range: PanelSprite,
    /// `GraphLine`.
    pub graph_line: PanelSprite,
}

/// A reactor's state for its interface (§5.3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReactorModel {
    /// Temperature 0…100.
    pub temperature: f32,
    /// Fission rate 0…100.
    pub fission_rate: f32,
    /// Turbine output 0…100.
    pub turbine_output: f32,
    /// Target fission rate.
    pub target_fission: f32,
    /// Target turbine output.
    pub target_turbine: f32,
    /// Output (kW, −current consumption).
    pub output: f32,
    /// Grid load share (kW).
    pub load: f32,
    /// `PowerOn`.
    pub power_on: bool,
    /// `AutoTemp`.
    pub auto_temp: bool,
    /// Optimal fission range.
    pub optimal_fission: [f32; 2],
    /// Allowed fission range.
    pub allowed_fission: [f32; 2],
    /// Optimal turbine range.
    pub optimal_turbine: [f32; 2],
    /// Allowed turbine range.
    pub allowed_turbine: [f32; 2],
    /// Optimal temperature range.
    pub optimal_temperature: [f32; 2],
    /// Allowed temperature range.
    pub allowed_temperature: [f32; 2],
    /// Available fuel captured at the start of the update.
    pub previous_fuel: f32,
    /// Meltdown timer (s).
    pub meltdown_timer: f32,
    /// Meltdown delay (s).
    pub meltdown_delay: f32,
    /// Item condition (meltdown light).
    pub condition: f32,
    /// The fuel container (drawn in the fuel window).
    pub fuel_inventory: Option<InvKey>,
    /// Sprites.
    pub sprites: ReactorSprites,
}

/// A reactor control change (§5.3, `reactor.md` §6–§7.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReactorAction {
    /// Fission target := value (0…100); the user becomes the last user.
    SetFission(f32),
    /// Turbine target := value (0…100).
    SetTurbine(f32),
    /// Power button.
    TogglePower,
    /// Auto-temp switch.
    ToggleAutoTemp,
    /// Temperature boost up (true) or down.
    Boost(bool),
    /// Containment target := value (0…100).
    SetContainment(f32),
    /// Amplitude of the containment field := value (0…1).
    SetAmplitude(f32),
    /// Offset of the containment field := value (−1…1).
    SetOffset(f32),
    /// The HUD update sets the reactor active.
    KeepActive,
}

/// Fabrication state (`fabricators.md` §3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FabState {
    /// Idle.
    #[default]
    Stopped,
    /// Fabricating.
    Active,
    /// Paused for low voltage.
    Paused,
}

/// One ingredient requirement of a recipe as the interface shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct RequirementView {
    /// Candidate prefabs: identifier, name, icon, icon colour.
    pub candidates: Vec<(String, String, Option<Icon>, Color)>,
    /// Index of the `defaultitem` among the candidates.
    pub default_index: Option<usize>,
    /// Amount.
    pub amount: u32,
    /// `mincondition`.
    pub min_condition: f32,
    /// `maxcondition`.
    pub max_condition: f32,
    /// `usecondition`.
    pub use_condition: bool,
    /// Identifier requirement (else a tag requirement).
    pub identifier: Option<String>,
    /// Tag requirement.
    pub tag: Option<String>,
    /// Tooltip text (already built: header override or candidate names).
    pub tooltip: String,
}

/// One recipe of a fabricator (static part, `fabricators.md` §8.3).
#[derive(Debug, Clone, PartialEq)]
pub struct RecipeView {
    /// Recipe hash.
    pub hash: u32,
    /// Row text (display name, with the amount format when > 1).
    pub label: String,
    /// Display name (sorting, filtering).
    pub name: String,
    /// Target description (tooltip).
    pub description: String,
    /// Target identifier.
    pub target: String,
    /// Target icon and colour.
    pub icon: Option<Icon>,
    /// Icon colour.
    pub icon_color: Color,
    /// Category flags of the target (bit i = category i of
    /// [`CATEGORY_NAMES`]).
    pub categories: u32,
    /// `requiresrecipe`.
    pub requires_recipe: bool,
    /// `hideifnorecipe`.
    pub hide_if_no_recipe: bool,
    /// `hidefornontraitors`.
    pub hide_for_non_traitors: bool,
    /// Required skills: (display name, scaled level).
    pub skills: Vec<(String, i32)>,
    /// Sum of the required levels (Skill requirement sort).
    pub skill_sum: f32,
    /// Default price of the target (Price sort).
    pub price: i32,
    /// `requiredmoney`.
    pub money: i32,
    /// Base `requiredtime`.
    pub base_time: f32,
    /// Ingredients.
    pub requirements: Vec<RequirementView>,
    /// Amount slider maximum (§8.6).
    pub max_amount: i32,
    /// `amount` of the recipe.
    pub amount: i32,
}

/// The fabricator category names in enum order (`fabricators.md` §8.2).
pub const CATEGORY_NAMES: [&str; 15] = [
    "Structure",
    "Decorative",
    "Machine",
    "Medical",
    "Weapon",
    "Diving",
    "Equipment",
    "Fuel",
    "Electrical",
    "Material",
    "Alien",
    "Wrecked",
    "ItemAssembly",
    "Legacy",
    "Misc",
];

/// Per-recipe state for the viewing character.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RecipeState {
    /// §3.7 passes for the viewer.
    pub can: bool,
    /// Degree of success `d` for the viewer (§3.8).
    pub degree: f32,
    /// Required time for the viewer (§3.8).
    pub time: f32,
    /// The viewer (or the crew) has the recipe unlocked.
    pub unlocked: bool,
    /// Limit ≤ 0.
    pub sold_out: bool,
}

/// A fabricator for its interface.
#[derive(Debug, Clone, PartialEq)]
pub struct FabricatorModel {
    /// Recipes in table order (built once per opening).
    pub recipes: Arc<Vec<RecipeView>>,
    /// Viewer state per recipe (same order).
    pub states: Vec<RecipeState>,
    /// `showsortbydropdown`.
    pub show_sort: bool,
    /// `showavailableonlytickbox`.
    pub show_available_only: bool,
    /// `showcategorybuttons`.
    pub show_categories: bool,
    /// Text of the create button (`createbuttontext`).
    pub create_text: String,
    /// Text of sold-out rows.
    pub limit_text: String,
    /// State.
    pub state: FabState,
    /// The recipe being fabricated.
    pub running: Option<u32>,
    /// Progress 0…1.
    pub progress: f32,
    /// Time until ready (s).
    pub remaining: f32,
    /// Amount still to fabricate.
    pub amount_remaining: i32,
    /// Input container.
    pub input: Option<InvKey>,
    /// Input capacity.
    pub input_capacity: usize,
    /// Output container.
    pub output: Option<InvKey>,
    /// The output inventory holds items.
    pub output_has_items: bool,
    /// Identifiers of the items in the input, slot by slot (first item).
    pub input_items: Vec<Option<String>>,
    /// Tags of those items.
    pub input_tags: Vec<Vec<String>>,
    /// Number of items in each input slot.
    pub input_counts: Vec<u32>,
    /// Can the output probably take the target of each recipe (§3.9 step
    /// 1); by recipe index.
    pub output_fits: Vec<bool>,
    /// Identifiers of available ingredient groups (input highlights).
    pub available: Vec<String>,
    /// The viewer is a traitor.
    pub traitor: bool,
    /// Has the viewer changed (rebuild the panel).
    pub viewer: Option<ItemId>,
}

/// One output entry of the deconstructor preview (`fabricators.md` §9.3).
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewEntry {
    /// Output identifier ("?" for random outputs).
    pub identifier: String,
    /// Count.
    pub amount: i32,
    /// Icon.
    pub icon: Option<Icon>,
    /// Icon colour.
    pub color: Color,
    /// Tooltip (name and description).
    pub tooltip: String,
}

/// A deconstructor for its interface.
#[derive(Debug, Clone, PartialEq)]
pub struct DeconstructorModel {
    /// Active.
    pub active: bool,
    /// Progress 0…1.
    pub progress: f32,
    /// Has power (no-power warning).
    pub powered: bool,
    /// Input container.
    pub input: Option<InvKey>,
    /// Output container.
    pub output: Option<InvKey>,
    /// The input is empty.
    pub input_empty: bool,
    /// Simultaneous (research station) mode.
    pub simultaneous: bool,
    /// Index of the first input slot holding a non-deconstructable item.
    pub non_deconstructable_slot: Option<usize>,
    /// Occupied input slots.
    pub occupied: Vec<bool>,
    /// Button text when idle (`activatebuttontext` or an output's).
    pub button_text: String,
    /// The button is enabled when idle.
    pub button_enabled: bool,
    /// Info text.
    pub info_text: String,
    /// `infoareawidth`.
    pub info_area_width: f32,
    /// `showoutput`.
    pub show_output: bool,
    /// Output preview.
    pub preview: Vec<PreviewEntry>,
}

/// A pump for its interface (§3).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PumpModel {
    /// Flow percentage −100…100.
    pub flow: f32,
    /// Active.
    pub active: bool,
    /// Has power and is not disabled.
    pub powered: bool,
    /// Auto-controlled (a lock timer runs).
    pub auto_controlled: bool,
    /// Power button lock timer > 0.
    pub active_locked: bool,
    /// Speed slider lock timer > 0.
    pub speed_locked: bool,
}

/// An engine for its interface (§4).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EngineModel {
    /// Target force.
    pub target_force: f32,
    /// Minimum thrust (−100 or 0).
    pub min_thrust: f32,
    /// Has power and is active.
    pub powered: bool,
    /// Control lock timer > 0.
    pub locked: bool,
}

/// A junction box or relay for its interface (§10).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransferModel {
    /// Active.
    pub active: bool,
    /// Voltage of the first power connection's grid.
    pub voltage: f32,
    /// Power value shown.
    pub power: f32,
    /// Load value shown.
    pub load: f32,
}

/// A battery or supercapacitor for its interface (§9).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BatteryModel {
    /// Current consumption (kW).
    pub consumption: f32,
    /// Recharge speed.
    pub recharge_speed: f32,
    /// Max recharge speed.
    pub max_recharge_speed: f32,
    /// Charge (kW min).
    pub charge: f32,
    /// Effective capacity.
    pub capacity: f32,
    /// Recharge warning levels (low, high), 0 = none.
    pub warning: [f32; 2],
}

/// A terminal for its interface (§13).
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalModel {
    /// History lines (text already localized) with their colours.
    pub lines: Vec<(String, Color)>,
    /// `Readonly`.
    pub readonly: bool,
    /// `UseMonospaceFont`.
    pub monospace: bool,
    /// `TextColor`.
    pub text_color: Color,
    /// `LineStartSymbol`.
    pub line_start: String,
    /// `marginmultiplier`.
    pub margin_multiplier: f32,
    /// `AutoScrollToBottom`.
    pub auto_scroll: bool,
}

/// Kinds of custom interface elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomElementKind {
    /// Button.
    Button,
    /// Tick box.
    TickBox,
    /// Text box or number input.
    Text,
}

/// One custom interface element.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomElement {
    /// Kind.
    pub kind: CustomElementKind,
    /// Label (text key or literal).
    pub label: String,
    /// Shown (wired, has effects or a property).
    pub visible: bool,
    /// Tick box state.
    pub state: bool,
    /// Current signal (text inputs).
    pub signal: String,
}

/// A custom interface for its interface (§12).
#[derive(Debug, Clone, PartialEq)]
pub struct CustomModel {
    /// Elements in order.
    pub elements: Vec<CustomElement>,
    /// Interactable.
    pub enabled: bool,
}

/// One hull of a status monitor (`status-monitor.md` §9.1).
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorHull {
    /// Sub-local rectangle: x, top y, width, height (y up).
    pub rect: [f32; 4],
    /// Display name (header of the tooltip).
    pub name: String,
    /// Wet room.
    pub wet: bool,
    /// Oxygen shown.
    pub oxygen: Option<f32>,
    /// Water shown.
    pub water: Option<f32>,
    /// The hull's own water for the fill.
    pub fill_water: Option<f32>,
    /// Breach sum.
    pub breach: f32,
    /// Linked hulls (indices), the hull included; empty when unlinked.
    pub linked: Vec<usize>,
    /// Distorted record.
    pub distorted: bool,
}

/// A door point of interest.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorDoor {
    /// Sub-local rectangle.
    pub rect: [f32; 4],
    /// Item name.
    pub name: String,
}

/// A breach to the outside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorGap {
    /// Sub-local rectangle.
    pub rect: [f32; 4],
    /// Open amount.
    pub open: f32,
}

/// A device of the electrical view.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorDevice {
    /// Sub-local rectangle.
    pub rect: [f32; 4],
    /// Prefab name.
    pub name: String,
    /// `UpgradePreviewSprite`.
    pub icon: Option<Icon>,
    /// Durability percentage.
    pub durability: i32,
    /// Battery charge percentage.
    pub battery: Option<i32>,
    /// Junction box grid power and load.
    pub junction: Option<(i32, i32)>,
}

/// One entry of the item finder's suggestion list.
#[derive(Debug, Clone, PartialEq)]
pub struct FinderEntry {
    /// Prefab key ("displayed as the same item" groups share it).
    pub key: String,
    /// Display name.
    pub name: String,
    /// Some item of it is visible to the finder.
    pub present: bool,
}

/// The baked blueprint image of a status monitor: the image is the
/// container size it was baked for plus a margin on every side.
#[derive(Debug, Clone, PartialEq)]
pub struct Blueprint {
    /// The filtered image (straight alpha; tint alpha applied when drawn).
    pub image: Arc<UiImage>,
    /// The hull status container size it was baked for.
    pub container: [f32; 2],
}

/// A status monitor for its interface (`status-monitor.md`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MonitorModel {
    /// Has power.
    pub powered: bool,
    /// In a sub and allowed (§4.1).
    pub in_sub: bool,
    /// Modes enabled (hull status, electrical, item finder).
    pub enable: [bool; 3],
    /// `ShowHullIntegrity`.
    pub show_hull_integrity: bool,
    /// Sub borders: x, top, w, h.
    pub borders: [f32; 4],
    /// Hulls.
    pub hulls: Vec<MonitorHull>,
    /// Outer breaches.
    pub gaps: Vec<MonitorGap>,
    /// Doors.
    pub doors: Vec<MonitorDoor>,
    /// Devices.
    pub devices: Vec<MonitorDevice>,
    /// "You are here": hull index and sub-local position.
    pub you_are_here: Option<(usize, [f32; 2])>,
    /// Suggestion entries (built once).
    pub suggestions: Arc<Vec<FinderEntry>>,
    /// Items visible to the finder: prefab key and position in the hull
    /// status container's unscaled frame (container fractions × size are
    /// applied by the interface — here: sub-local centre).
    pub finder_items: Vec<(String, [f32; 2])>,
    /// The baked blueprint (`status-monitor.md` §7).
    pub blueprint: Option<Blueprint>,
    /// The item finder's blip sprite (`pingCircle.png`, origin centre).
    pub ping: Option<Icon>,
}

/// The steering component for its interface (§6.3–§6.6).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SteeringModel {
    /// Has power.
    pub powered: bool,
    /// `DisableControls`, written by effects (tutorials): the switches are
    /// off.
    pub disabled: bool,
    /// `AutoPilot`.
    pub autopilot: bool,
    /// `MaintainPos`.
    pub maintain_pos: bool,
    /// `LevelStartSelected`, `LevelEndSelected`.
    pub level_selected: [bool; 2],
    /// Start and end location names (none without a location: an empty
    /// start label, no end box).
    pub level_names: [Option<String>; 2],
    /// An outpost level: the end box has no text.
    pub outpost_level: bool,
    /// Descent velocity (km/h), velocity (km/h), depth (m) of the status box.
    pub status: [f32; 3],
    /// Docking mode (§6.4; never without docking targets).
    pub docking_mode: bool,
    /// A port reachable from `toggle_docking` is docked: the docking box
    /// shows the undock button (§6.4).
    pub docking_undock: bool,
    /// The sonar's zoom (nudge distance, §6.5; 0 = 1).
    pub zoom: f32,
}

/// An end of the level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelEnd {
    /// The level start.
    Start,
    /// The level end.
    End,
}

/// The autopilot destinations of the radio boxes (§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteeringDestination {
    /// Maintain position.
    Maintain,
    /// A level end.
    Level(LevelEnd),
}

/// Steering graphics drawn inside the sonar view (§6.6).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SteeringView {
    /// Has power.
    pub powered: bool,
    /// Autopilot.
    pub autopilot: bool,
    /// The position to maintain, unless a level destination is selected.
    pub maintain: Option<[f32; 2]>,
    /// The selected level destination and its location name (the outer
    /// `None`: maintain position; the inner: the location is unknown).
    pub destination: Option<(LevelEnd, Option<String>)>,
    /// The autopilot steers towards an ice spire
    /// (`sonar-level-content.md` §9).
    pub ice_spire: bool,
    /// Steering input S.
    pub input: [f32; 2],
    /// Target velocity V.
    pub target_velocity: [f32; 2],
    /// The controlled sub's world position.
    pub sub_position: [f32; 2],
    /// The pressure warning's inputs (`sonar-level-content.md` §9): `Some`
    /// when a level is loaded and the sub is deeper than both the level's
    /// and its own crush depth − 500 m.
    pub pressure: Option<PressureWarning>,
    /// `SteeringIndicator`, `MaintainPosIndicator`,
    /// `MaintainPosOriginIndicator`.
    pub sprites: [Option<Icon>; 3],
    /// The steering component (for its actions).
    pub component: usize,
}

/// One active ping of a sonar.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SonarPingView {
    /// State 0…1.
    pub state: f32,
    /// Directional.
    pub directional: bool,
    /// Direction (unit, y up).
    pub direction: [f32; 2],
    /// The sonar's current ping: only its circle is drawn (MI §7.4 step 3);
    /// the others still make blips until they expire.
    pub current: bool,
}

/// A point blip source outside hulls (§7.6): a character body, a limb or
/// a sonar-visible item.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SonarContact {
    /// World position (px, y up).
    pub position: [f32; 2],
    /// Exact length of the random offset of its blips.
    pub offset: f32,
    /// Fade before the clamp to [0.1, ping strength].
    pub fade: f32,
    /// Blip scale.
    pub scale: f32,
    /// Skip when farther than the display radius from the ping source
    /// (characters and limbs; items test only the annulus).
    pub radius_check: bool,
}

/// The pressure warning of a nav terminal (`sonar-level-content.md` §9).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PressureWarning {
    /// At damage depth (deeper than both crush depths).
    pub damage_depth: bool,
    /// The sub's crush depth (m) for `[crushdepth]`.
    pub crush_depth: f32,
}

/// What a line echoes like (its blip colours).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SonarEcho {
    /// Rock and hulls.
    #[default]
    Plain,
    /// Ice that can be broken.
    Destructible,
    /// A closed door.
    Door,
}

/// A line a ping walks (`sonar-level-content.md` §4.2–§4.4, §5): an edge of
/// the level or of a submarine.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SonarLine {
    /// First end point (world px, y up).
    pub a: [f32; 2],
    /// Second end point.
    pub b: [f32; 2],
    /// Line step (zoom 1).
    pub line_step: f32,
    /// Z step (zoom 1).
    pub z_step: f32,
    /// Its colours.
    pub echo: SonarEcho,
    /// Strength of the echo; `None`: the ping's own.
    pub strength: Option<f32>,
    /// Each end is off by a vector of this length (px).
    pub blur: f32,
    /// The sector of a passive ping does not limit it.
    pub everywhere: bool,
}

/// Something heard now, for a passive sonar (§7.5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SonarNoiseView {
    /// World position (px, y up).
    pub position: [f32; 2],
    /// How far it reaches (px).
    pub range: f32,
    /// The sector it goes to: direction and width (rad).
    pub sector: Option<([f32; 2], f32)>,
    /// The lines around it.
    pub lines: Vec<SonarLine>,
}

/// Something that jams the sonar (`sonar-level-content.md` §3.7).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SonarJammerView {
    /// World position (px, y up).
    pub position: [f32; 2],
    /// Strength of the noise around it.
    pub strength: f32,
    /// How much it blanks its direction.
    pub mask: f32,
    /// It works only where a ping has come (not level objects).
    pub limited: bool,
}

/// A current of water, maybe with spores of ballast flora
/// (`sonar-level-content.md` §3.4, §3.5).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SonarCurrentView {
    /// World position (px, y up).
    pub position: [f32; 2],
    /// Radius (px).
    pub radius: f32,
    /// Flow (px/s).
    pub flow: [f32; 2],
    /// It weakens towards the rim.
    pub falloff: bool,
    /// It carries spores.
    pub spores: bool,
}

/// A creature noticed from afar (`sonar-level-content.md` §3.8).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SonarDistantView {
    /// World position (px, y up).
    pub position: [f32; 2],
    /// Mass.
    pub mass: f32,
    /// It is noticed from this far (px).
    pub range: f32,
}

/// The sprites of a sonar element (`<ScreenBackground>`, …).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SonarSprites {
    /// `ScreenBackground`.
    pub background: Option<Icon>,
    /// `ScreenOverlay`.
    pub overlay: Option<Icon>,
    /// `PingCircle`.
    pub ping: Option<Icon>,
    /// `DirectionalPingCircle`.
    pub directional_ping: Option<Icon>,
    /// `DirectionalPingBackground`.
    pub directional_background: Option<Icon>,
    /// `DirectionalPingButton` 0, 1, 2.
    pub directional_button: [Option<Icon>; 3],
    /// `Blip`.
    pub blip: Option<Icon>,
    /// `LineSprite`.
    pub line: Option<Icon>,
}

/// A marker of the sonar display (§7.8, `sonar-level-content.md` §8).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SonarMarker {
    /// The name shown with the distance.
    pub label: String,
    /// Its icon (`None`: the red outline square).
    pub icon: Option<Icon>,
    /// World position (px).
    pub position: [f32; 2],
    /// Drawn on the inner rim (0.95 R) when it lies outside: submarines.
    pub inner_rim: bool,
    /// The label shows only with the mouse on the icon (minerals).
    pub label_on_hover: bool,
    /// Path distance (px) of a marker beyond the sonar's range
    /// (`sonar-level-content.md` §8.8).
    pub path_distance: Option<f32>,
}

/// A docking port on the display (§7.7).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SonarPortView {
    /// World centre (px).
    pub position: [f32; 2],
    /// Item size (px).
    pub size: [f32; 2],
    /// Docks sideways: its strip stands upright.
    pub horizontal: bool,
}

/// The docking indicator (§7.7).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DockingView {
    /// World centre of the own port (px).
    pub source: [f32; 2],
    /// World centre of the target port (px).
    pub target: [f32; 2],
    /// The target port's distance tolerance (px).
    pub tolerance: [f32; 2],
    /// Distance at which docking mode begins (px).
    pub threshold: f32,
}

/// A sonar for its interface (§7, §8).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SonarModel {
    /// Has power.
    pub powered: bool,
    /// Active mode.
    pub active: bool,
    /// Zoom 1…4.
    pub zoom: f32,
    /// Directional ping on.
    pub directional: bool,
    /// Ping direction (unit, y up).
    pub direction: [f32; 2],
    /// `HasMineralScanner`, `UseMineralScanner`.
    pub mineral_scanner: [bool; 2],
    /// Active pings.
    pub pings: Vec<SonarPingView>,
    /// Signal strength (1 without transducers).
    pub signal: f32,
    /// Range (px).
    pub range: f32,
    /// Transducer centre (world px, y up).
    pub center: [f32; 2],
    /// Distortion 0…1 (1 − condition ratio).
    pub distortion: f32,
    /// Hull outlines of the connected subs (world polygons, y up); empty
    /// when the sonar detects sub walls or is not in a sub.
    pub outlines: Vec<Vec<[f32; 2]>>,
    /// Contacts outside hulls.
    pub contacts: Vec<SonarContact>,
    /// Sprites.
    pub sprites: SonarSprites,
    /// The docking ports to show.
    pub ports: Vec<SonarPortView>,
    /// The ports of docking mode.
    pub docking: Option<DockingView>,
    /// Markers in draw order.
    pub markers: Vec<SonarMarker>,
    /// Steering drawn inside the view (nav terminal).
    pub steering: Option<SteeringView>,
    /// Explosions since the last frame: position, attack range, structure
    /// or item damage > 0, EMP strength (`sonar-level-content.md` §7).
    pub explosions: Vec<([f32; 2], f32, bool, f32)>,
    /// The lines around the transducer centre for active pings
    /// (`sonar-level-content.md` §4.1 steps 1 to 3): submarines, then the
    /// level.
    pub lines: Vec<SonarLine>,
    /// What a passive sonar hears in this frame.
    pub noises: Vec<SonarNoiseView>,
    /// What jams it.
    pub jammers: Vec<SonarJammerView>,
    /// The water currents around it.
    pub currents: Vec<SonarCurrentView>,
    /// Beyond the level's side edges: 0.001 × the distance (px), towards
    /// the level (`sonar-level-content.md` §3.6).
    pub drift: f32,
    /// Huge creatures in the distance.
    pub distant: Vec<SonarDistantView>,
    /// `RightLayout`: the view stands left and the control box top right,
    /// as on a nav terminal.
    pub right_layout: bool,
}

/// A change an interface asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum MachineAction {
    /// A reactor control (item, component).
    Reactor(ItemId, ReactorAction),
    /// Start fabricating `recipe` (`amount` times).
    StartFabrication {
        /// The fabricator.
        item: ItemId,
        /// Recipe hash.
        recipe: u32,
        /// Amount to fabricate.
        amount: i32,
    },
    /// Cancel the fabrication.
    CancelFabrication(ItemId),
    /// Activate or stop the deconstructor.
    Deconstruct(ItemId, bool),
    /// Pull the plant out of the planter, or plant what is in hand.
    Uproot(ItemId),
    /// Pour the planter's contents out.
    EmptyPlanter(ItemId),
    /// Wanted water level of the planter := value (%).
    PlanterTarget(ItemId, f32),
    /// Pump power button.
    PumpToggle(ItemId),
    /// Pump flow % := value.
    PumpFlow(ItemId, f32),
    /// Engine target force := value.
    EngineForce(ItemId, f32),
    /// Battery recharge speed := value.
    RechargeSpeed(ItemId, f32),
    /// Text entered on a terminal.
    TerminalInput(ItemId, String),
    /// The player has let go of a window they moved (item, component, offset).
    MoveWindow(ItemId, usize, [i32; 2]),
    /// The player has fixed a window in its place, or freed it (item, component).
    LockWindow(ItemId, usize, bool),
    /// A custom interface element: button pressed (`None`) or tick box
    /// state.
    InterfaceElement(ItemId, usize, Option<String>),
    /// A sonar control (item, component).
    Sonar(ItemId, usize, SonarAction),
    /// A steering control (item, component).
    Steering(ItemId, usize, SteeringAction),
    /// A dragged wire end was released on the connection panel
    /// (`wiring.md` §6.2–§6.4).
    Rewire {
        /// The panel item.
        item: ItemId,
        /// The wire item.
        wire: ItemId,
        /// Where it was released.
        target: super::connection_panel::RewireTarget,
    },
    /// Somebody is at the control panel of turrets (item, component), and
    /// holds its button down or not.
    GunPanel(ItemId, usize, bool),
    /// Its knob points somewhere else (degrees).
    GunPanelTurn(ItemId, usize, f32),
    /// Something from a catalog is bought: the catalog, its component, the
    /// offer.
    Furnish(ItemId, usize, usize),
    /// The rocket launches.
    Launch(ItemId, usize),
    /// A sound from the data of a device.
    DeviceSound(ItemId, usize, super::gun_panel::DeviceSound),
    /// A circuit box edit (`circuit-box.md` §5–§7).
    CircuitBox(ItemId, super::circuit_box::BoxAction),
    /// A repair interface button (`repair.md` §7.2, §7.6).
    Repair {
        /// The item.
        item: ItemId,
        /// The `Repairable` component (the panel's component index).
        component: usize,
        /// What was pressed.
        request: super::repair::RepairRequest,
    },
}

/// Sonar controls (§7.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SonarAction {
    /// Mode: active (true) or passive.
    Active(bool),
    /// Zoom := value (1…4).
    Zoom(f32),
    /// Directional ping on or off.
    Directional(bool),
    /// Ping direction (unit, y up).
    Direction([f32; 2]),
    /// Use the mineral scanner.
    MineralScanner(bool),
}

/// Steering controls (§6.3, §6.6, `engine-steering.md` §14).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SteeringAction {
    /// Autopilot on or off.
    Autopilot(bool),
    /// A destination box was selected (`engine-steering.md` §7.4).
    Destination(SteeringDestination),
    /// A nudge button (§6.5): move the position to maintain by this many px
    /// (y up).
    Nudge([f32; 2]),
    /// Steering input S := value (px, y up; clamped by the setter).
    Input([f32; 2]),
    /// Position to maintain := value (world px).
    Position([f32; 2]),
    /// Keyboard steering (§6.6): S += delta; `user` sets the steering
    /// user (the nudge does, the run key does not).
    Keys([f32; 2], bool),
    /// The docking button (§6.5, `engine-steering.md` §14): `1` on
    /// `toggle_docking`.
    ToggleDocking,
}
