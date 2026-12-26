// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Modules of our own, written by hand: what they ask for is done, and one that fails does not take the
//! game with it.
//!
//! Rules: `docs/adr/0036-how-rust-mods-run.md`.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use abyssal_modding::wasm::{self, Mod, Settings};
use abyssal_net::round_scripts::ScriptNews;
use abyssal_sim::sim::scripting::{self, Arg, Mods};
use bevy_ecs::prelude::World;
use wit_component::{StringEncoding, embed_component_metadata};
use wit_parser::Resolve;

/// The functions of a module that does nothing, in the text form of WebAssembly. `$0` to `$4` take the
/// place of what start, update, event, message and chunk do; `event` returns the number in memory at 64.
const MODULE: &str = r#"(module
  (import "abyssal:modding/game@0.1.0" "log" (func $log (param i32 i32 i32)))
  (import "abyssal:modding/game@0.1.0" "listen" (func $listen (param i32 i32)))
  (import "abyssal:modding/game@0.1.0" "listen-message" (func $listen_message (param i32 i32)))
  (import "abyssal:modding/game@0.1.0" "send" (func $send (param i32 i32 i32 i32 i32 i32)))
  (memory (export "memory") 1)
  (global $free (mut i32) (i32.const 4096))
  (data (i32.const 0) "hello")
  (data (i32.const 16) "an.event")
  (data (i32.const 32) "talk")
  (func (export "cabi_realloc") (param $old i32) (param $was i32) (param $align i32) (param $size i32) (result i32)
    (local $at i32)
    (local.set $at (i32.and (i32.add (global.get $free) (i32.const 7)) (i32.const -8)))
    (global.set $free (i32.add (local.get $at) (local.get $size)))
    (local.get $at))
  (func (export "abyssal:modding/events@0.1.0#start") $0)
  (func (export "abyssal:modding/events@0.1.0#update") (param f32) $1)
  (func (export "abyssal:modding/events@0.1.0#event") (param i32 i32 i32 i32) (result i32) $2 (i32.const 64))
  (func (export "abyssal:modding/events@0.1.0#before")
    (param i32 i32 i32 i32 i32 i64 i64 i32 i32 i32) (result i32) (i32.const 128))
  (func (export "abyssal:modding/events@0.1.0#after")
    (param i32 i32 i32 i32 i32 i64 i64 i32 i32 i32 i32 i64 i64 i32) (result i32) (i32.const 128))
  (func (export "abyssal:modding/events@0.1.0#message") (param i32 i32 i32 i32 i32 i32) $3)
  (func (export "abyssal:modding/events@0.1.0#chunk") (param i32 i32 i32 i32) $4)
  (func (export "abyssal:modding/events@0.1.0#end"))
)"#;

/// Says "hello".
const HELLO: &str = "(call $log (i32.const 0) (i32.const 0) (i32.const 5))";
const NOTHING: &str = "";

fn module(parts: [&str; 5]) -> Vec<u8> {
    let mut text = MODULE.to_owned();
    for (i, part) in parts.iter().enumerate() {
        text = text.replacen(&format!("${i}"), part, 1);
    }
    let mut bytes = wat::parse_str(&text).unwrap();
    let mut resolve = Resolve::default();
    let wit = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("wit");
    let (package, _) = resolve.push_dir(&wit).unwrap();
    let world = resolve.select_world(&[package], Some("module")).unwrap();
    embed_component_metadata(&mut bytes, &resolve, world, StringEncoding::UTF8, false).unwrap();
    bytes
}

struct Stage {
    world: World,
    folder: PathBuf,
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A world with these mods, each with its module and its manifest.
fn stage(tag: &str, mods: &[(&str, Vec<u8>, &str)]) -> Stage {
    let folder = std::env::temp_dir().join(format!("abyssal-rust-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut all = Vec::new();
    for (name, module, more) in mods {
        let root = folder.join(name);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("m.wasm"), module).unwrap();
        let manifest = format!("name = \"{name}\"\napi = \"0.1\"\nmodule = \"m.wasm\"\n{more}");
        std::fs::write(root.join("abyssal-mod.toml"), manifest).unwrap();
        all.push(Mod {
            name: (*name).to_owned(),
            root,
        });
    }
    let mut stage = Stage {
        world: World::new(),
        folder,
    };
    let settings = Settings {
        mods: all,
        data: stage.folder.join("data"),
        ..Settings::default()
    };
    wasm::start(&mut stage.world, &settings);
    stage
}

impl Stage {
    fn lines(&mut self) -> Vec<String> {
        let lines = wasm::take_lines(&mut self.world);
        lines.into_iter().map(|l| l.text).collect()
    }
}

#[test]
fn modules_run_and_end() {
    let good = module([HELLO, HELLO, NOTHING, NOTHING, NOTHING]);
    let mut s = stage(
        "run",
        &[
            ("One", good.clone(), ""),
            ("Two", good, "side = \"client\""),
        ],
    );
    assert_eq!(s.lines(), ["[One] hello", "[Two] hello"]);
    // The world stays the same world.
    let mine = s.world.spawn_empty().id();
    wasm::update(&mut s.world, 0.016);
    assert_eq!(s.lines(), ["[One] hello", "[Two] hello"]);
    assert!(s.world.get_entity(mine).is_ok());
    assert!(s.world.contains_resource::<Mods>());
    wasm::stop(&mut s.world);
    assert!(!s.world.contains_resource::<Mods>());
    wasm::update(&mut s.world, 0.016);
    assert!(s.world.get_entity(mine).is_ok());
}

#[test]
fn a_mod_that_fails_ends_alone() {
    let falls = module([HELLO, "unreachable", NOTHING, NOTHING, NOTHING]);
    let hangs = module([NOTHING, "(loop $on (br $on))", NOTHING, NOTHING, NOTHING]);
    let grows = module([
        NOTHING,
        "(if (i32.eq (memory.grow (i32.const 5000)) (i32.const -1)) (then unreachable))",
        NOTHING,
        NOTHING,
        NOTHING,
    ]);
    let good = module([NOTHING, HELLO, NOTHING, NOTHING, NOTHING]);
    let mut s = stage(
        "fail",
        &[
            ("Falls", falls, ""),
            ("Hangs", hangs, ""),
            ("Grows", grows, ""),
            ("Good", good, ""),
        ],
    );
    assert_eq!(s.lines(), ["[Falls] hello"]);
    wasm::update(&mut s.world, 0.016);
    let lines = s.lines();
    for (line, name) in lines.iter().zip(["Falls", "Hangs", "Grows"]) {
        assert!(
            line.starts_with(&format!("[{name}] the mod has failed")),
            "{line}"
        );
    }
    assert_eq!(lines[3], "[Good] hello");
    wasm::update(&mut s.world, 0.016);
    assert_eq!(
        s.lines(),
        ["[Good] hello"],
        "the others are not called again"
    );
}

#[test]
fn events_and_their_answers() {
    // Listens to "an.event" and answers it with the flag `true` (case 1, then the flag at 72).
    let listens = "(call $listen (i32.const 16) (i32.const 8))";
    let answers =
        "(i32.store8 (i32.const 64) (i32.const 1)) (i32.store8 (i32.const 72) (i32.const 1))";
    let answers = module([listens, NOTHING, answers, NOTHING, NOTHING]);
    let hears = module([listens, NOTHING, HELLO, NOTHING, NOTHING]);
    let mut s = stage("events", &[("Answers", answers, ""), ("Hears", hears, "")]);
    let given = scripting::event(&mut s.world, "an.event", |_| {
        vec![Arg::Number(1.0), Arg::Text("two".to_owned())]
    });
    assert_eq!(
        given,
        Arg::Bool(true),
        "who says nothing does not take it back"
    );
    assert_eq!(s.lines(), ["[Hears] hello"]);
    let given = scripting::event(&mut s.world, "another", |_| Vec::new());
    assert_eq!(given, Arg::Nil);
}

#[test]
fn messages_go_out_and_come_in() {
    let start = "(call $listen_message (i32.const 32) (i32.const 4))
        (call $send (i32.const 32) (i32.const 4) (i32.const 0) (i32.const 5) (i32.const 0) (i32.const 0))";
    let talks = module([start, NOTHING, NOTHING, HELLO, NOTHING]);
    let mut s = stage("talk", &[("Talks", talks, "")]);
    let wishes = wasm::exchange(&mut s.world, &ScriptNews::default());
    assert_eq!(wishes.listens, ["talk"]);
    assert_eq!(wishes.posts.len(), 1);
    assert_eq!(
        (wishes.posts[0].name.as_str(), &wishes.posts[0].body[..]),
        ("talk", &b"hello"[..])
    );
}

#[test]
fn what_is_no_module_is_said() {
    let mut s = stage(
        "wrong",
        &[
            ("Text", b"not a module".to_vec(), ""),
            ("Plain", wat::parse_str("(module)").unwrap(), ""),
            ("Newer", Vec::new(), "side = \"nowhere\""),
        ],
    );
    let lines = s.lines();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines.iter().all(|l| l.contains("does not run")),
        "{lines:?}"
    );
    wasm::update(&mut s.world, 0.016);
}
