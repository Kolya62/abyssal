// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Starts scripts, calls them and ends them (`docs/specs/lua-mods.md` §1, §2, §4, §5).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_lua::{KeptId, Vm};
use abyssal_sim::sim::scripting::{self, Arg, Args, Method, ModHost, Mods, Put};
use bevy_ecs::prelude::{Entity, Mut, Resource, World};

use super::things::Thing;
use super::{Game, Machine, Stage, Value, Values, globals, gui};
use crate::files::Files;
use crate::hosts::{self, Language};
use crate::network::Network;
use crate::registry::{Registry, When};
use crate::windows::{Deed, WidgetId, Windows};

/// A mod whose scripts may run: the player has switched it on.
#[derive(Debug, Clone)]
pub struct Mod {
    /// The package's name.
    pub name: String,
    /// Its folder.
    pub root: PathBuf,
    /// Its number in the Workshop, if it has one.
    pub workshop_id: Option<u64>,
}

/// The game's texts by their identifiers.
pub type Texts = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// In what kind of game the scripts run.
#[derive(Clone, Default)]
pub struct Settings {
    /// The mods in load order.
    pub mods: Vec<Mod>,
    /// All enabled packages, also those without scripts, in load order.
    pub packages: Vec<Mod>,
    /// Where mods keep what they write.
    pub data: PathBuf,
    /// The scripts of a server.
    pub server: bool,
    /// Several players.
    pub multiplayer: bool,
    /// The texts of the player's language.
    pub texts: Option<Texts>,
}

/// A line scripts have written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The text.
    pub text: String,
    /// Something has gone wrong.
    pub error: bool,
}

pub(super) use crate::SHARED;

/// An item a script has asked for; it is made after the tick.
#[derive(Debug)]
pub(super) struct Spawn {
    pub prefab: usize,
    pub put: Put,
    pub condition: Option<f32>,
    pub quality: Option<i32>,
    /// Called with the item.
    pub function: Option<KeptId>,
}

/// The scripts of a world and all they have set up.
#[derive(Resource)]
pub struct Scripts {
    /// Somewhere else while a script runs.
    pub(super) vm: Option<Machine>,
    pub(super) registry: Registry<KeptId>,
    pub(super) files: Files,
    pub(super) settings: Settings,
    pub(super) windows: Windows<KeptId>,
    pub(super) network: Network<KeptId>,
    /// Console commands: their names in small letters, and what they call.
    commands: Vec<(Vec<String>, KeptId)>,
    pub(super) spawns: Vec<Spawn>,
    /// Items a script does not want any more.
    pub(super) removals: Vec<Entity>,
    /// A round is running.
    pub(super) round: bool,
    pub(super) paused: bool,
    /// What has been reported already.
    reported: HashSet<String>,
    /// What waits for the console.
    lines: Vec<Line>,
}

impl Scripts {
    /// The lines scripts have written since the last time.
    pub fn take_lines(&mut self) -> Vec<Line> {
        std::mem::take(&mut self.lines)
    }

    pub(super) fn write(&mut self, text: String, error: bool) {
        if error {
            tracing::warn!("{text}");
        } else {
            tracing::info!("{text}");
        }
        // A script that writes in every tick must not fill the memory.
        if self.lines.len() < 10_000 {
            self.lines.push(Line { text, error });
        }
    }

    /// `Game.AddCommand("name|other name", …)`
    pub(super) fn add_command(&mut self, names: &str, function: KeptId) {
        let names = names.split('|').map(|n| n.trim().to_lowercase()).collect();
        self.commands.push((names, function));
    }

    /// Reports something once.
    fn report(&mut self, text: String) {
        if self.reported.len() < 10_000 && self.reported.insert(text.clone()) {
            self.write(text, true);
        }
    }

    /// Everything that has been reported.
    #[must_use]
    pub fn reported(&self) -> Vec<&str> {
        let mut all: Vec<_> = self.reported.iter().map(String::as_str).collect();
        all.sort_unstable();
        all
    }
}

/// Reports what a script asks for and Abyssal does not have.
pub(super) fn missing(vm: &Machine, world: &mut World, thing: &Thing, member: &str) {
    let place = vm.place().unwrap_or_default();
    let of = thing.type_name(world);
    if let Some(mut scripts) = world.get_resource_mut::<Scripts>() {
        scripts.report(format!("{place}: Abyssal does not have {of}.{member} yet"));
    }
}

pub(super) fn report(world: &mut World, text: String) {
    if let Some(mut scripts) = world.get_resource_mut::<Scripts>() {
        scripts.report(text);
    }
}

/// Lets the simulation do something that may call scripts in turn: the machine is where the calls find
/// it for that time.
pub(super) fn lend<R>(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    act: impl FnOnce(&mut World) -> R,
) -> R {
    let place = |world: &mut World, vm: Option<Machine>| {
        world
            .get_resource_mut::<Scripts>()
            .and_then(|mut scripts| std::mem::replace(&mut scripts.vm, vm))
    };
    let mine = std::mem::take(vm);
    place(cx.world, Some(mine));
    let result = act(cx.world);
    *vm = place(cx.world, None).unwrap_or_default();
    result
}

/// Takes the machine for a call. `None`: there is none, or it is being called without
/// having been lent.
pub(super) fn with_machine<R>(
    world: &mut World,
    act: impl FnOnce(&mut Machine, &mut Stage<'_>) -> R,
) -> Option<R> {
    let mut vm = world.get_resource_mut::<Scripts>()?.vm.take()?;
    let result = act(&mut vm, &mut Stage { world });
    if let Some(mut scripts) = world.get_resource_mut::<Scripts>() {
        scripts.vm = Some(vm);
    }
    Some(result)
}

/// Calls a function of a script; an error is reported.
pub(super) fn run(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    function: KeptId,
    args: Values,
) -> Option<Values> {
    let function = vm.kept(function);
    match vm.call(cx, &function, args) {
        Ok(values) => Some(values),
        Err(error) => {
            report(cx.world, format!("[LUA ERROR] {error}"));
            None
        }
    }
}

/// Calls those who listen to an event; the last value that is not nil.
pub(super) fn tell(vm: &mut Machine, cx: &mut Stage<'_>, event: &str, args: &Values) -> Value {
    let functions = { cx.world.get_resource::<Scripts>() }
        .map_or_else(Vec::new, |s| s.registry.listeners(event));
    let mut answer = Value::Nil;
    for function in functions {
        let value = run(vm, cx, function, args.clone()).and_then(|v| v.into_iter().next());
        if let Some(value) = value.filter(|v| !v.is_nil()) {
            answer = value;
        }
    }
    answer
}

/// The scripts of a mod that run by themselves, in the order of their names.
fn autorun(root: &Path) -> Vec<PathBuf> {
    let below = |folder: &Path, name: &str| {
        let entries = std::fs::read_dir(folder).ok()?.flatten();
        let mut entries = entries.map(|e| e.path());
        entries.find(|p| {
            { p.file_name().and_then(|n| n.to_str()) }.is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
    };
    let Some(folder) = below(root, "Lua").and_then(|lua| below(&lua, "Autorun")) else {
        return Vec::new();
    };
    let mut scripts = Vec::new();
    let mut open = vec![folder];
    while let Some(folder) = open.pop() {
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = path.path();
            if path.is_dir() {
                open.push(path);
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lua"))
            {
                scripts.push(path);
            }
        }
    }
    scripts.sort();
    scripts
}

/// The name of a script in messages: the mod's name and the path inside it.
pub(super) fn script_name(settings: &Settings, path: &str) -> String {
    let inside = |of: &Mod| {
        let inside = Path::new(path).strip_prefix(&of.root).ok()?;
        // The same name on every system.
        let parts: Vec<_> = inside.iter().map(|p| p.to_string_lossy()).collect();
        Some(format!("{}/{}", of.name, parts.join("/")))
    };
    { settings.packages.iter().find_map(inside) }.unwrap_or_else(|| path.to_owned())
}

/// Reads and runs a script.
pub(super) fn run_file(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    path: &str,
    args: Values,
) -> super::Result<Values> {
    let read = { cx.world.get_resource::<Scripts>() }
        .map(|s| (s.files.read(path), script_name(&s.settings, path)));
    let Some((source, name)) = read else {
        return Ok(Vec::new());
    };
    let source = source.map_err(|e| abyssal_lua::Error::new(e.to_string()))?;
    let script = { vm.load(&source, &name) }.map_err(|e| abyssal_lua::Error::new(e.to_string()))?;
    vm.call(cx, &script, args)
}

/// Starts the scripts of all mods. Ends those that run.
pub fn start(world: &mut World, settings: Settings) {
    stop(world);
    if settings.mods.is_empty() {
        return;
    }
    let shared = settings.data.join(SHARED);
    let packages = { settings.packages.iter().map(|p| (&*p.name, &*p.root)) }
        .chain(std::iter::once((SHARED, &*shared)));
    let files = Files::new(packages, &settings.data);
    let mods = settings.mods.clone();
    let mut vm: Vm<Game> = Vm::new();
    globals::open(&mut vm, &settings);
    world.insert_resource(Scripts {
        vm: Some(vm),
        registry: Registry::default(),
        windows: Windows::default(),
        network: Network::default(),
        commands: Vec::new(),
        spawns: Vec::new(),
        removals: Vec::new(),
        files,
        settings,
        round: false,
        paused: false,
        reported: HashSet::new(),
        lines: Vec::new(),
    });
    hosts::set(world, Language::Lua, Some(Arc::new(LuaHost)));
    with_machine(world, |vm, cx| {
        for m in &mods {
            for script in autorun(&m.root) {
                let (script, root) = (script.to_string_lossy(), m.root.to_string_lossy());
                if let Err(error) = run_file(vm, cx, &script, vec![Value::text(&root)]) {
                    report(cx.world, format!("[LUA ERROR] {error}"));
                }
            }
        }
        tell(vm, cx, "loaded", &Vec::new());
    });
}

/// Ends all scripts.
pub fn stop(world: &mut World) {
    with_machine(world, |vm, cx| tell(vm, cx, "stop", &Vec::new()));
    if world.remove_resource::<Scripts>().is_some() {
        hosts::set(world, Language::Lua, None);
    }
}

/// Time goes by: once for every tick, also when the game is paused.
pub fn update(world: &mut World, seconds: f64, paused: bool) {
    let Some(mut scripts) = world.get_resource_mut::<Scripts>() else {
        return;
    };
    scripts.paused = paused;
    let due = scripts.registry.advance(seconds);
    with_machine(world, |vm, cx| {
        for function in due {
            run(vm, cx, function, Vec::new());
            vm.release(function);
        }
        tell(vm, cx, "think", &Vec::new());
        spawn_and_remove(vm, cx);
    });
}

/// Makes the items scripts have asked for and removes those they do not want.
fn spawn_and_remove(vm: &mut Machine, cx: &mut Stage<'_>) {
    let Some(mut scripts) = cx.world.get_resource_mut::<Scripts>() else {
        return;
    };
    let spawns = std::mem::take(&mut scripts.spawns);
    let removals = std::mem::take(&mut scripts.removals);
    for item in removals {
        lend(vm, cx, |w| scripting::remove_item(w, item));
    }
    for s in spawns {
        let item = lend(vm, cx, |w| {
            scripting::spawn_item(w, s.prefab, s.put, s.condition, s.quality)
        });
        if let Some(function) = s.function {
            if let Some(item) = item {
                run(vm, cx, function, vec![Thing::item(item).into()]);
            }
            vm.release(function);
        }
    }
}

/// The controls scripts have made, for the interface that shows them.
pub fn windows(world: &mut World) -> Option<Mut<'_, Windows<KeptId>>> {
    let scripts = world.get_resource_mut::<Scripts>()?;
    Some(scripts.map_unchanged(|s| &mut s.windows))
}

/// The player has done something to a control: `value` is where a slider stands or 1 for a tick, `typed` what
/// a line says.
pub fn widget_used(world: &mut World, id: WidgetId, deed: Deed, value: f32, typed: Option<String>) {
    with_machine(world, |vm, cx| gui::done(vm, cx, id, deed, value, typed));
}

/// The game's pause menu has opened or closed: scripts add their buttons to it.
pub fn pause_menu(world: &mut World, open: bool) {
    let Some(mut scripts) = world.get_resource_mut::<Scripts>() else {
        return;
    };
    let old = if open {
        scripts.windows.open_pause_menu()
    } else {
        // Scripts may still look at it once it is closed.
        scripts.windows.close_pause_menu()
    };
    with_machine(world, |vm, _| {
        for function in old {
            vm.release(function);
        }
    });
    if let Some(host) = world.get_resource::<Mods>().map(|m| Arc::clone(&m.0)) {
        host.after(world, PAUSE_MENU, Arg::Nil, &Vec::new(), Arg::Nil);
    }
}

/// The names of the console commands scripts have made, in small letters.
#[must_use]
pub fn command_names(world: &World) -> Vec<String> {
    { scripts(world).into_iter().flat_map(|s| &s.commands) }
        .flat_map(|(names, _)| names.iter().cloned())
        .collect()
}

/// Runs a console command a script has made; `false`: there is none of this name.
pub fn command(world: &mut World, name: &str, words: &[String]) -> bool {
    let wanted = name.to_lowercase();
    let function = scripts(world).and_then(|s| {
        { s.commands.iter() }
            .find(|(names, _)| names.contains(&wanted))
            .map(|(_, function)| *function)
    });
    let Some(function) = function else {
        return false;
    };
    with_machine(world, |vm, cx| {
        let words = vm.list(words.iter().map(|w| Value::text(w)));
        run(vm, cx, function, vec![words.into()]);
    });
    true
}

/// A round begins or ends.
pub fn round(world: &mut World, runs: bool) {
    let Some(mut scripts) = world.get_resource_mut::<Scripts>() else {
        return;
    };
    scripts.round = runs;
    if runs {
        // Scripts begin after the round was built: they are told now who is there.
        let order = world.get_resource::<abyssal_sim::sim::EntityOrder>();
        for character in order.map_or_else(Vec::new, |o| o.characters.clone()) {
            scripting::created(world, character);
            if abyssal_sim::sim::info::info_of(world, character).is_some() {
                scripting::equipped_for_job(world, character);
            }
        }
    }
    let event = if runs { "roundStart" } else { "roundEnd" };
    with_machine(world, |vm, cx| tell(vm, cx, event, &Vec::new()));
}

/// The lines scripts have written since the last time.
pub fn take_lines(world: &mut World) -> Vec<Line> {
    { world.get_resource_mut::<Scripts>() }.map_or_else(Vec::new, |mut s| s.take_lines())
}

// --- what the simulation calls ---

/// Opening and closing the pause menu.
pub(crate) const PAUSE_MENU: Method = Method {
    of: "Barotrauma.GUI",
    name: "TogglePauseMenu",
};

struct LuaHost;

fn scripts(world: &World) -> Option<&Scripts> {
    world.get_resource::<Scripts>()
}

fn to_value(vm: &mut Machine, world: &World, arg: Arg) -> Value {
    match arg {
        Arg::Nil => Value::Nil,
        Arg::Bool(v) => Value::Bool(v),
        Arg::Number(v) => Value::Number(v),
        Arg::Text(v) => Value::text(&v),
        Arg::Vector(v) => Thing::point(v).into(),
        Arg::Body(e) => Thing::Body(e).into(),
        Arg::Affliction(prefab, strength) => Thing::NewAffliction(prefab, strength).into(),
        Arg::Afflictions(list) => {
            let list = list.into_iter();
            vm.list(list.map(|(p, s)| Thing::NewAffliction(p, s).into()))
                .into()
        }
        Arg::AttackResult(list, damage) => Thing::AttackResult(Arc::new((list, damage))).into(),
        Arg::Message(name, text, kind, sender) => {
            let sender = sender.map_or(Value::Nil, |e| {
                Thing::Target(scripting::Target::Character(e)).into()
            });
            let kind = Value::Number(f64::from(kind));
            let line = vm.new_table();
            for (name, value) in [
                ("SenderName", Value::text(&name)),
                ("Text", Value::text(&text)),
                ("Type", kind),
                ("Sender", sender.clone()),
                ("SenderCharacter", sender),
            ] {
                vm.set(line, Value::text(name), value);
            }
            line.into()
        }
        Arg::Thing(v) => Thing::Target(v).into(),
        Arg::Things(v) => vm
            .list(v.into_iter().map(|t| Thing::Target(t).into()))
            .into(),
        Arg::Entity(e) => {
            if world
                .get::<abyssal_sim::sim::characters::Character>(e)
                .is_some()
            {
                Thing::character(e).into()
            } else {
                Thing::item(e).into()
            }
        }
        Arg::Health(e) => Thing::Health(e).into(),
        Arg::Element(e) => Thing::Element(e).into(),
    }
}

fn to_arg(value: &Value) -> Arg {
    match value {
        Value::Bool(v) => Arg::Bool(*v),
        Value::Number(v) => Arg::Number(*v),
        Value::Str(v) => Arg::Text(v.to_string()),
        Value::Object(Thing::Identifier(v) | Thing::Text(v)) => Arg::Text(v.to_string()),
        Value::Object(Thing::Vector(v)) => Arg::Vector(v.get()),
        Value::Object(Thing::Target(v)) => Arg::Thing(*v),
        Value::Object(Thing::Health(e)) => Arg::Health(*e),
        Value::Object(Thing::Enum(_, v)) => Arg::Number(f64::from(*v)),
        _ => Arg::Nil,
    }
}

impl ModHost for LuaHost {
    fn hears(&self, world: &World, event: &str) -> bool {
        scripts(world).is_some_and(|s| s.registry.hears(event))
    }

    fn event(&self, world: &mut World, event: &str, args: Vec<Arg>) -> Arg {
        let answer = with_machine(world, |vm, cx| {
            let args = args
                .into_iter()
                .map(|a| to_value(vm, cx.world, a))
                .collect();
            tell(vm, cx, event, &args)
        });
        answer.map_or(Arg::Nil, |a| to_arg(&a))
    }

    fn patched(&self, world: &World, of: &str, method: &str) -> bool {
        scripts(world).is_some_and(|s| s.registry.patched(of, method))
    }

    fn before(&self, world: &mut World, method: Method, this: Arg, args: &mut Args) -> Option<Arg> {
        let functions = scripts(world)?
            .registry
            .patches(method.of, method.name, When::Before);
        with_machine(world, |vm, cx| {
            let this = to_value(vm, cx.world, this);
            let table = vm.new_table();
            let mut sent = Vec::new();
            for (name, arg) in args.iter() {
                let value = to_value(vm, cx.world, arg.clone());
                vm.set(table, *name, value.clone());
                sent.push(value);
            }
            for function in functions {
                let value = run(vm, cx, function, vec![this.clone(), table.into()]);
                if vm.field(table, "PreventExecution").truthy() {
                    let value = value.and_then(|v| v.into_iter().next()).unwrap_or_default();
                    return Some(to_arg(&value));
                }
            }
            for ((name, arg), sent) in args.iter_mut().zip(sent) {
                let now = vm.field(table, name);
                if now != sent {
                    *arg = to_arg(&now);
                }
            }
            None
        })
        .flatten()
    }

    fn after(
        &self,
        world: &mut World,
        method: Method,
        this: Arg,
        args: &Args,
        value: Arg,
    ) -> Option<Arg> {
        let functions = scripts(world)?
            .registry
            .patches(method.of, method.name, When::After);
        with_machine(world, |vm, cx| {
            let this = to_value(vm, cx.world, this);
            let table = vm.new_table();
            for (name, arg) in args {
                let value = to_value(vm, cx.world, arg.clone());
                vm.set(table, *name, value);
            }
            let given = to_value(vm, cx.world, value);
            vm.set(table, "ReturnValue", given.clone());
            for function in functions {
                let values = run(vm, cx, function, vec![this.clone(), table.into()]);
                if let Some(value) = values.and_then(|v| v.into_iter().next()) {
                    vm.set(table, "ReturnValue", value);
                }
            }
            let now = vm.field(table, "ReturnValue");
            (now != given).then(|| to_arg(&now))
        })
        .flatten()
    }
}
