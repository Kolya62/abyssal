// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The debug console on the client thread: building it from the content
//! and settings, the `tracing` feed, the local clock, the FPS and frame
//! time overlay, and the commands the main menu can run.
//! Rules: docs/specs/debug-console.md §3, §6, §7, §10, §13.

use abyssal_core::collections::HashMap;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use abyssal_config::Settings;
use abyssal_core::logging::ConsoleLog;
use abyssal_font::{FontDef, ResolvedFont};
use abyssal_l10n::TextStore;
use abyssal_l10n::fluent::Localizer;
use abyssal_ui::console::window::{ConsoleWindow, WindowTexts};
use abyssal_ui::console::{
    ConsoleConfig, ConsoleCore, Invocation, MOD_COMMAND, Memory, SERVER_LINE, Stamp, colors,
};
use abyssal_ui::{UiDrawList, UiResources};

use super::Content;

/// Abyssal's data folder (console logs, `dumptofile`), never the install
/// (`debug-console.md` §13).
pub fn data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("abyssal"))
}

/// The local date and time.
pub fn local_stamp() -> Stamp {
    let now = jiff::Zoned::now();
    Stamp {
        year: i32::from(now.year()),
        month: u8::try_from(now.month()).unwrap_or(1),
        day: u8::try_from(now.day()).unwrap_or(1),
        hour: u8::try_from(now.hour()).unwrap_or(0),
        minute: u8::try_from(now.minute()).unwrap_or(0),
        second: u8::try_from(now.second()).unwrap_or(0),
    }
}

/// The version line of `gameversion`: the `menu-version` message
/// (`debug-console.md` §11.1).
pub fn version_text(own: &Localizer) -> String {
    let v = abyssal_core::TARGET_GAME_VERSION.to_string();
    own.tr_args(
        "menu-version",
        &[("version", abyssal_core::ENGINE_VERSION), ("game", &v)],
    )
}

/// What the console's switches stay at from round to round.
#[derive(Debug, Default)]
pub struct Kept {
    core: Option<Memory>,
    fps: bool,
    perf: bool,
    /// The switches of the game screen.
    pub view: crate::view::console::KeptSwitches,
}

/// The console's feed of log lines, and what it remembers between screens.
#[derive(Debug, Default)]
pub struct ConsoleFeed {
    /// The `tracing` feed.
    pub log: Option<ConsoleLog>,
    /// What the last console left.
    pub kept: RefCell<Kept>,
}

impl ConsoleFeed {
    /// A console is about to go: the next one goes on with this.
    pub fn keep(&self, core: &ConsoleCore, overlay: &Overlay) {
        let mut kept = self.kept.borrow_mut();
        kept.core = Some(core.memory());
        (kept.fps, kept.perf) = (overlay.fps, overlay.perf);
    }

    /// Switches the readouts on that were on.
    pub fn recall_overlay(&self, overlay: &mut Overlay) {
        let kept = self.kept.borrow();
        (overlay.fps, overlay.perf) = (kept.fps, kept.perf);
    }
}

/// Builds the console for a screen. `cheat_context` = the sub editor's
/// test mode, where cheats need no `enablecheats` (§13). Messages already
/// logged (content loading) are added inside an error catcher, so they do
/// not leave the console open (§6.6).
pub fn build(
    content: &Content,
    settings: &Settings,
    language: &str,
    size: (u32, u32),
    cheat_context: bool,
    feed: &ConsoleFeed,
) -> anyhow::Result<ConsoleWindow> {
    let d = &settings.diagnostics;
    let own = Localizer::new(settings.language.as_deref());
    let config = ConsoleConfig {
        save_logs: d.save_debug_console_logs,
        verbose: d.verbose_logging,
        data_dir: data_dir(),
        bindings: d
            .debug_console_mapping
            .iter()
            .map(|b| (b.key.clone(), b.command.clone()))
            .collect(),
        version_text: version_text(&own),
        cheat_context,
    };
    let mut core = ConsoleCore::new(config, Box::new(local_stamp));
    // Abyssal's own console lines (`console-*`, §11.1).
    core.set_translator(Box::new(move |key, args| own.tr_args(key, args)));
    core.action_keys = settings
        .controls
        .keymapping
        .iter()
        .map(|(action, key)| (action.clone(), key.clone()))
        .collect();
    if let Some(memory) = feed.kept.borrow_mut().core.take() {
        core.recall(memory);
    }
    let texts = content.texts.store(language);
    let get = |key: &str| {
        texts
            .get(key)
            .map(abyssal_l10n::unescape)
            .unwrap_or_default()
    };
    let window_texts = WindowTexts {
        title: get("DebugConsoleHelpText"),
        copy: get("editor.copytoclipboard"),
    };
    let g = &settings.graphics;
    let resources = UiResources {
        styles: Arc::clone(&content.styles),
        fonts: Arc::clone(&content.fonts),
        install_root: Arc::from(content.install_root.as_path()),
        language: language.to_owned(),
        hud_scale: g.hud_scale,
        inventory_scale: g.inventory_scale,
        text_scale: g.text_scale,
    };
    let mut console = ConsoleWindow::new(core, resources, size, window_texts)?;
    if let Some(log) = &feed.log {
        log.verbose.store(console.core.verbose(), Ordering::Relaxed);
        console.core.begin_catch();
        drain(&mut console, Some(log));
        let caught = console.core.end_catch();
        if !caught.is_empty() {
            tracing::debug!("{} errors while loading content", caught.len());
        }
    }
    Ok(console)
}

/// Moves `tracing` records into the console and keeps the layer's
/// verbose flag in step with `verboselogging`.
pub fn drain(console: &mut ConsoleWindow, log: Option<&ConsoleLog>) {
    let Some(log) = log else { return };
    log.verbose.store(console.core.verbose(), Ordering::Relaxed);
    for record in log.records.try_iter().take(1000) {
        console.core.from_tracing(record.level, &record.text);
    }
}

/// `savebinds` after the question (§9): stores the bindings in the
/// settings file.
pub fn save_binds(core: &mut ConsoleCore, settings: &mut Settings, path: &Path, answer: &str) {
    if !answer.trim().eq_ignore_ascii_case("y") {
        core.say("console-savebinds-aborted", &[], colors::RED);
        return;
    }
    let mapping: Vec<abyssal_config::ConsoleBinding> = core
        .bindings
        .entries()
        .iter()
        .map(|(key, command)| abyssal_config::ConsoleBinding {
            key: key.clone(),
            command: command.clone(),
        })
        .collect();
    settings.diagnostics.debug_console_mapping = mapping.clone();
    // Only the bindings change in the file; other values written since
    // the screen started stay.
    let mut stored = Settings::load(path).settings;
    stored.diagnostics.debug_console_mapping = mapping;
    match stored.save(path) {
        Ok(()) => core.say("console-savebinds-done", &[], colors::GREEN),
        Err(e) => core.fail("console-savebinds-failed", &[("error", &e.to_string())]),
    }
}

/// The reply of a command whose system does not exist in Abyssal yet.
pub fn not_available(core: &mut ConsoleCore, command: &str) {
    core.say(
        "console-not-available",
        &[("command", command)],
        colors::RED,
    );
}

/// The reply of a command that needs a running round (main menu).
pub fn needs_round(core: &mut ConsoleCore, command: &str) {
    core.say("console-needs-round", &[("command", command)], colors::RED);
}

/// One item prefab as console commands see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemEntry {
    /// Display name (from the texts, else the prefab's name).
    pub name: String,
    /// Identifier.
    pub identifier: String,
    /// Aliases.
    pub aliases: Vec<String>,
    /// Tags.
    pub tags: Vec<String>,
    /// Overridden or added by a mod (listed in another colour).
    pub modded: bool,
}

/// Item names for `items`, completion and lookups, in prefab order.
pub fn item_list(content: &Content, texts: &TextStore) -> Vec<ItemEntry> {
    content
        .prefabs
        .items
        .iter()
        .map(|p| ItemEntry {
            name: texts
                .get(&format!("entityname.{}", p.identifier))
                .map(abyssal_l10n::unescape)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| p.name.clone()),
            identifier: p.identifier.clone(),
            aliases: p.aliases.clone(),
            tags: p.tags.clone(),
            modded: p.from_override,
        })
        .collect()
}

/// `items` (§10.2): `- Name (tags)` per prefab, cyan, between `***` lines.
pub fn list_items(core: &mut ConsoleCore, items: &[ItemEntry]) {
    core.print("***************", colors::CYAN);
    for item in items {
        let color = if item.modded {
            colors::PURPLE
        } else {
            colors::CYAN
        };
        let tags = item.tags.join(",");
        core.say(
            "console-prefab-entry",
            &[("name", &item.name), ("tags", &tags), ("links", "")],
            color,
        );
    }
    core.print("***************", colors::CYAN);
}

/// The simulation's fixed update rate (ticks per second).
const PHYSICS_RATE: u32 = 60;

/// The FPS counter and frame time statistics (`fpscounter`, `showperf`).
#[derive(Debug, Default)]
pub struct Overlay {
    /// FPS counter shown.
    pub fps: bool,
    /// Frame time statistics shown.
    pub perf: bool,
    /// Where the readouts go: the right edge and vertical centre of the
    /// in-game top-left buttons (crew list, command, tab menu), so they do
    /// not cover the chat button; `None` = the bottom left (menus).
    pub anchor: Option<[f32; 2]>,
    /// Simulation ticks run in the last second, once the round has run for
    /// more than a second (the original's "Physics" line under the FPS
    /// counter, red below the fixed 60 Hz); `None` outside a round.
    pub physics: Option<u32>,
    frames: VecDeque<f32>,
    font: Option<Arc<ResolvedFont>>,
    own: Option<Localizer>,
}

impl Overlay {
    /// An overlay drawing with the `SmallFont` slot.
    pub fn new(
        fonts: &HashMap<&'static str, FontDef>,
        language: &str,
        size: (u32, u32),
        settings: &Settings,
        root: &Path,
    ) -> Self {
        let font = fonts.get("SmallFont").map(|def| {
            Arc::new(ResolvedFont::resolve(
                def,
                language,
                size.0,
                size.1,
                settings.graphics.text_scale,
                root,
            ))
        });
        Self {
            font,
            own: Some(Localizer::new(settings.language.as_deref())),
            ..Self::default()
        }
    }

    /// Records a frame time (s).
    pub fn frame(&mut self, dt: f32) {
        self.frames.push_back(dt);
        while self.frames.len() > 120 {
            self.frames.pop_front();
        }
    }

    /// Handles `fpscounter` / `showperf`; false for other commands.
    pub fn command(&mut self, core: &mut ConsoleCore, command: &str) -> bool {
        let (flag, feature) = match command {
            "fpscounter" => (&mut self.fps, "console-feature-fpscounter"),
            "showperf" => (&mut self.perf, "console-feature-showperf"),
            _ => return false,
        };
        *flag = !*flag;
        core.toggled(feature, *flag, colors::YELLOW);
        true
    }

    /// Draws the enabled readouts at the bottom left.
    pub fn draw(&self, list: &mut UiDrawList) {
        let Some(font) = &self.font else { return };
        if !(self.fps || self.perf) || self.frames.is_empty() {
            return;
        }
        let n = self.frames.len() as f32;
        let avg = self.frames.iter().sum::<f32>() / n;
        let max = self.frames.iter().copied().fold(0.0, f32::max);
        let Some(own) = &self.own else { return };
        const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
        const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
        let mut lines: Vec<(String, [f32; 4])> = Vec::new();
        if self.fps {
            let fps = format!("{:.0}", 1.0 / avg.max(1e-6));
            lines.push((own.tr_args("console-overlay-fps", &[("fps", &fps)]), WHITE));
            if let Some(rate) = self.physics {
                // Red while the simulation runs below its fixed rate.
                let colour = if rate < PHYSICS_RATE { RED } else { WHITE };
                let text = own.tr_args("console-overlay-physics", &[("rate", &rate.to_string())]);
                lines.push((text, colour));
            }
        }
        if self.perf {
            let avg = format!("{:.2}", avg * 1000.0);
            let max = format!("{:.2}", max * 1000.0);
            lines.push((
                own.tr_args("console-overlay-frame", &[("avg", &avg), ("max", &max)]),
                WHITE,
            ));
        }
        let h = list.screen.1 as f32;
        let [x, mut y] = match self.anchor {
            Some([x, centre]) => [x + 10.0, centre - 10.0 * lines.len() as f32],
            None => [10.0, h - 20.0 * lines.len() as f32 - 10.0],
        };
        for (text, colour) in lines {
            list.text(Arc::clone(font), text, [x, y], colour);
            y += 20.0;
        }
    }
}

/// Runs a command in the main menu (no round): console meta commands and
/// listings; everything that needs the world says so.
pub fn run_menu(
    console: &mut ConsoleWindow,
    overlay: &mut Overlay,
    inv: &Invocation,
    items: &[ItemEntry],
    settings: &mut Settings,
    settings_path: &Path,
) {
    let core = &mut console.core;
    match inv.command {
        c if overlay.command(core, c) => {}
        "savebinds" => {
            let answer = inv.args.first().map_or("", String::as_str);
            save_binds(core, settings, settings_path, answer);
        }
        "items" => list_items(core, items),
        "copyitemnames" => {
            let names: Vec<String> = items.iter().map(|i| i.name.clone()).collect();
            // Nothing is printed on success (§11.1).
            if let Err(e) = arboard::Clipboard::new().and_then(|mut c| c.set_text(names.join("\n")))
            {
                core.fail("console-clipboard-failed", &[("error", &e.to_string())]);
            }
        }
        // Already in the main menu; and the server's lines are on their way.
        "mainmenu" | SERVER_LINE | MOD_COMMAND => {}
        "listtasks" | "listcoroutines" => {
            core.say("console-no-tasks", &[], colors::CYAN);
        }
        "objective"
        | "listlocations"
        | "findentityids"
        | "dumpids"
        | "spawnitem"
        | "give"
        | "spawn"
        | "heal"
        | "healme"
        | "revive"
        | "kill"
        | "killall"
        | "killmonsters"
        | "godmode"
        | "giveaffliction"
        | "givetalent"
        | "unlocktalents"
        | "giveexperience"
        | "togglecampaignteleport"
        | "teleport"
        | "control"
        | "fixitems"
        | "fixhulls"
        | "cleanhulls"
        | "power"
        | "oxygen"
        | "water"
        | "fire"
        | "explosion"
        | "freecam"
        | "los"
        | "lighting"
        | "loslightingfreecam"
        | "debugdraw"
        | "togglehud"
        | "ragdoll"
        | "freeze"
        | "godmode_mainsub"
        | "disablecrewai"
        | "enablecrewai"
        | "disableenemyai"
        | "enableenemyai"
        | "monstersignoreplayer"
        | "monstersignoresub"
        | "monstersrestoretargets"
        | "monstertargetingrestrictions" => needs_round(core, inv.command),
        c if c.starts_with("abyssal.") => needs_round(core, c),
        c => not_available(core, c),
    }
}
