// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The controlled character's health bar and status icons: displayed
//! vitality, shadow bar, pulsation, the affliction row with its hidden row
//! and "+N" button, icon colours.
//! Rules: `docs/specs/character-hud.md` §6.

use abyssal_content::afflictions::{AfflictionPrefab, AfflictionPrefabs};

use super::model::{HudAffliction, HudHealth};
use super::paint::{gradient, gradient3, named};
use crate::color::Color;
use crate::rect::Rect;
use crate::style::ComponentStyle;
use crate::ui::Ui;

// Matches original behaviour: §6 and §20 constants.
const DISPLAYED_REFRESH: f32 = 0.5;
const SORT_INTERVAL: f32 = 1.0;
const HIDE_DELAY: f32 = 5.0;
const SHADOW_DELAY: f32 = 1.0;
const SHADOW_SPEED: f32 = 1.0;
const FLASH_TIME: f32 = 1.5;

/// Bar fill for a displayed vitality (§6.2).
pub fn bar_size(displayed: f32, max: f32, min: f32, alive: bool) -> f32 {
    if !alive {
        return 1.0;
    }
    if displayed > 0.0 {
        if max > 0.0 { displayed / max } else { 0.0 }
    } else if min != 0.0 {
        1.0 - displayed / min
    } else {
        0.0
    }
}

/// Bar colour (§6.2): the three-stop health gradient of V'/M; black dead.
pub fn bar_color(ui: &Ui, displayed: f32, max: f32, alive: bool) -> Color {
    if !alive {
        return Color::BLACK;
    }
    let t = if max > 0.0 { displayed / max } else { 0.0 };
    gradient3(
        t,
        named(ui, "HealthBarColorLow", Color::rgba(255, 0, 0, 255)),
        named(ui, "HealthBarColorMedium", Color::rgba(255, 165, 0, 255)),
        named(ui, "HealthBarColorHigh", Color::rgba(78, 114, 88, 255)),
    )
}

/// Icon colour of an affliction (§6.7).
pub fn icon_color(ui: &Ui, prefab: &AfflictionPrefab, strength: f32) -> Color {
    let t = if prefab.max_strength > 0.0 {
        (strength / prefab.max_strength).max(0.0).sqrt()
    } else {
        0.0
    };
    if !prefab.icon_colors.is_empty() {
        let stops: Vec<Color> = prefab
            .icon_colors
            .iter()
            .map(|c| Color::rgba(c[0], c[1], c[2], c[3]))
            .collect();
        return gradient(t, &stops);
    }
    let (l, m, h) = if prefab.is_buff {
        ("BuffColorLow", "BuffColorMedium", "BuffColorHigh")
    } else {
        ("DebuffColorLow", "DebuffColorMedium", "DebuffColorHigh")
    };
    gradient3(
        t,
        named(ui, l, Color::rgba(66, 170, 73, 255)),
        named(ui, m, Color::rgba(110, 168, 118, 255)),
        named(ui, h, Color::rgba(154, 213, 163, 255)),
    )
}

/// Afflictions merged by prefab (strengths and dps summed), in first-seen
/// order (CH §6.3).
pub fn merged(afflictions: &[HudAffliction]) -> Vec<HudAffliction> {
    let mut out: Vec<HudAffliction> = Vec::new();
    for a in afflictions {
        match out.iter_mut().find(|m| m.prefab == a.prefab) {
            Some(m) => {
                m.strength += a.strength;
                m.dps += a.dps;
                m.vitality_decrease += a.vitality_decrease;
            }
            None => out.push(HudAffliction {
                limb_health: None,
                ..a.clone()
            }),
        }
    }
    out
}

/// The displayed afflictions of §6.5 step 1: merged, with an icon, past
/// the show-icon threshold, the most damaging last.
pub fn displayed_afflictions(
    reg: &AfflictionPrefabs,
    afflictions: &[HudAffliction],
    has_icon: &dyn Fn(usize) -> bool,
) -> Vec<HudAffliction> {
    let mut list: Vec<HudAffliction> = merged(afflictions)
        .into_iter()
        .filter(|a| {
            reg.prefabs.get(a.prefab).is_some_and(|p| {
                has_icon(a.prefab) && a.strength >= p.show_icon_threshold && a.strength > 0.0
            })
        })
        .collect();
    let weight = |a: &HudAffliction| {
        let p = &reg.prefabs[a.prefab];
        let s = if p.max_strength > 0.0 {
            a.strength / p.max_strength
        } else {
            0.0
        };
        s * if p.is_buff { 1.0 } else { 10.0 }
    };
    list.sort_by(|a, b| {
        a.dps
            .partial_cmp(&b.dps)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                weight(a)
                    .partial_cmp(&weight(b))
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    list
}

/// What a status entry is (§6.5 step 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// The raw pressure entry.
    Pressure,
    /// The raw low-oxygen entry.
    OxygenLow,
    /// A displayed (merged) affliction.
    Displayed,
}

/// One entry of the status list.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusEntry {
    /// The affliction prefab.
    pub prefab: usize,
    /// Strength.
    pub strength: f32,
    /// Damage per second.
    pub dps: f32,
    /// Kind.
    pub kind: EntryKind,
}

/// The status list (§6.5 step 2).
pub fn status_list(
    reg: &AfflictionPrefabs,
    health: &HudHealth,
    displayed: &[HudAffliction],
) -> Vec<StatusEntry> {
    let mut out = Vec::new();
    let strength_of = |prefab: usize| {
        health
            .afflictions
            .iter()
            .filter(|a| a.prefab == prefab)
            .map(|a| a.strength)
            .sum::<f32>()
    };
    if health.in_pressure
        && let Some(p) = reg.index("pressure")
    {
        out.push(StatusEntry {
            prefab: p,
            strength: strength_of(p),
            dps: 0.0,
            kind: EntryKind::Pressure,
        });
    }
    if let (Some(o), Some(i)) = (health.hull_oxygen, reg.index("oxygenlow")) {
        let s = strength_of(i);
        if o < 50.0 && s < reg.prefabs[i].show_icon_threshold {
            out.push(StatusEntry {
                prefab: i,
                strength: s,
                dps: 0.0,
                kind: EntryKind::OxygenLow,
            });
        }
    }
    out.extend(displayed.iter().map(|a| StatusEntry {
        prefab: a.prefab,
        strength: a.strength,
        dps: a.dps,
        kind: EntryKind::Displayed,
    }));
    out
}

/// One status icon (§6.5 step 4).
#[derive(Debug, Clone, PartialEq)]
pub struct StatusIcon {
    /// The affliction prefab.
    pub prefab: usize,
    /// Seconds visible.
    pub visible_time: f32,
    /// Moved into the hidden row.
    pub hidden: bool,
    /// Flash time left (s).
    pub flash: f32,
    /// Icon colour.
    pub color: Color,
    /// Tooltip (rich text).
    pub tooltip: String,
}

/// Health bar and status icon state of the controlled character (§6).
#[derive(Debug, Clone, Default)]
pub struct HealthBar {
    /// The character it belongs to.
    pub owner: Option<u16>,
    /// Displayed vitality V'.
    pub displayed: f32,
    /// Shadow bar size.
    pub shadow: f32,
    shadow_delay: f32,
    /// Pulse timer and phase (§6.4).
    pub pulse_timer: f32,
    pulse_phase: f32,
    /// Bar local y scale.
    pub bar_scale: f32,
    /// Shadow local y scale.
    pub shadow_scale: f32,
    refresh: f32,
    sort_timer: f32,
    displayed_list: Vec<HudAffliction>,
    /// The visible row, in child order (first = rightmost).
    pub row: Vec<StatusIcon>,
    /// The hidden row.
    pub hidden_row: Vec<StatusIcon>,
    /// The hidden row is shown.
    pub hidden_shown: bool,
    /// Last status list (sort order).
    pub status: Vec<StatusEntry>,
}

impl HealthBar {
    /// Reaction to an attack (§6.4): shadow delay and pulsation.
    pub fn attacked(&mut self) {
        if self.shadow_delay <= 0.0 {
            self.shadow_delay = SHADOW_DELAY;
        }
        if self.pulse_timer <= 0.0 {
            self.pulse_phase = 0.0;
        }
        self.pulse_timer = 1.0;
    }

    /// One health HUD update (§4.1 step 2a): displayed vitality, shadow,
    /// pulsation and, when `icons` (no window open, no selected
    /// character), the status icons. `name` and `tooltip_of` build the
    /// icon tooltips.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        ui: &Ui,
        reg: &AfflictionPrefabs,
        health: &HudHealth,
        has_icon: &dyn Fn(usize) -> bool,
        tooltip_of: &dyn Fn(&StatusEntry) -> String,
        icons: bool,
        dt: f32,
    ) {
        if self.owner != Some(health.character) {
            *self = Self {
                owner: Some(health.character),
                displayed: health.vitality,
                bar_scale: 1.0,
                shadow_scale: 1.0,
                ..Self::default()
            };
            self.shadow = bar_size(
                health.vitality,
                health.max_vitality,
                health.min_vitality,
                health.alive,
            );
        }
        // Single player: the displayed vitality follows every tick.
        self.displayed = health.vitality;
        let size = bar_size(
            self.displayed,
            health.max_vitality,
            health.min_vitality,
            health.alive,
        );
        if self.shadow_delay > 0.0 {
            self.shadow_delay -= dt;
        } else if self.shadow < size {
            self.shadow = (self.shadow + SHADOW_SPEED * dt).min(size);
        } else {
            self.shadow = (self.shadow - SHADOW_SPEED * dt).max(size);
        }
        if health.alive {
            if self.pulse_timer > 0.0 {
                let amount = (self.pulse_phase.sin() + 1.0) / 2.0;
                let s = 1.0 + amount * self.pulse_timer * 0.5;
                self.bar_scale = s;
                self.shadow_scale = s;
                self.pulse_phase += 5.0 * dt;
                self.pulse_timer -= dt;
            } else {
                self.bar_scale = 1.0;
            }
        }
        if !icons {
            self.hidden_shown = false;
            return;
        }
        self.refresh -= dt;
        if self.refresh <= 0.0 {
            self.refresh = DISPLAYED_REFRESH;
            self.displayed_list = displayed_afflictions(reg, &health.afflictions, has_icon);
        }
        let status = status_list(reg, health, &self.displayed_list);
        // Step 3: icons whose prefab left the list.
        self.row
            .retain(|i| status.iter().any(|s| s.prefab == i.prefab));
        self.hidden_row
            .retain(|i| status.iter().any(|s| s.prefab == i.prefab));
        // Step 4.
        for entry in &status {
            let Some(prefab) = reg.prefabs.get(entry.prefab) else {
                continue;
            };
            let color = icon_color(ui, prefab, entry.strength);
            let tooltip = tooltip_of(entry);
            let in_hidden = self.hidden_row.iter().any(|i| i.prefab == entry.prefab);
            if in_hidden {
                continue;
            }
            let pos = self.row.iter().position(|i| i.prefab == entry.prefab);
            let icon = match pos {
                Some(k) => &mut self.row[k],
                None => {
                    self.row.push(StatusIcon {
                        prefab: entry.prefab,
                        visible_time: 0.0,
                        hidden: false,
                        flash: 0.0,
                        color,
                        tooltip: tooltip.clone(),
                    });
                    let n = self.row.len() - 1;
                    &mut self.row[n]
                }
            };
            icon.visible_time += dt;
            icon.color = color;
            icon.flash = (icon.flash - dt).max(0.0);
            if prefab.hide_icon_after_delay && icon.visible_time > HIDE_DELAY {
                icon.hidden = true;
            } else {
                icon.tooltip = tooltip;
                if entry.dps > 1.0 && icon.flash <= 0.0 {
                    icon.flash = FLASH_TIME;
                }
            }
        }
        let (moved, kept): (Vec<StatusIcon>, Vec<StatusIcon>) =
            self.row.drain(..).partition(|i| i.hidden);
        self.row = kept;
        self.hidden_row.extend(moved);
        // Step 5: re-sort every second.
        self.sort_timer -= dt;
        if self.sort_timer <= 0.0 {
            self.sort_timer = SORT_INTERVAL;
            let index = |p: usize| status.iter().position(|s| s.prefab == p);
            self.row.sort_by_key(|i| index(i.prefab));
            self.hidden_row.sort_by_key(|i| index(i.prefab));
        }
        self.status = status;
        if self.hidden_row.is_empty() {
            self.hidden_shown = false;
        }
    }
}

/// Rectangles of the visible row (§6.5 step 5): the "+N" button (when
/// shown) and the icons, stacked from the right edge leftward.
pub fn row_rects(row: Rect, plus: bool, icons: usize, spacing: i32) -> (Option<Rect>, Vec<Rect>) {
    let s = row.h;
    let mut x = row.right();
    let mut next = || {
        x -= s;
        let r = Rect::new(x, row.y, s, s);
        x -= spacing;
        r
    };
    let plus_rect = plus.then(&mut next);
    let rects = (0..icons).map(|_| next()).collect();
    (plus_rect, rects)
}

/// Where the mouse keeps the hidden row open (§6.5 step 6): one rectangle
/// around the "+N" button and the hidden icons.
pub fn hover_area(plus: Rect, hidden: &[Rect]) -> Rect {
    hidden.iter().fold(plus, |a, r| {
        let (x, y) = (a.x.min(r.x), a.y.min(r.y));
        Rect::new(
            x,
            y,
            a.right().max(r.right()) - x,
            a.bottom().max(r.bottom()) - y,
        )
    })
}

/// The colour of a button's text: a style gives it to the text block inside
/// the button; the button's own is black when nothing is said.
pub fn button_text_color(style: Option<&ComponentStyle>) -> Color {
    style.map_or(Color::WHITE, |s| {
        s.child("GUITextBlock").unwrap_or(s).text_color
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_can_cross_the_gap_to_the_hidden_icons() {
        let plus = Rect::new(1849, 859, 50, 50);
        let hidden = [Rect::new(1849, 799, 50, 50), Rect::new(1794, 799, 50, 50)];
        let area = hover_area(plus, &hidden);
        assert_eq!(area, Rect::new(1794, 799, 105, 110));
        assert!(area.contains([1870.0, 854.0]), "between the two rows");
        assert_eq!(hover_area(plus, &[]), plus);
    }

    #[test]
    fn a_buttons_text_has_the_colour_of_its_text_block() {
        let doc = abyssal_xml::Document::parse(
            r#"<style>
                 <GUIButtonCircular color="1,2,3,255">
                   <GUITextBlock textcolor="228,217,167,255"/>
                 </GUIButtonCircular>
                 <Plain textcolor="9,8,7,255"/>
               </style>"#,
        )
        .unwrap();
        let styles = crate::style::StyleRegistry::build(&[crate::style::StyleSource {
            root: &doc.root,
            priority: 0,
            resolve: &|p: &str| Some(p.into()),
        }]);
        let color = |name: &str| button_text_color(styles.style(name).map(AsRef::as_ref));
        assert_eq!(color("GUIButtonCircular"), Color::rgba(228, 217, 167, 255));
        assert_eq!(color("Plain"), Color::rgba(9, 8, 7, 255));
        assert_eq!(color("Missing"), Color::WHITE);
    }

    #[test]
    fn bar_sizes() {
        assert_eq!(bar_size(100.0, 100.0, -100.0, true), 1.0);
        assert_eq!(bar_size(50.0, 100.0, -100.0, true), 0.5);
        assert_eq!(bar_size(0.0, 100.0, -100.0, true), 1.0);
        assert_eq!(bar_size(-50.0, 100.0, -100.0, true), 0.5);
        assert_eq!(bar_size(0.0, 100.0, 0.0, true), 0.0);
        assert_eq!(bar_size(-20.0, 100.0, -100.0, false), 1.0);
    }

    #[test]
    fn row_stacks_from_the_right() {
        let row = Rect::new(1711, 859, 188, 50);
        let (plus, icons) = row_rects(row, false, 2, 5);
        assert!(plus.is_none());
        assert_eq!(icons[0], Rect::new(1849, 859, 50, 50));
        assert_eq!(icons[1], Rect::new(1794, 859, 50, 50));
        let (plus, icons) = row_rects(row, true, 1, 5);
        assert_eq!(plus, Some(Rect::new(1849, 859, 50, 50)));
        assert_eq!(icons[0], Rect::new(1794, 859, 50, 50));
    }
}
