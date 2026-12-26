// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lua mods as LuaCs runs them. Rules: `docs/specs/lua-mods.md`; decisions: ADR 0035.

mod engine;
mod enums;
mod globals;
mod gui;
mod members;
mod network;
mod things;

use abyssal_lua::{Arithmetic, Error, Host, Str, Vm};
use bevy_ecs::prelude::World;

/// A function a script has given, as the windows keep it.
pub use abyssal_lua::KeptId as Kept;
pub(crate) use engine::PAUSE_MENU;
pub use engine::{
    Line, Mod, Scripts, Settings, Texts, command, command_names, pause_menu, round, start, stop,
    take_lines, update, widget_used, windows,
};
pub use network::exchange;
pub use things::Thing;

/// The game as the interpreter sees it.
#[derive(Debug)]
pub struct Game;

/// What scripts work on for the time of a call.
pub struct Stage<'a> {
    /// The simulation's world.
    pub world: &'a mut World,
}

pub(crate) type Machine = Vm<Game>;
pub(crate) type Value = abyssal_lua::Value<Game>;
pub(crate) type Values = abyssal_lua::Values<Game>;
pub(crate) type Result<T> = abyssal_lua::Result<T, Game>;

impl Host for Game {
    type Object = Thing;
    type Context<'a> = Stage<'a>;

    fn hash(thing: &Thing) -> u64 {
        thing.hash_value()
    }

    fn index(vm: &mut Machine, cx: &mut Stage<'_>, thing: &Thing, key: &Value) -> Result<Value> {
        members::get(vm, cx, thing, key)
    }

    fn set_index(
        vm: &mut Machine,
        cx: &mut Stage<'_>,
        thing: &Thing,
        key: &Value,
        value: Value,
    ) -> Result<()> {
        members::set(vm, cx, thing, key, &value)
    }

    fn call(vm: &mut Machine, cx: &mut Stage<'_>, thing: &Thing, args: Values) -> Result<Values> {
        match thing {
            Thing::Method(method) => members::call(vm, cx, &method.0, method.1, &args),
            Thing::Type(name) => globals::construct(vm, cx, name, &args),
            Thing::Unknown(_) => {
                engine::missing(vm, cx.world, thing, "new()");
                Ok(vec![Value::Nil])
            }
            other => {
                let text = other.text(cx.world);
                Err(Error::new(format!("attempt to call '{text}'")))
            }
        }
    }

    fn text(_vm: &mut Machine, cx: &mut Stage<'_>, thing: &Thing) -> Str {
        Str::new(&thing.text(cx.world))
    }

    fn equals(_vm: &mut Machine, _cx: &mut Stage<'_>, thing: &Thing, other: &Value) -> bool {
        thing.equals(other)
    }

    fn arithmetic(with: Arithmetic, a: &Value, b: &Value) -> Option<Value> {
        things::arithmetic(with, a, b)
    }

    fn items(vm: &mut Machine, cx: &mut Stage<'_>, thing: &Thing) -> Option<Values> {
        members::items(vm, cx, thing)
    }
}
