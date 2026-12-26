// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The scripts of mods in a round: which may run, their time, what they write,
//! and what they tell those on the other side (`docs/specs/lua-mods.md` §1, §2,
//! §9; ADR 0035).
//!
//! Every round starts them anew.

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::{ContentPackage, ModCode, code_allowed};
use abyssal_modding::lua::{self, Mod};
use abyssal_modding::{csharp, pace, wasm};
use abyssal_sim::sim::Simulation;
use abyssal_ui::Color;

use abyssal_net::round_scripts::{RoundScripts, ScriptNews, ScriptWishes};

use super::console::ViewConsole;
use crate::play::Content;
use crate::play::online::link::{Link, chat_kind};

/// Lines of scripts in the console (LuaCs writes them in this colour too).
const WRITTEN: Color = Color::rgba(147, 112, 219, 255);
const WRONG: Color = Color::rgba(255, 96, 96, 255);

fn as_mod(package: &ContentPackage) -> Mod {
    Mod {
        name: package.name.clone(),
        root: package.dir.clone(),
        workshop_id: package.workshop_id,
    }
}

/// What the player has switched on, for the languages Abyssal runs itself.
#[derive(Clone, Default)]
struct Chosen {
    lua: lua::Settings,
    rust: wasm::Settings,
    csharp: csharp::Settings,
    /// The packages of `csharp` whose code may run.
    allowed: Vec<Option<ContentPackage>>,
    /// The game's folder, where the .NET runtime may be.
    install: PathBuf,
}

impl Chosen {
    /// For a server, or for a client of one.
    fn online(mut self, server: bool) -> Self {
        (self.lua.server, self.lua.multiplayer) = (server, true);
        (self.rust.server, self.rust.multiplayer) = (server, true);
        (self.csharp.server, self.csharp.multiplayer) = (server, true);
        self
    }
}

/// The mods whose code the player has switched on; `None` if there are none.
fn chosen(content: &Content, settings: &Settings) -> Option<Chosen> {
    let state = &content.mods;
    let enabled: Vec<usize> = state.enabled.in_priority_order().collect();
    let packages = || { enabled.iter() }.filter_map(|&i| Some((i, state.packages.get(i)?)));
    let with = |has: fn(ModCode) -> bool| {
        packages().filter(move |(i, package)| {
            let code = { state.code.get(*i) }
                .copied()
                .unwrap_or_else(|| ModCode::of(package));
            has(code) && code_allowed(package, &settings.game.mod_code)
        })
    };
    let mods: Vec<Mod> = with(|c| c.lua).map(|(_, p)| as_mod(p)).collect();
    let modules: Vec<_> = with(|c| c.rust)
        .map(|(_, p)| wasm::Mod {
            name: p.name.clone(),
            root: p.dir.clone(),
        })
        .collect();
    let libraries = with(|c| c.libraries).count();
    if mods.is_empty() && modules.is_empty() && libraries == 0 {
        return None;
    }
    let Some(data) = crate::play::console::data_dir() else {
        tracing::warn!("no folder for the files of mods: their scripts do not run");
        return None;
    };
    let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref());
    let texts = content.texts.store(language.original);
    let rust = wasm::Settings {
        mods: modules,
        data: data.join("mods"),
        ..wasm::Settings::default()
    };
    let lua = lua::Settings {
        mods,
        packages: packages().map(|(_, p)| as_mod(p)).collect(),
        data: data.join("mods"),
        server: false,
        multiplayer: false,
        texts: Some(Arc::new(move |key| {
            texts.get_pinned(key).map(str::to_owned)
        })),
    };
    // Which libraries are for this side is known when the round begins.
    let runs = |package: &ContentPackage| code_allowed(package, &settings.game.mod_code);
    let csharp = csharp::Settings {
        packages: packages()
            .map(|(_, p)| csharp::Package {
                name: p.name.clone(),
                root: p.dir.clone(),
                workshop_id: p.workshop_id,
                version: p.mod_version.clone(),
                libraries: Vec::new(),
                plugin: Vec::new(),
            })
            .collect(),
        data: data.join("mods"),
        language: language.original.to_owned(),
        texts: lua.texts.clone(),
        ..csharp::Settings::default()
    };
    let allowed = packages()
        .map(|(_, p)| runs(p).then(|| p.clone()))
        .collect();
    Some(Chosen {
        lua,
        rust,
        csharp,
        allowed,
        install: content.install_root.clone(),
    })
}

/// Whether any scripts will run in the player's rounds.
pub fn any(content: &Content, settings: &Settings) -> bool {
    chosen(content, settings).is_some()
}

/// Starts the scripts the player has switched on, for a round that has just been
/// built; `online` as a client of a server.
pub fn start(sim: &mut Simulation, content: &Content, settings: &Settings, online: bool) {
    if let Some(mods) = chosen(content, settings) {
        begin(sim, if online { mods.online(false) } else { mods });
    }
}

fn begin(sim: &mut Simulation, mut mods: Chosen) {
    let server = mods.csharp.server;
    let (os, names) = (std::env::consts::OS, mods.csharp.packages.clone());
    let there = |name: &str| {
        names.iter().any(|p| {
            let number = p.workshop_id.map(|n| n.to_string());
            p.name.eq_ignore_ascii_case(name) || number.as_deref() == Some(name)
        })
    };
    for (package, allowed) in mods.csharp.packages.iter_mut().zip(&mods.allowed) {
        if let Some(allowed) = allowed {
            package.libraries = abyssal_content::libraries(allowed, server, os);
            if let Some(plugin) = abyssal_content::plugin_files(allowed, server, os, &there) {
                if plugin.of_another_system {
                    tracing::info!(
                        "{}: its plugin was not made for this system; .NET code should run here all the same",
                        package.name
                    );
                }
                package.plugin = plugin.assemblies;
            }
        }
    }
    let lua = mods.lua.mods.iter().map(|m| m.name.as_str());
    let rust = mods.rust.mods.iter().map(|m| m.name.as_str());
    let csharp = { mods.csharp.packages.iter() }
        .filter(|p| !p.libraries.is_empty() || !p.plugin.is_empty())
        .map(|p| p.name.as_str());
    let has_csharp = csharp.clone().next().is_some();
    let names: Vec<&str> = lua.chain(rust).chain(csharp).collect();
    tracing::info!("scripts of mods: {}", names.join(", "));
    let world = sim.world_mut();
    lua::start(world, mods.lua);
    wasm::start(world, &mods.rust);
    // .NET starts only for those who need it.
    if has_csharp && let Some(dotnet) = super::dotnet::runtime(&mods.install) {
        csharp::start(world, dotnet, mods.csharp);
    }
    lua::round(world, true);
}

/// Passes on what the scripts have to tell: messages for the server and lines of
/// the chat.
pub fn exchange(sim: &mut Simulation, mut link: Option<&mut Link>) {
    let news = { link.as_deref_mut() }.map(|l| l.session.script_news());
    let news = news.unwrap_or_default();
    let wishes = talk(sim, news);
    for line in &wishes.lines {
        sim.net_say(None, &line.sender, &line.text, chat_kind(line.kind));
    }
    if let Some(link) = link {
        link.script_wishes(&wishes);
    }
}

/// Tells the mods of every language the news and gathers what they want.
fn talk(sim: &mut Simulation, news: ScriptNews) -> ScriptWishes {
    let of_rust = wasm::exchange(sim.world_mut(), &news);
    let of_csharp = csharp::exchange(sim.world_mut(), news.clone());
    let mut wishes = lua::exchange(sim.world_mut(), news);
    for more in [of_rust, of_csharp] {
        wishes.listens.extend(more.listens);
        wishes.posts.extend(more.posts);
        wishes.lines.extend(more.lines);
        wishes.control.extend(more.control);
        wishes.commands.extend(more.commands);
    }
    wishes
}

/// The scripts of a server's rounds.
struct ServerScripts(Chosen);

impl std::fmt::Debug for ServerScripts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let rust = self.0.rust.mods.iter().map(|m| &m.name);
        let csharp = { self.0.csharp.packages.iter().zip(&self.0.allowed) }
            .filter(|(_, allowed)| allowed.is_some())
            .map(|(p, _)| &p.name);
        let names = self
            .0
            .lua
            .mods
            .iter()
            .map(|m| &m.name)
            .chain(rust)
            .chain(csharp);
        f.debug_list().entries(names).finish()
    }
}

/// What a server runs in its rounds: the scripts the one who runs it has switched
/// on.
pub fn of_server(content: &Content, settings: &Settings) -> Option<Arc<dyn RoundScripts>> {
    let mods = chosen(content, settings)?.online(true);
    Some(Arc::new(ServerScripts(mods)))
}

impl RoundScripts for ServerScripts {
    fn start(&self, sim: &mut Simulation) {
        begin(sim, self.0.clone());
    }

    fn tick(&self, sim: &mut Simulation, seconds: f32) {
        update(sim, seconds, false);
    }

    fn exchange(&self, sim: &mut Simulation, news: ScriptNews) -> ScriptWishes {
        talk(sim, news)
    }

    fn lines(&self, sim: &mut Simulation) -> Vec<String> {
        lines_of(sim).into_iter().map(|l| l.text).collect()
    }

    fn end(&self, sim: &mut Simulation) {
        end(sim);
    }
}

/// Time for the scripts: after every tick, and for every picture while the game
/// is paused.
pub fn update(sim: &mut Simulation, seconds: f32, paused: bool) {
    let begun = pace::begin();
    lua::update(sim.world_mut(), f64::from(seconds), paused);
    pace::end(sim.world(), begun, || "all Lua mods, at the end".to_owned());
    if !paused {
        wasm::update(sim.world_mut(), seconds);
    }
    let begun = pace::begin();
    csharp::update(sim.world_mut(), f64::from(seconds), paused);
    csharp::carry_out(sim);
    pace::end(sim.world(), begun, || "all C# mods, at the end".to_owned());
    pace::tick(sim.world());
}

fn lines_of(sim: &mut Simulation) -> Vec<lua::Line> {
    let mut lines = lua::take_lines(sim.world_mut());
    lines.extend(wasm::take_lines(sim.world_mut()));
    lines.extend(csharp::take_lines(sim.world_mut()));
    lines
}

/// Shows in the console what scripts have written, and lets it know their commands.
pub fn show(sim: &mut Simulation, console: &mut ViewConsole) {
    let mut commands = lua::command_names(sim.world());
    commands.extend(csharp::command_names(sim.world()));
    if console.window.core.mod_commands.len() != commands.len() {
        console.window.core.mod_commands = commands;
    }
    for line in lines_of(sim) {
        let color = if line.error { WRONG } else { WRITTEN };
        for text in line.text.lines() {
            console.window.core.print(text, color);
        }
    }
}

/// The round is over.
pub fn end(sim: &mut Simulation) {
    lua::round(sim.world_mut(), false);
    lua::stop(sim.world_mut());
    wasm::stop(sim.world_mut());
    csharp::stop(sim.world_mut());
}
