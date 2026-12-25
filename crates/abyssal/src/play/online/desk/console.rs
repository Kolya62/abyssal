// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The debug console over the list of servers and the lobby; on a server its lines go there.
//!
//! Rules: `docs/specs/debug-console.md`, `docs/specs/net-admin.md` §7.

use abyssal_ui::UiSound;
use abyssal_ui::console::window::ConsoleWindow;

use super::*;
use crate::play::console::{self, ItemEntry, Overlay};

/// The console and what its commands need without a round.
pub(super) struct DeskConsole {
    window: ConsoleWindow,
    overlay: Overlay,
    items: Vec<ItemEntry>,
    /// The names of items and of commands, to complete what is typed.
    choices: [Vec<String>; 2],
}

impl DeskConsole {
    pub fn new(screens: &Screens, language: &str, texts: &TextStore) -> anyhow::Result<Self> {
        let (content, settings, size) = (&screens.content, &screens.settings, screens.size);
        let feed = &screens.console_feed;
        let window = console::build(content, settings, language, size, false, feed)?;
        let root = &content.install_root;
        let mut overlay = Overlay::new(&content.fonts, language, size, settings, root);
        feed.recall_overlay(&mut overlay);
        let items = console::item_list(content, texts);
        let names = items
            .iter()
            .flat_map(|i| [i.name.clone(), i.identifier.clone()]);
        let commands = window.core.commands().iter();
        let commands = commands.map(|c| c.primary().to_owned()).collect();
        let choices = [names.collect(), commands];
        Ok(Self {
            window,
            overlay,
            items,
            choices,
        })
    }

    /// True if the event was the console's.
    pub fn event(&mut self, event: &InputEvent) -> bool {
        self.window.event(event)
    }

    /// One frame: what was typed is run. Returns the sounds of the window.
    pub fn frame(
        &mut self,
        screens: &mut Screens,
        link: Option<&mut Link>,
        dt: f32,
        typing: bool,
    ) -> Vec<UiSound> {
        self.overlay.frame(dt);
        console::drain(&mut self.window, screens.console_feed.log.as_ref());
        self.window.core.clear_pause();
        self.window.core.set_remote(link.is_some());
        let [items, commands] = &self.choices;
        let lists = |command: &str| match command {
            "spawnitem" | "give" => Some(vec![items.clone()]),
            "help" => Some(vec![commands.clone()]),
            _ => None,
        };
        let out = self.window.update(dt, typing, &lists);
        if let Some(link) = link {
            link.console(&mut self.window.core, &out.invocations, [0.0; 2]);
        }
        for inv in &out.invocations {
            console::run_menu(
                &mut self.window,
                &mut self.overlay,
                inv,
                &self.items,
                &mut screens.settings,
                &screens.settings_path,
            );
        }
        out.sounds
    }

    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.overlay.draw(list);
        self.window.draw(list);
    }

    /// The next screen's console goes on where this one ends.
    pub fn keep(&self, screens: &Screens) {
        screens.console_feed.keep(&self.window.core, &self.overlay);
    }
}
