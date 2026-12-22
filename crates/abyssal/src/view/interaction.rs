// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of character interaction: the player's key
//! bindings turned into the controlled character's interaction input
//! (`docs/specs/interaction.md` §2, `key-bindings.md` §3.2: keyboard hits
//! on press, mouse hits on release). The focused item's highlight belongs
//! to item drawing; the HUD's focus circle and texts are
//! `character-hud.md` §10.1. Humans get their equipment from their job (`character-info.md` §8).

use abyssal_config::ControlSettings as Controls;
use abyssal_sim::sim::interaction::{InteractionInput, InteractionView, KeyState};
use abyssal_ui::MouseButton;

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
    attack: String,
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
            attack: b("Attack"),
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
            attack: key(&self.attack),
            select_deselect_same: same(&self.select, &self.deselect),
            select_like_shoot: same(&self.select, &self.shoot),
            use_like_shoot: same(&self.use_key, &self.shoot),
            cursor_over_ui: false,
            primary_mouse_held: held("PrimaryMouse"),
            label_mode: false,
            label_focus: None,
        }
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
