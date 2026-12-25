// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item event bodies, server to client: the item's own events and the state of its components.
//!
//! Rules: `docs/specs/net-entity-events.md` §4, §9.
//!
//! The wire names a component by its index only, in as many bits as the item's component count
//! needs, and the state that follows has no type tag either. Reading an item event therefore needs
//! the item's [`ItemLayout`], which comes from its prefab. Values whose range only the item knows
//! (a turret's turning range, a planter's water) stay fractions here; applying them to the item
//! scales them.

use abyssal_content::prefabs::ItemPrefab;

use crate::bitstream::{BitReader, BitWriter};
use crate::circuit_box::BoxNews;
use crate::codec::{
    Codec, Fraction, Fraction16, Int, Quant, ReadCodec, Wire, WriteCodec, list, list_ranged,
    list_u8, list_u16, wire_struct,
};
use crate::error::{NetError, NetResult};
use crate::property_change::PropertyChange;

/// The largest stack of one inventory slot.
pub const MAX_STACK: i32 = 63;
/// The last item event type (4 bits).
pub(crate) const LAST_EVENT_TYPE: i32 = 15;
/// The last status effect trigger (`ActionType`).
const LAST_ACTION_TYPE: i32 = 31;
/// Vines sent per plant event.
const VINE_CHUNK: i32 = 32;
/// Wire nodes sent per event, and the highest event index (255 nodes in chunks of 30).
const NODES_PER_EVENT: i32 = 30;
const LAST_NODE_EVENT: i32 = 9;
/// Highest radio channel.
const LAST_CHANNEL: i32 = 10_000;
/// The largest batch a fabricator makes.
const MAX_FABRICATE: i32 = 99;

/// One element of a custom interface, as far as the wire cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterfaceInput {
    /// A number or text field: a string.
    Text,
    /// A button: who pressed it, and whether this event is the press.
    Button,
    /// A tick box: a flag.
    TickBox,
}

/// Which state a component sends, and what its layout depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(missing_docs)] // The names are the component names of the data format.
pub enum ComponentKind {
    /// Sends no state.
    Silent,
    Pickable,
    Holdable,
    Wearable,
    Door,
    Planter,
    DockingPort,
    GeneticMaterial,
    Growable {
        /// `maximumvines`.
        maximum_vines: i32,
    },
    LevelResource,
    ItemLabel,
    LightComponent,
    Controller,
    Deconstructor,
    Engine,
    Fabricator,
    Pump,
    Reactor,
    Steering,
    Sonar,
    PowerContainer,
    PowerDistributor {
        /// The number of power groups.
        groups: i32,
    },
    RelayComponent,
    Projectile,
    Repairable,
    Rope,
    Scanner,
    ButtonTerminal {
        /// The number of signals.
        signals: i32,
    },
    CircuitBox,
    ConnectionPanel,
    ConnectionSelector,
    CustomInterface(Vec<InterfaceInput>),
    MemoryComponent,
    Terminal,
    WifiComponent,
    Wire,
    SwappableProsthetic,
    TriggerComponent,
    ElectricalDischarger,
    LinkedController,
    Turret,
    // Home & Harbor (`net-entity-events.md` §9.5).
    /// `GrowableResourceGeneratorComponent` and its relatives.
    ResourceGenerator,
    InfestableVent,
    LaunchButton,
    LineDrawer,
    LinkTool,
    PropelledProjectile,
    Singularity,
    SingularityReactor,
    TurretControlPanel,
    /// An item catalog; its entries come from the outpost, so their number is not known here.
    ItemCatalog,
    ItemCatalogBlueprint,
}

/// The components of an item, and how the wire numbers them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemLayout {
    /// The components, as everywhere in Abyssal.
    pub components: Vec<ComponentKind>,
    /// The component behind each number on the wire; empty: the numbers are the places in
    /// `components`.
    numbers: Vec<usize>,
    /// The element names of the components in lower case: they decide what properties there are.
    names: Vec<String>,
}

/// "No component" where a component is one byte.
const NO_COMPONENT: u8 = u8::MAX;

impl ItemLayout {
    /// The layout of a prefab's items.
    #[must_use]
    pub fn from_prefab(prefab: &ItemPrefab) -> Self {
        Self {
            components: prefab
                .components
                .iter()
                .map(|c| component_kind(&c.name, &c.element))
                .collect(),
            numbers: numbers(prefab),
            names: { prefab.components.iter() }
                .map(|c| c.name.to_ascii_lowercase())
                .collect(),
        }
    }

    /// The element names of the components in lower case.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// How many components the original counts.
    fn count(&self) -> usize {
        self.components.len().max(self.numbers.len())
    }

    /// The component with this number on the wire.
    fn component_of(&self, number: i32) -> NetResult<usize> {
        let number = usize::try_from(number).ok();
        let index = if self.numbers.is_empty() {
            number.filter(|n| *n < self.components.len())
        } else {
            number.and_then(|n| self.numbers.get(n).copied())
        };
        index.ok_or_else(|| {
            NetError::Malformed(format!("the item has no component {}", number.unwrap_or(0)))
        })
    }

    /// The number of a component on the wire: the first, if it has several.
    fn number_of(&self, index: usize) -> NetResult<i32> {
        let number = if self.numbers.is_empty() {
            (index < self.components.len()).then_some(index)
        } else {
            self.numbers.iter().position(|i| *i == index)
        };
        number
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| NetError::Malformed(format!("the item has no component {index}")))
    }

    /// Reads which component something is about.
    pub fn read_component(&self, r: &mut BitReader) -> NetResult<usize> {
        let last = i32::try_from(self.count()).unwrap_or(0).max(1) - 1;
        self.component_of(r.read_ranged_i32(0, last)?)
    }

    /// Writes which component something is about.
    pub fn write_component(&self, index: usize, w: &mut BitWriter) -> NetResult<()> {
        let mut index = i32::try_from(index).unwrap_or(-1);
        self.code_component(&mut index, &mut WriteCodec(w))
    }

    fn code_component<C: Codec>(&self, index: &mut i32, c: &mut C) -> NetResult<()> {
        let last = i32::try_from(self.count()).unwrap_or(0).max(1) - 1;
        let mut number = 0;
        if !C::READING {
            number = self.number_of(usize::try_from(*index).unwrap_or(usize::MAX))?;
        }
        c.ranged_i32(&mut number, 0, last)?;
        if C::READING {
            *index = i32::try_from(self.component_of(number)?).unwrap_or(0);
        }
        Ok(())
    }

    /// The same for a component in a whole byte.
    fn translate_byte(&self, component: &mut u8, reading: bool) -> NetResult<()> {
        if *component == NO_COMPONENT || self.numbers.is_empty() {
            return Ok(());
        }
        let index = if reading {
            self.component_of(i32::from(*component))?
        } else {
            usize::try_from(self.number_of(usize::from(*component))?).unwrap_or(0)
        };
        *component = u8::try_from(index).unwrap_or(NO_COMPONENT);
        Ok(())
    }
}

/// The components by their numbers on the wire, if those are not simply their places.
///
/// Matches original behaviour: when a sprite of something worn has several lights, all its lights up
/// to and including the new one are counted again with each of them. So two lights have the numbers
/// 0, 1 (the first) and 2 (the second), and everything after them comes one later.
fn numbers(prefab: &ItemPrefab) -> Vec<usize> {
    let mut numbers = Vec::new();
    let sprites = || prefab.wearables.iter().flat_map(|w| &w.sprites);
    if sprites().all(|s| s.lights.len() < 2) {
        return numbers;
    }
    for index in 0..prefab.components.len() {
        let own = |l: &usize| prefab.lights.get(*l).map(|l| l.component);
        let before = sprites().find_map(|s| {
            let place = s.lights.iter().position(|l| own(l) == Some(index))?;
            s.lights.get(..place)
        });
        numbers.extend(before.unwrap_or_default().iter().filter_map(own));
        numbers.push(index);
    }
    numbers
}

fn int_attr(el: &abyssal_xml::Element, name: &str, default: i32) -> i32 {
    el.attr(name)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// What a component of the given element name sends.
fn component_kind(name: &str, el: &abyssal_xml::Element) -> ComponentKind {
    use ComponentKind as K;
    match name.to_ascii_lowercase().as_str() {
        "pickable" | "idcard" => K::Pickable,
        "holdable" | "meleeweapon" | "throwable" => K::Holdable,
        "wearable" => K::Wearable,
        "door" => K::Door,
        "planter" => K::Planter,
        "dockingport" => K::DockingPort,
        "geneticmaterial" => K::GeneticMaterial,
        "growable" => K::Growable {
            maximum_vines: int_attr(el, "maximumvines", 32),
        },
        "levelresource" => K::LevelResource,
        "itemlabel" => K::ItemLabel,
        "lightcomponent" => K::LightComponent,
        "controller" => K::Controller,
        "deconstructor" => K::Deconstructor,
        "engine" => K::Engine,
        "fabricator" => K::Fabricator,
        "pump" => K::Pump,
        "reactor" => K::Reactor,
        "steering" => K::Steering,
        "sonar" => K::Sonar,
        "powercontainer" => K::PowerContainer,
        "powerdistributor" => K::PowerDistributor {
            groups: el
                .children
                .iter()
                .filter(|c| c.is("powergroup"))
                .count()
                .try_into()
                .unwrap_or(1),
        },
        "relaycomponent" => K::RelayComponent,
        "projectile" => K::Projectile,
        "repairable" => K::Repairable,
        "rope" => K::Rope,
        "scanner" => K::Scanner,
        "buttonterminal" => K::ButtonTerminal {
            signals: button_count(el),
        },
        "circuitbox" => K::CircuitBox,
        "connectionpanel" => K::ConnectionPanel,
        "connectionselectorcomponent" => K::ConnectionSelector,
        "custominterface" => K::CustomInterface(interface_inputs(el)),
        "memorycomponent" => K::MemoryComponent,
        "terminal" => K::Terminal,
        "wificomponent" => K::WifiComponent,
        "wire" => K::Wire,
        "swappableprosthetic" => K::SwappableProsthetic,
        "triggercomponent" => K::TriggerComponent,
        "electricaldischarger" => K::ElectricalDischarger,
        "linkedcontrollercharactercomponent" => K::LinkedController,
        "turret" => K::Turret,
        "growableresourcegeneratorcomponent"
        | "conditionalresourcegeneratorcomponent"
        | "creatureresourcegeneratorcomponent"
        | "workstationcomponent" => K::ResourceGenerator,
        "infestableventcomponent" => K::InfestableVent,
        "launchbutton" => K::LaunchButton,
        "linedrawer" => K::LineDrawer,
        "linktoolcomponent" => K::LinkTool,
        "propelledprojectile" => K::PropelledProjectile,
        "singularitycomponent" => K::Singularity,
        "singularityreactor" => K::SingularityReactor,
        "turretcontrolpanel" => K::TurretControlPanel,
        "itemcatalog" => K::ItemCatalog,
        "itemcatalogblueprint" => K::ItemCatalogBlueprint,
        _ => K::Silent,
    }
}

fn button_count(el: &abyssal_xml::Element) -> i32 {
    let buttons = el
        .children
        .iter()
        .filter(|c| c.is("terminalbutton") && c.attr("style").is_some())
        .count();
    i32::try_from(buttons).unwrap_or(1).max(1)
}

fn interface_inputs(el: &abyssal_xml::Element) -> Vec<InterfaceInput> {
    el.children
        .iter()
        .filter_map(|c| match c.name.to_ascii_lowercase().as_str() {
            "button" => Some(InterfaceInput::Button),
            "textbox" | "integerinput" | "numberinput" => Some(InterfaceInput::Text),
            "tickbox" => Some(InterfaceInput::TickBox),
            _ => None,
        })
        .collect()
}

wire_struct! {
    /// A door.
    pub struct DoorState {
        /// The character prying it open (0 = nobody).
        pub picker: u16,
        /// Open.
        pub open: bool,
        /// Broken.
        pub broken: bool,
        /// Opened by force (makes the prying sound).
        pub forced: bool,
        /// Welded shut.
        pub stuck: bool,
        /// Jammed.
        pub jammed: bool,
        /// How far it is welded, in percent.
        pub weld: Quant<0, 100, 8>,
        /// The last user (0 = nobody).
        pub last_user: u16,
    }
}

wire_struct! {
    /// Where a wall-mounted item is, or was put.
    pub struct AttachState {
        /// Attached to a wall.
        pub attached: bool,
        /// Position (sim units).
        pub position: [f32; 2],
        /// The submarine the position belongs to (0 = none).
        pub submarine: u16,
        /// Who attached it (0 = nobody).
        pub attacher: u16,
    }
}

wire_struct! {
    /// An item that can be held.
    pub struct HoldableState {
        /// The character picking it up (0 = nobody).
        pub picker: u16,
        /// Present on items that can be attached to walls.
        pub attach: Option<AttachState>,
    }
}

wire_struct! {
    /// Clothing.
    pub struct WearableState {
        /// The outfit variant.
        pub variant: u8,
        /// The character picking it up (0 = nobody).
        pub picker: u16,
    }
}

wire_struct! {
    /// A planter.
    pub struct PlanterState {
        /// The character picking from it (0 = nobody).
        pub picker: u16,
        /// The last picking was finished.
        pub pick_completed: bool,
        /// Water, as a fraction of its capacity.
        pub water: Fraction16,
        /// Fertilizer, as a fraction of its capacity.
        pub fertilizer: Fraction16,
        /// Salinity, as a fraction of sea water's.
        pub salinity: Fraction16,
        /// The wanted water level, in percent.
        pub target_water: Quant<0, 100, 16>,
    }
}

wire_struct! {
    /// What a docked port is docked to.
    pub struct DockedTo {
        /// The other port's item.
        pub target: u16,
        /// The ports are locked together.
        pub locked: bool,
    }
}

wire_struct! {
    /// A genetic material.
    pub struct GeneticState {
        /// Tainted.
        pub tainted: bool,
        /// The effect's affliction (uint identifier): the tainted one if tainted.
        pub effect: u32,
    }
}

wire_struct! {
    /// A flower or a leaf of a vine.
    pub struct Foliage {
        /// Sprite variant, -1 = none.
        pub variant: Int<-1, 15>,
        /// Rotation, as a fraction of the plant's range.
        pub rotation: Fraction,
        /// Scale.
        pub scale: Quant<0, 2, 8>,
    }
}

wire_struct! {
    /// One vine of a plant.
    pub struct VineState {
        /// The tile type.
        pub sides: Int<0, 15>,
        /// The flower.
        pub flower: Foliage,
        /// The leaf.
        pub leaf: Foliage,
        /// Grid column (a signed byte).
        pub x: u8,
        /// Grid row (a signed byte).
        pub y: u8,
    }
}

/// New vines of a plant.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VineChunk {
    /// The index of the first vine sent.
    pub offset: i32,
    /// Show them full-grown.
    pub grow_immediately: bool,
    /// The vines.
    pub vines: Vec<VineState>,
}

/// A plant.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GrowableState {
    /// Health, as a fraction of the plant's current maximum.
    pub health: Fraction,
    /// New vines, if any grew.
    pub chunk: Option<VineChunk>,
}

impl GrowableState {
    fn code<C: Codec>(&mut self, maximum_vines: i32, c: &mut C) -> NetResult<()> {
        self.health.code(c)?;
        let mut offset = self.chunk.as_ref().map_or(-1, |k| k.offset);
        c.ranged_i32(&mut offset, -1, maximum_vines)?;
        if C::READING {
            self.chunk = (offset >= 0).then(|| VineChunk {
                offset,
                ..VineChunk::default()
            });
        }
        if let Some(chunk) = &mut self.chunk {
            let mut count = i32::try_from(chunk.vines.len()).unwrap_or(VINE_CHUNK);
            c.ranged_i32(&mut count, 0, VINE_CHUNK)?;
            c.bool(&mut chunk.grow_immediately)?;
            let count = usize::try_from(count).unwrap_or(0);
            list(&mut chunk.vines, count, 62, c)?;
        }
        Ok(())
    }
}

wire_struct! {
    /// A controller (a chair, a periscope, a lever).
    pub struct ControllerState {
        /// Its on/off state.
        pub state: bool,
        /// The user (0 = nobody).
        pub user: u16,
    }
}

wire_struct! {
    /// A deconstructor.
    pub struct DeconstructorState {
        /// Who started it (0 = nobody).
        pub user: u16,
        /// Running.
        pub active: bool,
        /// Seconds into the current item.
        pub progress: f32,
    }
}

wire_struct! {
    /// An engine.
    pub struct EngineState {
        /// The wanted force in tenths of the maximum.
        pub target_force: Int<-10, 10>,
        /// Who set it (0 = nobody).
        pub user: u16,
    }
}

/// A fabricator.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FabricatorState {
    /// 0 stopped, 1 active, 2 paused.
    pub state: u8,
    /// The size of the batch.
    pub amount: Int<0, MAX_FABRICATE>,
    /// What is left of the batch.
    pub remaining: Int<0, MAX_FABRICATE>,
    /// Seconds until the next item is ready.
    pub time_left: f32,
    /// The recipe's hash (0 = none).
    pub recipe: u32,
    /// Who started it (0 = nobody).
    pub user: u16,
    /// Recipes whose limit is used up.
    pub used_up: Vec<u32>,
}

impl Wire for FabricatorState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.u8(&mut self.state)?;
        self.amount.code(c)?;
        self.remaining.code(c)?;
        c.f32(&mut self.time_left)?;
        c.u32(&mut self.recipe)?;
        c.u16(&mut self.user)?;
        list_u16(&mut self.used_up, 32, c)
    }
}

wire_struct! {
    /// A pump.
    pub struct PumpState {
        /// The flow in tenths of the maximum.
        pub flow: Int<-10, 10>,
        /// Switched on.
        pub active: bool,
        /// Taken over by ballast flora.
        pub hijacked: bool,
        /// Disabled.
        pub disabled: bool,
        /// The wanted water level, if one is set.
        pub target_level: Option<f32>,
    }
}

wire_struct! {
    /// A reactor.
    pub struct ReactorState {
        /// Automatic temperature control.
        pub auto_temp: bool,
        /// Switched on.
        pub power_on: bool,
        /// Temperature, in percent.
        pub temperature: Quant<0, 100, 8>,
        /// The wanted fission rate, in percent.
        pub fission: Quant<0, 100, 8>,
        /// The wanted turbine output, in percent.
        pub turbine: Quant<0, 100, 8>,
        /// The operator's degree of success.
        pub success: Fraction,
        /// The temperature boost.
        pub boost: Quant<-25, 25, 8>,
    }
}

/// How a navigation terminal steers.
#[derive(Debug, Clone, PartialEq)]
pub enum SteeringMode {
    /// By hand.
    Manual {
        /// The input vector.
        input: [f32; 2],
        /// The wanted velocity.
        target_velocity: [f32; 2],
        /// How fast the wanted velocity follows the input.
        adjust_speed: f32,
    },
    /// The autopilot holds a position.
    Maintain([f32; 2]),
    /// The autopilot goes to an end of the level.
    Destination {
        /// To the start, else to the end.
        to_start: bool,
    },
}

/// A navigation terminal.
#[derive(Debug, Clone, PartialEq)]
pub struct SteeringState {
    /// The docking button was pressed.
    pub docking_clicked: bool,
    /// Who steers (0 = nobody).
    pub user: u16,
    /// How.
    pub mode: SteeringMode,
}

impl Default for SteeringState {
    fn default() -> Self {
        Self {
            docking_clicked: false,
            user: 0,
            mode: SteeringMode::Destination { to_start: false },
        }
    }
}

impl Wire for SteeringState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut auto = !matches!(self.mode, SteeringMode::Manual { .. });
        c.bool(&mut auto)?;
        c.bool(&mut self.docking_clicked)?;
        c.u16(&mut self.user)?;
        if C::READING && !auto {
            self.mode = SteeringMode::Manual {
                input: [0.0; 2],
                target_velocity: [0.0; 2],
                adjust_speed: 0.0,
            };
        }
        if auto {
            let mut maintain = matches!(self.mode, SteeringMode::Maintain(_));
            c.bool(&mut maintain)?;
            if C::READING {
                self.mode = if maintain {
                    SteeringMode::Maintain([0.0; 2])
                } else {
                    SteeringMode::Destination { to_start: false }
                };
            }
        }
        match &mut self.mode {
            SteeringMode::Manual {
                input,
                target_velocity,
                adjust_speed,
            } => {
                input.code(c)?;
                target_velocity.code(c)?;
                c.f32(adjust_speed)
            }
            SteeringMode::Maintain(at) => at.code(c),
            SteeringMode::Destination { to_start } => c.bool(to_start),
        }
    }
}

wire_struct! {
    /// An active sonar (a passive one sends only that it is passive).
    pub struct SonarState {
        /// The zoom.
        pub zoom: Quant<1, 4, 8>,
        /// The direction of the ping, as a fraction of a full turn.
        pub ping_direction: Option<Fraction>,
        /// The mineral scanner is on.
        pub mineral_scanner: bool,
    }
}

wire_struct! {
    /// A battery.
    pub struct BatteryState {
        /// The recharge speed in tenths of the maximum.
        pub recharge: Int<0, 10>,
        /// The charge.
        pub charge: Fraction,
    }
}

/// A change to one power group of a distributor.
#[derive(Debug, Clone, PartialEq)]
pub enum DistributorChange {
    /// A new name.
    Name(String),
    /// A new supply ratio, in twentieths.
    Ratio(i32),
}

/// A power distributor.
#[derive(Debug, Clone, PartialEq)]
pub struct DistributorState {
    /// The power group.
    pub group: i32,
    /// What changed.
    pub change: DistributorChange,
}

impl DistributorState {
    pub(crate) fn code<C: Codec>(&mut self, groups: i32, c: &mut C) -> NetResult<()> {
        let mut kind = i32::from(matches!(self.change, DistributorChange::Ratio(_)));
        c.ranged_i32(&mut kind, 0, 1)?;
        c.ranged_i32(&mut self.group, 0, groups.max(1) - 1)?;
        if C::READING {
            self.change = if kind == 0 {
                DistributorChange::Name(String::new())
            } else {
                DistributorChange::Ratio(0)
            };
        }
        match &mut self.change {
            DistributorChange::Name(name) => c.string(name),
            DistributorChange::Ratio(ratio) => c.ranged_i32(ratio, 0, 20),
        }
    }
}

wire_struct! {
    /// A shot projectile.
    pub struct ProjectileLaunch {
        /// The shooter (0 = nobody).
        pub user: u16,
        /// Where from (sim units).
        pub position: [f32; 2],
        /// The direction.
        pub rotation: f32,
        /// The counter that seeds the spread.
        pub spread_counter: u8,
        /// The submarine it was shot in (0 = none).
        pub submarine: u16,
    }
}

/// What a projectile sticks to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StickTarget {
    /// A wall and the index of its body.
    Structure(u16, u8),
    /// A character's limb.
    Limb(u16, u8),
    /// A character.
    Character(u16),
    /// An item.
    Item(u16),
    /// A submarine.
    Submarine(u16),
    /// A cell of the level.
    LevelWall(i32),
    /// Something the writer could not name.
    #[default]
    Unknown,
}

impl Wire for StickTarget {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut kind = match self {
            Self::Structure(..) => 0,
            Self::Limb(..) => 1,
            Self::Character(_) => 2,
            Self::Item(_) => 3,
            Self::Submarine(_) => 4,
            Self::LevelWall(_) => 5,
            Self::Unknown => 6u8,
        };
        c.u8(&mut kind)?;
        if C::READING {
            *self = match kind {
                0 => Self::Structure(0, 0),
                1 => Self::Limb(0, 0),
                2 => Self::Character(0),
                3 => Self::Item(0),
                4 => Self::Submarine(0),
                5 => Self::LevelWall(0),
                6 => Self::Unknown,
                n => return Err(NetError::Malformed(format!("unknown stick target {n}"))),
            };
        }
        match self {
            Self::Structure(id, part) | Self::Limb(id, part) => {
                c.u16(id)?;
                c.u8(part)
            }
            Self::Character(id) | Self::Item(id) | Self::Submarine(id) => c.u16(id),
            Self::LevelWall(cell) => c.i32(cell),
            Self::Unknown => Ok(()),
        }
    }
}

wire_struct! {
    /// A projectile stuck to something.
    pub struct ProjectileStuck {
        /// Its submarine (0 = none).
        pub submarine: u16,
        /// Its hull (0 = none).
        pub hull: u16,
        /// Position (sim units).
        pub position: [f32; 2],
        /// The axis it is stuck along.
        pub axis: [f32; 2],
        /// To what.
        pub target: StickTarget,
    }
}

wire_struct! {
    /// A projectile's flight.
    pub struct ProjectileState {
        /// It was shot.
        pub launch: Option<ProjectileLaunch>,
        /// It got stuck.
        pub stuck: Option<ProjectileStuck>,
    }
}

wire_struct! {
    /// A device that wears out.
    pub struct RepairableState {
        /// Seconds until it starts to wear.
        pub deterioration_timer: f32,
        /// Seconds of forced wear left.
        pub force_deterioration_timer: f32,
        /// How long the tinkering lasts.
        pub tinkering_duration: f32,
        /// How strong the tinkering is.
        pub tinkering_strength: f32,
        /// Tinkering powers the device.
        pub tinkering_powers_devices: bool,
        /// Who works on it (0 = nobody).
        pub fixer: u16,
        /// 0 nothing, 1 repairs, 2 sabotages, 3 tinkers (the original writes a range of 0–2, whose
        /// two bits hold the 3 as well).
        pub action: Int<0, 3>,
    }
}

wire_struct! {
    /// The two ends of a rope.
    pub struct RopeEnds {
        /// The item at the far end (0 = none).
        pub target: u16,
        /// The entity at the near end (0 = none).
        pub source: u16,
        /// The limb of the near end's character.
        pub limb: u8,
    }
}

/// A connection panel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelState {
    /// Who rewires it (0 = nobody).
    pub user: u16,
    /// Per connection: its wires' items.
    pub connections: Vec<Vec<u16>>,
    /// Loose wires in the panel.
    pub disconnected: Vec<u16>,
}

/// A connection's wires.
#[derive(Debug, Clone, Default)]
struct WireIds(Vec<u16>);

impl Wire for WireIds {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut count = self.0.len() as u32;
        c.var_u32(&mut count)?;
        list(&mut self.0, count as usize, 16, c)
    }
}

impl Wire for PanelState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.u16(&mut self.user)?;
        self.code_wires(c)
    }
}

impl PanelState {
    /// The wires alone, as a client sends them.
    pub(crate) fn code_wires<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut connections: Vec<WireIds> = std::mem::take(&mut self.connections)
            .into_iter()
            .map(WireIds)
            .collect();
        list_u8(&mut connections, 8, c)?;
        self.connections = connections.into_iter().map(|w| w.0).collect();
        list_u16(&mut self.disconnected, 16, c)
    }
}

/// One element of a custom interface.
#[derive(Debug, Clone, PartialEq)]
pub enum InterfaceValue {
    /// The text of a field.
    Text(String),
    /// Who pressed the button (0 = nobody) and whether this is the press.
    Button {
        /// Who.
        user: u16,
        /// Pressed now.
        pressed: bool,
    },
    /// The state of a tick box.
    TickBox(bool),
}

wire_struct! {
    /// A wifi component.
    pub struct WifiState {
        /// The channel.
        pub channel: Int<0, LAST_CHANNEL>,
        /// The stored channels.
        pub memory: [Int<0, LAST_CHANNEL>; 10],
    }
}

/// A part of a wire's nodes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WireNodes {
    /// Which part (each has 30 nodes).
    pub part: Int<0, LAST_NODE_EVENT>,
    /// The nodes.
    pub nodes: Vec<[f32; 2]>,
}

impl Wire for WireNodes {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.part.code(c)?;
        list_ranged(&mut self.nodes, NODES_PER_EVENT, 64, c)
    }
}

/// A prosthetic with exchangeable parts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProstheticState {
    /// The parts' items.
    pub parts: Vec<u16>,
    /// The active one.
    pub mode: i32,
    /// The inventory slot it was last in.
    pub last_slot: u32,
}

impl Wire for ProstheticState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_u8(&mut self.parts, 16, c)?;
        c.ranged_i32(&mut self.mode, 0, self.parts.len() as i32)?;
        c.u32(&mut self.last_slot)
    }
}

wire_struct! {
    /// A turret.
    pub struct TurretState {
        /// The projectile it shot (0 = none, 65535 = shot without one).
        pub projectile: u16,
        /// The rotation, as a fraction of its turning range.
        pub rotation: Fraction16,
    }
}

/// A device that makes the resources of an outpost (Home & Harbor).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GeneratorState {
    /// Its number in the outpost's books.
    pub unique_id: i32,
    /// It works.
    pub active: bool,
    /// Hashes of the conversions switched on.
    pub enabled: Vec<u32>,
    /// Hashes of the conversions switched off.
    pub disabled: Vec<u32>,
}

impl Wire for GeneratorState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.i32(&mut self.unique_id)?;
        c.bool(&mut self.active)?;
        for hashes in [&mut self.enabled, &mut self.disabled] {
            let mut count = hashes.len() as u32;
            c.var_u32(&mut count)?;
            list(hashes, count as usize, 32, c)?;
        }
        Ok(())
    }
}

wire_struct! {
    /// A vent that can be infested (Home & Harbor).
    pub struct VentState {
        /// Infested.
        pub infested: bool,
        /// How far the infestation is.
        pub progress: f32,
    }
}

wire_struct! {
    /// The launch button of the ending (Home & Harbor).
    pub struct LaunchButtonState {
        /// The lid is open.
        pub lid_open: bool,
        /// It was pressed.
        pub launched: bool,
    }
}

wire_struct! {
    /// Two devices linked, or unlinked, with the link tool (Home & Harbor).
    pub struct LinkChange {
        /// The first item.
        pub first: u16,
        /// The second item.
        pub second: u16,
        /// The link is removed.
        pub unlink: bool,
    }
}

/// What a propelled projectile (Home & Harbor) adds to its flight.
#[derive(Debug, Clone, PartialEq)]
pub enum Propulsion {
    /// The turret that guides it (0 = none).
    Tracking(u16),
    /// The timer of its oscillation.
    Oscillation(f32),
}

impl Default for Propulsion {
    fn default() -> Self {
        Self::Tracking(0)
    }
}

impl Wire for Propulsion {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut kind = i32::from(matches!(self, Self::Oscillation(_)));
        c.ranged_i32(&mut kind, 0, 1)?;
        if C::READING && kind == 1 {
            *self = Self::Oscillation(0.0);
        }
        match self {
            Self::Tracking(turret) => c.u16(turret),
            Self::Oscillation(timer) => c.f32(timer),
        }
    }
}

wire_struct! {
    /// A propelled projectile (Home & Harbor).
    pub struct PropelledState {
        /// The flight, as of any projectile.
        pub flight: Option<ProjectileState>,
        /// Its guidance.
        pub propulsion: Propulsion,
    }
}

/// A singularity (Home & Harbor).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SingularityState {
    /// How strong it is.
    pub strength: Quant<0, 100, 8>,
    /// Its movement timer and velocity, once it is no longer contained.
    pub escaped: Option<[f32; 3]>,
}

impl Wire for SingularityState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        // The flag comes first and says "contained".
        let mut contained = self.escaped.is_none();
        c.bool(&mut contained)?;
        self.strength.code(c)?;
        if C::READING {
            self.escaped = (!contained).then_some([0.0; 3]);
        }
        match &mut self.escaped {
            Some(v) => v.code(c),
            None => Ok(()),
        }
    }
}

wire_struct! {
    /// The singularity reactor (Home & Harbor).
    pub struct SingularityReactorState {
        /// Automatic control.
        pub auto: bool,
        /// Switched on.
        pub power_on: bool,
        /// The singularity's item (0 = none).
        pub singularity: u16,
        /// The wanted feeding rate, in percent.
        pub feeding: Quant<0, 100, 8>,
        /// The wanted containment rate, in percent.
        pub containment: Quant<0, 100, 8>,
        /// The set amplitude of the containment field.
        pub amplitude: Fraction16,
        /// The set offset of the containment field.
        pub offset: Quant<-1, 1, 16>,
        /// The amplitude to match.
        pub target_amplitude: Fraction16,
        /// The offset to match.
        pub target_offset: Quant<-1, 1, 16>,
        /// The operator's degree of success.
        pub success: Fraction,
        /// How far the field is off.
        pub match_error: Fraction,
    }
}

wire_struct! {
    /// A turret control panel (Home & Harbor).
    pub struct TurretPanelState {
        /// The knob, in degrees.
        pub rotation: f32,
        /// The firing button is pressed.
        pub firing: bool,
    }
}

wire_struct! {
    /// What a catalog item becomes and where it may stand (Home & Harbor).
    pub struct BlueprintState {
        /// The item to place.
        pub item: String,
        /// The most per outpost, submarine, module and hull.
        pub limits: [i32; 4],
        /// It stands on the floor.
        pub attaches_to_floor: bool,
        /// It may be put into doorways.
        pub inside_doors: bool,
        /// Its draw depth can be changed.
        pub depth_editing: bool,
        /// It can be mirrored.
        pub flipping: bool,
        /// Tags it may not cover.
        pub not_over: String,
    }
}

/// The state of one component.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // The names are the component names of the data format.
pub enum ComponentState {
    Pickable(u16),
    Holdable(HoldableState),
    Wearable(WearableState),
    Door(DoorState),
    Planter(PlanterState),
    /// Docked to a port, or not docked.
    DockingPort(Option<DockedTo>),
    GeneticMaterial(GeneticState),
    Growable(GrowableState),
    /// Seconds of work until it comes off the wall.
    LevelResource(f32),
    ItemLabel(String),
    /// Switched on.
    LightComponent(bool),
    Controller(ControllerState),
    Deconstructor(DeconstructorState),
    Engine(EngineState),
    Fabricator(FabricatorState),
    Pump(PumpState),
    Reactor(ReactorState),
    Steering(SteeringState),
    /// Active with these settings, or passive.
    Sonar(Option<SonarState>),
    PowerContainer(BatteryState),
    PowerDistributor(DistributorState),
    /// Switched on.
    RelayComponent(bool),
    /// `None`: an event without data.
    Projectile(Option<ProjectileState>),
    Repairable(RepairableState),
    /// The ends, or `None` if it snapped.
    Rope(Option<RopeEnds>),
    /// Seconds scanned.
    Scanner(f32),
    /// Which button was pressed.
    ButtonTerminal(i32),
    /// The operation and its data (`net-entity-events.md` §9.4), as raw bytes.
    CircuitBox(BoxNews),
    ConnectionPanel(PanelState),
    /// The selected connection.
    ConnectionSelector(i32),
    CustomInterface(Vec<InterfaceValue>),
    MemoryComponent(String),
    Terminal(String),
    WifiComponent(WifiState),
    Wire(WireNodes),
    SwappableProsthetic(ProstheticState),
    /// The current force fluctuation.
    TriggerComponent(Fraction),
    /// The user.
    ElectricalDischarger(u16),
    /// The linked character.
    LinkedController(u16),
    Turret(TurretState),
    ResourceGenerator(GeneratorState),
    InfestableVent(VentState),
    LaunchButton(LaunchButtonState),
    /// The range of the line.
    LineDrawer(f32),
    LinkTool(LinkChange),
    PropelledProjectile(PropelledState),
    Singularity(SingularityState),
    SingularityReactor(SingularityReactorState),
    TurretControlPanel(TurretPanelState),
    /// The event (0 purchase, 1 reclaim, 2 reclaimed) and its data, as raw bytes.
    ItemCatalog(Vec<u8>),
    ItemCatalogBlueprint(BlueprintState),
}

impl ComponentState {
    /// An empty state of the given kind, to be filled by a reader; `None` for a silent component.
    fn blank(kind: &ComponentKind) -> Option<Self> {
        use ComponentKind as K;
        Some(match kind {
            K::Silent => return None,
            K::Pickable => Self::Pickable(0),
            K::Holdable => Self::Holdable(HoldableState::default()),
            K::Wearable => Self::Wearable(WearableState::default()),
            K::Door => Self::Door(DoorState::default()),
            K::Planter => Self::Planter(PlanterState::default()),
            K::DockingPort => Self::DockingPort(None),
            K::GeneticMaterial => Self::GeneticMaterial(GeneticState::default()),
            K::Growable { .. } => Self::Growable(GrowableState::default()),
            K::LevelResource => Self::LevelResource(0.0),
            K::ItemLabel => Self::ItemLabel(String::new()),
            K::LightComponent => Self::LightComponent(false),
            K::Controller => Self::Controller(ControllerState::default()),
            K::Deconstructor => Self::Deconstructor(DeconstructorState::default()),
            K::Engine => Self::Engine(EngineState::default()),
            K::Fabricator => Self::Fabricator(FabricatorState::default()),
            K::Pump => Self::Pump(PumpState::default()),
            K::Reactor => Self::Reactor(ReactorState::default()),
            K::Steering => Self::Steering(SteeringState::default()),
            K::Sonar => Self::Sonar(None),
            K::PowerContainer => Self::PowerContainer(BatteryState::default()),
            K::PowerDistributor { .. } => Self::PowerDistributor(DistributorState {
                group: 0,
                change: DistributorChange::Ratio(0),
            }),
            K::RelayComponent => Self::RelayComponent(false),
            K::Projectile => Self::Projectile(None),
            K::Repairable => Self::Repairable(RepairableState::default()),
            K::Rope => Self::Rope(None),
            K::Scanner => Self::Scanner(0.0),
            K::ButtonTerminal { .. } => Self::ButtonTerminal(0),
            K::CircuitBox => Self::CircuitBox(BoxNews::WiresRemoved(Vec::new())),
            K::ConnectionPanel => Self::ConnectionPanel(PanelState::default()),
            K::ConnectionSelector => Self::ConnectionSelector(0),
            K::CustomInterface(_) => Self::CustomInterface(Vec::new()),
            K::MemoryComponent => Self::MemoryComponent(String::new()),
            K::Terminal => Self::Terminal(String::new()),
            K::WifiComponent => Self::WifiComponent(WifiState::default()),
            K::Wire => Self::Wire(WireNodes::default()),
            K::SwappableProsthetic => Self::SwappableProsthetic(ProstheticState::default()),
            K::TriggerComponent => Self::TriggerComponent(Quant(0.0)),
            K::ElectricalDischarger => Self::ElectricalDischarger(0),
            K::LinkedController => Self::LinkedController(0),
            K::Turret => Self::Turret(TurretState::default()),
            K::ResourceGenerator => Self::ResourceGenerator(GeneratorState::default()),
            K::InfestableVent => Self::InfestableVent(VentState::default()),
            K::LaunchButton => Self::LaunchButton(LaunchButtonState::default()),
            K::LineDrawer => Self::LineDrawer(0.0),
            K::LinkTool => Self::LinkTool(LinkChange::default()),
            K::PropelledProjectile => Self::PropelledProjectile(PropelledState::default()),
            K::Singularity => Self::Singularity(SingularityState::default()),
            K::SingularityReactor => Self::SingularityReactor(SingularityReactorState::default()),
            K::TurretControlPanel => Self::TurretControlPanel(TurretPanelState::default()),
            K::ItemCatalog => Self::ItemCatalog(Vec::new()),
            K::ItemCatalogBlueprint => Self::ItemCatalogBlueprint(BlueprintState::default()),
        })
    }

    fn code<C: Codec>(&mut self, kind: &ComponentKind, c: &mut C) -> NetResult<()> {
        match self {
            Self::Pickable(v) | Self::ElectricalDischarger(v) | Self::LinkedController(v) => {
                c.u16(v)
            }
            Self::Holdable(s) => s.code(c),
            Self::Wearable(s) => s.code(c),
            Self::Door(s) => s.code(c),
            Self::Planter(s) => s.code(c),
            Self::DockingPort(s) => s.code(c),
            Self::GeneticMaterial(s) => s.code(c),
            Self::Growable(s) => {
                let ComponentKind::Growable { maximum_vines } = kind else {
                    return Err(mismatch(kind));
                };
                s.code(*maximum_vines, c)
            }
            Self::LevelResource(v) | Self::Scanner(v) | Self::LineDrawer(v) => c.f32(v),
            Self::ItemLabel(v) | Self::MemoryComponent(v) | Self::Terminal(v) => c.string(v),
            Self::LightComponent(v) | Self::RelayComponent(v) => c.bool(v),
            Self::Controller(s) => s.code(c),
            Self::Deconstructor(s) => s.code(c),
            Self::Engine(s) => s.code(c),
            Self::Fabricator(s) => s.code(c),
            Self::Pump(s) => s.code(c),
            Self::Reactor(s) => s.code(c),
            Self::Steering(s) => s.code(c),
            Self::Sonar(s) => s.code(c),
            Self::PowerContainer(s) => s.code(c),
            Self::PowerDistributor(s) => {
                let ComponentKind::PowerDistributor { groups } = kind else {
                    return Err(mismatch(kind));
                };
                s.code(*groups, c)
            }
            Self::Projectile(s) => s.code(c),
            Self::Repairable(s) => s.code(c),
            Self::Rope(ends) => {
                // The flag says "snapped", the opposite of "there are ends".
                let mut snapped = ends.is_none();
                c.bool(&mut snapped)?;
                if C::READING {
                    *ends = (!snapped).then(RopeEnds::default);
                }
                match ends {
                    Some(e) => e.code(c),
                    None => Ok(()),
                }
            }
            Self::ButtonTerminal(v) => {
                let ComponentKind::ButtonTerminal { signals } = kind else {
                    return Err(mismatch(kind));
                };
                c.ranged_i32(v, 0, (*signals).max(1) - 1)
            }
            Self::CircuitBox(news) => news.code(c),
            Self::ItemCatalog(bytes) => rest(bytes, c),
            Self::ConnectionPanel(s) => s.code(c),
            Self::ConnectionSelector(v) => c.ranged_i32(v, 0, 255),
            Self::CustomInterface(values) => {
                let ComponentKind::CustomInterface(inputs) = kind else {
                    return Err(mismatch(kind));
                };
                if C::READING {
                    *values = inputs
                        .iter()
                        .map(|i| match i {
                            InterfaceInput::Text => InterfaceValue::Text(String::new()),
                            InterfaceInput::Button => InterfaceValue::Button {
                                user: 0,
                                pressed: false,
                            },
                            InterfaceInput::TickBox => InterfaceValue::TickBox(false),
                        })
                        .collect();
                }
                values.iter_mut().try_for_each(|v| match v {
                    InterfaceValue::Text(t) => c.string(t),
                    InterfaceValue::Button { user, pressed } => {
                        c.u16(user)?;
                        c.bool(pressed)
                    }
                    InterfaceValue::TickBox(on) => c.bool(on),
                })
            }
            Self::WifiComponent(s) => s.code(c),
            Self::Wire(s) => s.code(c),
            Self::SwappableProsthetic(s) => s.code(c),
            Self::TriggerComponent(v) => v.code(c),
            Self::Turret(s) => s.code(c),
            Self::ResourceGenerator(s) => s.code(c),
            Self::InfestableVent(s) => s.code(c),
            Self::LaunchButton(s) => s.code(c),
            Self::LinkTool(s) => s.code(c),
            Self::PropelledProjectile(s) => s.code(c),
            Self::Singularity(s) => s.code(c),
            Self::SingularityReactor(s) => s.code(c),
            Self::TurretControlPanel(s) => s.code(c),
            Self::ItemCatalogBlueprint(s) => s.code(c),
        }
    }
}

pub(crate) fn mismatch(kind: &ComponentKind) -> NetError {
    NetError::Malformed(format!("the state does not belong to a {kind:?}"))
}

/// The rest of a body as bytes, the last one zero-filled.
pub(crate) fn rest<C: Codec>(bytes: &mut Vec<u8>, c: &mut C) -> NetResult<()> {
    if C::READING {
        bytes.clear();
        while c.bits_left() >= 8 {
            let mut b = 0;
            c.u8(&mut b)?;
            bytes.push(b);
        }
        Ok(())
    } else {
        bytes.iter_mut().try_for_each(|b| c.u8(b))
    }
}

/// The items in one inventory slot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotItems(pub Vec<u16>);

impl Wire for SlotItems {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_ranged(&mut self.0, MAX_STACK, 16, c)
    }
}

/// The contents of a range of inventory slots (items and characters alike).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InventorySlots {
    /// The first slot.
    pub start: u8,
    /// The slots from there on.
    pub slots: Vec<SlotItems>,
}

impl InventorySlots {
    /// Reads the slots as a client asks for them.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let mut slots = Self::default();
        slots.code(&mut ReadCodec(r))?;
        Ok(slots)
    }

    /// Writes the slots as a client asks for them.
    pub fn write(&self, w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(&mut WriteCodec(w))
    }
}

impl Wire for InventorySlots {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut end = self.start.saturating_add(self.slots.len() as u8);
        c.u8(&mut self.start)?;
        c.u8(&mut end)?;
        let count = usize::from(end.saturating_sub(self.start));
        list(&mut self.slots, count, 6, c)
    }
}

wire_struct! {
    /// A status effect to run.
    pub struct RunEffect {
        /// The trigger (`ActionType`).
        pub action: Int<0, LAST_ACTION_TYPE>,
        /// The component whose effects run (255 = the item's).
        pub component: u8,
        /// The target character (0 = none).
        pub character: u16,
        /// The target limb (255 = none).
        pub limb: u8,
        /// The entity it was used on (0 = none).
        pub use_target: u16,
        /// Where, if not at the item.
        pub position: Option<[f32; 2]>,
    }
}

wire_struct! {
    /// A line an item says.
    pub struct SaidMessage {
        /// The message.
        pub text: String,
        /// Over the radio.
        pub radio: bool,
        /// The client that does not see it (0 = none).
        pub ignored_client: u8,
    }
}

/// An upgrade put on an item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UpgradeState {
    /// The upgrade.
    pub identifier: String,
    /// Its level.
    pub level: u8,
    /// Per target: the original values of the changed properties.
    pub targets: Vec<PropertyValues>,
}

/// The original values of an upgrade target's properties.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PropertyValues(pub Vec<f32>);

impl Wire for PropertyValues {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_u8(&mut self.0, 32, c)
    }
}

impl Wire for UpgradeState {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.string(&mut self.identifier)?;
        c.u8(&mut self.level)?;
        list_u8(&mut self.targets, 8, c)
    }
}

/// An item event (`net-entity-events.md` §4).
#[derive(Debug, Clone, PartialEq)]
pub enum ItemEvent {
    /// A component's state.
    Component {
        /// The component's index.
        index: i32,
        /// Its state.
        state: ComponentState,
    },
    /// The contents of a container.
    Inventory {
        /// The container component's index.
        index: i32,
        /// The newest event when this was written: a reader waits until it has seen that one, so
        /// that the items exist.
        after_event: u16,
        /// The slots.
        slots: InventorySlots,
    },
    /// A changed property (§9.3).
    ChangeProperty(PropertyChange),
    /// The condition.
    Status {
        /// Sent while the round loads (no broken-item effects).
        loading_round: bool,
        /// The condition.
        condition: f32,
    },
    /// The campaign interaction offered; `None`: not for this client.
    CampaignInteraction(Option<u8>),
    /// Status effects to run.
    ApplyStatusEffect(RunEffect),
    /// An upgrade.
    Upgrade(UpgradeState),
    /// Talent stats: a [NetworkSerialize] list, raw.
    ItemStat(Vec<u8>),
    /// A dropped stack.
    DroppedStack(Vec<u16>),
    /// Highlighting: `None`: not for this client; `Some(None)`: switched off.
    SetHighlight(Option<Option<[u8; 4]>>),
    /// Exchanged for another item.
    Swap {
        /// The new item's id.
        new_id: u16,
        /// Its prefab's uint identifier.
        prefab: u32,
    },
    /// Mirrored.
    Flip {
        /// Horizontally.
        x: bool,
        /// Vertically.
        y: bool,
    },
    /// Says something.
    Say(SaidMessage),
}

impl ItemEvent {
    /// The wire number of the event type.
    #[must_use]
    pub fn event_type(&self) -> i32 {
        match self {
            Self::Component { .. } => 0,
            Self::Inventory { .. } => 1,
            Self::ChangeProperty(_) => 3,
            Self::Status { .. } => 5,
            Self::CampaignInteraction(_) => 6,
            Self::ApplyStatusEffect(_) => 7,
            Self::Upgrade(_) => 8,
            Self::ItemStat(_) => 9,
            Self::DroppedStack(_) => 10,
            Self::SetHighlight(_) => 11,
            Self::Swap { .. } => 12,
            Self::Flip { .. } => 13,
            Self::Say(_) => 14,
        }
    }

    /// Whether the body of an event says that the item has become another one. For that nobody needs
    /// to know what the item was.
    #[must_use]
    pub fn is_swap(body: &[u8]) -> bool {
        let mut event_type = 0;
        let read =
            ReadCodec(&mut BitReader::new(body)).ranged_i32(&mut event_type, 0, LAST_EVENT_TYPE);
        read.is_ok() && event_type == 12
    }

    fn blank(event_type: i32) -> NetResult<Self> {
        Ok(match event_type {
            0 => Self::Component {
                index: 0,
                state: ComponentState::Pickable(0),
            },
            1 => Self::Inventory {
                index: 0,
                after_event: 0,
                slots: InventorySlots::default(),
            },
            3 => Self::ChangeProperty(PropertyChange::default()),
            5 => Self::Status {
                loading_round: false,
                condition: 0.0,
            },
            6 => Self::CampaignInteraction(None),
            7 => Self::ApplyStatusEffect(RunEffect::default()),
            8 => Self::Upgrade(UpgradeState::default()),
            9 => Self::ItemStat(Vec::new()),
            10 => Self::DroppedStack(Vec::new()),
            11 => Self::SetHighlight(None),
            12 => Self::Swap {
                new_id: 0,
                prefab: 0,
            },
            13 => Self::Flip { x: false, y: false },
            14 => Self::Say(SaidMessage::default()),
            n => {
                return Err(NetError::Malformed(format!(
                    "a server does not send item events of type {n}"
                )));
            }
        })
    }

    fn code<C: Codec>(&mut self, layout: &ItemLayout, c: &mut C) -> NetResult<()> {
        let mut event_type = self.event_type();
        c.ranged_i32(&mut event_type, 0, LAST_EVENT_TYPE)?;
        if C::READING {
            *self = Self::blank(event_type)?;
        }
        match self {
            Self::Component { index, state } => {
                layout.code_component(index, c)?;
                let kind = usize::try_from(*index)
                    .ok()
                    .and_then(|i| layout.components.get(i))
                    .ok_or_else(|| {
                        NetError::Malformed(format!("the item has no component {index}"))
                    })?;
                if C::READING {
                    *state = ComponentState::blank(kind).ok_or_else(|| {
                        NetError::Malformed(format!("component {index} sends no state"))
                    })?;
                }
                state.code(kind, c)
            }
            Self::Inventory {
                index,
                after_event,
                slots,
            } => {
                layout.code_component(index, c)?;
                c.u16(after_event)?;
                slots.code(c)
            }
            Self::ChangeProperty(change) => change.code(layout, false, c),
            Self::ItemStat(bytes) => rest(bytes, c),
            Self::Status {
                loading_round,
                condition,
            } => {
                c.bool(loading_round)?;
                c.f32(condition)
            }
            Self::CampaignInteraction(v) => v.code(c),
            Self::ApplyStatusEffect(v) => {
                if !C::READING {
                    layout.translate_byte(&mut v.component, false)?;
                }
                v.code(c)?;
                if C::READING {
                    layout.translate_byte(&mut v.component, true)?;
                }
                Ok(())
            }
            Self::Upgrade(v) => v.code(c),
            Self::DroppedStack(items) => list_ranged(items, MAX_STACK, 16, c),
            Self::SetHighlight(v) => v.code(c),
            Self::Swap { new_id, prefab } => {
                c.u16(new_id)?;
                c.u32(prefab)
            }
            Self::Flip { x, y } => {
                c.bool(x)?;
                c.bool(y)
            }
            Self::Say(v) => v.code(c),
        }
    }

    /// Reads an event body of an item with the given layout.
    pub fn read(layout: &ItemLayout, r: &mut BitReader) -> NetResult<Self> {
        let mut event = Self::Flip { x: false, y: false };
        event.code(layout, &mut ReadCodec(r))?;
        Ok(event)
    }

    /// Writes the event body.
    pub fn write(&self, layout: &ItemLayout, w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(layout, &mut WriteCodec(w))
    }
}

#[cfg(test)]
mod tests {
    use abyssal_content::prefabs::TextureContext;
    use abyssal_content::prefabs::item::parse_item;

    use super::*;

    fn layout(kinds: &[ComponentKind]) -> ItemLayout {
        ItemLayout {
            components: kinds.to_vec(),
            numbers: Vec::new(),
            names: Vec::new(),
        }
    }

    /// Writes and reads an event back, and reads every truncated prefix without a panic.
    fn round_trip(layout: &ItemLayout, event: &ItemEvent) {
        let mut w = BitWriter::new();
        event.write(layout, &mut w).expect("writes");
        let bits = w.len_bits();
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(&ItemEvent::read(layout, &mut r).expect("reads"), event);
        assert_eq!(r.bit_position(), bits, "{event:?}");
        for len in 0..bytes.len() {
            let _ = ItemEvent::read(layout, &mut BitReader::new(&bytes[..len]));
        }
    }

    #[test]
    fn every_component_kind_round_trips_its_blank_state() {
        use ComponentKind as K;
        let kinds = [
            K::Pickable,
            K::Holdable,
            K::Wearable,
            K::Door,
            K::Planter,
            K::DockingPort,
            K::GeneticMaterial,
            K::Growable { maximum_vines: 32 },
            K::LevelResource,
            K::ItemLabel,
            K::LightComponent,
            K::Controller,
            K::Deconstructor,
            K::Engine,
            K::Fabricator,
            K::Pump,
            K::Steering,
            K::Sonar,
            K::PowerContainer,
            K::PowerDistributor { groups: 3 },
            K::RelayComponent,
            K::Projectile,
            K::Repairable,
            K::Rope,
            K::Scanner,
            K::ButtonTerminal { signals: 4 },
            K::CircuitBox,
            K::ConnectionPanel,
            K::ConnectionSelector,
            K::MemoryComponent,
            K::Terminal,
            K::WifiComponent,
            K::Wire,
            K::SwappableProsthetic,
            K::TriggerComponent,
            K::ElectricalDischarger,
            K::LinkedController,
            K::Turret,
            K::ResourceGenerator,
            K::InfestableVent,
            K::LaunchButton,
            K::LineDrawer,
            K::LinkTool,
            K::PropelledProjectile,
            K::Singularity,
            K::TurretControlPanel,
            K::ItemCatalogBlueprint,
        ];
        let layout = layout(&kinds);
        for (i, kind) in kinds.iter().enumerate() {
            let state = ComponentState::blank(kind).expect("has a state");
            // A mode of the wrong range would not come back; all blanks are in range.
            round_trip(
                &layout,
                &ItemEvent::Component {
                    index: i as i32,
                    state,
                },
            );
        }
    }

    #[test]
    fn filled_states_round_trip() {
        let layout = layout(&[
            ComponentKind::Growable { maximum_vines: 32 },
            ComponentKind::Steering,
            ComponentKind::Projectile,
            ComponentKind::ConnectionPanel,
            ComponentKind::CustomInterface(vec![
                InterfaceInput::Text,
                InterfaceInput::Button,
                InterfaceInput::TickBox,
            ]),
            ComponentKind::Rope,
            ComponentKind::Reactor,
        ]);
        let states = [
            ComponentState::Growable(GrowableState {
                health: Quant(1.0),
                chunk: Some(VineChunk {
                    offset: 4,
                    grow_immediately: true,
                    vines: vec![VineState::default(); 3],
                }),
            }),
            ComponentState::Steering(SteeringState {
                docking_clicked: true,
                user: 7,
                mode: SteeringMode::Maintain([1.5, -2.5]),
            }),
            ComponentState::Projectile(Some(ProjectileState {
                launch: Some(ProjectileLaunch {
                    user: 3,
                    spread_counter: 9,
                    ..ProjectileLaunch::default()
                }),
                stuck: Some(ProjectileStuck {
                    target: StickTarget::Limb(44, 2),
                    ..ProjectileStuck::default()
                }),
            })),
            ComponentState::ConnectionPanel(PanelState {
                user: 1,
                connections: vec![vec![5, 6], vec![], vec![7]],
                disconnected: vec![8],
            }),
            ComponentState::CustomInterface(vec![
                InterfaceValue::Text("50".to_owned()),
                InterfaceValue::Button {
                    user: 2,
                    pressed: true,
                },
                InterfaceValue::TickBox(true),
            ]),
            ComponentState::Rope(Some(RopeEnds {
                target: 1,
                source: 2,
                limb: 3,
            })),
            ComponentState::Reactor(ReactorState {
                power_on: true,
                temperature: Quant(100.0),
                boost: Quant(-25.0),
                ..ReactorState::default()
            }),
        ];
        for (i, state) in states.into_iter().enumerate() {
            round_trip(
                &layout,
                &ItemEvent::Component {
                    index: i as i32,
                    state,
                },
            );
        }
    }

    #[test]
    fn item_level_events_round_trip() {
        let layout = layout(&[ComponentKind::Silent, ComponentKind::Holdable]);
        for event in [
            ItemEvent::Inventory {
                index: 1,
                after_event: 900,
                slots: InventorySlots {
                    start: 2,
                    slots: vec![SlotItems(vec![10, 11]), SlotItems(vec![])],
                },
            },
            ItemEvent::Status {
                loading_round: true,
                condition: 12.5,
            },
            ItemEvent::CampaignInteraction(Some(5)),
            ItemEvent::CampaignInteraction(None),
            ItemEvent::ApplyStatusEffect(RunEffect {
                action: Int(31),
                component: 255,
                position: Some([1.0, 2.0]),
                ..RunEffect::default()
            }),
            ItemEvent::Upgrade(UpgradeState {
                identifier: "test".to_owned(),
                level: 2,
                targets: vec![PropertyValues(vec![1.0, 2.0]), PropertyValues(vec![])],
            }),
            ItemEvent::DroppedStack(vec![1, 2, 3]),
            ItemEvent::SetHighlight(Some(Some([1, 2, 3, 4]))),
            ItemEvent::SetHighlight(Some(None)),
            ItemEvent::Swap {
                new_id: 9,
                prefab: 77,
            },
            ItemEvent::Flip { x: true, y: false },
            ItemEvent::Say(SaidMessage {
                text: "hello".to_owned(),
                radio: true,
                ignored_client: 1,
            }),
        ] {
            round_trip(&layout, &event);
        }
    }

    /// The suit a player gets who comes back into the round: two lights in the sprite of its helmet
    /// make five numbers of four components, and so three bits.
    #[test]
    fn lights_of_a_worn_sprite_are_counted_again() {
        let parse = |xml: &str| {
            let doc = abyssal_xml::Document::parse(xml).expect("well-formed");
            let none = |_: &str| -> Option<std::path::PathBuf> { None };
            let ctx = TextureContext {
                folder: "",
                resolve: &none,
            };
            parse_item(&doc.root, "suit".to_owned(), ctx)
        };
        let prefab = parse(
            r#"<Item identifier="suit"><Wearable slots="OuterClothes">
                 <sprite limb="Head" texture="a.png"><LightComponent/><LightComponent/></sprite>
               </Wearable><Holdable/></Item>"#,
        );
        let layout = ItemLayout::from_prefab(&prefab);
        assert_eq!(layout.components.len(), 4);
        assert_eq!(layout.numbers, [0, 0, 1, 2, 3]);
        // What an original server sends: both lights are on.
        for (byte, index) in [(0x80, 0), (0xA0, 1)] {
            let event = ItemEvent::Component {
                index,
                state: ComponentState::LightComponent(true),
            };
            let read = ItemEvent::read(&layout, &mut BitReader::new(&[byte]));
            assert_eq!(read, Ok(event.clone()));
            let mut w = BitWriter::new();
            event.write(&layout, &mut w).expect("writes");
            assert_eq!(w.finish(), [byte]);
        }
        round_trip(
            &layout,
            &ItemEvent::Component {
                index: 3,
                state: ComponentState::Holdable(HoldableState::default()),
            },
        );
        // Number 5 of 5.
        assert!(ItemEvent::read(&layout, &mut BitReader::new(&[0x50, 0, 0])).is_err());
        // Everywhere else the numbers are the places.
        let one = r#"<Item identifier="lamp"><LightComponent/><Holdable/></Item>"#;
        assert!(numbers(&parse(one)).is_empty());
    }

    #[test]
    fn a_component_that_sends_nothing_or_is_missing_is_an_error() {
        let layout = layout(&[
            ComponentKind::Silent,
            ComponentKind::Door,
            ComponentKind::Door,
        ]);
        // Type 0, component 0; then component 3 of 3 (the two bits allow it).
        for body in [[0x00, 0, 0], [0x30, 0, 0]] {
            assert!(ItemEvent::read(&layout, &mut BitReader::new(&body)).is_err());
        }
    }
}
