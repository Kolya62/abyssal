// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Key bindings: input types, defaults, key names and the value parser.
//! Rules: `docs/specs/key-bindings.md` §2, §3, §5.3, §8.

/// The 39 input types in the original's order: name, QWERTY default (as
/// written in the file) and whether it is a legacy input (§2).
pub const INPUT_TYPES: [(&str, &str, bool); 39] = [
    ("Select", "PrimaryMouse", false),
    ("Use", "E", false),
    ("Aim", "SecondaryMouse", false),
    ("Up", "W", false),
    ("Down", "S", false),
    ("Left", "A", false),
    ("Right", "D", false),
    ("Attack", "R", false),
    ("Run", "LeftShift", false),
    ("ToggleRun", "None", false),
    ("Crouch", "LeftControl", false),
    ("InfoTab", "Tab", false),
    ("Chat", "None", true),
    ("RadioChat", "None", true),
    ("CrewOrders", "C", false),
    ("Ragdoll", "Space", false),
    ("Health", "H", false),
    ("Grab", "G", false),
    ("DropItem", "None", false),
    ("SelectNextCharacter", "Z", false),
    ("SelectPreviousCharacter", "X", false),
    ("Voice", "V", false),
    ("RadioVoice", "None", true),
    ("LocalVoice", "None", true),
    ("Deselect", "SecondaryMouse", false),
    ("Shoot", "PrimaryMouse", false),
    ("Command", "MiddleMouse", false),
    ("ContextualCommand", "LeftShift", false),
    ("ToggleInventory", "Q", false),
    ("TakeOneFromInventorySlot", "LeftControl", false),
    ("TakeHalfFromInventorySlot", "LeftShift", false),
    ("NextFireMode", "M", false),
    ("PreviousFireMode", "N", false),
    ("ActiveChat", "T", false),
    ("ToggleChatMode", "R", false),
    ("ChatBox", "B", false),
    ("ShowInteractionLabels", "LeftAlt", false),
    ("ScrollUp", "MouseWheelUp", false),
    ("ScrollDown", "MouseWheelDown", false),
];

/// Inventory slot defaults: the number row 1…9, 0 (§2.1).
pub const INVENTORY_DEFAULTS: [&str; 10] =
    ["D1", "D2", "D3", "D4", "D5", "D6", "D7", "D8", "D9", "D0"];

/// Mouse button names as written (§3.1), in number order 0…6.
pub const MOUSE_BUTTONS: [&str; 7] = [
    "PrimaryMouse",
    "SecondaryMouse",
    "MiddleMouse",
    "MouseButton4",
    "MouseButton5",
    "MouseWheelUp",
    "MouseWheelDown",
];

/// Named keys outside the ranges (§8).
const KEYS: [(i32, &str); 90] = [
    (0, "None"),
    (8, "Back"),
    (9, "Tab"),
    (13, "Enter"),
    (19, "Pause"),
    (20, "CapsLock"),
    (21, "Kana"),
    (25, "Kanji"),
    (27, "Escape"),
    (28, "ImeConvert"),
    (29, "ImeNoConvert"),
    (32, "Space"),
    (33, "PageUp"),
    (34, "PageDown"),
    (35, "End"),
    (36, "Home"),
    (37, "Left"),
    (38, "Up"),
    (39, "Right"),
    (40, "Down"),
    (41, "Select"),
    (42, "Print"),
    (43, "Execute"),
    (44, "PrintScreen"),
    (45, "Insert"),
    (46, "Delete"),
    (47, "Help"),
    (91, "LeftWindows"),
    (92, "RightWindows"),
    (93, "Apps"),
    (95, "Sleep"),
    (106, "Multiply"),
    (107, "Add"),
    (108, "Separator"),
    (109, "Subtract"),
    (110, "Decimal"),
    (111, "Divide"),
    (144, "NumLock"),
    (145, "Scroll"),
    (160, "LeftShift"),
    (161, "RightShift"),
    (162, "LeftControl"),
    (163, "RightControl"),
    (164, "LeftAlt"),
    (165, "RightAlt"),
    (166, "BrowserBack"),
    (167, "BrowserForward"),
    (168, "BrowserRefresh"),
    (169, "BrowserStop"),
    (170, "BrowserSearch"),
    (171, "BrowserFavorites"),
    (172, "BrowserHome"),
    (173, "VolumeMute"),
    (174, "VolumeDown"),
    (175, "VolumeUp"),
    (176, "MediaNextTrack"),
    (177, "MediaPreviousTrack"),
    (178, "MediaStop"),
    (179, "MediaPlayPause"),
    (180, "LaunchMail"),
    (181, "SelectMedia"),
    (182, "LaunchApplication1"),
    (183, "LaunchApplication2"),
    (186, "OemSemicolon"),
    (187, "OemPlus"),
    (188, "OemComma"),
    (189, "OemMinus"),
    (190, "OemPeriod"),
    (191, "OemQuestion"),
    (192, "OemTilde"),
    (202, "ChatPadGreen"),
    (203, "ChatPadOrange"),
    (219, "OemOpenBrackets"),
    (220, "OemPipe"),
    (221, "OemCloseBrackets"),
    (222, "OemQuotes"),
    (223, "Oem8"),
    (226, "OemBackslash"),
    (229, "ProcessKey"),
    (242, "OemCopy"),
    (243, "OemAuto"),
    (244, "OemEnlW"),
    (246, "Attn"),
    (247, "Crsel"),
    (248, "Exsel"),
    (249, "EraseEof"),
    (250, "Play"),
    (251, "Zoom"),
    (253, "Pa1"),
    (254, "OemClear"),
];

/// The name of a key code, if it is a named key.
pub fn key_name(code: i32) -> Option<String> {
    match code {
        48..=57 => Some(format!("D{}", code - 48)),
        65..=90 => char::from_u32(code as u32).map(String::from),
        96..=105 => Some(format!("NumPad{}", code - 96)),
        112..=135 => Some(format!("F{}", code - 111)),
        _ => KEYS
            .iter()
            .find(|(c, _)| *c == code)
            .map(|(_, n)| (*n).to_owned()),
    }
}

/// The code of a key name (ignoring case, like .NET enum parsing).
pub fn key_code(name: &str) -> Option<i32> {
    let n = name.trim();
    let lower = n.to_ascii_lowercase();
    if let Some(d) = lower.strip_prefix('d')
        && let Ok(v) = d.parse::<i32>()
        && (0..=9).contains(&v)
        && d.len() == 1
    {
        return Some(48 + v);
    }
    if n.len() == 1 && n.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(i32::from(n.as_bytes()[0].to_ascii_uppercase()));
    }
    if let Some(d) = lower.strip_prefix("numpad")
        && let Ok(v) = d.parse::<i32>()
        && (0..=9).contains(&v)
    {
        return Some(96 + v);
    }
    if let Some(d) = lower.strip_prefix('f')
        && let Ok(v) = d.parse::<i32>()
        && (1..=24).contains(&v)
    {
        return Some(111 + v);
    }
    KEYS.iter()
        .find(|(_, k)| k.eq_ignore_ascii_case(n))
        .map(|(c, _)| *c)
}

/// Parses a binding value with a fall-back, returning the written form
/// (§5.3): key names ignoring case, any integer as a key code, mouse names
/// exactly, legacy `LeftMouse`/`RightMouse`; anything else keeps the
/// fall-back.
pub fn normalize(value: &str, fallback: &str) -> String {
    if value.is_empty() {
        return fallback.to_owned();
    }
    if let Some(code) = key_code(value) {
        return key_name(code).unwrap_or_else(|| code.to_string());
    }
    if let Ok(code) = value.trim().parse::<i32>() {
        return key_name(code).unwrap_or_else(|| code.to_string());
    }
    if let Some(m) = MOUSE_BUTTONS.iter().find(|m| **m == value.trim()) {
        return (*m).to_owned();
    }
    if value.eq_ignore_ascii_case("LeftMouse") {
        return "PrimaryMouse".to_owned();
    }
    if value.eq_ignore_ascii_case("RightMouse") {
        return "SecondaryMouse".to_owned();
    }
    fallback.to_owned()
}

/// The key code of a written binding, if it is a key (for "lowest key
/// code wins").
pub fn binding_key_code(value: &str) -> Option<i32> {
    key_code(value).or_else(|| value.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_codes() {
        assert_eq!(key_code("leftshift"), Some(160));
        assert_eq!(key_code("d1"), Some(49));
        assert_eq!(key_code("a"), Some(65));
        assert_eq!(key_code("F12"), Some(123));
        assert_eq!(key_name(57).as_deref(), Some("D9"));
        assert_eq!(key_name(300), None);
        assert_eq!(normalize("65", "None"), "A");
        assert_eq!(normalize("300", "None"), "300");
        assert_eq!(normalize("primarymouse", "E"), "E", "mouse names are exact");
        assert_eq!(normalize("MiddleMouse", "E"), "MiddleMouse");
        assert_eq!(normalize("leftmouse", "E"), "PrimaryMouse");
        assert_eq!(normalize("", "Q"), "Q");
        assert_eq!(normalize("garbage", "Q"), "Q");
    }

    #[test]
    fn defaults_cover_every_input() {
        assert_eq!(INPUT_TYPES.len(), 39);
        assert_eq!(
            INPUT_TYPES.iter().filter(|(_, _, legacy)| *legacy).count(),
            4
        );
        for (_, default, _) in INPUT_TYPES {
            assert_eq!(normalize(default, "?"), default);
        }
    }
}
