// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What scripts find under a name of its own: `Hook`, `Timer`, `File`, `Game` and what belongs to the types of
//! the game (`docs/specs/lua-mods.md` §4 to §8).

use abyssal_lua::{Args, Body, Error, Native, Str, TableId};
use abyssal_sim::sim::EntityOrder;
use abyssal_sim::sim::characters::health::AfflictionRegistry;
use abyssal_sim::sim::items::RuntimePrefabs;
use abyssal_sim::sim::scripting::{self, Target};
use bevy_ecs::prelude::World;

use super::engine::{PAUSE_MENU, SHARED, Scripts, Settings, report, run_file, tell};
use super::enums::{self, HOOK_TYPE};
use super::things::Thing;
use super::{Game, Machine, Result, Stage, Value, Values, gui, network};
use crate::registry::When;

const AFFLICTIONS: &str = "Barotrauma.AfflictionPrefab.Prefabs";
const ITEMS: &str = "Barotrauma.ItemPrefab.Prefabs";

/// The types that have a global name, and that name.
const TYPES: &[(&str, &str)] = &[
    ("AfflictionPrefab", "Barotrauma.AfflictionPrefab"),
    ("Character", "Barotrauma.Character"),
    ("ChatMessage", network::CHAT_MESSAGE),
    ("Client", "Barotrauma.Networking.Client"),
    ("Color", "Microsoft.Xna.Framework.Color"),
    ("ContentPackageManager", "Barotrauma.ContentPackageManager"),
    ("Entity", "Barotrauma.Entity"),
    ("GUI", gui::GUI),
    ("Game", GAME),
    ("Hull", "Barotrauma.Hull"),
    ("Identifier", "Barotrauma.Identifier"),
    ("Item", "Barotrauma.Item"),
    ("ItemPrefab", "Barotrauma.ItemPrefab"),
    ("Level", "Barotrauma.Level"),
    ("Networking", network::NETWORK),
    ("Rectangle", "Microsoft.Xna.Framework.Rectangle"),
    ("Submarine", "Barotrauma.Submarine"),
    ("TextManager", "Barotrauma.TextManager"),
    ("Vector2", "Microsoft.Xna.Framework.Vector2"),
    ("Vector4", "Microsoft.Xna.Framework.Vector4"),
];

pub(super) const GAME: &str = "Barotrauma.LuaCsSetup.Game";
const LOGGING: &str = "Barotrauma.ModUtils+Logging";
const SPAWNER: &str = "Barotrauma.EntitySpawner";

/// Global names of LuaCs that mean nothing in Abyssal yet. They are there so that a script that asks
/// for one is told so.
const UNKNOWN: &[(&str, &str)] = &[
    ("AIObjective", "Barotrauma.AIObjective"),
    ("AttackResult", "Barotrauma.AttackResult"),
    ("CharacterInfo", "Barotrauma.CharacterInfo"),
    ("Explosion", "Barotrauma.Explosion"),
    ("GameSettings", "Barotrauma.GameSettings"),
    ("Gap", "Barotrauma.Gap"),
    ("Job", "Barotrauma.Job"),
    ("JobPrefab", "Barotrauma.JobPrefab"),
    ("Keys", "Microsoft.Xna.Framework.Input.Keys"),
    ("MissionPrefab", "Barotrauma.MissionPrefab"),
    ("Order", "Barotrauma.Order"),
    ("OrderPrefab", "Barotrauma.OrderPrefab"),
    ("Physics", "Barotrauma.Physics"),
    ("PlayerInput", "Barotrauma.PlayerInput"),
    ("Screen", "Barotrauma.Screen"),
    ("Signal", "Barotrauma.Items.Components.Signal"),
    ("SoundPlayer", "Barotrauma.SoundPlayer"),
    ("Sprite", "Barotrauma.Sprite"),
    ("Steam", "Barotrauma.LuaCsSteam"),
    ("Structure", "Barotrauma.Structure"),
    ("WayPoint", "Barotrauma.WayPoint"),
    ("XElement", "System.Xml.Linq.XElement"),
];

/// Enumerations of which only the names matter.
const NAMES: &[(&str, &str)] = &[
    ("AbilityEffectType", "Barotrauma.AbilityEffectType"),
    ("AbilityFlags", "Barotrauma.AbilityFlags"),
    ("ActionType", "Barotrauma.ActionType"),
    ("CauseOfDeathType", "Barotrauma.CauseOfDeathType"),
    ("ChatMessageType", "Barotrauma.Networking.ChatMessageType"),
    (
        "ClientPermissions",
        "Barotrauma.Networking.ClientPermissions",
    ),
    ("DeliveryMethod", "Barotrauma.Networking.DeliveryMethod"),
    ("InputType", "Barotrauma.InputType"),
    ("NumberType", "Barotrauma.NumberType"),
    ("StatTypes", "Barotrauma.StatTypes"),
];

/// Names that give a number as it is.
const NUMBERS: [&str; 13] = [
    "Byte", "Double", "Float", "Int16", "Int32", "Int64", "SByte", "Short", "Single", "UInt16",
    "UInt32", "UInt64", "UShort",
];

fn functions(vm: &mut Machine, table: TableId, functions: &[(&'static str, Body<Game>)]) {
    for &(name, call) in functions {
        vm.set_native(table, Native { name, call });
    }
}

/// Gives a new machine everything scripts find.
pub(super) fn open(vm: &mut Machine, settings: &Settings) {
    let globals = vm.globals();
    vm.set(globals, "SERVER", settings.server);
    vm.set(globals, "CLIENT", !settings.server);
    vm.set(globals, "CSActive", false);
    for (name, of) in TYPES {
        vm.set(globals, *name, Thing::Type(of));
    }
    for (name, of) in UNKNOWN {
        vm.set(globals, *name, Thing::Unknown(Str::new(of)));
    }
    for (name, of) in NAMES {
        vm.set(globals, *name, Thing::Names(of));
    }
    for name in NUMBERS {
        vm.set_native(globals, Native { name, call: number });
    }
    for of in enums::ALL {
        let table = enumeration(vm, of);
        let name = of.name.rsplit(['.', '+']).next().unwrap_or(of.name);
        vm.set(globals, name, table);
    }
    functions(
        vm,
        globals,
        &[
            ("dofile", dofile),
            ("loadfile", loadfile),
            ("print", print),
            ("printerror", printerror),
            ("require", require),
        ],
    );
    let mut section = |name: &str, list: &[(&'static str, Body<Game>)]| {
        let table = vm.new_table();
        functions(vm, table, list);
        vm.set(globals, name, table);
        table
    };
    let hook = section(
        "Hook",
        &[
            ("Add", hook_add),
            ("Call", hook_call),
            ("HookMethod", hook_patch),
            ("Patch", hook_patch),
            ("Remove", hook_remove),
            ("RemovePatch", hook_unpatch),
        ],
    );
    section(
        "Timer",
        &[("GetTime", time), ("NextFrame", next_frame), ("Wait", wait)],
    );
    section(
        "File",
        &[
            ("CreateDirectory", file_create_folder),
            ("Delete", file_delete),
            ("DirSearch", file_search),
            ("DirectoryExists", file_folder_exists),
            ("Exists", file_exists),
            ("GetDirectories", file_folders),
            ("GetFiles", file_files),
            ("Read", file_read),
            ("Write", file_write),
        ],
    );
    section("debug", &[("traceback", traceback)]);
    let data = section(
        "LuaUserData",
        &[
            ("AddCallMetaTable", nothing),
            ("CreateEnumTable", create_enum),
            ("CreateStatic", create_static),
            ("IsRegistered", create_static),
            ("IsTargetType", is_type),
            ("MakeFieldAccessible", nothing),
            ("MakeMethodAccessible", nothing),
            ("MakePropertyAccessible", nothing),
            ("RegisterExtensionType", nothing),
            ("RegisterType", create_static),
            ("RegisterTypeBarotrauma", nothing),
            ("TypeOf", type_of),
            ("UnregisterType", nothing),
        ],
    );
    let types = enumeration(vm, &HOOK_TYPE);
    vm.set(hook, "HookMethodType", types);
    // `Descriptors["Barotrauma.Item"]` is only given to the functions above.
    let (descriptors, meta) = (vm.new_table(), vm.new_table());
    let index: Native<Game> = Native {
        name: "__index",
        call: descriptor,
    };
    vm.set_native(meta, index);
    vm.set_metatable(descriptors, Some(meta));
    vm.set(globals, "Descriptors", descriptors);
    vm.set(data, "Descriptors", descriptors);
}

fn enumeration(vm: &mut Machine, of: &'static enums::Enumeration) -> TableId {
    let table = vm.new_table();
    for (name, value) in of.values {
        vm.set(table, *name, Thing::Enum(of, *value));
    }
    table
}

fn args<'a>(name: &'static str, values: &'a Values) -> Args<'a, Game> {
    Args { name, values }
}

fn scripts<R>(cx: &mut Stage<'_>, act: impl FnOnce(&mut Scripts) -> R) -> Result<R> {
    let mut scripts = cx.world.get_resource_mut::<Scripts>();
    match &mut scripts {
        Some(scripts) => Ok(act(scripts)),
        None => Err(Error::new("the scripts have ended")),
    }
}

fn nothing(_vm: &mut Machine, _cx: &mut Stage<'_>, _args: Values) -> Result<Values> {
    Ok(Vec::new())
}

fn number(_vm: &mut Machine, _cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    Ok(vec![args("number", &values).number(0)?.into()])
}

// --- text and scripts ---

fn write(vm: &mut Machine, cx: &mut Stage<'_>, values: &Values, error: bool) -> Result<Values> {
    let mut texts = Vec::new();
    for value in values {
        texts.push(vm.text(cx, value)?.to_string());
    }
    scripts(cx, |s| s.write(texts.join("\t"), error))?;
    Ok(Vec::new())
}

/// The message with the place that asks.
fn traceback(vm: &mut Machine, _cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let message = args("traceback", &values).get(0);
    if !message.is_nil() && message.string().is_none() {
        return Ok(vec![message]);
    }
    let message = message
        .string()
        .map_or_else(String::new, |m| format!("{m}\n"));
    let place = vm.place().unwrap_or_default();
    Ok(vec![format!("{message}stack traceback:\n\t{place}").into()])
}

fn print(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    write(vm, cx, &values, false)
}

fn printerror(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    write(vm, cx, &values, true)
}

fn dofile(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let path = args("dofile", &values).text(0)?;
    run_file(vm, cx, path.as_str(), Vec::new())
}

fn loadfile(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let path = args("loadfile", &values).text(0)?;
    let (source, name) = scripts(cx, |s| {
        let name = super::engine::script_name(&s.settings, path.as_str());
        (s.files.read(path.as_str()), name)
    })?;
    let read = { source.map_err(|e| e.to_string()) }
        .and_then(|source| vm.load(&source, &name).map_err(|e| e.to_string()));
    Ok(match read {
        Ok(function) => vec![function],
        Err(error) => vec![Value::Nil, error.into()],
    })
}

/// `require("Mod.Folder.Script")`: a script below the `Lua` folder of a package, run once.
fn require(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    const LOADED: &str = "abyssal loaded scripts";
    let name = args("require", &values).text(0)?;
    let globals = vm.globals();
    let loaded = match vm.field(globals, LOADED) {
        Value::Table(loaded) => loaded,
        _ => {
            let loaded = vm.new_table();
            vm.set(globals, LOADED, loaded);
            loaded
        }
    };
    let known = vm.get(loaded, &name.clone().into());
    if !known.is_nil() {
        return Ok(vec![known]);
    }
    let inside = name.as_str().trim_end_matches(".lua").replace('.', "/");
    let path = scripts(cx, |s| {
        let mut paths = s.settings.packages.iter().map(|p| {
            let path = p.root.join("Lua").join(format!("{inside}.lua"));
            path.to_string_lossy().into_owned()
        });
        paths.find(|p| s.files.exists(p))
    })?;
    let Some(path) = path else {
        return Err(Error::new(format!("module '{name}' not found")));
    };
    let value = {
        run_file(vm, cx, &path, vec![name.clone().into()])?
            .into_iter()
            .next()
    }
    .filter(|v| !v.is_nil())
    .unwrap_or(Value::Bool(true));
    vm.set(loaded, name, value.clone());
    Ok(vec![value])
}

// --- hooks ---

fn is_function(value: &Value) -> bool {
    matches!(value, Value::Function(_) | Value::Native(_))
}

fn hook_add(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let a = args("Add", &values);
    let event = a.text(0)?;
    let (name, function) = if is_function(&a.get(1)) {
        (None, a.get(1))
    } else {
        (Some(a.text(1)?), a.get(2))
    };
    if !is_function(&function) {
        return Err(Error::argument(3, "Add", "function", &function));
    }
    let function = vm.keep(function);
    let name = name.as_ref().map(Str::as_str);
    let before = scripts(cx, |s| s.registry.add(event.as_str(), name, function))?;
    if let Some(before) = before {
        vm.release(before);
    }
    Ok(Vec::new())
}

fn hook_remove(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let a = args("Remove", &values);
    let (event, name) = (a.text(0)?, a.text(1)?);
    if let Some(function) = scripts(cx, |s| s.registry.remove(event.as_str(), name.as_str()))? {
        vm.release(function);
    }
    Ok(Vec::new())
}

fn hook_call(vm: &mut Machine, cx: &mut Stage<'_>, mut values: Values) -> Result<Values> {
    let event = args("Call", &values).text(0)?;
    values.remove(0);
    Ok(vec![tell(vm, cx, event.as_str(), &values)])
}

/// The arguments of `Hook.Patch` and `Hook.RemovePatch`.
struct Patch {
    name: Option<Str>,
    of: Str,
    method: Str,
    function: Option<Value>,
    when: When,
}

fn patch(name: &'static str, values: &Values) -> Result<Patch> {
    let mut texts = Vec::new();
    let mut rest = values.iter();
    let mut function = None;
    let mut when = When::Before;
    for value in rest.by_ref() {
        match value {
            Value::Str(text) => texts.push(text.clone()),
            // The types of the parameters: we have no two methods of one name.
            Value::Table(_) | Value::Nil => {}
            Value::Object(Thing::Enum(of, 1)) if **of == HOOK_TYPE => when = When::After,
            Value::Object(Thing::Enum(..)) => {}
            value if is_function(value) => function = Some(value.clone()),
            other => return Err(Error::argument(1, name, "string", other)),
        }
    }
    let method = texts.pop();
    let of = texts.pop();
    let (Some(of), Some(method)) = (of, method) else {
        return Err(Error::new(format!("'{name}' needs a type and a method")));
    };
    Ok(Patch {
        name: texts.pop(),
        of,
        method,
        function,
        when,
    })
}

fn hook_patch(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let p = patch("Patch", &values)?;
    let Some(function) = p.function else {
        return Err(Error::new("'Patch' needs a function"));
    };
    let (of, method) = (p.of.as_str(), p.method.as_str());
    let known =
        { scripting::METHODS.iter().chain([&PAUSE_MENU]) }.any(|m| m.of == of && m.name == method);
    if !known {
        let place = vm.place().unwrap_or_default();
        report(
            cx.world,
            format!("{place}: Abyssal cannot patch {of}.{method} yet, so this patch does nothing"),
        );
    }
    let function = vm.keep(function);
    let name = p.name.as_ref().map(Str::as_str);
    let (name, before) = scripts(cx, |s| s.registry.patch(name, of, method, p.when, function))?;
    if let Some(before) = before {
        vm.release(before);
    }
    Ok(vec![name.into()])
}

fn hook_unpatch(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let p = patch("RemovePatch", &values)?;
    let Some(name) = p.name else {
        return Err(Error::new("'RemovePatch' needs the name of the patch"));
    };
    let (of, method) = (p.of.as_str(), p.method.as_str());
    let function = scripts(cx, |s| {
        s.registry.unpatch(name.as_str(), of, method, p.when)
    })?;
    if let Some(function) = function {
        vm.release(function);
    }
    Ok(vec![Value::Bool(function.is_some())])
}

// --- timers ---

fn time(_vm: &mut Machine, cx: &mut Stage<'_>, _values: Values) -> Result<Values> {
    Ok(vec![scripts(cx, |s| s.registry.now())?.into()])
}

fn later(vm: &mut Machine, cx: &mut Stage<'_>, function: Value, seconds: f64) -> Result<Values> {
    if !is_function(&function) {
        return Err(Error::argument(1, "Wait", "function", &function));
    }
    let function = vm.keep(function);
    scripts(cx, |s| s.registry.later(seconds, function))?;
    Ok(Vec::new())
}

fn wait(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let a = args("Wait", &values);
    later(vm, cx, a.get(0), a.number(1)? / 1000.0)
}

fn next_frame(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    later(vm, cx, args("NextFrame", &values).get(0), 0.0)
}

// --- files ---

macro_rules! file_functions {
    ($($function:ident $name:literal => |$vm:ident, $files:ident, $path:ident, $a:ident| $result:expr;)*) => {$(
        fn $function($vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
            let $a = args($name, &values);
            let path = $a.text(0)?;
            let $path = path.as_str();
            let $files = scripts(cx, |s| s.files.clone())?;
            $result
        }
    )*};
}

fn wrong(error: crate::files::FileError) -> Error<Game> {
    Error::new(error.to_string())
}

fn list(vm: &mut Machine, paths: Vec<String>) -> Values {
    vec![vm.list(paths.into_iter().map(Value::from)).into()]
}

file_functions! {
    file_read "Read" => |_vm, files, path, _a| {
        Ok(vec![files.read(path).map_err(wrong)?.into()])
    };
    file_write "Write" => |_vm, files, path, a| {
        files.write(path, a.text(1)?.as_str()).map_err(wrong)?;
        Ok(Vec::new())
    };
    file_exists "Exists" => |_vm, files, path, _a| Ok(vec![files.exists(path).into()]);
    file_folder_exists "DirectoryExists" => |_vm, files, path, _a| {
        Ok(vec![files.folder_exists(path).into()])
    };
    file_create_folder "CreateDirectory" => |_vm, files, path, _a| {
        files.create_folder(path).map_err(wrong)?;
        Ok(vec![true.into()])
    };
    file_delete "Delete" => |_vm, files, path, _a| {
        files.delete(path).map_err(wrong)?;
        Ok(Vec::new())
    };
    file_search "DirSearch" => |vm, files, path, _a| {
        Ok(list(vm, files.search(path).map_err(wrong)?))
    };
    file_files "GetFiles" => |vm, files, path, _a| {
        Ok(list(vm, files.list(path, false).map_err(wrong)?))
    };
    file_folders "GetDirectories" => |vm, files, path, _a| {
        Ok(list(vm, files.list(path, true).map_err(wrong)?))
    };
}

// --- types ---

fn type_named(name: &str) -> Option<&'static str> {
    let own = [LOGGING, "Barotrauma.GUIComponent"]
        .into_iter()
        .chain(gui::TYPES.iter().map(|t| t.1));
    if let Some(of) = own.into_iter().find(|of| *of == name) {
        return Some(of);
    }
    TYPES.iter().find(|(_, of)| *of == name).map(|(_, of)| *of)
}

fn create_static(_vm: &mut Machine, _cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let name = args("CreateStatic", &values).text(0)?;
    let known = type_named(name.as_str()).map(Thing::Type);
    Ok(vec![known.unwrap_or(Thing::Unknown(name)).into()])
}

fn create_enum(vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let name = args("CreateEnumTable", &values).text(0)?;
    let of = enums::ALL.iter().find(|e| e.name == name.as_str());
    Ok(vec![match of {
        Some(of) => enumeration(vm, of).into(),
        None => {
            report(
                cx.world,
                format!("Abyssal does not have the enumeration {name} yet"),
            );
            vm.new_table().into()
        }
    }])
}

fn descriptor(_vm: &mut Machine, _cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    Ok(vec![args("Descriptors", &values).get(1)])
}

fn type_of(_vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    Ok(vec![match args("TypeOf", &values).get(0) {
        Value::Object(thing) => Value::text(&thing.type_name(cx.world)),
        other => other.type_name().into(),
    }])
}

fn is_type(_vm: &mut Machine, cx: &mut Stage<'_>, values: Values) -> Result<Values> {
    let a = args("IsTargetType", &values);
    let wanted = a.text(1)?;
    let is = match a.get(0) {
        Value::Object(thing) => {
            let name = thing.type_name(cx.world);
            let above: &[&str] = match thing {
                Thing::Target(Target::Component(..)) => {
                    &["Barotrauma.Items.Components.ItemComponent"]
                }
                Thing::Target(Target::Item(_)) => &["Barotrauma.MapEntity", "Barotrauma.Entity"],
                Thing::Target(Target::Character(_)) => &["Barotrauma.Entity"],
                _ => &[],
            };
            name == wanted.as_str() || above.contains(&wanted.as_str())
        }
        _ => false,
    };
    Ok(vec![is.into()])
}

/// `Vector2(1, 2)`
pub(super) fn construct(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    of: &'static str,
    values: &Values,
) -> Result<Values> {
    let a = args("new", values);
    if let Some(made) = gui::construct(vm, cx, of, &a) {
        return made;
    }
    let number = |i: usize| a.number_or(i, 0.0).map(|v| v as f32);
    let thing = match of {
        "Barotrauma.Identifier" => Thing::Identifier(a.text(0)?),
        "Microsoft.Xna.Framework.Vector2" => Thing::point([number(0)?, number(1)?]),
        // Four numbers are four numbers.
        "Microsoft.Xna.Framework.Rectangle" | "Microsoft.Xna.Framework.Vector4" => {
            Thing::Rectangle([number(0)?, number(1)?, number(2)?, number(3)?])
        }
        "Microsoft.Xna.Framework.Color" => {
            let byte = |i: usize, or: f64| a.number_or(i, or).map(|v| v.clamp(0.0, 255.0) as u8);
            Thing::Color([byte(0, 0.0)?, byte(1, 0.0)?, byte(2, 0.0)?, byte(3, 255.0)?])
        }
        _ => {
            super::engine::missing(vm, cx.world, &Thing::Type(of), "new()");
            return Ok(vec![Value::Nil]);
        }
    };
    Ok(vec![thing.into()])
}

/// What a type has itself: `Item.ItemList`.
pub(super) fn field(
    vm: &mut Machine,
    world: &World,
    of: &'static str,
    name: &str,
) -> Option<Value> {
    let order = world.get_resource::<EntityOrder>();
    let scripts = world.get_resource::<Scripts>();
    if let gui::GUI | "Barotrauma.GUIComponent" = of {
        return gui::field(vm, world, of, name);
    }
    let of_network = if of == GAME {
        network::game_field(world, name)
    } else {
        network::field(vm, world, of, name)
    };
    if of_network.is_some() {
        return of_network;
    }
    match (of, name) {
        ("Barotrauma.Item", "ItemList") => {
            let items = order.map_or(&[][..], |o| &o.items);
            Some(vm.list(items.iter().map(|e| Thing::item(*e).into())).into())
        }
        ("Barotrauma.Item", "RepairableItems") => {
            let items = order.map_or_else(Vec::new, |_| scripting::repairable_items(world));
            Some(
                vm.list(items.into_iter().map(|e| Thing::item(e).into()))
                    .into(),
            )
        }
        ("Barotrauma.Character", "CharacterList") => {
            let all = order.map_or(&[][..], |o| &o.characters);
            Some(
                vm.list(all.iter().map(|e| Thing::character(*e).into()))
                    .into(),
            )
        }
        ("Barotrauma.Character", "Controlled") => {
            let controlled = order.into_iter().flat_map(|o| &o.characters).find(|e| {
                { world.get::<abyssal_sim::sim::characters::Character>(**e) }
                    .is_some_and(|c| c.input.is_some())
            });
            let server = scripts.is_some_and(|s| s.settings.server);
            let controlled = controlled.filter(|_| !server);
            Some(controlled.map(|e| Thing::character(*e)).into())
        }
        ("Barotrauma.Hull", "HullList") => {
            let all = order.map_or(&[][..], |o| &o.hulls);
            Some(
                vm.list(all.iter().map(|e| Thing::Target(Target::Hull(*e)).into()))
                    .into(),
            )
        }
        ("Barotrauma.Submarine", "MainSubs") => {
            let subs = order.map_or_else(Vec::new, |_| scripting::main_submarines(world));
            Some(
                vm.list(subs.into_iter().map(|s| Thing::Submarine(s).into()))
                    .into(),
            )
        }
        ("Barotrauma.Submarine", "MainSub") => {
            let subs = order.map_or_else(Vec::new, |_| scripting::main_submarines(world));
            Some(subs.first().map(|s| Thing::Submarine(*s)).into())
        }
        ("Barotrauma.AfflictionPrefab", "Prefabs" | "List") => {
            Some(Thing::Collection(AFFLICTIONS).into())
        }
        ("Barotrauma.ItemPrefab", "Prefabs") => Some(Thing::Collection(ITEMS).into()),
        ("Barotrauma.Entity", "Spawner") => Some(Thing::Type(SPAWNER).into()),
        (SPAWNER, _) => {
            let methods = [
                "AddEntityToRemoveQueue",
                "AddItemToRemoveQueue",
                "AddItemToSpawnQueue",
            ];
            let method = methods.into_iter().find(|m| *m == name)?;
            Some(Thing::Type(SPAWNER).method(method))
        }
        (LOGGING, _) => {
            let methods = ["PrintError", "PrintMessage", "PrintWarning"];
            let method = methods.into_iter().find(|m| *m == name)?;
            Some(Thing::Type(LOGGING).method(method))
        }
        // Missions are not told to scripts yet.
        (GAME, "GameSession") => {
            let (session, missions) = (vm.new_table(), vm.new_table());
            vm.set(session, "Missions", missions);
            Some(session.into())
        }
        (GAME, "AddCommand") => Some(Thing::Type(GAME).method("AddCommand")),
        (GAME, "SaveFolder") => {
            let shared = scripts?.settings.data.join(SHARED);
            Some(shared.to_string_lossy().into_owned().into())
        }
        (GAME, _) => {
            let s = scripts?;
            Some(match name {
                "IsMultiplayer" => s.settings.multiplayer.into(),
                "IsSingleplayer" => (!s.settings.multiplayer).into(),
                "IsDedicated" => false.into(),
                "RoundStarted" => s.round.into(),
                "Paused" => s.paused.into(),
                _ => return None,
            })
        }
        ("Barotrauma.ContentPackageManager", "EnabledPackages") => {
            let packages = scripts.map_or(&[][..], |s| &s.settings.packages);
            let list: Vec<_> = { packages.iter() }
                .map(|p| {
                    let id = p.workshop_id.map(|id| id.to_string());
                    (p.name.clone(), p.root.to_string_lossy().into_owned(), id)
                })
                .collect();
            let all: Vec<Value> = { list.into_iter() }
                .map(|(name, root, id)| {
                    let package = vm.new_table();
                    vm.set(package, "Name", name);
                    vm.set(package, "Dir", root);
                    vm.set(package, "UgcId", id);
                    package.into()
                })
                .collect();
            let (packages, all) = (vm.new_table(), vm.list(all));
            vm.set(packages, "All", all);
            vm.set(packages, "Regular", all);
            Some(packages.into())
        }
        ("Barotrauma.TextManager", "Get") => {
            Some(Thing::Type("Barotrauma.TextManager").method("Get"))
        }
        ("Barotrauma.ItemPrefab", "GetItemPrefab") => {
            Some(Thing::Type("Barotrauma.ItemPrefab").method("GetItemPrefab"))
        }
        _ => None,
    }
}

/// `ItemPrefab.GetItemPrefab(…)`
pub(super) fn call(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    of: &'static str,
    method: &'static str,
    a: &Args<'_, Game>,
) -> Result<Values> {
    if let Some(done) = network::call(vm, cx, of, method, a) {
        return done;
    }
    match (of, method) {
        (gui::GUI, _) => gui::call(vm, cx, method, a),
        (LOGGING, _) => write(vm, cx, &a.values.to_vec(), method != "PrintMessage"),
        (GAME, "AddCommand") => {
            let (names, function) = (a.text(0)?, a.get(2));
            if !is_function(&function) {
                return Err(Error::argument(3, method, "function", &function));
            }
            let function = vm.keep(function);
            scripts(cx, |s| s.add_command(names.as_str(), function))?;
            Ok(Vec::new())
        }
        (SPAWNER, "AddItemToSpawnQueue") => spawn(vm, cx, a),
        (SPAWNER, _) => {
            if let Value::Object(Thing::Target(Target::Item(item))) = a.get(0) {
                scripts(cx, |s| s.removals.push(item))?;
            }
            Ok(Vec::new())
        }
        ("Barotrauma.ItemPrefab", "GetItemPrefab") => Ok(vec![element(cx.world, ITEMS, &a.get(0))]),
        ("Barotrauma.TextManager", "Get") => {
            let key = a.text(0)?;
            let text = scripts(cx, |s| {
                s.settings.texts.as_ref().and_then(|t| t(key.as_str()))
            })?;
            let text = text.map_or(key, |t| Str::new(&t));
            Ok(vec![Thing::Text(text).into()])
        }
        _ => {
            super::engine::missing(vm, cx.world, &Thing::Type(of), &format!("{method}()"));
            Ok(vec![Value::Nil])
        }
    }
}

/// `AddItemToSpawnQueue(prefab, place, …)`: the place is an inventory or a point, then a submarine may
/// follow, then the condition, the quality and what is called with the item.
fn spawn(vm: &mut Machine, cx: &mut Stage<'_>, a: &Args<'_, Game>) -> Result<Values> {
    let prefab = match a.get(0) {
        Value::Object(Thing::ItemPrefab(prefab)) => prefab,
        other => return Err(Error::argument(1, a.name, "ItemPrefab", &other)),
    };
    let put = match a.get(1) {
        Value::Object(Thing::Inventory(owner)) => scripting::Put::Into(owner),
        Value::Object(Thing::Vector(at)) => scripting::Put::At(at.get()),
        other => return Err(Error::argument(2, a.name, "Vector2 or Inventory", &other)),
    };
    let mut rest = a.values.get(2..).unwrap_or(&[]).to_vec();
    if let Some(Value::Object(Thing::Submarine(sub))) = rest.first() {
        // The point is one inside the submarine.
        if let scripting::Put::At(at) = &put {
            let from = abyssal_sim::sim::weapons::sub_origin(cx.world, *sub);
            rest.remove(0);
            let at = [at[0] + from[0], at[1] + from[1]];
            return queue_spawn(vm, cx, prefab, scripting::Put::At(at), &rest);
        }
        rest.remove(0);
    }
    queue_spawn(vm, cx, prefab, put, &rest)
}

fn queue_spawn(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    prefab: usize,
    put: scripting::Put,
    rest: &[Value],
) -> Result<Values> {
    let mut numbers = rest.iter().take(2).map(Value::number);
    let condition = numbers.next().flatten().map(|v| v as f32);
    let quality = numbers.next().flatten().map(|v| v as i32);
    let function = rest.iter().find(|v| is_function(v)).cloned();
    let function = function.map(|f| vm.keep(f));
    let spawn = super::engine::Spawn {
        prefab,
        put,
        condition,
        quality,
        function,
    };
    scripts(cx, |s| s.spawns.push(spawn))?;
    Ok(Vec::new())
}

/// A prefab of a collection by its identifier.
pub(super) fn element(world: &World, of: &str, key: &Value) -> Value {
    let name = match key {
        Value::Object(Thing::Identifier(text)) => text.to_string(),
        other => other.string().map_or_else(String::new, |t| t.to_string()),
    };
    let found = match of {
        AFFLICTIONS => { world.get_resource::<AfflictionRegistry>() }
            .and_then(|r| r.0.index(&name))
            .map(Thing::AfflictionPrefab),
        ITEMS => { world.get_resource::<RuntimePrefabs>() }
            .and_then(|p| {
                p.0.iter()
                    .position(|p| p.identifier.eq_ignore_ascii_case(&name))
            })
            .map(Thing::ItemPrefab),
        _ => None,
    };
    found.into()
}

/// Everything in a collection.
pub(super) fn elements(world: &World, of: &str) -> Values {
    let count = match of {
        AFFLICTIONS => {
            { world.get_resource::<AfflictionRegistry>() }.map_or(0, |r| r.0.prefabs.len())
        }
        ITEMS => world
            .get_resource::<RuntimePrefabs>()
            .map_or(0, |p| p.0.len()),
        _ => 0,
    };
    let make = |i| match of {
        AFFLICTIONS => Thing::AfflictionPrefab(i),
        _ => Thing::ItemPrefab(i),
    };
    (0..count).map(|i| make(i).into()).collect()
}
