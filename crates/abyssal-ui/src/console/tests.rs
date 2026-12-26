// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Dispatch, message and catcher tests (`debug-console.md` §16 items 4–8).

use super::*;

fn core(cheat_context: bool) -> ConsoleCore {
    ConsoleCore::new(
        ConsoleConfig {
            cheat_context,
            version_text: "Abyssal 0.1.0".into(),
            ..ConsoleConfig::default()
        },
        Box::new(Stamp::default),
    )
}

fn texts(c: &ConsoleCore) -> Vec<String> {
    c.messages().map(|m| m.text.clone()).collect()
}

#[test]
fn echo_not_found_and_admin() {
    let mut c = core(true);
    assert!(c.execute("nosuch 1").is_empty());
    assert_eq!(
        texts(&c),
        ["nosuch 1", "console-unknown-command(name=nosuch)"]
    );
    let m: Vec<&Message> = c.messages().collect();
    assert!(m[0].command && !m[0].error);
    assert!(m[1].error);
    // The error opened the console.
    assert!(c.is_open());
    let mut c = core(true);
    c.execute("admin x");
    assert_eq!(texts(&c), ["console-unknown-command(name=admin)"]);
    let mut c = core(true);
    c.execute(r#""""#);
    assert_eq!(texts(&c), [r#"console-no-tokens(line="")"#]);
}

#[test]
fn cheat_gate_and_test_mode_context() {
    let mut c = core(false);
    assert!(c.execute("heal").is_empty());
    let t = texts(&c);
    assert_eq!(
        t,
        [
            "heal",
            "console-cheat-required(command=heal)",
            "console-cheat-achievements"
        ]
    );
    assert!(
        c.messages()
            .skip(1)
            .all(|m| m.color == colors::RED && !m.error)
    );
    assert!(!c.is_open());
    c.execute("enablecheats");
    assert!(c.cheats_enabled() && c.achievements_disabled());
    assert_eq!(
        c.execute("HEAL /me all"),
        [Invocation {
            command: "heal",
            args: vec!["/me".into(), "all".into()]
        }]
    );
    let mut c = core(true);
    assert_eq!(c.execute("fixwalls")[0].command, "fixhulls");
    // Not a cheat: runs without the context.
    let mut c = core(false);
    assert_eq!(c.execute("fpscounter")[0].command, "fpscounter");
}

#[test]
fn multi_line_input_stops_at_an_empty_line() {
    let mut c = core(true);
    let out = c.execute("fixwalls\noxygen\n\npower");
    assert_eq!(
        out.iter().map(|i| i.command).collect::<Vec<_>>(),
        ["fixhulls", "oxygen"]
    );
    assert!(c.execute("\\").is_empty() && c.execute("\n").is_empty());
}

#[test]
fn questions_take_the_next_line() {
    let mut c = core(true);
    assert!(c.execute("savebinds").is_empty());
    assert!(c.question().is_some());
    assert_eq!(
        c.execute("y\nheal"),
        [Invocation {
            command: "savebinds",
            args: vec!["y".into()]
        }]
    );
    assert!(c.question().is_none());
    // Given as an argument, no question.
    assert_eq!(c.execute("savebinds y")[0].args, ["y"]);
    c.execute("savebinds");
    c.cancel_question();
    assert_eq!(c.execute("power")[0].command, "power");
}

#[test]
fn help_rows_are_not_messages() {
    let mut c = core(true);
    c.take_rows();
    c.execute("help");
    let rows = c.take_rows();
    let helps = rows
        .iter()
        .filter(|r| matches!(r, Row::Help { .. }))
        .count();
    assert!(helps > 50);
    // `help` itself has no help text and is hidden.
    assert!(
        !rows
            .iter()
            .any(|r| matches!(r, Row::Help { name, .. } if name == "help"))
    );
    assert_eq!(texts(&c), ["help"]);
    c.execute("help help");
    assert!(
        c.take_rows()
            .iter()
            .any(|r| matches!(r, Row::Help { name, .. } if name == "help"))
    );
    c.execute("help nothing");
    assert_eq!(
        texts(&c).last().unwrap(),
        "console-help-unknown(name=nothing)"
    );
}

#[test]
fn message_list_keeps_300_and_kinds() {
    let mut c = core(true);
    for i in 0..350 {
        c.print(&format!("m{i}"), colors::WHITE);
    }
    assert_eq!(c.messages().count(), MAX_MESSAGES);
    assert_eq!(c.messages().next().unwrap().text, "m50");
    c.print("", colors::WHITE);
    assert_eq!(c.messages().count(), MAX_MESSAGES);
    // Verbose messages need verbose logging.
    let mut c = core(true);
    c.from_tracing(tracing::Level::DEBUG, "hidden");
    assert_eq!(c.messages().count(), 0);
    c.execute("verboselogging");
    c.from_tracing(tracing::Level::DEBUG, "shown");
    assert_eq!(c.messages().last().unwrap().color, colors::GRAY);
    c.from_tracing(tracing::Level::WARN, "careful");
    assert_eq!(
        c.messages().last().unwrap().text,
        "console-warning(text=careful)"
    );
    assert!(!c.is_open());
    c.error_once("a", "first");
    c.set_open(false);
    c.error_once("a", "first");
    assert!(!c.is_open());
}

#[test]
fn error_catcher_restores_the_open_state() {
    let mut c = core(true);
    c.begin_catch();
    c.from_tracing(tracing::Level::ERROR, "broken sprite");
    c.add(Kind::SafeError, "safe");
    c.warn("warning");
    assert!(c.is_open());
    let caught = c.end_catch();
    assert_eq!(caught.len(), 1);
    assert_eq!(caught[0].text, "broken sprite");
    assert!(!c.is_open());
    assert_eq!(c.messages().count(), 3);
}

#[test]
fn history_resets_on_new_rows() {
    let mut c = core(true);
    c.submit("heal");
    c.submit("fixwalls");
    assert_eq!(c.history.navigate("", true).as_deref(), Some("fixwalls"));
    assert_eq!(
        c.history.navigate("fixwalls", true).as_deref(),
        Some("heal")
    );
    c.warn("arrived");
    assert_eq!(c.history.navigate("", true).as_deref(), Some("fixwalls"));
}

/// The next round's console goes on with the last one (§15.5).
#[test]
fn a_new_console_remembers_the_last() {
    let mut old = core(false);
    old.submit("enablecheats");
    old.submit("heal");
    old.execute(r#"bindkey k "fixwalls""#);
    assert!(old.cheats_enabled());
    let said = texts(&old);
    let mut c = core(false);
    c.warn("loading");
    c.recall(old.memory());
    assert!(c.cheats_enabled() && !c.is_open());
    let now = texts(&c);
    assert_eq!(now[..said.len()], said);
    assert_eq!(now.len(), said.len() + 1);
    assert_eq!(c.take_rows().len(), now.len());
    assert_eq!(c.history.navigate("", true).as_deref(), Some("heal"));
    assert_eq!(c.bindings, old.bindings);
    // Never more than the list holds.
    for i in 0..MAX_MESSAGES {
        old.warn(&i.to_string());
    }
    c.recall(old.memory());
    assert_eq!(c.messages().count(), MAX_MESSAGES);
}

#[test]
fn bindings_fire_and_bindkey() {
    let mut c = core(true);
    c.action_keys = vec![("Use".into(), "E".into())];
    c.execute(r#"bindkey e "fixwalls""#);
    let t = texts(&c);
    assert!(t.contains(&"console-bind-done(key=E, command=fixwalls)".to_owned()));
    assert!(
        t.contains(&"console-warning(text=console-bind-duplicate(key=E, existing=Use))".to_owned())
    );
    let hits = vec!["E".to_owned()];
    assert_eq!(c.fire_bindings(&hits)[0].command, "fixhulls");
    c.execute("unbindkey e");
    assert!(c.fire_bindings(&hits).is_empty());
    c.execute("pause");
    assert!(c.paused());
    assert_eq!(
        texts(&c).last().unwrap(),
        "console-pause-state(paused=true)"
    );
}

#[test]
fn log_file_follows_the_settings() {
    let dir = std::env::temp_dir().join(format!("abyssal-core-log-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        let mut c = ConsoleCore::new(
            ConsoleConfig {
                data_dir: Some(dir.clone()),
                ..ConsoleConfig::default()
            },
            Box::new(Stamp::default),
        );
        c.print("not saved", colors::WHITE);
        // `verboselogging` turned on mid-session starts saving.
        c.execute("verboselogging");
        c.print("saved", colors::WHITE);
        c.execute(r#"dumptofile out.txt"#);
    }
    let logs: Vec<_> = std::fs::read_dir(dir.join("ConsoleLogs"))
        .unwrap()
        .collect();
    assert_eq!(logs.len(), 1);
    let path = logs[0].as_ref().unwrap().path();
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("] saved") && !text.contains("not saved"));
    let dump = std::fs::read_to_string(dir.join("out.txt")).unwrap();
    assert!(dump.starts_with("not saved\nverboselogging\n"));
    // `dumptofile` prints nothing on success (§11.1).
    assert!(dump.ends_with("dumptofile out.txt\n"), "{dump}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// §16 item 10a: the core's output lines print their `console-*` keys with
/// the listed arguments, kinds and colours.
#[test]
fn output_lines_use_console_keys() {
    let mut c = core(true);
    let last = |c: &ConsoleCore| c.messages().last().cloned().unwrap();
    c.execute("enablecheats");
    let t = texts(&c);
    assert_eq!(
        &t[1..],
        ["console-cheats-enabled", "console-achievements-off"]
    );
    c.execute("verboselogging");
    let m = last(&c);
    assert_eq!(
        m.text,
        "console-toggle(feature=console-feature-verboselogging, on=true)"
    );
    assert_eq!(m.color, colors::WHITE);
    c.execute("bindkey");
    let m = last(&c);
    assert!(m.error && m.text == "console-bind-missing");
    c.execute("bindkey nokey heal");
    assert_eq!(last(&c).text, "console-bind-bad-key(key=nokey)");
    c.execute("unbindkey");
    assert_eq!(last(&c).text, "console-unbind-missing");
    // Removing an unbound key still reports success.
    c.execute("unbindkey F4");
    let m = last(&c);
    assert_eq!(
        (m.text.as_str(), m.color),
        ("console-unbind-done", colors::GREEN)
    );
    c.execute("savebinds");
    assert_eq!(c.question(), Some("console-savebinds-question(count=0)"));
    c.cancel_question();
    c.execute("pause");
    c.execute("pause");
    assert_eq!(last(&c).text, "console-pause-state(paused=false)");
    // A translator replaces the keys.
    c.set_translator(Box::new(|key, args| format!("{key}:{}", args.len())));
    c.execute("nosuch");
    assert_eq!(last(&c).text, "console-unknown-command:1");
}

/// Every `console-*` key the code uses exists in the English messages.
#[test]
fn console_keys_exist_in_english() {
    let ftl = include_str!("../../../../i18n/en/console.ftl");
    let ids: Vec<&str> = ftl
        .lines()
        .filter_map(|l| l.split_once(" = ").map(|(id, _)| id.trim()))
        .collect();
    let sources = [include_str!("mod.rs"), include_str!("message.rs")];
    for source in sources {
        for (i, _) in source.match_indices("\"console-") {
            let rest = &source[i + 1..];
            let key: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            assert!(
                ids.contains(&key.as_str()),
                "{key} missing in en/console.ftl"
            );
        }
    }
}

#[test]
fn on_a_server_lines_go_there() {
    let mut c = core(false);
    c.set_remote(true);
    let sent = |c: &mut ConsoleCore, line: &str| {
        let out = c.execute(line);
        let line = |i: &Invocation| (i.command == SERVER_LINE).then(|| i.args[0].clone());
        out.iter().map(line).collect::<Vec<_>>()
    };
    // Cheats are the server's to allow, and it may know more commands.
    for line in ["heal \"Ann B\"", "nosuch 1"] {
        assert_eq!(sent(&mut c, line), [Some(line.to_owned())]);
    }
    assert_eq!(sent(&mut c, "fpscounter"), [None]);
    assert!(sent(&mut c, "gameversion").is_empty());
    let known = OWN_COMMANDS
        .iter()
        .filter(|n| commands::find(c.commands(), n).is_some());
    assert_eq!(known.count(), OWN_COMMANDS.len());
    assert!(!c.is_open(), "nothing went wrong");
}

#[test]
fn a_command_of_a_mod_goes_to_the_screen() {
    let mut c = core(true);
    c.mod_commands = vec!["greet".to_owned()];
    let run = c.execute("Greet you there");
    assert_eq!(run.len(), 1);
    assert_eq!(run[0].command, MOD_COMMAND);
    assert_eq!(run[0].args, ["Greet", "you", "there"]);
    assert!(c.execute("greets").is_empty());
}
