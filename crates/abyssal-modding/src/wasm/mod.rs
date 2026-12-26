// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rust mods: WebAssembly modules in a sandbox (ADR 0007, ADR 0036). The interface is
//! `wit/abyssal-mod.wit`.

mod commands;
mod copies;
mod game;
mod interface;
pub mod manifest;

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_net::round_scripts::{ScriptClient, ScriptNews, ScriptWishes};
use abyssal_sim::sim::scripting::{Arg, Args, Method, ModHost, Target};
use bevy_ecs::prelude::{Resource, World};
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, StoreLimitsBuilder};

use crate::facts;
use crate::files::Files;
use crate::hosts::{self, Language};
use crate::lua::Line;
use crate::registry::{Registry, When};
use game::{Asked, State, to_target, to_thing};
use manifest::Manifest;

use interface::abyssal::modding::types::{Argument, Level, Point, Strength, Value};
use interface::exports::abyssal::modding::events::Verdict;
use interface::{Module, ModulePre};

/// How many instructions a call may take, about a tenth of a second.
const FUEL: u64 = 200_000_000;
/// How many it may take to start.
const FUEL_TO_START: u64 = 5_000_000_000;
/// How much memory a module may have, in bytes.
const MEMORY: usize = 256 * 1024 * 1024;
/// How deep changes may set off changes.
const DEEPEST: u32 = 16;
/// How the name of a file in the mod's package begins.
const PACKAGE: &str = "package/";

/// Why a module does not run.
#[derive(Debug, thiserror::Error)]
pub enum ModuleError {
    /// A file is missing.
    #[error("`{0}`: {1}")]
    File(String, std::io::Error),
    /// The manifest says something that cannot be.
    #[error("the manifest abyssal-mod.toml is wrong: {0}")]
    Manifest(String),
    /// It is made for another version of the interface.
    #[error("it is made for version {0} of the interface; this Abyssal has {api}", api = manifest::API)]
    Api(String),
    /// It is no module for this interface.
    #[error("{0}")]
    Module(String),
}

/// A mod whose module may run: the player has switched it on.
#[derive(Debug, Clone)]
pub struct Mod {
    /// The package's name.
    pub name: String,
    /// Its folder.
    pub root: PathBuf,
}

/// In what kind of game the modules run.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// The mods in load order.
    pub mods: Vec<Mod>,
    /// Where mods keep what they write.
    pub data: PathBuf,
    /// The modules of a server.
    pub server: bool,
    /// Several players.
    pub multiplayer: bool,
}

/// What a module and its copies have in common.
pub struct Shared {
    engine: Engine,
    module: ModulePre<State>,
    /// The package's folder as mods name it.
    root: PathBuf,
    files: Files,
    server: bool,
    multiplayer: bool,
}

impl Shared {
    /// The path of a file by the name a mod gives it. A mod writes only into its own folder.
    fn path(&self, name: &str) -> String {
        let name = name.strip_prefix(PACKAGE).unwrap_or(name);
        self.root.join(name).to_string_lossy().into_owned()
    }

    /// A new instance that remembers nothing.
    fn fresh(self: &Arc<Self>, copy: bool) -> wasmtime::Result<(Store<State>, Module)> {
        let state = State {
            limits: StoreLimitsBuilder::new().memory_size(MEMORY).build(),
            shared: Arc::clone(self),
            world: None,
            clients: Arc::default(),
            starting: false,
            copy,
            asked: Asked::default(),
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(FUEL)?;
        let module = self.module.instantiate(&mut store)?;
        Ok((store, module))
    }
}

/// A module that runs.
struct Running {
    store: Store<State>,
    module: Module,
}

struct Slot {
    name: String,
    /// `None` while it is called, and for good once it has failed.
    running: Option<Running>,
}

/// The Rust mods of a world.
#[derive(Resource, Default)]
struct Modules {
    slots: Vec<Slot>,
    registry: Registry<usize>,
    /// Which modules listen to which messages.
    receivers: Vec<(String, usize)>,
    clients: Arc<Vec<ScriptClient>>,
    wishes: ScriptWishes,
    lines: Vec<Line>,
    /// Lies in the world's place while a module sees the world.
    spare: Option<World>,
    depth: u32,
}

impl Modules {
    fn write(&mut self, text: String, error: bool) {
        if error {
            tracing::warn!("{text}");
        } else {
            tracing::info!("{text}");
        }
        if self.lines.len() < 10_000 {
            self.lines.push(Line { text, error });
        }
    }
}

fn engine() -> wasmtime::Result<Engine> {
    let mut config = Config::new();
    config.consume_fuel(true);
    // Checks in the code instead of a fault the system reports: .NET, which C# mods run in, has handlers of
    // its own for these faults in the same program.
    config.signals_based_traps(false);
    Engine::new(&config)
}

/// Turns the file into a component, if it is a plain module with the interface's description in it.
fn component(engine: &Engine, bytes: &[u8]) -> Result<Component, ModuleError> {
    let wrong = |e: String| ModuleError::Module(e);
    // The fifth byte tells the version: 1 is that of plain modules.
    let encoded;
    let bytes = if bytes.get(4..8) == Some(&[1, 0, 0, 0]) {
        encoded = wit_component::ComponentEncoder::default()
            .module(bytes)
            .and_then(|e| e.validate(true).encode())
            .map_err(|e| wrong(format!("it is no module of Abyssal's interface: {e:#}")))?;
        &encoded[..]
    } else {
        bytes
    };
    Component::new(engine, bytes).map_err(|e| wrong(format!("{e:#}")))
}

/// Loads the module of a package. `None`: it does not run on this side.
fn load(
    engine: &Engine,
    of: &Mod,
    settings: &Settings,
) -> Result<Option<Arc<Shared>>, ModuleError> {
    let (manifest, bytes) = Manifest::load(&of.root)?;
    if !manifest.side.runs(settings.server, settings.multiplayer) {
        return Ok(None);
    }
    let component = component(engine, &bytes)?;
    let mut linker: Linker<State> = Linker::new(engine);
    let module = Module::add_to_linker::<_, HasSelf<_>>(&mut linker, |s| s)
        .and_then(|()| linker.instantiate_pre(&component))
        .and_then(ModulePre::new)
        .map_err(|e| {
            // Rust's own library asks for these when it is built for another target.
            let text = format!("{e:#}");
            let hint = if text.contains("wasi") {
                "; build it for the target wasm32-unknown-unknown"
            } else {
                ""
            };
            ModuleError::Module(format!("{text}{hint}"))
        })?;
    Ok(Some(Arc::new(Shared {
        engine: engine.clone(),
        module,
        files: Files::new([(of.name.as_str(), of.root.as_path())], &settings.data),
        root: of.root.clone(),
        server: settings.server,
        multiplayer: settings.multiplayer,
    })))
}

/// Starts the modules of all mods. Ends those that run.
pub fn start(world: &mut World, settings: &Settings) {
    stop(world);
    if settings.mods.is_empty() {
        return;
    }
    let mut modules = Modules::default();
    let engine = match engine() {
        Ok(engine) => engine,
        Err(e) => {
            tracing::error!("Rust mods cannot run on this computer: {e:#}");
            return;
        }
    };
    for of in &settings.mods {
        let ready = load(&engine, of, settings).and_then(|shared| {
            let Some(shared) = shared else {
                return Ok(None);
            };
            let fresh = shared.fresh(false);
            fresh
                .map(Some)
                .map_err(|e| ModuleError::Module(format!("{e:#}")))
        });
        match ready {
            Ok(Some((store, module))) => modules.slots.push(Slot {
                name: of.name.clone(),
                running: Some(Running { store, module }),
            }),
            Ok(None) => {}
            Err(e) => modules.write(format!("[{}] the mod does not run: {e}", of.name), true),
        }
    }
    let count = modules.slots.len();
    world.insert_resource(modules);
    hosts::set(world, Language::Rust, Some(Arc::new(RustHost)));
    for i in 0..count {
        call(world, i, |r| {
            r.store.set_fuel(FUEL_TO_START)?;
            r.store.data_mut().starting = true;
            let done = r.module.abyssal_modding_events().call_start(&mut r.store);
            r.store.data_mut().starting = false;
            done
        });
    }
}

/// The round is over: ends all modules.
pub fn stop(world: &mut World) {
    let count = world.get_resource::<Modules>().map_or(0, |m| m.slots.len());
    for i in 0..count {
        call(world, i, |r| {
            r.module.abyssal_modding_events().call_end(&mut r.store)
        });
    }
    if world.remove_resource::<Modules>().is_some() {
        hosts::set(world, Language::Rust, None);
    }
}

/// Calls a module and does what it has asked for. A module that fails is ended.
fn call<R>(
    world: &mut World,
    index: usize,
    act: impl FnOnce(&mut Running) -> wasmtime::Result<R>,
) -> Option<R> {
    let mut modules = world.get_resource_mut::<Modules>()?;
    let mut running = modules.slots.get_mut(index)?.running.take()?;
    let spare = modules.spare.take().unwrap_or_default();
    let clients = Arc::clone(&modules.clients);
    // The world is the module's for the time of the call, to look at.
    let still = Arc::new(std::mem::replace(world, spare));
    let state = running.store.data_mut();
    state.world = Some(Arc::clone(&still));
    state.clients = clients;
    let result = { running.store.set_fuel(FUEL) }.and_then(|()| act(&mut running));
    let state = running.store.data_mut();
    state.world = None;
    let asked = std::mem::take(&mut state.asked);
    let spare = std::mem::replace(world, only(still));
    let mut modules = world.get_resource_mut::<Modules>()?;
    modules.spare = Some(spare);
    let name = modules.slots.get(index)?.name.clone();
    for (level, text) in asked.lines {
        modules.write(format!("[{name}] {text}"), matches!(level, Level::Error));
    }
    let value = match result {
        Ok(value) => value,
        Err(e) => {
            modules.write(
                format!("[{name}] the mod has failed and is ended: {e:#}"),
                true,
            );
            return None;
        }
    };
    if let Some(slot) = modules.slots.get_mut(index) {
        slot.running = Some(running);
    }
    for event in asked.events {
        modules.registry.add(&event, Some(&name), index);
    }
    for (of, method, when) in asked.patches {
        modules
            .registry
            .patch(Some(&name), &of, &method, when, index);
    }
    for message in asked.messages {
        if modules.receivers.iter().all(|(m, _)| *m != message) {
            modules.wishes.listens.push(message.clone());
        }
        modules.receivers.push((message, index));
    }
    modules.wishes.posts.extend(asked.posts);
    if asked.commands.is_empty() {
        return Some(value);
    }
    if modules.depth >= DEEPEST {
        modules.write(
            format!("[{name}] changes set off changes without end"),
            true,
        );
        return Some(value);
    }
    modules.depth += 1;
    for command in asked.commands {
        let what = format!("{command:?}");
        if !command.apply(world) {
            tracing::debug!("[{name}] not done: {what}");
        }
    }
    if let Some(mut modules) = world.get_resource_mut::<Modules>() {
        modules.depth = modules.depth.saturating_sub(1);
    }
    Some(value)
}

/// The world back from its last owner. The copies that have worked with it are gone when a call returns; if
/// one still lets go of it on another core, this waits for that moment.
fn only(mut still: Arc<World>) -> World {
    loop {
        match Arc::try_unwrap(still) {
            Ok(world) => return world,
            Err(shared) => still = shared,
        }
        std::thread::yield_now();
    }
}

/// Time goes by: once for every tick.
pub fn update(world: &mut World, seconds: f32) {
    let count = world.get_resource::<Modules>().map_or(0, |m| m.slots.len());
    for i in 0..count {
        call(world, i, |r| {
            r.module
                .abyssal_modding_events()
                .call_update(&mut r.store, seconds)
        });
    }
}

/// The lines modules have written since the last time.
pub fn take_lines(world: &mut World) -> Vec<Line> {
    { world.get_resource_mut::<Modules>() }
        .map_or_else(Vec::new, |mut m| std::mem::take(&mut m.lines))
}

/// Tells the modules who is there and what has come, and returns what they want of the session.
pub fn exchange(world: &mut World, news: &ScriptNews) -> ScriptWishes {
    let Some(mut modules) = world.get_resource_mut::<Modules>() else {
        return ScriptWishes::default();
    };
    if *modules.clients != news.clients {
        modules.clients = Arc::new(news.clients.clone());
    }
    let receivers = modules.receivers.clone();
    for (from, message) in &news.messages {
        for (_, i) in receivers.iter().filter(|(name, _)| *name == message.name) {
            call(world, *i, |r| {
                let events = r.module.abyssal_modding_events();
                events.call_message(&mut r.store, &message.name, message.body(), *from)
            });
        }
    }
    { world.get_resource_mut::<Modules>() }
        .map(|mut m| std::mem::take(&mut m.wishes))
        .unwrap_or_default()
}

// --- what the simulation calls ---

fn from_arg(world: &World, arg: &Arg) -> Value {
    let thing = |t: Target| Value::Thing(to_thing(t));
    let strengths = |list: &[(usize, f32)]| {
        let named = list.iter().filter_map(|(prefab, amount)| {
            Some(Strength {
                affliction: facts::affliction_prefab(world, *prefab)?.identifier.clone(),
                amount: *amount,
            })
        });
        Value::Afflictions(named.collect())
    };
    match arg {
        Arg::Nil | Arg::Element(_) => Value::Nothing,
        Arg::Bool(v) => Value::Flag(*v),
        Arg::Number(v) => Value::Number(*v),
        Arg::Text(v) | Arg::Message(_, v, ..) => Value::Text(v.clone()),
        Arg::Vector([x, y]) => Value::At(Point { x: *x, y: *y }),
        Arg::Thing(t) => thing(*t),
        Arg::Entity(e) if facts::is_character(world, *e) => thing(Target::Character(*e)),
        Arg::Entity(e) => thing(Target::Item(*e)),
        Arg::Health(e) | Arg::Body(e) => thing(Target::Character(*e)),
        Arg::Things(all) => Value::Things(all.iter().map(|t| to_thing(*t)).collect()),
        Arg::Affliction(prefab, strength) => strengths(&[(*prefab, *strength)]),
        Arg::Afflictions(list) | Arg::AttackResult(list, _) => strengths(list),
    }
}

fn to_arg(value: Value) -> Arg {
    match value {
        Value::Nothing | Value::Afflictions(_) => Arg::Nil,
        Value::Flag(v) => Arg::Bool(v),
        Value::Number(v) => Arg::Number(v),
        Value::Text(v) => Arg::Text(v),
        Value::At(p) => Arg::Vector([p.x, p.y]),
        Value::Thing(t) => to_target(t).map_or(Arg::Nil, Arg::Thing),
        Value::Things(all) => Arg::Things(all.into_iter().filter_map(to_target).collect()),
    }
}

struct RustHost;

fn listeners(world: &World, event: &str) -> Vec<usize> {
    let modules = world.get_resource::<Modules>();
    modules.map_or_else(Vec::new, |m| m.registry.listeners(event))
}

fn patches(world: &World, method: Method, when: When) -> Vec<usize> {
    let modules = world.get_resource::<Modules>();
    modules.map_or_else(Vec::new, |m| {
        m.registry.patches(method.of, method.name, when)
    })
}

fn arguments(world: &World, args: &Args) -> Vec<Argument> {
    let one = |(name, arg): &(&'static str, Arg)| Argument {
        name: (*name).to_owned(),
        value: from_arg(world, arg),
    };
    args.iter().map(one).collect()
}

impl ModHost for RustHost {
    fn hears(&self, world: &World, event: &str) -> bool {
        { world.get_resource::<Modules>() }.is_some_and(|m| m.registry.hears(event))
    }

    fn event(&self, world: &mut World, event: &str, args: Vec<Arg>) -> Arg {
        let values: Vec<Value> = args.iter().map(|a| from_arg(world, a)).collect();
        let mut answer = Arg::Nil;
        for i in listeners(world, event) {
            let given = call(world, i, |r| {
                r.module
                    .abyssal_modding_events()
                    .call_event(&mut r.store, event, &values)
            });
            match given.map(to_arg) {
                None | Some(Arg::Nil) => {}
                Some(given) => answer = given,
            }
        }
        answer
    }

    fn patched(&self, world: &World, of: &str, method: &str) -> bool {
        { world.get_resource::<Modules>() }.is_some_and(|m| m.registry.patched(of, method))
    }

    fn before(&self, world: &mut World, method: Method, this: Arg, args: &mut Args) -> Option<Arg> {
        for i in patches(world, method, When::Before) {
            let (this, sent) = (from_arg(world, &this), arguments(world, args));
            let verdict = call(world, i, |r| {
                let events = r.module.abyssal_modding_events();
                events.call_before(&mut r.store, method.of, method.name, &this, &sent)
            });
            match verdict {
                None | Some(Verdict::Proceed) => {}
                Some(Verdict::Replace(value)) => return Some(to_arg(value)),
                Some(Verdict::Change(changed)) => {
                    for change in changed {
                        let known = args.iter_mut().find(|(name, _)| *name == change.name);
                        if let Some((_, arg)) = known {
                            *arg = to_arg(change.value);
                        }
                    }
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
        for i in patches(world, method, When::After) {
            let outcome = from_arg(world, now.as_ref().unwrap_or(&value));
            let (this, sent) = (from_arg(world, &this), arguments(world, args));
            let given = call(world, i, |r| {
                let events = r.module.abyssal_modding_events();
                events.call_after(&mut r.store, method.of, method.name, &this, &sent, &outcome)
            });
            now = given.flatten().map(to_arg).or(now);
        }
        now
    }
}
