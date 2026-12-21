// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pure rules of the info tab menu: the tab set, holder height, skill
//! texts and colours, experience, reputation names and colours, the bar,
//! the world-step counter and mission entries.
//! Rules: docs/specs/tab-menu.md §3, §4.5, §6.3, §6.5, §7.3–§7.5, §8.2,
//! §8.4; docs/specs/character-info.md §14.

use std::cmp::Ordering;

use crate::color::Color;
use crate::rect::Rect;

use super::model::{FactionView, GameMode, SkillView};

/// The menu's tabs (§1 "Selected tab").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    /// Crew list and character panel.
    Crew,
    /// Location, missions and the event log.
    Mission,
    /// Factions (campaign).
    Reputation,
    /// The main sub.
    Submarine,
    /// The "Character" tab (talents).
    Talents,
}

impl Tab {
    /// The tab button style (§3.2).
    pub fn style(self) -> &'static str {
        match self {
            Self::Crew => "InfoFrameTabButton.Crew",
            Self::Mission => "InfoFrameTabButton.Mission",
            Self::Reputation => "InfoFrameTabButton.Reputation",
            Self::Submarine => "InfoFrameTabButton.Submarine",
            Self::Talents => "InfoFrameTabButton.Talents",
        }
    }

    /// The tab button's tool tip key (§3.2).
    pub fn tooltip_key(self) -> &'static str {
        match self {
            Self::Crew => "crew",
            Self::Mission => "mission",
            Self::Reputation => "reputation",
            Self::Submarine => "submarine",
            Self::Talents => "tabmenu.character",
        }
    }
}

/// The tab buttons in order for a mode (§3.2).
pub fn tabs_for(mode: GameMode, main_sub: bool) -> Vec<Tab> {
    let mut tabs = vec![Tab::Crew];
    if mode != GameMode::Test {
        tabs.push(Tab::Mission);
    }
    if mode == GameMode::Campaign {
        tabs.push(Tab::Reputation);
    }
    if main_sub {
        tabs.push(Tab::Submarine);
    }
    tabs.push(Tab::Talents);
    tabs
}

/// The tab selected at creation (§3.3): Crew when no level is loaded,
/// else the remembered one (which may have no button: quirk).
pub fn opening_tab(remembered: Tab, level_loaded: bool) -> Tab {
    if level_loaded { remembered } else { Tab::Crew }
}

/// The holder's height at creation (§3.1): min(trunc(0.97 h), trunc(h −
/// m (trunc(15 g) + 0.01 h))) with m = 2 in a campaign, else 1.
pub fn holder_height(inner_h: i32, g: f32, campaign: bool) -> i32 {
    let m = if campaign { 2.0 } else { 1.0 };
    let h = inner_h as f32;
    let a = (0.97 * h) as i32;
    let b = (h - m * ((15.0 * g).trunc() + 0.01 * h)) as i32;
    a.min(b)
}

/// A notification dot on a button (§2.4): a square of trunc(0.45 ×
/// button width) whose centre sits on the top-right corner.
pub fn dot_rect(button: Rect) -> Rect {
    let s = (button.w as f32 * 0.45) as i32;
    Rect::new(button.right() - s - (-s / 2), button.y - s / 2, s, s)
}

/// The crew panel's skill value (§4.5): "L" or "L (+d)" / "L (−d)".
pub fn panel_skill_value(level: f32, effective: f32) -> String {
    let l = level.trunc() as i32;
    if effective.round() == level.round() {
        return l.to_string();
    }
    let d = (effective - level).round() as i32;
    if d > 0 {
        format!("{l} (+{d})")
    } else {
        format!("{l} ({d})")
    }
}

/// The crew panel's skill colour (§4.5): white × (0.5 + level / 200) on
/// all four channels, truncated per channel.
pub fn panel_skill_color(level: f32) -> Color {
    let f = 0.5 + level / 200.0;
    let c = (255.0 * f).clamp(0.0, 255.0) as u8;
    Color::rgba(c, c, c, c)
}

/// The Character tab's skill change (§8.2): floor(effective − floor(level))
/// when floor(effective) ≠ floor(level).
pub fn character_skill_change(level: f32, effective: f32) -> Option<i32> {
    (effective.floor() != level.floor()).then(|| (effective - level.floor()).floor() as i32)
}

/// The change text of §8.2: "(+d)" or "(−d)".
pub fn change_text(d: i32) -> String {
    if d > 0 {
        format!("(+{d})")
    } else {
        format!("({d})")
    }
}

/// Job skills to show (outpost skills hidden), highest level first with
/// the .NET list sort (§4.5; `character-info.md` §4.1).
pub fn panel_skill_order(skills: &[SkillView]) -> Vec<SkillView> {
    let mut v: Vec<SkillView> = skills.iter().filter(|s| !s.outpost).cloned().collect();
    abyssal_content::jobs::sort::net_sort_by(&mut v, &|a: &SkillView, b: &SkillView| {
        b.level.total_cmp(&a.level)
    });
    v
}

/// The Character tab's order (§8.2): level descending, stable.
pub fn character_skill_order(skills: &[SkillView]) -> Vec<SkillView> {
    let mut v: Vec<SkillView> = skills.iter().filter(|s| !s.outpost).cloned().collect();
    v.sort_by(|a, b| b.level.partial_cmp(&a.level).unwrap_or(Ordering::Equal));
    v
}

/// Total experience needed to reach `level` (`character-info.md` §14):
/// 450 n + 250 n (n − 1).
pub fn experience_for_level(level: i32) -> i32 {
    450 * level + 250 * level * (level - 1)
}

/// The level of an experience amount (§14).
pub fn level_of(experience: i32) -> i32 {
    let mut n = 0;
    while experience_for_level(n + 1) <= experience {
        n += 1;
    }
    n
}

/// The footer's experience text and bar fill (§8.4): "e − e_L / e_next −
/// e_L".
pub fn experience_text(experience: i32) -> (String, f32) {
    let l = level_of(experience);
    let start = experience_for_level(l);
    let next = experience_for_level(l + 1);
    let have = experience - start;
    let need = next - start;
    let fill = if need > 0 {
        have as f32 / need as f32
    } else {
        1.0
    };
    (format!("{have} / {need}"), fill.clamp(0.0, 1.0))
}

/// A reputation tier (§7.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReputationTier {
    /// n < 0.2.
    VeryLow,
    /// 0.2 ≤ n < 0.4.
    Low,
    /// 0.4 ≤ n < 0.6.
    Neutral,
    /// 0.6 ≤ n < 0.8.
    High,
    /// n ≥ 0.8.
    VeryHigh,
}

impl ReputationTier {
    /// The tier of a normalised value.
    pub fn of(n: f32) -> Self {
        if n < 0.2 {
            Self::VeryLow
        } else if n < 0.4 {
            Self::Low
        } else if n < 0.6 {
            Self::Neutral
        } else if n < 0.8 {
            Self::High
        } else {
            Self::VeryHigh
        }
    }

    /// The name's text key.
    pub fn key(self) -> &'static str {
        match self {
            Self::VeryLow => "reputationverylow",
            Self::Low => "reputationlow",
            Self::Neutral => "reputationneutral",
            Self::High => "reputationhigh",
            Self::VeryHigh => "reputationveryhigh",
        }
    }

    /// The colour's style name and its vanilla value (fallback).
    pub fn color_style(self) -> (&'static str, Color) {
        match self {
            Self::VeryLow => ("ColorReputationVeryLow", Color::rgba(192, 60, 60, 255)),
            Self::Low => ("ColorReputationLow", Color::rgba(203, 145, 23, 255)),
            Self::Neutral => ("ColorReputationNeutral", Color::rgba(228, 217, 167, 255)),
            Self::High => ("ColorReputationHigh", Color::rgba(51, 152, 64, 255)),
            Self::VeryHigh => ("ColorReputationVeryHigh", Color::rgba(71, 160, 164, 255)),
        }
    }
}

/// `reputationformat` with the name and trunc(value) (§7.3, no rounding).
pub fn format_reputation(format: &str, name: &str, value: f32) -> String {
    format
        .replace("[reputationname]", name)
        .replace("[reputationvalue]", &(value.trunc() as i32).to_string())
}

/// The change this round (§7.5): trunc(value) − trunc(round start), or
/// `None` when 0.
pub fn reputation_change(value: f32, round_start: f32) -> Option<i32> {
    let c = value.trunc() as i32 - round_start.trunc() as i32;
    (c != 0).then_some(c)
}

/// The five bar segments and the outline rectangle of §7.5 steps 1–3.
pub fn bar_segments(r: Rect) -> ([Rect; 5], Rect) {
    let w5 = r.w / 5;
    let segs = std::array::from_fn(|i| Rect::new(r.x + w5 * i as i32, r.y, w5, r.h));
    (segs, Rect::new(r.x, r.y, 5 * w5, r.h))
}

/// The marker's x (§7.5 step 4): R.x + R.w × n with R.w = 5 trunc(w/5).
pub fn bar_marker_x(r: Rect, n: f32) -> f32 {
    r.x as f32 + (5 * (r.w / 5)) as f32 * n
}

/// The recovery tool tip applies (§7.5).
pub fn shows_recovery(f: &FactionView) -> bool {
    f.recovery_per_step > 0.0 && f.value < f.recovery_threshold
}

/// Factions by menu order, then by name (§7.4).
pub fn sort_factions(factions: &mut [FactionView]) {
    factions.sort_by(|a, b| {
        a.menu_order
            .cmp(&b.menu_order)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

/// World steps elapsed (§6.3): floor(duration / 600), at most 5.
pub fn world_steps(duration: f32) -> i32 {
    ((duration / 600.0).floor() as i32).min(5)
}

/// The remaining time text "m:ss" (§6.3).
pub fn remaining_text(duration: f32) -> String {
    let s = (duration / 600.0).min(5.0);
    let m = 10.0 - (s - s.floor()) * 10.0;
    let secs = ((m * 60.0) as i32).rem_euclid(60);
    format!("{}:{secs:02}", m as i32)
}

/// The mission entry icon size (§6.5): height of 'T' in `SubHeadingFont`
/// + 6 × height of 'T' in `Font`.
pub fn mission_icon_size(t_sub_heading: f32, t_font: f32) -> f32 {
    t_sub_heading + 6.0 * t_font
}

/// The difficulty indicator colour (§6.5): green → orange → red across
/// (count − 1) / 3.
pub fn difficulty_color(count: u32, green: Color, orange: Color, red: Color) -> Color {
    let t = (count.max(1) - 1) as f32 / 3.0;
    crate::hud::character::paint::gradient(t, &[green, orange, red])
}

/// Reputation element height (§7.4 equalisation): header + Σ (child +
/// spacing); the header is counted twice (quirk).
pub fn element_height(header: i32, children: &[i32], spacing: i32) -> i32 {
    header + children.iter().map(|c| c + spacing).sum::<i32>()
}
