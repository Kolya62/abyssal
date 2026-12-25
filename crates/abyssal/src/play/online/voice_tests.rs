// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat without a microphone and without a sound card: nothing here may open a device, so
//! voice chat is never `allowed` and there is no engine.

use abyssal_ui::{Key, MouseButton};

use super::*;

fn key(code: &str, pressed: bool) -> InputEvent {
    InputEvent::Key {
        key: Key::Other(code.to_owned()),
        pressed,
        code: Some(code.to_owned()),
        repeat: false,
    }
}

struct Desk {
    audio: AudioSettings,
    controls: ControlSettings,
}

impl Desk {
    fn new(mode: VoiceMode) -> Self {
        let mut controls = ControlSettings::default();
        for (input, code) in [("LocalVoice", "L"), ("RadioVoice", "MouseButton4")] {
            controls
                .keymapping
                .insert(input.to_owned(), code.to_owned());
        }
        Self {
            audio: AudioSettings {
                voice_setting: mode,
                noise_gate_threshold: -30.0,
                ..AudioSettings::default()
            },
            controls,
        }
    }

    fn frame(&self) -> Frame<'_> {
        Frame {
            audio: &self.audio,
            controls: &self.controls,
            typing: false,
            in_settings: false,
            radio_mode: true,
            dt: 0.016,
            engine: None,
        }
    }
}

fn held(codes: &[&str]) -> Held {
    let mut held = Held {
        keys: Vec::new(),
        focused: true,
    };
    for code in codes {
        held.event(&key(code, true));
    }
    held
}

#[test]
fn push_to_talk_goes_by_the_keys() {
    let desk = Desk::new(VoiceMode::PushToTalk);
    let says = |codes: &[&str], radio_mode| {
        let frame = Frame {
            radio_mode,
            ..desk.frame()
        };
        let c = talk(&frame, &held(codes));
        (c.talk == Talk::On).then_some(c.local_only)
    };
    assert_eq!(says(&[], true), None);
    assert_eq!(says(&["V"], true), Some(false));
    assert_eq!(
        says(&["V"], false),
        Some(true),
        "the chat box is set to local"
    );
    assert_eq!(says(&["L"], true), Some(true));
    assert_eq!(says(&["MouseButton4"], false), Some(false));
    assert_eq!(says(&["MouseButton4", "V"], false), Some(true));
}

#[test]
fn activity_goes_by_the_gate_and_the_keys_choose_the_way() {
    let desk = Desk::new(VoiceMode::Activity);
    let says = |codes: &[&str], radio_mode| {
        let frame = Frame {
            radio_mode,
            ..desk.frame()
        };
        let c = talk(&frame, &held(codes));
        assert_eq!(c.talk, Talk::Above(-30.0));
        c.local_only
    };
    assert!(!says(&[], true) && says(&[], false));
    assert!(says(&["L"], true));
    assert!(!says(&["MouseButton4"], false));
}

#[test]
fn nothing_is_said_by_accident() {
    for mode in VoiceMode::ALL {
        let desk = Desk::new(mode);
        let mut away = held(&["V"]);
        away.event(&InputEvent::Focused(false));
        assert_eq!(talk(&desk.frame(), &away).talk, Talk::Off, "{mode:?}");
        away.event(&InputEvent::Focused(true));
        assert!(!away.down("V"), "released while away");
        let in_settings = Frame {
            in_settings: true,
            ..desk.frame()
        };
        assert_eq!(talk(&in_settings, &held(&["V"])).talk, Talk::Off);
    }
    let desk = Desk::new(VoiceMode::PushToTalk);
    let typing = Frame {
        typing: true,
        ..desk.frame()
    };
    assert_eq!(talk(&typing, &held(&["V"])).talk, Talk::Off);
    assert_eq!(
        talk(&Desk::new(VoiceMode::Disabled).frame(), &held(&["V"])).talk,
        Talk::Off
    );
}

#[test]
fn keys_and_mouse_buttons_are_followed() {
    let mut h = held(&["V"]);
    assert!(h.down("v"), "bindings are written in any case");
    h.event(&key("V", false));
    assert!(!h.down("V") && !h.down("None"));
    let button = |pressed| InputEvent::Button {
        button: MouseButton::Other(4),
        pressed,
    };
    h.event(&button(true));
    assert!(h.down("MouseButton4"));
    h.event(&button(false));
    assert!(!h.down("MouseButton4"));
}

fn voice(speaker: u8) -> SpokenVoice {
    let mut window = VoiceWindow::default();
    window.push(&[1, 2, 3]);
    SpokenVoice {
        speaker,
        distance: 0.0,
        radio: true,
        window,
    }
}

fn chat(names: &[(u8, &str)]) -> VoiceChat {
    VoiceChat {
        names: names.iter().map(|(i, n)| (*i, (*n).to_owned())).collect(),
        me: 1,
        ..VoiceChat::default()
    }
}

#[test]
fn who_is_muted_gives_no_sign() {
    let desk = Desk::new(VoiceMode::PushToTalk);
    let mut v = chat(&[(1, "Me"), (2, "Ann"), (3, "Ben")]);
    v.mute(3, true);
    v.hear(voice(2));
    v.hear(voice(3));
    let out = v.frame(&desk.frame(), false, 10.0, None);
    let expected = Sign {
        client: 2,
        amplitude: 0.0,
        speaks: true,
        radio: true,
    };
    assert_eq!(out.signs, [expected]);
    assert!(!out.no_microphone && v.microphone.is_none());
    assert_eq!(v.frame(&desk.frame(), false, 10.1, None).signs, []);
    v.mute(3, false);
    v.hear(voice(3));
    assert_eq!(v.frame(&desk.frame(), false, 10.2, None).signs.len(), 1);
}

#[test]
fn settings_belong_to_the_player_not_to_the_number() {
    let mut v = chat(&[(2, "Ann")]);
    assert_eq!((v.is_muted(2), v.volume(2)), (false, 1.0));
    v.mute(2, true);
    v.set_volume(2, 5.0);
    assert_eq!((v.is_muted(2), v.volume(2)), (true, 2.0));
    v.names = [(2, "Ben".to_owned())].into();
    assert_eq!((v.is_muted(2), v.volume(2)), (false, 1.0));
}

#[test]
fn the_player_shows_as_speaking_for_a_moment() {
    let desk = Desk::new(VoiceMode::PushToTalk);
    let mut v = chat(&[(1, "Me")]);
    (v.spoken, v.peak, v.local_only) = (5.0, 0.4, true);
    let own = Sign {
        client: 1,
        amplitude: 0.4,
        speaks: true,
        radio: false,
    };
    assert_eq!(v.frame(&desk.frame(), false, 5.05, None).signs, [own]);
    assert_eq!(v.frame(&desk.frame(), false, 5.11, None).signs, []);
}
