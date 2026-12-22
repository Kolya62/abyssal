// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The health window: frame, name row, health bars, limb figure, affliction
//! list and tooltip, suitable treatments, CPR button and "Deceased" label.
//! Rules: `docs/specs/character-hud.md` §7.

use std::sync::Arc;

use abyssal_content::afflictions::{AfflictionPrefab, AfflictionPrefabs};
use abyssal_content::characters::LimbType;

use super::health::{bar_color, bar_size, icon_color};
use super::layout::int;
use super::limbs;
use super::model::{CharHudModel, HudAffliction, HudHealth};
use super::paint;
use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::hud::inventory::{HealthPanel, HudTexts, Icon};
use crate::rect::Rect;
use crate::style::State;
use crate::ui::Ui;

// Matches original behaviour: §7.3 relative heights of the window rows
// above the tick box, whose height its style sets.
const ROWS: [f32; 6] = [0.2, 0.07, 0.05, 0.95, 0.1, 0.15];
// Matches original behaviour: §7.3 the tick box flashes half a second after
// the panel was opened for the player, for 1.5 s.
const FLASH_DELAY: f32 = 0.5;
const FLASH: f32 = 1.5;
// §7.3 character area columns: CPR column, figure, affliction list.
const COLUMNS: [f32; 3] = [0.2, 0.5, 0.25];

/// The name of an affliction (AF §2.1).
pub fn affliction_name(p: &AfflictionPrefab, texts: &dyn HudTexts) -> String {
    if !p.name_identifier.is_empty() {
        if let Some(t) = texts.text(&p.name_identifier) {
            return t;
        }
        if let Some(t) = texts.text(&format!("AfflictionName.{}", p.name_identifier)) {
            return t;
        }
    }
    let key = if p.translation_override.is_empty() {
        &p.identifier
    } else {
        &p.translation_override
    };
    texts
        .text(&format!("AfflictionName.{key}"))
        .unwrap_or_else(|| {
            if p.name.is_empty() {
                p.identifier.clone()
            } else {
                p.name.clone()
            }
        })
}

/// The description of an affliction for a strength and viewer (AF §2.5).
pub fn affliction_description(
    p: &AfflictionPrefab,
    strength: f32,
    self_view: bool,
    texts: &dyn HudTexts,
) -> String {
    if let Some(d) = p.description_for(strength, self_view) {
        if !d.text_identifier.is_empty()
            && let Some(t) = texts.text(&d.text_identifier)
        {
            return t;
        }
        return d.text.clone();
    }
    let key = if p.translation_override.is_empty() {
        &p.identifier
    } else {
        &p.translation_override
    };
    texts
        .text(&format!("AfflictionDescription.{key}"))
        .unwrap_or_else(|| p.description.clone())
}

/// What the health window asks of the client.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowAction {
    /// Apply a carried item as a treatment (`item` identifier) to the
    /// window's character at a limb health.
    Treat {
        /// Item prefab identifier.
        item: String,
        /// Limb health.
        limb: Option<usize>,
    },
    /// Toggle the controlled character's CPR (§7.10).
    Cpr,
    /// The prosthesis tick box was clicked.
    Panel,
}

/// The health window's state (§7).
#[derive(Debug, Clone, Default)]
pub struct HealthWindow {
    /// Whose health is shown.
    pub owner: Option<u16>,
    /// Alignment: the other character's window (left).
    pub left: bool,
    /// Hovered limb health.
    pub hovered: Option<usize>,
    /// Selected limb health.
    pub selected: Option<usize>,
    /// The selected affliction (prefab, limb).
    pub selected_affliction: Option<(usize, Option<usize>)>,
    /// Silhouette animation state.
    anim: f32,
    /// Seconds since opening (prediction pulse, timers).
    time: f32,
    /// The window frame this frame.
    pub frame: Rect,
    /// Hovered treatment.
    hovered_treatment: Option<String>,
    /// Hovered affliction button.
    hovered_affliction: Option<(usize, Rect)>,
    /// The CPR button rect (when visible).
    cpr: Option<Rect>,
    /// Treatment buttons this frame.
    treatments: Vec<(String, Rect, bool)>,
    /// Affliction buttons this frame.
    list: Vec<((usize, Option<usize>), Rect)>,
    /// Limb figure rect.
    figure: [f32; 4],
    /// The "augments and prostheses" panel is on (§7.3 item 7).
    pub panel: bool,
    /// The clickable part of its tick box, when it is shown.
    pub tick: Option<Rect>,
    /// The mouse was pressed on the tick box.
    tick_pressed: bool,
    /// Height of the tick box row.
    pub(super) tick_height: i32,
    /// Seconds left of the delay and the flash of the tick box.
    flash: f32,
    /// Frame of the `<MedUIExtra>` animation.
    extra: f32,
}

/// Indicator limb types → limb health: the first limb health named like
/// the limb type (vanilla human limb healths are named after limb types),
/// else the main limb's for the torso and waist.
pub fn indicator_of(health: &HudHealth) -> impl Fn(LimbType) -> Option<usize> {
    let names: Vec<String> = health
        .limbs
        .iter()
        .map(|l| l.name.to_ascii_lowercase())
        .collect();
    let main = health.main_limb_health;
    move |t: LimbType| {
        let wanted = format!("{t:?}").to_ascii_lowercase();
        let fallback = match t {
            LimbType::Torso | LimbType::Waist => main,
            _ => None,
        };
        names.iter().position(|n| *n == wanted).or(fallback)
    }
}

/// The height the style gives a tick box (without one: 20 px).
pub fn tick_height(ui: &Ui) -> i32 {
    let (w, h) = ui.screen();
    let style = ui.resources().styles.style("GUITickBox");
    style
        .and_then(|s| s.size_at(w, h).1)
        .map_or(20, |v| v as i32)
}

/// Window rows (§7.3) inside the frame: inner (0.9, 0.95) centred, the tick
/// box as high as its style wants (`tick`), the others stretched
/// proportionally over the rest.
pub fn rows(frame: Rect, tick: i32) -> [Rect; 7] {
    let iw = int(frame.w as f32 * 0.9);
    let ih = int(frame.h as f32 * 0.95);
    let x = frame.x + (frame.w - iw) / 2;
    let mut y = frame.y + (frame.h - ih) / 2;
    let sum: f32 = ROWS.iter().sum();
    let mut out = [Rect::new(0, 0, 0, 0); 7];
    let rest = (ih - tick).max(0) as f32;
    for (k, r) in ROWS.iter().enumerate() {
        let mut h = int(r / sum * rest);
        if k == 0 {
            h = h.max(20);
        }
        out[k] = Rect::new(x, y, iw, h);
        y += h;
    }
    out[6] = Rect::new(x, y, iw, tick);
    out
}

/// The three columns of the character area.
pub fn columns(area: Rect) -> [Rect; 3] {
    let sum: f32 = COLUMNS.iter().sum();
    let mut x = area.x;
    let mut out = [Rect::new(0, 0, 0, 0); 3];
    for (k, c) in COLUMNS.iter().enumerate() {
        let w = int(c / sum * area.w as f32);
        out[k] = Rect::new(x, area.y, w, area.h);
        x += w;
    }
    out
}

/// Input of one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowInput {
    /// Mouse.
    pub mouse: [f32; 2],
    /// Primary click (release).
    pub clicked: bool,
    /// Primary button pressed this frame.
    pub pressed: bool,
}

impl HealthWindow {
    /// Opens the window for a character.
    pub fn open(&mut self, owner: u16, left: bool) {
        *self = Self {
            owner: Some(owner),
            left,
            ..Self::default()
        };
    }

    /// Shows or hides the prosthesis panel (§7.3): the limbs are no longer
    /// chosen while it is on. `flash`: the player did not tick it.
    pub fn set_panel(&mut self, on: bool, flash: bool) {
        self.panel = on;
        if on {
            self.hovered = None;
            self.selected = None;
        }
        if flash {
            self.flash = FLASH_DELAY + FLASH;
        }
    }

    /// The tick box flashes.
    pub fn flashing(&self) -> bool {
        self.flash > 0.0 && self.flash <= FLASH
    }

    /// Where the slots of the open panel go (`inventory-hud.md` §2.8).
    pub fn panel_slots(&self, health: &HudHealth) -> Option<HealthPanel> {
        if !self.panel {
            return None;
        }
        let area = rows(self.frame, self.tick_height)[3];
        let figure = columns(area)[1].to_f32();
        let limb = |l: usize| {
            let [x, y, w, h] = limbs::highlight_rect(health.limbs.get(l)?, figure)?;
            Some(Rect::new(x, y, w, h))
        };
        let limbs = health.prosthetic_limbs.iter();
        let overlay = health.extra.as_ref().map(|sheet| Icon {
            source: sheet.frame(self.extra as u32),
            origin: [0.5, 0.5],
            ..sheet.icon.clone()
        });
        Some(HealthPanel {
            owner: health.character,
            area,
            limbs: limbs.filter_map(|&(t, l)| Some((t, limb(l)?))).collect(),
            overlay,
        })
    }

    /// One frame of input: hovered limb, selections, buttons (§7.5, §7.6,
    /// §7.8, §7.10).
    pub fn update(
        &mut self,
        model: &CharHudModel,
        health: &HudHealth,
        input: WindowInput,
        dt: f32,
    ) -> Vec<WindowAction> {
        let mut out = Vec::new();
        self.time += dt;
        if !model.paused {
            self.anim += 8.0 * dt;
            if self.anim >= 34.0 {
                self.anim = 0.0;
            }
            // Matches original behaviour: 16 frames, ten a second.
            self.extra = (self.extra + 10.0 * dt) % 16.0;
        }
        self.flash = (self.flash - dt).max(0.0);
        let on_tick = self.tick.is_some_and(|r| r.contains(input.mouse));
        if input.pressed {
            self.tick_pressed = on_tick;
        }
        if !health.panel_access {
            self.panel = false;
        } else if input.clicked && on_tick && std::mem::take(&mut self.tick_pressed) {
            self.set_panel(!self.panel, false);
            out.push(WindowAction::Panel);
        }
        let reg = &model.afflictions;
        self.hovered = if self.panel {
            None
        } else {
            limbs::hovered_limb(&health.limbs, self.figure, input.mouse)
        };
        if model.dragging && self.hovered.is_some() {
            self.selected = self.hovered;
        }
        if input.clicked && self.hovered.is_some() {
            self.selected = self.hovered;
        }
        if !self.panel && self.hovered.is_none() && self.selected.is_none() {
            let ind = indicator_of(health);
            self.selected = limbs::auto_select(reg, health, &ind);
        }
        if input.clicked {
            if let Some((key, _)) = self.list.iter().find(|(_, r)| r.contains(input.mouse)) {
                self.selected_affliction = if self.selected_affliction == Some(*key) {
                    None
                } else {
                    Some(*key)
                };
            }
            if let Some((item, _, enabled)) = self
                .treatments
                .iter()
                .find(|(_, r, _)| r.contains(input.mouse))
                && *enabled
            {
                out.push(WindowAction::Treat {
                    item: item.clone(),
                    limb: self.selected,
                });
            }
            if self.cpr.is_some_and(|r| r.contains(input.mouse)) {
                out.push(WindowAction::Cpr);
            }
        }
        out
    }

    /// The figure, list and button rectangles contain the mouse.
    pub fn contains(&self, p: [f32; 2]) -> bool {
        self.frame.contains(p)
    }

    /// Draws the window (§7.3–§7.11).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        model: &CharHudModel,
        health: &HudHealth,
        texts: &dyn HudTexts,
        frame: Rect,
        own: bool,
        mouse: [f32; 2],
    ) {
        self.frame = frame;
        let reg = Arc::clone(&model.afflictions);
        let style = ui.resources().styles.style("GUIFrameListBox").cloned();
        let frame_color = style.as_ref().map_or(Color::WHITE, |s| s.color);
        if let Some(sprite) = paint::style_sprite(ui, "GUIFrameListBox", State::None) {
            paint::ui_sprite(ui, list, &sprite, frame, frame_color);
        }
        self.tick_height = tick_height(ui);
        let [name_row, bar_row, _, area, heading, treat_row, tick] = rows(frame, self.tick_height);
        self.tick = None;
        if health.panel_access {
            self.draw_tick(ui, list, texts, tick, mouse);
        }
        // 1. Name row.
        let hw = int(name_row.w as f32 * 0.2);
        let head_r = Rect::new(name_row.x, name_row.y, hw, name_row.h);
        if let Some(head) = &health.head {
            paint::icon_fit(list, head, head_r.to_f32(), Color::WHITE, 1.0);
        }
        let name_r = Rect::new(
            name_row.x + hw,
            name_row.y,
            int(name_row.w as f32 * 0.6),
            name_row.h,
        );
        let size = paint::measure(ui, "SubHeadingFont", &health.name);
        let scale = if size[0] > name_r.w as f32 && size[0] > 0.0 {
            name_r.w as f32 / size[0]
        } else {
            1.0
        };
        let text_color = style.as_ref().map_or(Color::WHITE, |s| s.text_color);
        paint::text(
            ui,
            list,
            "SubHeadingFont",
            &health.name,
            [
                name_r.x as f32,
                name_r.y as f32 + (name_r.h as f32 - size[1] * scale) / 2.0,
            ],
            text_color,
            scale,
        );
        if let Some((icon, color)) = &health.job_icon {
            let jr = Rect::new(
                name_r.right(),
                name_row.y,
                name_row.right() - name_r.right(),
                name_row.h,
            );
            paint::icon_fit(list, icon, jr.to_f32(), *color, 1.0);
        }
        // 2. Health bar row.
        let iw = int(bar_row.w as f32 * 0.095);
        if let Some(sprite) = paint::style_sprite(ui, "GUIHealthBarIcon", State::None) {
            let r = Rect::new(bar_row.x, bar_row.y, iw, bar_row.h);
            paint::ui_sprite(ui, list, &sprite, r, Color::WHITE);
        }
        let bw = int(bar_row.w as f32 * 0.91);
        let br = Rect::new(bar_row.right() - bw, bar_row.y, bw, bar_row.h);
        let size_now = bar_size(
            health.vitality,
            health.max_vitality,
            health.min_vitality,
            health.alive,
        );
        let red = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
        paint::progress_bar(
            ui,
            list,
            "GUIHealthBar",
            br,
            size_now,
            red,
            Color::WHITE,
            true,
        );
        let c = bar_color(ui, health.vitality, health.max_vitality, health.alive);
        paint::progress_bar(
            ui,
            list,
            "GUIHealthBar",
            br,
            size_now,
            c,
            Color::WHITE,
            false,
        );
        // 4. Character area.
        let [left_col, figure_r, list_r] = columns(area);
        self.figure = figure_r.to_f32();
        let ind = indicator_of(health);
        let icons = Arc::clone(&model.affliction_icons);
        self.draw_figure(ui, list, &reg, health, own, &ind, &icons);
        // CPR button.
        self.cpr = None;
        if !own && health.alive && health.knocked_down {
            let s = left_col.w.min(left_col.h);
            let r = Rect::new(left_col.x, left_col.bottom() - s, s, s);
            let state = if model.doing_cpr {
                State::Selected
            } else if r.contains(mouse) {
                State::Hover
            } else {
                State::None
            };
            if let Some(sprite) = paint::style_sprite(ui, "CPRButton", state) {
                let st = ui.resources().styles.style("CPRButton").cloned();
                let c = st.map_or(Color::WHITE, |s| {
                    if state == State::Hover {
                        s.hover_color
                    } else {
                        s.color
                    }
                });
                paint::ui_sprite(ui, list, &sprite, r, c);
            }
            self.cpr = Some(r);
        }
        // Affliction list (§7.6).
        let displayed_limb = self.selected.or(self.hovered);
        let mut shown: Vec<HudAffliction> = match displayed_limb {
            Some(l) => limbs::shown_on(&reg, health, l, own, &ind)
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        shown.sort_by(|a, b| {
            b.dps
                .partial_cmp(&a.dps)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    b.strength
                        .partial_cmp(&a.strength)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        let keys: Vec<(usize, Option<usize>)> =
            shown.iter().map(|a| (a.prefab, a.limb_health)).collect();
        if self.selected_affliction.is_none_or(|k| !keys.contains(&k)) {
            self.selected_affliction =
                limbs::most_severe_of(shown.iter()).map(|a| (a.prefab, a.limb_health));
        }
        self.list.clear();
        self.hovered_affliction = None;
        let eh = int(list_r.h as f32 * 0.25);
        for (k, a) in shown.iter().enumerate() {
            let r = Rect::new(list_r.x, list_r.y + k as i32 * eh, list_r.w, eh);
            if r.bottom() > list_r.bottom() + 1 {
                break;
            }
            let key = (a.prefab, a.limb_health);
            self.list.push((key, r));
            let hovered = r.contains(mouse);
            if hovered {
                self.hovered_affliction = Some((a.prefab, r));
            }
            self.draw_entry(
                ui,
                list,
                &reg,
                a,
                r,
                Some(key) == self.selected_affliction,
                hovered,
                texts,
                &icons,
            );
        }
        // Selection line (§7.4 step 5).
        if let (Some(l), false) = (self.selected, shown.is_empty())
            && let Some(hr) = health
                .limbs
                .get(l)
                .and_then(|x| limbs::highlight_rect(x, self.figure))
        {
            let c = [
                hr[0] as f32 + hr[2] as f32 / 2.0,
                hr[1] as f32 + hr[3] as f32 / 2.0,
            ];
            paint::line(
                list,
                [list_r.x as f32, list_r.y as f32],
                c,
                4.0,
                Color::rgba(211, 211, 211, 255).mul_alpha(0.5),
            );
        }
        // "Deceased" (§7.11).
        if !health.alive {
            let t = texts
                .text("Deceased")
                .unwrap_or_else(|| "Deceased".to_owned());
            let w = int(figure_r.w as f32 * 0.9);
            let h = int(figure_r.h as f32 * 0.1).max(1);
            let r = Rect::new(
                figure_r.x + (figure_r.w - w) / 2,
                figure_r.y + (figure_r.h - h) / 2,
                w,
                h,
            );
            if let Some(sprite) = paint::style_sprite(ui, "GUIToolTip", State::None) {
                paint::ui_sprite(ui, list, &sprite, r, Color::WHITE);
            }
            let size = paint::measure(ui, "LargeFont", &t);
            let s = if size[0] > r.w as f32 {
                r.w as f32 / size[0]
            } else {
                1.0
            };
            paint::text(
                ui,
                list,
                "LargeFont",
                &t,
                [
                    r.x as f32 + (r.w as f32 - size[0] * s) / 2.0,
                    r.y as f32 + (r.h as f32 - size[1] * s) / 2.0,
                ],
                text_color,
                s,
            );
        }
        // 5. Heading and 6. treatments (§7.8).
        let head = texts
            .text("SuitableTreatments")
            .unwrap_or_else(|| "Suitable treatments:".to_owned());
        let hs = paint::measure(ui, "SubHeadingFont", &head);
        paint::text(
            ui,
            list,
            "SubHeadingFont",
            &head,
            [
                heading.x as f32 + (heading.w as f32 - hs[0]) / 2.0,
                heading.bottom() as f32 - hs[1],
            ],
            text_color,
            1.0,
        );
        let limb = self.selected;
        let sums = limbs::suitable_treatments(&reg, health, limb);
        let carried = |i: &str| {
            model
                .carried
                .iter()
                .any(|c| c.identifier.eq_ignore_ascii_case(i))
        };
        let exists = |i: &str| model.treatment_items.contains_key(&i.to_ascii_lowercase());
        let row = limbs::treatment_row(sums, &carried, &exists);
        self.treatments.clear();
        self.hovered_treatment = None;
        if row.is_empty() {
            let none = texts.text("none").unwrap_or_else(|| "None".to_owned());
            let s = paint::measure(ui, "Font", &none);
            paint::text(
                ui,
                list,
                "Font",
                &none,
                [
                    treat_row.x as f32 + (treat_row.w as f32 - s[0]) / 2.0,
                    treat_row.y as f32 + (treat_row.h as f32 - s[1]) / 2.0,
                ],
                text_color,
                1.0,
            );
        } else {
            let spacing = int(4.0 * ui.scale().scale);
            let ew = treat_row.w / 6;
            let total = row.len() as i32 * (ew + spacing);
            let mut x = treat_row.x + (treat_row.w - total) / 2;
            for item in &row {
                let s = ew.min(treat_row.h);
                let r = Rect::new(x, treat_row.y + (treat_row.h - s) / 2, s, s);
                x += ew + spacing;
                let enabled = carried(item);
                let hovered = r.contains(mouse);
                if hovered {
                    self.hovered_treatment = Some(item.clone());
                }
                if let Some(sprite) = paint::style_sprite(ui, "SubtreeHeader", State::None) {
                    let c = if enabled {
                        Color::WHITE
                    } else {
                        Color::WHITE.mul_alpha(0.1)
                    };
                    paint::ui_sprite(ui, list, &sprite, r, c);
                }
                if enabled
                    && let Some(sprite) =
                        paint::style_sprite(ui, "TalentBackgroundGlow", State::None)
                {
                    let c = if hovered {
                        Color::WHITE
                    } else {
                        paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255))
                    };
                    paint::ui_sprite(ui, list, &sprite, r, c);
                }
                if let Some(look) = model.treatment_items.get(&item.to_ascii_lowercase())
                    && let Some(icon) = &look.icon
                {
                    let c = if !enabled {
                        look.color.mul_alpha(0.8)
                    } else if hovered {
                        look.color
                    } else {
                        look.color.mul_alpha(0.9)
                    };
                    paint::icon_fit(list, icon, r.to_f32(), c, 0.8);
                }
                self.treatments.push((item.clone(), r, enabled));
            }
        }
    }

    /// The tick box of the prosthesis panel (§7.3 item 7).
    fn draw_tick(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        texts: &dyn HudTexts,
        row: Rect,
        mouse: [f32; 2],
    ) {
        let label = texts
            .text("augmentsandprostheses")
            .unwrap_or_else(|| "Augments and prostheses".to_owned());
        let style = ui.resources().styles.style("GUITickBox").cloned();
        let child = style.as_ref().and_then(|s| s.child("GUITextBlock"));
        let [pl, _, pr, _] = child.map_or([0.0; 4], |c| c.padding);
        // A label too long for the row is made smaller.
        let size = paint::measure(ui, "SmallFont", &label);
        let room = row.w as f32 - row.h as f32 - pl - pr;
        let scale = if size[0] > room {
            (room / size[0]).max(0.0)
        } else {
            1.0
        };
        let width = row.h as f32 + pl + size[0] * scale + pr;
        let hit = Rect::new(row.x, row.y, (width as i32).min(row.w), row.h);
        self.tick = Some(hit);
        let hover = hit.contains(mouse);
        let state = match (hover, self.panel) {
            (true, true) => State::HoverSelected,
            (true, false) => State::Hover,
            (false, true) => State::Selected,
            (false, false) => State::None,
        };
        if let Some(sprite) = paint::style_sprite(ui, "GUITickBox", state) {
            let boxed = Rect::new(row.x, row.y, row.h, row.h);
            paint::ui_sprite(ui, list, &sprite, boxed, Color::WHITE);
        }
        let color = child.map_or(Color::WHITE, |c| {
            if hover {
                c.hover_text_color
            } else {
                c.text_color
            }
        });
        paint::text(
            ui,
            list,
            "SmallFont",
            &label,
            [
                row.x as f32 + row.h as f32 + pl,
                row.y as f32 + (row.h as f32 - size[1] * scale) / 2.0,
            ],
            color,
            scale,
        );
        if self.flashing()
            && let Some(glow) = ui.resources().styles.sprite("UIGlow").cloned()
        {
            // `gui-layout.md` §4.5.
            let strength = (self.flash.fract() * 0.8 * std::f32::consts::PI).sin();
            let green = paint::named(ui, "gui.Green", Color::rgba(154, 213, 163, 255));
            paint::ui_sprite(ui, list, &glow, row, green.mul_alpha(strength.max(0.0)));
        }
    }

    /// Tooltips of the window (drawn after it, §7.7, §7.8).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_tooltips(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        model: &CharHudModel,
        health: &HudHealth,
        texts: &dyn HudTexts,
        own: bool,
        primary_mouse: &str,
    ) {
        if let Some((prefab, button)) = self.hovered_affliction
            && let Some(p) = model.afflictions.prefabs.get(prefab)
        {
            let strength: f32 = health
                .afflictions
                .iter()
                .filter(|a| a.prefab == prefab)
                .map(|a| a.strength)
                .sum();
            let decrease: f32 = health
                .afflictions
                .iter()
                .filter(|a| a.prefab == prefab)
                .map(|a| a.vitality_decrease)
                .sum();
            draw_affliction_tooltip(
                ui, list, p, strength, decrease, own, self.left, button, texts,
            );
        }
        if let Some(item) = &self.hovered_treatment
            && let Some(look) = model.treatment_items.get(&item.to_ascii_lowercase())
            && let Some((_, r, enabled)) = self.treatments.iter().find(|(i, _, _)| i == item)
        {
            let mut tip = String::new();
            if *enabled {
                let action = texts
                    .text("quickuseaction.usetreatment")
                    .unwrap_or_else(|| "Use treatment".to_owned());
                tip.push_str(&format!(
                    "‖color:gui.green‖[{primary_mouse}] {action}‖color:end‖\n"
                ));
            }
            tip.push_str(&look.name);
            if !look.description.is_empty() {
                tip.push('\n');
                tip.push_str(&look.description);
            }
            ui.draw_tooltip_at(list, *r, &tip, crate::ui::TooltipPlacement::BelowCenter);
        }
        if let Some(r) = self.cpr
            && r.contains(ui.mouse_pos())
        {
            let tip = texts
                .text("tutorial.roles.medic.objective.cpr")
                .unwrap_or_default();
            ui.draw_tooltip_at(list, r, &tip, crate::ui::TooltipPlacement::BelowCenter);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_entry(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        reg: &AfflictionPrefabs,
        a: &HudAffliction,
        r: Rect,
        selected: bool,
        hovered: bool,
        texts: &dyn HudTexts,
        icons: &Icons,
    ) {
        let Some(p) = reg.prefabs.get(a.prefab) else {
            return;
        };
        let st = ui.resources().styles.style("ListBoxElement").cloned();
        let state = if selected {
            State::Selected
        } else if hovered {
            State::Hover
        } else {
            State::None
        };
        if let (Some(st), Some(sprite)) = (&st, paint::style_sprite(ui, "ListBoxElement", state)) {
            let c = match state {
                State::Selected => st.selected_color,
                State::Hover => st.hover_color,
                _ => st.color,
            };
            paint::ui_sprite(ui, list, &sprite, r, c);
        }
        if let Some(sprite) = paint::style_sprite(ui, "GUIFrameListBox", State::None) {
            let c = ui
                .resources()
                .styles
                .style("GUIFrameListBox")
                .map_or(Color::WHITE, |s| s.color);
            paint::ui_sprite(ui, list, &sprite, r, c);
        }
        let gw = int(r.w as f32 * 0.9);
        let gh = int(r.h as f32 * 0.85);
        let g = Rect::new(r.x + (r.w - gw) / 2, r.y + (r.h - gh) / 2, gw, gh);
        let bar_h = int(g.h as f32 * 0.18).max(2);
        let bar = Rect::new(g.x, g.y, g.w, bar_h);
        let effect = if a.vitality_decrease > 0.0 {
            paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255))
        } else if a.vitality_decrease < 0.0 {
            paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255))
        } else {
            Color::WHITE
        };
        let value = if p.show_bar_in_health_menu && p.max_strength > 0.0 {
            a.strength / p.max_strength
        } else {
            1.0
        };
        paint::progress_bar(
            ui,
            list,
            "GUIAfflictionBar",
            bar,
            0.0,
            effect,
            Color::WHITE,
            true,
        );
        paint::progress_bar(
            ui,
            list,
            "GUIAfflictionBar",
            bar,
            value,
            effect,
            Color::WHITE,
            false,
        );
        let name = affliction_name(p, texts);
        let ns = paint::measure(ui, "SmallFont", &name);
        let icon_top = bar.bottom() + int(g.h as f32 * 0.15);
        let icon_h = (g.bottom() - ns[1] as i32 - icon_top).max(1);
        let icon_r = Rect::new(g.x, icon_top, g.w, icon_h);
        let base = icon_color(ui, p, a.strength);
        let c = if hovered {
            base.lerp(Color::WHITE, 0.6)
        } else if selected {
            base.lerp(Color::WHITE, 0.5)
        } else {
            base
        };
        if let Some(icon) = icons.get(&a.prefab).cloned() {
            paint::icon_fit(list, &icon, icon_r.to_f32(), c, 1.0);
        }
        let name = ellipsize(ui, &name, (g.w as f32 * 1.1) as i32);
        let ns = paint::measure(ui, "SmallFont", &name);
        let text_color = ui
            .resources()
            .styles
            .style("ListBoxElement")
            .map_or(Color::WHITE, |s| s.text_color);
        paint::text(
            ui,
            list,
            "SmallFont",
            &name,
            [
                g.x as f32 + (g.w as f32 - ns[0]) / 2.0,
                g.bottom() as f32 - ns[1],
            ],
            text_color,
            1.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_figure(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        reg: &AfflictionPrefabs,
        health: &HudHealth,
        own: bool,
        ind: &dyn Fn(LimbType) -> Option<usize>,
        icons: &Icons,
    ) {
        let r = self.figure;
        let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        // 1. Base figures with the gradient tint.
        for (k, limb) in health.limbs.iter().enumerate() {
            let Some(sprite) = &limb.sprite else {
                continue;
            };
            let Some([_, th]) = ui.textures().get(&sprite.texture) else {
                continue;
            };
            let th = th as f32;
            let (c1, c2) = limbs::limb_colors(reg, health, k, own);
            let s = limbs::figure_scale(limb, r);
            let [sx, sy, sw, sh] = sprite.source;
            let x0 = cx - sprite.origin[0] * sw * s;
            let y0 = cy - sprite.origin[1] * sh * s;
            let m = (sy + limb.area[1] + limb.area[3] / 2.0) / th;
            let f = 0.6 * limb.area[3] / th;
            // Strips of about one screen pixel where the weight changes.
            let rows = (sh * s).ceil().max(1.0) as i32;
            let mut start = 0;
            let mut current: Option<Color> = None;
            let flush = |list: &mut UiDrawList, from: i32, to: i32, c: Color| {
                let (t0, t1) = (from as f32 / s, to as f32 / s);
                paint::texture_quad(
                    list,
                    &sprite.texture,
                    [sx, sy + t0, sw, (t1 - t0).min(sh - t0)],
                    [x0, y0 + from as f32, sw * s, (to - from) as f32],
                    c,
                );
            };
            for y in 0..rows {
                let v = (sy + (y as f32 + 0.5) / s) / th;
                let a = limbs::gradient_weight(v, m, f);
                let c = Color::rgba(
                    (f32::from(c1.r) * a + f32::from(c2.r) * (1.0 - a)) as u8,
                    (f32::from(c1.g) * a + f32::from(c2.g) * (1.0 - a)) as u8,
                    (f32::from(c1.b) * a + f32::from(c2.b) * (1.0 - a)) as u8,
                    (f32::from(c1.a) * a + f32::from(c2.a) * (1.0 - a)) as u8,
                );
                if current != Some(c) {
                    if let Some(prev) = current {
                        flush(list, start, y, prev);
                    }
                    current = Some(c);
                    start = y;
                }
            }
            if let Some(prev) = current {
                flush(list, start, rows, prev);
            }
        }
        // 2. Silhouette (ping-pong 17 frames, clamped to the sheet).
        if let Some(sheet) = &health.silhouette {
            let state = self.anim;
            let frame = if state < 17.0 {
                state as u32
            } else {
                (17.0 - (state - 16.0).floor()).max(0.0) as u32
            };
            let src = sheet.frame(frame);
            let s = (r[2] / src[2]).min(r[3] / src[3]);
            let (w, h) = (src[2] * s, src[3] * s);
            list.cmds.push(DrawCmd::Multiply {
                texture: TextureKey::File(Arc::clone(&sheet.icon.texture)),
                dst: [cx - w / 2.0, cy - h / 2.0, w, h],
                src: Some(src),
                color: Color::rgba(128, 128, 128, 255).to_f32(),
            });
        }
        // 3. Highlights of the hovered and the selected limb.
        for k in [self.hovered, self.selected].into_iter().flatten() {
            let Some(limb) = health.limbs.get(k) else {
                continue;
            };
            let Some(hl) = &limb.highlight else {
                continue;
            };
            let [_, _, w, h] = hl.source;
            let s = (r[2] / w).min(r[3] / h);
            list.cmds.push(DrawCmd::Multiply {
                texture: TextureKey::File(Arc::clone(&hl.texture)),
                dst: [cx - w * s / 2.0, cy - h * s / 2.0, w * s, h * s],
                src: Some(hl.source),
                color: Color::WHITE.to_f32(),
            });
        }
        // 4. Limb icons.
        for (k, limb) in health.limbs.iter().enumerate() {
            let shown: Vec<&HudAffliction> = limbs::shown_on(reg, health, k, own, ind).collect();
            let Some(top) = limbs::most_severe_of(shown.iter().copied()) else {
                continue;
            };
            let Some(hr) = limbs::highlight_rect(limb, r) else {
                continue;
            };
            let Some(p) = reg.prefabs.get(top.prefab) else {
                continue;
            };
            let Some(icon) = icons.get(&top.prefab).cloned() else {
                continue;
            };
            let s = limbs::figure_scale(limb, r);
            let scale = 0.25 * s;
            let c = [
                hr[0] as f32 + hr[2] as f32 / 2.0,
                hr[1] as f32 + hr[3] as f32 / 2.0,
            ];
            let th = limbs::threshold(reg, top.prefab, own);
            let span = (p.max_strength - th).min(10.0);
            let t = if span != 0.0 {
                (top.strength - th) / span
            } else {
                1.0
            };
            let alpha = 0.3 + (1.0 - 0.3) * t;
            let [_, _, iw, ih] = icon.source;
            let color = icon_color(ui, p, top.strength).mul_alpha(alpha.clamp(0.0, 1.0));
            paint::icon_quad(
                list,
                &icon,
                [
                    c[0] - iw * scale / 2.0,
                    c[1] - ih * scale / 2.0,
                    iw * scale,
                    ih * scale,
                ],
                color,
            );
            if shown.len() > 1 {
                let text = format!("+{}", shown.len() - 1);
                let ts = paint::measure(ui, "SubHeadingFont", &text);
                let base = [c[0] + 10.0 * scale, c[1] + 20.0 * scale];
                paint::text(
                    ui,
                    list,
                    "SubHeadingFont",
                    &text,
                    [base[0] + 1.1 * ts[0], base[1] - 0.45 * ts[1]],
                    Color::BLACK.mul_alpha(0.75),
                    1.0,
                );
                paint::text(
                    ui,
                    list,
                    "SubHeadingFont",
                    &text,
                    [base[0] + ts[0], base[1] - 0.5 * ts[1]],
                    Color::WHITE,
                    1.0,
                );
            }
        }
    }
}

type Icons = abyssal_core::collections::HashMap<usize, Icon>;

/// Truncates a text with an ellipsis to `width` px.
fn ellipsize(ui: &mut Ui, s: &str, width: i32) -> String {
    if paint::measure(ui, "SmallFont", s)[0] <= width as f32 {
        return s.to_owned();
    }
    let chars: Vec<char> = s.chars().collect();
    for n in (0..chars.len()).rev() {
        let t: String = chars[..n].iter().collect::<String>() + "...";
        if paint::measure(ui, "SmallFont", &t)[0] <= width as f32 {
            return t;
        }
    }
    "...".to_owned()
}

/// The affliction tooltip (§7.7).
#[allow(clippy::too_many_arguments)]
fn draw_affliction_tooltip(
    ui: &mut Ui,
    list: &mut UiDrawList,
    p: &AfflictionPrefab,
    strength: f32,
    decrease: f32,
    own: bool,
    left: bool,
    button: Rect,
    texts: &dyn HudTexts,
) {
    let (sw, sh) = ui.screen();
    let basis = (ui.scale().ui_width.min(sh)) as f32;
    let _ = sw;
    let w = int(0.4 * basis);
    let name = affliction_name(p, texts);
    let k = if p.max_strength > 0.0 {
        strength / p.max_strength
    } else {
        0.0
    };
    let level = ((k * 3.0).floor() as i32).clamp(0, 2);
    let key = [
        "AfflictionStrengthLow",
        "AfflictionStrengthMedium",
        "AfflictionStrengthHigh",
    ][level as usize];
    let strength_text = texts.text(key).unwrap_or_default();
    let orange = paint::named(ui, "gui.Orange", Color::rgba(255, 165, 0, 255));
    let red = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
    let green = paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255));
    let n = decrease as i32;
    let vitality = (n != 0).then(|| {
        format!(
            "{} -{n}",
            texts
                .text("Vitality")
                .unwrap_or_else(|| "Vitality".to_owned())
        )
    });
    let description = affliction_description(p, strength, own, texts);
    let (plain, _) = crate::text::parse_rich(&description);
    let large = paint::measure(ui, "LargeFont", "T")[1];
    let label_h = int(1.5 * large);
    let wrapped = {
        let font = ui.font("SmallFont");
        match font {
            Some(f) => ui
                .text_renderer()
                .wrap(&f, &plain, w as f32 - 20.0)
                .unwrap_or(plain.clone()),
            None => plain.clone(),
        }
    };
    let dh = paint::measure(ui, "SmallFont", &wrapped)[1] as i32 + 10;
    let vh = if vitality.is_some() {
        paint::measure(ui, "Font", "T")[1] as i32
    } else {
        0
    };
    let h = label_h + vh + dh + 10;
    let x = if left { button.right() } else { button.x - w };
    let r = Rect::new(x, button.y, w, h);
    if let Some(sprite) = paint::style_sprite(ui, "GUIToolTip", State::None) {
        paint::ui_sprite(ui, list, &sprite, r, Color::WHITE);
    }
    let tc = ui
        .resources()
        .styles
        .style("GUIToolTip")
        .map_or(Color::WHITE, |s| s.text_color);
    let pad = 8.0;
    let ss = paint::measure(ui, "SubHeadingFont", &strength_text);
    let name_w = (w as f32 - 0.99 * ss[0] - 2.0 * pad).max(10.0);
    let ns = paint::measure(ui, "LargeFont", &name);
    let scale = if ns[0] > name_w { name_w / ns[0] } else { 1.0 };
    paint::text(
        ui,
        list,
        "LargeFont",
        &name,
        [r.x as f32 + pad, r.y as f32 + 5.0],
        tc,
        scale,
    );
    paint::text(
        ui,
        list,
        "SubHeadingFont",
        &strength_text,
        [r.right() as f32 - pad - ss[0], r.y as f32 + 5.0],
        orange.lerp(red, k.clamp(0.0, 1.0)),
        1.0,
    );
    let mut y = r.y as f32 + label_h as f32;
    if let Some(v) = vitality {
        let vs = paint::measure(ui, "Font", &v);
        let c = if n <= 0 {
            green
        } else {
            orange.lerp(red, k.clamp(0.0, 1.0))
        };
        paint::text(
            ui,
            list,
            "Font",
            &v,
            [r.right() as f32 - pad - vs[0], y],
            c,
            1.0,
        );
        y += vh as f32;
    }
    paint::text(
        ui,
        list,
        "SmallFont",
        &wrapped,
        [r.x as f32 + pad, y + 5.0],
        tc,
        1.0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_rows_at_1080p() {
        let r = rows(Rect::new(1531, 140, 378, 648), 30);
        // Inner 340 × 615, the tick box 30.
        assert_eq!(r[0].w, 340);
        assert_eq!(r[0].h, 76);
        assert_eq!(r[1].h, 26);
        assert_eq!(r[2].h, 19);
        assert_eq!(r[3].h, 365);
        assert_eq!(r[5].h, 57);
        assert_eq!(r[6].h, 30);
        let total: i32 = r.iter().map(|x| x.h).sum();
        assert!(total <= 615);
        let c = columns(r[3]);
        assert_eq!(c[0].w + c[1].w + c[2].w, 338);
        assert_eq!(c[1].w, 178);
    }
}
