// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Interaction data of item prefabs: how far an item can be reached, its
//! trigger rectangles and selection flags, and per component the pick and
//! select keys, required items and skills, and the `Controller` data.
//!
//! Rules: `docs/specs/interaction.md` §1.2 (item attributes), §1.3
//! (component attributes), §3.8 (required items), §8.1 (ladders), §9.1
//! (controllers). Errors are collected, never fatal (§17).

use abyssal_xml::Element;
use abyssal_xml::values::identifier_list;

use super::attrs::{bool_or, f32_or, str_or, vec2_or};
use super::inventory::PickableKind;
use super::item::ComponentDef;
use crate::characters::LimbType;
use crate::characters::read::XmlEnum;

/// Default reach of an item (px, §1.4).
// Matches original behaviour: default item interact distance.
pub const DEFAULT_INTERACT_DISTANCE: f32 = 120.0;

/// An input a component reacts to (§1.3 `pickkey`, `selectkey`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputKey {
    /// `Select` (the default).
    #[default]
    Select,
    /// `Use`.
    Use,
    /// `Aim`.
    Aim,
    /// Any other input type name (`Shoot`, `Grab`, …): never hit by the
    /// interaction routine except through its own input.
    Other,
}

impl InputKey {
    /// Parses an input type name, case-insensitive, with the legacy names
    /// `Action`/`ActionHit` (Use) and `Secondary`/`SecondaryHit` (Aim).
    /// `None` for names that are no input type.
    pub fn parse(name: &str) -> Option<Self> {
        let n = name.trim().to_ascii_lowercase();
        Some(match n.as_str() {
            "select" => Self::Select,
            "use" | "action" | "actionhit" => Self::Use,
            "aim" | "secondary" | "secondaryhit" => Self::Aim,
            "up"
            | "down"
            | "left"
            | "right"
            | "attack"
            | "run"
            | "togglerun"
            | "crouch"
            | "infotab"
            | "chat"
            | "radiochat"
            | "creworders"
            | "ragdoll"
            | "health"
            | "grab"
            | "dropitem"
            | "selectnextcharacter"
            | "selectpreviouscharacter"
            | "voice"
            | "radiovoice"
            | "localvoice"
            | "deselect"
            | "shoot"
            | "command"
            | "contextualcommand"
            | "toggleinventory"
            | "takeonefrominventoryslot"
            | "takehalffrominventoryslot"
            | "nextfiremode"
            | "previousfiremode"
            | "activechat"
            | "togglechatmode"
            | "chatbox"
            | "showinteractionlabels"
            | "scrollup"
            | "scrolldown" => Self::Other,
            _ => return None,
        })
    }
}

/// Relation of a required item rule (§1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequirementKind {
    /// Held in a hand slot.
    Equipped,
    /// Anywhere in the character's inventory.
    Picked,
    /// Inside the item itself (checked at use time, §10.2).
    Contained,
    /// The item's container (ignored by interaction).
    Container,
    /// Missing or unknown type.
    Other,
}

/// A `<RequiredItem>` rule of a component (§3.8).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemRequirement {
    /// Identifiers or tags, lowercase.
    pub identifiers: Vec<String>,
    /// Excluded identifiers or tags, lowercase.
    pub excluded: Vec<String>,
    /// Relation.
    pub kind: RequirementKind,
    /// `optional`.
    pub optional: bool,
    /// `ignoreineditor`.
    pub ignore_in_editor: bool,
    /// `requireempty`.
    pub require_empty: bool,
    /// `matchonempty`.
    pub match_on_empty: bool,
    /// `excludebroken` (default true).
    pub exclude_broken: bool,
    /// `allowvariants` (default true).
    pub allow_variants: bool,
    /// `msg` (a text tag for the UI hook).
    pub msg: String,
}

/// A `<RequiredSkill>` of a component.
#[derive(Debug, Clone, PartialEq)]
pub struct SkillRequirement {
    /// Skill identifier, lowercase.
    pub identifier: String,
    /// Required level.
    pub level: f32,
}

/// `UsableIn` of a controller (§9.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsableIn {
    /// Only out of water.
    Air,
    /// Only in water.
    Water,
    /// Anywhere.
    #[default]
    Both,
}

/// A `<limbposition>` of a controller (§9.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LimbPosition {
    /// The limb.
    pub limb: LimbType,
    /// Target, px from the item rect's top-left (unscaled).
    pub position: [f32; 2],
    /// `allowusinglimb`.
    pub allow_using_limb: bool,
}

/// `Controller` data (§9.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ControllerDef {
    /// `UserPos` (px relative to the item position).
    pub user_pos: [f32; 2],
    /// Forced facing: −1 left, +1 right, 0 none.
    pub direction: i8,
    /// Limb targets.
    pub limb_positions: Vec<LimbPosition>,
    /// `HideHUD`.
    pub hide_hud: bool,
    /// `HideAllItemComponentHUDs`.
    pub hide_all_component_huds: bool,
    /// `UsableIn`.
    pub usable_in: UsableIn,
    /// `DrawUserBehind`.
    pub draw_user_behind: bool,
    /// `AllowSelectingWhenSelectedByOther`.
    pub allow_selecting_when_selected_by_other: bool,
    /// `AllowSelectingWhenSelectedByBot`.
    pub allow_selecting_when_selected_by_bot: bool,
    /// `AllowPuttingInOtherCharacters`.
    pub allow_putting_in_other_characters: bool,
    /// `CanBeSelectedByCharacters`.
    pub can_be_selected_by_characters: bool,
    /// `SelectingKicksCharacterOut`.
    pub selecting_kicks_character_out: bool,
    /// `kickoutcharactermsg`: hover text while somebody is inside.
    pub kick_out_msg: String,
    /// `putothercharactermsg`: hover text while dragging somebody who can be
    /// put inside.
    pub put_other_msg: String,
    /// `SpawnItemOnSelected` (identifier, empty = none).
    pub spawn_item_on_selected: String,
    /// `IsSecondaryItem`.
    pub is_secondary_item: bool,
    /// `ForceUserToStayAttached`.
    pub force_user_to_stay_attached: bool,
    /// `NonInteractableWhenFlippedX`, `…Y`.
    pub non_interactable_when_flipped: [bool; 2],
    /// The controller allows its user to aim held items (`holdable.md`
    /// §6.9): no `limbposition` child (exact lower-case name) for an arm,
    /// forearm or hand (exact enum name) without `allowusinglimb="true"`.
    pub allows_aiming: bool,
}

/// `holdable.md` §6.9: the "allows aiming" flag of a controller element.
/// The element name and the limb names are compared case-sensitively.
pub fn controller_allows_aiming(el: &Element) -> bool {
    const ARMS: [&str; 6] = [
        "RightHand",
        "RightForearm",
        "RightArm",
        "LeftHand",
        "LeftForearm",
        "LeftArm",
    ];
    !el.children.iter().any(|c| {
        c.name == "limbposition"
            && ARMS.contains(&str_or(c, "limb").trim())
            && !bool_or(c, "allowusinglimb", false)
    })
}

impl ControllerDef {
    /// Any limb position: the controller controls its user's pose.
    pub fn controls_pose(&self) -> bool {
        !self.limb_positions.is_empty()
    }

    /// An arm limb without `allowusinglimb`: aiming is not allowed while
    /// selected.
    pub fn blocks_aiming(&self) -> bool {
        self.limb_positions
            .iter()
            .any(|l| is_arm(l.limb) && !l.allow_using_limb)
    }
}

/// Hand, forearm or upper arm.
pub fn is_arm(t: LimbType) -> bool {
    matches!(
        t,
        LimbType::LeftHand
            | LimbType::RightHand
            | LimbType::LeftForearm
            | LimbType::RightForearm
            | LimbType::LeftArm
            | LimbType::RightArm
    )
}

/// What a component does when interacted with (§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentRole {
    /// The base component.
    Generic,
    /// A `Pickable`-derived component.
    Pickable(PickableKind),
    /// An item container (index among the item's containers).
    ItemContainer(usize),
    /// `Door`.
    Door,
    /// `Ladder`.
    Ladder,
    /// `Controller`.
    Controller,
    /// `ConnectionPanel`.
    ConnectionPanel,
    /// `Repairable`.
    Repairable,
    /// Picks succeed when there is a picker: `Fabricator`, `PowerTransfer`,
    /// `PowerContainer`, `MiniMap`.
    PickWithPicker,
}

/// Interaction data of one component (§1.3).
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentInteraction {
    /// Element name, lowercase.
    pub name: String,
    /// Role.
    pub role: ComponentRole,
    /// `canbepicked` (forced for `Pickable`-derived components).
    pub can_be_picked: bool,
    /// `canbeselected` (forced for `Repairable`).
    pub can_be_selected: bool,
    /// `pickkey`.
    pub pick_key: InputKey,
    /// `selectkey`.
    pub select_key: InputKey,
    /// `pickingtime` (s).
    pub picking_time: f32,
    /// `characterusable`.
    pub character_usable: bool,
    /// `autoactivateonuse` (default true).
    pub auto_activate_on_use: bool,
    /// `deleteonuse`.
    pub delete_on_use: bool,
    /// `msg` (hover text tag, UI hook).
    pub msg: String,
    /// Required items.
    pub required: Vec<ItemRequirement>,
    /// Required skills.
    pub skills: Vec<SkillRequirement>,
    /// `Controller` data.
    pub controller: Option<ControllerDef>,
    /// `Door` `hasintegratedbuttons`.
    pub integrated_buttons: bool,
    /// `Door` `togglewhenclicked` (default true).
    pub toggle_when_clicked: bool,
}

/// Interaction data of an item prefab (§1.2).
#[derive(Debug, Clone, PartialEq)]
pub struct InteractionDef {
    /// `interactdistance` (px).
    pub interact_distance: f32,
    /// `interactpriority`: parsed and never used (§1.2).
    pub interact_priority: f32,
    /// `interactthroughwalls`.
    pub interact_through_walls: bool,
    /// `requirebodyinsidetrigger` (default true).
    pub require_body_inside_trigger: bool,
    /// `requirecursorinsidetrigger`.
    pub require_cursor_inside_trigger: bool,
    /// `requirecampaigninteract`.
    pub require_campaign_interact: bool,
    /// `<trigger x y width height>` rectangles (px, y up).
    pub triggers: Vec<[f32; 4]>,
    /// `grabwhenselected`.
    pub grab_when_selected: bool,
    /// `disableitemusagewhenselected`.
    pub disable_item_usage_when_selected: bool,
    /// `allowdeselectwhenidling` (default true): an idle bot lets go of it.
    pub allow_deselect_when_idling: bool,
    /// `focusonselected`.
    pub focus_on_selected: bool,
    /// `offsetonselected`.
    pub offset_on_selected: f32,
    /// `isshootable` after the component overrides.
    pub is_shootable: bool,
    /// `requireaimtouse` after the component overrides.
    pub require_aim_to_use: bool,
    /// `requireaimtosecondaryuse` (default true).
    pub require_aim_to_secondary_use: bool,
    /// One entry per component, in component order.
    pub components: Vec<ComponentInteraction>,
    /// Content errors (reported, not fatal).
    pub errors: Vec<String>,
    /// `<SkillRequirementHint>` children: what a bot should know to use the
    /// item (`ai-objectives.md` §10.11).
    pub skill_hints: Vec<SkillRequirement>,
}

impl Default for InteractionDef {
    fn default() -> Self {
        Self {
            interact_distance: DEFAULT_INTERACT_DISTANCE,
            interact_priority: 0.0,
            interact_through_walls: false,
            require_body_inside_trigger: true,
            require_cursor_inside_trigger: false,
            require_campaign_interact: false,
            triggers: Vec::new(),
            grab_when_selected: false,
            disable_item_usage_when_selected: false,
            allow_deselect_when_idling: true,
            focus_on_selected: false,
            offset_on_selected: 0.0,
            is_shootable: false,
            require_aim_to_use: false,
            require_aim_to_secondary_use: true,
            components: Vec::new(),
            errors: Vec::new(),
            skill_hints: Vec::new(),
        }
    }
}

impl InteractionDef {
    /// The item has a `Ladder`.
    pub fn is_ladder(&self) -> bool {
        self.components
            .iter()
            .any(|c| c.role == ComponentRole::Ladder)
    }

    /// The first `Controller`'s data.
    pub fn first_controller(&self) -> Option<&ControllerDef> {
        self.components.iter().find_map(|c| c.controller.as_ref())
    }

    /// Secondary item (§1.1): a ladder, or the first controller is flagged
    /// `issecondaryitem`.
    pub fn is_secondary_item(&self) -> bool {
        self.is_ladder() || self.first_controller().is_some_and(|c| c.is_secondary_item)
    }
}

/// Reads a key attribute (§1.3): unknown names are reported and give
/// `Select`.
fn key(el: &Element, name: &str, errors: &mut Vec<String>) -> InputKey {
    match el.attr(name) {
        None => InputKey::Select,
        Some(v) => InputKey::parse(v).unwrap_or_else(|| {
            errors.push(format!(
                "{}: unknown {name} \"{v}\" (line {}), using Select",
                el.name, el.line
            ));
            InputKey::Select
        }),
    }
}

fn lower_list(value: &str) -> Vec<String> {
    identifier_list(value)
        .map(|s| s.trim().to_lowercase())
        .collect()
}

fn requirement_kind(value: Option<&str>) -> RequirementKind {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("equipped") => RequirementKind::Equipped,
        Some("picked") => RequirementKind::Picked,
        Some("contained") => RequirementKind::Contained,
        Some("container") => RequirementKind::Container,
        _ => RequirementKind::Other,
    }
}

/// Reads the `<RequiredItem>`/`<RequiredItems>` children of a component
/// element (§1.3). A rule without identifiers is reported and skipped.
pub fn parse_requirements(el: &Element, errors: &mut Vec<String>) -> Vec<ItemRequirement> {
    el.children
        .iter()
        .filter(|c| c.is("requireditem") || c.is("requireditems"))
        .filter_map(|c| {
            let ids = ["items", "identifiers", "identifier", "item"]
                .iter()
                .find_map(|n| c.attr(n))
                .map(lower_list)
                .unwrap_or_default();
            if ids.is_empty() {
                errors.push(format!(
                    "{}: a required item (line {}) lists no identifiers; skipped",
                    el.name, c.line
                ));
                return None;
            }
            let excluded = ["excludeditems", "excludedidentifiers"]
                .iter()
                .find_map(|n| c.attr(n))
                .map(lower_list)
                .unwrap_or_default();
            Some(ItemRequirement {
                identifiers: ids,
                excluded,
                kind: requirement_kind(c.attr("type")),
                optional: bool_or(c, "optional", false),
                ignore_in_editor: bool_or(c, "ignoreineditor", false),
                require_empty: bool_or(c, "requireempty", false),
                match_on_empty: bool_or(c, "matchonempty", false),
                exclude_broken: bool_or(c, "excludebroken", true),
                allow_variants: bool_or(c, "allowvariants", true),
                msg: str_or(c, "msg").to_owned(),
            })
        })
        .collect()
}

fn parse_skills(el: &Element) -> Vec<SkillRequirement> {
    skill_list(el, "requiredskill")
}

/// Children `name` with a skill `identifier` and `level`.
fn skill_list(el: &Element, name: &str) -> Vec<SkillRequirement> {
    el.children_named(name)
        .filter_map(|c| {
            let identifier = c.attr("identifier")?.trim().to_lowercase();
            (!identifier.is_empty()).then(|| SkillRequirement {
                identifier,
                level: f32_or(c, "level", 0.0),
            })
        })
        .collect()
}

fn parse_controller(el: &Element, errors: &mut Vec<String>) -> ControllerDef {
    let direction = match str_or(el, "direction").trim().to_ascii_lowercase().as_str() {
        "left" => -1,
        "right" => 1,
        _ => 0,
    };
    let usable_in = match str_or(el, "usablein").trim().to_ascii_lowercase().as_str() {
        "air" => UsableIn::Air,
        "water" => UsableIn::Water,
        _ => UsableIn::Both,
    };
    let limb_positions = el
        .children_named("limbposition")
        .filter_map(|c| {
            let name = str_or(c, "limb");
            match LimbType::parse(name) {
                Some(limb) => Some(LimbPosition {
                    limb,
                    position: vec2_or(c, "position", [0.0; 2]),
                    allow_using_limb: bool_or(c, "allowusinglimb", false),
                }),
                None => {
                    errors.push(format!(
                        "controller: unknown limb type \"{name}\" (line {}); skipped",
                        c.line
                    ));
                    None
                }
            }
        })
        .collect();
    ControllerDef {
        allows_aiming: controller_allows_aiming(el),
        user_pos: vec2_or(el, "userpos", [0.0; 2]),
        direction,
        limb_positions,
        hide_hud: bool_or(el, "hidehud", true),
        hide_all_component_huds: bool_or(el, "hideallitemcomponenthuds", false),
        usable_in,
        draw_user_behind: bool_or(el, "drawuserbehind", false),
        allow_selecting_when_selected_by_other: bool_or(
            el,
            "allowselectingwhenselectedbyother",
            true,
        ),
        allow_selecting_when_selected_by_bot: bool_or(el, "allowselectingwhenselectedbybot", true),
        allow_putting_in_other_characters: bool_or(el, "allowputtinginothercharacters", false),
        can_be_selected_by_characters: bool_or(el, "canbeselectedbycharacters", true),
        selecting_kicks_character_out: bool_or(el, "selectingkickscharacterout", false),
        kick_out_msg: str_or(el, "kickoutcharactermsg").to_owned(),
        put_other_msg: str_or(el, "putothercharactermsg").to_owned(),
        spawn_item_on_selected: str_or(el, "spawnitemonselected").trim().to_owned(),
        is_secondary_item: bool_or(el, "issecondaryitem", false),
        force_user_to_stay_attached: bool_or(el, "forceusertostayattached", false),
        non_interactable_when_flipped: [
            bool_or(el, "noninteractablewhenflippedx", false),
            bool_or(el, "noninteractablewhenflippedy", false),
        ],
    }
}

/// Reads one component's interaction data from its prefab element.
pub fn parse_component(
    def: &ComponentDef,
    container_index: Option<usize>,
    errors: &mut Vec<String>,
) -> ComponentInteraction {
    let el = &def.element;
    let name = def.name.to_ascii_lowercase();
    let role = match name.as_str() {
        "door" => ComponentRole::Door,
        "ladder" => ComponentRole::Ladder,
        "controller" => ComponentRole::Controller,
        "connectionpanel" => ComponentRole::ConnectionPanel,
        "repairable" => ComponentRole::Repairable,
        "fabricator" | "powertransfer" | "powercontainer" | "minimap" => {
            ComponentRole::PickWithPicker
        }
        "itemcontainer" => match container_index {
            Some(i) => ComponentRole::ItemContainer(i),
            None => ComponentRole::Generic,
        },
        n => match PickableKind::of(n) {
            Some(k) => ComponentRole::Pickable(k),
            None => ComponentRole::Generic,
        },
    };
    let mut c = ComponentInteraction {
        role,
        can_be_picked: bool_or(el, "canbepicked", false),
        can_be_selected: bool_or(el, "canbeselected", false),
        pick_key: key(el, "pickkey", errors),
        select_key: key(el, "selectkey", errors),
        picking_time: f32_or(el, "pickingtime", 0.0),
        // `holdable.md` §2.1: holdables (and the components derived from
        // them) default to character-usable.
        character_usable: bool_or(
            el,
            "characterusable",
            matches!(name.as_str(), "holdable" | "meleeweapon" | "throwable"),
        ),
        auto_activate_on_use: bool_or(el, "autoactivateonuse", true),
        delete_on_use: bool_or(el, "deleteonuse", false),
        msg: str_or(el, "msg").to_owned(),
        required: parse_requirements(el, errors),
        skills: parse_skills(el),
        controller: (role == ComponentRole::Controller).then(|| parse_controller(el, errors)),
        integrated_buttons: bool_or(el, "hasintegratedbuttons", false),
        toggle_when_clicked: bool_or(el, "togglewhenclicked", true),
        name,
    };
    c.force_flags();
    c
}

impl ComponentInteraction {
    /// The flags components force regardless of the XML (§1.3).
    fn force_flags(&mut self) {
        if matches!(self.role, ComponentRole::Pickable(_)) {
            self.can_be_picked = true;
        }
        if self.role == ComponentRole::Repairable {
            self.can_be_selected = true;
        }
    }

    /// Applies a saved component element (`.sub`, save) on top of the
    /// prefab values: the instance properties read here and the
    /// `requireditem` children, which replace the prefab's
    /// (`submarine-format.md` §3.3.2).
    pub fn apply_saved(&mut self, saved: &Element, errors: &mut Vec<String>) {
        self.can_be_picked = bool_or(saved, "canbepicked", self.can_be_picked);
        self.can_be_selected = bool_or(saved, "canbeselected", self.can_be_selected);
        self.picking_time = f32_or(saved, "pickingtime", self.picking_time);
        self.toggle_when_clicked = bool_or(saved, "togglewhenclicked", self.toggle_when_clicked);
        self.auto_activate_on_use = bool_or(saved, "autoactivateonuse", self.auto_activate_on_use);
        if saved
            .children
            .iter()
            .any(|c| c.is("requireditem") || c.is("requireditems"))
        {
            self.required = parse_requirements(saved, errors);
        }
        self.force_flags();
    }
}

/// Reads the interaction data of an item element whose components were
/// collected as `components` (`containers`: the component index of every
/// item container, in order).
pub fn parse_interaction(
    el: &Element,
    components: &[ComponentDef],
    containers: &[usize],
) -> InteractionDef {
    let mut errors = Vec::new();
    let comps: Vec<ComponentInteraction> = components
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let container = containers.iter().position(|&i| i == k);
            parse_component(c, container, &mut errors)
        })
        .collect();
    let triggers = el
        .children_named("trigger")
        .map(|t| {
            [
                f32_or(t, "x", 0.0),
                f32_or(t, "y", 0.0),
                f32_or(t, "width", 0.0),
                f32_or(t, "height", 0.0),
            ]
        })
        .collect();
    let has_container = el.children.iter().any(|c| c.is("itemcontainer"));
    let has_body = el.children.iter().any(|c| c.is("body"));
    let named = |n: &str| comps.iter().any(|c| c.name == n);
    let mut is_shootable = bool_or(el, "isshootable", false);
    // §1.2: components force these when they are constructed.
    if [
        "rangedweapon",
        "meleeweapon",
        "repairtool",
        "sprayer",
        "wire",
        "turret",
    ]
    .iter()
    .any(|n| named(n))
    {
        is_shootable = true;
    }
    let mut require_aim_to_use = bool_or(el, "requireaimtouse", false);
    if ["rangedweapon", "meleeweapon", "repairtool"]
        .iter()
        .any(|n| named(n))
    {
        require_aim_to_use = bool_or(el, "requireaimtouse", true);
    }
    if named("sprayer") {
        require_aim_to_use = true;
    }
    if named("turret") {
        require_aim_to_use = false;
    }
    InteractionDef {
        interact_distance: f32_or(el, "interactdistance", DEFAULT_INTERACT_DISTANCE),
        interact_priority: f32_or(el, "interactpriority", 0.0),
        interact_through_walls: bool_or(el, "interactthroughwalls", false),
        require_body_inside_trigger: bool_or(el, "requirebodyinsidetrigger", true),
        require_cursor_inside_trigger: bool_or(el, "requirecursorinsidetrigger", false),
        require_campaign_interact: bool_or(el, "requirecampaigninteract", false),
        triggers,
        grab_when_selected: bool_or(el, "grabwhenselected", has_container && !has_body),
        disable_item_usage_when_selected: bool_or(el, "disableitemusagewhenselected", false),
        allow_deselect_when_idling: bool_or(el, "allowdeselectwhenidling", true),
        focus_on_selected: bool_or(el, "focusonselected", false),
        offset_on_selected: f32_or(el, "offsetonselected", 0.0),
        is_shootable,
        require_aim_to_use,
        require_aim_to_secondary_use: bool_or(el, "requireaimtosecondaryuse", true),
        components: comps,
        errors,
        skill_hints: skill_list(el, "skillrequirementhint"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn parse(xml: &str) -> InteractionDef {
        let doc = Document::parse(xml).expect("xml");
        let components: Vec<ComponentDef> = doc
            .root
            .children
            .iter()
            .filter(|c| !c.is("trigger") && !c.is("body") && !c.is("sprite"))
            .map(|c| ComponentDef {
                name: c.name.clone(),
                element: c.clone(),
            })
            .collect();
        let containers: Vec<usize> = components
            .iter()
            .enumerate()
            .filter(|(_, c)| c.name.eq_ignore_ascii_case("itemcontainer"))
            .map(|(i, _)| i)
            .collect();
        parse_interaction(&doc.root, &components, &containers)
    }

    #[test]
    fn keys_parse_with_legacy_names_and_errors() {
        assert_eq!(InputKey::parse("Action"), Some(InputKey::Use));
        assert_eq!(InputKey::parse("ACTIONHIT"), Some(InputKey::Use));
        assert_eq!(InputKey::parse("secondary"), Some(InputKey::Aim));
        assert_eq!(InputKey::parse("select"), Some(InputKey::Select));
        assert_eq!(InputKey::parse("Shoot"), Some(InputKey::Other));
        assert_eq!(InputKey::parse("Bogus"), None);
        let d = parse(r#"<Item><Holdable pickkey="Bogus" selectkey="Action" slots="Any"/></Item>"#);
        assert_eq!(d.components[0].pick_key, InputKey::Select);
        assert_eq!(d.components[0].select_key, InputKey::Use);
        assert_eq!(d.errors.len(), 1);
    }

    #[test]
    fn forced_flags_and_grab_default() {
        let d = parse(
            r#"<Item><Holdable canbepicked="false" slots="Any"/><Repairable/><ItemContainer/></Item>"#,
        );
        assert!(
            d.components[0].can_be_picked,
            "pickables are always pickable"
        );
        assert!(
            d.components[1].can_be_selected,
            "repairables are selectable"
        );
        assert_eq!(
            d.components[2].role,
            ComponentRole::ItemContainer(0),
            "container index"
        );
        assert!(d.grab_when_selected, "container without body grabs");
        let d = parse(r#"<Item><Body/><ItemContainer/></Item>"#);
        assert!(!d.grab_when_selected, "container with a body does not");
        let d = parse(r#"<Item grabwhenselected="true"><Controller/></Item>"#);
        assert!(d.grab_when_selected, "explicit attribute wins");
    }

    #[test]
    fn shootable_and_aim_overrides() {
        let d = parse(r#"<Item><MeleeWeapon/></Item>"#);
        assert!(d.is_shootable && d.require_aim_to_use);
        let d = parse(r#"<Item requireaimtouse="false"><MeleeWeapon/></Item>"#);
        assert!(d.is_shootable && !d.require_aim_to_use);
        let d = parse(r#"<Item requireaimtouse="true"><Turret/></Item>"#);
        assert!(d.is_shootable && !d.require_aim_to_use);
        let d = parse(r#"<Item><Controller/></Item>"#);
        assert!(!d.is_shootable && d.require_aim_to_secondary_use);
    }

    #[test]
    fn controller_and_requirements() {
        let d = parse(
            r#"<Item><Controller UserPos="-35.0, -50.0" direction="Right" issecondaryitem="true">
                 <limbposition limb="Head" position="-10,-135"/>
                 <limbposition limb="RightHand" position="67,-170"/>
                 <limbposition limb="Tentacle" position="0,0"/>
                 <RequiredItem items="idcard" type="Picked" optional="true"/>
                 <RequiredItem identifier="" type="Picked"/>
               </Controller><trigger x="-40" y="20" width="90"/></Item>"#,
        );
        let c = d.components[0].controller.as_ref().expect("controller");
        assert_eq!(c.user_pos, [-35.0, -50.0]);
        assert_eq!(c.direction, 1);
        assert_eq!(c.limb_positions.len(), 2);
        assert!(c.controls_pose() && c.blocks_aiming());
        assert!(d.is_secondary_item());
        assert_eq!(d.components[0].required.len(), 1);
        assert!(d.components[0].required[0].optional);
        assert_eq!(d.components[0].required[0].kind, RequirementKind::Picked);
        assert_eq!(d.errors.len(), 2, "{:?}", d.errors);
        assert_eq!(d.triggers, vec![[-40.0, 20.0, 90.0, 0.0]]);
    }

    #[test]
    fn controllers_that_allow_aiming() {
        // `holdable.md` §16 15b (i)–(v).
        let allows = |xml: &str| {
            let doc = Document::parse(xml).expect("xml");
            controller_allows_aiming(&doc.root)
        };
        assert!(allows("<Controller/>"));
        assert!(!allows(
            r#"<Controller><limbposition limb="RightHand" position="0,0"/></Controller>"#
        ));
        assert!(allows(
            r#"<Controller><limbposition limb="RightHand" position="0,0" allowusinglimb="true"/></Controller>"#
        ));
        assert!(allows(
            r#"<Controller><limbposition limb="RightFoot" position="0,0"/></Controller>"#
        ));
        assert!(allows(
            r#"<Controller><LimbPosition limb="RightHand" position="0,0"/></Controller>"#
        ));
        assert!(allows(
            r#"<Controller><limbposition limb="righthand" position="0,0"/></Controller>"#
        ));
    }

    #[test]
    fn saved_requirements_replace_the_prefab_ones() {
        let d = parse(
            r#"<Item><Door canbepicked="true"><RequiredItem items="crowbar" type="Equipped"/></Door></Item>"#,
        );
        let mut c = d.components[0].clone();
        let saved = Document::parse(
            r#"<Door CanBePicked="False" PickingTime="3"><requireditem items="idcard" type="Picked" optional="true"/></Door>"#,
        )
        .expect("xml");
        let mut errors = Vec::new();
        c.apply_saved(&saved.root, &mut errors);
        assert!(!c.can_be_picked);
        assert_eq!(c.picking_time, 3.0);
        assert_eq!(c.required.len(), 1);
        assert_eq!(c.required[0].identifiers, vec!["idcard".to_owned()]);
    }
}
