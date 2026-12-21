// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The video part of the Home & Harbor ending screen, as an API the
//! campaign calls once the DLC support exists: wait, play the ending video
//! letterboxed with no skip and no cursor, then hand over to the slideshow.
//! Rules: `docs/specs/video-playback.md` §8 (steps 1–6).

use crate::draw::UiDrawList;
use crate::screens::intro::{ScreenVideo, ScreenVideoState, draw_black, draw_letterboxed};

/// The video, relative to the Home & Harbor package's own folder (§8 step 3).
// Matches original behaviour: the ending screen's video path.
pub const DLC_ENDING_VIDEO: &str = "Content/Video/DLC_end_video.webm";

/// A multiplayer client whose round still runs starts the video after at
/// most this many seconds (§8 step 2).
// Matches original behaviour: 15 s wait limit of the ending screen.
pub const CLIENT_WAIT_LIMIT: f64 = 15.0;

/// Where the ending screen is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlcEndingPhase {
    /// Black screen until the video may start (§8 step 2).
    Waiting,
    /// The video plays (§8 step 4).
    Video,
    /// The video finished or failed: the slideshow and credits run (§8
    /// step 5, the caller's part).
    AfterVideo,
}

/// The video part of the DLC ending screen. Created when the screen is
/// selected (§8 step 1); dropping it on deselection disposes the video
/// (§8 step 6).
#[derive(Debug)]
pub struct DlcEndingVideo<V> {
    phase: DlcEndingPhase,
    waited: f64,
    video: Option<V>,
    playing: bool,
}

impl<V> Default for DlcEndingVideo<V> {
    fn default() -> Self {
        Self {
            phase: DlcEndingPhase::Waiting,
            waited: 0.0,
            video: None,
            playing: false,
        }
    }
}

impl<V: ScreenVideo> DlcEndingVideo<V> {
    /// The screen was selected: "video started" false, wait timer 0.
    pub fn new() -> Self {
        Self::default()
    }

    /// The phase.
    pub fn phase(&self) -> DlcEndingPhase {
        self.phase
    }

    /// One update of `dt` seconds. `client_round_running`: this is a
    /// multiplayer client whose round has not ended yet. `open` opens the
    /// video (§8 step 3). Returns the failure reason when the video could
    /// not be played (the caller reports `video-dlc-ending-failed`); the
    /// screen then continues as if it had finished.
    pub fn update(
        &mut self,
        dt: f64,
        client_round_running: bool,
        open: impl FnOnce() -> V,
    ) -> Option<String> {
        match self.phase {
            DlcEndingPhase::Waiting => {
                self.waited += dt.max(0.0);
                if !client_round_running || self.waited >= CLIENT_WAIT_LIMIT {
                    self.video = Some(open());
                    self.phase = DlcEndingPhase::Video;
                    return self.poll_video();
                }
                None
            }
            DlcEndingPhase::Video => self.poll_video(),
            DlcEndingPhase::AfterVideo => None,
        }
    }

    fn poll_video(&mut self) -> Option<String> {
        let state = self.video.as_mut().map(ScreenVideo::poll)?;
        self.playing = state == ScreenVideoState::Playing;
        match state {
            ScreenVideoState::Opening | ScreenVideoState::Playing => None,
            ScreenVideoState::Finished => {
                self.finish();
                None
            }
            ScreenVideoState::Failed(reason) => {
                self.finish();
                Some(reason)
            }
        }
    }

    fn finish(&mut self) {
        self.phase = DlcEndingPhase::AfterVideo;
        self.video = None;
        self.playing = false;
    }

    /// The video while it is open.
    pub fn video(&self) -> Option<&V> {
        self.video.as_ref()
    }

    /// The GUI cursor is hidden until the video is over (§8 step 4).
    pub fn cursor_visible(&self) -> bool {
        self.phase == DlcEndingPhase::AfterVideo
    }

    /// Draws the waiting and video phases: black, and the picture
    /// letterboxed as the intros (§7.3 step 2). Draws nothing afterwards.
    pub fn draw(&self, list: &mut UiDrawList) {
        if self.phase == DlcEndingPhase::AfterVideo {
            return;
        }
        draw_black(list);
        if let Some(video) = self.video.as_ref().filter(|_| self.playing) {
            draw_letterboxed(list, video);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::TextureKey;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Debug)]
    struct Fake(Rc<RefCell<ScreenVideoState>>);

    impl ScreenVideo for Fake {
        fn poll(&mut self) -> ScreenVideoState {
            self.0.borrow().clone()
        }
        fn display_size(&self) -> Option<(u32, u32)> {
            Some((1920, 1080))
        }
        fn texture(&self) -> TextureKey {
            TextureKey::Video(9)
        }
    }

    fn state(s: ScreenVideoState) -> Rc<RefCell<ScreenVideoState>> {
        Rc::new(RefCell::new(s))
    }

    #[test]
    fn single_player_starts_on_the_first_update() {
        let s = state(ScreenVideoState::Playing);
        let mut screen = DlcEndingVideo::new();
        assert!(
            screen
                .update(1.0 / 60.0, false, || Fake(Rc::clone(&s)))
                .is_none()
        );
        assert_eq!(screen.phase(), DlcEndingPhase::Video);
        assert!(!screen.cursor_visible());
        let mut list = UiDrawList::new((1920, 1080));
        screen.draw(&mut list);
        assert_eq!(list.cmds.len(), 2);
        *s.borrow_mut() = ScreenVideoState::Finished;
        screen.update(1.0 / 60.0, false, || unreachable!());
        assert_eq!(screen.phase(), DlcEndingPhase::AfterVideo);
        assert!(screen.cursor_visible());
        let mut list = UiDrawList::new((1920, 1080));
        screen.draw(&mut list);
        assert!(list.cmds.is_empty());
    }

    #[test]
    fn client_waits_for_the_round_or_fifteen_seconds() {
        let s = state(ScreenVideoState::Playing);
        let mut screen = DlcEndingVideo::new();
        for _ in 0..14 {
            screen.update(1.0, true, || Fake(Rc::clone(&s)));
            assert_eq!(screen.phase(), DlcEndingPhase::Waiting);
        }
        screen.update(1.0, true, || Fake(Rc::clone(&s)));
        assert_eq!(screen.phase(), DlcEndingPhase::Video);
        // The round ending earlier starts it at once.
        let mut screen = DlcEndingVideo::new();
        screen.update(1.0, true, || Fake(Rc::clone(&s)));
        screen.update(1.0, false, || Fake(Rc::clone(&s)));
        assert_eq!(screen.phase(), DlcEndingPhase::Video);
    }

    #[test]
    fn failed_open_goes_to_the_slideshow() {
        let s = state(ScreenVideoState::Failed("file not found".into()));
        let mut screen = DlcEndingVideo::new();
        let failure = screen.update(0.1, false, || Fake(Rc::clone(&s)));
        assert_eq!(failure.as_deref(), Some("file not found"));
        assert_eq!(screen.phase(), DlcEndingPhase::AfterVideo);
    }
}
