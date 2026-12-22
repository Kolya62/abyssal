// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the inventory interface shows, filled by the client from the
//! simulation every frame, and the backend it calls to act.
//! Rules: `docs/specs/inventory-hud.md` §1, §10.

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::color::Color;

/// An item's game id.
pub type ItemId = u16;

/// An inventory, as the simulation numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InvKey(pub u32);

/// A sprite of the install: texture, source rectangle in texels and the
/// origin as a fraction of the source size.
#[derive(Debug, Clone, PartialEq)]
pub struct Icon {
    /// The texture file.
    pub texture: Arc<Path>,
    /// Source rectangle: x, y, w, h (resolved; never zero-sized).
    pub source: [f32; 4],
    /// Origin (0…1 of the source size).
    pub origin: [f32; 2],
}

/// The contained-state indicator of a container (§5.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Indicator {
    /// Value 0…1.
    pub value: f32,
    /// Style suffix (`ContainedStateIndicator.<style>`); `Default` when
    /// the attribute is absent.
    pub style: String,
    /// The style is not the default one (pulsates when low).
    pub custom_style: bool,
}

/// An item's own container as the interface needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct HudContainer {
    /// The inventory.
    pub inv: InvKey,
    /// Slot contents (stack order).
    pub slots: Vec<Vec<ItemId>>,
    /// Per-slot stack limit of the slot's first item (0 for empty slots).
    pub slot_limits: Vec<i32>,
    /// `slotsperrow`.
    pub slots_per_row: usize,
    /// `drawinventory`.
    pub draw_inventory: bool,
    /// `allowdraganddrop`.
    pub allow_drag_and_drop: bool,
    /// The inventory is locked.
    pub locked: bool,
    /// `keepopenwhenequipped`.
    pub keep_open_when_equipped: bool,
    /// `movableframe`.
    pub movable_frame: bool,
    /// The indicator, when shown and the capacity is > 0.
    pub indicator: Option<Indicator>,
    /// `showconditionincontainedstateindicator` (the condition bar moves
    /// inside the slot).
    pub condition_in_indicator: bool,
    /// Slot icons per slot.
    pub slot_icons: Vec<Option<Icon>>,
    /// The owner is not interactable for the player team (slots greyed).
    pub non_interactable: bool,
}

/// One item.
#[derive(Debug, Clone, PartialEq)]
pub struct HudItem {
    /// Game id.
    pub id: ItemId,
    /// Prefab identifier (stack comparisons, tag checks).
    pub identifier: String,
    /// Display name (localized).
    pub name: String,
    /// Inventory icon, else the world sprite.
    pub icon: Option<Icon>,
    /// Icon colour (§5.2).
    pub color: Color,
    /// Condition.
    pub condition: f32,
    /// Max condition.
    pub max_condition: f32,
    /// `hideconditionbar`.
    pub hide_condition_bar: bool,
    /// `hideconditionintooltip`.
    pub hide_condition_in_tooltip: bool,
    /// The prefab's `maxstacksize` (no inventory).
    pub prefab_max_stack: i32,
    /// Allowed slot combinations.
    pub allowed_slots: Vec<u32>,
    /// Interactable by the controlled character.
    pub interactable: bool,
    /// Stuck in a hand.
    pub stuck_in_hand: bool,
    /// Some holdable cannot be unheld.
    pub cannot_be_unheld: bool,
    /// Tagged `medical` (healing cooldown overlay).
    pub medical: bool,
    /// Quality level (0 = none).
    pub quality: i32,
    /// Has a `Quality` component.
    pub has_quality: bool,
    /// Stolen.
    pub illegitimate: bool,
    /// The item's own first container.
    pub container: Option<HudContainer>,
    /// The description of the tooltip (§9.3 step 6, already built: the
    /// item's description or the ID-card text), without the component
    /// lines and the contents list.
    pub description: String,
    /// The `Wearable` tooltip hook lines in component order (§9.4,
    /// [`super::equipment::wearable_lines`]).
    pub equipment: Vec<super::equipment::EquipmentLine>,
    /// `showcontentsintooltip`: distinct contained item names and their
    /// counts, in slot order (§9.3 step 6).
    pub contents: Vec<(String, usize)>,
    /// Mod package line (name, accent colour) for non-vanilla prefabs.
    pub package: Option<(String, Color)>,
    /// The item teaches recipes: the crew knows all of them already.
    pub recipes_known: Option<bool>,
    /// Skills one should have to use it: name, level and the controlled
    /// character's own level (§9.3 step 9).
    pub skill_hints: Vec<(String, f32, i32)>,
    /// What the crew is told about it (§5.6).
    pub mark: Option<ItemMark>,
    /// Of no use in the open health window (§5.2): drawn faint.
    pub dimmed: bool,
}

/// An order about an item (§5.6 steps 1–2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemMark {
    /// Leave it alone.
    Ignored,
    /// Take it apart.
    Deconstruct,
}

impl ItemMark {
    /// The tooltip of its icon.
    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Ignored => "tooltip.ignored",
            Self::Deconstruct => "tooltip.markedfordeconstruction",
        }
    }

    /// The order a click on its icon gives.
    pub fn undo(self) -> &'static str {
        match self {
            Self::Ignored => "unignorethis",
            Self::Deconstruct => "dontdeconstructthis",
        }
    }
}

impl HudItem {
    /// Some non-`Any` combination exists and more than one combination
    /// (§6.4 "shows an equip button").
    pub fn has_equip_choice(&self) -> bool {
        self.allowed_slots.len() > 1
            && self
                .allowed_slots
                .iter()
                .any(|&c| c != abyssal_content::prefabs::inventory::slot::ANY)
    }

    /// May go into a general slot.
    pub fn allowed_in_any(&self) -> bool {
        self.allowed_slots
            .contains(&abyssal_content::prefabs::inventory::slot::ANY)
    }

    /// Not at full condition.
    pub fn damaged(&self) -> bool {
        self.condition < self.max_condition
    }

    /// Condition fraction.
    pub fn condition_fraction(&self) -> f32 {
        if self.max_condition <= 0.0 {
            0.0
        } else {
            (self.condition / self.max_condition).clamp(0.0, 1.0)
        }
    }
}

/// A character inventory.
#[derive(Debug, Clone, PartialEq)]
pub struct HudCharacter {
    /// The character.
    pub owner: ItemId,
    /// The inventory.
    pub inv: InvKey,
    /// Slot types.
    pub types: Vec<u32>,
    /// Slot contents.
    pub slots: Vec<Vec<ItemId>>,
    /// Per-slot stack limit of the slot's first item.
    pub slot_limits: Vec<i32>,
    /// Locked (§2.12): no input, greyed.
    pub locked: bool,
    /// Why it is locked: hands cuffed (else both hands lost).
    pub handcuffed: bool,
    /// The character is dead: its empty health-interface slots are gone
    /// (§2.10 rule 2).
    pub dead: bool,
    /// Types of the prosthetic slots whose natural limb is still there.
    pub intact_limbs: u32,
}

/// The "augments and prostheses" panel of the open health window (§2.8,
/// `character-hud.md` §7.3): where the slots of its owner go.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthPanel {
    /// The character of the window.
    pub owner: ItemId,
    /// The panel: slots without a limb are stacked from its top left.
    pub area: crate::rect::Rect,
    /// The highlight area of the limb of a slot type.
    pub limbs: Vec<(u32, crate::rect::Rect)>,
    /// This frame of the `<MedUIExtra>` animation.
    pub overlay: Option<Icon>,
}

impl HudCharacter {
    /// Does the character have `item` equipped (first item of a non-`Any`
    /// slot, `inventory.md` §6.9)?
    pub fn has_equipped(&self, item: ItemId) -> bool {
        self.slots.iter().zip(&self.types).any(|(s, &t)| {
            t != abyssal_content::prefabs::inventory::slot::ANY && s.first() == Some(&item)
        })
    }

    /// Is `item` in a slot of exactly type `t`?
    pub fn in_slot_type(&self, item: ItemId, t: u32) -> bool {
        self.slots
            .iter()
            .zip(&self.types)
            .any(|(s, &ty)| ty == t && s.contains(&item))
    }
}

/// The container window of the selected item (§4).
#[derive(Debug, Clone, PartialEq)]
pub struct HudWindow {
    /// The selected item.
    pub item: ItemId,
    /// The `<GuiFrame>` rect attributes (`None`: full-screen, centred
    /// grid).
    pub frame: Option<FrameSpec>,
    /// Label text (empty: none).
    pub label: String,
    /// The container type line and its tooltip (§4.5).
    pub container_type: Option<(String, String)>,
    /// Show the sort button.
    pub sort_button: bool,
    /// Show the merge button.
    pub merge_button: bool,
}

/// An item container laid out inside a machine interface (the reactor's
/// fuel window, fabricator and deconstructor holders): §3.1 with a target
/// rectangle, drawn without a frame of its own
/// (`machine-interfaces.md` §5.2, `fabricators.md` §8.1).
#[derive(Debug, Clone, PartialEq)]
pub struct HudEmbedded {
    /// The machine item.
    pub item: ItemId,
    /// The container (any of the item's containers).
    pub container: HudContainer,
    /// The target rectangle of the slot grid.
    pub area: crate::rect::Rect,
}

/// A `<GuiFrame>` rect transform (`gui-layout.md` §11.4).
#[derive(Debug, Clone, PartialEq)]
pub struct FrameSpec {
    /// `relativesize`.
    pub relative_size: [f32; 2],
    /// `minsize`.
    pub min_size: [i32; 2],
    /// `maxsize`.
    pub max_size: [i32; 2],
    /// `anchor`.
    pub anchor: crate::rect::Anchor,
    /// `pivot`.
    pub pivot: crate::rect::Anchor,
    /// `relativeoffset`.
    pub relative_offset: [f32; 2],
    /// `absoluteoffset`.
    pub absolute_offset: [i32; 2],
    /// `style` (vanilla `ItemUI`).
    pub style: String,
    /// `draggable`.
    pub draggable: bool,
}

impl FrameSpec {
    /// Reads a `<GuiFrame>` element.
    pub fn parse(el: &abyssal_xml::Element) -> Self {
        use abyssal_xml::values::{parse_bool, parse_vec2};
        let v2 = |n: &str, d: [f32; 2]| el.attr(n).map_or(d, |v| parse_vec2(v).unwrap_or([0.0; 2]));
        let point = |n: &str, d: [i32; 2]| {
            let v = v2(n, [d[0] as f32, d[1] as f32]);
            [v[0] as i32, v[1] as i32]
        };
        let anchor = el.attr("anchor").map_or(crate::rect::Anchor::TopLeft, |a| {
            crate::rect::Anchor::parse_exact(a.trim()).unwrap_or(crate::rect::Anchor::TopLeft)
        });
        let pivot = el.attr("pivot").map_or(anchor, |a| {
            crate::rect::Anchor::parse_exact(a.trim()).unwrap_or(crate::rect::Anchor::TopLeft)
        });
        Self {
            relative_size: v2("relativesize", [1.0, 1.0]),
            min_size: point("minsize", [0, 0]),
            max_size: point("maxsize", [i32::MAX, i32::MAX]),
            anchor,
            pivot,
            relative_offset: v2("relativeoffset", [0.0, 0.0]),
            absolute_offset: point("absoluteoffset", [0, 0]),
            style: el.attr("style").unwrap_or("ItemUI").trim().to_owned(),
            draggable: el
                .attr("draggable")
                .and_then(|v| parse_bool(v).ok())
                .unwrap_or(true),
        }
    }
}

/// The fixed sprites of `InventoryUIAtlas.png` (§2.1, §5.7, §6.4).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HudAtlas {
    /// `Content/UI/InventoryUIAtlas.png`, resolved.
    pub inventory: Option<Arc<Path>>,
}

/// Everything the interface shows this frame.
#[derive(Debug, Clone, Default)]
pub struct HudModel {
    /// Items by id (every item shown or dragged).
    pub items: HashMap<ItemId, HudItem>,
    /// The controlled character's inventory (`None`: not drawn).
    pub own: Option<HudCharacter>,
    /// The own inventory is not drawn: a controller C uses hides the HUD
    /// (`turret-hud.md` §2.2).
    pub own_hidden: bool,
    /// The selected (grabbed) character's inventory, when accessible.
    pub grabbed: Option<HudCharacter>,
    /// The container window of the selected item.
    pub window: Option<HudWindow>,
    /// Containers drawn inside machine interfaces.
    pub embedded: Vec<HudEmbedded>,
    /// Frames of the selected item's other interfaces: clicks inside them
    /// do not close the container window (`machine-interfaces.md` §2.6).
    pub other_frames: Vec<crate::rect::Rect>,
    /// A health window is open (hook: Right layout, treatment drops).
    pub health_window_open: bool,
    /// Its prosthesis panel, when that is on.
    pub health_panel: Option<HealthPanel>,
    /// The controlled character has a selected item (dragging to the world
    /// is off).
    pub has_selected_item: bool,
    /// The planter the first dragged item would be planted in
    /// (`growables.md` §15.3).
    pub planting: Option<Planting>,
    /// The focused item in the world and its name (drag label, drops).
    pub focused_item: Option<(ItemId, String)>,
    /// The focused character and its name (drag-and-drop give).
    pub focused_character: Option<(ItemId, String)>,
    /// Display names of the ten inventory bindings.
    pub hotkey_names: Vec<String>,
    /// Display names of the take-one and take-half bindings.
    pub take_keys: [String; 2],
    /// Display name of the `Command` binding.
    pub command_key: String,
    /// Fixed atlas sprites.
    pub atlas: HudAtlas,
    /// The symbols of items to be ignored and to be deconstructed.
    pub marks: [Option<(Icon, Color)>; 2],
}

/// Where a dragged seed can go.
#[derive(Debug, Clone, PartialEq)]
pub struct Planting {
    /// The planter.
    pub planter: ItemId,
    /// Its name.
    pub name: String,
    /// The seed slot of its interface; `None`: the planter itself is in
    /// focus.
    pub slot: Option<crate::rect::Rect>,
    /// The item is a seed.
    pub seed: bool,
    /// It can be planted now.
    pub fits: bool,
}

impl HudModel {
    /// An item by id.
    pub fn item(&self, id: ItemId) -> Option<&HudItem> {
        self.items.get(&id)
    }
}

/// The quick action kinds the interface triggers (§8.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickKind {
    /// Double click: everything allowed.
    DoubleClick,
    /// Equip button: no swap, no treatment.
    EquipButton,
    /// Number key: no swap.
    Hotkey,
}

/// The quick action an item would run (`inventory.md` §12.3); the name is
/// the `QuickUseAction.<name>` suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickUse {
    /// Nothing.
    None,
    /// Treatment (health window hook).
    UseTreatment,
    /// Equip.
    Equip,
    /// Unequip.
    Unequip,
    /// Does nothing (quirk).
    Drop,
    /// Into the selected container.
    PutToContainer,
    /// Into the selected character.
    PutToCharacter,
    /// From another character.
    TakeFromCharacter,
    /// From a container.
    TakeFromContainer,
    /// Into a held container.
    PutToEquippedItem,
    /// Prosthesis interface (hook).
    OpenProstheticInterface,
}

impl QuickUse {
    /// The text tag suffix.
    pub fn tag(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::UseTreatment => "UseTreatment",
            Self::Equip => "Equip",
            Self::Unequip => "Unequip",
            Self::Drop => "Drop",
            Self::PutToContainer => "PutToContainer",
            Self::PutToCharacter => "PutToCharacter",
            Self::TakeFromCharacter => "TakeFromCharacter",
            Self::TakeFromContainer => "TakeFromContainer",
            Self::PutToEquippedItem => "PutToEquippedItem",
            Self::OpenProstheticInterface => "OpenProstheticInterface",
        }
    }
}

/// What a quick action did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QuickResult {
    /// The chosen action.
    pub action: Option<QuickUse>,
    /// Items that moved.
    pub moved: Vec<ItemId>,
    /// Containers that received items (*put to equipped item*).
    pub receivers: Vec<ItemId>,
}

/// What a slot drop did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DropResult {
    /// Items that moved.
    pub moved: Vec<ItemId>,
    /// Redirected to the automatic put (wrong own slot).
    pub redirected: bool,
    /// One of them is now a prosthesis with an install sound of its own.
    pub installed: bool,
}

/// The simulation side the interface queries and acts on (`inventory-hud.md`
/// §10). Every call happens on the client thread between ticks.
pub trait InventoryBackend {
    /// The inventory's own *can be put in slot* (drop glow).
    fn can_put(&self, inv: InvKey, slot: usize, item: ItemId) -> bool;
    /// Can a container item's first inventory take the item (automatic
    /// put probe)?
    fn container_can_take(&self, container: ItemId, item: ItemId) -> bool;
    /// Can a character take the item into a general slot?
    fn character_can_take(&self, character: ItemId, item: ItemId) -> bool;
    /// May the controlled character give items to this character by drag
    /// and drop (`inventory-hud.md` §8.5 step 3)?
    fn can_give_to(&self, character: ItemId, item: ItemId) -> bool;
    /// Stack limit of an item in an inventory slot.
    fn slot_limit(&self, item: ItemId, inv: InvKey, slot: usize) -> i32;
    /// The quick action `item` would run for `actor`; `selector` is the
    /// controlled character when `actor` is the grabbed one.
    fn quick_choice(
        &self,
        actor: ItemId,
        selector: Option<ItemId>,
        item: ItemId,
        kind: QuickKind,
        open_equipped: &[ItemId],
    ) -> QuickUse;
    /// Runs a quick action.
    fn quick_use(
        &mut self,
        actor: ItemId,
        selector: Option<ItemId>,
        items: &[ItemId],
        kind: QuickKind,
        open_equipped: &[ItemId],
    ) -> QuickResult;
    /// Drops dragged items onto a slot.
    fn drop_on_slot(&mut self, items: &[ItemId], inv: InvKey, slot: usize) -> DropResult;
    /// Puts dragged items into a focused container or gives them to a
    /// focused character; returns how many moved.
    fn put_into(&mut self, items: &[ItemId], target: ItemId) -> usize;
    /// Drops items to the floor.
    fn drop_to_floor(&mut self, items: &[ItemId]);
    /// Sorts a container item's inventory.
    fn sort(&mut self, container: ItemId);
    /// Merges a container item's stacks.
    fn merge(&mut self, container: ItemId);
    /// Where an item is now: inventory and slots.
    fn slots_of(&self, item: ItemId) -> Vec<(InvKey, usize)>;
    /// Can the controlled character still interact with the item (drags
    /// are trimmed and cancelled, §8.4)?
    fn can_interact(&self, item: ItemId) -> bool;
    /// Offers an item to the open health window (§8.5 step 1,
    /// `medical-treatment.md` §2.2): `mouse` is the drop point, `None` when
    /// the mouse position is ignored (quick use). True when the window
    /// took it (a treatment was applied, or a dead patient claimed it).
    fn treat(&mut self, _item: ItemId, _mouse: Option<[f32; 2]>) -> bool {
        false
    }
}

/// Game texts the interface needs (`abyssal-l10n`).
pub trait HudTexts {
    /// A game text by tag (case-insensitive), with the English fallback;
    /// `None` when missing.
    fn text(&self, tag: &str) -> Option<String>;
}
