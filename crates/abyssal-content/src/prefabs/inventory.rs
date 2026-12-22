// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Inventory data of an item prefab: stack sizes, the slot combinations of
//! its pickable components, and its item containers with their containable
//! rules and sub-containers.
//! Rules: `docs/specs/inventory.md` §3.1, §4.9, §6.1–§6.2, §6.9;
//! `docs/specs/item-containers.md` §2–§3.

use abyssal_xml::Element;
use abyssal_xml::values::{identifier_list, string_list};

use super::attrs::{bool_or, f32_or, i32_or, str_or, vec2_or};
use super::item::ComponentDef;

/// Character slot type flags (`inventory.md` §6.1).
pub mod slot {
    /// No type (a slot name that did not parse).
    pub const NONE: u32 = 0;
    /// A general slot.
    pub const ANY: u32 = 1;
    /// Right hand.
    pub const RIGHT_HAND: u32 = 2;
    /// Left hand.
    pub const LEFT_HAND: u32 = 4;
    /// Head.
    pub const HEAD: u32 = 8;
    /// Inner clothes.
    pub const INNER_CLOTHES: u32 = 16;
    /// Outer clothes.
    pub const OUTER_CLOTHES: u32 = 32;
    /// Headset.
    pub const HEADSET: u32 = 64;
    /// ID card.
    pub const CARD: u32 = 128;
    /// Bag.
    pub const BAG: u32 = 256;
    /// Health interface.
    pub const HEALTH_INTERFACE: u32 = 512;
    /// Right hand prosthetic.
    pub const RIGHT_HAND_PROSTHETIC: u32 = 1024;
    /// Left hand prosthetic.
    pub const LEFT_HAND_PROSTHETIC: u32 = 2048;
    /// Right leg prosthetic.
    pub const RIGHT_LEG_PROSTHETIC: u32 = 4096;
    /// Left leg prosthetic.
    pub const LEFT_LEG_PROSTHETIC: u32 = 8192;
    /// Both hand slots.
    pub const HANDS: u32 = RIGHT_HAND | LEFT_HAND;
    /// The four prosthetic slots.
    pub const PROSTHETICS: u32 =
        RIGHT_HAND_PROSTHETIC | LEFT_HAND_PROSTHETIC | RIGHT_LEG_PROSTHETIC | LEFT_LEG_PROSTHETIC;
    /// Health interface and prosthetic slots.
    pub const HEALTH_INTERFACE_SLOTS: u32 = HEALTH_INTERFACE | PROSTHETICS;

    /// Every named flag with its data-format name.
    pub const NAMES: [(&str, u32); 15] = [
        ("None", NONE),
        ("Any", ANY),
        ("RightHand", RIGHT_HAND),
        ("LeftHand", LEFT_HAND),
        ("Head", HEAD),
        ("InnerClothes", INNER_CLOTHES),
        ("OuterClothes", OUTER_CLOTHES),
        ("Headset", HEADSET),
        ("Card", CARD),
        ("Bag", BAG),
        ("HealthInterface", HEALTH_INTERFACE),
        ("RightHandProsthetic", RIGHT_HAND_PROSTHETIC),
        ("LeftHandProsthetic", LEFT_HAND_PROSTHETIC),
        ("RightLegProsthetic", RIGHT_LEG_PROSTHETIC),
        ("LeftLegProsthetic", LEFT_LEG_PROSTHETIC),
    ];

    /// Parses one slot type name **case-sensitively**, or a decimal number
    /// taken as the raw flag value (§6.1). `None` when it does not parse.
    pub fn parse(name: &str) -> Option<u32> {
        let name = name.trim();
        if let Some((_, v)) = NAMES.iter().find(|(n, _)| *n == name) {
            return Some(*v);
        }
        name.parse::<i64>().ok().and_then(|v| u32::try_from(v).ok())
    }

    /// Parses a slot type name case-insensitively (character file `<item
    /// slot=…>`, §6.12).
    pub fn parse_ignore_case(name: &str) -> Option<u32> {
        let name = name.trim();
        NAMES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| *v)
    }

    /// The name of a single flag (or the number for combinations).
    pub fn name(flags: u32) -> String {
        NAMES
            .iter()
            .find(|(_, v)| *v == flags)
            .map_or_else(|| flags.to_string(), |(n, _)| (*n).to_owned())
    }
}

/// Parses a `slots` attribute (§6.2): alternatives separated by `,`, each a
/// `+`-joined list of slot names that must all be used. `bothhands`
/// (case-insensitive, written without surrounding spaces) replaces what the
/// alternative accumulated before it. An unknown name is an error.
pub fn parse_combinations(value: &str) -> Result<Vec<u32>, String> {
    let mut out = Vec::new();
    for alternative in value.split(',') {
        let mut flags = 0u32;
        for name in alternative.split('+') {
            if name.eq_ignore_ascii_case("bothhands") {
                flags = slot::HANDS;
                continue;
            }
            match slot::parse(name) {
                Some(v) => flags |= v,
                None => return Err(format!("invalid inventory slot type \"{}\"", name.trim())),
            }
        }
        out.push(flags);
    }
    Ok(out)
}

/// Kind of a `Pickable`-derived component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickableKind {
    /// `Pickable`.
    Pickable,
    /// `Holdable` and the components derived from it (`MeleeWeapon`,
    /// `Throwable`).
    Holdable,
    /// `Wearable`.
    Wearable,
    /// `IdCard`.
    IdCard,
    /// `Planter` (default slots `None`).
    Planter,
}

impl PickableKind {
    /// The kind of a component element name (lowercase), if it derives from
    /// `Pickable`. The list follows the component names that carry
    /// `slots` in the install data.
    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "pickable" => Self::Pickable,
            "holdable" | "meleeweapon" | "throwable" => Self::Holdable,
            "wearable" => Self::Wearable,
            "idcard" => Self::IdCard,
            "planter" => Self::Planter,
            _ => return None,
        })
    }
}

/// A `Pickable`-derived component (§6.2).
#[derive(Debug, Clone, PartialEq)]
pub struct PickableDef {
    /// Index among the item's components.
    pub component: usize,
    /// Kind.
    pub kind: PickableKind,
    /// Allowed slot combinations in attribute order.
    pub combinations: Vec<u32>,
    /// A `slots` value that failed to parse: the component is not created
    /// for any item of the prefab (§6.2).
    pub error: Option<String>,
    /// `attachable` (holdables).
    pub attachable: bool,
    /// `canbeunheld` (holdables, default true).
    pub can_be_unheld: bool,
    /// `autoequipwhenfull` (wearables, default true).
    pub auto_equip_when_full: bool,
    /// `prostheticslimbtypes` (wearables), as written.
    pub prosthetic_limb_types: Vec<String>,
    /// `pickingtime` in seconds.
    pub picking_time: f32,
}

/// A containable rule (`item-containers.md` §3.2).
#[derive(Debug, Clone, PartialEq)]
pub struct ContainableDef {
    /// Identifiers or tags that match (lowercase).
    pub identifiers: Vec<String>,
    /// Identifiers or tags that never match (lowercase).
    pub excluded: Vec<String>,
    /// `allowvariants`.
    pub allow_variants: bool,
    /// `characterinventoryslottype` (`None` = 0).
    pub slot_type: u32,
    /// `excludebroken` (default true).
    pub exclude_broken: bool,
    /// `excludefullcondition`.
    pub exclude_full_condition: bool,
    /// `hide`.
    pub hide: bool,
    /// `itempos`, only when present.
    pub item_pos: Option<[f32; 2]>,
    /// `rotation` in degrees.
    pub rotation: f32,
    /// `setactive`.
    pub set_active: bool,
    /// `blameequipperfordeath`.
    pub blame_equipper: bool,
    /// `allowbotrefills`.
    pub allow_bot_refills: bool,
    /// Types (`type` attribute, lowercase) of the `<StatusEffect>` children,
    /// in order.
    pub effects: Vec<String>,
    /// The `<StatusEffect>` children, loaded (`status-effects.md` §4.3);
    /// names are not checked against registries here.
    pub effect_defs: Vec<std::sync::Arc<crate::status_effects::StatusEffectDef>>,
}

impl ContainableDef {
    /// Does an item with this identifier, tags and variant parent match
    /// (§3.3)? All comparisons ignore ASCII case.
    pub fn matches(&self, identifier: &str, tags: &[String], variant_of: Option<&str>) -> bool {
        let has = |list: &[String], name: &str| list.iter().any(|s| s.eq_ignore_ascii_case(name));
        if has(&self.excluded, identifier) || tags.iter().any(|t| has(&self.excluded, t)) {
            return false;
        }
        has(&self.identifiers, identifier)
            || tags.iter().any(|t| has(&self.identifiers, t))
            || (self.allow_variants && variant_of.is_some_and(|v| has(&self.identifiers, v)))
    }

    /// Matching by one identifier-or-tag (§3.3, sub-container search).
    pub fn matches_name(&self, name: &str) -> bool {
        let has = |list: &[String]| list.iter().any(|s| s.eq_ignore_ascii_case(name));
        has(&self.identifiers) && !has(&self.excluded)
    }
}

/// A `<SubContainer>` (§3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct SubContainerDef {
    /// Slots (default 1, negative → 0).
    pub capacity: usize,
    /// Per-slot limit (default: the container's).
    pub max_stack_size: i32,
    /// `autoinject`.
    pub auto_inject: bool,
    /// Its containables.
    pub containables: Vec<ContainableDef>,
}

/// An `<Upgrade gameversion=…>` that touches an item container
/// (`submarine-format.md` §8.3).
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerUpgrade {
    /// `gameversion` as written.
    pub game_version: String,
    /// `campaignsaveonly`: compared with the campaign save's version.
    pub campaign_only: bool,
    /// New `maxstacksize` (on the upgrade element or its container child).
    pub max_stack_size: Option<i32>,
    /// Replacement containables of the main slots, which from then on hold
    /// for every slot (empty = unchanged).
    pub containables: Vec<ContainableDef>,
    /// `<ClearSubContainerRestrictions>`: the last slots, as many as the
    /// container has main ones, take whole stacks and lose their icons.
    pub clear_sub_containers: bool,
}

/// An `<ItemContainer>` component (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemContainerDef {
    /// Index among the item's components.
    pub component: usize,
    /// `capacity` as written (main container capacity, not clamped).
    pub capacity_raw: i32,
    /// `maxstacksize` (< 1 → 1).
    pub max_stack_size: i32,
    /// `hideitems`.
    pub hide_items: bool,
    /// `itempos`.
    pub item_pos: [f32; 2],
    /// `iteminterval`.
    pub item_interval: [f32; 2],
    /// `itemsperrow`.
    pub items_per_row: i32,
    /// `itemrotation` in degrees.
    pub item_rotation: f32,
    /// `drawinventory`.
    pub draw_inventory: bool,
    /// `allowdraganddrop`.
    pub allow_drag_and_drop: bool,
    /// `allowswappingcontaineditems`.
    pub allow_swapping_contained_items: bool,
    /// `quickusemovesitemsinside`.
    pub quick_use_moves_items_inside: bool,
    /// `autointeractwithcontained`.
    pub auto_interact_with_contained: bool,
    /// `autointeractwithcontainedtags`.
    pub auto_interact_tags: Vec<String>,
    /// `allowaccess`.
    pub allow_access: bool,
    /// `accessonlywhenbroken`.
    pub access_only_when_broken: bool,
    /// `allowaccesswhendropped`.
    pub allow_access_when_dropped: bool,
    /// `containablerestrictions`.
    pub containable_restrictions: Vec<String>,
    /// `autofill`.
    pub autofill: bool,
    /// `spawnwithid` as written.
    pub spawn_with_id: String,
    /// `spawnwithidwhenbroken`.
    pub spawn_with_id_when_broken: bool,
    /// `spawnwithidonce`.
    pub spawn_with_id_once: bool,
    /// `autoinject`.
    pub auto_inject: bool,
    /// `autoinjectthreshold`.
    pub auto_inject_threshold: f32,
    /// `removecontaineditemsondeconstruct`.
    pub remove_contained_items_on_deconstruct: bool,
    /// `extrastacksize` (≥ 0).
    pub extra_stack_size: i32,
    /// `canbeselected`.
    pub can_be_selected: bool,
    /// `canbepicked`.
    pub can_be_picked: bool,
    /// Main slot containables.
    pub containables: Vec<ContainableDef>,
    /// Sub-containers in document order.
    pub sub_containers: Vec<SubContainerDef>,
    /// Legacy upgrades that touch this container.
    pub upgrades: Vec<ContainerUpgrade>,
    /// Client-side attributes (§2.1 UI rows, §2.2).
    pub ui: ContainerUiAttrs,
}

/// The client-side attributes of an `<ItemContainer>`
/// (`item-containers.md` §2.1 UI rows, §2.2; used by
/// `docs/specs/inventory-hud.md` and by the quick action priority of
/// `inventory.md` §12.3).
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerUiAttrs {
    /// `slotsperrow` (< 1 → 1).
    pub slots_per_row: i32,
    /// `showsortbutton`.
    pub show_sort_button: bool,
    /// `showmergebutton`.
    pub show_merge_button: bool,
    /// `showcontainertype` (default: `capacity` ≥ 8).
    pub show_container_type: bool,
    /// `uilabel`: `None` when absent, `Some("")` when empty.
    pub ui_label: Option<String>,
    /// `containedstateindicatorstyle`, if given.
    pub indicator_style: Option<String>,
    /// `containedstateindicatorslot` (−1).
    pub indicator_slot: i32,
    /// `showcontainedstateindicator`.
    pub show_indicator: bool,
    /// `showconditionincontainedstateindicator`.
    pub show_condition_in_indicator: bool,
    /// `showtotalstackcapacityincontainedstateindicator`.
    pub show_total_stack_capacity: bool,
    /// `keepopenwhenequipped`.
    pub keep_open_when_equipped: bool,
    /// `movableframe`.
    pub movable_frame: bool,
    /// The `<GuiFrame>` child (rect transform attributes and `style`).
    pub gui_frame: Option<Element>,
    /// Has a `<containedstateindicator>` sprite child (custom indicator).
    pub custom_indicator: bool,
}

impl ContainerUiAttrs {
    /// Reads the attributes of an `<ItemContainer>` element.
    pub fn parse(el: &Element) -> Self {
        Self {
            slots_per_row: i32_or(el, "slotsperrow", 5).max(1),
            show_sort_button: bool_or(el, "showsortbutton", true),
            show_merge_button: bool_or(el, "showmergebutton", true),
            show_container_type: bool_or(el, "showcontainertype", i32_or(el, "capacity", 5) >= 8),
            ui_label: el.attr("uilabel").map(|v| v.trim().to_owned()),
            indicator_style: el
                .attr("containedstateindicatorstyle")
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty()),
            indicator_slot: i32_or(el, "containedstateindicatorslot", -1),
            show_indicator: bool_or(el, "showcontainedstateindicator", true),
            show_condition_in_indicator: bool_or(
                el,
                "showconditionincontainedstateindicator",
                false,
            ),
            show_total_stack_capacity: bool_or(
                el,
                "showtotalstackcapacityincontainedstateindicator",
                false,
            ),
            keep_open_when_equipped: bool_or(el, "keepopenwhenequipped", false),
            movable_frame: bool_or(el, "movableframe", false),
            gui_frame: el.child("guiframe").cloned(),
            custom_indicator: el.child("containedstateindicator").is_some(),
        }
    }
}

impl ItemContainerDef {
    /// Main slot count (negative → 0).
    pub fn main_capacity(&self) -> usize {
        usize::try_from(self.capacity_raw).unwrap_or(0)
    }

    /// Total slot count: main slots plus every sub-container's.
    pub fn total_capacity(&self) -> usize {
        self.main_capacity()
            + self
                .sub_containers
                .iter()
                .map(|s| s.capacity)
                .sum::<usize>()
    }
}

/// Inventory data of an item prefab.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InventoryDef {
    /// Identifier (original spelling).
    pub identifier: String,
    /// Tags.
    pub tags: Vec<String>,
    /// Direct variant parent (`variantof` / `inherit`), if any.
    pub variant_of: Option<String>,
    /// Category flags ([`super::recipes::CATEGORIES`]).
    pub categories: u32,
    /// Maximum condition (`health`).
    pub max_condition: f32,
    /// Has a `<Body>`.
    pub has_body: bool,
    /// `canflipx`, `canflipy`.
    pub can_flip: [bool; 2],
    /// `maxstacksize` (1..63).
    pub max_stack_size: i32,
    /// `maxstacksizecharacterinventory` (−1 unset; ≤ 63).
    pub max_stack_size_character: i32,
    /// `maxstacksizeholdableorwearableinventory` (−1 unset; ≤ 63).
    pub max_stack_size_holdable: i32,
    /// `allowdroppingonswapwith` (identifiers or tags).
    pub allow_dropping_on_swap_with: Vec<String>,
    /// `waterproof`.
    pub waterproof: bool,
    /// `Pickable`-derived components in component order.
    pub pickables: Vec<PickableDef>,
    /// Item containers in component order.
    pub containers: Vec<ItemContainerDef>,
    /// Components with `canbecombined="true"`: (component, removeoncombined).
    pub combinable: Vec<(usize, bool)>,
    /// The item has own `OnContained` status effects (`item-containers.md`
    /// §6.3).
    pub on_contained_effects: bool,
    /// The item has own `OnNotContained` status effects.
    pub on_not_contained_effects: bool,
    /// Content errors found while reading (reported, not fatal).
    pub errors: Vec<String>,
}

/// Clamps an optional stack size attribute: −1 stays unset, else ≤ 63.
fn optional_stack(el: &Element, name: &str) -> i32 {
    let v = i32_or(el, name, -1);
    if v < 0 {
        -1
    } else {
        v.min(MAX_POSSIBLE_STACK_SIZE)
    }
}

/// The largest stack size anything can have (`inventory.md` §2.1).
// Matches original behaviour: the largest 6-bit value.
pub const MAX_POSSIBLE_STACK_SIZE: i32 = 63;

impl InventoryDef {
    /// Allowed slot combinations (§2.3): the union over all pickable
    /// components without a parse error, each once, in first-seen order.
    pub fn allowed_slots(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        for p in self.pickables.iter().filter(|p| p.error.is_none()) {
            for &c in &p.combinations {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        out
    }

    /// Has at least one usable pickable component.
    pub fn is_pickable(&self) -> bool {
        self.pickables.iter().any(|p| p.error.is_none())
    }

    /// A carried container owner (§3.2): a non-attachable holdable or a
    /// wearable.
    pub fn is_carried(&self) -> bool {
        self.pickables.iter().any(|p| {
            p.error.is_none()
                && match p.kind {
                    PickableKind::Holdable => !p.attachable,
                    PickableKind::Wearable => true,
                    _ => false,
                }
        })
    }

    /// Has an attachable holdable (positions, `item-containers.md` §8.1).
    pub fn attachable_holdable(&self) -> bool {
        self.pickables
            .iter()
            .any(|p| p.kind == PickableKind::Holdable && p.attachable)
    }

    /// Does the item allow being dropped when swapped with an item of this
    /// identifier and tags (§4.9)?
    pub fn allows_dropping_on_swap_with(&self, identifier: &str, tags: &[String]) -> bool {
        self.allow_dropping_on_swap_with.iter().any(|s| {
            s.eq_ignore_ascii_case(identifier) || tags.iter().any(|t| t.eq_ignore_ascii_case(s))
        })
    }

    /// Is the identifier or one of the tags equal to `name` (ignoring case)?
    pub fn is_or_has_tag(&self, name: &str) -> bool {
        self.identifier.eq_ignore_ascii_case(name)
            || self.tags.iter().any(|t| t.eq_ignore_ascii_case(name))
    }
}

/// Attribute names for the identifier and excluded lists, in precedence
/// order (`item-containers.md` §3.2).
const IDENTIFIER_ATTRS: [&str; 6] = ["items", "item", "identifiers", "tags", "identifier", "tag"];
const EXCLUDED_ATTRS: [&str; 6] = [
    "excludeditems",
    "excludeditem",
    "excludedidentifiers",
    "excludedtags",
    "excludedidentifier",
    "excludedtag",
];

fn first_list(el: &Element, names: &[&str]) -> Vec<String> {
    names
        .iter()
        .find_map(|n| el.attr(n))
        .map(|v| identifier_list(v).map(str::to_ascii_lowercase).collect())
        .unwrap_or_default()
}

/// Parses one `<Containable>`. `None` = skipped (no identifiers and no
/// exclusions), with the error pushed.
pub(crate) fn parse_containable(el: &Element, errors: &mut Vec<String>) -> Option<ContainableDef> {
    let mut identifiers = first_list(el, &IDENTIFIER_ATTRS);
    if let Some(names) = el.attr("name") {
        // Legacy item names: kept as identifiers-or-tags (they cannot be
        // resolved to identifiers before the registry exists).
        errors.push(format!(
            "containable uses the legacy \"name\" attribute (\"{names}\"); use identifiers instead"
        ));
        identifiers.extend(identifier_list(names).map(str::to_ascii_lowercase));
    }
    let excluded = first_list(el, &EXCLUDED_ATTRS);
    if identifiers.is_empty() && excluded.is_empty() {
        errors.push("containable without identifiers or excluded identifiers".to_owned());
        return None;
    }
    Some(ContainableDef {
        identifiers,
        excluded,
        allow_variants: bool_or(el, "allowvariants", true),
        slot_type: el
            .attr("characterinventoryslottype")
            .and_then(slot::parse_ignore_case)
            .unwrap_or(slot::NONE),
        exclude_broken: bool_or(el, "excludebroken", true),
        exclude_full_condition: bool_or(el, "excludefullcondition", false),
        hide: bool_or(el, "hide", false),
        item_pos: el.attr("itempos").map(|_| vec2_or(el, "itempos", [0.0; 2])),
        rotation: f32_or(el, "rotation", 0.0),
        set_active: bool_or(el, "setactive", false),
        blame_equipper: bool_or(el, "blameequipperfordeath", false),
        allow_bot_refills: bool_or(el, "allowbotrefills", true),
        effects: el
            .children_named("statuseffect")
            .map(|s| str_or(s, "type").trim().to_ascii_lowercase())
            .collect(),
        effect_defs: el
            .children_named("statuseffect")
            .map(|s| {
                let (def, _) = crate::status_effects::parse_status_effect(
                    s,
                    &crate::status_effects::AcceptAll,
                    false,
                );
                std::sync::Arc::new(def)
            })
            .collect(),
    })
}

fn parse_containables(el: &Element, errors: &mut Vec<String>) -> Vec<ContainableDef> {
    el.children_named("containable")
        .filter_map(|c| parse_containable(c, errors))
        .collect()
}

fn parse_upgrades(item: &Element, errors: &mut Vec<String>) -> Vec<ContainerUpgrade> {
    let mut out = Vec::new();
    for up in item.children_named("upgrade") {
        let Some(version) = up.attr("gameversion") else {
            continue;
        };
        let child = up.child("itemcontainer");
        let max_stack_size = child
            .and_then(|c| c.attr("maxstacksize"))
            .or_else(|| up.attr("maxstacksize"))
            .and_then(|v| abyssal_xml::values::parse_i32(v).ok());
        let containables = child.map_or_else(Vec::new, |c| parse_containables(c, errors));
        if max_stack_size.is_none() && containables.is_empty() {
            continue;
        }
        out.push(ContainerUpgrade {
            game_version: version.trim().to_owned(),
            campaign_only: bool_or(up, "campaignsaveonly", false),
            max_stack_size,
            clear_sub_containers: !containables.is_empty()
                && child.is_some_and(|c| c.child("clearsubcontainerrestrictions").is_some()),
            containables,
        });
    }
    out
}

fn parse_container(
    el: &Element,
    component: usize,
    upgrades: Vec<ContainerUpgrade>,
    errors: &mut Vec<String>,
) -> ItemContainerDef {
    let max_stack_size = i32_or(el, "maxstacksize", 64).max(1);
    let capacity_raw = i32_or(el, "capacity", 5);
    ItemContainerDef {
        component,
        capacity_raw,
        max_stack_size,
        hide_items: bool_or(el, "hideitems", true),
        item_pos: vec2_or(el, "itempos", [0.0; 2]),
        item_interval: vec2_or(el, "iteminterval", [0.0; 2]),
        items_per_row: i32_or(el, "itemsperrow", 100),
        item_rotation: f32_or(el, "itemrotation", 0.0),
        draw_inventory: bool_or(el, "drawinventory", true),
        allow_drag_and_drop: bool_or(el, "allowdraganddrop", true),
        allow_swapping_contained_items: bool_or(el, "allowswappingcontaineditems", true),
        quick_use_moves_items_inside: bool_or(el, "quickusemovesitemsinside", true),
        auto_interact_with_contained: bool_or(el, "autointeractwithcontained", false),
        auto_interact_tags: identifier_list(str_or(el, "autointeractwithcontainedtags"))
            .map(str::to_ascii_lowercase)
            .collect(),
        allow_access: bool_or(el, "allowaccess", true),
        access_only_when_broken: bool_or(el, "accessonlywhenbroken", false),
        allow_access_when_dropped: bool_or(el, "allowaccesswhendropped", true),
        containable_restrictions: identifier_list(str_or(el, "containablerestrictions"))
            .map(str::to_ascii_lowercase)
            .collect(),
        autofill: bool_or(el, "autofill", true),
        spawn_with_id: str_or(el, "spawnwithid").to_owned(),
        spawn_with_id_when_broken: bool_or(el, "spawnwithidwhenbroken", false),
        spawn_with_id_once: bool_or(el, "spawnwithidonce", false),
        auto_inject: bool_or(el, "autoinject", false),
        auto_inject_threshold: f32_or(el, "autoinjectthreshold", 0.5),
        remove_contained_items_on_deconstruct: bool_or(
            el,
            "removecontaineditemsondeconstruct",
            false,
        ),
        extra_stack_size: i32_or(el, "extrastacksize", 0).max(0),
        can_be_selected: bool_or(el, "canbeselected", false),
        can_be_picked: bool_or(el, "canbepicked", false),
        containables: parse_containables(el, errors),
        sub_containers: el
            .children_named("subcontainer")
            .map(|s| SubContainerDef {
                capacity: usize::try_from(i32_or(s, "capacity", 1)).unwrap_or(0),
                max_stack_size: i32_or(s, "maxstacksize", max_stack_size).max(1),
                auto_inject: bool_or(s, "autoinject", false),
                containables: parse_containables(s, errors),
            })
            .collect(),
        upgrades,
        ui: ContainerUiAttrs::parse(el),
    }
}

fn effect_types(el: &Element, out: &mut Vec<String>) {
    for s in el.children_named("statuseffect") {
        out.push(str_or(s, "type").trim().to_ascii_lowercase());
    }
}

/// Reads the inventory data of an item prefab element (variants already
/// merged) whose components are `components`.
pub fn parse_inventory(
    el: &Element,
    identifier: &str,
    tags: &[String],
    components: &[ComponentDef],
) -> InventoryDef {
    let mut errors = Vec::new();
    let mut def = InventoryDef {
        categories: super::recipes::parse_categories(el),
        identifier: identifier.to_owned(),
        tags: tags.to_vec(),
        variant_of: abyssal_xml::variant::parent_identifier(el).map(str::to_owned),
        max_condition: f32_or(el, "health", 100.0),
        has_body: el.child("body").is_some(),
        can_flip: [
            bool_or(el, "canflipx", true),
            bool_or(el, "canflipy", el.child("holdable").is_none()),
        ],
        max_stack_size: i32_or(el, "maxstacksize", 1).clamp(1, MAX_POSSIBLE_STACK_SIZE),
        max_stack_size_character: optional_stack(el, "maxstacksizecharacterinventory"),
        max_stack_size_holdable: optional_stack(el, "maxstacksizeholdableorwearableinventory"),
        allow_dropping_on_swap_with: identifier_list(str_or(el, "allowdroppingonswapwith"))
            .map(str::to_owned)
            .collect(),
        waterproof: bool_or(el, "waterproof", false),
        ..InventoryDef::default()
    };
    let mut own_effects = Vec::new();
    effect_types(el, &mut own_effects);
    let mut upgrades = Some(parse_upgrades(el, &mut errors));
    for (index, c) in components.iter().enumerate() {
        let lower = c.name.to_ascii_lowercase();
        let e = &c.element;
        if lower != "itemcontainer" {
            effect_types(e, &mut own_effects);
        }
        if bool_or(e, "canbecombined", false) {
            def.combinable
                .push((index, bool_or(e, "removeoncombined", false)));
        }
        if let Some(kind) = PickableKind::of(&lower) {
            let default = if kind == PickableKind::Planter {
                "None"
            } else {
                "Any"
            };
            let raw = e.attr("slots").unwrap_or(default);
            let (combinations, error) = match parse_combinations(raw) {
                Ok(c) => (c, None),
                Err(msg) => (Vec::new(), Some(msg)),
            };
            if let Some(msg) = &error {
                errors.push(format!("component {}: {msg}", c.name));
            }
            def.pickables.push(PickableDef {
                component: index,
                kind,
                combinations,
                error,
                attachable: bool_or(e, "attachable", false),
                can_be_unheld: bool_or(e, "canbeunheld", true),
                auto_equip_when_full: bool_or(e, "autoequipwhenfull", true),
                prosthetic_limb_types: string_list(str_or(e, "prostheticslimbtypes"))
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect(),
                picking_time: f32_or(e, "pickingtime", 0.0),
            });
        }
        if lower == "itemcontainer" {
            // Prefab upgrades touch the first container (they name the
            // component element, which matches the first of that name).
            let ups = upgrades.take().unwrap_or_default();
            def.containers
                .push(parse_container(e, index, ups, &mut errors));
        }
    }
    def.on_contained_effects = own_effects.iter().any(|t| t == "oncontained");
    def.on_not_contained_effects = own_effects.iter().any(|t| t == "onnotcontained");
    def.errors = errors;
    def
}

#[cfg(test)]
mod tests {
    use super::*;

    fn components(el: &Element) -> Vec<ComponentDef> {
        el.children
            .iter()
            .filter(|c| !c.is("sprite") && !c.is("body") && !c.is("upgrade"))
            .map(|c| ComponentDef {
                name: c.name.clone(),
                element: c.clone(),
            })
            .collect()
    }

    fn parse(xml: &str) -> InventoryDef {
        let doc = abyssal_xml::Document::parse(xml).unwrap();
        let tags: Vec<String> = identifier_list(str_or(&doc.root, "tags"))
            .map(str::to_owned)
            .collect();
        let id = str_or(&doc.root, "identifier").to_owned();
        parse_inventory(&doc.root, &id, &tags, &components(&doc.root))
    }

    #[test]
    fn combinations() {
        assert_eq!(
            parse_combinations("Any,RightHand,LeftHand").unwrap(),
            vec![slot::ANY, slot::RIGHT_HAND, slot::LEFT_HAND]
        );
        assert_eq!(
            parse_combinations("RightHand+LeftHand").unwrap(),
            vec![slot::HANDS]
        );
        // bothhands replaces what came before it.
        assert_eq!(
            parse_combinations("Head+BothHands").unwrap(),
            vec![slot::HANDS]
        );
        assert_eq!(parse_combinations(" Any , 3").unwrap(), vec![1, 3]);
        // Names are case-sensitive.
        assert!(parse_combinations("any").is_err());
        assert_eq!(
            slot::parse_ignore_case("outerclothes"),
            Some(slot::OUTER_CLOTHES)
        );
    }

    #[test]
    fn container_and_stack_attributes() {
        let def = parse(
            r#"<Item identifier="cab" tags="container" maxstacksize="99" maxstacksizecharacterinventory="80">
                <Holdable slots="RightHand+LeftHand" attachable="true"/>
                <ItemContainer capacity="-2" maxstacksize="0" extrastacksize="-3">
                  <Containable tags="smallitem,mediumitem" excludeditems="mobilecontainer" hide="true"/>
                  <Containable excludeditem="x"/>
                  <Containable/>
                  <SubContainer capacity="3">
                    <Containable items="mobilecontainer" setactive="true">
                      <StatusEffect type="OnContaining"/>
                    </Containable>
                  </SubContainer>
                  <SubContainer maxstacksize="1" autoinject="true"/>
                </ItemContainer>
                <Upgrade gameversion="1.1.0.0" maxstacksize="64"><ItemContainer maxstacksize="64"/></Upgrade>
            </Item>"#,
        );
        assert_eq!(def.max_stack_size, 63);
        assert_eq!(def.max_stack_size_character, 63);
        assert_eq!(def.max_stack_size_holdable, -1);
        assert!(!def.is_carried() && def.attachable_holdable());
        let c = &def.containers[0];
        assert_eq!((c.capacity_raw, c.main_capacity()), (-2, 0));
        assert_eq!(c.max_stack_size, 1);
        assert_eq!(c.extra_stack_size, 0);
        // tags precede nothing earlier, so `tags` is the identifier list.
        assert_eq!(c.containables.len(), 2);
        assert_eq!(
            c.containables[0].identifiers,
            vec!["smallitem", "mediumitem"]
        );
        assert!(c.containables[0].hide && c.containables[0].exclude_broken);
        assert!(c.containables[1].identifiers.is_empty());
        assert_eq!(def.errors.len(), 1);
        assert_eq!(c.sub_containers.len(), 2);
        assert_eq!(c.sub_containers[0].capacity, 3);
        assert_eq!(c.sub_containers[0].max_stack_size, 1);
        assert_eq!(
            c.sub_containers[0].containables[0].effects,
            vec!["oncontaining"]
        );
        assert!(c.sub_containers[1].auto_inject);
        assert_eq!(c.total_capacity(), 4);
        assert_eq!(c.upgrades[0].max_stack_size, Some(64));
        assert_eq!(def.allowed_slots(), vec![slot::HANDS]);
    }

    #[test]
    fn containable_matching() {
        let def = parse(
            r#"<Item identifier="c"><ItemContainer>
                 <Containable items="wrench" tags="ignored" excludedtags="broken"/>
                 <Containable tags="smallitem" excludeditems="toolbox" allowvariants="false"/>
               </ItemContainer></Item>"#,
        );
        let a = &def.containers[0].containables[0];
        let b = &def.containers[0].containables[1];
        let tags = |t: &[&str]| t.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        // `items` wins over `tags`.
        assert!(a.matches("Wrench", &[], None));
        assert!(!a.matches("other", &tags(&["ignored"]), None));
        assert!(!a.matches("wrench", &tags(&["broken"]), None));
        assert!(a.matches("bigwrench", &[], Some("wrench")));
        assert!(b.matches("x", &tags(&["SmallItem"]), None));
        assert!(!b.matches("toolbox", &tags(&["smallitem"]), None));
        assert!(!b.matches("y", &[], Some("smallitem")));
        assert!(b.matches_name("smallitem") && !b.matches_name("toolbox"));
    }

    #[test]
    fn pickables_and_effects() {
        let def = parse(
            r#"<Item identifier="suit" allowdroppingonswapwith="diving">
                <Wearable slots="OuterClothes" autoequipwhenfull="false"><StatusEffect type="OnContained"/></Wearable>
                <Holdable slots="RightHand+LeftHand"/>
                <Pickable slots="Bogus"/>
                <Planter/>
                <ItemContainer><Containable items="a"><StatusEffect type="OnNotContained"/></Containable></ItemContainer>
            </Item>"#,
        );
        assert_eq!(def.pickables.len(), 4);
        assert!(def.pickables[2].error.is_some());
        assert_eq!(def.pickables[3].combinations, vec![slot::NONE]);
        assert_eq!(
            def.allowed_slots(),
            vec![slot::OUTER_CLOTHES, slot::HANDS, slot::NONE]
        );
        assert!(def.is_carried());
        assert!(!def.pickables[0].auto_equip_when_full);
        assert!(def.on_contained_effects && !def.on_not_contained_effects);
        assert!(def.allows_dropping_on_swap_with("x", &["Diving".to_owned()]));
    }
}
