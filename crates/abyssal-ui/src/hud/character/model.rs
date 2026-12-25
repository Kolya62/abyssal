// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the character HUD shows, filled by the client from the simulation
//! every frame. World positions are in the drawn frame (y up); the HUD turns
//! them into screen pixels with the frame's camera.
//! Rules: `docs/specs/character-hud.md`.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::afflictions::AfflictionPrefabs;

use crate::color::Color;
use crate::hud::inventory::{Icon, ItemId};
use crate::hud::portrait::Portrait;

/// The camera of the drawn frame (world → screen, y up in the world).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudCamera {
    /// View centre (world).
    pub position: [f32; 2],
    /// Screen pixels per world unit.
    pub zoom: f32,
    /// How far the view is turned (rad, clockwise on screen, `camera.md`
    /// §3.3): only positions turn, not what is drawn at them.
    pub rotation: f32,
    /// Screen size.
    pub screen: [f32; 2],
}

impl Default for HudCamera {
    fn default() -> Self {
        Self {
            position: [0.0; 2],
            zoom: 1.0,
            rotation: 0.0,
            screen: [1920.0, 1080.0],
        }
    }
}

impl HudCamera {
    /// World point → screen pixel.
    pub fn to_screen(&self, p: [f32; 2]) -> [f32; 2] {
        let x = (p[0] - self.position[0]) * self.zoom;
        let y = (self.position[1] - p[1]) * self.zoom;
        let (s, c) = self.rotation.sin_cos();
        [
            x * c - y * s + self.screen[0] / 2.0,
            x * s + y * c + self.screen[1] / 2.0,
        ]
    }

    /// Screen pixel → world point.
    pub fn to_world(&self, s: [f32; 2]) -> [f32; 2] {
        let z = self.zoom.max(f32::EPSILON);
        let (x, y) = (s[0] - self.screen[0] / 2.0, s[1] - self.screen[1] / 2.0);
        let (sin, cos) = self.rotation.sin_cos();
        [
            self.position[0] + (x * cos + y * sin) / z,
            self.position[1] - (y * cos - x * sin) / z,
        ]
    }
}

/// A sprite sheet of the install: the whole sheet's source and its grid.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetIcon {
    /// Texture and source rectangle of the whole sheet.
    pub icon: Icon,
    /// Columns.
    pub columns: u32,
    /// Rows.
    pub rows: u32,
}

impl SheetIcon {
    /// Frame count.
    pub fn frames(&self) -> u32 {
        (self.columns * self.rows).max(1)
    }

    /// Source rectangle of a frame (clamped to the last one, like the
    /// original's sprite sheets).
    pub fn frame(&self, index: u32) -> [f32; 4] {
        let i = index.min(self.frames() - 1);
        let [x, y, w, h] = self.icon.source;
        let (cw, ch) = (w / self.columns.max(1) as f32, h / self.rows.max(1) as f32);
        let (c, r) = (i % self.columns.max(1), i / self.columns.max(1));
        [x + c as f32 * cw, y + r as f32 * ch, cw, ch]
    }
}

/// One affliction instance of a character (map order).
#[derive(Debug, Clone, PartialEq)]
pub struct HudAffliction {
    /// Prefab index.
    pub prefab: usize,
    /// Strength.
    pub strength: f32,
    /// Damage per second (`dps`).
    pub dps: f32,
    /// Limb health (`None` = whole body).
    pub limb_health: Option<usize>,
    /// Vitality decrease with the limb's multipliers (CH §6.2).
    pub vitality_decrease: f32,
    /// The limb health's vitality multiplier for this affliction.
    pub multiplier: f32,
}

/// One limb health of the health window's figure (§7.4).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HudLimb {
    /// The limb health's `name` (`HealthLimbName.<name>`; matched with
    /// limb types for `indicatorlimb`).
    pub name: String,
    /// `<Limb><Sprite>` (indicator sprite).
    pub sprite: Option<Icon>,
    /// `<HighlightSprite>`.
    pub highlight: Option<Icon>,
    /// `highlightarea` in sprite px (x, y, w, h).
    pub area: [f32; 4],
    /// Every limb of this limb health is severed.
    pub all_severed: bool,
    /// Some limb is severed or replaced by a prosthesis (figure darkened).
    pub lost: bool,
}

/// A character's health for the bar, the icons and the window.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HudHealth {
    /// The character.
    pub character: ItemId,
    /// The name shown in the health window.
    pub name: String,
    /// Job display name.
    pub job_name: Option<String>,
    /// Job icon and UI colour.
    pub job_icon: Option<(Icon, Color)>,
    /// The head (portrait, window name row).
    pub head: Option<Portrait>,
    /// Vitality.
    pub vitality: f32,
    /// Max vitality.
    pub max_vitality: f32,
    /// Min vitality (death threshold, negative).
    pub min_vitality: f32,
    /// Alive.
    pub alive: bool,
    /// Knocked down (incapacitated: unconscious, paralysed, critical).
    pub knocked_down: bool,
    /// Afflictions with strength > 0 in map order.
    pub afflictions: Vec<HudAffliction>,
    /// Limb healths.
    pub limbs: Vec<HudLimb>,
    /// The main limb's limb health.
    pub main_limb_health: Option<usize>,
    /// `<MedUISilhouette>`.
    pub silhouette: Option<SheetIcon>,
    /// `<MedUIExtra>`: the animation over the head's slot of the
    /// prosthesis panel.
    pub extra: Option<SheetIcon>,
    /// The limb health a prosthetic slot type belongs to.
    pub prosthetic_limbs: Vec<(u32, usize)>,
    /// The viewer may use the prosthesis panel (`inventory.md` §6.13).
    pub panel_access: bool,
    /// The health uses a window (`usehealthwindow`).
    pub uses_window: bool,
    /// No hull, or the hull's lethal pressure is above 0.
    pub in_pressure: bool,
    /// Oxygen available in the character's hull (`None`: no hull).
    pub hull_oxygen: Option<f32>,
}

/// One focus text line of a component (§10.1.1).
#[derive(Debug, Clone, PartialEq)]
pub struct FocusLine {
    /// The resolved text.
    pub text: String,
    /// Visible (cyan) or missing a requirement (grey).
    pub visible: bool,
}

/// The focused item (§10.1).
#[derive(Debug, Clone, PartialEq)]
pub struct FocusItem {
    /// The item.
    pub item: ItemId,
    /// Draw position (world).
    pub position: [f32; 2],
    /// Rect size (world px).
    pub size: [f32; 2],
    /// The item has a sprite.
    pub has_sprite: bool,
    /// Line 1: the name.
    pub name: String,
    /// Component lines (duplicates removed).
    pub lines: Vec<FocusLine>,
}

/// The focused character (§10.2).
#[derive(Debug, Clone, PartialEq)]
pub struct FocusCharacter {
    /// The character.
    pub character: ItemId,
    /// Its position (world).
    pub position: [f32; 2],
    /// Name.
    pub name: String,
    /// Name colour (§12.2).
    pub name_color: Color,
    /// `PlayHint` applies (a friendly pet).
    pub can_play: bool,
    /// `GrabHint` applies.
    pub can_grab: bool,
    /// `HealHint` applies.
    pub can_heal: bool,
    /// The character's title (NPCs not on team 1), shown below the name.
    pub title: Option<String>,
    /// The custom interaction hint (`npc-interactions.md` §6.4), formatted.
    pub hint: Option<String>,
}

/// A label candidate (§10.3).
#[derive(Debug, Clone, PartialEq)]
pub struct LabelItem {
    /// The item.
    pub item: ItemId,
    /// Prefab index (overlapping labels of one prefab are allowed).
    pub prefab: usize,
    /// Position (world).
    pub position: [f32; 2],
    /// Name.
    pub name: String,
}

/// Another character's name tag and health bar (§12).
#[derive(Debug, Clone, PartialEq)]
pub struct OtherCharacter {
    /// The character.
    pub character: ItemId,
    /// Draw position (world).
    pub position: [f32; 2],
    /// Name (`None`: no name tag).
    pub name: Option<String>,
    /// Name colour.
    pub name_color: Color,
    /// Alive.
    pub alive: bool,
    /// Displayed vitality / max (health bar), `None` when not shown.
    pub health: Option<f32>,
    /// The character is the controlled character's focused character.
    pub focused: bool,
    /// The title (NPCs not on team 1): a second name tag line.
    pub title: Option<String>,
    /// The character offers a campaign interaction: the name tag is drawn
    /// at full alpha (§12.3).
    pub interaction: bool,
    /// The name is never faint: in a duel one has to see who is who (`net-pvp.md` §6).
    pub clear_name: bool,
    /// The mood of a pet (`pets.md` §9).
    pub mood: Option<MoodIcon>,
}

/// The icon above a pet.
#[derive(Debug, Clone, PartialEq)]
pub struct MoodIcon {
    /// Its style (`PetIcon.…`).
    pub style: &'static str,
    /// The head's draw position (world).
    pub head: [f32; 2],
}

/// The mark of an aimed sprayer (§13.4).
#[derive(Debug, Clone, PartialEq)]
pub struct SprayModel {
    /// `<Crosshair>`.
    pub crosshair: Option<Icon>,
    /// `<CrosshairPointer>`.
    pub pointer: Option<Icon>,
    /// Mean centre of the marked sections (world, drawn frame).
    pub center: [f32; 2],
    /// Width of one section (world px).
    pub section: f32,
    /// Sections across.
    pub across: u8,
}

/// A held ranged weapon's crosshair data (§13.3).
#[derive(Debug, Clone, PartialEq)]
pub struct CrosshairModel {
    /// `<Crosshair>`.
    pub crosshair: Option<Icon>,
    /// `<CrosshairPointer>`.
    pub pointer: Option<Icon>,
    /// `crosshairscale`.
    pub scale: f32,
    /// Barrel (world, drawn frame).
    pub barrel: [f32; 2],
    /// Body rotation (rad, counter-clockwise, y up).
    pub rotation: f32,
    /// Spread without the random factor (rad).
    pub spread: f32,
    /// Reloading.
    pub reloading: bool,
    /// The draw gates hold (Aim held, can aim, in a hand, no periscope).
    pub active: bool,
    /// The pointer keeps the crosshair's scale instead of showing the
    /// spread (turrets, `turrets.md` §13; UNVERIFIED pointer size).
    pub pointer_at_cursor_scale: bool,
}

/// An item the controlled character carries (treatment suggestions).
#[derive(Debug, Clone, PartialEq)]
pub struct CarriedItem {
    /// Game id.
    pub id: ItemId,
    /// Prefab identifier.
    pub identifier: String,
}

/// A treatment candidate's look (any item prefab).
#[derive(Debug, Clone, PartialEq)]
pub struct TreatmentItem {
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Inventory icon.
    pub icon: Option<Icon>,
    /// Icon colour.
    pub color: Color,
}

/// Texts the client formats once (bindings resolved, `texts.md` §4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HudLines {
    /// `itemmsgcontextualorders` (input names resolved).
    pub contextual: String,
    /// `itemmsg.morreoptionsavailable`.
    pub more: String,
    /// `hudbutton.healthinterface` with `[key]`.
    pub health_tooltip: String,
    /// `PlayHint` with `[key]`.
    pub play_hint: String,
    /// `GrabHint` with `[key]`.
    pub grab_hint: String,
    /// `HealHint` with `[key]`.
    pub heal_hint: String,
    /// The primary mouse button's display name.
    pub primary_mouse: String,
    /// `PressureHUDWarning`.
    pub pressure_warning: String,
    /// `OxygenHUDWarning`.
    pub oxygen_warning: String,
}

/// Everything the character HUD shows this frame.
#[derive(Debug, Clone, Default)]
pub struct CharHudModel {
    /// Affliction prefabs.
    pub afflictions: Arc<AfflictionPrefabs>,
    /// Affliction icons by prefab index.
    pub affliction_icons: Arc<HashMap<usize, Icon>>,
    /// The camera of the drawn frame.
    pub camera: HudCamera,
    /// The controlled character's health (`None`: no controlled character).
    pub own: Option<HudHealth>,
    /// The selected character's health (dragged or treated).
    pub selected: Option<HudHealth>,
    /// The controlled character's position (world).
    pub own_position: [f32; 2],
    /// The submarines' positions in the drawn frame, by index (progress
    /// bars follow their parent sub, §10.4).
    pub sub_positions: Vec<[f32; 2]>,
    /// Stun (s).
    pub stun: f32,
    /// Incapacitated.
    pub incapacitated: bool,
    /// Locked HUD (§1).
    pub hud_locked: bool,
    /// The controlled character allows input.
    pub allow_input: bool,
    /// The focused item.
    pub focus: Option<FocusItem>,
    /// The focused character.
    pub focus_character: Option<FocusCharacter>,
    /// Label mode candidates (`Some` while `ShowInteractionLabels` is held).
    pub labels: Option<Vec<LabelItem>>,
    /// Other characters.
    pub others: Vec<OtherCharacter>,
    /// The held weapon's crosshair.
    pub crosshair: Option<CrosshairModel>,
    /// The held sprayer's mark on the wall (§13.4).
    pub spray: Option<SprayModel>,
    /// Items the controlled character carries (recursively).
    pub carried: Vec<CarriedItem>,
    /// Treatment item looks by identifier (lower case).
    pub treatment_items: HashMap<String, TreatmentItem>,
    /// Formatted texts.
    pub lines: HudLines,
    /// The mouse is on the inventory.
    pub mouse_on_inventory: bool,
    /// Items are dragged.
    pub dragging: bool,
    /// An inventory slot is selected (hovered).
    pub slot_selected: bool,
    /// The controlled character's animation is CPR.
    pub doing_cpr: bool,
    /// The game is paused (animations stop).
    pub paused: bool,
}
