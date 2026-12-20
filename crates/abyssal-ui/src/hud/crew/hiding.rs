// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! When the crew list and the chat box auto-hide and come back while C uses
//! a selected item, and which other HUD parts the conditions hide.
//! Rules: docs/specs/turret-hud.md §2; docs/specs/crew-and-orders.md §4.5,
//! §5.3; docs/specs/chat.md §7.2.

/// The conditions of one frame (`turret-hud.md` §2.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conditions {
    /// C has a selected (primary) item.
    pub selected: bool,
    /// C is the user of a controller of that item.
    pub controller_user: bool,
    /// H: that controller hides the HUD.
    pub hide_hud: bool,
    /// L: H and C is not using the item's connection panel.
    pub locked: bool,
    /// F: that controller found a focus target.
    pub focus: bool,
}

/// What the other HUD parts do this frame (§2.2; re-evaluated every frame,
/// no fades).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Visibility {
    /// The own inventory is drawn (not while H).
    pub inventory_drawn: bool,
    /// The own inventory takes input (not while L).
    pub inventory_input: bool,
    /// The portrait is drawn and the health bar stays in place (not while
    /// L).
    pub portrait: bool,
    /// The report buttons may be shown (not while L).
    pub reports: bool,
}

impl Conditions {
    /// The per-frame visibility of §2.2.
    pub fn visibility(&self) -> Visibility {
        Visibility {
            inventory_drawn: !self.hide_hud,
            inventory_input: !self.locked,
            portrait: !self.locked,
            reports: !self.locked,
        }
    }
}

/// One-shot auto-hide events for the crew list and the chat box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Events {
    /// `Some(true)`: hide the crew list; `Some(false)`: back to its
    /// preference.
    pub crew_list: Option<bool>,
    /// The same for the chat box.
    pub chat: Option<bool>,
}

/// The auto-hide state between frames.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hiding {
    selected: bool,
    focus_fired: bool,
    chat_hidden: bool,
    controlled: Option<u16>,
}

impl Hiding {
    /// One frame: `controlled` = C (a change is a switch, CO §5.3).
    pub fn step(&mut self, controlled: Option<u16>, c: Conditions) -> Events {
        let mut ev = Events::default();
        if controlled != self.controlled {
            // Switching: at a controller both hide, else both return.
            self.controlled = controlled;
            let at = c.controller_user;
            ev.crew_list = Some(at);
            ev.chat = Some(at);
            self.focus_fired = at;
            self.chat_hidden = at;
            self.selected = c.selected;
            return ev;
        }
        // The crew list follows "selected item set / cleared".
        if c.selected != self.selected {
            ev.crew_list = Some(c.selected);
        }
        self.selected = c.selected;
        // The chat hides once per controller use, at the first focus target
        // (the crew list hides too); it returns when the use ends.
        if c.focus && !self.focus_fired {
            self.focus_fired = true;
            self.chat_hidden = true;
            ev.crew_list = Some(true);
            ev.chat = Some(true);
        }
        if !c.controller_user {
            self.focus_fired = false;
            if std::mem::take(&mut self.chat_hidden) {
                ev.chat = Some(false);
            }
        }
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn periscope(focus: bool) -> Conditions {
        Conditions {
            selected: true,
            controller_user: true,
            hide_hud: true,
            locked: true,
            focus,
        }
    }

    /// The vanilla table of `turret-hud.md` §2.3 as conditions.
    #[test]
    fn vanilla_table() {
        // Periscope with a working turret: everything hidden, chat too.
        let mut h = Hiding::default();
        h.step(Some(1), Conditions::default());
        let ev = h.step(Some(1), periscope(false));
        assert_eq!(ev.crew_list, Some(true));
        assert_eq!(ev.chat, None, "no focus target yet");
        let ev = h.step(Some(1), periscope(true));
        assert_eq!(ev.chat, Some(true));
        let v = periscope(true).visibility();
        assert!(!v.inventory_drawn && !v.inventory_input && !v.portrait && !v.reports);
        // Defendable position / boarding pod: H and L without F; chat stays.
        let mut h = Hiding::default();
        h.step(Some(1), Conditions::default());
        let ev = h.step(Some(1), periscope(false));
        assert_eq!(
            ev,
            Events {
                crew_list: Some(true),
                chat: None
            }
        );
        // Buttons, switches: picked only, nothing changes.
        let mut h = Hiding::default();
        h.step(Some(1), Conditions::default());
        assert_eq!(h.step(Some(1), Conditions::default()), Events::default());
        assert!(Conditions::default().visibility().inventory_drawn);
        // Beds and chairs: secondary selection, no primary item: nothing.
        let bed = Conditions {
            selected: false,
            controller_user: true,
            ..Conditions::default()
        };
        let mut h = Hiding::default();
        h.step(Some(1), Conditions::default());
        assert_eq!(h.step(Some(1), bed), Events::default());
        let v = bed.visibility();
        assert!(v.inventory_drawn && v.inventory_input && v.portrait && v.reports);
        // Nav terminal, reactor, fabricator: only the crew list hides.
        let machine = Conditions {
            selected: true,
            ..Conditions::default()
        };
        let mut h = Hiding::default();
        h.step(Some(1), Conditions::default());
        assert_eq!(
            h.step(Some(1), machine),
            Events {
                crew_list: Some(true),
                chat: None
            }
        );
        assert!(machine.visibility().inventory_drawn && machine.visibility().reports);
    }

    #[test]
    fn returning_and_one_shot() {
        let mut h = Hiding::default();
        h.step(Some(1), Conditions::default());
        h.step(Some(1), periscope(true));
        // Holding the periscope: no repeated events (the player may reopen).
        assert_eq!(h.step(Some(1), periscope(true)), Events::default());
        // Losing and regaining the target does not fire again.
        assert_eq!(h.step(Some(1), periscope(false)), Events::default());
        assert_eq!(h.step(Some(1), periscope(true)), Events::default());
        // Deselect: both come back on that frame.
        let ev = h.step(Some(1), Conditions::default());
        assert_eq!(
            ev,
            Events {
                crew_list: Some(false),
                chat: Some(false)
            }
        );
        // A new use fires again.
        h.step(Some(1), periscope(false));
        assert_eq!(h.step(Some(1), periscope(true)).chat, Some(true));
        // The locked flag follows the connection-panel exception.
        let panel = Conditions {
            locked: false,
            ..periscope(false)
        };
        let v = panel.visibility();
        assert!(!v.inventory_drawn && v.inventory_input, "§2.6 quirk");
    }

    #[test]
    fn switching() {
        let mut h = Hiding::default();
        h.step(Some(1), Conditions::default());
        let ev = h.step(Some(2), periscope(true));
        assert_eq!(
            ev,
            Events {
                crew_list: Some(true),
                chat: Some(true)
            }
        );
        let ev = h.step(Some(1), Conditions::default());
        assert_eq!(
            ev,
            Events {
                crew_list: Some(false),
                chat: Some(false)
            }
        );
    }
}
