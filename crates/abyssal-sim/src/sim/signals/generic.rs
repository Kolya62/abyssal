// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The generic signal inputs (`activate`/`use`/`trigger_in`, `toggle`,
//! `set_active`/`set_state`) and which components take them.
//! Rules: `docs/specs/signals.md` §7.1.
//!
//! The item delivery (`sim/items.rs`) asks [`GenericInputs::for_component`]
//! once per component when the item is built and applies the generic input
//! to the component's active flag **before** the component's own handler
//! runs. A machine module that adds its own handler for an `Engine`,
//! `Sonar` or `TriggerComponent` only plugs that handler into the delivery:
//! the generic part has already run ("default first, then own").

/// How a component treats the generic inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenericInputs {
    /// Keeps the default handler entirely: the generic inputs only.
    Only,
    /// Runs the default handler first, then its own names (every name
    /// reaches the default).
    First,
    /// The default runs only for names the component does not handle
    /// itself (listed).
    Fallback(&'static [&'static str]),
    /// Replaces the default: no generic inputs.
    Replaced,
}

// Matches original behaviour: the components that keep, extend or replace
// the default signal handler (signals.md §7.1), lowercase element names.
const ONLY: &[&str] = &[
    "powered",
    "oxygengenerator",
    "fabricator",
    "deconstructor",
    "sonartransducer",
    "vent",
    "controller",
    "buttonterminal",
    "motionsensor",
    "waterdetector",
    "oxygendetector",
    "smokedetector",
    "pickable",
    "wearable",
    "idcard",
    "rangedweapon",
    "sprayer",
    "repairtool",
    "projectile",
    "propelledprojectile",
    "linedrawer",
    "outpostmanagementcomponent",
    "propulsion",
    "rope",
    "scanner",
    "wire",
    "ladder",
    "growable",
    "geneticmaterial",
    "levelresource",
    "nametag",
    "outpostterminal",
    "quality",
    "remotecontroller",
    "selectivecollidercomponent",
    "statushud",
    "swappableprosthetic",
    "turretammo",
    "linkedcontrollercharactercomponent",
];

const FIRST: &[&str] = &["engine", "sonar", "triggercomponent"];

/// Steering's own inputs (`engine-steering.md`); every other name falls
/// through to the default.
const STEERING_OWN: &[&str] = &["velocity_in"];

const REPLACED: &[&str] = &[
    "reactor",
    "singularityreactor",
    "pump",
    "door",
    "turret",
    "powercontainer",
    "powertransfer",
    "relaycomponent",
    "powerdistributor",
    "lightcomponent",
    "dockingport",
    "itemcontainer",
    "itemlabel",
    "holdable",
    "meleeweapon",
    "throwable",
    "planter",
    "minimap",
    "electricaldischarger",
    "entityspawnercomponent",
    "repairable",
    "connectionpanel",
    "circuitbox",
    // Signal components (signal-components.md) other than the sensors,
    // the button terminal and the controller.
    "andcomponent",
    "orcomponent",
    "xorcomponent",
    "notcomponent",
    "addercomponent",
    "subtractcomponent",
    "multiplycomponent",
    "dividecomponent",
    "modulocomponent",
    "exponentiationcomponent",
    "functioncomponent",
    "trigonometricfunctioncomponent",
    "equalscomponent",
    "greatercomponent",
    "memorycomponent",
    "delaycomponent",
    "oscillatorcomponent",
    "signalcheckcomponent",
    "concatcomponent",
    "regexfindcomponent",
    "colorcomponent",
    "multiplexercomponent",
    "demultiplexercomponent",
    "wificomponent",
    "terminal",
    "custominterface",
];

impl GenericInputs {
    /// The rule for a component element name (case-insensitive). A
    /// component class that does not override the handler keeps the
    /// default, so unlisted names get [`GenericInputs::Only`].
    pub fn for_component(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        let name = name.as_str();
        if ONLY.contains(&name) {
            Self::Only
        } else if name == "steering" {
            Self::Fallback(STEERING_OWN)
        } else if FIRST.contains(&name) {
            Self::First
        } else if REPLACED.contains(&name) {
            Self::Replaced
        } else {
            // A class without its own handler.
            Self::Only
        }
    }

    /// The default handler sees a signal into connection `connection`.
    pub fn reaches_default(self, connection: &str) -> bool {
        match self {
            Self::Only | Self::First => true,
            Self::Fallback(own) => !own.contains(&connection),
            Self::Replaced => false,
        }
    }
}

/// What the default handler does with a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenericInput {
    /// "Use" the item once (strength 1, user = the signal's sender).
    Use,
    /// Flip the active flag.
    Toggle,
    /// Set the active flag.
    SetActive(bool),
}

/// The default handler's reaction to `value` on `connection`, if any.
/// "True" means any value other than exactly `"0"` (§7.2).
pub fn generic_input(connection: &str, value: &str) -> Option<GenericInput> {
    let on = value != "0";
    match connection {
        "activate" | "use" | "trigger_in" if on => Some(GenericInput::Use),
        "toggle" if on => Some(GenericInput::Toggle),
        "set_active" | "set_state" => Some(GenericInput::SetActive(on)),
        _ => None,
    }
}

impl GenericInput {
    /// The new active flag given the current one; `None` for
    /// [`GenericInput::Use`].
    pub fn active_after(self, active: bool) -> Option<bool> {
        match self {
            Self::Use => None,
            Self::Toggle => Some(!active),
            Self::SetActive(on) => Some(on),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        use GenericInputs as G;
        assert_eq!(G::for_component("Powered"), G::Only);
        assert_eq!(G::for_component("MotionSensor"), G::Only);
        assert_eq!(G::for_component("Engine"), G::First);
        assert_eq!(G::for_component("Sonar"), G::First);
        assert_eq!(G::for_component("TriggerComponent"), G::First);
        assert_eq!(G::for_component("Pump"), G::Replaced);
        assert_eq!(G::for_component("LightComponent"), G::Replaced);
        assert_eq!(G::for_component("WifiComponent"), G::Replaced);
        assert_eq!(G::for_component("Reactor"), G::Replaced);
        let steering = G::for_component("Steering");
        assert!(!steering.reaches_default("velocity_in"));
        assert!(steering.reaches_default("toggle"));
        assert!(!G::Replaced.reaches_default("toggle"));
        for name in ONLY {
            assert_eq!(G::for_component(name), G::Only, "{name}");
        }
    }

    #[test]
    fn inputs() {
        use GenericInput as I;
        assert_eq!(generic_input("toggle", "1"), Some(I::Toggle));
        assert_eq!(generic_input("toggle", "0"), None);
        assert_eq!(generic_input("toggle", ""), Some(I::Toggle));
        assert_eq!(generic_input("set_state", "0"), Some(I::SetActive(false)));
        assert_eq!(
            generic_input("set_active", "false"),
            Some(I::SetActive(true))
        );
        assert_eq!(generic_input("trigger_in", "0.0"), Some(I::Use));
        assert_eq!(generic_input("use", "0"), None);
        assert_eq!(generic_input("signal_in", "1"), None);
        assert_eq!(I::Toggle.active_after(true), Some(false));
        assert_eq!(I::Use.active_after(true), None);
    }
}
