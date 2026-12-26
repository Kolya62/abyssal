// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The debug console: message log, input history and completion, line
//! execution with the cheat gate, built-in commands, key bindings, the log
//! file and the window ([`window::ConsoleWindow`]).
//! Rules: docs/specs/debug-console.md.
//!
//! Commands that act on the game are not run here: [`ConsoleCore::execute`]
//! returns [`Invocation`]s that the screen owning the world applies, and
//! the screen prints the results back (§13 "Threading").

pub mod bindings;
pub mod commands;
pub mod complete;
pub mod history;
pub mod logfile;
pub mod message;
pub mod tokens;
pub mod window;

use abyssal_core::collections::HashSet;
use std::collections::VecDeque;
use std::path::PathBuf;

use crate::color::Color;

pub use bindings::Bindings;
pub use commands::CommandDef;
pub use message::{Kind, Message, Stamp, Translate, colors, key_text};

/// Messages kept in the message list (§6.5).
pub const MAX_MESSAGES: usize = 300;

/// The command of an [`Invocation`] whose argument is a line for the server.
pub const SERVER_LINE: &str = "server line";
/// The command of a script of a mod: its name and its arguments.
pub const MOD_COMMAND: &str = "mod command";

/// What the console and the screen do by themselves on a server too.
pub const OWN_COMMANDS: [&str; 9] = [
    "help",
    "dumptofile",
    "bindkey",
    "unbindkey",
    "savebinds",
    "gameversion",
    "verboselogging",
    "fpscounter",
    "showperf",
];

/// A command for the screen to run: the primary name and the arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// Primary command name.
    pub command: &'static str,
    /// Arguments after splitting (§4.4).
    pub args: Vec<String>,
}

/// A row for the window: a message, a help row or the question prompt
/// (§2.2–§2.3, §4.7).
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// A message row.
    Message(Message),
    /// A help row: primary name and help text.
    Help {
        /// Primary name.
        name: String,
        /// Help text.
        text: String,
    },
    /// The pending question (`   >>` + text, cyan).
    Prompt(String),
}

/// A pending follow-up question (§4.7).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Question {
    prompt: String,
    command: &'static str,
}

/// Collects error-flagged messages while content loads; restores the open
/// state at the end (§6.6).
#[derive(Debug, Clone)]
struct Catcher {
    was_open: bool,
    caught: Vec<Message>,
}

/// Where and how the console starts.
#[derive(Debug, Clone, Default)]
pub struct ConsoleConfig {
    /// `savedebugconsolelogs` (§7).
    pub save_logs: bool,
    /// `verboselogging` (§6.1, §7).
    pub verbose: bool,
    /// Folder of the log files and `dumptofile` (Abyssal's data folder).
    pub data_dir: Option<PathBuf>,
    /// `<debugconsolemapping>` entries.
    pub bindings: Vec<(String, String)>,
    /// Text printed by `gameversion`.
    pub version_text: String,
    /// Cheats are allowed without `enablecheats` (sub editor test mode
    /// and editors, §5.2 step 5).
    pub cheat_context: bool,
}

/// What the console remembers from one screen or round to the next
/// (`debug-console.md` §15.5).
#[derive(Debug, Clone, Default)]
pub struct Memory {
    messages: VecDeque<Message>,
    history: history::History,
    bindings: Bindings,
    cheats: bool,
    achievements_off: bool,
    verbose: bool,
    errors_once: HashSet<String>,
}

/// The console's state without the window.
pub struct ConsoleCore {
    commands: Vec<CommandDef>,
    open: bool,
    messages: VecDeque<Message>,
    rows: Vec<Row>,
    /// Input history (§4.2).
    pub history: history::History,
    /// Tab completion state (§4.3).
    pub completion: complete::Completion,
    question: Option<Question>,
    cheats: bool,
    achievements_off: bool,
    cheat_context: bool,
    verbose: bool,
    save_logs: bool,
    log: logfile::LogFile,
    data_dir: Option<PathBuf>,
    catchers: Vec<Catcher>,
    errors_once: HashSet<String>,
    clock: Box<dyn Fn() -> Stamp + Send>,
    tr: Box<Translate>,
    /// Key → command bindings (§9).
    pub bindings: Bindings,
    /// Game actions by key name, for the `bindkey` warning.
    pub action_keys: Vec<(String, String)>,
    version_text: String,
    paused: bool,
    /// Lines go to a server.
    remote: bool,
    /// Commands that scripts of mods have added, in small letters
    /// (`docs/specs/lua-mods.md` §4).
    pub mod_commands: Vec<String>,
}

impl std::fmt::Debug for ConsoleCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsoleCore")
            .field("open", &self.open)
            .field("messages", &self.messages.len())
            .finish_non_exhaustive()
    }
}

impl ConsoleCore {
    /// A closed console; `clock` reads the local time.
    pub fn new(config: ConsoleConfig, clock: Box<dyn Fn() -> Stamp + Send>) -> Self {
        Self {
            commands: commands::sorted(),
            open: false,
            messages: VecDeque::new(),
            rows: Vec::new(),
            history: history::History::default(),
            completion: complete::Completion::default(),
            question: None,
            cheats: false,
            achievements_off: false,
            cheat_context: config.cheat_context,
            verbose: config.verbose,
            save_logs: config.save_logs,
            log: logfile::LogFile::new(config.data_dir.as_ref().map(|d| d.join("ConsoleLogs"))),
            data_dir: config.data_dir,
            catchers: Vec::new(),
            errors_once: HashSet::default(),
            clock,
            tr: Box::new(key_text),
            bindings: Bindings::from_config(&config.bindings),
            action_keys: Vec::new(),
            version_text: config.version_text,
            remote: false,
            mod_commands: Vec::new(),
            paused: false,
        }
    }

    /// What the next console goes on with.
    pub fn memory(&self) -> Memory {
        Memory {
            messages: self.messages.clone(),
            history: self.history.clone(),
            bindings: self.bindings.clone(),
            cheats: self.cheats,
            achievements_off: self.achievements_off,
            verbose: self.verbose,
            errors_once: self.errors_once.clone(),
        }
    }

    /// Goes on with what an earlier console remembered. Its messages come
    /// first; nothing is written to the log again.
    pub fn recall(&mut self, m: Memory) {
        let rows = m.messages.iter().cloned().map(Row::Message);
        self.rows.splice(0..0, rows);
        let own = std::mem::replace(&mut self.messages, m.messages);
        self.messages.extend(own);
        let over = self.messages.len().saturating_sub(MAX_MESSAGES);
        self.messages.drain(..over);
        self.history = m.history;
        self.history.reset();
        self.bindings = m.bindings;
        self.cheats |= m.cheats;
        self.achievements_off |= m.achievements_off;
        self.verbose = m.verbose;
        self.errors_once.extend(m.errors_once);
    }

    /// Sets the translator of Abyssal's own console texts (the client's
    /// Fluent messages; tests keep [`key_text`]).
    pub fn set_translator(&mut self, tr: Box<Translate>) {
        self.tr = tr;
    }

    /// The text of an Abyssal console message (§11.1).
    pub fn tr(&self, key: &str, args: &[(&str, &str)]) -> String {
        (self.tr)(key, args)
    }

    /// A plain message from a `console-*` key.
    pub fn say(&mut self, key: &str, args: &[(&str, &str)], color: Color) {
        let text = self.tr(key, args);
        self.print(&text, color);
    }

    /// A thrown error from a `console-*` key.
    pub fn fail(&mut self, key: &str, args: &[(&str, &str)]) {
        let text = self.tr(key, args);
        self.error(&text);
    }

    /// A toggle line (`console-toggle`, §11.1): the feature's name and its
    /// new state.
    pub fn toggled(&mut self, feature: &str, on: bool, color: Color) {
        let name = self.tr(feature, &[]);
        let state = if on { "true" } else { "false" };
        self.say(
            "console-toggle",
            &[("feature", &name), ("on", state)],
            color,
        );
    }

    /// The command list in `help` order.
    pub fn commands(&self) -> &[CommandDef] {
        &self.commands
    }

    /// Every name with its command's primary name (completion).
    pub fn names(&self) -> Vec<(&'static str, &'static str)> {
        self.commands
            .iter()
            .flat_map(|c| c.names.iter().map(move |n| (*n, c.primary())))
            .collect()
    }

    /// Is the console open?
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens or closes the console (the window handles focus and sound).
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }

    /// Cheats enabled by `enablecheats`?
    pub fn cheats_enabled(&self) -> bool {
        self.cheats
    }

    /// Achievements are off for this session (cheats were enabled).
    pub fn achievements_disabled(&self) -> bool {
        self.achievements_off
    }

    /// Cheats are on from before: the campaign that is loaded remembers them.
    pub fn go_on_cheating(&mut self) {
        self.cheats = true;
        self.achievements_off = true;
    }

    /// Sets whether cheats are allowed without `enablecheats`.
    pub fn set_cheat_context(&mut self, allowed: bool) {
        self.cheat_context = allowed;
    }

    /// Verbose logging on?
    pub fn verbose(&self) -> bool {
        self.verbose
    }

    /// The `pause` command's flag (§3.6).
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Clears the pause flag (a screen without a camera).
    pub fn clear_pause(&mut self) {
        self.paused = false;
    }

    /// The message list, oldest first (§6.5).
    pub fn messages(&self) -> impl Iterator<Item = &Message> {
        self.messages.iter()
    }

    /// Rows added since the last call (the window takes them).
    pub fn take_rows(&mut self) -> Vec<Row> {
        std::mem::take(&mut self.rows)
    }

    /// The pending question's prompt, if any.
    pub fn question(&self) -> Option<&str> {
        self.question.as_ref().map(|q| q.prompt.as_str())
    }

    /// Adds a message of `kind` (§6.1). Empty texts are never logged.
    pub fn add(&mut self, kind: Kind, text: &str) {
        if text.is_empty() || (kind == Kind::Verbose && !self.verbose) {
            return;
        }
        let m = kind.build(text, (self.clock)().message_time(), &*self.tr);
        if m.error {
            for c in &mut self.catchers {
                c.caught.push(m.clone());
            }
        }
        if kind.opens() {
            self.open = true;
        }
        if (self.save_logs || self.verbose) && self.log.push(&m) {
            self.write_log();
        }
        if self.messages.len() >= MAX_MESSAGES {
            self.messages.pop_front();
        }
        self.messages.push_back(m.clone());
        self.rows.push(Row::Message(m));
        // Any new row restarts the history navigation (§4.2).
        self.history.reset();
    }

    /// A plain message.
    pub fn print(&mut self, text: &str, color: Color) {
        self.add(Kind::Plain(color), text);
    }

    /// A red message that is not an error.
    pub fn print_red(&mut self, text: &str) {
        self.add(Kind::Plain(colors::RED), text);
    }

    /// A thrown error: red, error flag, opens the console (§6.2).
    pub fn error(&mut self, text: &str) {
        self.add(Kind::ThrownError, text);
    }

    /// A thrown error only the first time per `id` in the session.
    pub fn error_once(&mut self, id: &str, text: &str) {
        if self.errors_once.insert(id.to_owned()) {
            self.error(text);
        }
    }

    /// A warning (`console-warning`, yellow).
    pub fn warn(&mut self, text: &str) {
        self.add(Kind::Warning, text);
    }

    /// A `tracing` record (§18 decision 4): ERROR opens the console,
    /// WARN is a warning, INFO white, DEBUG/TRACE verbose gray.
    pub fn from_tracing(&mut self, level: tracing::Level, text: &str) {
        let kind = match level {
            tracing::Level::ERROR => Kind::ThrownError,
            tracing::Level::WARN => Kind::Warning,
            tracing::Level::INFO => Kind::Plain(colors::WHITE),
            _ => Kind::Verbose,
        };
        self.add(kind, text);
    }

    /// Starts an error catcher (content loading, §6.6).
    pub fn begin_catch(&mut self) {
        self.catchers.push(Catcher {
            was_open: self.open,
            caught: Vec::new(),
        });
    }

    /// Ends the innermost catcher: restores the open state it saw at the
    /// start and returns the error messages caught.
    pub fn end_catch(&mut self) -> Vec<Message> {
        match self.catchers.pop() {
            Some(c) => {
                self.open = c.was_open;
                c.caught
            }
            None => Vec::new(),
        }
    }

    /// Writes the unsaved log buffer (normal exit, crash report, full
    /// buffer).
    pub fn write_log(&mut self) {
        let now = (self.clock)();
        if let Err(e) = self.log.write(&now) {
            let text = self.log_error_text(&e);
            self.error(&text);
        }
    }

    fn log_error_text(&self, e: &logfile::LogError) -> String {
        let key = if e.folder {
            "console-log-folder-failed"
        } else {
            "console-log-write-failed"
        };
        let path = e.path.display().to_string();
        self.tr(key, &[("path", &path), ("error", &e.error)])
    }

    /// Enter: stores the line in the history and runs it (§4.1).
    pub fn submit(&mut self, input: &str) -> Vec<Invocation> {
        if input.trim().is_empty() {
            return Vec::new();
        }
        self.history.store(input);
        self.execute(input)
    }

    /// Commands bound to keys hit this frame (console closed, no text
    /// focus, §9).
    pub fn fire_bindings(&mut self, hits: &[String]) -> Vec<Invocation> {
        let lines: Vec<String> = self.bindings.fired(hits).map(str::to_owned).collect();
        lines.iter().flat_map(|l| self.execute(l)).collect()
    }

    /// On a server everything but [`OWN_COMMANDS`] is the server's business
    /// (`net-admin.md` §7).
    pub fn set_remote(&mut self, remote: bool) {
        self.remote = remote;
    }

    /// Runs input of one or more lines (§5.1–§5.2).
    pub fn execute(&mut self, input: &str) -> Vec<Invocation> {
        let mut out = Vec::new();
        if input.is_empty() || input == "\\" || input == "\n" {
            return out;
        }
        for line in input.split('\n') {
            if line.trim().is_empty() || line == "\\" {
                break;
            }
            if let Some(q) = self.question.take() {
                // The answer goes to the command that asked; the rest of
                // the input is discarded.
                self.add(Kind::Command, line);
                out.push(Invocation {
                    command: q.command,
                    args: vec![line.to_owned()],
                });
                break;
            }
            let tokens = tokens::split_command(line);
            let Some(name) = tokens.first() else {
                self.fail("console-no-tokens", &[("line", line)]);
                continue;
            };
            if !name.eq_ignore_ascii_case("admin") {
                self.add(Kind::Command, line);
            }
            let found = commands::find(&self.commands, name).copied();
            // Also what is not known here: the server may know it.
            if self.remote && !found.is_some_and(|d| OWN_COMMANDS.contains(&d.primary())) {
                self.say("console-server-command", &[("line", line)], colors::CYAN);
                out.push(Invocation {
                    command: SERVER_LINE,
                    args: vec![line.to_owned()],
                });
                continue;
            }
            if found.is_none() && self.mod_commands.contains(&name.to_lowercase()) {
                out.push(Invocation {
                    command: MOD_COMMAND,
                    args: tokens,
                });
                continue;
            }
            let Some(def) = found else {
                self.fail("console-unknown-command", &[("name", name)]);
                continue;
            };
            if def.cheat && !self.cheats && !self.cheat_context {
                self.say(
                    "console-cheat-required",
                    &[("command", def.primary())],
                    colors::RED,
                );
                self.say("console-cheat-achievements", &[], colors::RED);
                continue;
            }
            let args = tokens[1..].to_vec();
            if !self.builtin(def.primary(), &args) {
                out.push(Invocation {
                    command: def.primary(),
                    args,
                });
            }
        }
        out
    }

    /// Asks a follow-up question; the next executed line answers it.
    fn ask(&mut self, prompt: &str, command: &'static str) {
        self.question = Some(Question {
            prompt: prompt.to_owned(),
            command,
        });
        self.rows.push(Row::Prompt(prompt.to_owned()));
    }

    /// Cancels a pending question (Ctrl+C/D/Z, §4.7).
    pub fn cancel_question(&mut self) {
        self.question = None;
    }

    /// Commands the console runs itself; false for the screen's commands.
    fn builtin(&mut self, command: &str, args: &[String]) -> bool {
        match command {
            "help" => self.help(args.first().map(String::as_str)),
            "enablecheats" => {
                self.cheats = true;
                self.achievements_off = true;
                self.say("console-cheats-enabled", &[], colors::RED);
                self.say("console-achievements-off", &[], colors::RED);
            }
            "verboselogging" => {
                self.verbose = !self.verbose;
                let on = self.verbose;
                self.toggled("console-feature-verboselogging", on, colors::WHITE);
            }
            "dumptofile" => self.dump(args),
            "bindkey" => self.bindkey(args),
            "unbindkey" => match args.first() {
                Some(key) if bindings::parse_key(key).is_none() => {
                    self.fail("console-bind-bad-key", &[("key", key)]);
                }
                // Also when the key had no binding (§11.1).
                Some(key) => {
                    self.bindings.unbind(key);
                    self.say("console-unbind-done", &[], colors::GREEN);
                }
                None => self.fail("console-unbind-missing", &[]),
            },
            "savebinds" => {
                // An answer given as an argument skips the question.
                if args.is_empty() {
                    let count = self.bindings.entries().len().to_string();
                    let prompt = self.tr("console-savebinds-question", &[("count", &count)]);
                    self.ask(&prompt, "savebinds");
                    return true;
                }
                return false;
            }
            "gameversion" => {
                let text = self.version_text.clone();
                self.print(&text, colors::WHITE);
            }
            "pause" => {
                self.paused = !self.paused;
                let paused = if self.paused { "true" } else { "false" };
                self.say("console-pause-state", &[("paused", paused)], colors::WHITE);
            }
            _ => return false,
        }
        true
    }

    /// `help` (§4.6).
    fn help(&mut self, name: Option<&str>) {
        match name {
            None => {
                let rows: Vec<Row> = self
                    .commands
                    .iter()
                    .filter(|c| !c.help.is_empty())
                    .map(|c| Row::Help {
                        name: c.primary().to_owned(),
                        text: c.help.to_owned(),
                    })
                    .collect();
                self.rows.extend(rows);
                self.history.reset();
            }
            Some(n) => match commands::find(&self.commands, n).copied() {
                Some(c) => {
                    self.rows.push(Row::Help {
                        name: c.primary().to_owned(),
                        text: c.help.to_owned(),
                    });
                    self.history.reset();
                }
                None => self.say("console-help-unknown", &[("name", n)], colors::RED),
            },
        }
    }

    /// `dumptofile` (§10.1): into Abyssal's data folder, never the install.
    fn dump(&mut self, args: &[String]) {
        let name = if args.is_empty() {
            "consoleOutput.txt".to_owned()
        } else {
            logfile::sanitize_file_name(&args.join(" "))
        };
        let Some(dir) = self.data_dir.clone() else {
            self.fail("console-dump-failed", &[("path", &name), ("error", "-")]);
            return;
        };
        let path = dir.join(name);
        let text: Vec<&str> = self.messages.iter().map(|m| m.text.as_str()).collect();
        let result = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&path, text.join("\n") + "\n"));
        // Nothing is printed on success (§11.1).
        if let Err(e) = result {
            let path = path.display().to_string();
            self.fail(
                "console-dump-failed",
                &[("path", &path), ("error", &e.to_string())],
            );
        }
    }

    /// `bindkey` (§9).
    fn bindkey(&mut self, args: &[String]) {
        let (Some(key), Some(command)) = (args.first(), args.get(1)) else {
            self.fail("console-bind-missing", &[]);
            return;
        };
        match self.bindings.bind(key, command) {
            Some(name) => {
                self.say(
                    "console-bind-done",
                    &[("key", &name), ("command", command)],
                    colors::GREEN,
                );
                let used: Vec<String> = self
                    .action_keys
                    .iter()
                    .filter(|(_, k)| k.eq_ignore_ascii_case(&name))
                    .map(|(a, _)| a.clone())
                    .collect();
                for action in used {
                    let text = self.tr(
                        "console-bind-duplicate",
                        &[("key", &name), ("existing", &action)],
                    );
                    self.warn(&text);
                }
            }
            None => self.fail("console-bind-bad-key", &[("key", key)]),
        }
    }
}

impl Drop for ConsoleCore {
    /// Normal exit writes the remaining log buffer (§7).
    fn drop(&mut self) {
        let now = (self.clock)();
        if let Err(e) = self.log.write(&now) {
            tracing::warn!("console log: {}: {}", e.path.display(), e.error);
        }
    }
}

#[cfg(test)]
mod tests;
