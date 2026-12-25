// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a client asks of an item component: the wire form, and how the client notices that its
//! player wants something.
//!
//! Rules: `docs/specs/net-entity-events.md` §13.

use abyssal_sim::sim::net::{NetAction, PlanterWork};
use abyssal_sim::{EntityId, Simulation};

use super::read::{action_to_wire, panel_to_wire};
use super::{component_state, component_state_part};
use crate::bitstream::{BitReader, BitWriter};
use crate::circuit_box::BoxWish;
use crate::codec::{Codec, Fraction16, Int, Quant, ReadCodec, Wire, WriteCodec, wire_struct};
use crate::error::{NetError, NetResult};
use crate::item_events::*;

/// The largest batch a fabricator makes.
const MOST_ITEMS: i32 = 99;

wire_struct! {
    /// Put the item in hand on a wall.
    pub struct AttachRequest {
        /// Where (sim units, in the coordinates of the character's submarine).
        pub position: [f32; 2],
        /// The draw depth, for items that let the player choose it.
        pub sprite_depth: f32,
        /// Mirrored, for items that let the player choose it.
        pub flipped: bool,
    }
}

/// Work at a planter.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum PlanterRequest {
    /// Uproot a plant, or plant the seed in hand.
    #[default]
    Uproot,
    /// Plant this seed.
    Plant(u16),
    /// The wanted water level, in percent.
    Settings(Quant<0, 100, 16>),
    /// Empty it.
    Empty,
}

impl Wire for PlanterRequest {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut kind = match self {
            Self::Uproot => 0u8,
            Self::Plant(_) => 1,
            Self::Settings(_) => 2,
            Self::Empty => 3,
        };
        c.u8(&mut kind)?;
        if C::READING {
            *self = match kind {
                0 => Self::Uproot,
                1 => Self::Plant(0),
                2 => Self::Settings(Quant(0.0)),
                3 => Self::Empty,
                n => return Err(NetError::Malformed(format!("unknown planter work {n}"))),
            };
        }
        match self {
            Self::Uproot | Self::Empty => Ok(()),
            Self::Plant(seed) => c.u16(seed),
            Self::Settings(level) => level.code(c),
        }
    }
}

wire_struct! {
    /// Start or stop a fabricator.
    pub struct FabricatorRequest {
        /// The recipe's hash; 0 stops.
        pub recipe: u32,
        /// How many.
        pub amount: Int<1, MOST_ITEMS>,
    }
}

wire_struct! {
    /// Set a pump.
    pub struct PumpRequest {
        /// The flow in tenths of the maximum.
        pub flow: Int<-10, 10>,
        /// Switched on.
        pub active: bool,
    }
}

wire_struct! {
    /// Set a reactor.
    pub struct ReactorRequest {
        /// Automatic temperature control.
        pub auto_temp: bool,
        /// Switched on.
        pub power_on: bool,
        /// The wanted fission rate, in percent.
        pub fission: Quant<0, 100, 8>,
        /// The wanted turbine output, in percent.
        pub turbine: Quant<0, 100, 8>,
        /// The temperature boost.
        pub boost: Quant<-25, 25, 8>,
    }
}

wire_struct! {
    /// Set a singularity reactor (Home & Harbor).
    pub struct SingularityReactorRequest {
        /// Automatic control.
        pub auto: bool,
        /// Switched on.
        pub power_on: bool,
        /// The wanted feeding rate, in percent.
        pub feeding: Quant<0, 100, 8>,
        /// The wanted containment rate, in percent.
        pub containment: Quant<0, 100, 8>,
        /// The amplitude of the containment field.
        pub amplitude: Fraction16,
        /// The offset of the containment field.
        pub offset: Quant<-1, 1, 16>,
        /// How far the field is off, as the client sees it.
        pub match_error: Fraction16,
    }
}

/// How a navigation terminal shall steer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SteeringWish {
    /// By hand, with this input.
    Manual([f32; 2]),
    /// The autopilot holds a position.
    Maintain([f32; 2]),
    /// The autopilot goes to an end of the level.
    Destination {
        /// To the start, else to the end.
        to_start: bool,
    },
}

/// Set a navigation terminal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteeringRequest {
    /// The docking button is pressed.
    pub docking_clicked: bool,
    /// How to steer.
    pub mode: SteeringWish,
}

impl Default for SteeringRequest {
    fn default() -> Self {
        Self {
            docking_clicked: false,
            mode: SteeringWish::Manual([0.0; 2]),
        }
    }
}

impl Wire for SteeringRequest {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut auto = !matches!(self.mode, SteeringWish::Manual(_));
        c.bool(&mut auto)?;
        c.bool(&mut self.docking_clicked)?;
        if auto {
            let mut hold = matches!(self.mode, SteeringWish::Maintain(_));
            c.bool(&mut hold)?;
            if C::READING {
                self.mode = if hold {
                    SteeringWish::Maintain([0.0; 2])
                } else {
                    SteeringWish::Destination { to_start: false }
                };
            }
        } else if C::READING {
            self.mode = SteeringWish::Manual([0.0; 2]);
        }
        match &mut self.mode {
            SteeringWish::Manual(v) | SteeringWish::Maintain(v) => v.code(c),
            SteeringWish::Destination { to_start } => c.bool(to_start),
        }
    }
}

wire_struct! {
    /// Work on a device.
    pub struct RepairRequest {
        /// 0: the quick-time press below; 1 repairs, 2 sabotages, 3 tinkers.
        pub action: Int<0, 3>,
        /// The quick-time press came in time.
        pub success: bool,
    }
}

/// One element of a custom interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterfaceWish {
    /// The text of a field.
    Text(String),
    /// Its button is pressed now.
    Button(bool),
    /// The state of a tick box.
    TickBox(bool),
}

/// Change the wires of a panel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelRequest {
    /// Per connection: its wires' items.
    pub connections: Vec<Vec<u16>>,
    /// Loose wires in the panel.
    pub disconnected: Vec<u16>,
}

wire_struct! {
    /// Turn or press a turret control panel (Home & Harbor).
    pub struct TurretPanelRequest {
        /// The knob, in degrees.
        pub rotation: f32,
        /// The firing button is down.
        pub firing: bool,
        /// The knob was turned.
        pub turned: bool,
    }
}

wire_struct! {
    /// Change the conversions of a resource maker (Home & Harbor).
    pub struct GeneratorRequest {
        /// Hashes of the conversions switched on.
        pub enabled: Hashes,
        /// Hashes of the conversions switched off.
        pub disabled: Hashes,
    }
}

/// Hashes behind a variable-length count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hashes(pub Vec<u32>);

impl Wire for Hashes {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut count = self.0.len() as u32;
        c.var_u32(&mut count)?;
        crate::codec::list(&mut self.0, count as usize, 32, c)
    }
}

/// What a client asks of one component.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // The names are the component names of the data format.
pub enum ComponentRequest {
    Holdable(AttachRequest),
    Planter(PlanterRequest),
    /// Dock to outposts by itself: 0 not asked, 1 yes, 2 no.
    DockingPort(u8),
    /// Switched on.
    Deconstructor(bool),
    /// The wanted force in tenths of the maximum.
    Engine(Int<-10, 10>),
    Fabricator(FabricatorRequest),
    Pump(PumpRequest),
    Reactor(ReactorRequest),
    Steering(SteeringRequest),
    /// Active with these settings, or passive.
    Sonar(Option<SonarState>),
    /// The recharge speed in tenths of the maximum.
    PowerContainer(Int<0, 10>),
    PowerDistributor(DistributorState),
    Repairable(RepairRequest),
    /// Which button.
    ButtonTerminal(i32),
    CircuitBox(BoxWish),
    ConnectionPanel(PanelRequest),
    CustomInterface(Vec<InterfaceWish>),
    /// The typed line.
    Terminal(String),
    WifiComponent(WifiState),
    /// How many nodes the wire has now, and the last of them.
    Wire(u8, Option<[f32; 2]>),
    /// The wanted mode.
    SwappableProsthetic(i32),
    ResourceGenerator(GeneratorRequest),
    /// Launch, else open the lid.
    LaunchButton(bool),
    /// The range of the line.
    LineDrawer(f32),
    LinkTool(LinkChange),
    SingularityReactor(SingularityReactorRequest),
    TurretControlPanel(TurretPanelRequest),
    /// Raw bytes.
    ItemCatalog(Vec<u8>),
}

impl ComponentRequest {
    /// An empty request for a kind of component; `None` if nothing can be asked of it.
    fn blank(kind: &ComponentKind) -> Option<Self> {
        use ComponentKind as K;
        Some(match kind {
            K::Holdable => Self::Holdable(AttachRequest::default()),
            K::Planter => Self::Planter(PlanterRequest::default()),
            K::DockingPort => Self::DockingPort(0),
            K::Deconstructor => Self::Deconstructor(false),
            K::Engine => Self::Engine(Int(0)),
            K::Fabricator => Self::Fabricator(FabricatorRequest::default()),
            K::Pump => Self::Pump(PumpRequest::default()),
            K::Reactor => Self::Reactor(ReactorRequest::default()),
            K::Steering => Self::Steering(SteeringRequest::default()),
            K::Sonar => Self::Sonar(None),
            K::PowerContainer => Self::PowerContainer(Int(0)),
            K::PowerDistributor { .. } => Self::PowerDistributor(DistributorState {
                group: 0,
                change: DistributorChange::Ratio(0),
            }),
            K::Repairable => Self::Repairable(RepairRequest::default()),
            K::ButtonTerminal { .. } => Self::ButtonTerminal(0),
            K::CircuitBox => Self::CircuitBox(BoxWish::RemoveWires(Vec::new())),
            K::ConnectionPanel => Self::ConnectionPanel(PanelRequest::default()),
            K::CustomInterface(inputs) => Self::CustomInterface(
                inputs
                    .iter()
                    .map(|i| match i {
                        InterfaceInput::Text => InterfaceWish::Text(String::new()),
                        InterfaceInput::Button => InterfaceWish::Button(false),
                        InterfaceInput::TickBox => InterfaceWish::TickBox(false),
                    })
                    .collect(),
            ),
            K::Terminal => Self::Terminal(String::new()),
            K::WifiComponent => Self::WifiComponent(WifiState::default()),
            K::Wire => Self::Wire(0, None),
            K::SwappableProsthetic => Self::SwappableProsthetic(0),
            K::ResourceGenerator => Self::ResourceGenerator(GeneratorRequest::default()),
            K::LaunchButton => Self::LaunchButton(false),
            K::LineDrawer => Self::LineDrawer(0.0),
            K::LinkTool => Self::LinkTool(LinkChange::default()),
            K::SingularityReactor => Self::SingularityReactor(SingularityReactorRequest::default()),
            K::TurretControlPanel => Self::TurretControlPanel(TurretPanelRequest::default()),
            K::ItemCatalog => Self::ItemCatalog(Vec::new()),
            _ => return None,
        })
    }

    fn code<C: Codec>(&mut self, kind: &ComponentKind, parts: i32, c: &mut C) -> NetResult<()> {
        match self {
            Self::Holdable(v) => v.code(c),
            Self::Planter(v) => v.code(c),
            Self::DockingPort(v) => c.u8(v),
            Self::Deconstructor(v) | Self::LaunchButton(v) => c.bool(v),
            Self::Engine(v) => v.code(c),
            Self::Fabricator(v) => v.code(c),
            Self::Pump(v) => v.code(c),
            Self::Reactor(v) => v.code(c),
            Self::Steering(v) => v.code(c),
            Self::Sonar(v) => v.code(c),
            Self::PowerContainer(v) => v.code(c),
            Self::PowerDistributor(v) => {
                let ComponentKind::PowerDistributor { groups } = kind else {
                    return Err(mismatch(kind));
                };
                v.code(*groups, c)
            }
            Self::Repairable(v) => v.code(c),
            Self::ButtonTerminal(v) => {
                let ComponentKind::ButtonTerminal { signals } = kind else {
                    return Err(mismatch(kind));
                };
                c.ranged_i32(v, 0, (*signals).max(1) - 1)
            }
            Self::CircuitBox(v) => v.code(c),
            Self::ItemCatalog(v) => rest(v, c),
            Self::ConnectionPanel(v) => {
                // The form of the server's state without its first field.
                let mut wires = PanelState {
                    user: 0,
                    connections: std::mem::take(&mut v.connections),
                    disconnected: std::mem::take(&mut v.disconnected),
                };
                wires.code_wires(c)?;
                (v.connections, v.disconnected) = (wires.connections, wires.disconnected);
                Ok(())
            }
            Self::CustomInterface(values) => values.iter_mut().try_for_each(|v| match v {
                InterfaceWish::Text(t) => c.string(t),
                InterfaceWish::Button(on) | InterfaceWish::TickBox(on) => c.bool(on),
            }),
            Self::Terminal(v) => c.string(v),
            Self::WifiComponent(v) => v.code(c),
            Self::Wire(count, last) => {
                c.u8(count)?;
                if C::READING {
                    *last = (*count > 0).then_some([0.0; 2]);
                }
                match last {
                    Some(p) if *count > 0 => p.code(c),
                    _ => Ok(()),
                }
            }
            Self::SwappableProsthetic(v) => c.ranged_i32(v, 0, parts.max(0)),
            Self::ResourceGenerator(v) => v.code(c),
            Self::LineDrawer(v) => c.f32(v),
            Self::LinkTool(v) => v.code(c),
            Self::SingularityReactor(v) => v.code(c),
            Self::TurretControlPanel(v) => v.code(c),
        }
    }

    /// Reads a request to a component of this kind. `parts` is the number of items a swappable
    /// prosthetic is made of (0 for everything else): the width of its field depends on it.
    pub fn read(kind: &ComponentKind, parts: i32, r: &mut BitReader) -> NetResult<Self> {
        let mut request = Self::blank(kind)
            .ok_or_else(|| NetError::Malformed(format!("nothing can be asked of a {kind:?}")))?;
        request.code(kind, parts, &mut ReadCodec(r))?;
        Ok(request)
    }

    /// Writes the request; `parts` as for [`Self::read`].
    pub fn write(&self, kind: &ComponentKind, parts: i32, w: &mut BitWriter) -> NetResult<()> {
        self.clone().code(kind, parts, &mut WriteCodec(w))
    }
}

/// The part of a component's state that a player can set, as it is in the client's own simulation.
/// `None` for components that a player can only act on in one moment ([`action_request`]).
#[must_use]
pub fn component_request(
    sim: &Simulation,
    item: EntityId,
    index: usize,
    kind: &ComponentKind,
) -> Option<ComponentRequest> {
    use ComponentKind as K;
    use ComponentRequest as R;
    use ComponentState as S;
    // Decided before anything is read: most components cannot be set.
    if !matches!(
        kind,
        K::Planter
            | K::Engine
            | K::Pump
            | K::Reactor
            | K::Steering
            | K::Sonar
            | K::PowerContainer
            | K::PowerDistributor { .. }
            | K::CustomInterface(_)
            | K::WifiComponent
            | K::ResourceGenerator
            | K::SingularityReactor
            | K::TurretControlPanel
    ) {
        return None;
    }
    settable(component_state(sim, item, index, kind)?).or_else(|| {
        // The first part of a distributor is a name; both can be set.
        match component_state_part(sim, item, index, kind, 0)? {
            S::PowerDistributor(d) => Some(R::PowerDistributor(d)),
            _ => None,
        }
    })
}

/// What a player can set of a state.
#[must_use]
pub fn settable(state: ComponentState) -> Option<ComponentRequest> {
    use ComponentRequest as R;
    use ComponentState as S;
    Some(match state {
        S::Planter(s) => R::Planter(PlanterRequest::Settings(s.target_water)),
        S::Engine(s) => R::Engine(s.target_force),
        S::Pump(s) => R::Pump(PumpRequest {
            flow: s.flow,
            active: s.active,
        }),
        S::Reactor(s) => R::Reactor(ReactorRequest {
            auto_temp: s.auto_temp,
            power_on: s.power_on,
            fission: s.fission,
            turbine: s.turbine,
            boost: s.boost,
        }),
        S::SingularityReactor(s) => R::SingularityReactor(SingularityReactorRequest {
            auto: s.auto,
            power_on: s.power_on,
            feeding: s.feeding,
            containment: s.containment,
            amplitude: s.amplitude,
            offset: s.offset,
            match_error: Quant(s.match_error.0),
        }),
        S::Steering(s) => R::Steering(SteeringRequest {
            docking_clicked: false,
            mode: match s.mode {
                SteeringMode::Manual { input, .. } => SteeringWish::Manual(input),
                SteeringMode::Maintain(at) => SteeringWish::Maintain(at),
                SteeringMode::Destination { to_start } => SteeringWish::Destination { to_start },
            },
        }),
        S::Sonar(s) => R::Sonar(s),
        S::PowerContainer(s) => R::PowerContainer(s.recharge),
        S::PowerDistributor(s) => R::PowerDistributor(s),
        S::CustomInterface(values) => R::CustomInterface(values.into_iter().map(wish).collect()),
        S::WifiComponent(s) => R::WifiComponent(s),
        S::ResourceGenerator(s) => R::ResourceGenerator(GeneratorRequest {
            enabled: Hashes(s.enabled),
            disabled: Hashes(s.disabled),
        }),
        S::TurretControlPanel(s) => R::TurretControlPanel(TurretPanelRequest {
            rotation: s.rotation,
            firing: s.firing,
            turned: true,
        }),
        S::ConnectionPanel(s) => R::ConnectionPanel(PanelRequest {
            connections: s.connections,
            disconnected: s.disconnected,
        }),
        _ => return None,
    })
}

fn wish(v: InterfaceValue) -> InterfaceWish {
    match v {
        InterfaceValue::Text(t) => InterfaceWish::Text(t),
        // Presses are actions.
        InterfaceValue::Button { .. } => InterfaceWish::Button(false),
        InterfaceValue::TickBox(on) => InterfaceWish::TickBox(on),
    }
}

/// Whether the player wants something else than what the server has: `known` is the request that
/// asks for the server's state ([`settable`]) or the last one that was sent, `wanted` the present
/// one of [`component_request`].
#[must_use]
pub fn request_differs(known: &ComponentRequest, wanted: &ComponentRequest) -> bool {
    use ComponentRequest as R;
    let near = |a: f32, b: f32, step: f32| (a - b).abs() <= step;
    // One step of the quantized fields: the server's own value may have lost that much.
    const PERCENT: f32 = 100.0 / 255.0 + 1e-3;
    const TURN: f32 = 1.0 / 255.0 + 1e-4;
    match (known, wanted) {
        (R::Reactor(a), R::Reactor(b)) => {
            let pressed = b.boost.0.abs() > a.boost.0.abs() + 1.0;
            (a.auto_temp, a.power_on) != (b.auto_temp, b.power_on)
                || pressed
                // Automatic control moves the rates, not the player.
                || (!b.auto_temp
                    && !(near(a.fission.0, b.fission.0, PERCENT)
                        && near(a.turbine.0, b.turbine.0, PERCENT)))
        }
        (R::SingularityReactor(a), R::SingularityReactor(b)) => {
            (a.auto, a.power_on) != (b.auto, b.power_on)
                || (!b.auto
                    && !(near(a.feeding.0, b.feeding.0, PERCENT)
                        && near(a.containment.0, b.containment.0, PERCENT)))
                || !near(a.amplitude.0, b.amplitude.0, 1e-3)
                || !near(a.offset.0, b.offset.0, 1e-3)
        }
        (R::Sonar(Some(a)), R::Sonar(Some(b))) => {
            let turned = match (a.ping_direction, b.ping_direction) {
                (Some(x), Some(y)) => !near(x.0, y.0, TURN),
                (x, y) => x.is_some() != y.is_some(),
            };
            a.mineral_scanner != b.mineral_scanner
                || !near(a.zoom.0, b.zoom.0, 3.0 * TURN)
                || turned
        }
        (R::Planter(PlanterRequest::Settings(a)), R::Planter(PlanterRequest::Settings(b))) => {
            !near(a.0, b.0, 0.01)
        }
        (R::TurretControlPanel(a), R::TurretControlPanel(b)) => {
            a.rotation != b.rotation || a.firing != b.firing
        }
        (a, b) => a != b,
    }
}

/// The request to send for a wanted state, given what the server has: as `wanted`, except that a
/// knob nobody turned is marked so, because somebody else may be turning it.
#[must_use]
pub fn request_against(known: &ComponentRequest, wanted: ComponentRequest) -> ComponentRequest {
    match (known, wanted) {
        (ComponentRequest::TurretControlPanel(a), ComponentRequest::TurretControlPanel(mut b)) => {
            b.turned = a.rotation != b.rotation;
            ComponentRequest::TurretControlPanel(b)
        }
        (_, wanted) => wanted,
    }
}

/// The request that a momentary action of the player stands for: the item, the component and what
/// is asked. `None` for actions that only a server tells of.
#[must_use]
pub fn action_request(
    sim: &Simulation,
    action: &NetAction,
) -> Option<(EntityId, usize, ComponentRequest)> {
    use ComponentRequest as R;
    Some(match action {
        // These are no components' business.
        NetAction::Treatment { .. }
        | NetAction::Cpr { .. }
        | NetAction::Say { .. }
        | NetAction::Order { .. }
        | NetAction::Talents { .. }
        | NetAction::ResetTalents { .. }
        | NetAction::Stained { .. }
        | NetAction::GiveIn { .. }
        | NetAction::Property { .. }
        | NetAction::Mirrored { .. } => return None,
        NetAction::TerminalText {
            item,
            component,
            text,
        } => (*item, *component, R::Terminal(text.clone())),
        NetAction::ButtonTerminal {
            item,
            component,
            button,
        } => {
            let button = i32::try_from(*button).ok()?;
            (*item, *component, R::ButtonTerminal(button))
        }
        NetAction::InterfaceButton {
            item,
            component,
            element,
            ..
        } => {
            use abyssal_sim::sim::signals::logic::Logic;
            use abyssal_sim::sim::signals::panels::ElementKind as E;
            let Some(Logic::CustomInterface(c)) = sim.net_logic(sim.net_entity(*item)?, *component)
            else {
                return None;
            };
            let values = c.elements.iter().enumerate().map(|(i, e)| match e.kind {
                E::Button => InterfaceWish::Button(i == *element),
                E::TickBox => InterfaceWish::TickBox(e.state),
                E::TextBox | E::NumberInput => InterfaceWish::Text(e.signal.clone()),
            });
            (*item, *component, R::CustomInterface(values.collect()))
        }
        NetAction::DockingButton {
            item, component, ..
        } => {
            let state = component_state(sim, *item, *component, &ComponentKind::Steering)?;
            let Some(R::Steering(mut s)) = settable(state) else {
                return None;
            };
            s.docking_clicked = true;
            (*item, *component, R::Steering(s))
        }
        NetAction::Fabricate {
            item,
            component,
            recipe,
            amount,
        } => {
            let request = FabricatorRequest {
                recipe: recipe.unwrap_or(0),
                amount: Int(*amount),
            };
            (*item, *component, R::Fabricator(request))
        }
        NetAction::Deconstruct {
            item,
            component,
            active,
        } => (*item, *component, R::Deconstructor(*active)),
        NetAction::Repair {
            item,
            component,
            action,
        } => {
            let request = RepairRequest {
                action: action_to_wire(*action),
                success: false,
            };
            (*item, *component, R::Repairable(request))
        }
        NetAction::RepairBoost {
            item,
            component,
            success,
        } => {
            let request = RepairRequest {
                action: Int(0),
                success: *success,
            };
            (*item, *component, R::Repairable(request))
        }
        NetAction::Rewired { item } => {
            let wires = panel_to_wire(0, &sim.net_panel(*item)?);
            let e = sim.net_entity(*item)?;
            let panel = sim.world().get::<abyssal_sim::sim::wiring::PanelState>(e)?;
            let request = PanelRequest {
                connections: wires.connections,
                disconnected: wires.disconnected,
            };
            (*item, panel.component, R::ConnectionPanel(request))
        }
        NetAction::WireNodes { item } => {
            let nodes = &sim.wire_state(*item)?.nodes;
            let count = u8::try_from(nodes.len()).unwrap_or(u8::MAX);
            let index = component_index(sim, *item, "wire")?;
            (*item, index, R::Wire(count, nodes.last().copied()))
        }
        NetAction::Planter {
            item,
            component,
            work,
        } => {
            let work = match work {
                PlanterWork::Uproot => PlanterRequest::Uproot,
                PlanterWork::Plant(seed) => PlanterRequest::Plant(seed.0),
                PlanterWork::Empty => PlanterRequest::Empty,
            };
            (*item, *component, R::Planter(work))
        }
        NetAction::Attach { item, position } => {
            let request = AttachRequest {
                position: *position,
                sprite_depth: sim.net_sprite_depth(*item),
                flipped: sim.net_flipped(*item),
            };
            (*item, sim.net_holdable(*item)?, R::Holdable(request))
        }
        NetAction::Link {
            first,
            second,
            unlink,
            user,
        } => {
            let (tool, index) = sim.net_link_tool(*user)?;
            let change = LinkChange {
                first: first.0,
                second: second.0,
                unlink: *unlink,
            };
            (tool, index, R::LinkTool(change))
        }
        NetAction::Launch { item, component } => (*item, *component, R::LaunchButton(true)),
        NetAction::DoorForced { .. }
        | NetAction::Attached { .. }
        | NetAction::TurretShot { .. }
        | NetAction::ProjectileShot(_)
        | NetAction::Discharging { .. }
        | NetAction::BatteryTapped { .. }
        | NetAction::Attack(_)
        | NetAction::LayerSwitched { .. }
        // One request of these can take several messages.
        | NetAction::CircuitBox { .. } => return None,
    })
}

/// The first component of that name in an item's prefab.
pub(super) fn component_index(sim: &Simulation, item: EntityId, name: &str) -> Option<usize> {
    sim.net_component_named(sim.net_entity(item)?, name)
}
