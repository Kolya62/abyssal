// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! An example to begin a mod with: whoever says "status" hears how they are, medicine from a full bottle
//! works a little better, and worn items are looked through on several cores.

use std::cell::Cell;

use abyssal_mod_api::{
    Argument, Level, Mod, Moment, Thing, ThingKind, Value, Verdict, game,
};

struct Example;

thread_local! {
    /// Seconds until the items are looked through again.
    static NEXT_LOOK: Cell<f32> = const { Cell::new(5.0) };
}

/// Below this part of its condition an item is reported.
const WORN: f64 = 20.0;

impl Mod for Example {
    fn start() {
        game::log(Level::Info, "the example mod runs");
        game::listen("item.applyTreatment");
        game::patch("Barotrauma.Character", "Speak", Moment::Before);
    }

    fn update(seconds: f32) {
        let next = NEXT_LOOK.get() - seconds;
        if next > 0.0 {
            NEXT_LOOK.set(next);
            return;
        }
        NEXT_LOOK.set(60.0);
        game::spread("worn items", &game::all(ThingKind::Item));
    }

    fn before(_type: &str, _method: &str, this: &Value, arguments: &[Argument]) -> Verdict {
        let said = arguments.iter().find(|a| a.name == "message");
        let (Some(speaker), Some(Value::Text(text))) = (this.thing(), said.map(|a| &a.value))
        else {
            return Verdict::Proceed;
        };
        if !text.eq_ignore_ascii_case("status") {
            return Verdict::Proceed;
        }
        let ills = game::afflictions(speaker);
        let text = if ills.is_empty() {
            "I am fine.".to_owned()
        } else {
            let one = |s: &abyssal_mod_api::Strength| format!("{} {:.0}", s.affliction, s.amount);
            ills.iter().map(one).collect::<Vec<_>>().join(", ")
        };
        Verdict::Change(vec![Argument {
            name: "message".to_owned(),
            value: Value::Text(text),
        }])
    }

    fn event(_name: &str, arguments: &[Value]) -> Value {
        // The item, who uses it, who gets it.
        let thing = |i: usize| arguments.get(i).and_then(Value::thing);
        if let (Some(item), Some(patient)) = (thing(0), thing(2))
            && game::has_tag(item, "medical")
            && game::get(item, "condition").number() >= Some(99.0)
        {
            game::relieve(patient, "bleeding", 1.0, None);
        }
        Value::Nothing
    }

    fn chunk(_job: &str, things: &[Thing]) {
        for item in things {
            let condition = game::get(*item, "condition").number();
            if condition.is_some_and(|c| c > 0.0 && c < WORN) {
                let name = game::name(*item);
                game::log(Level::Info, &format!("{name} is nearly worn out"));
            }
        }
    }
}

abyssal_mod_api::run!(Example);
