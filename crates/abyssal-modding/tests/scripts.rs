// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Scripts of our own in an empty world: files, hooks, timers, values.
//!
//! Rules: `docs/specs/lua-mods.md` §1 to §8.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_modding::lua::{self, Mod, Scripts, Settings};
use abyssal_modding::windows::{Deed, Kind};
use abyssal_sim::sim::scripting::{self, Arg};
use bevy_ecs::prelude::World;

struct Stage {
    world: World,
    folder: PathBuf,
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Mods with their scripts: (path, text).
fn stage(tag: &str, scripts: &[(&str, &str)]) -> Stage {
    let folder = std::env::temp_dir().join(format!("abyssal-scripts-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    for (path, text) in scripts {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut mods: Vec<Mod> = Vec::new();
    for (path, _) in scripts {
        let name = path.split('/').next().unwrap();
        if mods.iter().all(|m| m.name != name) {
            mods.push(Mod {
                name: name.to_owned(),
                root: folder.join(name),
                workshop_id: Some(7),
            });
        }
    }
    let mut stage = Stage {
        world: World::new(),
        folder,
    };
    let settings = Settings {
        packages: mods.clone(),
        mods,
        data: stage.folder.join("data"),
        texts: Some(Arc::new(|key| {
            (key == "greeting").then(|| "Guten Tag".to_owned())
        })),
        ..Settings::default()
    };
    lua::start(&mut stage.world, settings);
    stage
}

impl Stage {
    fn lines(&mut self) -> Vec<String> {
        let lines = self.world.resource_mut::<Scripts>().take_lines();
        lines.into_iter().map(|l| l.text).collect()
    }
}

#[test]
fn scripts_start_in_order_and_find_their_folder() {
    let mut s = stage(
        "order",
        &[
            ("A/Lua/Autorun/2.lua", "print('second', SERVER, CLIENT)"),
            (
                "A/Lua/Autorun/1.lua",
                "local path = ... dofile(path .. '/Lua/more.lua') print(shared)",
            ),
            ("A/Lua/more.lua", "shared = 'first'"),
            (
                "B/lua/autorun/x.lua",
                "print(shared, require('sub.part')) Hook.Add('loaded', 'b', function() print('loaded') end)",
            ),
            ("B/lua/other.lua", "error('nobody asked')"),
            ("B/lua/sub/Part.lua", "return 'part'"),
        ],
    );
    assert_eq!(
        s.lines(),
        ["first", "second\tfalse\ttrue", "first\tpart", "loaded"]
    );
}

#[test]
fn an_error_names_its_place_and_ends_only_its_script() {
    let mut s = stage(
        "error",
        &[
            (
                "A/Lua/Autorun/1.lua",
                "local x = 1\nlocal y = nil\nprint(y.z)",
            ),
            ("A/Lua/Autorun/2.lua", "for = 1"),
            (
                "A/Lua/Autorun/3.lua",
                "Hook.Add('think', 'x', function() error('bad') end) print('on')",
            ),
        ],
    );
    let lines = s.lines();
    assert!(
        lines[0].contains("A/Lua/Autorun/1.lua:3: attempt to index a nil value"),
        "{lines:?}"
    );
    assert!(lines[1].contains("A/Lua/Autorun/2.lua:1:"), "{lines:?}");
    assert_eq!(lines[2], "on");
    for _ in 0..5 {
        lua::update(&mut s.world, 0.1, false);
    }
    assert_eq!(s.lines().len(), 1, "an error is told once");
}

#[test]
fn hooks_and_timers() {
    let mut s = stage(
        "hooks",
        &[(
            "A/Lua/Autorun/1.lua",
            r#"
        local n = 0
        Hook.Add("Think", "count", function() n = n + 1 end)
        Hook.Add("ask", "a", function(x) return x + 1 end)
        Hook.Add("ask", "b", function(x) return nil end)
        Timer.Wait(function() print("timer", n) end, 250)
        Timer.NextFrame(function() print("next", n) end)
        print(Hook.Call("ASK", 1))
        Hook.Add("item.use", "no", function() return true end)
        Hook.Add("roundStart", "r", function() print("round", Game.RoundStarted, Game.IsMultiplayer) end)
        Hook.Add("stop", "s", function() print("stop") end)
    "#,
        )],
    );
    assert_eq!(s.lines(), ["2"]);
    for _ in 0..4 {
        lua::update(&mut s.world, 0.1, false);
    }
    assert_eq!(s.lines(), ["next\t0", "timer\t2"]);
    let asked = scripting::event(&mut s.world, "ask", |_| vec![Arg::Number(4.0)]);
    assert_eq!(asked, Arg::Number(5.0));
    assert_eq!(
        scripting::event(&mut s.world, "nobody", |_| panic!()),
        Arg::Nil
    );
    lua::round(&mut s.world, true);
    assert_eq!(s.lines(), ["round\ttrue\tfalse"]);
}

#[test]
fn patches_change_what_is_said() {
    let mut s = stage(
        "patches",
        &[(
            "A/Lua/Autorun/1.lua",
            r#"
        Hook.Patch("Barotrauma.Character", "Speak", function(instance, p)
            p.message = p.message .. "!"
            p["delay"] = Single(2)
        end)
        local id = Hook.Patch("Barotrauma.Item", "Use", {"System.Single"}, function(_, p)
            p.PreventExecution = true
            return 5
        end, Hook.HookMethodType.Before)
        Hook.Patch("x", "Barotrauma.Unknown", "Method", function() end, Hook.HookMethodType.After)
        print(Hook.RemovePatch("x", "Barotrauma.Unknown", "Method", Hook.HookMethodType.After), type(id))
    "#,
        )],
    );
    let lines = s.lines();
    assert!(
        lines[0].contains("cannot patch Barotrauma.Unknown.Method yet"),
        "{lines:?}"
    );
    assert_eq!(lines[1], "true\tstring");
    let host = Arc::clone(&s.world.resource::<scripting::Mods>().0);
    let mut args = vec![
        ("message", Arg::Text("Hi".to_owned())),
        ("delay", Arg::Number(0.0)),
        ("identifier", Arg::Nil),
    ];
    let left_out = host.before(&mut s.world, scripting::SPEAK, Arg::Nil, &mut args);
    assert_eq!(left_out, None);
    assert_eq!(
        args,
        [
            ("message", Arg::Text("Hi!".to_owned())),
            ("delay", Arg::Number(2.0)),
            ("identifier", Arg::Nil)
        ]
    );
    let left_out = host.before(&mut s.world, scripting::ITEM_USE, Arg::Nil, &mut Vec::new());
    assert_eq!(left_out, Some(Arg::Number(5.0)));
}

#[test]
fn files_stay_in_the_mods_own_folder() {
    let mut s = stage(
        "files",
        &[(
            "A/Lua/Autorun/1.lua",
            r#"
        local path = ...
        local config = path .. "/config.json"
        print(File.Exists(config))
        File.Write(config, json.serialize({b = 1, a = {2, 3}}))
        print(File.Read(config), #File.DirSearch(path))
        print(pcall(File.Read, "/etc/hostname"))
        print(pcall(File.Write, path .. "/../../outside.txt", "x"))
    "#,
        )],
    );
    let lines = s.lines();
    assert_eq!(lines[0], "false");
    assert_eq!(lines[1], "{\"b\":1,\"a\":[2,3]}\t2");
    assert!(
        lines[2].starts_with("false\t") && lines[2].contains("not in the folder"),
        "{lines:?}"
    );
    assert!(lines[3].starts_with("false\t"), "{lines:?}");
    assert!(s.folder.join("data/A/config.json").is_file());
    assert!(!s.folder.join("A/config.json").exists());
}

#[test]
fn values() {
    let mut s = stage(
        "values",
        &[(
            "A/Lua/Autorun/1.lua",
            r#"
        local v = Vector2(1, 2) + Vector2(3, 4) * 2
        print(v.X, v.y, -v, v == Vector2(7, 10))
        local id = Identifier("Head")
        print(id == "head", id == Identifier("HEAD"), id.Value, tostring(id), id ~= "tail")
        print(LimbType.Head, LimbType.Head == 11, InvSlotType.OuterClothes, tostring(LimbType.Torso) == "Torso")
        print(TextManager.Get("greeting").Value, TextManager.Get("unknown"))
        print(#Item.ItemList, #Character.CharacterList, Submarine.MainSubs[2], Character.Controlled)
        for package in ContentPackageManager.EnabledPackages.All do print(package.Name, tostring(package.UgcId)) end
        LuaUserData.RegisterType("Barotrauma.Anything")
        LuaUserData.MakeFieldAccessible(Descriptors["Barotrauma.Item"], "x")
        print(LuaUserData.IsTargetType(v, "Microsoft.Xna.Framework.Vector2"), Single(0.5))
        print(Item.Nonsense)
        print(Item.Nonsense)
    "#,
        )],
    );
    assert_eq!(
        s.lines(),
        [
            "7\t10\t{X:-7 Y:-10}\ttrue",
            "true\ttrue\tHead\tHead\ttrue",
            "Head\ttrue\tOuterClothes\ttrue",
            "Guten Tag\tunknown",
            "0\t0\tnil\tnil",
            "A\t7",
            "true\t0.5",
            "A/Lua/Autorun/1.lua:13: Abyssal does not have Barotrauma.Item.Nonsense yet",
            "nil",
            "A/Lua/Autorun/1.lua:14: Abyssal does not have Barotrauma.Item.Nonsense yet",
            "nil",
        ]
    );
}

#[test]
fn a_settings_window() {
    // As the mods do it: a button in the pause menu opens a window with a slider and a box.
    let text = r#"
        Hook.Patch("Barotrauma.GUI", "TogglePauseMenu", {}, function()
            if not GUI.GUI.PauseMenuOpen then print("closed") return end
            local menu = GUI.GUI.PauseMenu
            local parts = {}
            for part in menu.GetAllChildren() do table.insert(parts, part) end
            local list = parts[2].Children[1]
            local button = GUI.Button(GUI.RectTransform(Vector2(1, 0.1), list.RectTransform), "My mod", GUI.Alignment.Center, "GUIButtonSmall")
            button.OnClicked = function()
                local frame = GUI.Frame(GUI.RectTransform(Vector2(0.5, 0.5), menu.RectTransform, GUI.Anchor.Center))
                local box = GUI.ListBox(GUI.RectTransform(Vector2(1, 1), frame.RectTransform))
                local label = GUI.TextBlock(GUI.RectTransform(Vector2(1, 0.1), box.Content.RectTransform), "", nil, nil, GUI.Alignment.Center)
                local slider = GUI.ScrollBar(GUI.RectTransform(Vector2(1, 0.1), box.Content.RectTransform), 0.1, nil, "GUISlider")
                slider.Range = Vector2(0, 2)
                slider.BarScrollValue = 1.5
                slider.OnMoved = function() label.Text = string.format("%.1f", slider.BarScrollValue) print(label.Text, slider.Rect.Width) end
                local tick = GUI.TickBox(GUI.RectTransform(Vector2(1, 0.1), box.Content.RectTransform), "On")
                tick.Selected = true
                tick.OnSelected = function() print(tick.State == LuaUserData.CreateStatic("Barotrauma.GUIComponent").ComponentState.Selected) end
                tick.ToolTip = TextManager.Get("greeting")
            end
        end, Hook.HookMethodType.After)
    "#;
    let mut s = stage("windows", &[("A/Lua/Autorun/1.lua", text)]);
    lua::pause_menu(&mut s.world, true);
    let find = |world: &mut World, kind: Kind| {
        let mut windows = lua::windows(world).unwrap();
        let all = windows.take_changed(true);
        let found = all
            .iter()
            .copied()
            .find(|id| windows.get(*id).unwrap().kind == kind);
        for id in all {
            windows.change(id);
        }
        found.unwrap()
    };
    assert_eq!(s.lines(), [""; 0]);
    let button = find(&mut s.world, Kind::Button);
    lua::widget_used(&mut s.world, button, Deed::Clicked, 0.0, None);
    let slider = find(&mut s.world, Kind::Slider);
    {
        let windows = lua::windows(&mut s.world).unwrap();
        let slider = windows.get(slider).unwrap();
        assert_eq!(
            (slider.value, slider.style.as_deref()),
            (0.75, Some("GUISlider"))
        );
    }
    lua::widget_used(&mut s.world, slider, Deed::Moved, 0.25, None);
    let tick = find(&mut s.world, Kind::TickBox);
    lua::widget_used(&mut s.world, tick, Deed::Ticked, 0.0, None);
    lua::widget_used(&mut s.world, tick, Deed::Ticked, 1.0, None);
    assert_eq!(s.lines(), ["0.5\t960", "false", "true"]);
    {
        let windows = lua::windows(&mut s.world).unwrap();
        assert_eq!(
            windows.get(tick).unwrap().tooltip.as_deref(),
            Some("Guten Tag")
        );
    }
    lua::pause_menu(&mut s.world, false);
    assert_eq!(s.lines(), ["closed"]);
    assert!(lua::windows(&mut s.world).unwrap().get(slider).is_none());
}

#[test]
fn numbers_choices_and_questions() {
    let mut s = stage(
        "choices",
        &[(
            "A/Lua/Autorun/1.lua",
            r#"
            Hook.Patch("Barotrauma.GUI", "TogglePauseMenu", {}, function()
                if not GUI.GUI.PauseMenuOpen then return end
                local parent = GUI.GUI.PauseMenu.RectTransform
                number = GUI.NumberInput(GUI.RectTransform(Vector2(0.5, 0.1), parent), NumberType.Float)
                number.MinValueFloat = 0
                number.MaxValueFloat = 10
                number.FloatValue = 20
                number.PlusButton.RectTransform.RelativeSize = Vector2(1, 0.5)
                number.OnValueChanged = function(n) print("number", n.FloatValue) end
                list = GUI.DropDown(GUI.RectTransform(Vector2(0.5, 0.1), parent), "", 2)
                list.AddItem("one")
                list.AddItem("two")
                list.Select(0)
                print(list.Text, list.SelectedIndex)
                list.OnSelected = function(l) print("chosen", l.Text) end
                line = GUI.TextBox(GUI.RectTransform(Vector2(0.5, 0.1), parent), "a")
                line.OnTextChangedDelegate = function(l) print("typed", l.Text) end
                line.OnEnterPressed = function() print("entered") end
                line.add_OnSelected(function() print("begins") end)
                box = GUI.MessageBox("Really?", "It is gone then.", { "Yes", "No" })
                box.Text.TextAlignment = GUI.Alignment.Center
                box.Buttons[2].OnClicked = function() print("no") box.Close() end
            end, Hook.HookMethodType.After)
            "#,
        )],
    );
    lua::pause_menu(&mut s.world, true);
    assert_eq!(s.lines(), ["one\t0"]);
    let find = |s: &mut Stage, kind: Kind| {
        let mut windows = lua::windows(&mut s.world).unwrap();
        let mut all = windows.take_changed(true).into_iter();
        let found = all
            .find(|id| windows.get(*id).unwrap().kind == kind)
            .unwrap();
        // The next look sees everything again.
        for id in 0..64 {
            windows.change(abyssal_modding::windows::WidgetId(id));
        }
        found
    };
    let number = find(&mut s, Kind::Number);
    {
        let windows = lua::windows(&mut s.world).unwrap();
        let widget = windows.get(number).unwrap();
        assert_eq!((widget.value, widget.range), (10.0, [0.0, 10.0]));
        assert_eq!(
            widget.place.relative,
            [0.5, 0.1],
            "its button is not itself"
        );
    }
    lua::widget_used(&mut s.world, number, Deed::Moved, 9.9, None);
    let list = find(&mut s, Kind::DropDown);
    lua::widget_used(&mut s.world, list, Deed::Chosen, 1.0, None);
    let line = find(&mut s, Kind::TextBox);
    lua::widget_used(&mut s.world, line, Deed::Focused, 0.0, None);
    lua::widget_used(&mut s.world, line, Deed::Typed, 0.0, Some("ab".to_owned()));
    lua::widget_used(&mut s.world, line, Deed::Entered, 0.0, None);
    let question = find(&mut s, Kind::MessageBox);
    let no = lua::windows(&mut s.world)
        .unwrap()
        .get(question)
        .unwrap()
        .children[1];
    lua::widget_used(&mut s.world, no, Deed::Clicked, 0.0, None);
    assert!(lua::windows(&mut s.world).unwrap().get(question).is_none());
    let lines = s.lines();
    assert!(lines[0].starts_with("number\t9.8"), "{lines:?}");
    assert_eq!(
        lines[1..],
        ["chosen\ttwo", "begins", "typed\tab", "entered", "no"]
    );
}

#[test]
fn console_commands() {
    let text = "Game.AddCommand('Hello|hi', 'greets', function(words) print('Hello', words[1], #words) end)";
    let mut s = stage("commands", &[("A/Lua/Autorun/1.lua", text)]);
    assert_eq!(lua::command_names(&s.world), ["hello", "hi"]);
    let words = ["you".to_owned(), "there".to_owned()];
    assert!(lua::command(&mut s.world, "HI", &words));
    assert!(!lua::command(&mut s.world, "other", &words));
    assert_eq!(s.lines(), ["Hello\tyou\t2"]);
}

#[test]
fn ending() {
    let mut s = stage(
        "ending",
        &[(
            "A/Lua/Autorun/1.lua",
            "Hook.Add('stop', 's', function() File.Write((...) or '', '') end)",
        )],
    );
    lua::stop(&mut s.world);
    assert!(!s.world.contains_resource::<Scripts>());
    assert!(!s.world.contains_resource::<scripting::Mods>());
    lua::update(&mut s.world, 0.1, false);
    assert_eq!(
        scripting::event(&mut s.world, "think", |_| Vec::new()),
        Arg::Nil
    );
}
