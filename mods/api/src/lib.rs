// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a Rust mod for Abyssal is written with (`docs/adr/0036-how-rust-mods-run.md`).
//!
//! A mod is a crate of the kind `cdylib` for the target `wasm32-unknown-unknown`. It implements
//! [`Mod`] for a type of its own and names it once: `abyssal_mod_api::run!(MyMod);`.
//!
//! The Abyssal mods exception of `LICENSE-EXCEPTIONS.md` applies to this crate: a mod may build it
//! into itself and have any licence.

/// The interface as it is generated from `abyssal-mod.wit`.
#[allow(missing_docs)]
pub mod interface {
    wit_bindgen::generate!({
        path: "../../crates/abyssal-modding/wit",
        world: "module",
        pub_export_macro: true,
        export_macro_name: "export_module",
        default_bindings_module: "abyssal_mod_api::interface",
    });
}

pub use interface::abyssal::modding::game;
pub use interface::abyssal::modding::types::{
    Argument, Destination, Level, Moment, Player, Point, Strength, Thing, ThingKind, Value,
};
pub use interface::exports::abyssal::modding::events::{Guest, Verdict};

/// A mod. Everything but [`Mod::start`] can be left out.
///
/// The functions have no `self`: what a mod remembers lies in a `static` with a `Cell` or `RefCell` in a
/// `thread_local!`. It lasts for a round.
pub trait Mod {
    /// The round begins: here a mod says what it listens to.
    fn start();
    /// A tick is over: 60 in a second.
    fn update(_seconds: f32) {}
    /// Something the mod listens to happens.
    fn event(_name: &str, _arguments: &[Value]) -> Value {
        Value::Nothing
    }
    /// A method is about to run.
    fn before(_type: &str, _method: &str, _this: &Value, _arguments: &[Argument]) -> Verdict {
        Verdict::Proceed
    }
    /// A method has run.
    fn after(
        _type: &str,
        _method: &str,
        _this: &Value,
        _arguments: &[Argument],
        _outcome: &Value,
    ) -> Option<Value> {
        None
    }
    /// Mods on the other side have sent something.
    fn message(_name: &str, _content: &[u8], _sender: Option<u8>) {}
    /// A part of what [`game::spread`] has shared among the cores. It runs in a copy of the mod that
    /// remembers nothing.
    fn chunk(_job: &str, _things: &[Thing]) {}
    /// The round is over.
    fn end() {}
}

/// Names the mod's type to Abyssal. Once in a mod.
#[macro_export]
macro_rules! run {
    ($mod:ty) => {
        struct AbyssalModule;

        impl $crate::Guest for AbyssalModule {
            fn start() {
                // What goes wrong is written into the log before the mod is ended.
                ::std::panic::set_hook(::std::boxed::Box::new(|panic| {
                    $crate::game::log($crate::Level::Error, &panic.to_string());
                }));
                <$mod as $crate::Mod>::start();
            }
            fn update(seconds: f32) {
                <$mod as $crate::Mod>::update(seconds);
            }
            fn event(name: String, arguments: Vec<$crate::Value>) -> $crate::Value {
                <$mod as $crate::Mod>::event(&name, &arguments)
            }
            fn before(
                of: String,
                method: String,
                this: $crate::Value,
                arguments: Vec<$crate::Argument>,
            ) -> $crate::Verdict {
                <$mod as $crate::Mod>::before(&of, &method, &this, &arguments)
            }
            fn after(
                of: String,
                method: String,
                this: $crate::Value,
                arguments: Vec<$crate::Argument>,
                outcome: $crate::Value,
            ) -> Option<$crate::Value> {
                <$mod as $crate::Mod>::after(&of, &method, &this, &arguments, &outcome)
            }
            fn message(name: String, content: Vec<u8>, sender: Option<u8>) {
                <$mod as $crate::Mod>::message(&name, &content, sender);
            }
            fn chunk(job: String, things: Vec<$crate::Thing>) {
                <$mod as $crate::Mod>::chunk(&job, &things);
            }
            fn end() {
                <$mod as $crate::Mod>::end();
            }
        }

        $crate::interface::export_module!(AbyssalModule);
    };
}

impl Value {
    /// The thing it is, if it is one.
    #[must_use]
    pub fn thing(&self) -> Option<Thing> {
        match self {
            Self::Thing(thing) => Some(*thing),
            _ => None,
        }
    }

    /// The number it is, if it is one.
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    /// Whether it is `true`.
    #[must_use]
    pub fn is_true(&self) -> bool {
        matches!(self, Self::Flag(true))
    }
}
