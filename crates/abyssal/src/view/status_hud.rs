// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The status HUD of equipped items (health scanner, electrician's,
//! botanist's and thermal goggles): the coloured screen overlay, the
//! health information of the character nearest the cursor, and the debug
//! wiring keep-alive.
//!
//! Rules: `docs/specs/character-hud.md` §13.6 (data, activity, 0.5 s
//! visibility refresh, overlay, texts), §13.8 (equipped, draw gates);
//! `docs/specs/wiring.md` §5.9 (debug wiring for 0.5 s).

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::CharacterSnapshot;
use abyssal_sim::sim::characters::health::CauseOfDeathType;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::character::HudCamera;
use abyssal_ui::hud::character::paint;
use abyssal_ui::hud::inventory::HudTexts;
use abyssal_ui::{Color, DrawCmd, Rect, Ui, UiDrawList};

/// Matches original behaviour: the visibility list is refreshed every
/// 0.5 s and the debug wiring stays on 0.5 s after the last update
/// (`character-hud.md` §13.6).
const UPDATE_INTERVAL: f32 = 0.5;
const DEBUG_WIRING_KEEP: f32 = 0.5;
// Matches original behaviour: the thermal overlay's pulse, and how far the
// spots stray from the limbs (px) (§13.6).
const HEAT_COLOR: [f32; 2] = [0.5, 0.05];
const HEAT_STRAY: f32 = 100.0;

/// `<StatusHUD>` data (`character-hud.md` §13.6).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusHudDef {
    /// `range` (px).
    pub range: f32,
    /// `fadeoutrange` (px).
    pub fade_out_range: f32,
    /// `thermalgoggles`.
    pub thermal: bool,
    /// `debugwiring`.
    pub debug_wiring: bool,
    /// `showdeadcharacters`.
    pub show_dead: bool,
    /// `showtexts`.
    pub show_texts: bool,
    /// `overlaycolor`.
    pub overlay: [u8; 4],
}

impl StatusHudDef {
    /// The status HUD of an item prefab component element.
    fn parse(el: &abyssal_xml::Element) -> Self {
        let f = |name: &str, d: f32| {
            el.attr(name)
                .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
                .unwrap_or(d)
        };
        let b = |name: &str, d: bool| {
            el.attr(name)
                .map_or(d, abyssal_xml::values::parse_serialized_bool)
        };
        Self {
            range: f("range", 500.0),
            fade_out_range: f("fadeoutrange", 50.0),
            thermal: b("thermalgoggles", false),
            debug_wiring: b("debugwiring", false),
            show_dead: b("showdeadcharacters", true),
            show_texts: b("showtexts", true),
            overlay: el
                .attr("overlaycolor")
                .map_or([72, 119, 72, 120], abyssal_xml::color::parse_color_or_white),
        }
    }
}

/// One active status HUD.
#[derive(Debug, Clone)]
struct Active {
    item: EntityId,
    def: StatusHudDef,
    timer: f32,
    /// Characters in range at the last refresh (visibility by line of sight
    /// is checked each frame against the LOS segments).
    visible: Vec<EntityId>,
}

/// One line of a health information block.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoLine {
    /// Text.
    pub text: String,
    /// Colour.
    pub color: Color,
}

/// The health information drawn for one character (§13.6 texts).
#[derive(Debug, Clone, PartialEq)]
pub struct HealthInfo {
    /// The character.
    pub character: EntityId,
    /// Its draw position (world, drawn frame).
    pub position: [f32; 2],
    /// Name first, then the state lines.
    pub lines: Vec<InfoLine>,
}

/// The status HUD of the controlled character this frame.
#[derive(Debug, Default)]
pub struct StatusHud {
    active: Vec<Active>,
    /// Overlays to draw (one per active HUD with alpha > 0).
    overlays: Vec<[u8; 4]>,
    /// Candidates with their range and fade, per texts-on HUD:
    /// (range, fade, character info).
    infos: Vec<(f32, f32, HealthInfo)>,
    /// Debug wiring stays on for this long (s).
    debug_wiring_left: f32,
    /// Thermal vision: range, colour, whether the dead show.
    thermal: Vec<(f32, [u8; 4], bool)>,
    /// Unpaused time (s), for the pulse and the noise.
    time: f32,
    /// The glowing spots: world position, size (px) and colour.
    heat: Vec<([f32; 2], f32, [u8; 4])>,
}

/// What the text lines are built from.
pub struct Inputs<'a> {
    /// The simulation.
    pub sim: &'a Simulation,
    /// The controlled character.
    pub controlled: Option<EntityId>,
    /// Item prefabs.
    pub prefabs: &'a MapPrefabs,
    /// Affliction registry.
    pub afflictions: &'a AfflictionPrefabs,
    /// Game texts.
    pub texts: &'a dyn HudTexts,
    /// The language (punctuation rule).
    pub language: &'a str,
    /// Characters after the last tick.
    pub characters: &'a [CharacterSnapshot],
    /// Simulation point → drawn frame.
    pub drift: [f32; 2],
    /// Colours: `gui.TextColorNormal`, `gui.Red`, `gui.Green`,
    /// `gui.Orange`.
    pub colors: [Color; 4],
    /// The name colour of a character for the controlled one.
    pub name_color: &'a dyn Fn(&CharacterSnapshot) -> Color,
}

impl StatusHud {
    /// Debug wiring is on (`wiring.md` §5.9).
    pub fn debug_wiring(&self) -> bool {
        self.debug_wiring_left > 0.0
    }

    /// Characters a texts-on status HUD shows information for: their hover
    /// texts (§10.2) are skipped.
    pub fn covers(&self, character: EntityId) -> bool {
        self.infos.iter().any(|(_, _, i)| i.character == character)
    }

    /// One HUD update (`dt` seconds): which status HUDs are active, the
    /// visibility refresh and the information lines.
    pub fn update(&mut self, inputs: &Inputs<'_>, dt: f32) {
        self.debug_wiring_left = (self.debug_wiring_left - dt).max(0.0);
        self.overlays.clear();
        self.infos.clear();
        self.thermal.clear();
        self.time = (self.time + dt) % 10_000.0;
        let sim = inputs.sim;
        let Some(c) = inputs.controlled else {
            self.active.clear();
            return;
        };
        let Some(me) = inputs.characters.iter().find(|s| s.id == c) else {
            self.active.clear();
            return;
        };
        // §13.6: an equippable status HUD is active while equipped (a
        // non-`Any` slot, §13.8) with the wearer as the reference.
        let mut found: Vec<(EntityId, StatusHudDef)> = Vec::new();
        if sim.equipped_huds_allowed(c) {
            for item in sim.equipped_items(c) {
                let Some(prefab) = sim
                    .item_draw_state(item)
                    .and_then(|s| inputs.prefabs.items.get(s.prefab))
                else {
                    continue;
                };
                for def in &prefab.components {
                    if def.name.eq_ignore_ascii_case("statushud") {
                        found.push((item, StatusHudDef::parse(&def.element)));
                    }
                }
            }
        }
        self.active
            .retain(|a| found.iter().any(|(i, _)| *i == a.item));
        for (item, def) in found {
            if !self.active.iter().any(|a| a.item == item) {
                // Equip resets the timer: the first refresh is immediate.
                self.active.push(Active {
                    item,
                    def,
                    timer: 0.0,
                    visible: Vec::new(),
                });
            }
        }
        // Afflictions that see heat (§8.2).
        for (a, _) in sim.character_health(c).iter().flat_map(|h| h.afflictions()) {
            if let Some(p) = inputs.afflictions.prefabs.get(a.prefab)
                && let Some(e) = p.effect_at(a.strength).and_then(|i| p.effects.get(i))
                && e.screen.thermal_overlay_range > 0.0
            {
                self.thermal.push((
                    e.screen.thermal_overlay_range,
                    e.screen.thermal_overlay_color,
                    false,
                ));
            }
        }
        let reference = me.collider.position;
        for a in &mut self.active {
            if a.def.debug_wiring {
                self.debug_wiring_left = DEBUG_WIRING_KEEP;
            }
            if a.timer > 0.0 {
                a.timer -= dt;
            } else {
                a.visible = inputs
                    .characters
                    .iter()
                    .filter(|s| s.id != c && !s.simple_physics)
                    .filter(|s| a.def.show_dead || s.alive)
                    .filter(|s| {
                        let d = [
                            s.collider.position[0] - reference[0],
                            s.collider.position[1] - reference[1],
                        ];
                        d[0] * d[0] + d[1] * d[1] < a.def.range * a.def.range
                    })
                    .map(|s| s.id)
                    .collect();
                a.timer = UPDATE_INTERVAL;
            }
            if a.def.overlay[3] > 0 {
                self.overlays.push(a.def.overlay);
            }
            if a.def.thermal {
                let view = (a.def.range, a.def.overlay, a.def.show_dead);
                self.thermal.push(view);
            }
            if !a.def.show_texts {
                continue;
            }
            for id in &a.visible {
                let Some(s) = inputs.characters.iter().find(|s| s.id == *id) else {
                    continue;
                };
                let lines = info_lines(inputs, s, c);
                let p = s.collider.position;
                self.infos.push((
                    a.def.range,
                    a.def.fade_out_range,
                    HealthInfo {
                        character: s.id,
                        position: [p[0] - inputs.drift[0], p[1] - inputs.drift[1]],
                        lines,
                    },
                ));
            }
        }
    }

    /// Moves the information blocks to the characters' draw positions this
    /// frame.
    pub fn place(&mut self, at: &dyn Fn(u16) -> Option<[f32; 2]>) {
        for (_, _, i) in &mut self.infos {
            if let Some(p) = at(i.character.0) {
                i.position = p;
            }
        }
    }

    /// Finds the warm limbs around the controlled character this frame:
    /// `at` gives a character's and a limb's drawn position.
    pub fn sense_heat(
        &mut self,
        sim: &Simulation,
        me: EntityId,
        characters: &[CharacterSnapshot],
        visible: &dyn Fn(&str) -> bool,
        at: &dyn Fn(&abyssal_sim::sim::characters::BodySnapshot) -> [f32; 2],
    ) {
        self.heat.clear();
        if self.thermal.is_empty() {
            return;
        }
        let Some(eye) = characters.iter().find(|s| s.id == me) else {
            return;
        };
        let eye = at(&eye.collider);
        let noise = abyssal_core::perlin::noise_map();
        for s in characters
            .iter()
            .filter(|s| s.id != me && !s.simple_physics && visible(&s.species))
        {
            let p = at(&s.collider);
            let far = (p[0] - eye[0]).hypot(p[1] - eye[1]);
            let Some((_, color, _)) = self
                .thermal
                .iter()
                .find(|(range, _, dead)| far <= *range && (s.alive || *dead))
            else {
                continue;
            };
            for (limb, size) in sim.heat_spots(s.id) {
                let Some(l) = s.limbs.iter().find(|l| l.index == limb) else {
                    continue;
                };
                let t = self.time + limb as f32 + f32::from(s.id.0);
                let n = [
                    noise.sample(t * 0.01, t * 0.02),
                    noise.sample(t * 0.01, t * 0.008),
                ];
                let p = at(&l.body);
                self.heat.push((
                    [
                        p[0] + (n[0] - 0.5) * HEAT_STRAY,
                        p[1] - (n[1] - 0.5) * HEAT_STRAY,
                    ],
                    size[0].max(size[1]) * (n[0] * 0.5 + 2.0),
                    *color,
                ));
            }
        }
    }

    /// Drops the characters hidden from `eye` by walls (the line-of-sight
    /// check of the visibility refresh).
    pub fn hide_occluded(&mut self, blocked: &dyn Fn([f32; 2]) -> bool) {
        self.infos.retain(|(_, _, i)| !blocked(i.position));
    }

    /// Draws the overlays and the information block of the character
    /// closest to the mouse (`character-hud.md` §13.6, pass B).
    pub fn draw(&self, ui: &mut Ui, list: &mut UiDrawList, camera: &HudCamera, mouse: [f32; 2]) {
        if !self.overlays.is_empty()
            && let Some(glow) = ui.resources().styles.sprite("UIGlow").cloned()
        {
            let screen = Rect {
                x: 0,
                y: 0,
                w: camera.screen[0] as i32,
                h: camera.screen[1] as i32,
            };
            for o in &self.overlays {
                let color = Color::rgba(o[0], o[1], o[2], o[3]);
                paint::ui_sprite(ui, list, &glow, screen, color);
            }
        }
        self.draw_heat(ui, list, camera);
        let mouse_world = [
            camera.position[0] + (mouse[0] - camera.screen[0] / 2.0) / camera.zoom,
            camera.position[1] - (mouse[1] - camera.screen[1] / 2.0) / camera.zoom,
        ];
        let dist = |p: [f32; 2]| (p[0] - mouse_world[0]).hypot(p[1] - mouse_world[1]);
        let Some((range, fade, info)) = self
            .infos
            .iter()
            .min_by(|a, b| dist(a.2.position).total_cmp(&dist(b.2.position)))
        else {
            return;
        };
        let d = dist(info.position);
        let alpha = (1.0 - ((d - (range - fade)) / fade).max(0.0)).clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return;
        }
        draw_info(ui, list, camera, info, alpha);
    }
}

impl StatusHud {
    /// The warm spots, added to the picture.
    fn draw_heat(&self, ui: &mut Ui, list: &mut UiDrawList, camera: &HudCamera) {
        let Some(glow) = ui.resources().styles.sprite("UIThermalGlow").cloned() else {
            return;
        };
        if self.heat.is_empty() {
            return;
        }
        let k = HEAT_COLOR[0] + self.time.sin() * HEAT_COLOR[1];
        list.cmds.push(DrawCmd::Additive(true));
        for (p, size, c) in &self.heat {
            let side = size * camera.zoom;
            let x = (p[0] - camera.position[0]) * camera.zoom + camera.screen[0] / 2.0;
            let y = (camera.position[1] - p[1]) * camera.zoom + camera.screen[1] / 2.0;
            let rect = Rect {
                x: (x - side / 2.0) as i32,
                y: (y - side / 2.0) as i32,
                w: side as i32,
                h: side as i32,
            };
            let [r, g, b, a] = c.map(|v| (f32::from(v) * k) as u8);
            paint::ui_sprite(ui, list, &glow, rect, Color::rgba(r, g, b, a));
        }
        list.cmds.push(DrawCmd::Additive(false));
    }
}

/// The lines of one character (`character-hud.md` §13.6 texts).
fn info_lines(inputs: &Inputs<'_>, s: &CharacterSnapshot, me: EntityId) -> Vec<InfoLine> {
    let [normal, red, green, orange] = inputs.colors;
    let _ = normal;
    let t = |tag: &str| inputs.texts.text(tag).unwrap_or_else(|| tag.to_owned());
    let name = s
        .info
        .as_ref()
        .map(|i| i.shown_name.clone())
        .unwrap_or_else(|| t(&format!("Character.{}", s.species)));
    let mut lines = vec![InfoLine {
        text: name,
        color: (inputs.name_color)(s),
    }];
    let sim = inputs.sim;
    let Some(h) = sim.character_health(s.id) else {
        return lines;
    };
    let reg = inputs.afflictions;
    let line = |text: String, color: Color| InfoLine { text, color };
    if !s.alive {
        lines.push(line(t("Deceased"), red));
        if let Some(cause) = &h.cause_of_death {
            let text = cause
                .affliction
                .and_then(|a| reg.prefabs.get(a))
                .and_then(|p| p.cause_of_death_text(&|k| inputs.texts.text(k)))
                .unwrap_or_else(|| {
                    abyssal_ui::hud::machines::frame::label_value(
                        &t("CauseOfDeath"),
                        &t(&format!("CauseOfDeath.{}", cause_name(cause.kind))),
                        inputs.language,
                    )
                });
            lines.push(line(text, red));
        }
        return lines;
    }
    // Hints for the wearer's focused character (§10.2 texts).
    if sim
        .interaction(me)
        .is_some_and(|v| v.focused_character == Some(s.id))
    {
        if sim.can_heal_character(me, s.id) {
            lines.push(line(t("HealHint"), green));
        }
        if sim.can_drag_character(me, s.id) {
            lines.push(line(t("GrabHint"), green));
        }
    }
    if h.unconscious(reg) {
        lines.push(line(t("Unconscious"), orange));
    }
    if s.stun > 0.01 {
        lines.push(line(t("Stunned"), orange));
    }
    if h.needs_oxygen(s.in_water) {
        let oxygen = h.oxygen(s.in_water);
        let k = ((1.0 - oxygen / 100.0) * 4.0).floor().clamp(0.0, 3.0) as usize;
        let tag = ["OxygenNormal", "OxygenReduced", "OxygenLow", "NotBreathing"][k];
        lines.push(line(t(tag), lerp_color(red, green, oxygen / 100.0)));
    }
    let bleeding = h.strength_of(reg, Some("bleeding"), false);
    if bleeding > 0.0 {
        let k = (bleeding / 100.0 * 4.0).floor().clamp(0.0, 3.0) as usize;
        let tag = [
            "MinorBleeding",
            "Bleeding",
            "HeavyBleeding",
            "CatastrophicBleeding",
        ][k];
        lines.push(line(t(tag), lerp_color(orange, red, bleeding / 100.0)));
    }
    // Afflictions summed per prefab; each instance below the scanner
    // threshold is left out, except poisons and paralysis on non-human
    // characters outside the player team.
    let human = s.species.eq_ignore_ascii_case("human");
    let player_team = s.info.as_ref().is_some_and(|i| {
        matches!(
            i.team,
            abyssal_content::jobs::Team::Team1 | abyssal_content::jobs::Team::Team2
        )
    });
    let mut sums: Vec<(usize, f32)> = Vec::new();
    for (a, _) in h.afflictions() {
        if a.strength <= 0.0 {
            continue;
        }
        let Some(p) = reg.prefabs.get(a.prefab) else {
            continue;
        };
        if a.strength < p.show_in_health_scanner_threshold
            && (human || player_team || !(p.is_type("poison") || p.is_type("paralysis")))
        {
            continue;
        }
        match sums.iter_mut().find(|(k, _)| *k == a.prefab) {
            Some(e) => e.1 += a.strength,
            None => sums.push((a.prefab, a.strength)),
        }
    }
    for (k, sum) in sums {
        let Some(p) = reg.prefabs.get(k) else {
            continue;
        };
        let name = abyssal_ui::hud::character::window::affliction_name(p, inputs.texts);
        let value = format!("{} %", (sum as i32).max(1));
        let text = abyssal_ui::hud::machines::frame::label_value(&name, &value, inputs.language);
        let max = if p.max_strength > 0.0 {
            p.max_strength
        } else {
            100.0
        };
        lines.push(line(text, lerp_color(orange, red, sum / max)));
    }
    lines
}

fn cause_name(kind: CauseOfDeathType) -> &'static str {
    match kind {
        CauseOfDeathType::Unknown => "Unknown",
        CauseOfDeathType::Pressure => "Pressure",
        CauseOfDeathType::Suffocation => "Suffocation",
        CauseOfDeathType::Drowning => "Drowning",
        CauseOfDeathType::Affliction => "Affliction",
        CauseOfDeathType::Disconnected => "Disconnected",
    }
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color::rgba(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b), l(a.a, b.a))
}

/// Draws one block: the name in the sub-heading font at the character's
/// screen position + (50, 0), then the lines in the small font, each on a
/// black × 0.7 background, faded by `alpha`.
fn draw_info(
    ui: &mut Ui,
    list: &mut UiDrawList,
    camera: &HudCamera,
    info: &HealthInfo,
    alpha: f32,
) {
    let s = camera.to_screen(info.position);
    let mut pen = [s[0] + 50.0, s[1]];
    let bg = Color::BLACK.mul_alpha(0.7 * alpha);
    let Some(first) = info.lines.first() else {
        return;
    };
    let size = paint::text_with_background(
        ui,
        list,
        "SubHeadingFont:plain",
        &first.text,
        pen,
        first.color.mul_alpha(alpha),
        bg,
        2.0,
    );
    pen[0] = (pen[0] + 5.0 * ui.scale().scale).trunc();
    pen[1] = (pen[1] + size[1]).trunc();
    for l in &info.lines[1..] {
        paint::text_with_background(
            ui,
            list,
            "SmallFont",
            &l.text,
            pen,
            l.color.mul_alpha(alpha),
            bg,
            2.0,
        );
        // Matches original behaviour: the step is the sub-heading font's
        // height of the line, truncated.
        pen[1] += paint::measure(ui, "SubHeadingFont", &l.text)[1].trunc();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_defaults_and_vanilla_values() {
        let doc = abyssal_xml::Document::parse(r#"<StatusHUD drawhudwhenequipped="true"/>"#)
            .expect("xml");
        let d = StatusHudDef::parse(&doc.root);
        assert_eq!(d.range, 500.0);
        assert_eq!(d.fade_out_range, 50.0);
        assert_eq!(d.overlay, [72, 119, 72, 120]);
        assert!(d.show_texts && d.show_dead && !d.thermal && !d.debug_wiring);
        let doc = abyssal_xml::Document::parse(
            r#"<StatusHUD overlaycolor="0,20,0,50" debugwiring="true" showtexts="false"/>"#,
        )
        .expect("xml");
        let d = StatusHudDef::parse(&doc.root);
        assert_eq!(d.overlay, [0, 20, 0, 50]);
        assert!(d.debug_wiring && !d.show_texts);
    }

    #[test]
    fn colour_lerp_ends() {
        let a = Color::rgba(255, 0, 0, 255);
        let b = Color::rgba(0, 255, 0, 255);
        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
        assert_eq!(lerp_color(a, b, 2.0), b);
    }
}
