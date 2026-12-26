// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Console commands in the submarine view (the original's sub editor test
//! mode: cheats need no `enablecheats`), the `--dev` debug keys mapped to
//! console lines, and argument completion lists.
//! Rules: docs/specs/debug-console.md §4.8, §10, §13, §18 decisions 1–2.

use abyssal_core::collections::HashSet;
use std::sync::Arc;

use abyssal_l10n::TextStore;
use abyssal_sim::sim::HullState;
use abyssal_sim::sim::characters::snapshot;
use abyssal_sim::sim::components::{GameId, ItemCondition};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::console::window::ConsoleWindow;
use abyssal_ui::console::{ConsoleCore, Invocation, colors};

use crate::play::Content;
use crate::play::console::{ItemEntry, Overlay, not_available};

/// The `--dev` key → console line (§13, decision 1 (b)); `controlling`
/// = a character is controlled (C, B, R, X, E, H are game keys then; K,
/// M, Y, U, F9–F11 need a character).
pub fn dev_key_command(code: &str, controlling: bool) -> Option<&'static str> {
    Some(match (code, controlling) {
        ("L", _) => "lights",
        ("C", false) => "abyssal.aberration",
        ("V", _) => "abyssal.loseye",
        ("E", false) => "abyssal.door",
        ("B", false) => "abyssal.breakwalls",
        ("N", _) => "fixwalls",
        ("O", _) => "abyssal.doors",
        ("H", false) => "spawn human cursor",
        ("Q", _) => "abyssal.cycle",
        ("R", false) => "abyssal.fire",
        ("J", _) => "spawn crawler cursor",
        ("K", true) => "abyssal.kit k",
        ("M", true) => "abyssal.kit m",
        ("Y", true) => "abyssal.kit y",
        ("U", true) => "abyssal.kit u",
        ("F9", true) => "abyssal.kit f9",
        ("F10", true) => "abyssal.kit f10",
        ("F11", true) => "abyssal.kit f11",
        ("X", false) => "abyssal.explosion",
        ("F5", _) => "abyssal.lowoxygen",
        ("F6", _) => "abyssal.nextaffliction",
        ("F7", _) => "giveaffliction blunttrauma 15",
        ("F8", _) => "revive",
        _ => return None,
    })
}

/// True when a key press is taken by its `--dev` debug command and must
/// not reach the game bindings: only with the free camera (while
/// controlling, C, B, R, X, E and H stay game keys and the other debug
/// keys keep reaching the bindings as before).
pub fn dev_key_consumed(dev: bool, code: &str, controlling: bool) -> bool {
    dev && !controlling && dev_key_command(code, false).is_some()
}

/// What the view itself must change after a command (state the view owns).
#[derive(Debug, Clone, PartialEq)]
pub enum ViewAction {
    /// Lighting on, off or toggled.
    Lighting(Option<bool>),
    /// Toggle chromatic aberration.
    Aberration,
    /// Place or remove the LOS eye at the cursor.
    LosEye,
    /// Toggle the door nearest to the cursor.
    Door,
    /// Open or close every door.
    AllDoors,
    /// Wall damage at the cursor.
    BreakWalls,
    /// Repair every wall.
    FixWalls,
    /// A fire at the cursor.
    Fire,
    /// An explosion (XML) at the cursor.
    Explosion(String),
    /// A test kit (`K`, `M`, `Y`, `U`, `F9`…`F11`).
    Kit(String),
    /// A health debug key (`F5`…`F8`).
    HealthKey(String),
    /// A character was spawned.
    Spawned(EntityId),
    /// Control the next spawned character, then the free camera.
    Cycle,
    /// Take control of a character (`None` = free camera).
    Control(Option<EntityId>),
    /// `freecam`: leave the character, or return to the one left
    /// (§10.5).
    FreeCam,
    /// Objective list operations (`add:<id>/<parent>` …).
    Objective(String),
    /// Open a store of the current location (temporary debug opening,
    /// `store.md` §9.1).
    OpenStore(Option<String>),
    /// Allow or forbid jumping about the campaign map.
    CampaignTeleport,
}

/// A character as the targeting rule sees it (§4.8).
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// Id.
    pub id: EntityId,
    /// Display name.
    pub name: String,
    /// Alive.
    pub alive: bool,
    /// A human.
    pub human: bool,
}

/// The result of the targeting rule.
#[derive(Debug, Clone, PartialEq)]
pub enum Targeted {
    /// The character, and the number of name matches when several matched
    /// without an index (for the hint).
    Found(EntityId, usize),
    /// No character matched.
    None,
    /// The index was out of range (error).
    BadIndex(usize, usize),
}

/// §4.8: `/me` → the controlled character; otherwise the first argument
/// that is a whole character name (ignoring case), the first later
/// integer as an index; matches ordered living first, then humans first.
pub fn find_target(args: &[String], characters: &[Target], me: Option<EntityId>) -> Targeted {
    for (i, a) in args.iter().enumerate() {
        if a == "/me" {
            return me.map_or(Targeted::None, |id| Targeted::Found(id, 1));
        }
        let mut matches: Vec<&Target> = characters
            .iter()
            .filter(|c| c.name.eq_ignore_ascii_case(a))
            .collect();
        if matches.is_empty() {
            continue;
        }
        matches.sort_by_key(|c| (!c.alive, !c.human));
        let index = args[i + 1..].iter().find_map(|a| a.parse::<i64>().ok());
        return match index {
            Some(n) if n < 0 || n as usize >= matches.len() => {
                Targeted::BadIndex(n.max(0) as usize, matches.len())
            }
            Some(n) => Targeted::Found(matches[n as usize].id, 1),
            None => Targeted::Found(matches[0].id, matches.len()),
        };
    }
    Targeted::None
}

/// Where `spawnitem` puts items (§10.12.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemPlace {
    /// At the cursor.
    Cursor,
    /// The controlled character's inventory.
    Inventory,
    /// A cargo spawn point.
    Cargo,
    /// A named character's inventory (looked up from argument 2).
    Character(String),
}

/// The parsed arguments of `spawnitem` (§10.12.1 steps 2–3).
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnItemArgs {
    /// The item argument.
    pub item: String,
    /// The place, if one was found.
    pub place: Option<ItemPlace>,
    /// Amount (capped at 100).
    pub amount: i32,
    /// Condition percent (unclamped).
    pub condition: f32,
    /// Quality name, lower case (`normal` if unknown).
    pub quality: &'static str,
}

/// Parses `spawnitem` arguments; `is_character` tells character names
/// with an inventory. `None` without arguments.
pub fn parse_spawnitem(
    args: &[String],
    is_character: &dyn Fn(&str) -> bool,
) -> Option<SpawnItemArgs> {
    let item = args.first()?.clone();
    let mut out = SpawnItemArgs {
        item,
        place: None,
        amount: 1,
        condition: 100.0,
        quality: "normal",
    };
    // Keywords are case-sensitive; `random` is not one.
    let found = args.iter().enumerate().find_map(|(i, a)| {
        let place = match a.as_str() {
            "cursor" => ItemPlace::Cursor,
            "inventory" => ItemPlace::Inventory,
            "cargo" => ItemPlace::Cargo,
            name if is_character(name) => ItemPlace::Character(args.get(1)?.clone()),
            _ => return None,
        };
        Some((i, place))
    });
    if let Some((i, place)) = found {
        out.place = Some(place);
        if let Some(a) = args.get(i + 1) {
            out.amount = a.parse::<i32>().unwrap_or(1).min(100);
        }
        if let Some(c) = args.get(i + 2) {
            out.condition = c.parse::<f32>().unwrap_or(100.0);
        }
        if let Some(q) = args.get(i + 3) {
            out.quality = match q.to_lowercase().as_str() {
                "good" => "good",
                "excellent" => "excellent",
                "masterwork" => "masterwork",
                _ => "normal",
            };
        }
    }
    Some(out)
}

/// Finds an item prefab: display name, original name or alias (ignoring
/// case), else the identifier (§10.12.1 step 1).
pub fn find_item<'a>(items: &'a [ItemEntry], name: &str) -> Option<&'a ItemEntry> {
    items
        .iter()
        .find(|i| {
            i.name.eq_ignore_ascii_case(name)
                || i.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
        })
        .or_else(|| {
            items
                .iter()
                .find(|i| i.identifier.eq_ignore_ascii_case(name))
        })
}

/// The explosion of `explosion` (§10.4): range, force, damage, structure,
/// item, EMP and ballast flora damage; an unparsable argument is 0. Built
/// like the original's code-built explosions (`internaldamage`,
/// `attacks-and-explosions.md` §7).
pub fn explosion_xml(args: &[String]) -> String {
    let defaults = [500.0, 10.0, 50.0, 20.0, 100.0, 0.0, 50.0];
    let v: Vec<f32> = defaults
        .iter()
        .enumerate()
        .map(|(i, d)| args.get(i).map_or(*d, |a| a.parse().unwrap_or(0.0)))
        .collect();
    abyssal_content::prefabs::weapons::code_built_explosion(
        v[0], v[1], v[2], v[3], v[4], v[5], v[6],
    )
}

/// `ballastflora infect [id]` / `ballastflora growthwarp <n>`
/// (`ballast-flora.md` §3.4).
fn ballast_flora(core: &mut ConsoleCore, cx: &mut Ctx<'_>, args: &[String]) {
    use abyssal_sim::sim::ballast_flora::InfectError;
    match args.first().map(|a| a.to_lowercase()).as_deref() {
        Some("infect") => match cx.sim.ballast_flora_infect(args.get(1).map(String::as_str)) {
            Ok((pump, prefab, hull)) => core.say(
                "console-ballastflora-infected",
                &[
                    ("pump", &pump.0.to_string()),
                    ("prefab", &prefab),
                    ("hull", &hull.0.to_string()),
                ],
                colors::YELLOW,
            ),
            Err(InfectError::UnknownPrefab(name)) => {
                core.fail("console-ballastflora-unknown", &[("name", &name)]);
            }
            Err(_) => core.fail("console-ballastflora-no-pump", &[]),
        },
        Some("growthwarp") => {
            let n = args.get(1).and_then(|a| a.parse::<i32>().ok()).unwrap_or(0);
            cx.sim.ballast_flora_growth_warp(n);
            tracing::info!("ballast flora growth warp {n}");
            core.say(
                "console-ballastflora-growthwarp",
                &[("amount", &n.to_string())],
                colors::YELLOW,
            );
        }
        _ => core.fail("console-ballastflora-usage", &[]),
    }
}

// Matches original behaviour: the fastest growth (`growables.md` §23).
const FASTEST_GROWTH: f32 = 1000.0;

/// The commands about plants (`growables.md` §23).
fn garden(core: &mut ConsoleCore, cx: &mut Ctx<'_>, command: &str, args: &[String]) {
    let value = args
        .first()
        .and_then(|a| a.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite());
    let Some(value) = value else {
        core.fail("console-garden-number", &[]);
        return;
    };
    let shown = value.to_string();
    match command {
        "growthdelay" => {
            cx.sim.garden_mut().tick_delay = value;
            core.say(
                "console-garden-delay",
                &[("value", &shown)],
                colors::LIME_GREEN,
            );
        }
        "growfaster" if value <= 0.0 => core.fail("console-garden-number", &[]),
        "growfaster" => {
            let speed = value.min(FASTEST_GROWTH);
            cx.sim.garden_mut().speed = speed;
            core.say(
                "console-garden-speed",
                &[("value", &speed.to_string())],
                colors::LIME_GREEN,
            );
        }
        _ => {
            let percent = value.clamp(0.0, 100.0);
            let [[l, t], [r, b]] = cx.view;
            let plants: Vec<(EntityId, EntityId)> = cx
                .sim
                .plants()
                .iter()
                .map(|p| (p.planter, p.seed))
                .collect();
            let mut changed = 0;
            for (planter, seed) in plants {
                let seen = cx
                    .sim
                    .item_world_position(planter)
                    .is_some_and(|[x, y]| x >= l && x <= r && y <= t && y >= b);
                if seen
                    && cx
                        .sim
                        .edit_plant(seed, |p| p.set_health(p.max_health() * percent / 100.0))
                {
                    changed += 1;
                }
            }
            core.say(
                "console-garden-health",
                &[
                    ("count", &changed.to_string()),
                    ("value", &percent.to_string()),
                ],
                colors::LIME_GREEN,
            );
        }
    }
}

/// `settainted` (`genetics.md` §10).
fn set_tainted(core: &mut ConsoleCore, cx: &mut Ctx<'_>, args: &[String]) {
    let focused = cx
        .controlled
        .and_then(|c| cx.sim.interaction(c))
        .and_then(|i| i.focused_item);
    let gene = focused
        .or(cx.slot_item)
        .filter(|&i| cx.sim.gene(i).is_some());
    let Some(gene) = gene else {
        core.fail("console-tainted-no-gene", &[]);
        return;
    };
    let tainted = parse_flag(args.first()).unwrap_or(true);
    cx.sim.set_gene_tainted(gene, tainted);
    let line = if tainted {
        "console-tainted-on"
    } else {
        "console-tainted-off"
    };
    core.say(line, &[], colors::YELLOW);
}

/// Parses `true`/`false` (ignoring case).
fn parse_flag(a: Option<&String>) -> Option<bool> {
    match a.map(|s| s.to_lowercase()) {
        Some(s) if s == "true" => Some(true),
        Some(s) if s == "false" => Some(false),
        _ => None,
    }
}

/// Debug toggles (`debugdraw` draws; the others only print their state so
/// far).
#[derive(Debug, Clone, Default)]
struct Toggles {
    los: bool,
    lighting: bool,
    crew_ai: bool,
    enemy_ai: bool,
    debug_draw: bool,
    debug_draw_los: bool,
    debug_wiring: bool,
    interact: bool,
    hud_layout: bool,
    localization: bool,
    dev_mode: bool,
    edit_water: bool,
    edit_fire: bool,
    god_mainsub: bool,
}

impl Toggles {
    /// Nothing was switched yet.
    fn new() -> Self {
        Self {
            los: true,
            lighting: true,
            crew_ai: true,
            enemy_ai: true,
            ..Self::default()
        }
    }
}

/// The switches as a round left them; `None`: untouched.
#[derive(Debug, Default)]
pub struct KeptSwitches(Option<Toggles>);

/// The submarine view's console: the window, the overlay and the state
/// its commands keep.
pub struct ViewConsole {
    /// The window and its core.
    pub window: ConsoleWindow,
    /// FPS counter and frame times.
    pub overlay: Overlay,
    items: Vec<ItemEntry>,
    toggles: Toggles,
    /// HUD hidden by `togglehud`.
    pub hud_hidden: bool,
    ragdolled: HashSet<EntityId>,
    frozen: HashSet<EntityId>,
    affliction_names: Vec<(String, String)>,
    /// Talents and jobs with their display names.
    talent_names: Vec<(String, String)>,
    job_names: Vec<(String, String)>,
    command_names: Vec<String>,
}

/// The lists completion draws from (borrowed apart from the window).
pub struct ArgLists<'a> {
    items: &'a [ItemEntry],
    afflictions: &'a [(String, String)],
    talents: &'a [(String, String)],
    jobs: &'a [(String, String)],
    commands: &'a [String],
}

/// What a command can see and change besides the view's own state.
pub struct Ctx<'a> {
    /// The simulation.
    pub sim: &'a mut Simulation,
    /// Content.
    pub content: &'a Content,
    /// The controlled character.
    pub controlled: Option<EntityId>,
    /// The cursor in simulation world space.
    pub cursor: [f32; 2],
    /// The main sub's position in simulation world space.
    pub main_sub: [f32; 2],
    /// Top left and bottom right of the view in simulation world space.
    pub view: [[f32; 2]; 2],
    /// The item in the inventory slot under the cursor.
    pub slot_item: Option<EntityId>,
    /// Settings file (`savebinds`).
    pub settings: &'a mut abyssal_config::Settings,
    /// Where settings are saved.
    pub settings_path: Option<&'a std::path::Path>,
}

impl ViewConsole {
    /// The console of the view.
    pub fn new(
        window: ConsoleWindow,
        overlay: Overlay,
        content: &Content,
        texts: &TextStore,
    ) -> Self {
        let affliction_names = content
            .characters
            .afflictions
            .prefabs
            .iter()
            .map(|p| (p.identifier.clone(), p.name.clone()))
            .collect();
        let game = |k: &str| texts.get(k).map(abyssal_l10n::unescape);
        let talent_names = content
            .talents
            .talents
            .iter()
            .map(|t| (t.identifier.clone(), t.display_name(&game)))
            .collect();
        let job_names = content
            .talents
            .trees
            .iter()
            .map(|t| {
                let name = game(&format!("JobName.{}", t.job));
                (t.job.clone(), name.unwrap_or_else(|| t.job.clone()))
            })
            .collect();
        let command_names = window
            .core
            .commands()
            .iter()
            .map(|c| c.primary().to_owned())
            .collect();
        Self {
            command_names,
            window,
            overlay,
            items: crate::play::console::item_list(content, texts),
            toggles: Toggles::new(),
            hud_hidden: false,
            ragdolled: HashSet::default(),
            frozen: HashSet::default(),
            affliction_names,
            talent_names,
            job_names,
        }
    }

    /// Wiring debug mode (`debugwiring`, `wiring.md` §5.9)?
    pub fn debug_wiring(&self) -> bool {
        self.toggles.debug_wiring
    }

    /// Line of sight on (`los`)?
    pub fn los(&self) -> bool {
        self.toggles.los
    }

    /// Lighting on (`lighting`)?
    pub fn lighting(&self) -> bool {
        self.toggles.lighting
    }

    /// `lighting` was switched.
    pub fn set_lighting(&mut self, on: bool) {
        self.toggles.lighting = on;
    }

    /// The switches the next round goes on with.
    pub fn switches(&self) -> KeptSwitches {
        KeptSwitches(Some(self.toggles.clone()))
    }

    /// Goes on with the switches of the last round. Matches original
    /// behaviour: the end of a round switches the line of sight and the HUD
    /// on again (the first not in dev mode), and what was done to a
    /// character or submarine goes with it.
    pub fn recall(&mut self, kept: &KeptSwitches, sim: &mut Simulation) {
        let Some(t) = &kept.0 else { return };
        self.toggles = Toggles {
            los: t.los || !t.dev_mode,
            god_mainsub: false,
            ..t.clone()
        };
        sim.set_crew_ai_enabled(t.crew_ai);
        sim.set_enemy_ai_enabled(t.enemy_ai);
    }

    /// Global debug drawing (`debugdraw`)?
    pub fn debug_draw(&self) -> bool {
        self.toggles.debug_draw
    }

    /// Water editing with the mouse (`editwater`)?
    pub fn edit_water(&self) -> bool {
        self.toggles.edit_water
    }

    /// Fire editing with the mouse (`editfire`)?
    pub fn edit_fire(&self) -> bool {
        self.toggles.edit_fire
    }

    /// Per-tick upkeep: forced ragdolls and frozen characters.
    pub fn tick(&self, sim: &mut Simulation) {
        for &id in &self.ragdolled {
            sim.request_ragdoll(id);
        }
        for &id in &self.frozen {
            sim.set_character_frozen(id, true);
        }
    }

    /// The window and the completion lists, borrowed apart.
    pub fn parts(&mut self) -> (&mut ConsoleWindow, ArgLists<'_>) {
        (
            &mut self.window,
            ArgLists {
                items: &self.items,
                afflictions: &self.affliction_names,
                talents: &self.talent_names,
                jobs: &self.job_names,
                commands: &self.command_names,
            },
        )
    }

    /// Runs a command; the view applies the returned actions.
    pub fn run(&mut self, inv: &Invocation, cx: &mut Ctx<'_>) -> Vec<ViewAction> {
        let mut actions = Vec::new();
        let args = &inv.args;
        let core = &mut self.window.core;
        match inv.command {
            // The server has it.
            abyssal_ui::console::SERVER_LINE => {}
            abyssal_ui::console::MOD_COMMAND => {
                if let Some((name, words)) = args.split_first() {
                    let world = cx.sim.world_mut();
                    if !abyssal_modding::lua::command(world, name, words) {
                        abyssal_modding::csharp::command(world, name, words);
                    }
                }
            }
            c if self.overlay.command(core, c) => {}
            "savebinds" => {
                let answer = args.first().map_or("", String::as_str);
                match cx.settings_path {
                    Some(p) => crate::play::console::save_binds(core, cx.settings, p, answer),
                    None => core.fail("console-savebinds-failed", &[("error", "-")]),
                }
            }
            "items" => crate::play::console::list_items(core, &self.items),
            "abyssal.store" => actions.push(ViewAction::OpenStore(args.first().cloned())),
            "spawnitem" => spawn_item(core, cx, &self.items, args),
            "give" => {
                if cx.controlled.is_none() {
                    core.fail("console-no-controlled-character", &[]);
                    return actions;
                }
                if args.is_empty() {
                    core.fail("console-give-no-item", &[]);
                    return actions;
                }
                let mut a = vec![args[0].clone(), "inventory".to_owned()];
                a.extend(args[1..].iter().cloned());
                spawn_item(core, cx, &self.items, &a);
            }
            "spawn" => {
                if let Some(id) = spawn(core, cx, args) {
                    actions.push(ViewAction::Spawned(id));
                }
            }
            "heal" | "healme" => {
                let all = args.iter().any(|a| a == "all");
                let list = if inv.command == "healme" {
                    cx.controlled.into_iter().collect()
                } else {
                    resolve_many(core, cx, args)
                };
                for id in list {
                    heal(cx, id, all);
                    let mut name = name_of(cx.sim, id);
                    if Some(id) == cx.controlled {
                        name = core.tr("console-character-you", &[("name", &name)]);
                    }
                    let key = if all {
                        "console-healed-all"
                    } else {
                        "console-healed"
                    };
                    core.say(key, &[("name", &name)], colors::YELLOW);
                }
            }
            "revive" => {
                if let Some(id) = resolve_one(core, cx, args) {
                    cx.sim.revive_character(id, true);
                    cx.sim.set_character_oxygen(id, 100.0);
                }
            }
            "kill" => {
                if let Some(id) = resolve_one(core, cx, args) {
                    cx.sim.kill_character(id);
                }
            }
            "killall" => {
                for t in targets(cx.sim) {
                    if cx.sim.kill_character(t.id) {
                        core.say("console-killed", &[("name", &t.name)], colors::WHITE);
                    }
                }
            }
            "disablecrewai" | "enablecrewai" => {
                let on = inv.command == "enablecrewai";
                cx.sim.set_crew_ai_enabled(on);
                self.toggles.crew_ai = on;
                let (key, color) = if on {
                    ("console-crewai-enabled", colors::LIME_GREEN)
                } else {
                    ("console-crewai-disabled", colors::RED)
                };
                core.say(key, &[], color);
            }
            "disableenemyai" | "enableenemyai" => {
                let on = inv.command == "enableenemyai";
                cx.sim.set_enemy_ai_enabled(on);
                self.toggles.enemy_ai = on;
                let (key, color) = if on {
                    ("console-enemyai-enabled", colors::LIME_GREEN)
                } else {
                    ("console-enemyai-disabled", colors::RED)
                };
                core.say(key, &[], color);
            }
            "monstersignoreplayer"
            | "monstersignoresub"
            | "monstersrestoretargets"
            | "monstertargetingrestrictions" => {
                // debug-console.md §10.12.6: one toggle for all four.
                use abyssal_sim::sim::ai::enemy::restrictions as r;
                let current = cx.sim.monster_restrictions();
                let argument = match inv.command {
                    "monstersignoreplayer" => r::PLAYER_CHARACTERS,
                    "monstersignoresub" => r::PLAYER_SUBMARINES,
                    "monstersrestoretargets" => 0,
                    _ => match args.first() {
                        None => current,
                        Some(token) => match r::parse(token) {
                            Some(v) => v,
                            None => {
                                core.say(
                                    "console-monster-restrictions-bad",
                                    &[("value", token)],
                                    colors::RED,
                                );
                                return actions;
                            }
                        },
                    },
                };
                let set = r::toggle(current, argument);
                cx.sim.set_monster_restrictions(set);
                core.say(
                    "console-monster-restrictions",
                    &[("set", &r::format(set))],
                    colors::YELLOW,
                );
            }
            "killmonsters" => {
                for t in targets(cx.sim).into_iter().filter(|t| !t.human && t.alive) {
                    cx.sim.kill_character(t.id);
                }
                // Ballast flora is killed too (`ballast-flora.md` §13.3).
                cx.sim.kill_ballast_flora();
            }
            "ballastflora" => ballast_flora(core, cx, args),
            "growthdelay" | "growfaster" | "setplanthealthvisible" => {
                garden(core, cx, inv.command, args);
            }
            "settainted" => set_tainted(core, cx, args),
            "godmode" => {
                let ids = resolve_many(core, cx, args);
                let remove = parse_flag(args.get(1)) == Some(true);
                let new = ids
                    .first()
                    .and_then(|id| cx.sim.character_health(*id))
                    .is_some_and(|h| !h.god_mode);
                for id in ids {
                    if remove {
                        heal(cx, id, true);
                    }
                    if let Some(h) = cx.sim.character_health_mut(id) {
                        h.god_mode = new;
                    }
                    let name = name_of(cx.sim, id);
                    if new {
                        core.say("console-godmode-on", &[("name", &name)], colors::LIME_GREEN);
                    } else {
                        core.say("console-godmode-off", &[("name", &name)], colors::GRAY);
                    }
                }
            }
            "giveaffliction" => self.give_affliction(cx, args),
            "givetalent" => self.give_talent(cx, args),
            "unlocktalents" => self.unlock_talents(cx, args),
            "giveexperience" => give_experience(core, cx, args),
            "togglecampaignteleport" => actions.push(ViewAction::CampaignTeleport),
            "ragdoll" => {
                if let Some(id) = resolve_one(core, cx, args)
                    && !self.ragdolled.remove(&id)
                {
                    self.ragdolled.insert(id);
                }
            }
            "freeze" => {
                if let Some(id) = cx.controlled {
                    let frozen = !self.frozen.remove(&id);
                    if frozen {
                        self.frozen.insert(id);
                    }
                    cx.sim.set_character_frozen(id, frozen);
                }
            }
            "teleport" => teleport(core, cx, args),
            "control" => match resolve_one(core, cx, args) {
                Some(id) => actions.push(ViewAction::Control(Some(id))),
                None if args.is_empty() => {
                    core.say("console-no-matching-character", &[], colors::RED);
                }
                None => {}
            },
            "freecam" => actions.push(ViewAction::FreeCam),
            "loslightingfreecam" => {
                self.toggles.los = !self.toggles.los;
                actions.push(ViewAction::Lighting(None));
                actions.push(ViewAction::Control(None));
            }
            "fixitems" => {
                let world = cx.sim.world_mut();
                let mut q = world.query::<(&GameId, &ItemCondition)>();
                let items: Vec<(EntityId, f32)> =
                    q.iter(world).map(|(g, c)| (g.0, c.max)).collect();
                for (id, max) in items {
                    // The condition of a gene is its quality.
                    if cx.sim.gene(id).is_none() {
                        cx.sim.set_item_condition(id, max);
                    }
                }
            }
            "fixhulls" => actions.push(ViewAction::FixWalls),
            // Decals only: hull background sections are not modelled yet
            // (`decals.md` §8.2, §12).
            "cleanhulls" => cx.sim.clean_all_hulls(),
            "power" => {
                cx.sim.power_up_reactors();
            }
            "oxygen" => {
                let world = cx.sim.world_mut();
                let mut q = world.query::<&mut HullState>();
                for mut h in q.iter_mut(world) {
                    let full = h.volume();
                    h.set_oxygen(full);
                }
            }
            "water" => {
                self.toggles.edit_water = !self.toggles.edit_water;
                let on = self.toggles.edit_water;
                core.toggled("console-feature-editwater", on, colors::WHITE);
            }
            "fire" => {
                self.toggles.edit_fire = !self.toggles.edit_fire;
                let on = self.toggles.edit_fire;
                core.toggled("console-feature-editfire", on, colors::WHITE);
            }
            "explosion" => actions.push(ViewAction::Explosion(explosion_xml(args))),
            "godmode_mainsub" => {
                self.toggles.god_mainsub = !self.toggles.god_mainsub;
                cx.sim.set_god_mode(0, self.toggles.god_mainsub);
                let on = self.toggles.god_mainsub;
                core.toggled("console-feature-godmode-mainsub", on, colors::WHITE);
            }
            "listlocations" => {
                core.print("***************", colors::CYAN);
                for l in ["cursor", "mainsub"] {
                    core.print(l, colors::CYAN);
                }
                core.print("***************", colors::CYAN);
            }
            "lighting" => actions.push(ViewAction::Lighting(parse_flag(args.first()))),
            "los" => {
                self.toggles.los = parse_flag(args.first()).unwrap_or(!self.toggles.los);
                let on = self.toggles.los;
                core.toggled("console-feature-los", on, colors::YELLOW);
            }
            "debugdraw"
            | "debugdrawlos"
            | "debugwiring"
            | "interactdebugdraw"
            | "hudlayoutdebugdraw"
            | "debugdrawlocalization"
            | "devmode" => {
                let t = &mut self.toggles;
                let (flag, feature) = match inv.command {
                    "debugdraw" => (&mut t.debug_draw, "console-feature-debugdraw"),
                    "debugdrawlos" => (&mut t.debug_draw_los, "console-feature-debugdrawlos"),
                    "debugwiring" => (&mut t.debug_wiring, "console-feature-debugwiring"),
                    "interactdebugdraw" => (&mut t.interact, "console-feature-interactdebugdraw"),
                    "hudlayoutdebugdraw" => {
                        (&mut t.hud_layout, "console-feature-hudlayoutdebugdraw")
                    }
                    "debugdrawlocalization" => {
                        (&mut t.localization, "console-feature-debugdrawlocalization")
                    }
                    _ => (&mut t.dev_mode, "console-feature-devmode"),
                };
                *flag = parse_flag(args.first()).unwrap_or(!*flag);
                let on = *flag;
                core.toggled(feature, on, colors::YELLOW);
                if inv.command == "devmode" {
                    // Dev mode turns lighting and line of sight off.
                    self.toggles.los = !on;
                    actions.push(ViewAction::Lighting(Some(!on)));
                } else if inv.command != "debugdraw" {
                    core.say("console-no-debug-overlay", &[], colors::LIGHT_GRAY);
                }
            }
            "togglehud" => {
                self.hud_hidden = !self.hud_hidden;
                let shown = !self.hud_hidden;
                core.toggled("console-feature-hud", shown, colors::YELLOW);
            }
            "objective" => match (args.first().map(String::as_str), args.get(1)) {
                (Some(op @ ("add" | "complete" | "fail" | "remove")), Some(id)) => {
                    let line = match (op, args.get(2)) {
                        ("add", Some(parent)) => format!("add:{id}/{parent}"),
                        _ => format!("{op}:{id}"),
                    };
                    actions.push(ViewAction::Objective(line));
                }
                _ => core.fail("console-objective-usage", &[]),
            },
            "mainmenu" => core.say("console-no-main-menu", &[], colors::RED),
            "abyssal.aberration" => actions.push(ViewAction::Aberration),
            "abyssal.loseye" => actions.push(ViewAction::LosEye),
            "abyssal.door" => actions.push(ViewAction::Door),
            "abyssal.doors" => actions.push(ViewAction::AllDoors),
            "abyssal.breakwalls" => actions.push(ViewAction::BreakWalls),
            "abyssal.fire" => actions.push(ViewAction::Fire),
            "abyssal.decal" => {
                let id = args.first().map_or("blood", String::as_str);
                let scale = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1.0);
                let timer = args.get(2).and_then(|a| a.parse().ok());
                cx.sim.add_decal_at(id, cx.cursor, scale, timer);
            }
            "abyssal.explosion" => actions.push(ViewAction::Explosion(
                super::weapons::DEBUG_EXPLOSION.to_owned(),
            )),
            "abyssal.cycle" => actions.push(ViewAction::Cycle),
            "abyssal.kit" => match args.first() {
                Some(k) => actions.push(ViewAction::Kit(k.to_uppercase())),
                None => core.fail("console-kit-missing", &[]),
            },
            "abyssal.lowoxygen" => actions.push(ViewAction::HealthKey("F5".into())),
            "abyssal.nextaffliction" => actions.push(ViewAction::HealthKey("F6".into())),
            c => not_available(core, c),
        }
        actions
    }

    fn give_affliction(&mut self, cx: &mut Ctx<'_>, args: &[String]) {
        let core = &mut self.window.core;
        match args.len() {
            0 => return,
            1 => {
                core.fail("console-affliction-no-strength", &[]);
                return;
            }
            _ => {}
        }
        let Some(identifier) = self
            .affliction_names
            .iter()
            .find(|(i, _)| i.eq_ignore_ascii_case(&args[0]))
            .or_else(|| {
                self.affliction_names
                    .iter()
                    .find(|(_, n)| n.eq_ignore_ascii_case(&args[0]))
            })
            .map(|(i, _)| i.clone())
        else {
            core.fail("console-affliction-unknown", &[("name", &args[0])]);
            return;
        };
        let Ok(strength) = args[1].parse::<f32>() else {
            core.fail("console-affliction-bad-strength", &[("value", &args[1])]);
            return;
        };
        let target = if args.len() == 2 {
            cx.controlled
        } else {
            resolve_one(core, cx, &args[2..])
        };
        if let Some(id) = target {
            cx.sim
                .apply_affliction(id, &identifier, strength, None, true);
        }
    }

    /// `givetalent` (`talents/06-ui.md` §7).
    fn give_talent(&mut self, cx: &mut Ctx<'_>, args: &[String]) {
        let core = &mut self.window.core;
        let Some(wanted) = args.first() else { return };
        let Some((id, name)) = self
            .talent_names
            .iter()
            .find(|(i, n)| i.eq_ignore_ascii_case(wanted) || same_name(n, wanted))
        else {
            core.fail("console-talent-unknown", &[("name", wanted)]);
            return;
        };
        if let Some(c) = resolve_one(core, cx, &args[1..]) {
            cx.sim.give_talent(c, id);
            let who = name_of(cx.sim, c);
            let words = [("name", who.as_str()), ("talent", name.as_str())];
            core.say("console-talent-given", &words, colors::YELLOW);
        }
    }

    /// `unlocktalents`: every talent of a job, or of all.
    fn unlock_talents(&mut self, cx: &mut Ctx<'_>, args: &[String]) {
        let core = &mut self.window.core;
        let crew = cx.sim.crew_content();
        let trees = match args.first().filter(|a| !a.eq_ignore_ascii_case("all")) {
            None => crew.talents.trees.clone(),
            Some(wanted) => {
                let is = |j: &&(String, String)| same_name(&j.1, wanted);
                let job = self.job_names.iter().find(is).map(|(id, _)| id.clone());
                let job = job.or_else(|| {
                    let by_id = crew.jobs.get(wanted)?;
                    Some(by_id.identifier.clone())
                });
                let Some(job) = job else {
                    core.fail("console-talent-job-unknown", &[("name", wanted)]);
                    return;
                };
                let Some(tree) = crew.talents.tree(&job) else {
                    core.fail("console-talent-no-tree", &[("name", wanted)]);
                    return;
                };
                vec![Arc::clone(tree)]
            }
        };
        let Some(c) = resolve_one(core, cx, args.get(1..).unwrap_or_default()) else {
            return;
        };
        let who = name_of(cx.sim, c);
        let stages = trees
            .iter()
            .flat_map(|t| &t.subtrees)
            .flat_map(|s| &s.stages);
        for id in stages.flat_map(|s| &s.talents) {
            cx.sim.give_talent(c, id);
            let name = self
                .talent_names
                .iter()
                .find(|(i, _)| i.eq_ignore_ascii_case(id))
                .map_or(id.as_str(), |(_, n)| n);
            let words = [("name", who.as_str()), ("talent", name)];
            core.say("console-talent-given", &words, colors::YELLOW);
        }
    }
}

/// Display names compared in any case.
fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `giveexperience` (`talents/06-ui.md` §7).
fn give_experience(core: &mut ConsoleCore, cx: &mut Ctx<'_>, args: &[String]) {
    let Some(value) = args.first() else {
        core.say("console-experience-missing", &[], colors::RED);
        return;
    };
    let Some(c) = resolve_one(core, cx, &args[1..]) else {
        return;
    };
    if cx.sim.character_info(c).is_none() {
        core.say("console-experience-no-info", &[], colors::RED);
        return;
    }
    let Ok(amount) = value.replace(',', "").parse::<i32>() else {
        core.say("console-experience-bad", &[("value", value)], colors::RED);
        return;
    };
    cx.sim.give_experience(c, amount);
    let (who, amount) = (name_of(cx.sim, c), amount.to_string());
    let words = [("name", who.as_str()), ("amount", amount.as_str())];
    core.say("console-experience-given", &words, colors::YELLOW);
}

impl ArgLists<'_> {
    /// Completion lists by command (§4.3).
    pub fn get(&self, sim: &Simulation, command: &str) -> Option<Vec<Vec<String>>> {
        let names: Vec<String> = targets(sim).into_iter().map(|t| t.name).collect();
        let items: Vec<String> = self
            .items
            .iter()
            .flat_map(|i| [i.name.clone(), i.identifier.clone()])
            .collect();
        let places = || {
            let mut p = vec![
                "cursor".to_owned(),
                "inventory".to_owned(),
                "cargo".to_owned(),
            ];
            p.extend(names.iter().cloned());
            p
        };
        Some(match command {
            "spawnitem" => vec![items, places()],
            "give" => vec![items],
            "spawn" => vec![
                vec!["human".to_owned(), "crawler".to_owned()],
                ["near", "inside", "outside", "cursor"]
                    .map(String::from)
                    .to_vec(),
            ],
            "heal" | "godmode" | "teleport" => {
                let mut n = vec!["/me".to_owned(), "/crew".to_owned()];
                n.extend(names.iter().cloned());
                vec![
                    n,
                    vec!["all".to_owned(), "cursor".to_owned(), "mainsub".to_owned()],
                ]
            }
            "kill" | "revive" | "control" | "ragdoll" | "despawnnow" => vec![names],
            "giveaffliction" => vec![
                self.afflictions.iter().map(|(i, _)| i.clone()).collect(),
                vec![],
                names,
            ],
            "givetalent" => {
                vec![self.talents.iter().map(|(_, n)| n.clone()).collect(), names]
            }
            "unlocktalents" => {
                let mut jobs = vec!["all".to_owned()];
                jobs.extend(self.jobs.iter().map(|(_, n)| n.clone()));
                vec![jobs, names]
            }
            "giveexperience" => vec![vec![], names],
            "objective" => vec![
                ["add", "complete", "fail", "remove"]
                    .map(String::from)
                    .to_vec(),
            ],
            "abyssal.kit" => vec![
                ["k", "m", "y", "u", "f9", "f10", "f11"]
                    .map(String::from)
                    .to_vec(),
            ],
            "help" => vec![self.commands.to_vec()],
            "los"
            | "lighting"
            | "debugdraw"
            | "debugdrawlos"
            | "debugwiring"
            | "devmode"
            | "debugdrawlocalization" => vec![vec!["true".to_owned(), "false".to_owned()]],
            _ => return None,
        })
    }
}

/// Every character with its name.
fn targets(sim: &Simulation) -> Vec<Target> {
    snapshot(sim.world())
        .into_iter()
        .map(|c| Target {
            id: c.id,
            name: sim
                .character_info(c.id)
                .map_or_else(|| c.species.clone(), |i| i.name.clone()),
            alive: c.alive,
            human: c.species.eq_ignore_ascii_case("human"),
        })
        .collect()
}

fn name_of(sim: &Simulation, id: EntityId) -> String {
    targets(sim)
        .into_iter()
        .find(|t| t.id == id)
        .map_or_else(|| id.0.to_string(), |t| t.name)
}

/// §4.8 for commands taking one character (default: the controlled one).
fn resolve_one(core: &mut ConsoleCore, cx: &Ctx<'_>, args: &[String]) -> Option<EntityId> {
    if args.is_empty() {
        return cx.controlled;
    }
    match find_target(args, &targets(cx.sim), cx.controlled) {
        Targeted::Found(id, n) => {
            if n > 1 {
                let max = (n - 1).to_string();
                core.say(
                    "console-several-characters",
                    &[("max", &max)],
                    colors::LIGHT_GRAY,
                );
            }
            Some(id)
        }
        Targeted::None => {
            core.say("console-no-matching-character", &[], colors::RED);
            None
        }
        Targeted::BadIndex(_, n) => {
            let max = n.saturating_sub(1).to_string();
            core.fail("console-character-index-range", &[("max", &max)]);
            None
        }
    }
}

/// Like [`resolve_one`], with `/crew` = every crew member.
fn resolve_many(core: &mut ConsoleCore, cx: &Ctx<'_>, args: &[String]) -> Vec<EntityId> {
    match args.first().map(String::as_str) {
        Some("/crew") => cx.sim.crew_members(),
        None | Some("all") => cx.controlled.into_iter().collect(),
        _ => resolve_one(core, cx, args).into_iter().collect(),
    }
}

/// `heal` (§10.12.3).
fn heal(cx: &mut Ctx<'_>, id: EntityId, all: bool) {
    if all {
        let alive = cx.sim.character_health(id).is_some_and(|h| !h.dead);
        if alive {
            cx.sim.revive_character(id, true);
        }
    } else {
        let kinds = ["damage", "bleeding", "burn", "bloodloss", "stun"];
        let ids: Vec<String> = cx
            .content
            .characters
            .afflictions
            .prefabs
            .iter()
            .filter(|p| {
                kinds
                    .iter()
                    .any(|k| p.affliction_type.eq_ignore_ascii_case(k))
            })
            .map(|p| p.identifier.clone())
            .collect();
        for i in ids {
            cx.sim.reduce_affliction(id, Some(&i), 1.0e6);
        }
    }
    cx.sim.set_character_oxygen(id, 100.0);
}

/// `spawnitem` (§10.12.1).
fn spawn_item(core: &mut ConsoleCore, cx: &mut Ctx<'_>, items: &[ItemEntry], args: &[String]) {
    let all = targets(cx.sim);
    let is_character = |n: &str| all.iter().any(|t| t.name.eq_ignore_ascii_case(n));
    let Some(a) = parse_spawnitem(args, &is_character) else {
        return;
    };
    let Some(item) = find_item(items, &a.item) else {
        let mut text = core.tr("console-item-not-found", &[("item", &a.item)]);
        if let Some(s) = items
            .iter()
            .find(|i| i.name.to_lowercase().starts_with(&a.item.to_lowercase()))
        {
            text.push(' ');
            text.push_str(&core.tr("console-item-did-you-mean", &[("name", &s.name)]));
            if s.name.contains(' ') {
                text.push(' ');
                text.push_str(&core.tr("console-item-quote-hint", &[("name", &s.name)]));
            }
        }
        core.error(&text);
        return;
    };
    if a.amount <= 0 {
        return;
    }
    let inventory_of = match &a.place {
        Some(ItemPlace::Inventory) => cx.controlled,
        Some(ItemPlace::Character(name)) => {
            match find_target(std::slice::from_ref(name), &all, cx.controlled) {
                Targeted::Found(id, _) => Some(id),
                _ => None,
            }
        }
        _ => None,
    };
    let max = cx
        .content
        .prefabs
        .items
        .iter()
        .find(|p| p.identifier == item.identifier)
        .map_or(100.0, |p| p.max_condition);
    let condition = max * a.condition.clamp(0.0, 100.0) / 100.0;
    for _ in 0..a.amount {
        let spawned = match (&a.place, inventory_of) {
            (_, Some(c)) => cx.sim.spawn_item_in_inventory(c, &item.identifier),
            (Some(ItemPlace::Cursor), None) => {
                cx.sim.spawn_item_at(&item.identifier, cx.cursor, Some(0))
            }
            // No spawn points yet: the main sub's centre stands in for
            // the random human / cargo spawn point.
            _ => cx.sim.spawn_item_at(&item.identifier, cx.main_sub, Some(0)),
        };
        match spawned {
            Some(id) => {
                cx.sim.set_item_condition(id, condition);
            }
            None => {
                core.fail("console-item-spawn-failed", &[("args", &args.join(" "))]);
                return;
            }
        }
    }
}

/// `spawn` (§10.12.2): `human` or a species; placement `cursor`, others
/// fall back to the cursor until spawn points exist.
fn spawn(core: &mut ConsoleCore, cx: &mut Ctx<'_>, args: &[String]) -> Option<EntityId> {
    let what = args.first()?;
    let at = cx.cursor;
    let is_job = cx
        .content
        .crew
        .jobs
        .jobs
        .iter()
        .any(|j| j.identifier.eq_ignore_ascii_case(what));
    let result = if what.eq_ignore_ascii_case("human") || is_job {
        cx.sim.spawn_crew_human(&cx.content.characters, at)
    } else {
        cx.sim.spawn_character(&cx.content.characters, what, at)
    };
    match result {
        Ok(id) => {
            if args
                .get(1)
                .is_some_and(|p| !p.eq_ignore_ascii_case("cursor"))
            {
                core.say("console-spawn-at-cursor", &[], colors::LIGHT_GRAY);
            }
            Some(id)
        }
        Err(e) => {
            core.fail(
                "console-spawn-failed",
                &[("name", what), ("error", &e.to_string())],
            );
            None
        }
    }
}

/// `teleport` (§10.12.5).
fn teleport(core: &mut ConsoleCore, cx: &mut Ctx<'_>, args: &[String]) {
    let is_location =
        |a: &str| a.eq_ignore_ascii_case("cursor") || a.eq_ignore_ascii_case("mainsub");
    let (who, location): (Vec<EntityId>, Option<&str>) = if args.len() == 1 && is_location(&args[0])
    {
        (cx.controlled.into_iter().collect(), Some(args[0].as_str()))
    } else {
        let who = if args.is_empty() {
            cx.controlled.into_iter().collect()
        } else {
            resolve_many(core, cx, args)
        };
        let last = (args.len() >= 2)
            .then(|| args[args.len() - 1].as_str())
            .filter(|a| {
                a.parse::<i64>().is_err()
                    && !targets(cx.sim)
                        .iter()
                        .any(|t| t.name.eq_ignore_ascii_case(a))
            });
        (who, last)
    };
    let to = match location.map(str::to_lowercase).as_deref() {
        None | Some("cursor") => cx.cursor,
        Some("mainsub") => cx.main_sub,
        Some(other) => {
            core.fail("console-teleport-unknown-location", &[("location", other)]);
            return;
        }
    };
    if who.is_empty() {
        core.say("console-teleport-no-character", &[], colors::YELLOW);
        return;
    }
    for id in who {
        cx.sim.teleport_character(id, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn spawnitem_arguments() {
        let none = |_: &str| false;
        let a = parse_spawnitem(&s(&["revolver", "inventory"]), &none).unwrap();
        assert_eq!(a.place, Some(ItemPlace::Inventory));
        assert_eq!((a.amount, a.condition, a.quality), (1, 100.0, "normal"));
        let a = parse_spawnitem(&s(&["revolver", "cursor", "500", "x", "GOOD"]), &none).unwrap();
        assert_eq!((a.amount, a.condition, a.quality), (100, 100.0, "good"));
        // Keywords are case-sensitive.
        let a = parse_spawnitem(&s(&["revolver", "Inventory", "5"]), &none).unwrap();
        assert_eq!((a.place, a.amount), (None, 1));
        // `random` is no keyword: one item, numbers ignored (§14).
        let a = parse_spawnitem(&s(&["revolver", "random", "5"]), &none).unwrap();
        assert_eq!((a.place, a.amount), (None, 1));
        let a = parse_spawnitem(&s(&["revolver", "x", "0"]), &|n| n == "x").unwrap();
        assert_eq!(a.place, Some(ItemPlace::Character("x".into())));
        assert_eq!(a.amount, 0);
        assert!(parse_spawnitem(&[], &none).is_none());
    }

    #[test]
    fn character_targeting_order_and_index() {
        let chars = vec![
            Target {
                id: EntityId(1),
                name: "Bob".into(),
                alive: false,
                human: true,
            },
            Target {
                id: EntityId(2),
                name: "bob".into(),
                alive: true,
                human: false,
            },
            Target {
                id: EntityId(3),
                name: "Bob".into(),
                alive: true,
                human: true,
            },
        ];
        assert_eq!(
            find_target(&s(&["BOB"]), &chars, None),
            Targeted::Found(EntityId(3), 3)
        );
        assert_eq!(
            find_target(&s(&["bob", "2"]), &chars, None),
            Targeted::Found(EntityId(1), 1)
        );
        assert_eq!(
            find_target(&s(&["bob", "5"]), &chars, None),
            Targeted::BadIndex(5, 3)
        );
        assert_eq!(
            find_target(&s(&["/me"]), &chars, Some(EntityId(9))),
            Targeted::Found(EntityId(9), 1)
        );
        assert_eq!(find_target(&s(&["nobody"]), &chars, None), Targeted::None);
    }

    #[test]
    fn items_by_name_then_identifier_and_explosion_defaults() {
        let items = vec![
            ItemEntry {
                name: "Revolver".into(),
                identifier: "revolver".into(),
                aliases: vec![],
                tags: vec![],
                modded: false,
            },
            ItemEntry {
                name: "Harpoon Gun".into(),
                identifier: "harpoongun".into(),
                aliases: vec!["harpoon launcher".into()],
                tags: vec![],
                modded: false,
            },
        ];
        assert_eq!(
            find_item(&items, "REVOLVER").unwrap().identifier,
            "revolver"
        );
        assert_eq!(find_item(&items, "harpoongun").unwrap().name, "Harpoon Gun");
        assert_eq!(
            find_item(&items, "Harpoon Launcher").unwrap().name,
            "Harpoon Gun"
        );
        assert!(find_item(&items, "harpoon").is_none());
        let x = explosion_xml(&s(&["300", "nope"]));
        assert!(x.contains(r#"range="300""#) && x.contains(r#"force="0""#));
        assert!(x.contains(r#"structuredamage="20""#));
        assert!(x.contains(r#"identifier="internaldamage" strength="50""#));
        assert!(x.contains(r#"dividebylimbcount="false""#) && !x.contains("explosiondamage"));
        // Damage 0 (or unparsable): no affliction (§10.4).
        assert!(!explosion_xml(&s(&["300", "1", "x"])).contains("Affliction"));
    }

    #[test]
    fn dev_keys_map_to_console_lines() {
        assert_eq!(dev_key_command("L", true), Some("lights"));
        assert_eq!(dev_key_command("C", true), None);
        assert_eq!(dev_key_command("C", false), Some("abyssal.aberration"));
        assert_eq!(dev_key_command("Y", false), None);
        assert_eq!(dev_key_command("F9", true), Some("abyssal.kit f9"));
        assert_eq!(dev_key_command("X", false), Some("abyssal.explosion"));
        // Free camera: X is the debug explosion only, not
        // SelectPreviousCharacter; while controlling it stays the crew key.
        assert!(dev_key_consumed(true, "X", false));
        assert!(!dev_key_consumed(true, "X", true));
        assert!(
            !dev_key_consumed(false, "X", false),
            "no --dev: original rules"
        );
        assert!(!dev_key_consumed(true, "Z", false), "Z is no debug key");
    }
}
