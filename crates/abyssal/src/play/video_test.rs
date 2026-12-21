// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Developer screens that run the video flows no vanilla path reaches yet,
//! in place of the main menu: the tutorial video panel (`play
//! --video-panel <FILE>`, `video-playback.md` §9) and the Home & Harbor
//! ending (`play --dlc-ending-test [FILE]`, §8). They end the program when
//! the flow ends and log how it ended.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use abyssal_l10n::TextStore;
use abyssal_ui::hud::events::video_panel::{PanelEnd, PanelText, VideoPanel, panel_layout};
use abyssal_ui::screens::dlc_ending::{DLC_ENDING_VIDEO, DlcEndingPhase, DlcEndingVideo};
use abyssal_ui::{InputEvent, Key, MouseButton, Ui, UiDrawList, UiResources};
use crossbeam_channel::TryRecvError;

use super::UserEvent;
use super::flow::Screens;
use super::render::Frame;
use super::video::{ClientVideo, Videos};

/// Which flow to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoTest {
    /// The tutorial panel with this video (absolute, or relative to the
    /// game folder); `text` = the autoplay layout (text frame and OK)
    /// instead of the Back button.
    Panel {
        /// The video.
        path: PathBuf,
        /// Autoplay layout.
        text: bool,
    },
    /// The DLC ending screen's video part; `None` = the Home & Harbor
    /// package's own video.
    DlcEnding(Option<PathBuf>),
}

/// Runs the test screen until its flow ends or the window closes.
pub fn run(mut screens: Screens, test: VideoTest, closing: &Arc<AtomicBool>) {
    let result = run_inner(&mut screens, &test, closing);
    let _ = screens
        .proxy
        .send_event(UserEvent::Exit(result.err().map(|e| format!("{e:#}"))));
}

fn run_inner(
    screens: &mut Screens,
    test: &VideoTest,
    closing: &Arc<AtomicBool>,
) -> anyhow::Result<()> {
    let content = &screens.content;
    let own = abyssal_l10n::fluent::Localizer::new(screens.settings.language.as_deref());
    let language = own.language().original.to_owned();
    let texts = TextStore::build(&content.text_files, &language);
    let text = |tag: &str| {
        texts
            .get(tag)
            .map(abyssal_l10n::unescape)
            .unwrap_or_else(|| tag.to_owned())
    };
    let g = &screens.settings.graphics;
    let mut ui = Ui::new(
        UiResources {
            styles: Arc::new(content.styles.clone()),
            fonts: Arc::new(content.fonts.clone()),
            install_root: Arc::from(content.install_root.as_path()),
            language,
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        },
        screens.size,
    )?;
    let root = content.install_root.clone();
    let mut videos = Videos::new(screens.settings.language.as_deref());
    let rate = screens.rate_hz.clone();
    let mut panel: Option<VideoPanel<ClientVideo>> = None;
    let mut panel_path = PathBuf::new();
    let mut dlc: Option<(DlcEndingVideo<ClientVideo>, PathBuf)> = None;
    match test {
        VideoTest::Panel {
            path,
            text: with_text,
        } => {
            let path = root.join(path);
            panel_path.clone_from(&path);
            let Some(video) = videos.open_panel_video(&path) else {
                tracing::info!("video panel: no video; stopped at once, the stop callback runs");
                return Ok(());
            };
            let file = path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            let panel_text = with_text.then(|| PanelText {
                title: file.clone(),
                body: path.display().to_string(),
                objective_title: text("Tutorial.NewObjective"),
                objective_text: file,
            });
            panel = Some(VideoPanel::new(Some(video), panel_text));
        }
        VideoTest::DlcEnding(path) => {
            let path = path.as_ref().map_or_else(
                || root.join("DLC/Home & Harbor").join(DLC_ENDING_VIDEO),
                |p| root.join(p),
            );
            dlc = Some((DlcEndingVideo::new(), path));
        }
    }
    let mut mouse = [0.0f32; 2];
    let mut clicked = false;
    let mut escape = false;
    let mut last = Instant::now();
    let mut next = Instant::now();
    loop {
        if closing.load(Ordering::Relaxed) {
            return Ok(());
        }
        loop {
            match screens.input.try_recv() {
                Ok(InputEvent::Resized(w, h)) if w > 0 && h > 0 => {
                    screens.size = (w, h);
                    ui.resize(screens.size);
                }
                Ok(InputEvent::PointerMoved(p)) => mouse = p,
                Ok(InputEvent::Button {
                    button: MouseButton::Left,
                    pressed: false,
                }) => clicked = true,
                Ok(InputEvent::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                }) => escape = true,
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f64();
        last = now;
        let mut list = UiDrawList::new(screens.size);
        let mut sources = Vec::new();
        if let Some(p) = panel.as_mut() {
            // §9: the panel's video loops every tick; one that cannot be
            // played leaves a black area, reported once.
            if let Some(reason) = p.tick() {
                tracing::error!(
                    "{}",
                    videos.message(
                        "video-open-failed",
                        &[
                            ("path", &panel_path.display().to_string()),
                            ("reason", &reason)
                        ]
                    )
                );
            }
            let g = ui.scale().scale;
            let (blocks, height) = p.wrap_text(&mut ui, (screens.size.0 as f32 * 0.55) as i32);
            let layout = panel_layout(screens.size, g, p.text().is_some(), height);
            let end = if escape {
                Some(p.escape())
            } else if clicked {
                p.click(&layout, mouse)
            } else {
                None
            };
            if let Some(end) = end {
                match end {
                    PanelEnd::WithCallback => {
                        tracing::info!("video panel closed by its button: the stop callback runs");
                    }
                    PanelEnd::WithoutCallback => {
                        tracing::info!("video panel stopped by Escape: no stop callback");
                    }
                }
                videos.service(screens.sound.as_ref().and_then(|s| s.engine()));
                return Ok(());
            }
            let label = if p.text().is_some() {
                text("OK")
            } else {
                text("Back")
            };
            p.draw(
                &mut ui,
                &mut list,
                &layout,
                &blocks,
                &label,
                layout.button.contains(mouse),
            );
            if let Some(v) = p.video() {
                videos.report(v);
                sources.extend(v.source());
            }
        }
        if let Some((screen, path)) = dlc.as_mut() {
            // A single-player ending: no running round to wait for (§8 step 2).
            let videos_ref = &mut videos;
            if let Some(reason) = screen.update(dt, false, || videos_ref.open(path.clone(), 1.0)) {
                let p = path.display().to_string();
                tracing::error!(
                    "{}",
                    videos.message("video-open-failed", &[("path", &p), ("reason", &reason)])
                );
                tracing::error!(
                    "{}",
                    videos.message("video-dlc-ending-failed", &[("path", &p)])
                );
            }
            if screen.phase() == DlcEndingPhase::AfterVideo {
                tracing::info!(
                    "DLC ending: the video is over; the ending slideshow and the credits \
                     follow (campaign end screen, not implemented yet)"
                );
                videos.service(screens.sound.as_ref().and_then(|s| s.engine()));
                return Ok(());
            }
            screen.draw(&mut list);
            sources.extend(screen.video().and_then(ClientVideo::source));
        }
        clicked = false;
        escape = false;
        videos.service(screens.sound.as_ref().and_then(|s| s.engine()));
        screens.frames.write(Frame {
            ui: list,
            world: None,
            loading: false,
            videos: sources,
        });
        next += rate.tick();
        let now = Instant::now();
        match next.checked_duration_since(now) {
            Some(w) => std::thread::sleep(w),
            None => next = now,
        }
    }
}
