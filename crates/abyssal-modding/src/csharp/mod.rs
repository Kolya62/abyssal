// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! C# mods (ADR 0037). They run in .NET, which this crate does not know: whoever has a runtime gives it as
//! [`Dotnet`]. The C# side is in `compat/`.

mod asked;
pub mod drawing;
mod element;
mod gui;
mod parts;
mod surroundings;
pub mod wire;

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use abyssal_content::afflictions::AfflictionPrefab;
use abyssal_content::prefabs::ItemPrefab;
use abyssal_net::round_scripts::{ScriptNews, ScriptWishes};
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::Character;
use abyssal_sim::sim::characters::health::AfflictionRegistry;
use abyssal_sim::sim::items::RuntimePrefabs;
use abyssal_sim::sim::scripting::{self, Arg, Args, Method, ModHost, Moment, Put, Target};
use abyssal_sim::sim::{EntityOrder, ItemCondition, ai, mod_bodies, mod_components};
use abyssal_xml::{Document, Element};
use bevy_ecs::entity::EntityHashMap;
use bevy_ecs::prelude::{Entity, Mut, Resource, World};

use crate::hosts::{self, Language};
use crate::lua::{Line, Texts};
use crate::network::{Message, Network};
use crate::pace;
use crate::windows::{Deed, WidgetId, Windows};
use surroundings::GivenOrder;
pub use surroundings::{ModSound, Screen, Wishes, carry_out, take_wishes, tell_screen};
use wire::{Value, list, pack, unpack};

/// Answers what C# asks while it is being asked itself.
pub type Answers = Box<dyn FnMut(&[u8]) -> Vec<u8>>;

/// A runtime with the assemblies of `compat/` in it.
pub trait Dotnet: Send + Sync {
    /// Passes a request on and returns the answer. C# may ask back in the meantime: `answers` replies.
    fn request(&self, bytes: &[u8], answers: Answers) -> Vec<u8>;
}

/// An enabled package.
#[derive(Debug, Clone, Default)]
pub struct Package {
    /// Its name.
    pub name: String,
    /// Its folder.
    pub root: PathBuf,
    /// Its number in the Workshop.
    pub workshop_id: Option<u64>,
    /// The version its author gives it.
    pub version: String,
    /// Its assemblies for this system and side, if its code may run: the player has switched it on.
    pub libraries: Vec<PathBuf>,
    /// Its plugin of the game's own system (`docs/specs/plugins.md`), if its code may run: the assembly with
    /// the plugin first.
    pub plugin: Vec<PathBuf>,
}

/// In what kind of game the mods run.
#[derive(Clone, Default)]
pub struct Settings {
    /// All enabled packages in load order.
    pub packages: Vec<Package>,
    /// Where mods keep what they write.
    pub data: PathBuf,
    /// The mods of a server.
    pub server: bool,
    /// Several players.
    pub multiplayer: bool,
    /// The original's name of the player's language.
    pub language: String,
    /// The texts of that language.
    pub texts: Option<Texts>,
}

/// An item a mod has asked for; it is made after the tick.
#[derive(Debug)]
struct Spawn {
    prefab: usize,
    put: Put,
    condition: Option<f32>,
    quality: Option<i32>,
    /// What is called with it.
    later: Option<f64>,
}

/// An affliction as C# is told of it: number, prefab, strength, part of the body.
type Ill = (u64, usize, f32, Option<usize>);

/// What C# knows of the world, so that only news are sent.
#[derive(Debug, Default)]
struct Told {
    /// Those who were there the last time all were looked through, in the order of the simulation.
    here: [Vec<Entity>; 2],
    characters: EntityHashMap<[Value; 5]>,
    afflictions: EntityHashMap<Vec<Ill>>,
    items: EntityHashMap<(f32, Vec<String>)>,
}

/// The C# mods of a world.
#[derive(Resource)]
struct Plugins {
    dotnet: Arc<dyn Dotnet>,
    settings: Settings,
    /// Lies in the world's place while C# is called.
    spare: Option<World>,
    /// The events somebody listens to, in small letters.
    events: HashSet<String>,
    /// Patched methods: before and after.
    /// There are few, and they are asked for all the time: a list is searched faster than names are copied for a map.
    patches: Vec<(String, String, (bool, bool))>,
    commands: Vec<String>,
    windows: Windows<()>,
    network: Network<()>,
    messages: Vec<Message>,
    spawns: Vec<Spawn>,
    removals: Vec<Entity>,
    told: Told,
    lines: Vec<Line>,
    paused: bool,
    seconds: f64,
    screen: Screen,
    wishes: Wishes,
    orders: Vec<GivenOrder>,
    /// Who is to take hold of which item, or to let go.
    selects: Vec<(EntityId, Option<EntityId>)>,
}

impl Plugins {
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

/// Asks C#. The world is lent to it for that time: it answers what C# asks back. `None`: it went wrong, which
/// is written down.
fn request(world: &mut World, what: &str, values: Vec<Value>) -> Option<Value> {
    let begun = pace::begin();
    let about = begun.map(|_| {
        let names = values.iter().take(2).filter_map(|v| match v {
            Value::Text(t) => Some(t.as_str()),
            _ => None,
        });
        names.fold(format!("C# {what}"), |all, name| format!("{all} {name}"))
    });
    let answer = ask(world, what, values);
    pace::end(world, begun, || about.unwrap_or_default());
    answer
}

fn ask(world: &mut World, what: &str, values: Vec<Value>) -> Option<Value> {
    let mut plugins = world.get_resource_mut::<Plugins>()?;
    let dotnet = Arc::clone(&plugins.dotnet);
    let spare = plugins.spare.take().unwrap_or_default();
    let lent = Rc::new(RefCell::new(Some(std::mem::replace(world, spare))));
    let mine = Rc::clone(&lent);
    let answers = move |bytes: &[u8]| {
        // Taken out while it is worked with: the simulation may call C# again.
        let taken = mine.borrow_mut().take();
        let Some(mut world) = taken else {
            return Vec::new();
        };
        let mut reply = Vec::new();
        match unpack(bytes) {
            Ok((what, values)) => {
                let begun = pace::begin();
                match asked::answer(&mut world, &what, &asked::Given(&values)) {
                    Some(value) => value.write(&mut reply),
                    None => {
                        // What cannot be answered (a thing that has gone) is nothing.
                        tracing::trace!("C# asks \"{what}\", which has no answer");
                        Value::Nothing.write(&mut reply);
                    }
                }
                pace::end(&world, begun, || format!("asked by C#: {what}"));
            }
            Err(e) => {
                tracing::error!("a question of C# cannot be read: {e}");
                Value::Nothing.write(&mut reply);
            }
        }
        *mine.borrow_mut() = Some(world);
        reply
    };
    let answer = dotnet.request(&pack(what, values), Box::new(answers));
    let back = lent.borrow_mut().take();
    if let Some(back) = back {
        let spare = std::mem::replace(world, back);
        world.get_resource_mut::<Plugins>()?.spare = Some(spare);
    }
    let wrong = match Value::read(&mut &answer[..]) {
        Ok(Value::List(mut parts)) if parts.first().is_some_and(Value::is_true) => {
            return Some(if parts.len() > 1 {
                parts.swap_remove(1)
            } else {
                Value::Nothing
            });
        }
        Ok(Value::List(parts)) => parts.get(1).map_or("", Value::text).to_owned(),
        _ => "no answer".to_owned(),
    };
    let mut plugins = world.get_resource_mut::<Plugins>()?;
    plugins.write(format!("[C# ERROR] {what}: {wrong}"), true);
    None
}

// --- the life of mods ---

/// (identifier, name, three sizes of a stack, the number of its package, its file).
fn item_prefabs(world: &World, packages: &[Package]) -> Value {
    let prefabs = world.get_resource::<RuntimePrefabs>();
    let whose = |p: &ItemPrefab| packages.iter().position(|q| q.name == p.package);
    { prefabs.into_iter().flat_map(|p| p.0.iter()) }
        .map(|p| {
            let i = &p.inventory;
            let sizes = [
                i.max_stack_size,
                i.max_stack_size_character,
                i.max_stack_size_holdable,
            ];
            list![
                p.identifier.as_str(),
                p.name.as_str(),
                sizes[0],
                sizes[1],
                sizes[2],
                whose(p),
                file_of(p, whose(p).and_then(|i| packages.get(i)))
            ]
        })
        .collect()
}

/// The file of a prefab where it lies.
fn file_of(prefab: &ItemPrefab, package: Option<&Package>) -> String {
    let own = "%ModDir%";
    match (package, prefab.file.get(..own.len())) {
        (Some(p), Some(start)) if start.eq_ignore_ascii_case(own) => {
            let rest = prefab.file[own.len()..].trim_start_matches('/');
            p.root.join(rest).to_string_lossy().into_owned()
        }
        _ => prefab.file.clone(),
    }
}

fn affliction_prefabs(world: &World) -> Value {
    let registry = world.get_resource::<AfflictionRegistry>();
    let one = |p: &AfflictionPrefab| {
        list![
            p.identifier.as_str(),
            p.affliction_type.as_str(),
            p.name.as_str(),
            p.cause_of_death_description.as_str(),
            p.limb_specific,
            format!("{:?}", p.indicator_limb),
            p.show_in_health_scanner_threshold,
            p.max_strength,
        ]
    };
    { registry.into_iter().flat_map(|r| &r.0.prefabs) }
        .map(one)
        .collect()
}

/// Starts the mods of a round. Ends those that run.
pub fn start(world: &mut World, dotnet: Arc<dyn Dotnet>, settings: Settings) {
    stop(world);
    let of = |p: &Package| {
        let root = p.root.to_string_lossy();
        let id = p.workshop_id.map(|i| i.to_string());
        list![p.name.as_str(), root.as_ref(), id, p.version.as_str()]
    };
    let packages: Value = settings.packages.iter().map(of).collect();
    let libraries: Value = { settings.packages.iter().enumerate() }
        .flat_map(|(i, p)| {
            p.libraries
                .iter()
                .map(move |l| list![i, l.to_string_lossy().as_ref()])
        })
        .collect();
    let values = vec![
        packages,
        libraries,
        settings.server.into(),
        settings.multiplayer.into(),
        settings.language.as_str().into(),
        item_prefabs(world, &settings.packages),
        affliction_prefabs(world),
        { settings.packages.iter().enumerate() }
            .filter(|(_, p)| !p.plugin.is_empty())
            .map(|(i, p)| {
                let files = p.plugin.iter();
                let files: Value =
                    { files.map(|f| Value::from(f.to_string_lossy().as_ref())) }.collect();
                list![i, files]
            })
            .collect(),
    ];
    world.insert_resource(Plugins {
        dotnet,
        settings,
        spare: None,
        events: HashSet::new(),
        patches: Vec::new(),
        commands: Vec::new(),
        windows: Windows::default(),
        network: Network::default(),
        messages: Vec::new(),
        spawns: Vec::new(),
        removals: Vec::new(),
        told: Told::default(),
        lines: Vec::new(),
        paused: false,
        seconds: 0.0,
        screen: Screen::default(),
        wishes: Wishes::default(),
        orders: Vec::new(),
        selects: Vec::new(),
    });
    // Which of the two assemblies answers on this thread.
    let side = { world.resource::<Plugins>() }.settings.server;
    let assembly = format!(
        "LuaCsForBarotraumaPlugin{}",
        if side { "Server" } else { "Client" }
    );
    request(world, "bridge.load", vec![assembly.into()]);
    // C# has never heard of the world: everything is news.
    let started = request(world, "start", values);
    let Some(mut plugins) = world.get_resource_mut::<Plugins>() else {
        return;
    };
    let mut kinds: Vec<String> = Vec::new();
    if let Some(started) = started {
        let known = |of: &str, method: &str| {
            let all = scripting::METHODS.iter().chain([&crate::lua::PAUSE_MENU]);
            { all.into_iter() }.any(|m| m.of == of && m.name == method)
        };
        let parts = asked::Given(started.list());
        for patch in parts.get(0).list() {
            let patch = asked::Given(patch.list());
            let (of, method) = (patch.text(0).to_owned(), patch.text(1).to_owned());
            if known(&of, &method) {
                let when = (patch.get(2).is_true(), patch.get(3).is_true());
                plugins.patches.push((of, method, when));
            } else {
                let text =
                    format!("Abyssal cannot patch {of}.{method} yet, so this patch does nothing");
                plugins.write(text, true);
            }
        }
        plugins.events = parts
            .get(1)
            .list()
            .iter()
            .map(|e| e.text().to_lowercase())
            .collect();
        plugins.commands = parts
            .get(2)
            .list()
            .iter()
            .map(|c| c.text().to_lowercase())
            .collect();
        kinds.extend(parts.get(3).list().iter().map(|k| k.text().to_owned()));
    }
    hosts::set(world, Language::CSharp, Some(Arc::new(CSharpHost)));
    // Now somebody answers for them.
    mod_components::register(world, kinds);
}

/// The round is over: ends all mods.
pub fn stop(world: &mut World) {
    if !world.contains_resource::<Plugins>() {
        return;
    }
    mod_components::clear(world);
    request(world, "end", Vec::new());
    mod_bodies::clear(world);
    world.remove_resource::<Plugins>();
    hosts::set(world, Language::CSharp, None);
}

/// What C# is to hear of a character: nothing when it knows it.
fn character_news(world: &World, told: &mut Told, e: Entity) -> Option<Value> {
    let c = world.get::<Character>(e)?;
    let team = abyssal_sim::sim::info::team_of(world, e) as i32;
    let hull = c.hull.map(Target::Hull);
    let now: [Value; 5] = [
        Target::Character(e).into(),
        hull.into(),
        team.into(),
        (!c.alive).into(),
        c.ragdolled.into(),
    ];
    let known = told.afflictions.get(&e);
    let changed = known.is_none_or(|k| !asked::ills(world, e).eq(k.iter().copied()));
    if !changed && told.characters.get(&e) == Some(&now) {
        return None;
    }
    let mut news = now.to_vec();
    news.push(if changed {
        told.afflictions
            .insert(e, asked::ills(world, e).collect::<Vec<Ill>>());
        asked::afflictions(world, e)
    } else {
        Value::Nothing
    });
    told.characters.insert(e, now);
    Some(Value::List(news))
}

/// The same of an item.
fn item_news(world: &World, told: &mut Told, e: Entity) -> Option<Value> {
    let condition = world.get::<ItemCondition>(e).map_or(0.0, |c| c.value);
    let tags = ai::items::item_tags_of(world, e);
    let known = told.items.get(&e);
    if known.is_some_and(|(c, t)| *c == condition && t == tags) {
        return None;
    }
    told.items.insert(e, (condition, tags.to_vec()));
    Some(list![Target::Item(e), condition, tags.join(",")])
}

/// Forgets those who have gone, and says who they are.
fn gone(told: &mut Told, now: [&[Entity]; 2]) -> Vec<Value> {
    let mut gone = Vec::new();
    // Hardly ever does anybody come or go.
    if told.here[0] == now[0] && told.here[1] == now[1] {
        return gone;
    }
    let here: HashSet<Entity> = now.into_iter().flatten().copied().collect();
    told.characters.retain(|e, _| {
        let there = here.contains(e);
        if !there {
            gone.push(Target::Character(*e).into());
        }
        there
    });
    told.afflictions.retain(|e, _| here.contains(e));
    told.items.retain(|e, _| {
        let there = here.contains(e);
        if !there {
            gone.push(Target::Item(*e).into());
        }
        there
    });
    told.here = now.map(<[Entity]>::to_vec);
    gone
}

/// Tells C# what has changed since it was called last, for the fields mods read directly.
fn refresh(world: &mut World) {
    let Some(mut plugins) = world.get_resource_mut::<Plugins>() else {
        return;
    };
    let mut told = std::mem::take(&mut plugins.told);
    let (mut gone_now, mut characters, mut items) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(order) = world.get_resource::<EntityOrder>() {
        gone_now = gone(&mut told, [&order.characters, &order.items]);
        let all = order.characters.iter();
        characters.extend(all.filter_map(|e| character_news(world, &mut told, *e)));
        let all = order.items.iter();
        items.extend(all.filter_map(|e| item_news(world, &mut told, *e)));
    }
    let subs: Value = scripting::main_submarines(world)
        .into_iter()
        .map(Value::from)
        .collect();
    if let Some(mut plugins) = world.get_resource_mut::<Plugins>() {
        plugins.told = told;
    }
    let news = vec![gone_now.into(), characters.into(), items.into(), subs];
    request(world, "refresh", news);
}

/// The same only for those a call is about: it may happen many times in a tick, and the others were told of when the
/// tick began.
fn refresh_some<'a>(world: &mut World, args: impl Iterator<Item = &'a Arg>) {
    let mut about: Vec<Target> = Vec::new();
    for arg in args {
        match arg {
            Arg::Thing(t) => about.push(*t),
            Arg::Things(all) => about.extend(all),
            Arg::Health(e) | Arg::Body(e) => about.push(Target::Character(*e)),
            Arg::Entity(e) if crate::facts::is_character(world, *e) => {
                about.push(Target::Character(*e));
            }
            Arg::Entity(e) => about.push(Target::Item(*e)),
            _ => {}
        }
    }
    let Some(mut plugins) = world.get_resource_mut::<Plugins>() else {
        return;
    };
    let mut told = std::mem::take(&mut plugins.told);
    let (mut characters, mut items) = (Vec::new(), Vec::new());
    for t in about {
        match t {
            Target::Character(e) | Target::Limb(e, _) => {
                characters.extend(character_news(world, &mut told, e));
            }
            Target::Item(e) | Target::Component(e, _) => {
                items.extend(item_news(world, &mut told, e));
            }
            _ => {}
        }
    }
    if let Some(mut plugins) = world.get_resource_mut::<Plugins>() {
        plugins.told = told;
    }
    if !characters.is_empty() || !items.is_empty() {
        let news = vec![Value::List(Vec::new()), characters.into(), items.into()];
        request(world, "refresh", news);
    }
}

/// Time goes by: once for every tick, also when the game is paused.
pub fn update(world: &mut World, seconds: f64, paused: bool) {
    let Some(mut plugins) = world.get_resource_mut::<Plugins>() else {
        return;
    };
    plugins.paused = paused;
    plugins.seconds += seconds;
    let now = plugins.seconds;
    let begun = pace::begin();
    refresh(world);
    pace::end(world, begun, || "news for C#".to_owned());
    call(world, "update", vec![now.into()]);
    spawn_and_remove(world);
    if !paused {
        mod_components::remember(world);
    }
}

/// Asks for something that calls code of mods, and takes back what they have written into fields meanwhile.
fn call(world: &mut World, what: &str, values: Vec<Value>) -> Option<Value> {
    let answer = request(world, what, values)?;
    let parts = asked::Given(answer.list());
    for change in parts.get(1).list() {
        let change = asked::Given(change.list());
        // What belongs to nothing in the world is for the player's screen.
        if *change.get(0) == Value::Nothing {
            if let Some(mut plugins) = world.get_resource_mut::<Plugins>() {
                plugins.wishes.take(&change);
            }
            continue;
        }
        asked::answer(world, "set", &change);
    }
    Some(parts.get(0).clone())
}

fn spawn_and_remove(world: &mut World) {
    let Some(mut plugins) = world.get_resource_mut::<Plugins>() else {
        return;
    };
    let spawns = std::mem::take(&mut plugins.spawns);
    let removals = std::mem::take(&mut plugins.removals);
    for item in removals {
        if crate::facts::item_prefab(world, item).is_some() {
            scripting::remove_item(world, item);
        }
    }
    for s in spawns {
        let item = scripting::spawn_item(world, s.prefab, s.put, s.condition, s.quality);
        if let (Some(later), Some(item)) = (s.later, item) {
            request(
                world,
                "later",
                vec![later.into(), Target::Item(item).into()],
            );
        }
    }
}

/// The lines mods have written since the last time.
pub fn take_lines(world: &mut World) -> Vec<Line> {
    { world.get_resource_mut::<Plugins>() }
        .map_or_else(Vec::new, |mut p| std::mem::take(&mut p.lines))
}

/// The names of the console commands mods have made, in small letters.
#[must_use]
pub fn command_names(world: &World) -> Vec<String> {
    { world.get_resource::<Plugins>() }.map_or_else(Vec::new, |p| p.commands.clone())
}

/// Runs a console command of a mod; `false`: there is none of this name.
pub fn command(world: &mut World, name: &str, words: &[String]) -> bool {
    if !command_names(world).contains(&name.to_lowercase()) {
        return false;
    }
    refresh(world);
    let words: Value = words.iter().map(|w| Value::from(w.as_str())).collect();
    let run = call(world, "command", vec![name.into(), words]);
    run.is_some_and(|r| r.is_true())
}

/// Tells the mods who is there and what has come, and returns what they want of the session.
pub fn exchange(world: &mut World, news: ScriptNews) -> ScriptWishes {
    let Some(mut plugins) = world.get_resource_mut::<Plugins>() else {
        return ScriptWishes::default();
    };
    let (clients, me) = (news.clients.clone(), news.me);
    let known = plugins.network.clients() == clients && plugins.network.me() == me;
    let came = plugins.network.take_news(news);
    if !known {
        let clients: Value = { clients.iter() }
            .map(|c| {
                let e = c
                    .character
                    .and_then(|id| crate::facts::entity_of(world, id));
                let e = e.map(Target::Character);
                list![c.id, c.name.as_str(), c.rights, c.owner, e]
            })
            .collect();
        request(world, "clients", vec![clients, me.into()]);
    }
    for (from, message) in came {
        let Some(mut plugins) = world.get_resource_mut::<Plugins>() else {
            break;
        };
        plugins.messages.push(Message::come(&message));
        let number = plugins.messages.len() - 1;
        let values = vec![message.name.as_str().into(), number.into(), from.into()];
        request(world, "message", values);
    }
    { world.get_resource_mut::<Plugins>() }
        .map(|mut p| {
            // Mods do not keep messages.
            p.messages.clear();
            std::mem::take(&mut p.network.wishes)
        })
        .unwrap_or_default()
}

// --- windows ---

/// The controls mods have made, for the interface that shows them.
pub fn windows(world: &mut World) -> Option<Mut<'_, Windows<()>>> {
    let plugins = world.get_resource_mut::<Plugins>()?;
    Some(plugins.map_unchanged(|p| &mut p.windows))
}

/// The player has done something to a control.
pub fn widget_used(world: &mut World, id: WidgetId, deed: Deed, value: f32, typed: Option<String>) {
    let Some(mut windows) = windows(world) else {
        return;
    };
    let Some(widget) = windows.note(id) else {
        return;
    };
    match deed {
        Deed::Ticked => widget.ticked = value != 0.0,
        Deed::Moved => widget.value = value,
        Deed::Typed => widget.text = typed.unwrap_or_default(),
        Deed::Chosen => widget.chosen = Some(value as usize),
        Deed::Clicked | Deed::Entered | Deed::Focused => {}
    }
    request(
        world,
        "gui",
        vec![id.0.into(), gui::deed(deed).into(), value.into()],
    );
}

/// The game's pause menu has opened or closed: mods add their buttons to it.
pub fn pause_menu(world: &mut World, open: bool) {
    let Some(mut windows) = windows(world) else {
        return;
    };
    let mut parts = Vec::new();
    if open {
        windows.open_pause_menu();
        let mut next = windows
            .pause_menu()
            .map(|p| vec![p.root])
            .unwrap_or_default();
        while let Some(id) = next.pop() {
            let Some(widget) = windows.get(id) else {
                continue;
            };
            parts.push(list![id.0, widget.parent.map(|p| p.0)]);
            next.extend(widget.children.iter().rev());
        }
    } else {
        windows.close_pause_menu();
    }
    request(world, "pause_menu", parts);
}

// --- what the simulation calls ---

fn from_arg(arg: &Arg) -> Value {
    let strengths = |all: &[(usize, f32)]| -> Vec<Value> {
        { all.iter() }
            .map(|(p, s)| Value::Strength(*p as i32, *s))
            .collect()
    };
    match arg {
        Arg::Nil => Value::Nothing,
        Arg::Bool(v) => (*v).into(),
        Arg::Number(v) => (*v).into(),
        Arg::Text(v) => v.as_str().into(),
        Arg::Vector(v) => (*v).into(),
        Arg::Thing(t) => (*t).into(),
        // C# finds out itself what it is.
        Arg::Entity(e) => Target::Item(*e).into(),
        Arg::Things(all) => all.iter().map(|t| Value::from(*t)).collect(),
        Arg::Health(e) => Value::Health(*e),
        Arg::Body(e) => Value::Body(*e),
        Arg::Element(e) => Value::Element(element::text(e)),
        Arg::Affliction(prefab, strength) => Value::Strength(*prefab as i32, *strength),
        Arg::Afflictions(all) => strengths(all).into(),
        Arg::AttackResult(all, damage) => Value::Attack(strengths(all), *damage),
        Arg::Message(name, text, kind, sender) => {
            let sender = sender.map(Target::Character);
            list![name.as_str(), text.as_str(), *kind, sender]
        }
    }
}

fn arguments(args: &Args) -> Value {
    { args.iter() }
        .map(|(name, arg)| list![*name, from_arg(arg)])
        .collect()
}

struct CSharpHost;

fn patch(world: &World, of: &str, method: &str) -> Option<(bool, bool)> {
    let plugins = world.get_resource::<Plugins>()?;
    { plugins.patches.iter() }
        .find(|(o, m, _)| m == method && o == of)
        .map(|p| p.2)
}

fn person(who: Option<Entity>) -> Value {
    who.map(Target::Character).into()
}

impl ModHost for CSharpHost {
    fn component(
        &self,
        world: &mut World,
        item: Entity,
        component: usize,
        moment: Moment<'_>,
    ) -> bool {
        let this = Target::Component(item, component as u16);
        let mut values = vec![this.into()];
        match moment {
            Moment::Made => {
                let Some((element, saved)) = parts::element(world, item, component) else {
                    return false;
                };
                values.extend(["made".into(), element.into(), saved.into()]);
            }
            Moment::Loaded => values.push("loaded".into()),
            Moment::Update => values.push("update".into()),
            Moment::UpdateBroken => values.push("broken".into()),
            Moment::Signal(connection, signal) => {
                let source = parts::item_at(world, signal.source);
                values.extend([
                    "signal".into(),
                    connection.into(),
                    signal.value.as_str().into(),
                    signal.sender.map(Target::Character).into(),
                    source.map(Target::Item).into(),
                    signal.power.into(),
                    signal.strength.into(),
                    signal.step.into(),
                ]);
            }
            Moment::Use(who) => values.extend(["use".into(), person(who)]),
            Moment::SecondaryUse(who) => values.extend(["secondary_use".into(), person(who)]),
            Moment::Select(who) => values.extend(["select".into(), person(Some(who))]),
            Moment::Pick(who) => values.extend(["pick".into(), person(Some(who))]),
            Moment::Equip(who) => values.extend(["equip".into(), person(Some(who))]),
            Moment::Unequip(who) => values.extend(["unequip".into(), person(Some(who))]),
            Moment::Drop(who) => values.extend(["drop".into(), person(who)]),
            Moment::Broken => values.push("item_broken".into()),
            Moment::Removed => values.push("removed".into()),
        }
        call(world, "component", values).is_some_and(|agreed| agreed.is_true())
    }

    fn saved(&self, world: &mut World, item: Entity, component: usize) -> Option<Element> {
        let this = Target::Component(item, component as u16);
        let saved = request(world, "component.saved", vec![this.into()])?;
        let text = Some(saved.text()).filter(|t| !t.is_empty())?;
        Document::parse(text).ok().map(|d| d.root)
    }

    fn touched(&self, world: &mut World, touch: &mod_bodies::Touch) -> bool {
        let values = surroundings::touched(world, touch);
        // One that goes wrong holds nothing up.
        call(world, "touched", values).is_some_and(|held| held.is_true())
    }

    fn hears(&self, world: &World, event: &str) -> bool {
        { world.get_resource::<Plugins>() }.is_some_and(|p| {
            !p.events.is_empty()
                && (p.events.contains(event) || p.events.contains(&event.to_lowercase()))
        })
    }

    fn event(&self, world: &mut World, event: &str, args: Vec<Arg>) -> Arg {
        refresh_some(world, args.iter());
        let values = args.iter().map(from_arg).collect();
        let answer = call(world, "event", vec![event.into(), values]);
        answer.map_or(Arg::Nil, Value::into_arg)
    }

    fn patched(&self, world: &World, of: &str, method: &str) -> bool {
        patch(world, of, method).is_some()
    }

    fn before(&self, world: &mut World, method: Method, this: Arg, args: &mut Args) -> Option<Arg> {
        patch(world, method.of, method.name).filter(|p| p.0)?;
        refresh_some(
            world,
            std::iter::once(&this).chain(args.iter().map(|(_, a)| a)),
        );
        let values = vec![
            method.of.into(),
            method.name.into(),
            from_arg(&this),
            arguments(args),
        ];
        let answer = call(world, "before", values)?;
        let parts = asked::Given(answer.list());
        for change in parts.get(2).list() {
            let change = asked::Given(change.list());
            if let Some((_, arg)) = args.iter_mut().find(|(name, _)| *name == change.text(0)) {
                *arg = change.get(1).clone().into_arg();
            }
        }
        { parts.get(0).is_true() }.then(|| parts.get(1).clone().into_arg())
    }

    fn after(
        &self,
        world: &mut World,
        method: Method,
        this: Arg,
        args: &Args,
        value: Arg,
    ) -> Option<Arg> {
        patch(world, method.of, method.name).filter(|p| p.1)?;
        refresh_some(
            world,
            std::iter::once(&this).chain(args.iter().map(|(_, a)| a)),
        );
        let values = vec![
            method.of.into(),
            method.name.into(),
            from_arg(&this),
            arguments(args),
            from_arg(&value),
        ];
        let answer = call(world, "after", values)?;
        let parts = asked::Given(answer.list());
        { parts.get(0).is_true() }.then(|| parts.get(1).clone().into_arg())
    }
}
