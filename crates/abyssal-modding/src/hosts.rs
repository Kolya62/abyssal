// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Mods of several languages at once: the simulation calls one host, which calls them all in a
//! fixed order (ADR 0036).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use abyssal_sim::sim::mod_bodies::Touch;
use abyssal_sim::sim::scripting::{Arg, Args, Method, ModHost, Mods, Moment};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, Resource, World};

use crate::pace;

/// The languages in the order in which their mods are called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Language {
    /// LuaCs scripts.
    Lua,
    /// WebAssembly modules.
    Rust,
    /// Assemblies in .NET.
    CSharp,
}

#[derive(Resource, Default, Clone)]
struct Hosts(BTreeMap<Language, Arc<dyn ModHost>>);

/// Lets the simulation call the mods of a language from now on, or with `None` not any more.
pub fn set(world: &mut World, language: Language, host: Option<Arc<dyn ModHost>>) {
    let mut hosts = world.get_resource_or_init::<Hosts>();
    match host {
        Some(host) => hosts.0.insert(language, host),
        None => hosts.0.remove(&language),
    };
    let mut all: Vec<_> = hosts.0.values().cloned().collect();
    if pace::wanted() {
        let named = { hosts.0.iter() }.map(|(l, h)| Arc::new(Timed(*l, Arc::clone(h))) as _);
        all = named.collect();
        pace::prepare(world);
    }
    match <[_; 1]>::try_from(all) {
        Ok([one]) => world.insert_resource(Mods(one)),
        Err(none) if none.is_empty() => {
            world.remove_resource::<Mods>();
        }
        Err(all) => world.insert_resource(Mods(Arc::new(All(all)))),
    }
}

/// The mods of a language with a clock beside them.
struct Timed(Language, Arc<dyn ModHost>);

impl Timed {
    fn end(&self, world: &World, begun: Option<Instant>, what: &str, name: &str) {
        pace::end(world, begun, || format!("{:?}: {what} {name}", self.0));
    }
}

impl ModHost for Timed {
    fn hears(&self, world: &World, event: &str) -> bool {
        let begun = pace::begin();
        let answer = self.1.hears(world, event);
        self.end(world, begun, "hears?", "");
        answer
    }

    fn event(&self, world: &mut World, event: &str, args: Vec<Arg>) -> Arg {
        let begun = pace::begin();
        let answer = self.1.event(world, event, args);
        self.end(world, begun, "event", event);
        answer
    }

    fn patched(&self, world: &World, of: &str, method: &str) -> bool {
        let begun = pace::begin();
        let answer = self.1.patched(world, of, method);
        self.end(world, begun, "patched?", "");
        answer
    }

    fn before(&self, world: &mut World, method: Method, this: Arg, args: &mut Args) -> Option<Arg> {
        let begun = pace::begin();
        let answer = self.1.before(world, method, this, args);
        self.end(world, begun, "before", method.name);
        answer
    }

    fn after(
        &self,
        world: &mut World,
        method: Method,
        this: Arg,
        args: &Args,
        value: Arg,
    ) -> Option<Arg> {
        let begun = pace::begin();
        let answer = self.1.after(world, method, this, args, value);
        self.end(world, begun, "after", method.name);
        answer
    }

    fn component(
        &self,
        world: &mut World,
        item: Entity,
        component: usize,
        moment: Moment<'_>,
    ) -> bool {
        let begun = pace::begin();
        let agreed = self.1.component(world, item, component, moment);
        self.end(world, begun, "component", "");
        agreed
    }

    fn saved(&self, world: &mut World, item: Entity, component: usize) -> Option<Element> {
        self.1.saved(world, item, component)
    }

    fn touched(&self, world: &mut World, touch: &Touch) -> bool {
        let begun = pace::begin();
        let held = self.1.touched(world, touch);
        self.end(world, begun, "touched", "");
        held
    }
}

struct All(Vec<Arc<dyn ModHost>>);

impl ModHost for All {
    fn hears(&self, world: &World, event: &str) -> bool {
        self.0.iter().any(|h| h.hears(world, event))
    }

    fn event(&self, world: &mut World, event: &str, args: Vec<Arg>) -> Arg {
        let mut answer = Arg::Nil;
        for host in &self.0 {
            if host.hears(world, event) {
                let given = host.event(world, event, args.clone());
                if given != Arg::Nil {
                    answer = given;
                }
            }
        }
        answer
    }

    fn patched(&self, world: &World, of: &str, method: &str) -> bool {
        self.0.iter().any(|h| h.patched(world, of, method))
    }

    fn before(&self, world: &mut World, method: Method, this: Arg, args: &mut Args) -> Option<Arg> {
        for host in &self.0 {
            if host.patched(world, method.of, method.name) {
                let value = host.before(world, method, this.clone(), args);
                if value.is_some() {
                    return value;
                }
            }
        }
        None
    }

    fn after(
        &self,
        world: &mut World,
        method: Method,
        this: Arg,
        args: &Args,
        value: Arg,
    ) -> Option<Arg> {
        let mut now = None;
        for host in &self.0 {
            if host.patched(world, method.of, method.name) {
                let given = now.clone().unwrap_or_else(|| value.clone());
                now = host.after(world, method, this.clone(), args, given).or(now);
            }
        }
        now
    }

    /// Each component belongs to one of them; the others agree to nothing.
    fn component(
        &self,
        world: &mut World,
        item: Entity,
        component: usize,
        moment: Moment<'_>,
    ) -> bool {
        let mut agreed = false;
        for host in &self.0 {
            agreed |= host.component(world, item, component, moment);
        }
        agreed
    }

    fn saved(&self, world: &mut World, item: Entity, component: usize) -> Option<Element> {
        { self.0.iter() }.find_map(|h| h.saved(world, item, component))
    }

    /// Each body belongs to one of them; the others hold everything up.
    fn touched(&self, world: &mut World, touch: &Touch) -> bool {
        self.0.iter().all(|h| h.touched(world, touch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers with a number; adds it to what a method gives.
    struct Says(f64);

    impl ModHost for Says {
        fn hears(&self, _: &World, event: &str) -> bool {
            event == "a"
        }
        fn event(&self, _: &mut World, _: &str, _: Vec<Arg>) -> Arg {
            if self.0 == 0.0 {
                Arg::Nil
            } else {
                Arg::Number(self.0)
            }
        }
        fn patched(&self, _: &World, _: &str, _: &str) -> bool {
            true
        }
        fn before(&self, _: &mut World, _: Method, _: Arg, _: &mut Args) -> Option<Arg> {
            (self.0 == 2.0).then_some(Arg::Bool(true))
        }
        fn after(&self, _: &mut World, _: Method, _: Arg, _: &Args, value: Arg) -> Option<Arg> {
            match value {
                Arg::Number(v) if self.0 > 0.0 => Some(Arg::Number(v + self.0)),
                _ => None,
            }
        }
    }

    #[test]
    fn all_are_asked_in_order() {
        let mut world = World::new();
        set(&mut world, Language::Rust, Some(Arc::new(Says(0.0))));
        set(&mut world, Language::Lua, Some(Arc::new(Says(1.0))));
        let host = Arc::clone(&world.resource::<Mods>().0);
        assert!(host.hears(&world, "a") && !host.hears(&world, "b"));
        // Who says nothing does not take back what the one before has said.
        assert_eq!(host.event(&mut world, "a", Vec::new()), Arg::Number(1.0));
        let use_item = abyssal_sim::sim::scripting::ITEM_USE;
        let after = |world: &mut World, host: &dyn ModHost| {
            host.after(world, use_item, Arg::Nil, &Vec::new(), Arg::Number(1.0))
        };
        assert_eq!(after(&mut world, &*host), Some(Arg::Number(2.0)));
        set(&mut world, Language::Rust, Some(Arc::new(Says(2.0))));
        let host = Arc::clone(&world.resource::<Mods>().0);
        assert_eq!(after(&mut world, &*host), Some(Arg::Number(4.0)));
        let before = host.before(&mut world, use_item, Arg::Nil, &mut Vec::new());
        assert_eq!(before, Some(Arg::Bool(true)));
        set(&mut world, Language::Lua, None);
        set(&mut world, Language::Rust, None);
        assert!(!world.contains_resource::<Mods>());
    }
}
