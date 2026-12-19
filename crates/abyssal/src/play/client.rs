// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client thread: owns the GUI, updates it at the display's refresh rate
//! and publishes a draw list after every update. The simulation, once it
//! exists, steps at the original's fixed 60 Hz inside this loop
//! (`docs/adr/0005-client-threads-and-ui-draw-lists.md`).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_config::Settings;
use abyssal_l10n::TextStore;
use abyssal_l10n::fluent::Localizer;
use abyssal_ui::screens::main_menu::{MainMenu, MenuAction, MenuTexts};
use abyssal_ui::{InputEvent, Ui, UiDrawList, UiResources};
use crossbeam_channel::{Receiver, TryRecvError};
use winit::event_loop::EventLoopProxy;

use super::{Content, UserEvent};

/// Game texts of the active language plus abyssal's own strings.
struct Texts {
    game: TextStore,
    own: Localizer,
}

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        self.game
            .get(key)
            .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
    }

    fn own(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.own.tr_args(key, args)
    }
}

/// Runs until the main thread drops its sender or the GUI asks to quit.
/// `rate_hz` is how often the GUI updates (the display's refresh rate).
pub fn run(
    content: Content,
    settings: Settings,
    size: (u32, u32),
    rate_hz: u32,
    input: Receiver<InputEvent>,
    mut frames: triple_buffer::Input<UiDrawList>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let result = (|| -> anyhow::Result<()> {
        let tick = Duration::from_secs_f64(1.0 / f64::from(rate_hz.max(1)));
        let own = Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        let texts = Texts {
            game: TextStore::build(&content.text_files, &language),
            own,
        };
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::new(content.styles),
            fonts: Arc::new(content.fonts),
            install_root: Arc::from(Path::new(&content.install_root)),
            language,
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let mut ui = Ui::new(resources, size)?;
        let build = |ui: &mut Ui| {
            ui.clear();
            MainMenu::build(
                ui,
                &texts,
                abyssal_core::ENGINE_VERSION,
                &abyssal_core::version::SUPPORTED_GAME_VERSIONS[0].to_string(),
            )
        };
        let mut menu = build(&mut ui);
        let mut next = Instant::now();
        let mut last = Instant::now();
        loop {
            loop {
                match input.try_recv() {
                    Ok(InputEvent::Resized(w, h)) if (w, h) != ui.screen() && w > 0 && h > 0 => {
                        // Screens rebuild on a resolution change
                        // (`main-menu.md` §7).
                        let panel = menu.panel();
                        ui.resize((w, h));
                        menu = build(&mut ui);
                        let mut ignored = Vec::new();
                        menu.select(&mut ui, panel, &mut ignored);
                    }
                    Ok(InputEvent::Barrier) => break,
                    Ok(event) => ui.input(&event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32();
            last = now;
            let events = ui.update(dt);
            for action in menu.update(&mut ui, &events, dt) {
                match action {
                    MenuAction::Quit => return Ok(()),
                    MenuAction::OpenLink(url) => {
                        tracing::info!("open link {url}: not implemented yet")
                    }
                    MenuAction::OpenSettings(_) | MenuAction::CloseSettings => {}
                }
            }
            // Sounds are played once the audio engine exists.
            ui.take_sounds();
            let mut list = UiDrawList::new(ui.screen());
            menu.draw_background(&mut ui, &mut list);
            ui.draw(&mut list);
            frames.write(list);

            next += tick;
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                // Fell behind (e.g. suspended): do not try to catch up.
                None => next = now,
            }
        }
    })();
    let _ = proxy.send_event(UserEvent::Exit(result.err().map(|e| format!("{e:#}"))));
}
