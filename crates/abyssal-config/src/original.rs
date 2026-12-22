// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reading the original's `config_player.xml` settings.
//! Rules: `docs/specs/settings.md` §2–4.

use abyssal_xml::Element;

use crate::{
    AudioSettings, ControlSettings, DiagnosticsSettings, DisplayMode, EnemyHealthBars,
    GameplaySettings, GraphicsSettings, InteractionLabels, LosMode, VoiceMode,
};

/// .NET boolean parsing: `true`/`false` in any case, whitespace allowed.
fn parse_bool(v: &str) -> Option<bool> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("true") {
        Some(true)
    } else if v.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// .NET permissive integer parsing (no float fallback): `"1920.0"` is
/// accepted, `"1.7"` is not.
fn parse_int(v: &str) -> Option<i32> {
    let n = abyssal_xml::values::parse_i32(v).ok()?;
    let as_float = v.trim().replace(',', "").parse::<f64>().ok();
    match as_float {
        Some(f) if f.fract() != 0.0 => None,
        _ => Some(n),
    }
}

/// Invariant float parsing: `.` decimal separator, no group separators.
fn parse_float(v: &str) -> Option<f32> {
    let v = v.trim();
    if v.contains(',') {
        return None;
    }
    v.parse().ok()
}

/// Decodes .NET `XmlConvert.EncodeName` escapes (`_x0020_` → space).
pub fn decode_name(encoded: &str) -> String {
    let mut out = String::with_capacity(encoded.len());
    let mut rest = encoded;
    while let Some(i) = rest.find("_x") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let hex_len = after.find('_').filter(|n| *n == 4 || *n == 8);
        match hex_len.and_then(|n| u32::from_str_radix(&after[..n], 16).ok().zip(Some(n))) {
            Some((code, n)) if char::from_u32(code).is_some() => {
                out.extend(char::from_u32(code));
                rest = &after[n + 1..];
            }
            _ => {
                out.push_str("_x");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Parses an enum value case-sensitively by member name or number.
fn parse_enum<T: Copy>(v: &str, members: &[(T, &str)]) -> Option<T> {
    let v = v.trim();
    if let Some((value, _)) = members.iter().find(|(_, name)| *name == v) {
        return Some(*value);
    }
    let index: usize = v.parse().ok()?;
    members.get(index).map(|(value, _)| *value)
}

/// Applies `attr` if present and valid; otherwise keeps the current value.
fn set<T>(e: &Element, attr: &str, parse: impl Fn(&str) -> Option<T>, target: &mut T) {
    if let Some(v) = e.attr(attr).filter(|v| !v.is_empty())
        && let Some(parsed) = parse(v)
    {
        *target = parsed;
    }
}

/// The default frame limit of the original.
const ORIGINAL_FRAME_LIMIT: i32 = 300;

/// Reads `<graphicssettings>` (or `<graphicsmode>`) into `g`.
pub fn read_graphics(e: &Element, g: &mut GraphicsSettings) {
    let modes = DisplayMode::ALL.map(|m| (m, m.name()));
    let los = LosMode::ALL.map(|m| (m, m.name()));
    set(e, "display", parse_int, &mut g.display);
    set(e, "width", parse_int, &mut g.width);
    set(e, "height", parse_int, &mut g.height);
    set(
        e,
        "displaymode",
        |v| parse_enum(v, &modes),
        &mut g.display_mode,
    );
    set(e, "vsync", parse_bool, &mut g.vsync);
    set(e, "compresstextures", parse_bool, &mut g.compress_textures);
    set(e, "framelimit", parse_int, &mut g.frame_limit);
    // The original always writes its default, which its menu does not show:
    // nobody chose it, so ours (no limit) applies.
    if g.frame_limit == ORIGINAL_FRAME_LIMIT {
        g.frame_limit = GraphicsSettings::default().frame_limit;
    }
    set(e, "particlelimit", parse_int, &mut g.particle_limit);
    set(e, "specularity", parse_bool, &mut g.specularity);
    set(
        e,
        "chromaticaberration",
        parse_bool,
        &mut g.chromatic_aberration,
    );
    set(e, "losmode", |v| parse_enum(v, &los), &mut g.los_mode);
    set(e, "hudscale", parse_float, &mut g.hud_scale);
    set(e, "inventoryscale", parse_float, &mut g.inventory_scale);
    set(e, "lightmapscale", parse_float, &mut g.lightmap_scale);
    set(
        e,
        "visiblelightlimit",
        parse_int,
        &mut g.visible_light_limit,
    );
    set(e, "textscale", parse_float, &mut g.text_scale);
    set(e, "radialdistortion", parse_bool, &mut g.radial_distortion);
}

/// Reads the root (general) attributes of `<config>` into `g`.
pub fn read_gameplay(e: &Element, g: &mut GameplaySettings) {
    let bars = EnemyHealthBars::ALL.map(|m| (m, m.name()));
    let labels = InteractionLabels::ALL.map(|m| (m, m.name()));
    set(
        e,
        "pauseonfocuslost",
        parse_bool,
        &mut g.pause_on_focus_lost,
    );
    set(e, "aimassistamount", parse_float, &mut g.aim_assist);
    set(e, "enablemouselook", parse_bool, &mut g.enable_mouse_look);
    set(
        e,
        "showenemyhealthbars",
        |v| parse_enum(v, &bars),
        &mut g.show_enemy_health_bars,
    );
    set(
        e,
        "chatspeechbubbles",
        parse_bool,
        &mut g.chat_speech_bubbles,
    );
    set(e, "chatopen", parse_bool, &mut g.chat_open);
    set(e, "crewmenuopen", parse_bool, &mut g.crew_menu_open);
    set(
        e,
        "interactionlabeldisplaymode",
        |v| parse_enum(v, &labels),
        &mut g.interaction_labels,
    );
    set(
        e,
        "disableingamehints",
        parse_bool,
        &mut g.disable_in_game_hints,
    );
    set(
        e,
        "tutorialskipwarning",
        parse_bool,
        &mut g.tutorial_skip_warning,
    );
    if let Some(ids) = e.child("ignoredhints").and_then(|h| h.attr("identifiers")) {
        g.ignored_hints = ids
            .split(',')
            .map(|i| i.trim().to_lowercase())
            .filter(|i| !i.is_empty())
            .collect();
    }
    // Every child of the first <tutorials> counts (tutorials.md §4.2).
    if let Some(t) = e.child("tutorials") {
        for child in &t.children {
            let name = child.attr("name").unwrap_or("").trim().to_owned();
            if !g
                .completed_tutorials
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&name))
            {
                g.completed_tutorials.push(name);
            }
        }
    }
}

/// Reads `<keymapping>` and `<inventorykeymapping>` (key-bindings.md
/// §5.2–5.4): attribute names exactly as the input types, values parsed with
/// the current binding as fall-back.
pub fn read_controls(root: &Element, c: &mut ControlSettings) {
    for mapping in root.children.iter().filter(|e| e.is("keymapping")) {
        for (name, value) in &mapping.attributes {
            if crate::keys::INPUT_TYPES.iter().any(|(n, _, _)| n == name) {
                let current = c.binding(name);
                c.keymapping
                    .insert(name.clone(), crate::keys::normalize(value, &current));
            }
        }
    }
    for mapping in root.children.iter().filter(|e| e.is("inventorykeymapping")) {
        for (i, slot) in c.inventory.iter_mut().enumerate() {
            if let Some(value) = mapping.attr(&format!("slot{i}")) {
                *slot = crate::keys::normalize(value, slot);
            }
        }
    }
}

/// Reads the debug console settings: `verboselogging`,
/// `savedebugconsolelogs`, `enablesplashscreen` and `<debugconsolemapping>`
/// entries (`debug-console.md` §9; any child element name, entries kept as
/// written; the console skips unusable ones).
pub fn read_debug(root: &Element, d: &mut DiagnosticsSettings) {
    set(root, "verboselogging", parse_bool, &mut d.verbose_logging);
    set(
        root,
        "savedebugconsolelogs",
        parse_bool,
        &mut d.save_debug_console_logs,
    );
    set(
        root,
        "enablesplashscreen",
        parse_bool,
        &mut d.enable_splash_screen,
    );
    if let Some(m) = root.child("debugconsolemapping") {
        d.debug_console_mapping = m
            .children
            .iter()
            .map(|k| crate::ConsoleBinding {
                key: k.attr("key").unwrap_or("").to_owned(),
                command: k.attr("command").unwrap_or("").to_owned(),
            })
            .collect();
    }
}

/// Reads `<audio>` into `a`.
pub fn read_audio(e: &Element, a: &mut AudioSettings) {
    let voice = VoiceMode::ALL.map(|m| (m, m.name()));
    set(e, "musicvolume", parse_float, &mut a.music_volume);
    set(e, "soundvolume", parse_float, &mut a.sound_volume);
    set(e, "uivolume", parse_float, &mut a.ui_volume);
    set(e, "voicechatvolume", parse_float, &mut a.voice_chat_volume);
    set(
        e,
        "voicechatcutoffprevention",
        parse_int,
        &mut a.voice_chat_cutoff_prevention,
    );
    set(e, "microphonevolume", parse_float, &mut a.microphone_volume);
    set(e, "muteonfocuslost", parse_bool, &mut a.mute_on_focus_lost);
    set(
        e,
        "dynamicrangecompressionenabled",
        parse_bool,
        &mut a.dynamic_range_compression,
    );
    set(
        e,
        "usedirectionalvoicechat",
        parse_bool,
        &mut a.directional_voice_chat,
    );
    set(
        e,
        "voipattenuationenabled",
        parse_bool,
        &mut a.voip_attenuation,
    );
    set(
        e,
        "voicesetting",
        |v| parse_enum(v, &voice),
        &mut a.voice_setting,
    );
    set(
        e,
        "audiooutputdevice",
        |v| Some(decode_name(v)),
        &mut a.output_device,
    );
    set(
        e,
        "voicecapturedevice",
        |v| Some(decode_name(v)),
        &mut a.capture_device,
    );
    set(
        e,
        "noisegatethreshold",
        parse_float,
        &mut a.noise_gate_threshold,
    );
    set(
        e,
        "disablevoicechatfilters",
        parse_bool,
        &mut a.disable_voice_chat_filters,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn reads_graphics_like_the_original() {
        let doc = Document::parse(
            r#"<graphicssettings display="1" width="2560" height="1440.0" displaymode="Fullscreen"
                 vsync=" FALSE " framelimit="144" particlelimit="99999" losmode="Opaque"
                 hudscale="1.1" lightmapscale="0.5" visiblelightlimit="2147483647" textscale="1,2"/>"#,
        )
        .unwrap();
        let mut g = GraphicsSettings::default();
        read_graphics(&doc.root, &mut g);
        assert_eq!((g.display, g.width, g.height), (1, 2560, 1440));
        assert_eq!(g.display_mode, DisplayMode::Fullscreen);
        assert!(!g.vsync);
        assert_eq!(g.frame_limit, 144);
        // The original's own default is nobody's choice.
        let doc = Document::parse(r#"<graphicssettings framelimit="300"/>"#).unwrap();
        read_graphics(&doc.root, &mut g);
        assert_eq!(g.frame_limit, 0);
        assert_eq!(g.particle_limit, 99999, "not clamped on load");
        assert_eq!(g.los_mode, LosMode::Opaque);
        assert_eq!(g.visible_light_limit, i32::MAX);
        assert!((g.hud_scale - 1.1).abs() < 1e-6);
        assert_eq!(
            g.text_scale, 1.0,
            "group separators are rejected for floats"
        );
    }

    #[test]
    fn enums_are_case_sensitive_and_accept_numbers() {
        let doc = Document::parse(r#"<g displaymode="borderlesswindowed" losmode="2"/>"#).unwrap();
        let mut g = GraphicsSettings {
            display_mode: DisplayMode::Windowed,
            ..GraphicsSettings::default()
        };
        read_graphics(&doc.root, &mut g);
        assert_eq!(
            g.display_mode,
            DisplayMode::Windowed,
            "wrong case keeps the current value"
        );
        assert_eq!(g.los_mode, LosMode::Opaque);
    }

    #[test]
    fn reads_debug_console_settings() {
        let doc = Document::parse(
            r#"<config verboselogging="True" savedebugconsolelogs="true" enablesplashscreen="false">
                 <debugconsolemapping><Keybind key="G" command="heal"/><Other key="F4" command="fixwalls"/></debugconsolemapping>
               </config>"#,
        )
        .unwrap();
        let mut d = DiagnosticsSettings::default();
        read_debug(&doc.root, &mut d);
        assert!(d.verbose_logging && d.save_debug_console_logs && !d.enable_splash_screen);
        assert_eq!(d.debug_console_mapping.len(), 2);
        assert_eq!(d.debug_console_mapping[1].command, "fixwalls");
    }

    #[test]
    fn reads_audio_and_decodes_device_names() {
        let doc = Document::parse(
            r#"<audio musicvolume="0.7" voicesetting="Activity" audiooutputdevice="Built-in_x0020_Audio" noisegatethreshold="-40"/>"#,
        )
        .unwrap();
        let mut a = AudioSettings::default();
        read_audio(&doc.root, &mut a);
        assert!((a.music_volume - 0.7).abs() < 1e-6);
        assert_eq!(a.voice_setting, VoiceMode::Activity);
        assert_eq!(a.output_device, "Built-in Audio");
        assert_eq!(a.noise_gate_threshold, -40.0);
        assert_eq!(a.sound_volume, 0.5, "missing attributes keep defaults");
        assert_eq!(
            decode_name("a_x5F_b_xZZ_"),
            "a_x5F_b_xZZ_",
            "only 4 or 8 hex digits decode"
        );
    }
}
