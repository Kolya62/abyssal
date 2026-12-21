// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The (obsolete) tutorial video panel: a framed 16:9 video at 55 % of the
//! screen width over a dark backdrop, with either a text frame and an OK
//! button (autoplay segments) or a Back button; the video loops until the
//! panel is closed.
//! Rules: `docs/specs/video-playback.md` §9, `docs/specs/tutorial-runtime.md`
//! §4.6 (layout, buttons, Escape).

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::rect::Rect;
use crate::screens::intro::{ScreenVideo, ScreenVideoState};
use crate::style::State;
use crate::ui::Ui;

use super::{RichText, draw_style_all, rich_block, wrap_rich};

/// Matches original behaviour: the video is 55 % of the screen width.
pub const VIDEO_WIDTH: f32 = 0.55;
/// Matches original behaviour: frame border 20 × GUI scale.
pub const BORDER: f32 = 20.0;
/// Matches original behaviour: OK button 120 × 30 × GUI scale.
pub const BUTTON: [f32; 2] = [120.0, 30.0];
/// Matches original behaviour: backdrop black at alpha 0.8.
pub const BACKDROP_ALPHA: f32 = 0.8;
/// Matches original behaviour: title colour (253, 174, 0).
pub const TITLE_COLOR: Color = Color::rgba(253, 174, 0, 255);
/// Matches original behaviour: objective text colour (4, 180, 108).
pub const OBJECTIVE_COLOR: Color = Color::rgba(4, 180, 108, 255);

/// The texts of an autoplay segment's panel (already resolved).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PanelText {
    /// Title (the segment id's text).
    pub title: String,
    /// Body text.
    pub body: String,
    /// `Tutorial.NewObjective`.
    pub objective_title: String,
    /// The objective's text.
    pub objective_text: String,
}

/// One wrapped text block of the panel and how it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelBlock {
    /// The wrapped text.
    pub text: RichText,
    /// Its colour.
    pub color: Color,
    /// Its font slot.
    pub font: &'static str,
}

/// How the panel ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelEnd {
    /// OK or Back: the stop callback runs.
    WithCallback,
    /// Escape: stopped without the callback (`pause-menu.md` §2 case 5).
    WithoutCallback,
}

/// Where the panel looks for a segment's `VideoFile`, relative to the game
/// folder: the folder part and the file name joined **without** a
/// separator, so only a bare file name can be found
/// (`tutorial-runtime.md` §4.6).
// Matches original behaviour: the folder and file name are concatenated.
pub fn segment_video_path(video_file: &str) -> String {
    match video_file.rfind(['/', '\\']) {
        Some(i) => format!("{}{}", &video_file[..i], &video_file[i + 1..]),
        None => video_file.to_owned(),
    }
}

/// Rectangles of the panel (screen pixels).
#[derive(Debug, Clone, PartialEq)]
pub struct PanelLayout {
    /// The video frame (`InnerFrame`).
    pub frame: Rect,
    /// The video inside it.
    pub video: Rect,
    /// The text frame below (autoplay only).
    pub text_frame: Option<Rect>,
    /// The OK (text) or Back button.
    pub button: Rect,
}

/// Lays the panel out on a `screen` with GUI scale `g`; `text_height` is
/// the wrapped text block's height (0 without text).
pub fn panel_layout(screen: (u32, u32), g: f32, text: bool, text_height: i32) -> PanelLayout {
    let (sw, sh) = (screen.0 as i32, screen.1 as i32);
    let vw = (screen.0 as f32 * VIDEO_WIDTH) as i32;
    let vh = (vw as f32 * 9.0 / 16.0) as i32;
    let border = (BORDER * g) as i32;
    let (fw, fh) = (vw + 2 * border, vh + 2 * border);
    let (bw, bh) = ((BUTTON[0] * g) as i32, (BUTTON[1] * g) as i32);
    let text_h = if text {
        text_height + bh + 3 * border
    } else {
        0
    };
    let x = (sw - fw) / 2;
    let y = (sh - fh - text_h) / 2;
    let frame = Rect::new(x, y, fw, fh);
    let video = Rect::new(x + border, y + border, vw, vh);
    let text_frame = text.then(|| Rect::new(x, y + fh, fw, text_h));
    let button = match text_frame {
        Some(t) => Rect::new(t.right() - border - bw, t.bottom() - border - bh, bw, bh),
        None => Rect::new(x + border, y + border, bw, bh),
    };
    PanelLayout {
        frame,
        video,
        text_frame,
        button,
    }
}

/// The tutorial video panel. `video` is `None` when the file exists but
/// could not be opened: the panel stays open with a black video area
/// (`video-playback.md` §13 item 8).
#[derive(Debug)]
pub struct VideoPanel<V> {
    video: Option<V>,
    text: Option<PanelText>,
    playing: bool,
}

impl<V: ScreenVideo> VideoPanel<V> {
    /// A panel showing `video` (it starts playing on load), with `text` for
    /// autoplay segments.
    pub fn new(video: Option<V>, text: Option<PanelText>) -> Self {
        Self {
            video,
            text,
            playing: false,
        }
    }

    /// The video, if one is open.
    pub fn video(&self) -> Option<&V> {
        self.video.as_ref()
    }

    /// The panel's texts.
    pub fn text(&self) -> Option<&PanelText> {
        self.text.as_ref()
    }

    /// One game tick (also while the game is paused by the content): a
    /// video that stopped playing starts again from the beginning (§9
    /// looping). A video that cannot be played is dropped, leaving the
    /// black area; its reason is returned once for the console.
    pub fn tick(&mut self) -> Option<String> {
        let state = self.video.as_mut().map(ScreenVideo::poll)?;
        self.playing = state == ScreenVideoState::Playing;
        match state {
            ScreenVideoState::Finished => {
                if let Some(v) = self.video.as_mut() {
                    v.restart();
                }
                None
            }
            ScreenVideoState::Failed(reason) => {
                self.video = None;
                Some(reason)
            }
            ScreenVideoState::Opening | ScreenVideoState::Playing => None,
        }
    }

    /// A click at `point`: OK or Back stops the video and asks for the stop
    /// callback.
    pub fn click(&mut self, layout: &PanelLayout, point: [f32; 2]) -> Option<PanelEnd> {
        layout.button.contains(point).then(|| {
            self.stop();
            PanelEnd::WithCallback
        })
    }

    /// Escape while the content runs: the video stops without the callback.
    pub fn escape(&mut self) -> PanelEnd {
        self.stop();
        PanelEnd::WithoutCallback
    }

    /// Stops and drops the video (picture and sound released).
    pub fn stop(&mut self) {
        self.video = None;
        self.playing = false;
    }

    /// Wraps the panel's text to the layout's width (half the video width,
    /// `tutorial-runtime.md` §4.6); returns the blocks and their height.
    pub fn wrap_text(&self, ui: &mut Ui, video_width: i32) -> (Vec<PanelBlock>, i32) {
        let Some(t) = &self.text else {
            return (Vec::new(), 0);
        };
        let text_color = paint::named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        let half = (video_width / 2).max(1);
        let mut blocks = Vec::new();
        for (font, s, width, color) in [
            ("LargeFont", &t.title, video_width, TITLE_COLOR),
            ("Font", &t.body, half, text_color),
            ("Font", &t.objective_title, video_width, text_color),
            ("Font", &t.objective_text, video_width, OBJECTIVE_COLOR),
        ] {
            if !s.trim().is_empty() {
                blocks.push(PanelBlock {
                    text: wrap_rich(ui, font, s, width),
                    color,
                    font,
                });
            }
        }
        let h = blocks.iter().map(|b| b.text.size[1]).sum();
        (blocks, h)
    }

    /// Draws the panel: backdrop, frame, the video stretched to its area
    /// (no aspect kept, §9), texts and the button labelled `button_label`.
    pub fn draw(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        layout: &PanelLayout,
        blocks: &[PanelBlock],
        button_label: &str,
        button_hover: bool,
    ) {
        let (w, h) = list.screen;
        list.rect(
            [0.0, 0.0, w as f32, h as f32],
            [0.0, 0.0, 0.0, BACKDROP_ALPHA],
        );
        draw_style_all(ui, list, "InnerFrame", State::None, layout.frame, None);
        list.rect(layout.video.to_f32(), [0.0, 0.0, 0.0, 1.0]);
        if let Some(v) = self.video.as_ref().filter(|_| self.playing) {
            list.quad(v.texture(), layout.video.to_f32(), None, [1.0; 4]);
        }
        if let Some(t) = layout.text_frame {
            draw_style_all(ui, list, "InnerFrame", State::None, t, None);
            let mut y = t.y + (BORDER * ui.scale().scale) as i32;
            for b in blocks {
                if b.font == "Font" {
                    rich_block(ui, list, &b.text, [layout.video.x, y], b.color);
                } else {
                    let origin = [
                        (layout.video.x + b.text.origin[0]) as f32,
                        (y + b.text.origin[1]) as f32,
                    ];
                    paint::text(ui, list, b.font, &b.text.wrapped, origin, b.color, 1.0);
                }
                y += b.text.size[1];
            }
        }
        let state = if button_hover {
            State::Hover
        } else {
            State::None
        };
        draw_style_all(ui, list, "GUIButton", state, layout.button, None);
        let size = paint::measure(ui, "Font", button_label);
        let b = layout.button;
        let color = paint::named(ui, "TextColorNormal", Color::WHITE);
        paint::text(
            ui,
            list,
            "Font",
            button_label,
            [
                b.x as f32 + (b.w as f32 - size[0]) / 2.0,
                b.y as f32 + (b.h as f32 - size[1]) / 2.0,
            ],
            color,
            1.0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::TextureKey;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Debug)]
    struct Fake {
        state: Rc<RefCell<ScreenVideoState>>,
        restarts: Rc<RefCell<u32>>,
    }

    impl ScreenVideo for Fake {
        fn poll(&mut self) -> ScreenVideoState {
            self.state.borrow().clone()
        }
        fn display_size(&self) -> Option<(u32, u32)> {
            Some((1280, 720))
        }
        fn texture(&self) -> TextureKey {
            TextureKey::Video(3)
        }
        fn restart(&mut self) {
            *self.restarts.borrow_mut() += 1;
            *self.state.borrow_mut() = ScreenVideoState::Playing;
        }
    }

    fn panel(
        text: bool,
    ) -> (
        VideoPanel<Fake>,
        Rc<RefCell<ScreenVideoState>>,
        Rc<RefCell<u32>>,
    ) {
        let state = Rc::new(RefCell::new(ScreenVideoState::Playing));
        let restarts = Rc::new(RefCell::new(0));
        let fake = Fake {
            state: Rc::clone(&state),
            restarts: Rc::clone(&restarts),
        };
        let text = text.then(PanelText::default);
        (VideoPanel::new(Some(fake), text), state, restarts)
    }

    #[test]
    fn video_loops_when_it_stops() {
        let (mut p, state, restarts) = panel(false);
        assert!(p.tick().is_none());
        *state.borrow_mut() = ScreenVideoState::Finished;
        p.tick();
        assert_eq!(*restarts.borrow(), 1);
        assert_eq!(*state.borrow(), ScreenVideoState::Playing);
        p.tick();
        assert_eq!(*restarts.borrow(), 1);
    }

    #[test]
    fn ok_runs_the_callback_escape_does_not() {
        let layout = panel_layout((1920, 1080), 1.0, true, 100);
        let (mut p, ..) = panel(true);
        let b = layout.button;
        let inside = [b.x as f32 + 1.0, b.y as f32 + 1.0];
        assert_eq!(p.click(&layout, [0.0, 0.0]), None);
        assert!(p.video().is_some());
        assert_eq!(p.click(&layout, inside), Some(PanelEnd::WithCallback));
        assert!(p.video().is_none());
        let (mut p, ..) = panel(true);
        assert_eq!(p.escape(), PanelEnd::WithoutCallback);
        assert!(p.video().is_none());
    }

    #[test]
    fn unplayable_video_leaves_a_black_area() {
        let (mut p, state, _) = panel(false);
        *state.borrow_mut() = ScreenVideoState::Failed("not a WebM/Matroska file".into());
        assert_eq!(p.tick().as_deref(), Some("not a WebM/Matroska file"));
        assert!(p.video().is_none());
        // Reported once; the panel stays open.
        assert!(p.tick().is_none());
        let empty: VideoPanel<Fake> = VideoPanel::new(None, None);
        assert!(empty.video().is_none());
    }

    #[test]
    fn segment_path_quirk() {
        assert_eq!(segment_video_path("x.webm"), "x.webm");
        assert_eq!(
            segment_video_path("Content/Tutorials/x.webm"),
            "Content/Tutorialsx.webm"
        );
        assert_eq!(segment_video_path("Mods\\a\\v.webm"), "Mods\\av.webm");
    }

    #[test]
    fn layout_sizes() {
        // 1920 wide, scale 1: video 1056 × 594, frame + 40.
        let l = panel_layout((1920, 1080), 1.0, false, 0);
        assert_eq!(l.video, Rect::new(432, 243, 1056, 594));
        assert_eq!(l.frame, Rect::new(412, 223, 1096, 634));
        assert!(l.text_frame.is_none());
        // Back button at the video frame's top left.
        assert_eq!(l.button, Rect::new(432, 243, 120, 30));
        // With text: a text frame below, OK at its bottom right.
        let l = panel_layout((1920, 1080), 1.0, true, 100);
        let t = l.text_frame.expect("text frame");
        assert_eq!(t.y, l.frame.bottom());
        assert_eq!(t.h, 100 + 30 + 60);
        assert_eq!(l.button.right(), t.right() - 20);
        assert_eq!(l.button.bottom(), t.bottom() - 20);
    }
}
