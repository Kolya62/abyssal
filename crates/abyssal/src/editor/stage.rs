// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the submarine editor and the character editor have in common: the
//! loop with the pause menu over them, and words over everything.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use abyssal_render::world::WorldFrame;
use abyssal_ui::{InputEvent, Key, Ui, UiDrawList};
use crossbeam_channel::TryRecvError;

use crate::play::flow::Screens;
use crate::play::render::Frame;
use crate::play::sound::SoundSystem;
use crate::view::pause::PauseView;

/// An editor.
pub trait Stage {
    /// One event of the window.
    fn event(&mut self, ev: &InputEvent);
    /// Escape: closes what is open. Whether there was something.
    fn escape(&mut self) -> bool;
    /// One frame. `blocked`: the pause menu has the mouse and the keys.
    fn update(&mut self, dt: f32, blocked: bool);
    /// Its interface.
    fn ui(&mut self) -> &mut Ui;
    /// Whether it is to be left.
    fn end(&mut self) -> bool;
    /// Draws everything over the world.
    fn draw(&mut self, list: &mut UiDrawList);
    /// Draws the world.
    fn world(&mut self, aberration: bool) -> WorldFrame;
}

/// How a stage ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The window closed or the player quit the game.
    Closed,
    /// The player left for the main menu by the pause menu.
    Quit,
    /// The stage said so.
    Left,
}

/// Runs an editor with its music until it is left.
pub fn run(screens: &mut Screens, stage: &mut dyn Stage, closing: &AtomicBool) -> End {
    let mut sound = screens.sound.take().unwrap_or_else(|| {
        let mut audio = screens.settings.audio.clone();
        SoundSystem::start(&mut audio, screens.content.sounds.clone())
    });
    sound.force_music("editor", None);
    let end = show(screens, &mut sound, stage, closing);
    sound.release_music();
    screens.sound = Some(sound);
    end
}

fn show(
    screens: &mut Screens,
    sound: &mut SoundSystem,
    stage: &mut dyn Stage,
    closing: &AtomicBool,
) -> End {
    let pause = PauseView::for_editor(
        &screens.content,
        &screens.settings,
        Some(screens.settings_path.clone()),
        screens.system.clone(),
        screens.size,
    );
    let mut pause = match pause {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("the pause menu: {e:#}");
            return End::Quit;
        }
    };
    if let Some(ev) = screens.input.pointer() {
        stage.event(&ev);
        pause.event(&ev);
    }
    let rate = screens.rate_hz.clone();
    let (mut last, mut next) = (Instant::now(), Instant::now());
    loop {
        if closing.load(Ordering::Relaxed) {
            return End::Closed;
        }
        loop {
            match screens.input.try_recv() {
                Ok(InputEvent::Barrier) => break,
                Ok(ev) => {
                    let covered = pause.captures(&ev);
                    pause.event(&ev);
                    if let InputEvent::Resized(w, h) = ev
                        && w > 0
                        && h > 0
                    {
                        screens.size = (w, h);
                    }
                    if !covered || matches!(ev, InputEvent::PointerMoved(_)) {
                        stage.event(&ev);
                    }
                    if is_escape(&ev) {
                        if pause.blocks_input() {
                            pause.escape(false);
                        } else if !stage.escape() {
                            pause.toggle();
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return End::Closed,
            }
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;
        let frame = pause.update(dt, sound, &screens.proxy);
        sound.update(dt);
        if frame.quit_game {
            let _ = screens.proxy.send_event(crate::play::UserEvent::Exit(None));
            return End::Closed;
        }
        let blocked = pause.blocks_input();
        stage.update(dt, blocked);
        for s in stage.ui().take_sounds() {
            sound.play_ui(s);
        }
        if frame.quit_to_menu || stage.end() {
            screens.settings = pause.settings().clone();
            return if frame.quit_to_menu {
                End::Quit
            } else {
                End::Left
            };
        }
        let list = picture(stage, &mut pause, screens.size);
        screens.frames.write(Frame {
            ui: list,
            world: Some(stage.world(screens.settings.graphics.chromatic_aberration)),
            loading: false,
            videos: Vec::new(),
        });
        next += rate.tick();
        let now = Instant::now();
        match next.checked_duration_since(now) {
            Some(w) => std::thread::sleep(w),
            None => next = now,
        }
    }
}

/// The interface of a frame. The one cursor comes last, over all words: the system's own is hidden, so without it the
/// mouse cannot be seen.
pub fn picture(stage: &mut dyn Stage, pause: &mut PauseView, size: (u32, u32)) -> UiDrawList {
    let mut list = UiDrawList::new(size);
    stage.draw(&mut list);
    if pause.blocks_input() {
        pause.draw(&mut list);
        pause.draw_cursor(&mut list);
    } else {
        stage.ui().draw_cursor_layer(&mut list);
    }
    list
}

/// Whether Escape was pressed, whatever its place on the keyboard.
fn is_escape(ev: &InputEvent) -> bool {
    matches!(
        ev,
        InputEvent::Key {
            key: Key::Escape,
            pressed: true,
            repeat: false,
            ..
        }
    )
}

/// Words over everything: the font's slot, the text, the middle, the colour, and how much of it is left.
pub type Words = (&'static str, String, [f32; 2], [f32; 3], f32);

/// Draws words with a shadow.
pub fn draw_words(ui: &mut Ui, list: &mut UiDrawList, screen: (u32, u32), words: Vec<Words>) {
    for (slot, text, [x, y], [r, g, b], alpha) in words {
        let Some(font) = ui.font(slot) else {
            continue;
        };
        let size = { ui.text_renderer().measure(&font, &text) }.unwrap_or_default();
        // A long path has lines of its own.
        let scale = (screen.0 as f32 * 0.9 / size.0.max(1.0)).min(1.0);
        let origin = [x - size.0 * scale / 2.0, y - size.1 * scale / 2.0];
        for (offset, color) in [
            (2.0, [0.0, 0.0, 0.0, alpha.min(1.0)]),
            (0.0, [r, g, b, alpha.min(1.0)]),
        ] {
            list.cmds.push(abyssal_ui::DrawCmd::Text {
                font: Arc::clone(&font),
                text: text.clone(),
                origin: origin.map(|v| (v + offset).round()),
                color,
                scale,
                align: abyssal_font::LineAlign::Left,
                colors: None,
            });
        }
    }
}
