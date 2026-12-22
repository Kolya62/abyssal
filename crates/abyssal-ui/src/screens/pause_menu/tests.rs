// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pause menu tests with hand-written fixtures (pause-menu.md §14).

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::input::MouseButton;
use crate::rect::Rect;
use crate::style::{StyleRegistry, StyleSource};

struct Keys;

impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        key.to_owned()
    }
    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

const STYLE: &str = r#"<style>
  <GUIButton color="255,255,255,255">
    <Size maxresolution="1280,800" height="35"/>
    <Size maxresolution="1920,1080" height="37"/>
    <Size height="3.4vh"/>
  </GUIButton>
  <GUIFrame color="255,255,255,255"/>
  <GUIBackgroundBlocker color="0,0,0,200"/>
</style>"#;

fn styles() -> StyleRegistry {
    let doc = abyssal_xml::Document::parse(STYLE).expect("style fixture");
    let resolve = |_: &str| -> Option<PathBuf> { None };
    StyleRegistry::build(&[StyleSource {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }])
}

const TEST_MODE: MenuContext = MenuContext {
    screen: MenuScreen::Game,
    session: Some(SessionMode::Test { editor: false }),
};

fn menu(w: u32, h: u32, context: MenuContext) -> PauseMenu {
    let res = UiResources {
        styles: Arc::new(styles()),
        fonts: Arc::new(HashMap::default()),
        install_root: Arc::from(Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    PauseMenu::new(res, (w, h), context).expect("menu")
}

/// The original's entries (Abyssal's extra "Quit Game" left out; it has
/// its own test).
fn list(ctx: MenuContext) -> Vec<Entry> {
    entries(&ctx)
        .iter()
        .map(|s| s.entry)
        .filter(|e| *e != Entry::QuitGame)
        .collect()
}

#[test]
fn quit_game_is_always_last_and_asks_first() {
    for ctx in [
        TEST_MODE,
        game(SessionMode::Other),
        game(SessionMode::SinglePlayerCampaign {
            friendly_outpost: true,
            crew_dead: false,
            saving_disallowed: false,
        }),
    ] {
        let all = entries(&ctx);
        let last = all.last().expect("entries");
        assert_eq!(last.entry, Entry::QuitGame);
        assert_eq!(last.text, "own:pause-menu-quit-game");
        assert!(last.verification.is_some());
    }
}

fn game(session: SessionMode) -> MenuContext {
    MenuContext {
        screen: MenuScreen::Game,
        session: Some(session),
    }
}

/// Clicks the centre of `r`: move, press and release in separate updates.
fn click(m: &mut PauseMenu, r: Rect) -> PauseOutput {
    let p = [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32];
    m.event(&InputEvent::PointerMoved(p), &Keys);
    m.update(0.016, &Keys);
    m.event(
        &InputEvent::Button {
            button: MouseButton::Left,
            pressed: true,
        },
        &Keys,
    );
    m.update(0.016, &Keys);
    m.event(
        &InputEvent::Button {
            button: MouseButton::Left,
            pressed: false,
        },
        &Keys,
    );
    m.update(0.016, &Keys)
}

fn press(m: &mut PauseMenu, entry: Entry) -> PauseOutput {
    let r = button(m, entry);
    click(m, r)
}

fn button(m: &PauseMenu, entry: Entry) -> Rect {
    m.buttons()
        .into_iter()
        .find(|(e, _)| *e == entry)
        .map(|(_, r)| r)
        .expect("entry present")
}

// ---- §6.1 entries per mode ------------------------------------------------

#[test]
fn single_player_campaign_entries() {
    use Entry::*;
    let outpost = game(SessionMode::SinglePlayerCampaign {
        friendly_outpost: true,
        crew_dead: false,
        saving_disallowed: false,
    });
    assert_eq!(list(outpost), [Resume, Settings, Retry, SaveQuit, Quit]);
    for (friendly_outpost, crew_dead, saving_disallowed) in [
        (false, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        let ctx = game(SessionMode::SinglePlayerCampaign {
            friendly_outpost,
            crew_dead,
            saving_disallowed,
        });
        assert_eq!(list(ctx), [Resume, Settings, Retry, Quit]);
    }
    let specs = entries(&outpost);
    assert_eq!(specs[2].verification, Some("PauseMenuRetryVerification"));
    assert_eq!(
        specs[3].verification,
        Some("PauseMenuSaveAndReturnToMainMenuVerification")
    );
    assert_eq!(specs[4].text, "PauseMenuQuit");
    assert_eq!(specs[4].verification, Some("PauseMenuQuitVerification"));
    assert!(specs.iter().all(|s| !s.red));
}

#[test]
fn test_mode_entries() {
    use Entry::*;
    let with_editor = game(SessionMode::Test { editor: true });
    assert_eq!(list(with_editor), [Resume, Settings, ReturnToEditor, Quit]);
    let specs = entries(&with_editor);
    assert_eq!(specs[2].text, "PauseMenuReturnToEditor");
    assert_eq!(specs[2].verification, None);
    // Abyssal's `play --sub`: no editor to return to (§12, D2).
    assert_eq!(list(TEST_MODE), [Resume, Settings, Quit]);
    assert_eq!(
        entries(&TEST_MODE)[2].verification,
        Some("PauseMenuQuitVerification")
    );
}

#[test]
fn tutorial_editor_and_lobby_entries() {
    use Entry::*;
    assert_eq!(list(game(SessionMode::Other)), [Resume, Settings, Quit]);
    let editor = MenuContext {
        screen: MenuScreen::SubEditor,
        session: None,
    };
    assert_eq!(list(editor), [Resume, Settings, Quit]);
    assert_eq!(
        entries(&editor)[2].verification,
        Some("PauseMenuQuitVerificationEditor")
    );
    let lobby = MenuContext {
        screen: MenuScreen::Other,
        session: None,
    };
    assert_eq!(entries(&lobby)[2].verification, None);
    // A session on another screen (round summary): no mode entries, but
    // the session's verification.
    let summary = MenuContext {
        screen: MenuScreen::Other,
        session: Some(SessionMode::Test { editor: true }),
    };
    assert_eq!(list(summary), [Resume, Settings, Quit]);
    assert_eq!(
        entries(&summary)[2].verification,
        Some("PauseMenuQuitVerification")
    );
}

#[test]
fn multiplayer_entries() {
    use Entry::*;
    let mp = |campaign, server_owner, manage_round, friendly_outpost| {
        game(SessionMode::Multiplayer {
            campaign,
            server_owner,
            manage_round,
            friendly_outpost,
            saving_disallowed: false,
        })
    };
    assert_eq!(
        list(mp(false, false, false, false)),
        [Resume, Settings, ServerLobby, Quit]
    );
    let host = mp(true, true, true, true);
    assert_eq!(list(host), [Resume, Settings, SaveQuit, EndRound, Quit]);
    let specs = entries(&host);
    assert!(specs[2].red && specs[3].red);
    assert_eq!(
        specs[2].verification,
        Some("PauseMenuSaveAndReturnToServerLobbyVerification")
    );
    assert_eq!(
        specs[3].verification,
        Some("PauseMenuReturnToServerLobbyVerification")
    );
    let manager = mp(false, false, true, true);
    assert_eq!(
        list(manager),
        [Resume, Settings, ServerLobby, EndRound, Quit]
    );
    let specs = entries(&manager);
    assert_eq!(specs[3].verification, Some("EndRoundSubNotAtLevelEnd"));
    assert_eq!(
        specs[2].verification,
        Some("PauseMenuReturnToServerLobbyVerificationSelf")
    );
}

// ---- §2 Escape chain ------------------------------------------------------

#[test]
fn escape_chain_order() {
    let all = EscapeState {
        text_focus: true,
        verification_prompt: true,
        summary_continue: true,
        tutorial_content: true,
        tab_menu: true,
        bug_reporter: true,
        pause_menu: true,
        campaign_ui: true,
        item_interface: true,
        health_window: true,
        command_interface: true,
        editor_selected_item: true,
    };
    let mut s = all;
    let mut steps = Vec::new();
    for clear in [
        |s: &mut EscapeState| s.text_focus = false,
        |s: &mut EscapeState| s.verification_prompt = false,
        |s: &mut EscapeState| s.summary_continue = false,
        |s: &mut EscapeState| s.tutorial_content = false,
        |s: &mut EscapeState| s.tab_menu = false,
        |s: &mut EscapeState| s.bug_reporter = false,
        |s: &mut EscapeState| s.pause_menu = false,
        |s: &mut EscapeState| s.campaign_ui = false,
    ] {
        steps.push(escape_step(&s));
        clear(&mut s);
    }
    assert_eq!(
        steps,
        [
            EscapeStep::ReleaseFocus,
            EscapeStep::ClosePrompt,
            EscapeStep::CloseSummary,
            EscapeStep::CloseTutorialContent,
            EscapeStep::CloseTabMenu,
            EscapeStep::CloseBugReporter,
            EscapeStep::ClosePauseMenu,
            EscapeStep::HideCampaignUi,
        ]
    );
    // Case 11: any open window keeps Escape for itself.
    assert_eq!(escape_step(&s), EscapeStep::None);
    for keep in 0..4 {
        let only = EscapeState {
            item_interface: keep == 0,
            health_window: keep == 1,
            command_interface: keep == 2,
            editor_selected_item: keep == 3,
            ..EscapeState::default()
        };
        assert_eq!(escape_step(&only), EscapeStep::None);
    }
    assert_eq!(
        escape_step(&EscapeState::default()),
        EscapeStep::TogglePauseMenu
    );
}

#[test]
fn escape_opens_and_closes_the_menu() {
    let mut m = menu(1920, 1080, TEST_MODE);
    assert!(!m.blocks_input());
    // Opening by Escape goes through the client's chain; the menu's own
    // Escape handling closes it again.
    assert!(m.toggle(&Keys));
    assert!(m.pauses_game());
    assert_eq!(m.escape(false, &Keys), EscapeStep::ClosePauseMenu);
    assert!(!m.is_open());
}

#[test]
fn main_menu_and_prevention_refuse() {
    let mut m = menu(
        1920,
        1080,
        MenuContext {
            screen: MenuScreen::MainMenu,
            session: None,
        },
    );
    assert!(!m.toggle(&Keys));
    let mut m = menu(1920, 1080, TEST_MODE);
    m.set_prevented(true);
    assert!(!m.toggle(&Keys));
    m.set_prevented(false);
    assert!(m.toggle(&Keys));
    m.set_prevented(true);
    assert!(m.toggle(&Keys), "prevention also keeps it open");
}

#[test]
fn multiplayer_round_does_not_pause() {
    let mut m = menu(
        1920,
        1080,
        game(SessionMode::Multiplayer {
            campaign: false,
            server_owner: false,
            manage_round: false,
            friendly_outpost: false,
            saving_disallowed: false,
        }),
    );
    m.toggle(&Keys);
    assert!(m.blocks_input());
    assert!(!m.pauses_game());
}

// ---- §5 layout ------------------------------------------------------------

#[test]
fn layout_1920() {
    let mut m = menu(1920, 1080, TEST_MODE);
    m.toggle(&Keys);
    m.update(0.0, &Keys);
    assert_eq!(m.frame_rect(), Some(Rect::new(835, 378, 250, 324)));
    let ys: Vec<i32> = m.buttons().iter().map(|(_, r)| r.y).collect();
    // The fourth button is Abyssal's "Quit Game".
    assert_eq!(ys, [424, 476, 528, 580]);
    for (_, r) in m.buttons() {
        assert_eq!((r.x, r.w, r.h), (873, 175, 37));
    }
    // Five entries raise the min height to 325.
    let mut m = menu(
        1920,
        1080,
        game(SessionMode::SinglePlayerCampaign {
            friendly_outpost: true,
            crew_dead: false,
            saving_disallowed: false,
        }),
    );
    m.toggle(&Keys);
    m.update(0.0, &Keys);
    // Six entries with Abyssal's "Quit Game" (five in the original: 325 high
    // at y 378).
    assert_eq!(m.frame_rect(), Some(Rect::new(835, 345, 250, 390)));
    let ys: Vec<i32> = m.buttons().iter().map(|(_, r)| r.y).collect();
    assert_eq!(ys.len(), 6);
}

#[test]
fn layout_1280_min_height_quirk() {
    let mut m = menu(1280, 720, game(SessionMode::Test { editor: true }));
    m.toggle(&Keys);
    m.update(0.0, &Keys);
    // 300 at first, then max(225, 250) = 250 (§5.2 step 2, §5.3) in the
    // original's four entries; Abyssal's fifth ("Quit Game") makes it 281.
    let r = m.frame_rect().expect("open");
    assert_eq!((r.w, r.h), (250, 281));
    for (_, b) in m.buttons() {
        assert_eq!(b.h, 35);
    }
}

// ---- §7 buttons -----------------------------------------------------------

#[test]
fn resume_closes() {
    let mut m = menu(1920, 1080, TEST_MODE);
    m.toggle(&Keys);
    m.update(0.0, &Keys);
    let out = press(&mut m, Entry::Resume);
    assert_eq!(out.chosen, Some(Entry::Resume));
    assert!(out.sounds.contains(&UiSound::Select));
    assert!(!m.blocks_input());
}

#[test]
fn quit_asks_first() {
    let mut m = menu(1920, 1080, TEST_MODE);
    m.toggle(&Keys);
    m.update(0.0, &Keys);
    let out = press(&mut m, Entry::Quit);
    assert_eq!(out.chosen, None);
    assert!(m.prompt_open() && m.is_open());
    // Escape closes the prompt first, the menu stays.
    assert_eq!(m.escape(false, &Keys), EscapeStep::ClosePrompt);
    assert!(!m.prompt_open() && m.is_open());
    // No keeps the menu.
    press(&mut m, Entry::Quit);
    m.update(0.0, &Keys);
    let no = m.prompt_buttons()[1];
    let out = click(&mut m, no);
    assert_eq!(out.chosen, None);
    assert!(!m.prompt_open() && m.is_open());
    // Yes closes the menu and reports the entry.
    press(&mut m, Entry::Quit);
    m.update(0.0, &Keys);
    let yes = m.prompt_buttons()[0];
    let out = click(&mut m, yes);
    assert_eq!(out.chosen, Some(Entry::Quit));
    assert!(!m.blocks_input());
}

#[test]
fn settings_overlay_and_escape() {
    let mut m = menu(1920, 1080, TEST_MODE);
    m.toggle(&Keys);
    m.update(0.0, &Keys);
    let out = press(&mut m, Entry::Settings);
    assert_eq!(out.chosen, Some(Entry::Settings));
    assert!(!m.is_open());
    m.open_settings(&Settings::default(), SettingsContext::default(), &Keys);
    assert!(m.settings_open() && m.pauses_game());
    assert!(m.settings_pending().is_some());
    // A health window underneath keeps Escape (§13 quirk 2).
    assert_eq!(m.escape(true, &Keys), EscapeStep::None);
    assert!(m.settings_open());
    // Escape closes the overlay and opens the pause menu (SM §1.2).
    assert_eq!(m.escape(false, &Keys), EscapeStep::TogglePauseMenu);
    assert!(m.is_open() && !m.settings_open());
}

#[test]
fn resize_rebuilds_the_open_menu() {
    let mut m = menu(1920, 1080, TEST_MODE);
    m.toggle(&Keys);
    m.update(0.0, &Keys);
    m.event(&InputEvent::Resized(1280, 720), &Keys);
    m.update(0.0, &Keys);
    // 216 high by its relative size, raised to the min height 250
    // (3 × (35 + 10) / 0.8 = 168 < 250).
    let r = m.frame_rect().expect("still open");
    assert_eq!((r.w, r.h), (250, 250));
    // Three original entries plus Abyssal's "Quit Game".
    assert_eq!(m.buttons().len(), 4);
}
