// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The connection panel and circuit box interfaces on the client: their
//! models from the simulation, their actions, and their sounds.
//! Rules: `docs/specs/wiring.md` §5, §6, §5.10; `docs/specs/circuit-box.md`
//! §8 (a child module of the machine view).

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_core::random::{NetRandom, string_to_int};
use abyssal_sim::sim::wiring::circuit_box::net::BoxItems;
use abyssal_sim::sim::wiring::circuit_box::{End, IoKind};
use abyssal_sim::sim::wiring::{PanelWireView, WiringEvent};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::Color;
use abyssal_ui::hud::inventory::HudTexts;
use abyssal_ui::hud::machines::{
    BoxAction, BoxConnectorModel, BoxEnd, BoxLabelModel, BoxNodeModel, BoxTexts, BoxThing,
    BoxTileModel, BoxWireModel, BoxWirePrefabModel, CircuitBoxModel, ConnectionPanelModel,
    PanelConnectionModel, PanelKind, PanelWireModel, RewireTarget,
};

use super::{MachineView, prefab_index};

// Matches original behaviour: rewiring sound and sparks (`wiring.md`
// §5.10).
const REWIRE_SOUND_TIME: f32 = 5.0;
const HANGING_SPARK_CHANCE: f64 = 1.0 / 500.0;
/// `circuit-box.md` §12: the default wire prefab.
const DEFAULT_WIRE: &str = "redwire";

/// Client state of the wiring interfaces.
#[derive(Debug)]
pub(super) struct WiringUi {
    /// The selected wire prefab of the circuit box (global per client).
    selected_wire: Option<usize>,
    /// Rewiring sound timer and the panel it belongs to.
    rewire_timer: f32,
    rewire_item: Option<EntityId>,
    /// Tagged sounds to play: (tag, world position).
    pub tag_sounds: Vec<(String, [f32; 2])>,
    rng: fastrand::Rng,
    /// Abyssal's own "Filter" label (`circuit-box.md` §17 decision 1).
    filter: String,
}

impl WiringUi {
    pub(super) fn new(filter: String) -> Self {
        Self {
            selected_wire: None,
            rewire_timer: 0.0,
            rewire_item: None,
            tag_sounds: Vec::new(),
            rng: fastrand::Rng::with_seed(0x7769_7265),
            filter,
        }
    }

    /// Where the rewiring loop plays this frame, if it does (§5.10).
    pub(super) fn rewire_loop(&self, sim: &Simulation) -> Option<[f32; 2]> {
        (self.rewire_timer > 0.0)
            .then_some(self.rewire_item)
            .flatten()
            .and_then(|i| sim.item_audio(i).map(|a| a.position))
    }
}

/// Resolves a display name tag (with `~[var]=value` variables), else the
/// fallback tag, else the raw name (`wiring.md` §2.2).
fn display_name(
    texts: &dyn HudTexts,
    tag: Option<&str>,
    fallback: Option<&str>,
    raw: &str,
) -> String {
    let resolve = |t: &str| {
        let mut parts = t.split('~');
        let base = parts.next()?;
        let mut text = texts.text(base)?;
        for v in parts {
            if let Some((k, val)) = v.split_once('=') {
                text = text.replace(k, val);
            }
        }
        Some(text)
    };
    tag.and_then(resolve)
        .or_else(|| fallback.and_then(resolve))
        .unwrap_or_else(|| raw.to_owned())
}

/// A text tag's text, else the raw text.
fn tag_text(texts: &dyn HudTexts, t: &str) -> String {
    texts.text(t).unwrap_or_else(|| t.to_owned())
}

fn color(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

fn io_kind(input: bool) -> IoKind {
    if input { IoKind::Input } else { IoKind::Output }
}

/// The colour of a player in a circuit box (`circuit-box.md` §8.9): a hue drawn from their name.
fn player_color(name: &str) -> Color {
    let hue = NetRandom::new(string_to_int(name)).next_single() * 6.0;
    // How far each channel is from its own place on the circle.
    let channel = |at: f32| {
        let d = (hue - at).abs();
        ((2.0 - d.min(6.0 - d)).clamp(0.0, 1.0) * 255.0) as u8
    };
    Color::rgba(channel(0.0), channel(2.0), channel(4.0), 255)
}

/// What others have selected in a circuit box, in their colours.
fn selected_by_others(sim: &Simulation, me: EntityId, item: EntityId) -> Vec<(BoxThing, Color)> {
    let all = sim.circuit_box_selection(item);
    let things = { all.components.iter() }
        .map(|&(id, by)| (BoxThing::Component(id), by))
        .chain({ all.nodes.iter() }.map(|&(k, by)| (BoxThing::Io(k == IoKind::Input), by)))
        .chain(all.labels.iter().map(|&(id, by)| (BoxThing::Label(id), by)))
        .chain(all.wires.iter().map(|&(id, by)| (BoxThing::Wire(id), by)));
    let theirs = things.filter(|(_, by)| *by != me).map(|(thing, by)| {
        let name = sim.character_info(by).map_or("", |i| i.name.as_str());
        (thing, player_color(name))
    });
    theirs.collect()
}

impl MachineView {
    /// The connection panel the controlled character uses on the selected
    /// item: with a screwdriver its priority 10 makes it the only interface
    /// (`interaction.md` §14.2).
    pub(super) fn connection_panel_kind(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        controlled: EntityId,
        item: EntityId,
    ) -> Option<(usize, PanelKind)> {
        if sim.panel_in_use(controlled) != Some(item) {
            return None;
        }
        let view = sim.panel_view(item)?;
        let settings = sim.wiring_settings();
        let far_label = |w: &PanelWireView| -> String {
            let Some((far, k)) = w.far else {
                return String::new();
            };
            let name = prefab_index(sim, far)
                .and_then(|p| prefabs.items.get(p))
                .map(|p| super::super::inventory::item_name(p, &self.texts))
                .unwrap_or_default();
            let conn = sim
                .panel_view(far)
                .and_then(|v| v.connections.into_iter().nth(k))
                .map(|c| {
                    c.label_override.clone().unwrap_or_else(|| {
                        display_name(
                            &self.texts,
                            c.tag.as_deref(),
                            c.fallback.as_deref(),
                            &c.name,
                        )
                    })
                })
                .unwrap_or_default();
            format!("{name} ({conn})")
        };
        let wire = |w: &PanelWireView| PanelWireModel {
            wire: w.wire.0,
            color: color(w.color),
            label: far_label(w),
            locked: w.locked,
            disabled: w.disabled,
            hidden: w.hidden,
            hidden_in_game: w.hidden_in_game,
            can_drag: w.can_drag,
            can_take_off: w.can_take_off,
        };
        let connections = view
            .connections
            .iter()
            .map(|c| PanelConnectionModel {
                index: c.index,
                label: c
                    .label_override
                    .as_deref()
                    .map(|o| self.texts.text(o).unwrap_or_else(|| o.to_owned()))
                    .unwrap_or_else(|| {
                        display_name(
                            &self.texts,
                            c.tag.as_deref(),
                            c.fallback.as_deref(),
                            &c.name,
                        )
                    })
                    .to_uppercase(),
                output: c.output,
                power: c.power,
                order: c.order,
                wires: c.wires.iter().map(wire).collect(),
            })
            .collect();
        let model = ConnectionPanelModel {
            connections,
            hanging: view.hanging.iter().map(wire).collect(),
            held: view.held.as_ref().map(wire),
            locked: view.locked || !view.rewiring_allowed,
            editor: settings.editor,
            locked_text: self
                .texts
                .text("ConnectionLocked")
                .unwrap_or_else(|| "Locked".into()),
        };
        Some((view.component, PanelKind::ConnectionPanel(Box::new(model))))
    }

    /// The circuit box view of item `item` (`circuit-box.md` §8).
    pub(super) fn circuit_box_kind(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        controlled: EntityId,
        item: EntityId,
    ) -> Option<PanelKind> {
        let view = sim.circuit_box_view(item)?;
        let pin = |p: &abyssal_sim::sim::wiring::circuit_box::BoxPinView,
                   source: bool,
                   k: usize| BoxConnectorModel {
            name: p.name.clone(),
            label: p
                .label_override
                .as_deref()
                .map(|o| self.texts.text(o).unwrap_or_else(|| o.to_owned()))
                .unwrap_or_else(|| {
                    display_name(
                        &self.texts,
                        p.tag.as_deref(),
                        p.fallback.as_deref(),
                        &p.name,
                    )
                }),
            source,
            order: k as i32,
            screwed: p.screwed,
        };
        let inputs = view
            .inputs
            .iter()
            .enumerate()
            .map(|(k, p)| pin(p, true, k))
            .collect();
        let outputs = view
            .outputs
            .iter()
            .enumerate()
            .map(|(k, p)| pin(p, false, k))
            .collect();
        let mut components = Vec::new();
        for c in &view.components {
            let Some(p) = prefabs.items.get(c.prefab) else {
                continue;
            };
            let (icon, _) = self.item_icon(p);
            let title = self
                .texts
                .text(&format!("circuitboxnode.{}", p.identifier.to_lowercase()))
                .unwrap_or_else(|| {
                    format!(
                        "[FALLBACK] {}",
                        super::super::inventory::item_name(p, &self.texts)
                    )
                });
            components.push(BoxNodeModel {
                id: c.id,
                title,
                icon,
                color: component_color(p),
                position: c.position,
                connectors: c
                    .connectors
                    .iter()
                    .map(|x| BoxConnectorModel {
                        name: x.name.clone(),
                        label: display_name(
                            &self.texts,
                            x.tag.as_deref(),
                            x.fallback.as_deref(),
                            &x.name,
                        ),
                        source: x.output,
                        order: x.order,
                        screwed: x.screwed,
                    })
                    .collect(),
            });
        }
        let end = |e: &End| match e {
            End::Pin(n) => BoxEnd::Pin(n.clone()),
            End::Component { id, name } => BoxEnd::Component {
                id: *id,
                name: name.clone(),
            },
        };
        let wires = view
            .wires
            .iter()
            .map(|w| BoxWireModel {
                id: w.id,
                from: end(&w.from),
                to: end(&w.to),
                color: color(w.color),
            })
            .collect();
        let labels = view
            .labels
            .iter()
            .map(|l| BoxLabelModel {
                id: l.id,
                color: color(l.color),
                position: l.position,
                size: l.size,
                header: tag_text(&self.texts, &l.header),
                body: tag_text(&self.texts, &l.body),
            })
            .collect();
        let editor = sim.wiring_settings().editor;
        let full = view.used >= view.capacity;
        let mut tiles: Vec<BoxTileModel> = Vec::new();
        for pi in sim.circuit_box_component_prefabs() {
            let Some(p) = prefabs.items.get(pi) else {
                continue;
            };
            let (icon, icon_color) = self.item_icon(p);
            tiles.push(BoxTileModel {
                prefab: pi,
                name: super::super::inventory::item_name(p, &self.texts),
                icon,
                color: icon_color,
                enabled: !full && (editor || sim.circuit_box_resource(controlled, pi).is_some()),
            });
        }
        tiles.sort_by(|a, b| a.name.cmp(&b.name));
        let mut wire_prefabs = Vec::new();
        for pi in sim.wire_prefab_list() {
            let Some(p) = prefabs.items.get(pi) else {
                continue;
            };
            let (icon, _) = self.item_icon(p);
            wire_prefabs.push(BoxWirePrefabModel {
                prefab: pi,
                name: super::super::inventory::item_name(p, &self.texts),
                color: color(p.sprite_color),
                icon,
            });
        }
        if self.wiring.selected_wire.is_none() {
            self.wiring.selected_wire = prefabs
                .items
                .iter()
                .position(|p| p.identifier.eq_ignore_ascii_case(DEFAULT_WIRE))
                .or_else(|| wire_prefabs.first().map(|w| w.prefab));
        }
        let locked_text = self
            .texts
            .text("CircuitBoxLocked")
            .or_else(|| self.texts.text("ConnectionLocked"))
            .unwrap_or_else(|| "Locked".into());
        Some(PanelKind::CircuitBox(Box::new(CircuitBoxModel {
            locked: view.locked,
            input_node: view.input_node,
            inputs,
            output_node: view.output_node,
            outputs,
            components,
            wires,
            labels,
            tiles,
            indicator: format!("{}/{}", view.used, view.capacity),
            wire_prefabs,
            selected_wire: self.wiring.selected_wire,
            theirs: selected_by_others(sim, controlled, item),
            texts: BoxTexts {
                filter: self.wiring.filter.clone(),
                locked: locked_text,
                add_label: tag_text(&self.texts, "circuitboxaddlabel"),
                delete: tag_text(&self.texts, "delete"),
            },
        })))
    }

    /// Applies a rewiring action (`wiring.md` §6.2–§6.4).
    pub(super) fn apply_rewire(
        &mut self,
        sim: &mut Simulation,
        controlled: EntityId,
        item: EntityId,
        wire: EntityId,
        target: RewireTarget,
    ) {
        let out = match target {
            RewireTarget::Connector(k) => sim.rewire_on_connector(controlled, item, wire, k),
            RewireTarget::Elsewhere => sim.rewire_elsewhere(controlled, item, wire),
            RewireTarget::TakeOff(k) => sim.rewire_take_off(controlled, item, wire, k),
        };
        tracing::debug!("rewire {} on {}: {target:?} → {out:?}", wire.0, item.0);
        self.wiring.rewire_timer = REWIRE_SOUND_TIME;
        self.wiring.rewire_item = Some(item);
    }

    /// Applies a circuit box action (`circuit-box.md` §5–§7).
    pub(super) fn apply_box(
        &mut self,
        sim: &mut Simulation,
        controlled: EntityId,
        item: EntityId,
        a: &BoxAction,
    ) {
        let end = |e: &BoxEnd| match e {
            BoxEnd::Pin(n) => End::Pin(n.clone()),
            BoxEnd::Component { id, name } => End::Component {
                id: *id,
                name: name.clone(),
            },
        };
        let result = match a {
            BoxAction::AddComponent { prefab, position } => sim
                .circuit_box_add_component(Some(controlled), item, *prefab, *position)
                .map(|_| ()),
            BoxAction::RemoveComponents(ids) => {
                sim.circuit_box_remove_components(Some(controlled), item, ids)
            }
            BoxAction::Move {
                components,
                io,
                labels,
                amount,
            } => {
                if sim.circuit_box(item).is_some_and(|b| b.is_locked()) {
                    return;
                }
                let io: Vec<IoKind> = io.iter().map(|&i| io_kind(i)).collect();
                sim.circuit_box_move(item, components, &io, labels, *amount)
            }
            BoxAction::AddWire { a, b, prefab } => {
                let identifier = sim
                    .wire_prefab_identifier(*prefab)
                    .unwrap_or_else(|| DEFAULT_WIRE.to_owned());
                sim.circuit_box_add_wire(item, end(a), end(b), &identifier)
                    .map(|_| ())
            }
            BoxAction::RemoveWires(ids) => sim.circuit_box_remove_wires(item, ids),
            BoxAction::AddLabel(p) => sim
                .circuit_box_add_label(item, *p, [0, 0, 255, 255])
                .map(|_| ()),
            BoxAction::RemoveLabels(ids) => sim.circuit_box_remove_labels(item, ids),
            BoxAction::ResizeLabel { id, position, size } => {
                sim.circuit_box_resize_label(item, *id, *position, *size)
            }
            BoxAction::SelectWirePrefab(p) => {
                self.wiring.selected_wire = Some(*p);
                Ok(())
            }
            BoxAction::Select(things) => {
                let mut items = BoxItems::default();
                for thing in things {
                    match *thing {
                        BoxThing::Component(id) => items.components.push(id),
                        BoxThing::Io(input) => items.nodes.push(io_kind(input)),
                        BoxThing::Label(id) => items.labels.push(id),
                        BoxThing::Wire(id) => items.wires.push(id),
                    }
                }
                sim.circuit_box_select(controlled, item, &items);
                Ok(())
            }
        };
        if let Err(e) = result {
            tracing::info!("circuit box {}: {e}", item.0);
        }
    }

    /// Per-frame wiring sounds (`wiring.md` §5.10): the rewiring loop timer
    /// and the sparks of hanging wires on the open panel.
    pub(super) fn wiring_frame(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        dt: f32,
    ) {
        for ev in sim.take_wiring_events() {
            if let WiringEvent::Rewired { item } = ev {
                self.wiring.rewire_timer = REWIRE_SOUND_TIME;
                self.wiring.rewire_item = Some(item);
            }
        }
        let open = controlled.and_then(|c| sim.panel_in_use(c));
        if open.is_none() || open != self.wiring.rewire_item {
            self.wiring.rewire_timer = 0.0;
        } else {
            self.wiring.rewire_timer = (self.wiring.rewire_timer - dt).max(0.0);
        }
        if let Some(item) = open
            && let Some(pos) = sim.item_audio(item).map(|a| a.position)
        {
            for _ in sim.hanging_wires(item) {
                if self.wiring.rng.f64() < HANGING_SPARK_CHANCE {
                    self.wiring.tag_sounds.push(("zap".into(), pos));
                }
            }
        }
    }
}

/// The node colour (`signalcomponentcolor`, white by default).
fn component_color(p: &ItemPrefab) -> Color {
    p.attributes
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("signalcomponentcolor"))
        .map_or(Color::WHITE, |(_, v)| {
            color(abyssal_xml::color::parse_color_or_white(v))
        })
}
