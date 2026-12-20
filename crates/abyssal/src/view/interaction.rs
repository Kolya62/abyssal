// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of character interaction: the player's key
//! bindings turned into the controlled character's interaction input
//! (`docs/specs/interaction.md` §2, `key-bindings.md` §3.2: keyboard hits
//! on press, mouse hits on release), the starting equipment of a debug
//! human, and a highlight of the focused item.

use abyssal_config::ControlSettings as Controls;
use abyssal_sim::sim::interaction::{InteractionInput, InteractionView, KeyState};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::{MouseButton, UiDrawList};

/// The binding name of a mouse button (`key-bindings.md` §3.1).
pub fn mouse_code(button: MouseButton) -> Option<&'static str> {
    Some(match button {
        MouseButton::Left => "PrimaryMouse",
        MouseButton::Right => "SecondaryMouse",
        MouseButton::Middle => "MiddleMouse",
        MouseButton::Other(4) => "MouseButton4",
        MouseButton::Other(5) => "MouseButton5",
        MouseButton::Other(_) => return None,
    })
}

/// The interaction bindings of the player's settings.
#[derive(Debug, Clone)]
pub struct InteractionKeys {
    select: String,
    use_key: String,
    aim: String,
    shoot: String,
    deselect: String,
    grab: String,
    health: String,
    drop_item: String,
}

impl InteractionKeys {
    /// Reads the bindings (defaults: Select/Shoot = primary mouse, Use = E,
    /// Aim/Deselect = secondary mouse, Grab = G, Health = H).
    pub fn new(controls: &Controls) -> Self {
        let b = |n: &str| controls.binding(n);
        Self {
            select: b("Select"),
            use_key: b("Use"),
            aim: b("Aim"),
            shoot: b("Shoot"),
            deselect: b("Deselect"),
            grab: b("Grab"),
            health: b("Health"),
            drop_item: b("DropItem"),
        }
    }

    /// The input of one tick: `held` says whether a binding name is down,
    /// `hits` lists the binding names hit since the last tick.
    pub fn input(&self, held: &dyn Fn(&str) -> bool, hits: &[String]) -> InteractionInput {
        let key = |name: &str| KeyState {
            held: !name.eq_ignore_ascii_case("None") && held(name),
            hit: hits.iter().any(|h| h.eq_ignore_ascii_case(name)),
        };
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        InteractionInput {
            select: key(&self.select),
            use_key: key(&self.use_key),
            aim: key(&self.aim),
            shoot: key(&self.shoot),
            deselect: key(&self.deselect),
            grab: key(&self.grab),
            health: key(&self.health),
            drop_item: key(&self.drop_item),
            select_deselect_same: same(&self.select, &self.deselect),
            select_like_shoot: same(&self.select, &self.shoot),
            use_like_shoot: same(&self.use_key, &self.shoot),
            cursor_over_ui: false,
            primary_mouse_held: held("PrimaryMouse"),
        }
    }
}

/// The equipment of a debug human: its inventory and an ID card (doors
/// with buttons need one, `doors.md` §5.3).
pub fn equip_human(
    sim: &mut Simulation,
    characters: &abyssal_content::characters::CharacterPrefabs,
    id: EntityId,
) {
    if !sim.create_character_inventory(characters, id, "") {
        tracing::warn!("character {}: no inventory", id.0);
        return;
    }
    match sim.spawn_item_in_inventory(id, "idcard") {
        Some(card) => {
            // Job ID cards spawn equipped (`inventory.md` §6.10): in the
            // Card slot.
            sim.equip_item(id, card);
            tracing::info!("character {}: ID card {}", id.0, card.0);
        }
        None => tracing::warn!("character {}: no ID card prefab", id.0),
    }
}

/// Logs what changed in the controlled character's interaction state (the
/// machine interfaces of the selected item are a hook, §14).
pub fn log_changes(previous: &InteractionView, now: &InteractionView) {
    if previous.selected != now.selected {
        tracing::info!("selected item: {:?}", now.selected.map(|i| i.0));
    }
    if previous.secondary != now.secondary {
        tracing::info!("secondary item: {:?}", now.secondary.map(|i| i.0));
    }
    if previous.picking.is_some() != now.picking.is_some() {
        tracing::info!("timed pick: {:?}", now.picking.map(|(i, p)| (i.0, p)));
    }
}

/// Outlines the focused item (screen pixels from a world rect through
/// `to_screen`).
pub fn highlight(ui: &mut UiDrawList, rect: [f32; 4], to_screen: &dyn Fn([f32; 2]) -> [f32; 2]) {
    let a = to_screen([rect[0], rect[1]]);
    let b = to_screen([rect[0] + rect[2], rect[1] - rect[3]]);
    let (x0, y0) = (a[0].min(b[0]), a[1].min(b[1]));
    let (x1, y1) = (a[0].max(b[0]), a[1].max(b[1]));
    let t = 2.0;
    let color = [1.0, 0.85, 0.35, 0.8];
    ui.rect([x0 - t, y0 - t, x1 - x0 + 2.0 * t, t], color);
    ui.rect([x0 - t, y1, x1 - x0 + 2.0 * t, t], color);
    ui.rect([x0 - t, y0, t, y1 - y0], color);
    ui.rect([x1, y0, t, y1 - y0], color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_map_to_the_interaction_input() {
        let keys = InteractionKeys::new(&Controls::default());
        let held = |n: &str| n == "PrimaryMouse";
        let i = keys.input(&held, &["E".to_owned()]);
        assert!(i.select.held && i.shoot.held && !i.select.hit);
        assert!(i.use_key.hit && !i.use_key.held);
        assert!(i.select_deselect_same == (keys.select == keys.deselect));
        assert!(i.select_like_shoot && i.primary_mouse_held);
        let i = keys.input(&|_| false, &["SecondaryMouse".to_owned()]);
        assert!(i.deselect.hit && i.aim.hit);
    }

    #[test]
    fn mouse_codes() {
        assert_eq!(mouse_code(MouseButton::Left), Some("PrimaryMouse"));
        assert_eq!(mouse_code(MouseButton::Right), Some("SecondaryMouse"));
        assert_eq!(mouse_code(MouseButton::Other(9)), None);
    }
}
