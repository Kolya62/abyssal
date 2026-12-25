// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The control panel for turrets of Home & Harbor (`TurretControlPanel`)
//! and the button that launches the rocket (`LaunchButton`).
//!
//! Rules: `docs/specs/home-harbor/08-devices.md` §5, §6.

use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::{MiscKind, MiscParts, STEP, attr, bool_attr, f32_attr, gid};
use crate::EntityId;
use crate::sim::effects::{Target, Value, props};
use crate::sim::interaction::reach;
use crate::sim::net::{NetAction, actions};
use crate::sim::power::PowerNet;
use crate::sim::signals::{self, Signal, SignalBus};
use crate::sim::weapons::{Weapon, turret};
use crate::sim::{EntityIndex, Simulation};

/// How long one press of the button fires (s): a held one presses again
/// in every frame.
const PRESS: f32 = 0.1;
/// Matches original behaviour: a press that came over the network holds this long, until the next
/// word (s).
const NET_PRESS: f32 = 0.5;

/// The panel's state.
#[derive(Debug, Clone, PartialEq)]
pub struct GunPanel {
    /// Where the knob points (degrees, clockwise, 0 is up).
    pub rotation: f32,
    /// Text or text tag on the button; empty: "Fire".
    pub button: String,
    /// Text or text tag above the panel; empty: the item's name.
    pub label: String,
    /// It shows how far the turrets are charged.
    pub shows_battery: bool,
    /// Without power the button cannot be pressed.
    pub needs_power: bool,
    /// The button counts as pressed for this long yet (s).
    firing: f32,
    /// Who works it.
    user: Option<Entity>,
    /// The turrets its last signal reached.
    turrets: Vec<Entity>,
}

impl GunPanel {
    /// Instance attributes over the prefab's.
    pub(crate) fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        let text = |name| attr(prefab, saved, name).unwrap_or_default().to_owned();
        Self {
            rotation: f32_attr(prefab, saved, "rotationdeg", 0.0),
            button: text("buttontext"),
            label: text("uilabel"),
            shows_battery: bool_attr(prefab, saved, "showbatterystate", true),
            needs_power: bool_attr(prefab, saved, "disablefiringbuttonifoutofpower", true),
            firing: 0.0,
            user: None,
            turrets: Vec::new(),
        }
    }

    /// Its button counts as pressed.
    pub fn firing(&self) -> bool {
        self.firing > 0.0
    }

    /// Who works it.
    pub fn user(&self) -> Option<Entity> {
        self.user
    }

    /// What the network tells: where the knob points, and whether the button is pressed.
    pub(crate) fn told(&mut self, rotation: Option<f32>, firing: bool) {
        if let Some(to) = rotation.filter(|r| r.is_finite()) {
            self.rotation = to;
        }
        self.firing = if firing { NET_PRESS } else { 0.0 };
    }

    /// Sets who works it.
    pub(crate) fn set_user(&mut self, user: Option<Entity>) {
        self.user = user;
    }

    /// What it tells the turrets: whole degrees, 0 is to the right.
    fn signal(&self) -> String {
        // Nobody has touched it: it stands at 0, whatever that means.
        if self.rotation == 0.0 {
            return "0".to_owned();
        }
        let degrees = (self.rotation - 90.0).rem_euclid(360.0);
        // Halves to the even neighbour, as the original rounds.
        format!("{}", degrees.round_ties_even() as i32)
    }
}

fn panel(world: &World, e: Entity, index: usize) -> Option<&GunPanel> {
    match &world.get::<MiscParts>(e)?.0.get(index)?.kind {
        MiscKind::GunPanel(p) => Some(p),
        _ => None,
    }
}

fn with<R>(
    world: &mut World,
    e: Entity,
    i: usize,
    f: impl FnOnce(&mut GunPanel) -> R,
) -> Option<R> {
    match &mut world.get_mut::<MiscParts>(e)?.0.get_mut(i)?.kind {
        MiscKind::GunPanel(p) => Some(f(p)),
        _ => None,
    }
}

/// One tick: it tells the turrets where to point, and to fire while the
/// button is held.
pub(crate) fn update(world: &mut World, e: Entity, index: usize) {
    let Some(p) = panel(world, e, index).cloned() else {
        return;
    };
    let Some(item) = gid(world, e).and_then(|id| world.resource::<PowerNet>().item_index(id))
    else {
        return;
    };
    let user = p.user.filter(|&u| {
        let spaces = reach::Spaces::capture(world);
        let who = reach::who(world, u, &spaces);
        who.is_some_and(|w| reach::can_interact_with(world, &w, e, &spaces, true).is_some())
    });
    // Those that no longer hear it have nobody at them at once.
    if p.user.is_some() {
        for &t in &p.turrets {
            turret::leave(world, t);
        }
    }
    let send = |world: &mut World, output: &str, value: String| {
        let signal = Signal {
            sender: user,
            ..Signal::new(value)
        };
        signals::send_named(world, item, output, signal);
    };
    send(world, "rotation_out", p.signal());
    let turrets = heard(world, item);
    if let Some(u) = user {
        for &t in &turrets {
            turret::take_seat(world, t, u);
        }
    }
    if p.firing > 0.0 {
        send(world, "trigger_out", "1".to_owned());
    }
    with(world, e, index, |p| {
        p.turrets = turrets;
        p.user = user;
        p.firing = (p.firing - STEP).max(0.0);
    });
}

/// The working turrets that heard the last signal of a device.
fn heard(world: &World, item: usize) -> Vec<Entity> {
    let net = world.resource::<PowerNet>();
    let trail = world.resource::<SignalBus>().trail(item);
    let mut out: Vec<Entity> = Vec::new();
    for c in trail.iter().rev() {
        let connection = net.connections().get(c.0 as usize);
        let Some(owner) = net
            .connection_owner(*c)
            .filter(|_| connection.is_some_and(|c| !c.is_power))
        else {
            continue;
        };
        let owner = &net.items()[owner];
        let entity = world.resource::<EntityIndex>().get(owner.id);
        let turret = entity.filter(|&e| {
            let w = world.get::<Weapon>(e);
            owner.condition > 0.0 && w.is_some_and(|w| w.turret.is_some())
        });
        out.extend(turret.filter(|t| !out.contains(t)));
    }
    out
}

/// What a panel shows.
#[derive(Debug, Clone, PartialEq)]
pub struct GunPanelView {
    /// Where the knob points (degrees, clockwise, 0 is up).
    pub rotation: f32,
    /// Text or text tag on the button; empty: "Fire".
    pub button: String,
    /// Text or text tag above; empty: the item's name.
    pub label: String,
    /// It shows the state of the batteries.
    pub shows_battery: bool,
    /// How far its turrets are charged (0-1) and whether any of them can
    /// fire; none when it does not show that or they need no power.
    pub charge: Option<(f32, bool)>,
    /// The button can be pressed.
    pub ready: bool,
}

impl Simulation {
    fn gun_panel_at(&self, item: EntityId, component: usize) -> Option<(Entity, usize)> {
        let e = self.world().resource::<EntityIndex>().get(item)?;
        let parts = self.world().get::<MiscParts>(e)?;
        let index = parts.0.iter().position(|s| s.component == component)?;
        panel(self.world(), e, index).map(|_| (e, index))
    }

    /// What the control panel shows now.
    pub fn gun_panel(&mut self, item: EntityId, component: usize) -> Option<GunPanelView> {
        let (e, index) = self.gun_panel_at(item, component)?;
        let p = panel(self.world(), e, index)?.clone();
        let mut power = Vec::new();
        for &t in &p.turrets {
            power.extend(turret::hud_power(self.world_mut(), t));
        }
        let powered = power.iter().any(|h| h.consumption > 0.0);
        let charge = (p.shows_battery && powered).then(|| {
            let rate = |h: &turret::HudPower| match (h.consumption, h.capacity) {
                (c, _) if c <= 0.0 => 1.0,
                (_, all) if all > 0.0 => h.charge / all,
                _ => 0.0,
            };
            // Charge is told in kW·min, what a shot takes in kW·s.
            let charged = |h: &turret::HudPower| h.charge * 3600.0 > h.consumption;
            let mean = power.iter().map(rate).sum::<f32>() / power.len() as f32;
            (mean, power.iter().any(charged))
        });
        Some(GunPanelView {
            rotation: p.rotation,
            shows_battery: p.shows_battery,
            ready: !p.needs_power || charge.is_none_or(|(_, any)| any),
            button: p.button,
            label: p.label,
            charge,
        })
    }

    /// Somebody turns the knob.
    pub fn turn_gun_panel(&mut self, item: EntityId, component: usize, to: f32, who: EntityId) {
        let user = self.world().resource::<EntityIndex>().get(who);
        if let Some((e, i)) = self.gun_panel_at(item, component) {
            with(self.world_mut(), e, i, |p| {
                (p.rotation, p.user) = (to, user)
            });
        }
    }

    /// Somebody is at the panel, and holds its button down or not.
    pub fn work_gun_panel(&mut self, item: EntityId, component: usize, fire: bool, who: EntityId) {
        let user = self.world().resource::<EntityIndex>().get(who);
        if let Some((e, i)) = self.gun_panel_at(item, component) {
            with(self.world_mut(), e, i, |p| {
                p.user = user;
                if fire {
                    p.firing = PRESS;
                }
            });
        }
    }

    /// The button of a launch computer is down: the device starts, and
    /// whoever pressed it lets go of it.
    pub fn launch(&mut self, item: EntityId, component: usize, who: EntityId) -> bool {
        let Some(e) = self.world().resource::<EntityIndex>().get(item) else {
            return false;
        };
        if actions::asks(self.world()) {
            actions::note(self.world_mut(), NetAction::Launch { item, component });
            self.select_item(who, None);
            return true;
        }
        let part = Target::Component(e, component as u16);
        let on = props::write(self.world_mut(), part, "isactive", Value::Bool(true));
        self.select_item(who, None);
        on.is_ok()
    }

    /// A launch computer's button was pressed.
    pub fn launched(&self, item: EntityId, component: usize) -> bool {
        let e = self.world().resource::<EntityIndex>().get(item);
        e.is_some_and(|e| {
            let part = Target::Component(e, component as u16);
            matches!(
                props::read(self.world(), part, "isactive"),
                Some(Value::Bool(true))
            )
        })
    }
}
