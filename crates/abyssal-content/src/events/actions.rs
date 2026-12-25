// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event actions as loaded from content: the element name → action type
//! table, typed attributes of every action Abyssal runs, sub-action groups
//! and the load-time label checks.
//!
//! Rules: `docs/specs/event-actions.md` §1 (instantiation, attributes),
//! §2.3–§2.6 (groups, binary options, labels, the action tree), and the
//! attribute tables of §3, §5–§11.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_xml::{Element, values};

use super::Issues;
use super::prefab::ScriptedDef;
use crate::home_harbor::events as harbor;
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, str_or, vec2_or};
use crate::status_effects::{
    AcceptAll, Comparison, LogicOp, StatusEffectDef, parse_conditional, parse_status_effect,
};

/// An ordered list of actions (an event's top level or a sub-action
/// group, §2.3).
pub type Group = Vec<Arc<ActionDef>>;

/// One action element.
#[derive(Debug, Clone)]
pub struct ActionDef {
    /// Element name as written.
    pub name: String,
    /// Line of the element.
    pub line: u32,
    /// 0-based descendant index of the element in its event prefab
    /// (document order, root excluded; `StatusEffectAction` uses it on the
    /// wire, §10.21).
    pub index: u32,
    /// The action.
    pub kind: ActionKind,
}

/// Whether Abyssal runs an action type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionSupport {
    /// Implemented.
    Implemented,
    /// A known type that does nothing yet (listed in the report).
    Unsupported,
}

/// Text of a conversation or log entry (`event-actions.md` §5.3, §11.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextDef {
    /// Text tag or literal.
    pub tag: String,
    /// `Replace` children of a `Text` child: (placeholder, value, colour).
    pub replace: Vec<(String, String, Option<String>)>,
    /// Built from a `Text` child (description rules) rather than the
    /// attribute.
    pub from_child: bool,
}

impl TextDef {
    fn parse(el: &Element, attr: &str) -> Self {
        // The last `Text` child wins for conversations, the first for logs;
        // callers pick (§5.1, §11.1).
        Self {
            tag: str_or(el, attr).to_owned(),
            replace: Vec::new(),
            from_child: false,
        }
    }

    fn from_child(child: &Element) -> Self {
        Self {
            tag: str_or(child, "tag").to_owned(),
            replace: child
                .children_named("replace")
                .map(|r| {
                    (
                        str_or(r, "tag").to_owned(),
                        str_or(r, "value").to_owned(),
                        r.attr("color").map(str::to_owned),
                    )
                })
                .collect(),
            from_child: true,
        }
    }
}

/// Scripted event state (`events.md` §9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventState {
    /// `Incomplete` (0).
    #[default]
    Incomplete,
    /// `Completed` (1).
    Completed,
    /// `Failed` (2).
    Failed,
}

/// Character team (`CharacterTeamType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TeamId {
    /// `None` (0).
    #[default]
    None,
    /// `Team1` (1).
    Team1,
    /// `Team2` (2).
    Team2,
    /// `FriendlyNPC` (3).
    FriendlyNpc,
}

impl TeamId {
    /// Case-insensitive name or number; `None` for anything else.
    pub fn parse(value: &str) -> Option<Self> {
        let v = value.trim();
        Some(match v.to_ascii_lowercase().as_str() {
            "none" | "0" => Self::None,
            "team1" | "1" => Self::Team1,
            "team2" | "2" => Self::Team2,
            "friendlynpc" | "3" => Self::FriendlyNpc,
            _ => return None,
        })
    }
}

/// A conversation option (§5.2).
#[derive(Debug, Clone)]
pub struct ConvOption {
    /// `Text`.
    pub text: String,
    /// `EndConversation`.
    pub end_conversation: bool,
    /// `ForceSay`.
    pub force_say: bool,
    /// `ForceSayText`.
    pub force_say_text: String,
    /// `ForceSayOnlyShowToOthers`.
    pub force_say_only_others: bool,
    /// Sub-actions.
    pub actions: Group,
}

/// `ConversationAction` (§5.1).
#[derive(Debug, Clone)]
pub struct ConversationDef {
    /// Text (attribute or `Text` child).
    pub text: TextDef,
    /// `SpeakerTag`.
    pub speaker_tag: String,
    /// `TargetTag`.
    pub target_tag: String,
    /// `WaitForInteraction`.
    pub wait_for_interaction: bool,
    /// `InvokerTag`.
    pub invoker_tag: String,
    /// `FadeToBlack`.
    pub fade_to_black: bool,
    /// `EndEventIfInterrupted`.
    pub end_event_if_interrupted: bool,
    /// `InterruptedGotoLabel`.
    pub interrupted_goto_label: String,
    /// `EventSprite`.
    pub event_sprite: String,
    /// `DialogType` (0 Regular, 1 Small, 2 Mission).
    pub dialog_type: u8,
    /// `ContinueConversation`.
    pub continue_conversation: bool,
    /// `ContinueAutomatically`.
    pub continue_automatically: bool,
    /// `IgnoreInterruptDistance`.
    pub ignore_interrupt_distance: bool,
    /// `Priority`.
    pub priority: i32,
    /// `DisableCloseButton`.
    pub disable_close_button: bool,
    /// `OnlyInterruptInDialogue`.
    pub only_interrupt_in_dialogue: bool,
    /// `ForceSay`.
    pub force_say: bool,
    /// `ForceSayInRadio`.
    pub force_say_in_radio: bool,
    /// `ForceSayText`.
    pub force_say_text: String,
    /// `ForceSayOnlyShowToOthers`.
    pub force_say_only_others: bool,
    /// Options in order.
    pub options: Vec<ConvOption>,
    /// The `Interrupt` group (last one wins).
    pub interrupt: Option<Group>,
}

impl ConversationDef {
    /// The ending options (§5.2): indices of options that close the box,
    /// plus −1 when `ContinueConversation` is false.
    pub fn ending_options(&self) -> Vec<i32> {
        let mut out = Vec::new();
        for (i, o) in self.options.iter().enumerate() {
            let direct_conv = o
                .actions
                .iter()
                .any(|a| matches!(a.kind, ActionKind::Conversation(_)));
            let goto_end = o.actions.iter().any(|a| {
                matches!(
                    a.kind,
                    ActionKind::GoTo {
                        end_conversation: true,
                        ..
                    }
                )
            });
            if o.end_conversation || o.actions.is_empty() || (!direct_conv && goto_end) {
                out.push(i as i32);
            }
        }
        if !self.continue_conversation {
            out.push(-1);
        }
        out
    }
}

/// `SpawnAction` (§6.1).
#[derive(Debug, Clone)]
pub struct SpawnDef {
    /// `SpeciesName`.
    pub species: String,
    /// `NPCSetIdentifier`.
    pub npc_set: String,
    /// `NPCIdentifier`.
    pub npc: String,
    /// `ItemIdentifier`.
    pub item: String,
    /// `ItemTag`.
    pub item_tag: String,
    /// `TargetTag`.
    pub target_tag: String,
    /// `TargetInventory`.
    pub target_inventory: String,
    /// `SpawnLocation` (lower-cased name).
    pub location: String,
    /// `SpawnPointType` flags; `None` when the attribute is absent.
    pub spawn_point_type: Option<u8>,
    /// `SpawnPointTag`.
    pub spawn_point_tag: String,
    /// `TeamID` (with the legacy `teamtag`, `team`).
    pub team: TeamId,
    /// `AllowDuplicates`.
    pub allow_duplicates: bool,
    /// `DisableCreatureSaving`: a creature is gone after the round.
    pub disable_creature_saving: bool,
    /// `Amount`.
    pub amount: i32,
    /// `SpawnIfInventoryFull`.
    pub spawn_if_full: bool,
    /// `Offset`.
    pub offset: f32,
    /// `PosOffset`.
    pub pos_offset: [f32; 2],
    /// `TargetModuleTags`.
    pub module_tags: Vec<String>,
    /// `IgnoreByAI`.
    pub ignore_by_ai: bool,
    /// `RequireSpawnPointTag`.
    pub require_spawn_point_tag: bool,
    /// `ContinueIfFailedToSpawn`.
    pub continue_if_failed: bool,
    /// `MultiplayerOnly`.
    pub multiplayer_only: bool,
    /// `MinPlayerCount`.
    pub min_player_count: i32,
    /// `LootingIsStealing`.
    pub looting_is_stealing: bool,
}

/// `TagAction` (§9.25).
#[derive(Debug, Clone)]
pub struct TagDef {
    /// Criteria, split on `;`: (key lower-cased, value).
    pub criteria: Vec<(String, String)>,
    /// `Tag`.
    pub tag: String,
    /// `SubmarineType` flags (0 = Any).
    pub submarine_type: u8,
    /// `Team` (0 Any, 1 None, 2 Team1, 4 Team2, 8 FriendlyNPC).
    pub team: u8,
    /// `RequiredModuleTag`.
    pub required_module_tag: String,
    /// `IgnoreIncapacitatedCharacters`.
    pub ignore_incapacitated: bool,
    /// `AllowHiddenItems`.
    pub allow_hidden_items: bool,
    /// `AllowNonPlayerInteractableItems`.
    pub allow_non_interactable: bool,
    /// `ChooseRandom`.
    pub choose_random: bool,
    /// `ChooseRandomExcludingTag`.
    pub exclude_tag: String,
    /// `ContinueIfNoTargetsFound`.
    pub continue_if_none: bool,
    /// `ChoosePercentage`.
    pub choose_percentage: f32,
    /// Only people who live in the player's outpost (`DwellerTagAction`).
    pub residents: Option<harbor::Residents>,
}

/// `WaitForItemFabricatedAction` (§10.25).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FabricatedDef {
    /// `CharacterTag`: who has to make it; empty: anybody.
    pub character_tag: String,
    /// `ItemIdentifier`.
    pub identifier: String,
    /// `ItemTag`: a tag of the item itself.
    pub tag: String,
    /// `Amount`.
    pub amount: i32,
    /// `ApplyTagToItem`.
    pub apply_tag: String,
}

/// `WaitForItemUsedAction` (§10.26).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsedDef {
    /// `ItemTag`: the event's targets that are waited for.
    pub item_tag: String,
    /// `UserTag`; empty: anybody.
    pub user_tag: String,
    /// `TargetItemComponent`; empty: any.
    pub component: String,
    /// `ApplyTagToItem`.
    pub tag_item: String,
    /// `ApplyTagToUser`.
    pub tag_user: String,
    /// `ApplyTagToHull`.
    pub tag_hull: String,
    /// `ApplyTagToLinkedHulls`.
    pub tag_linked_hulls: String,
    /// `RequiredUseCount`.
    pub count: i32,
}

/// `TriggerAction` (§7.1).
#[derive(Debug, Clone)]
pub struct TriggerDef {
    /// `Target1Tag`.
    pub target1: String,
    /// `Target2Tag`.
    pub target2: String,
    /// `TargetModuleType`.
    pub module_type: String,
    /// `ApplyToTarget1`.
    pub apply1: String,
    /// `ApplyToTarget2`.
    pub apply2: String,
    /// `Type` = Outside.
    pub outside: bool,
    /// `Radius`.
    pub radius: f32,
    /// `DisableInCombat`.
    pub disable_in_combat: bool,
    /// `DisableIfTargetIncapacitated`.
    pub disable_if_incapacitated: bool,
    /// `WaitForInteraction`.
    pub wait_for_interaction: bool,
    /// `AllowMultipleTargets`.
    pub allow_multiple: bool,
    /// `CheckAllTargets`.
    pub check_all: bool,
    /// `SelectOnTrigger`.
    pub select_on_trigger: bool,
}

/// `MessageBoxAction` (§11.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageBoxDef {
    /// `Type`: 0 Create, 1 ConnectObjective, 2 Close, 3 Clear.
    pub op: u8,
    /// `Identifier` (or `id`).
    pub identifier: String,
    /// `Tag`.
    pub tag: String,
    /// `Header`.
    pub header: String,
    /// `Text`.
    pub text: String,
    /// `IconStyle`.
    pub icon_style: String,
    /// `Style`: 0 Tutorial, 1 Default.
    pub style: u8,
    /// `HideCloseButton`.
    pub hide_close_button: bool,
    /// `TargetTag`.
    pub target_tag: String,
    /// `CloseOnInput`.
    pub close_on_input: String,
    /// `CloseOnSelectTag`.
    pub close_on_select_tag: String,
    /// `CloseOnPickUpTag`.
    pub close_on_pick_up_tag: String,
    /// `CloseOnEquipTag`.
    pub close_on_equip_tag: String,
    /// `CloseOnExitRoomName`.
    pub close_on_exit_room: String,
    /// `CloseOnInRoomName`.
    pub close_on_in_room: String,
    /// `ObjectiveTag`.
    pub objective_tag: String,
    /// `ObjectiveCanBeCompleted`.
    pub objective_can_be_completed: bool,
    /// `ParentObjectiveId`.
    pub parent_objective_id: String,
}

/// `EventLogAction` (§11.1).
#[derive(Debug, Clone)]
pub struct EventLogDef {
    /// `EventIdentifier`.
    pub event_identifier: String,
    /// `Id` (with `TargetTag` appended when adding).
    pub id: String,
    /// The text.
    pub text: TextDef,
    /// `TargetTag`.
    pub target_tag: String,
    /// `SendMessage`.
    pub send_message: bool,
    /// `Persistent`.
    pub persistent: bool,
    /// `Remove`.
    pub remove: bool,
}

/// `UIHighlightAction` (§11.6).
#[derive(Debug, Clone, Default)]
pub struct UiHighlightDef {
    /// `Id` (element id name, lower-cased; `none` when absent).
    pub id: String,
    /// `EntityIdentifier`.
    pub entity_identifier: String,
    /// `OrderCategory`.
    pub order_category: String,
    /// `OrderIdentifier`.
    pub order_identifier: String,
    /// `OrderOption`.
    pub order_option: String,
    /// `OrderTargetTag`.
    pub order_target_tag: String,
    /// `Bounce`.
    pub bounce: bool,
    /// `HighlightMultiple`.
    pub highlight_multiple: bool,
}

/// Campaign metadata operation (§9.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataOp {
    /// `Set`.
    Set,
    /// `Multiply`.
    Multiply,
    /// `Add`.
    Add,
}

/// The condition of a binary-option action (§2.4, §9).
#[derive(Debug, Clone)]
pub enum Check {
    /// `CheckTraitorEventStateAction` (`net-traitors.md`).
    TraitorState {
        /// `State`.
        state: EventState,
    },
    /// `CheckTraitorVoteAction`: whether one of the targets is accused.
    TraitorVote {
        /// `Target`.
        target_tag: String,
    },
    /// `CheckAfflictionAction` (§9.1).
    Affliction {
        /// `Identifier`.
        identifier: String,
        /// `TargetTag`.
        target_tag: String,
        /// `SourceCharacter`.
        source_character: String,
        /// `TargetLimb` (lower-cased name; `none` = whole body).
        target_limb: String,
        /// `AllowLimbAfflictions`.
        allow_limb_afflictions: bool,
        /// `MinStrength`.
        min_strength: f32,
    },
    /// `CheckConditionalAction` (§9.2).
    Conditional {
        /// `TargetTag`.
        target_tag: String,
        /// `LogicalOperator`.
        op: LogicOp,
        /// `ApplyTagToLinkedHulls`.
        tag_linked_hulls: String,
        /// `ApplyTagToHull`.
        tag_hull: String,
        /// `ApplyTagToTarget`.
        tag_target: String,
        /// `FailIfTargetNotFound`.
        fail_if_not_found: bool,
        /// The conditionals.
        conditionals: Vec<Comparison>,
    },
    /// `CheckConnectionAction` (§9.3).
    Connection {
        /// `ItemTag`.
        item_tag: String,
        /// `ConnectionName`.
        connection: String,
        /// `ConnectedItemTag`.
        connected_item_tag: String,
        /// `OtherConnectionName`.
        other_connection: String,
        /// `MinAmount`.
        min_amount: i32,
    },
    /// `CheckDataAction` (§9.4), `CheckReputationAction` (§9.6).
    Data {
        /// `Identifier`.
        identifier: String,
        /// `Condition` (or `value`).
        condition: String,
        /// `ForceString`.
        force_string: bool,
        /// `CheckAgainstMetadata`.
        against_metadata: bool,
        /// `CheckReputationAction` (§9.6): whose reputation the number is.
        reputation: Option<ReputationTarget>,
    },
    /// `CheckItemAction` (§9.9).
    Item(Box<CheckItemDef>),
    /// `CheckSelectedAction` (§9.16): item type 0 Primary, 1 Secondary,
    /// 2 Any.
    Selected {
        /// `CharacterTag`.
        character_tag: String,
        /// `TargetTag`.
        target_tag: String,
        /// `ItemType`.
        item_type: u8,
    },
    /// `CheckOrderAction` (§9.14).
    Order {
        /// `TargetTag`.
        target_tag: String,
        /// `OrderIdentifier`.
        order: String,
        /// `OrderOption`.
        option: String,
        /// `OrderTargetTag`.
        order_target_tag: String,
        /// `Priority` = Top.
        top: bool,
    },
    /// `CheckObjectiveAction` (§9.13): type 0 Added, 1 Completed,
    /// 2 Incomplete.
    Objective {
        /// `Type`.
        kind: u8,
        /// `Identifier`.
        identifier: String,
    },
    /// A question of the Home & Harbor DLC.
    HomeHarbor(Box<harbor::Question>),
    /// Whether somebody of the outpost works there (Home & Harbor).
    Workstation(harbor::Post),
    /// `CheckMoneyAction` (§9.12).
    Money {
        /// `Amount`.
        amount: i32,
        /// `TargetTag`.
        target_tag: String,
    },
    /// `CheckMissionAction` (§9.11): type 0 Current, 1 Selected,
    /// 2 Available.
    Mission {
        /// `Type`.
        kind: u8,
        /// `MissionIdentifier`.
        identifier: String,
        /// `MissionTag`.
        tag: String,
        /// `MissionCount`.
        count: i32,
        /// `MissionState`.
        state: i32,
    },
    /// `CheckPurchasedItemsAction` (§9.15).
    PurchasedItems {
        /// `Type` = Sold.
        sold: bool,
        /// `ItemIdentifier`.
        identifier: String,
        /// `ItemTag`.
        tag: String,
        /// `MinCount`.
        min_count: i32,
    },
    /// `CheckDifficultyAction` (§9.7).
    Difficulty {
        /// `MinDifficulty`.
        min: f32,
        /// `MaxDifficulty`.
        max: f32,
    },
    /// `CheckFireAction` (§9.8).
    Fire {
        /// `SubmarineType` (lower-cased name).
        submarine_type: String,
        /// `CheckForConnectedSubmarines`.
        connected: bool,
        /// `MinFireSize`.
        min_size: f32,
    },
    /// `CountTargetsAction` (§9.21).
    CountTargets(Box<CountTargetsDef>),
    /// `SkillCheckAction` (§9.22).
    Skill {
        /// `RequiredSkill`.
        skill: String,
        /// `RequiredLevel`.
        level: f32,
        /// `ProbabilityBased`.
        probability_based: bool,
        /// `TargetTag`.
        target_tag: String,
    },
    /// `RNGAction` (§9.23).
    Rng {
        /// `Chance`.
        chance: f32,
    },
    /// `CheckVisibilityAction` (§9.20).
    Visibility(Box<VisibilityDef>),
    /// A known binary action Abyssal does not evaluate yet: it decides
    /// Failure.
    Unsupported,
}

/// `CheckItemAction` attributes (§9.9).
#[derive(Debug, Clone)]
pub struct CheckItemDef {
    /// `TargetTag`.
    pub target_tag: String,
    /// `ItemIdentifiers`.
    pub identifiers: Vec<String>,
    /// `ItemTags`.
    pub tags: Vec<String>,
    /// `Amount`.
    pub amount: i32,
    /// `HullTag`.
    pub hull_tag: String,
    /// `ApplyTagToTarget`.
    pub tag_target: String,
    /// `ApplyTagToItem`.
    pub tag_item: String,
    /// `RequireEquipped`.
    pub require_equipped: bool,
    /// `RequireWorn`.
    pub require_worn: bool,
    /// `Recursive`.
    pub recursive: bool,
    /// `ItemContainerIndex`.
    pub container_index: i32,
    /// `RequiredConditionalMatchPercentage` when the attribute is present.
    pub percentage: Option<f32>,
    /// `CompareToInitialAmount`.
    pub compare_to_initial: bool,
    /// `<Conditional>` children (all required).
    pub conditionals: Vec<Comparison>,
}

/// `CountTargetsAction` attributes (§9.21).
#[derive(Debug, Clone)]
pub struct CountTargetsDef {
    /// `TargetTag`.
    pub target_tag: String,
    /// `SecondRequiredTargetTag`.
    pub second_tag: String,
    /// `HullTag`.
    pub hull_tag: String,
    /// `MinAmount`.
    pub min: i32,
    /// `MaxAmount`.
    pub max: i32,
    /// `CompareToTarget`.
    pub compare_to: String,
    /// `MinPercentageRelativeToTarget`.
    pub min_percentage: f32,
    /// `MaxPercentageRelativeToTarget`.
    pub max_percentage: f32,
    /// Conditionals (any must match).
    pub conditionals: Vec<Comparison>,
}

/// Whose reputation an action means (`ReputationType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReputationTarget {
    /// `None`: a content error.
    #[default]
    None,
    /// The current location's faction.
    Location,
    /// The named faction.
    Faction,
}

/// `AIObjectiveCombat.CombatMode` in content; `None` = no reaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CombatMode {
    /// `Defensive`.
    Defensive,
    /// `Offensive`.
    Offensive,
    /// `Arrest`.
    Arrest,
    /// `Retreat`.
    Retreat,
    /// `None`.
    #[default]
    None,
}

/// `CombatAction` (§10.3).
#[derive(Debug, Clone, PartialEq)]
pub struct CombatDef {
    /// `CombatMode`.
    pub mode: CombatMode,
    /// `IsInstigator`.
    pub instigator: bool,
    /// `GuardReaction`.
    pub guard_reaction: CombatMode,
    /// `WitnessReaction`.
    pub witness_reaction: CombatMode,
    /// `NPCTag`.
    pub npc_tag: String,
    /// `EnemyTag`.
    pub enemy_tag: String,
    /// `CoolDown` (s).
    pub cooldown: f32,
    /// `AbandonOnReset`.
    pub abandon_on_reset: bool,
}

/// Where a `MissionAction` starts looking (§8.1 `TargetLocation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MissionTarget {
    /// The current location.
    #[default]
    Default,
    /// The first location of the mission that runs the action.
    MissionStartLocation,
    /// Its second location.
    MissionEndLocation,
}

/// `MissionAction` (§8.1).
#[derive(Debug, Clone, PartialEq)]
pub struct MissionActionDef {
    /// `MissionIdentifier`.
    pub identifier: String,
    /// `MissionTag` (used without an identifier).
    pub tag: String,
    /// `TargetLocation`.
    pub target: MissionTarget,
    /// `RequiredFaction`.
    pub required_faction: String,
    /// `AllowedBiomes`.
    pub allowed_biomes: Vec<String>,
    /// `locationtype`.
    pub location_types: Vec<String>,
    /// `MinLocationDistance`.
    pub min_distance: i32,
    /// `MaxLocationDistance`.
    pub max_distance: i32,
    /// `UnlockFurtherOnMap`.
    pub further_on_map: bool,
    /// `MarkLocationAsDiscovered`.
    pub mark_discovered: bool,
    /// `CreateLocationIfNotFound`.
    pub create_location: bool,
    /// `UnlockInitialMission`.
    pub unlock_initial: bool,
    /// `CreateUnlockNotification`.
    pub notification: bool,
    /// `DisallowBiomeGates`.
    pub disallow_gates: bool,
    /// `MinLevelDifficulty`, `MaxLevelDifficulty`.
    pub difficulty: [f32; 2],
    /// `MinMapPosition`, `MaxMapPosition`.
    pub map_position: [f32; 2],
    /// `UnlockInLevelLeadingToLocation`.
    pub in_level_leading_there: bool,
    /// `ExpireAfter`.
    pub expire_after: i32,
    /// What the Home & Harbor DLC asks of the place.
    pub place: harbor::MissionPlace,
}

/// `MissionStateAction` attributes (§10.27). `None` = the attribute is
/// absent and does not apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissionStateDef {
    /// `MissionIdentifier` (empty = the event's triggering mission).
    pub identifier: String,
    /// `Operation` = Add.
    pub add: bool,
    /// `State` (or `value`).
    pub state: Option<i32>,
    /// `ForceFailure`.
    pub force_failure: Option<bool>,
    /// `ForceRetry`.
    pub force_retry: Option<bool>,
}

/// `CheckVisibilityAction` attributes (§9.20).
#[derive(Debug, Clone, PartialEq)]
pub struct VisibilityDef {
    /// `EntityTag`: who looks.
    pub entity_tag: String,
    /// `ExcludedEntityTag`: those do not look.
    pub excluded_tag: String,
    /// `TargetTag`: who is to be seen.
    pub target_tag: String,
    /// `CheckFacing`.
    pub check_facing: bool,
    /// `MaxDistance` (px).
    pub max_distance: f32,
    /// `ApplyTagToEntity`.
    pub apply_to_entity: String,
    /// `ApplyTagToTarget`.
    pub apply_to_target: String,
    /// `AllowSameEntity`.
    pub allow_same: bool,
}

/// How `SetPriceMultiplierAction` changes a multiplier (§10.20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceOperation {
    /// The new value.
    Set,
    /// Times the value.
    Multiply,
    /// No more than the value.
    Min,
    /// No less than the value.
    Max,
}

/// `ModifyLocationAction` attributes (§10.12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifyLocationDef {
    /// `TargetLocation`; `None` = `LocationType`.
    pub target: Option<MissionTarget>,
    /// `TargetLocationType`.
    pub target_type: String,
    /// `Faction`.
    pub faction: String,
    /// `SecondaryFaction`.
    pub secondary_faction: String,
    /// `Type`.
    pub location_type: String,
    /// `Name`.
    pub name: String,
    /// `ResetKilledCharacters`.
    pub reset_killed: bool,
    /// `ClearMissions`.
    pub clear_missions: bool,
}

/// Every action type.
#[derive(Debug, Clone)]
pub enum ActionKind {
    /// `WaitAction` (§3.1).
    Wait {
        /// `Time`.
        time: f32,
    },
    /// `Label` (§2.5).
    Label {
        /// `Name`.
        name: String,
    },
    /// `GoTo` (§2.5).
    GoTo {
        /// `Name`.
        name: String,
        /// `MaxTimes`.
        max_times: i32,
        /// `EndConversation`.
        end_conversation: bool,
    },
    /// `OnRoundEndAction` (§10.31).
    OnRoundEnd {
        /// Sub-actions.
        group: Group,
    },
    /// A binary-option action (§2.4).
    Binary {
        /// The condition.
        check: Check,
        /// `Success` group.
        success: Option<Group>,
        /// `Failure` group.
        failure: Option<Group>,
    },
    /// `TriggerEventAction` (§10.30).
    TriggerEvent {
        /// `Identifier`.
        identifier: String,
        /// `EventTag`.
        tag: String,
        /// `NextRound`.
        next_round: bool,
    },
    /// `CancelEventAction` (§10.28); empty = the own event.
    CancelEvent {
        /// `Identifier`.
        identifier: String,
    },
    /// `SetEventStateAction` (§10.29).
    SetEventState {
        /// `State`.
        state: EventState,
        /// `TargetTag`: whose log shows it; empty: everybody's.
        target_tag: String,
    },
    /// `ClearTagAction` (§9.24).
    ClearTag {
        /// `Tag`.
        tag: String,
    },
    /// `TagAction` (§9.25).
    Tag(Box<TagDef>),
    /// `SetDataAction` (§9.5).
    SetData {
        /// `Operation`.
        op: DataOp,
        /// `Value` (`None` when absent).
        value: Option<String>,
        /// `Identifier`.
        identifier: String,
    },
    /// `MoneyAction` (§10.11).
    Money {
        /// `Amount`.
        amount: i32,
        /// `TargetTag`.
        target_tag: String,
    },
    /// `MissionAction` (§8).
    Mission(Box<MissionActionDef>),
    /// `MissionStateAction` (§10.27).
    MissionState(Box<MissionStateDef>),
    /// An action of the Home & Harbor DLC.
    HomeHarbor(Box<harbor::Deed>),
    /// Something happens to people of the player's outpost.
    Residents(harbor::PeopleDeed),
    /// Somebody of the outpost talks and does something.
    Service(Box<harbor::Talk>),
    /// `ModifyLocationAction` (§10.12).
    ModifyLocation(Box<ModifyLocationDef>),
    /// `SetPriceMultiplierAction` (§10.20).
    SetPriceMultiplier {
        /// `Multiplier`.
        multiplier: f32,
        /// `Operation`.
        operation: PriceOperation,
        /// `TargetMultiplier`: repairs and shuttles instead of the clinic.
        mechanical: bool,
    },
    /// `ReputationAction` (§10.19).
    Reputation {
        /// `Increase`.
        increase: f32,
        /// `Min`, `Max`.
        range: [f32; 2],
        /// `Identifier` (a faction).
        identifier: String,
        /// `TargetType`.
        target: ReputationTarget,
    },
    /// `UnlockPathAction` (§10.24).
    UnlockPath,
    /// `UnhideSubmarineEncounterAction` (§10.23).
    UnhideEncounter,
    /// `LayerAction` (§10.10). Shaking and moving layers are not modelled
    /// (never used by vanilla).
    Layer {
        /// `Layer`.
        layer: String,
        /// `Enabled`.
        enabled: bool,
        /// `SubmarineType` flags (0 = any).
        submarine_type: u8,
        /// `ContinueIfNotFound`.
        go_on: bool,
    },
    /// `DamageBeaconStationAction` (§10.4): the chances per wire, wall and
    /// device.
    DamageBeacon {
        /// `DisconnectWireProbability`.
        wires: f32,
        /// `DamageWallProbability`.
        walls: f32,
        /// `DamageDeviceProbability`.
        devices: f32,
    },
    /// `CombatAction` (§10.3).
    Combat(Box<CombatDef>),
    /// `AddScoreAction` (`net-pvp.md` §3.1).
    AddScore {
        /// `Team`, unless a target decides.
        team: TeamId,
        /// `TargetTag`: the first character with it decides whose points they are.
        target_tag: String,
        /// `Amount`.
        amount: i32,
    },
    /// `GiveExpAction` (§10.7).
    GiveExp {
        /// `Amount`.
        amount: i32,
        /// `TargetTag`.
        target_tag: String,
    },
    /// `GiveSkillExpAction` (§10.8).
    GiveSkillExp {
        /// `Skill`.
        skill: String,
        /// `Amount`.
        amount: f32,
        /// `TargetTag`.
        target_tag: String,
    },
    /// `SpawnAction` (§6).
    Spawn(Box<SpawnDef>),
    /// `StatusEffectAction` (§10.21).
    StatusEffect {
        /// `TargetTag`.
        target_tag: String,
        /// The `StatusEffect` children.
        effects: Vec<Arc<StatusEffectDef>>,
    },
    /// `AfflictionAction` (§10.2).
    Affliction {
        /// `Affliction`.
        affliction: String,
        /// `Strength`.
        strength: f32,
        /// `LimbType` (lower-cased; `none` = no limb).
        limb: String,
        /// `TargetTag`.
        target_tag: String,
        /// `MultiplyByMaxVitality`.
        multiply_by_max_vitality: bool,
    },
    /// `GodModeAction` (§10.9).
    GodMode {
        /// `Enabled`.
        enabled: bool,
        /// `UpdateAfflictions`.
        update_afflictions: bool,
        /// `TargetTag`.
        target_tag: String,
    },
    /// `TeleportAction` (§10.22).
    Teleport {
        /// `Position` = Outpost (else MainSub).
        outpost: bool,
        /// `SpawnType` flags.
        spawn_type: u8,
        /// `SpawnPointTag`.
        spawn_point_tag: String,
        /// `TargetTag`.
        target_tag: String,
    },
    /// `NPCChangeTeamAction` (§10.13).
    NpcChangeTeam {
        /// `NPCTag`.
        npc_tag: String,
        /// `TeamID` (legacy `teamtag`, `team`).
        team: TeamId,
        /// `AddToCrew`.
        add_to_crew: bool,
        /// `RemoveFromCrew`.
        remove_from_crew: bool,
    },
    /// `NPCWaitAction` (§10.16).
    NpcWait {
        /// `NPCTag`.
        npc_tag: String,
        /// `Wait`.
        wait: bool,
        /// `AbandonOnReset`.
        abandon_on_reset: bool,
        /// `Priority` (clamped to [60, 100]).
        priority: f32,
    },
    /// `NPCFollowAction` (§10.14).
    NpcFollow {
        /// `NPCTag`.
        npc_tag: String,
        /// `TargetTag`.
        target_tag: String,
        /// `Follow`.
        follow: bool,
        /// `ForceWalk`.
        force_walk: bool,
        /// `MaxTargets`.
        max_targets: i32,
        /// `AbandonOnReset`.
        abandon_on_reset: bool,
        /// `Priority` (clamped to [60, 100]).
        priority: f32,
        /// `RandomizeTarget`.
        randomize_target: bool,
    },
    /// `NPCOperateItemAction` (§10.15).
    NpcOperateItem {
        /// `NPCTag`.
        npc_tag: String,
        /// `TargetTag`.
        target_tag: String,
        /// `ItemComponentName`.
        component: String,
        /// `OrderOption`.
        option: String,
        /// `RequireEquip`.
        require_equip: bool,
        /// `Operate`.
        operate: bool,
        /// `MaxTargets`.
        max_targets: i32,
        /// `Priority` (clamped to [60, 100]).
        priority: f32,
        /// `AbandonOnReset`.
        abandon_on_reset: bool,
    },
    /// `RemoveItemAction` (§10.18).
    RemoveItem {
        /// `TargetTag`.
        target_tag: String,
        /// `ItemIdentifiers` (legacy `itemidentifier`, `identifier`).
        identifiers: Vec<String>,
        /// `ItemTags` (legacy `tag`).
        tags: Vec<String>,
        /// `Amount`.
        amount: i32,
        /// `RemoveContainedItems`.
        remove_contained: bool,
    },
    /// `FireAction` (§10.5).
    Fire {
        /// `Size`.
        size: f32,
        /// `TargetTag`.
        target_tag: String,
    },
    /// `ForceSayAction` (§10.6).
    ForceSay {
        /// `TargetTag`.
        target_tag: String,
        /// `Message`.
        message: String,
        /// `SayInRadio`.
        radio: bool,
    },
    /// `TriggerAction` (§7).
    Trigger(Box<TriggerDef>),
    /// `WaitForItemFabricatedAction` (§10.25).
    WaitFabricated(Box<FabricatedDef>),
    /// `WaitForItemUsedAction` (§10.26).
    WaitUsed(Box<UsedDef>),
    /// `ConversationAction` (§5).
    Conversation(Box<ConversationDef>),
    /// `MessageBoxAction` (§11.4).
    MessageBox(Box<MessageBoxDef>),
    /// `EventObjectiveAction` / `TutorialSegmentAction` (§11.2): type
    /// 0 Trigger … 7 FailAndRemove.
    EventObjective {
        /// `Type`.
        op: u8,
        /// `Identifier` (or `id`).
        identifier: String,
        /// `ObjectiveTag`.
        objective_tag: String,
        /// `CanBeCompleted`.
        can_be_completed: bool,
        /// `ParentObjectiveId`.
        parent: String,
        /// `TargetTag`: whose players see it (multiplayer only).
        target_tag: String,
        /// `TextTag`.
        text_tag: String,
        /// `AutoPlayVideo` (obsolete, `Trigger` only).
        autoplay_video: bool,
        /// `VideoFile` (obsolete, `Trigger` only).
        video_file: String,
        /// `Width`, `Height` of the info box (obsolete, `Trigger` only).
        size: [i32; 2],
    },
    /// `HighlightAction` / `TutorialHighlightAction` (§11.3).
    Highlight {
        /// `TargetTag`.
        target_tag: String,
        /// `TargetCharacter`.
        target_character: String,
        /// `State`.
        state: bool,
    },
    /// `InventoryHighlightAction` (§11.5).
    InventoryHighlight {
        /// `TargetTag`.
        target_tag: String,
        /// `ItemIdentifier`.
        item_identifier: String,
        /// `ItemContainerIndex`.
        container_index: i32,
        /// `Recursive`.
        recursive: bool,
    },
    /// `UIHighlightAction` (§11.6).
    UiHighlight(Box<UiHighlightDef>),
    /// `TutorialIconAction` (§10.33): type 0 Add, 1 Remove, 2 RemoveTarget,
    /// 3 RemoveIcon, 4 Clear.
    TutorialIcon {
        /// `Type`.
        op: u8,
        /// `TargetTag`.
        target_tag: String,
        /// `IconStyle`.
        icon_style: String,
    },
    /// `TutorialCompleteAction` (§10.32).
    TutorialComplete,
    /// `EventLogAction` (§11.1).
    EventLog(Box<EventLogDef>),
    /// A known action type that Abyssal does not run yet: it finishes at
    /// once (logged).
    Unsupported,
}

impl ActionDef {
    /// Builds the `OnRoundEndAction` of an event.
    pub(crate) fn on_round_end(el: &Element, group: Group) -> Self {
        Self {
            name: el.name.clone(),
            line: el.line,
            index: 0,
            kind: ActionKind::OnRoundEnd { group },
        }
    }

    /// Whether Abyssal runs this action type.
    pub fn support(&self) -> ActionSupport {
        match &self.kind {
            ActionKind::Unsupported
            | ActionKind::Binary {
                check: Check::Unsupported,
                ..
            } => ActionSupport::Unsupported,
            _ => ActionSupport::Implemented,
        }
    }

    /// The sub-actions this action exposes to the action tree (§2.6):
    /// `Success` then `Failure` of binary options, the actions of every
    /// conversation option. Interrupt groups and `OnRoundEndAction` are not
    /// part of the tree.
    pub fn tree_children(&self) -> Vec<&Arc<ActionDef>> {
        match &self.kind {
            ActionKind::Binary {
                success, failure, ..
            } => success
                .iter()
                .flatten()
                .chain(failure.iter().flatten())
                .collect(),
            ActionKind::Conversation(c) => c.options.iter().flat_map(|o| &o.actions).collect(),
            _ => Vec::new(),
        }
    }

    /// Every action in the tree below and including this one, depth first,
    /// with depth (this one = `depth`).
    pub fn walk<'a>(&'a self, depth: u32, out: &mut Vec<(&'a ActionDef, u32)>) {
        out.push((self, depth));
        for c in self.tree_children() {
            c.walk(depth + 1, out);
        }
    }
}

/// Descendant index of every element below `root` (document order, root
/// excluded), keyed by element address.
pub(crate) fn descendant_indices(root: &Element) -> HashMap<usize, u32> {
    fn go(el: &Element, next: &mut u32, out: &mut HashMap<usize, u32>) {
        for c in &el.children {
            out.insert(std::ptr::from_ref(c) as usize, *next);
            *next += 1;
            go(c, next, out);
        }
    }
    let mut out = HashMap::default();
    let mut next = 0;
    go(root, &mut next, &mut out);
    out
}

/// Parses the child elements of `el` as a group.
pub(crate) fn parse_group(
    el: &Element,
    indices: &HashMap<usize, u32>,
    issues: &mut Issues,
) -> Group {
    parse_list(el.children.iter(), indices, issues)
}

/// Parses a list of action elements (failing ones are dropped, §1.1).
pub(crate) fn parse_list<'a>(
    elements: impl Iterator<Item = &'a Element>,
    indices: &HashMap<usize, u32>,
    issues: &mut Issues,
) -> Group {
    let mut out = Vec::new();
    for el in elements {
        if el.is("statuseffect") {
            issues.error(format!(
                "line {}: configure status effects inside a StatusEffectAction",
                el.line
            ));
            continue;
        }
        if let Some(a) = parse_action(el, indices, issues) {
            out.push(Arc::new(a));
        }
    }
    out
}

/// Base-game action names Abyssal does not run yet (lower-case), and
/// whether they are binary options.
const UNSUPPORTED: [(&str, bool); 3] = [
    ("persistenttagcharacteraction", false),
    ("checklocationaction", true),
    ("checktalentaction", true),
];

/// Clamps an NPC objective priority (§10.14–§10.16).
fn priority(el: &Element, default: f32) -> f32 {
    f32_or(el, "priority", default).clamp(60.0, 100.0)
}

fn s(el: &Element, name: &str) -> String {
    str_or(el, name).to_owned()
}

fn id(el: &Element, name: &str) -> String {
    str_or(el, name).trim().to_owned()
}

fn list(value: &str) -> Vec<String> {
    values::identifier_list(value).map(str::to_owned).collect()
}

/// Enum attribute: case-insensitive name or number among `names`.
fn enum_or(el: &Element, name: &str, names: &[&str], default: u8) -> u8 {
    let Some(v) = el.attr(name) else {
        return default;
    };
    let v = v.trim();
    if let Some(i) = names.iter().position(|n| n.eq_ignore_ascii_case(v)) {
        return i as u8;
    }
    v.parse::<u8>()
        .ok()
        .filter(|n| (*n as usize) < names.len())
        .unwrap_or(default)
}

/// Flags attribute (`SpawnType`, `SubmarineType`): comma-combined names or
/// a number.
fn flags(value: &str, names: &[(&str, u8)]) -> u8 {
    let mut out = 0;
    for part in value.split(',') {
        let p = part.trim();
        if let Some((_, v)) = names.iter().find(|(n, _)| n.eq_ignore_ascii_case(p)) {
            out |= v;
        } else if let Ok(n) = p.parse::<u8>() {
            out |= n;
        }
    }
    out
}

/// `SpawnType` flag values.
pub const SPAWN_TYPES: [(&str, u8); 8] = [
    ("path", 0),
    ("human", 1),
    ("enemy", 2),
    ("cargo", 4),
    ("corpse", 8),
    ("submarine", 16),
    ("exitpoint", 32),
    ("disabled", 64),
];

/// `TagAction` `SubmarineType` flag values (`Enemy` = `AIControlled`).
pub const TAG_SUB_TYPES: [(&str, u8); 8] = [
    ("any", 0),
    ("player", 1),
    ("outpost", 2),
    ("wreck", 4),
    ("beaconstation", 8),
    ("aicontrolled", 16),
    ("enemy", 16),
    ("ruin", 32),
];

/// Conditionals of a check (§9.2): the `<Conditional>` children, else the
/// element's own attributes minus `exclude`.
fn conditionals(el: &Element, exclude: &[&str], issues: &mut Issues) -> Vec<Comparison> {
    let mut errors = Vec::new();
    let mut out = Vec::new();
    let children: Vec<&Element> = el.children_named("conditional").collect();
    if children.is_empty() {
        let mut copy = el.clone();
        copy.children.clear();
        copy.attributes
            .retain(|(n, _)| !exclude.iter().any(|x| x.eq_ignore_ascii_case(n)));
        out = parse_conditional(&copy, &mut errors);
    } else {
        for c in children {
            let mut copy = c.clone();
            copy.attributes
                .retain(|(n, _)| !n.eq_ignore_ascii_case("itemcomponentcomparison"));
            out.extend(parse_conditional(&copy, &mut errors));
        }
    }
    for e in errors {
        issues.error(e);
    }
    out
}

/// Conditionals of `<Conditional>` children only (`CheckItemAction`,
/// `CountTargetsAction`).
fn child_conditionals(el: &Element, issues: &mut Issues) -> Vec<Comparison> {
    let mut errors = Vec::new();
    let mut out = Vec::new();
    for c in el.children_named("conditional") {
        out.extend(parse_conditional(c, &mut errors));
    }
    for e in errors {
        issues.error(e);
    }
    out
}

fn team(el: &Element, default: TeamId, issues: &mut Issues) -> TeamId {
    let raw = el
        .attr("teamtag")
        .or_else(|| el.attr("team"))
        .or_else(|| el.attr("teamid"));
    match raw {
        None => default,
        Some(v) => TeamId::parse(v).unwrap_or_else(|| {
            issues.error(format!("line {}: invalid team \"{v}\"", el.line));
            default
        }),
    }
}

/// Builds one action; `None` = dropped (unknown type, §1.1).
fn parse_action(
    el: &Element,
    indices: &HashMap<usize, u32>,
    issues: &mut Issues,
) -> Option<ActionDef> {
    let lower = el.name.to_ascii_lowercase();
    let binary_groups = |issues: &mut Issues| {
        let success = el.child("success").map(|g| parse_group(g, indices, issues));
        let failure = el.child("failure").map(|g| parse_group(g, indices, issues));
        (success, failure)
    };
    let kind = match lower.as_str() {
        "waitaction" => ActionKind::Wait {
            time: f32_or(el, "time", 0.0),
        },
        "label" => ActionKind::Label {
            name: s(el, "name"),
        },
        "goto" => ActionKind::GoTo {
            name: s(el, "name"),
            max_times: i32_or(el, "maxtimes", -1),
            end_conversation: bool_or(el, "endconversation", true),
        },
        "onroundendaction" => {
            issues.error(format!(
                "line {}: OnRoundEndAction is only allowed directly under the event",
                el.line
            ));
            ActionKind::OnRoundEnd {
                group: parse_group(el, indices, issues),
            }
        }
        "triggereventaction" => ActionKind::TriggerEvent {
            identifier: id(el, "identifier"),
            tag: id(el, "eventtag"),
            next_round: bool_or(el, "nextround", false),
        },
        "canceleventaction" => ActionKind::CancelEvent {
            identifier: id(el, "identifier"),
        },
        "seteventstateaction" | "settraitoreventstateaction" => ActionKind::SetEventState {
            state: event_state(el),
            target_tag: id(el, "targettag"),
        },
        "waitforitemfabricatedaction" => {
            let def = FabricatedDef {
                character_tag: id(el, "charactertag"),
                identifier: id(el, "itemidentifier"),
                tag: id(el, "itemtag"),
                amount: i32_or(el, "amount", 1),
                apply_tag: id(el, "applytagtoitem"),
            };
            if def.identifier.is_empty() && def.tag.is_empty() {
                issues.error(format!(
                    "line {}: WaitForItemFabricatedAction without an item's identifier or tag",
                    el.line
                ));
            }
            ActionKind::WaitFabricated(Box::new(def))
        }
        "waitforitemusedaction" => {
            let def = UsedDef {
                item_tag: id(el, "itemtag"),
                user_tag: id(el, "usertag"),
                component: id(el, "targetitemcomponent"),
                tag_item: id(el, "applytagtoitem"),
                tag_user: id(el, "applytagtouser"),
                tag_hull: id(el, "applytagtohull"),
                tag_linked_hulls: id(el, "applytagtolinkedhulls"),
                count: i32_or(el, "requiredusecount", 1),
            };
            if def.item_tag.is_empty() {
                issues.error(format!(
                    "line {}: WaitForItemUsedAction without an item",
                    el.line
                ));
            }
            ActionKind::WaitUsed(Box::new(def))
        }
        "cleartagaction" => ActionKind::ClearTag { tag: id(el, "tag") },
        "tagaction" => ActionKind::Tag(Box::new(parse_tag(el, issues))),
        "setdataaction" => ActionKind::SetData {
            op: match enum_or(el, "operation", &["set", "multiply", "add"], 0) {
                1 => DataOp::Multiply,
                2 => DataOp::Add,
                _ => DataOp::Set,
            },
            value: el.attr("value").map(str::to_owned),
            identifier: id(el, "identifier"),
        },
        "moneyaction" => ActionKind::Money {
            amount: i32_or(el, "amount", 0),
            target_tag: id(el, "targettag"),
        },
        "missionaction" => ActionKind::Mission(Box::new(parse_mission(el, issues))),
        "missionstateaction" => {
            let def = MissionStateDef {
                identifier: id(el, "missionidentifier"),
                add: enum_or(el, "operation", &["set", "add"], 0) == 1,
                state: (el.attr("value").is_some() || el.attr("state").is_some())
                    .then(|| i32_or(el, "value", i32_or(el, "state", 0))),
                force_failure: el
                    .attr("forcefailure")
                    .map(|_| bool_or(el, "forcefailure", false)),
                force_retry: el
                    .attr("forceretry")
                    .map(|_| bool_or(el, "forceretry", false)),
            };
            if def.add && def.state.unwrap_or(0) == 0 && def.force_failure != Some(true) {
                issues.warn(format!(
                    "line {}: MissionStateAction adds 0 to the state",
                    el.line
                ));
            }
            ActionKind::MissionState(Box::new(def))
        }
        "setpricemultiplieraction" => ActionKind::SetPriceMultiplier {
            multiplier: f32_or(el, "multiplier", 1.0),
            operation: match enum_or(el, "operation", &["set", "multiply", "min", "max"], 0) {
                1 => PriceOperation::Multiply,
                2 => PriceOperation::Min,
                3 => PriceOperation::Max,
                _ => PriceOperation::Set,
            },
            mechanical: enum_or(el, "targetmultiplier", &["store", "mechanical"], 0) == 1,
        },
        "modifylocationaction" => ActionKind::ModifyLocation(Box::new(ModifyLocationDef {
            target: match enum_or(
                el,
                "targetlocation",
                &[
                    "default",
                    "missionstartlocation",
                    "missionendlocation",
                    "locationtype",
                ],
                0,
            ) {
                1 => Some(MissionTarget::MissionStartLocation),
                2 => Some(MissionTarget::MissionEndLocation),
                3 => None,
                _ => Some(MissionTarget::Default),
            },
            target_type: id(el, "targetlocationtype"),
            faction: id(el, "faction"),
            secondary_faction: id(el, "secondaryfaction"),
            location_type: id(el, "type"),
            name: id(el, "name"),
            reset_killed: bool_or(el, "resetkilledcharacters", false),
            clear_missions: bool_or(el, "clearmissions", false),
        })),
        "reputationaction" => {
            let target = reputation_target(el);
            if target == ReputationTarget::None {
                issues.error(format!(
                    "line {}: ReputationAction without a TargetType",
                    el.line
                ));
            }
            ActionKind::Reputation {
                increase: f32_or(el, "increase", 0.0),
                range: [f32_or(el, "min", f32::MIN), f32_or(el, "max", f32::MAX)],
                identifier: id(el, "identifier"),
                target,
            }
        }
        "unlockpathaction" => ActionKind::UnlockPath,
        "unhidesubmarineencounteraction" => ActionKind::UnhideEncounter,
        "layeraction" => ActionKind::Layer {
            layer: id(el, "layer"),
            enabled: bool_or(el, "enabled", false),
            submarine_type: el
                .attr("submarinetype")
                .map_or(0, |v| flags(v, &TAG_SUB_TYPES)),
            go_on: bool_or(el, "continueifnotfound", true),
        },
        "damagebeaconstationaction" => ActionKind::DamageBeacon {
            wires: f32_or(el, "disconnectwireprobability", 0.0),
            walls: f32_or(el, "damagewallprobability", 0.0),
            devices: f32_or(el, "damagedeviceprobability", 0.0),
        },
        "combataction" => {
            let mode = |name: &str, default: u8| match enum_or(
                el,
                name,
                &["defensive", "offensive", "arrest", "retreat", "none"],
                default,
            ) {
                0 => CombatMode::Defensive,
                1 => CombatMode::Offensive,
                2 => CombatMode::Arrest,
                3 => CombatMode::Retreat,
                _ => CombatMode::None,
            };
            ActionKind::Combat(Box::new(CombatDef {
                mode: mode("combatmode", 1),
                instigator: bool_or(el, "isinstigator", false),
                guard_reaction: mode("guardreaction", 4),
                witness_reaction: mode("witnessreaction", 4),
                npc_tag: id(el, "npctag"),
                enemy_tag: id(el, "enemytag"),
                cooldown: f32_or(el, "cooldown", 120.0),
                abandon_on_reset: bool_or(el, "abandononreset", true),
            }))
        }
        "addscoreaction" => {
            let amount = i32_or(el, "amount", 1);
            if amount == 0 {
                issues.error(format!("line {}: {} gives no points", el.line, el.name));
            }
            let (team, target_tag) = (team(el, TeamId::None, issues), id(el, "targettag"));
            if target_tag.is_empty() && team == TeamId::None {
                issues.error(format!(
                    "line {}: {} without a team or target",
                    el.line, el.name
                ));
            }
            ActionKind::AddScore {
                team,
                target_tag,
                amount,
            }
        }
        "giveexpaction" | "giveskillexpaction" => {
            let target_tag = id(el, "targettag");
            if target_tag.is_empty() {
                issues.error(format!("line {}: {} without a TargetTag", el.line, el.name));
            }
            if lower == "giveexpaction" {
                ActionKind::GiveExp {
                    amount: i32_or(el, "amount", 0),
                    target_tag,
                }
            } else {
                ActionKind::GiveSkillExp {
                    skill: id(el, "skill"),
                    amount: f32_or(el, "amount", 0.0),
                    target_tag,
                }
            }
        }
        "spawnaction" => ActionKind::Spawn(Box::new(parse_spawn(el, issues))),
        "statuseffectaction" => {
            let mut effects = Vec::new();
            for c in el.children_named("statuseffect") {
                let (def, fx) = parse_status_effect(c, &AcceptAll, false);
                for e in fx.errors {
                    issues.error(e);
                }
                effects.push(Arc::new(def));
            }
            ActionKind::StatusEffect {
                target_tag: id(el, "targettag"),
                effects,
            }
        }
        "afflictionaction" => {
            let affliction = id(el, "affliction");
            if affliction.is_empty() {
                issues.error(format!(
                    "line {}: AfflictionAction without an affliction",
                    el.line
                ));
            }
            ActionKind::Affliction {
                affliction,
                strength: f32_or(el, "strength", 0.0),
                limb: el.attr("limbtype").unwrap_or("none").trim().to_lowercase(),
                target_tag: id(el, "targettag"),
                multiply_by_max_vitality: bool_or(el, "multiplybymaxvitality", false),
            }
        }
        "godmodeaction" => ActionKind::GodMode {
            enabled: bool_or(el, "enabled", true),
            update_afflictions: bool_or(el, "updateafflictions", false),
            target_tag: id(el, "targettag"),
        },
        "teleportaction" => ActionKind::Teleport {
            outpost: enum_or(el, "position", &["mainsub", "outpost"], 0) == 1,
            spawn_type: el.attr("spawntype").map_or(1, |v| flags(v, &SPAWN_TYPES)),
            spawn_point_tag: s(el, "spawnpointtag"),
            target_tag: id(el, "targettag"),
        },
        "npcchangeteamaction" => ActionKind::NpcChangeTeam {
            npc_tag: id(el, "npctag"),
            team: team(el, TeamId::None, issues),
            add_to_crew: bool_or(el, "addtocrew", false),
            remove_from_crew: bool_or(el, "removefromcrew", false),
        },
        "npcwaitaction" => ActionKind::NpcWait {
            npc_tag: id(el, "npctag"),
            wait: bool_or(el, "wait", true),
            abandon_on_reset: bool_or(el, "abandononreset", true),
            priority: priority(el, 90.0),
        },
        "npcfollowaction" => ActionKind::NpcFollow {
            npc_tag: id(el, "npctag"),
            target_tag: id(el, "targettag"),
            follow: bool_or(el, "follow", true),
            force_walk: bool_or(el, "forcewalk", false),
            max_targets: i32_or(el, "maxtargets", -1),
            abandon_on_reset: bool_or(el, "abandononreset", true),
            priority: priority(el, 90.0),
            randomize_target: bool_or(el, "randomizetarget", false),
        },
        "npcoperateitemaction" => ActionKind::NpcOperateItem {
            npc_tag: id(el, "npctag"),
            target_tag: id(el, "targettag"),
            component: el
                .attr("itemcomponentname")
                .unwrap_or("Controller")
                .trim()
                .to_owned(),
            option: id(el, "orderoption"),
            require_equip: bool_or(el, "requireequip", false),
            operate: bool_or(el, "operate", true),
            max_targets: i32_or(el, "maxtargets", -1),
            priority: priority(el, 100.0),
            abandon_on_reset: bool_or(el, "abandononreset", true),
        },
        "removeitemaction" => {
            let mut identifiers = list(str_or(el, "itemidentifiers"));
            if identifiers.is_empty() {
                identifiers = list(
                    el.attr("itemidentifier")
                        .or_else(|| el.attr("identifier"))
                        .unwrap_or(""),
                );
            }
            let mut tags = list(str_or(el, "itemtags"));
            if tags.is_empty() {
                tags = list(str_or(el, "tag"));
            }
            ActionKind::RemoveItem {
                target_tag: id(el, "targettag"),
                identifiers,
                tags,
                amount: i32_or(el, "amount", 1),
                remove_contained: bool_or(el, "removecontaineditems", false),
            }
        }
        "fireaction" => ActionKind::Fire {
            size: f32_or(el, "size", 10.0),
            target_tag: id(el, "targettag"),
        },
        "forcesayaction" => ActionKind::ForceSay {
            target_tag: id(el, "targettag"),
            message: s(el, "message"),
            radio: bool_or(el, "sayinradio", false),
        },
        "triggeraction" => {
            if el.attr("ignoreincapacitatedcharacters").is_some() {
                issues.warn(format!(
                    "line {}: TriggerAction has IgnoreIncapacitatedCharacters; did you mean DisableIfTargetIncapacitated?",
                    el.line
                ));
            }
            ActionKind::Trigger(Box::new(TriggerDef {
                target1: id(el, "target1tag"),
                target2: id(el, "target2tag"),
                module_type: id(el, "targetmoduletype"),
                apply1: id(el, "applytotarget1"),
                apply2: id(el, "applytotarget2"),
                outside: enum_or(el, "type", &["inside", "outside"], 0) == 1,
                radius: f32_or(el, "radius", 0.0),
                disable_in_combat: bool_or(el, "disableincombat", true),
                disable_if_incapacitated: bool_or(el, "disableiftargetincapacitated", true),
                wait_for_interaction: bool_or(el, "waitforinteraction", false),
                allow_multiple: bool_or(el, "allowmultipletargets", false),
                check_all: bool_or(el, "checkalltargets", false),
                select_on_trigger: bool_or(el, "selectontrigger", false),
            }))
        }
        "conversationaction" => {
            ActionKind::Conversation(Box::new(parse_conversation(el, indices, issues)))
        }
        "messageboxaction" => ActionKind::MessageBox(Box::new(parse_message_box(el))),
        "eventobjectiveaction" | "tutorialsegmentaction" => {
            let op = enum_or(
                el,
                "type",
                &[
                    "trigger",
                    "add",
                    "addifnotfound",
                    "complete",
                    "completeandremove",
                    "remove",
                    "fail",
                    "failandremove",
                ],
                1,
            );
            let mut identifier = id(el, "identifier");
            if identifier.is_empty() {
                identifier = id(el, "id");
            }
            let text_tag = id(el, "texttag");
            if !text_tag.is_empty() && op != 0 {
                issues.error(format!(
                    "line {}: EventObjectiveAction: TextTag is only used by the Trigger type",
                    el.line
                ));
            }
            if el.child("replace").is_some() {
                issues.error(format!(
                    "line {}: EventObjectiveAction does not support Replace elements",
                    el.line
                ));
            }
            ActionKind::EventObjective {
                op,
                identifier,
                objective_tag: id(el, "objectivetag"),
                can_be_completed: bool_or(el, "canbecompleted", true),
                parent: id(el, "parentobjectiveid"),
                target_tag: id(el, "targettag"),
                text_tag,
                autoplay_video: bool_or(el, "autoplayvideo", false),
                video_file: s(el, "videofile"),
                size: [i32_or(el, "width", 450), i32_or(el, "height", 80)],
            }
        }
        "highlightaction" | "tutorialhighlightaction" => ActionKind::Highlight {
            target_tag: id(el, "targettag"),
            target_character: id(el, "targetcharacter"),
            state: bool_or(el, "state", true),
        },
        "inventoryhighlightaction" => ActionKind::InventoryHighlight {
            target_tag: id(el, "targettag"),
            item_identifier: id(el, "itemidentifier"),
            container_index: i32_or(el, "itemcontainerindex", -1),
            recursive: bool_or(el, "recursive", false),
        },
        "uihighlightaction" => ActionKind::UiHighlight(Box::new(UiHighlightDef {
            id: el.attr("id").unwrap_or("none").trim().to_lowercase(),
            entity_identifier: id(el, "entityidentifier"),
            order_category: el
                .attr("ordercategory")
                .unwrap_or("emergency")
                .trim()
                .to_owned(),
            order_identifier: id(el, "orderidentifier"),
            order_option: id(el, "orderoption"),
            order_target_tag: id(el, "ordertargettag"),
            bounce: bool_or(el, "bounce", true),
            highlight_multiple: bool_or(el, "highlightmultiple", false),
        })),
        "tutorialiconaction" => ActionKind::TutorialIcon {
            op: enum_or(
                el,
                "type",
                &["add", "remove", "removetarget", "removeicon", "clear"],
                0,
            ),
            target_tag: id(el, "targettag"),
            icon_style: id(el, "iconstyle"),
        },
        "tutorialcompleteaction" => ActionKind::TutorialComplete,
        "eventlogaction" => ActionKind::EventLog(Box::new(parse_log(el, issues))),
        _ => {
            if let Some(check) =
                parse_check(el, &lower, issues).or_else(|| parse_harbor(el, issues))
            {
                let (success, failure) = binary_groups(issues);
                ActionKind::Binary {
                    check,
                    success,
                    failure,
                }
            } else if let Some((_, binary)) = UNSUPPORTED.iter().find(|(n, _)| *n == lower) {
                unsupported(*binary, binary_groups(issues))
            } else if let Some(deed) = harbor::deed(el) {
                ActionKind::HomeHarbor(Box::new(deed))
            } else if let Some(kind) = parse_people(el, issues) {
                kind
            } else {
                issues.error(format!(
                    "line {}: could not find an event action class \"{}\"",
                    el.line, el.name
                ));
                return None;
            }
        }
    };
    Some(ActionDef {
        name: el.name.clone(),
        line: el.line,
        index: indices
            .get(&(std::ptr::from_ref(el) as usize))
            .copied()
            .unwrap_or(0),
        kind,
    })
}

/// What the Home & Harbor DLC does with people of the outpost, and its
/// mission action.
fn parse_people(el: &Element, issues: &mut Issues) -> Option<ActionKind> {
    if el.is("MissionActionExtended") {
        let mut m = parse_mission(el, issues);
        m.place = harbor::MissionPlace::read(el);
        return Some(ActionKind::Mission(Box::new(m)));
    }
    let mut errors = Vec::new();
    let kind = if let Some(p) = harbor::people(el, &mut errors) {
        Some(ActionKind::Residents(p))
    } else if let Some(t) = harbor::talk(el, &mut errors) {
        Some(ActionKind::Service(Box::new(t)))
    } else {
        el.is("DwellerTagAction").then(|| {
            // Matches original behaviour: they are always of this team.
            let mut t = parse_tag(el, issues);
            t.team = 8;
            t.residents = harbor::residents(el);
            ActionKind::Tag(Box::new(t))
        })
    };
    for e in errors {
        issues.error(format!("line {}: {}: {e}", el.line, el.name));
    }
    kind
}

/// A question of the Home & Harbor DLC.
fn parse_harbor(el: &Element, issues: &mut Issues) -> Option<Check> {
    let mut errors = Vec::new();
    let post = harbor::post(el, &mut errors).map(Check::Workstation);
    let question = harbor::question(el, &mut errors);
    for e in errors {
        issues.error(format!("line {}: {}: {e}", el.line, el.name));
    }
    post.or_else(|| question.map(|q| Check::HomeHarbor(Box::new(q))))
}

fn unsupported(binary: bool, (success, failure): (Option<Group>, Option<Group>)) -> ActionKind {
    if binary {
        ActionKind::Binary {
            check: Check::Unsupported,
            success,
            failure,
        }
    } else {
        ActionKind::Unsupported
    }
}

fn reputation_target(el: &Element) -> ReputationTarget {
    match enum_or(el, "targettype", &["none", "location", "faction"], 0) {
        1 => ReputationTarget::Location,
        2 => ReputationTarget::Faction,
        _ => ReputationTarget::None,
    }
}

/// `MissionAction` (§8.1) with its load errors.
fn parse_mission(el: &Element, issues: &mut Issues) -> MissionActionDef {
    let notification = bool_or(el, "createunlocknotification", true);
    let def = MissionActionDef {
        identifier: id(el, "missionidentifier"),
        tag: id(el, "missiontag"),
        target: match enum_or(
            el,
            "targetlocation",
            &["default", "missionstartlocation", "missionendlocation"],
            0,
        ) {
            1 => MissionTarget::MissionStartLocation,
            2 => MissionTarget::MissionEndLocation,
            _ => MissionTarget::Default,
        },
        required_faction: id(el, "requiredfaction"),
        allowed_biomes: list(str_or(el, "allowedbiomes")),
        location_types: list(str_or(el, "locationtype")),
        min_distance: i32_or(el, "minlocationdistance", 0),
        max_distance: i32_or(el, "maxlocationdistance", i32::MAX),
        further_on_map: bool_or(el, "unlockfurtheronmap", true),
        mark_discovered: bool_or(el, "marklocationasdiscovered", notification),
        create_location: bool_or(el, "createlocationifnotfound", false),
        unlock_initial: bool_or(el, "unlockinitialmission", true),
        notification,
        disallow_gates: bool_or(el, "disallowbiomegates", false),
        difficulty: [
            f32_or(el, "minleveldifficulty", 0.0),
            f32_or(el, "maxleveldifficulty", f32::MAX),
        ],
        map_position: [
            f32_or(el, "minmapposition", 0.0),
            f32_or(el, "maxmapposition", 1.0),
        ],
        in_level_leading_there: bool_or(el, "unlockinlevelleadingtolocation", false),
        expire_after: i32_or(el, "expireafter", -1),
        place: harbor::MissionPlace::default(),
    };
    let problem = if def.identifier.is_empty() && def.tag.is_empty() {
        Some("neither MissionIdentifier nor MissionTag")
    } else if !def.identifier.is_empty() && !def.tag.is_empty() {
        Some("both MissionIdentifier and MissionTag (the tag is ignored)")
    } else if def.max_distance < def.min_distance {
        Some("a MaxLocationDistance below MinLocationDistance")
    } else {
        None
    };
    if let Some(p) = problem {
        issues.error(format!("line {}: MissionAction with {p}", el.line));
    }
    def
}

/// The `CompleteCheckDataAction` child of a mission (§9.4): the
/// `CheckDataAction` its element describes.
pub(crate) fn parse_data_check(el: &Element, issues: &mut Issues) -> Option<Check> {
    parse_check(el, "checkdataaction", issues)
}

fn parse_check(el: &Element, lower: &str, issues: &mut Issues) -> Option<Check> {
    Some(match lower {
        "checkafflictionaction" => Check::Affliction {
            identifier: id(el, "identifier"),
            target_tag: id(el, "targettag"),
            source_character: id(el, "sourcecharacter"),
            target_limb: el
                .attr("targetlimb")
                .unwrap_or("none")
                .trim()
                .to_lowercase(),
            allow_limb_afflictions: bool_or(el, "allowlimbafflictions", true),
            min_strength: f32_or(el, "minstrength", 0.0),
        },
        "checkconditionalaction" => {
            let target_tag = id(el, "targettag");
            let conditionals = conditionals(
                el,
                &[
                    "targettag",
                    "logicaloperator",
                    "applytagtolinkedhulls",
                    "applytagtohull",
                    "itemcomponentcomparison",
                ],
                issues,
            );
            if target_tag.is_empty() || conditionals.is_empty() {
                issues.error(format!(
                    "line {}: CheckConditionalAction without a target tag or conditionals",
                    el.line
                ));
            }
            Check::Conditional {
                target_tag,
                op: LogicOp::parse(str_or(el, "logicaloperator"), LogicOp::Or),
                tag_linked_hulls: id(el, "applytagtolinkedhulls"),
                tag_hull: id(el, "applytagtohull"),
                tag_target: id(el, "applytagtotarget"),
                fail_if_not_found: bool_or(el, "failiftargetnotfound", true),
                conditionals,
            }
        }
        "checkconnectionaction" => Check::Connection {
            item_tag: id(el, "itemtag"),
            connection: id(el, "connectionname"),
            connected_item_tag: id(el, "connecteditemtag"),
            other_connection: id(el, "otherconnectionname"),
            min_amount: i32_or(el, "minamount", 1),
        },
        "checkdataaction" | "checkreputationaction" => {
            let mut condition = s(el, "condition");
            if condition.is_empty() {
                condition = s(el, "value");
            }
            if condition.is_empty() {
                issues.error(format!("line {}: {} without a condition", el.line, el.name));
            }
            Check::Data {
                identifier: id(el, "identifier"),
                condition,
                force_string: bool_or(el, "forcestring", false),
                against_metadata: bool_or(el, "checkagainstmetadata", false),
                reputation: (lower == "checkreputationaction").then(|| reputation_target(el)),
            }
        }
        "checkitemaction" => {
            let conditionals = child_conditionals(el, issues);
            let def = CheckItemDef {
                target_tag: id(el, "targettag"),
                identifiers: list(str_or(el, "itemidentifiers")),
                tags: list(str_or(el, "itemtags")),
                amount: i32_or(el, "amount", 1),
                hull_tag: id(el, "hulltag"),
                tag_target: id(el, "applytagtotarget"),
                tag_item: id(el, "applytagtoitem"),
                require_equipped: bool_or(el, "requireequipped", false),
                require_worn: bool_or(el, "requireworn", false),
                recursive: bool_or(el, "recursive", true),
                container_index: i32_or(el, "itemcontainerindex", -1),
                percentage: el.attr("requiredconditionalmatchpercentage").map(|v| {
                    values::parse_f32(v.trim())
                        .unwrap_or(100.0)
                        .clamp(0.0, 100.0)
                }),
                compare_to_initial: bool_or(el, "comparetoinitialamount", false),
                conditionals,
            };
            if def.tags.is_empty() && def.identifiers.is_empty() && def.target_tag.is_empty() {
                issues.error(format!(
                    "line {}: CheckItemAction without tags, identifiers or a target tag",
                    el.line
                ));
            }
            if def.percentage.is_some() && def.conditionals.is_empty() {
                issues.error(format!(
                    "line {}: CheckItemAction: a match percentage needs conditionals",
                    el.line
                ));
            }
            if def.percentage.is_some() && def.amount != 1 {
                issues.error(format!(
                    "line {}: CheckItemAction: Amount and a match percentage together",
                    el.line
                ));
            }
            Check::Item(Box::new(def))
        }
        "checktraitoreventstateaction" => Check::TraitorState {
            state: event_state(el),
        },
        "checktraitorvoteaction" => Check::TraitorVote {
            target_tag: id(el, "target"),
        },
        "checkselectedaction" => Check::Selected {
            character_tag: id(el, "charactertag"),
            target_tag: id(el, "targettag"),
            item_type: enum_or(el, "itemtype", &["primary", "secondary", "any"], 2),
        },
        "checkorderaction" => Check::Order {
            target_tag: id(el, "targettag"),
            order: id(el, "orderidentifier"),
            option: id(el, "orderoption"),
            order_target_tag: id(el, "ordertargettag"),
            top: enum_or(el, "priority", &["top", "any"], 1) == 0,
        },
        "checkobjectiveaction" => Check::Objective {
            kind: enum_or(el, "type", &["added", "completed", "incomplete"], 1),
            identifier: id(el, "identifier"),
        },
        "checkvisibilityaction" => Check::Visibility(Box::new(VisibilityDef {
            entity_tag: id(el, "entitytag"),
            excluded_tag: id(el, "excludedentitytag"),
            target_tag: id(el, "targettag"),
            check_facing: bool_or(el, "checkfacing", false),
            max_distance: f32_or(el, "maxdistance", 1000.0),
            apply_to_entity: id(el, "applytagtoentity"),
            apply_to_target: id(el, "applytagtotarget"),
            allow_same: bool_or(el, "allowsameentity", true),
        })),
        "checkmoneyaction" => Check::Money {
            amount: i32_or(el, "amount", 0),
            target_tag: id(el, "targettag"),
        },
        "checkmissionaction" => Check::Mission {
            kind: enum_or(el, "type", &["current", "selected", "available"], 0),
            identifier: id(el, "missionidentifier"),
            tag: id(el, "missiontag"),
            count: i32_or(el, "missioncount", 1).max(0),
            state: i32_or(el, "missionstate", -1),
        },
        "checkpurchaseditemsaction" => Check::PurchasedItems {
            sold: enum_or(el, "type", &["purchased", "sold"], 0) == 1,
            identifier: id(el, "itemidentifier"),
            tag: id(el, "itemtag"),
            min_count: i32_or(el, "mincount", 1).max(1),
        },
        "checkdifficultyaction" => {
            let min = f32_or(el, "mindifficulty", 0.0);
            let max = f32_or(el, "maxdifficulty", 100.0);
            if max <= min {
                issues.error(format!(
                    "line {}: CheckDifficultyAction: max ≤ min",
                    el.line
                ));
            }
            Check::Difficulty { min, max }
        }
        "checkfireaction" => Check::Fire {
            submarine_type: el
                .attr("submarinetype")
                .unwrap_or("player")
                .trim()
                .to_lowercase(),
            connected: bool_or(el, "checkforconnectedsubmarines", false),
            min_size: f32_or(el, "minfiresize", 1.0),
        },
        "counttargetsaction" => {
            let compare_to = id(el, "comparetotarget");
            let mut min = i32_or(el, "minamount", -1);
            let mut max = i32_or(el, "maxamount", -1);
            if compare_to.is_empty() {
                let amount = i32_or(el, "amount", -1);
                if amount > -1 {
                    min = amount;
                    max = amount;
                }
            }
            let def = CountTargetsDef {
                target_tag: id(el, "targettag"),
                second_tag: id(el, "secondrequiredtargettag"),
                hull_tag: id(el, "hulltag"),
                min,
                max,
                min_percentage: f32_or(el, "minpercentagerelativetotarget", -1.0),
                max_percentage: f32_or(el, "maxpercentagerelativetotarget", -1.0),
                conditionals: child_conditionals(el, issues),
                compare_to,
            };
            if def.max > -1 && def.min > def.max {
                issues.error(format!("line {}: CountTargetsAction: min > max", el.line));
            }
            if !def.compare_to.is_empty() && def.min_percentage < 0.0 && def.max_percentage < 0.0 {
                issues.error(format!(
                    "line {}: CountTargetsAction: CompareToTarget without a percentage",
                    el.line
                ));
            }
            Check::CountTargets(Box::new(def))
        }
        "skillcheckaction" => {
            let target_tag = id(el, "targettag");
            if target_tag.is_empty() {
                issues.error(format!(
                    "line {}: SkillCheckAction without a target tag",
                    el.line
                ));
            }
            Check::Skill {
                skill: id(el, "requiredskill"),
                level: f32_or(el, "requiredlevel", 0.0),
                probability_based: bool_or(el, "probabilitybased", true),
                target_tag,
            }
        }
        "rngaction" => {
            let chance = f32_or(el, "chance", 0.0);
            if chance >= 1.0 || chance <= 0.0 {
                issues.error(format!(
                    "line {}: RNGAction chance {chance} is outside (0, 1)",
                    el.line
                ));
            }
            Check::Rng { chance }
        }
        _ => return None,
    })
}

fn event_state(el: &Element) -> EventState {
    match enum_or(el, "state", &["incomplete", "completed", "failed"], 1) {
        0 => EventState::Incomplete,
        2 => EventState::Failed,
        _ => EventState::Completed,
    }
}

fn parse_tag(el: &Element, issues: &mut Issues) -> TagDef {
    let mut criteria = Vec::new();
    for entry in str_or(el, "criteria").split(';') {
        let mut parts = entry.split(':');
        let key = parts.next().unwrap_or("").trim().to_lowercase();
        let value = parts.next().unwrap_or("").trim().to_owned();
        const KEYS: [&str; 20] = [
            "players",
            "player",
            "traitor",
            "nontraitor",
            "nontraitorplayer",
            "bot",
            "crew",
            "humanprefabidentifier",
            "humanprefabtag",
            "jobidentifier",
            "speciesname",
            "persistenttag",
            "eventtag",
            "structureidentifier",
            "structurespecialtag",
            "itemidentifier",
            "itemtag",
            "hull",
            "hullname",
            "submarine",
        ];
        if KEYS.contains(&key.as_str()) || key == "playersubmarineoutpostentrancehull" {
            criteria.push((key, value));
        } else {
            issues.error(format!(
                "line {}: TagAction: unknown criterion \"{entry}\"",
                el.line
            ));
        }
    }
    TagDef {
        criteria,
        tag: id(el, "tag"),
        submarine_type: el
            .attr("submarinetype")
            .map_or(0, |v| flags(v, &TAG_SUB_TYPES)),
        team: el.attr("team").map_or(0, |v| {
            flags(
                v,
                &[
                    ("any", 0),
                    ("none", 1),
                    ("team1", 2),
                    ("team2", 4),
                    ("friendlynpc", 8),
                ],
            )
        }),
        required_module_tag: id(el, "requiredmoduletag"),
        ignore_incapacitated: bool_or(el, "ignoreincapacitatedcharacters", true),
        allow_hidden_items: bool_or(el, "allowhiddenitems", false),
        allow_non_interactable: bool_or(el, "allownonplayerinteractableitems", true),
        choose_random: bool_or(el, "chooserandom", false),
        exclude_tag: id(el, "chooserandomexcludingtag"),
        continue_if_none: bool_or(el, "continueifnotargetsfound", false),
        choose_percentage: f32_or(el, "choosepercentage", 0.0),
        residents: None,
    }
}

fn parse_spawn(el: &Element, issues: &mut Issues) -> SpawnDef {
    if el.attr("submarinetype").is_some() {
        issues.error(format!(
            "line {}: SpawnAction has submarinetype; did you mean SpawnLocation?",
            el.line
        ));
    }
    SpawnDef {
        species: id(el, "speciesname"),
        npc_set: id(el, "npcsetidentifier"),
        npc: id(el, "npcidentifier"),
        item: id(el, "itemidentifier"),
        item_tag: id(el, "itemtag"),
        target_tag: id(el, "targettag"),
        target_inventory: id(el, "targetinventory"),
        location: el
            .attr("spawnlocation")
            .unwrap_or("any")
            .trim()
            .to_lowercase(),
        spawn_point_type: el.attr("spawnpointtype").map(|v| flags(v, &SPAWN_TYPES)),
        spawn_point_tag: id(el, "spawnpointtag"),
        team: team(el, TeamId::FriendlyNpc, issues),
        allow_duplicates: bool_or(el, "allowduplicates", true),
        disable_creature_saving: bool_or(el, "disablecreaturesaving", false),
        amount: i32_or(el, "amount", 1),
        spawn_if_full: bool_or(el, "spawnifinventoryfull", true),
        offset: f32_or(el, "offset", 100.0),
        pos_offset: vec2_or(el, "posoffset", [0.0; 2]),
        module_tags: list(str_or(el, "targetmoduletags")),
        ignore_by_ai: bool_or(el, "ignorebyai", false),
        require_spawn_point_tag: bool_or(el, "requirespawnpointtag", false),
        continue_if_failed: bool_or(el, "continueiffailedtospawn", false),
        multiplayer_only: bool_or(el, "multiplayeronly", false),
        min_player_count: i32_or(el, "minplayercount", 0),
        looting_is_stealing: bool_or(el, "lootingisstealing", true),
    }
}

fn parse_conversation(
    el: &Element,
    indices: &HashMap<usize, u32>,
    issues: &mut Issues,
) -> ConversationDef {
    let mut text = TextDef::parse(el, "text");
    let mut options = Vec::new();
    let mut interrupt = None;
    for c in &el.children {
        if c.is("option") {
            options.push(ConvOption {
                text: s(c, "text"),
                end_conversation: bool_or(c, "endconversation", false),
                force_say: bool_or(c, "forcesay", false),
                force_say_text: s(c, "forcesaytext"),
                force_say_only_others: bool_or(c, "forcesayonlyshowtoothers", true),
                actions: parse_group(c, indices, issues),
            });
        } else if c.is("interrupt") {
            interrupt = Some(parse_group(c, indices, issues));
        } else if c.is("text") {
            text = TextDef::from_child(c);
        } else {
            issues.error(format!(
                "line {}: unrecognised child element <{}> in a ConversationAction (should be after the conversation, not inside it)",
                c.line, c.name
            ));
        }
    }
    ConversationDef {
        text,
        speaker_tag: id(el, "speakertag"),
        target_tag: id(el, "targettag"),
        wait_for_interaction: bool_or(el, "waitforinteraction", true),
        invoker_tag: id(el, "invokertag"),
        fade_to_black: bool_or(el, "fadetoblack", false),
        end_event_if_interrupted: bool_or(el, "endeventifinterrupted", true),
        interrupted_goto_label: el.attr("interruptedgotolabel").unwrap_or("_end").to_owned(),
        event_sprite: s(el, "eventsprite"),
        dialog_type: enum_or(el, "dialogtype", &["regular", "small", "mission"], 0),
        continue_conversation: bool_or(el, "continueconversation", false),
        continue_automatically: bool_or(el, "continueautomatically", false),
        ignore_interrupt_distance: bool_or(el, "ignoreinterruptdistance", false),
        priority: i32_or(el, "priority", 1),
        disable_close_button: bool_or(el, "disableclosebutton", false),
        only_interrupt_in_dialogue: bool_or(el, "onlyinterruptindialogue", true),
        force_say: bool_or(el, "forcesay", false),
        force_say_in_radio: bool_or(el, "forcesayinradio", false),
        force_say_text: s(el, "forcesaytext"),
        force_say_only_others: bool_or(el, "forcesayonlyshowtoothers", true),
        options,
        interrupt,
    }
}

fn parse_message_box(el: &Element) -> MessageBoxDef {
    let mut identifier = id(el, "identifier");
    if identifier.is_empty() {
        identifier = id(el, "id");
    }
    MessageBoxDef {
        op: enum_or(
            el,
            "type",
            &["create", "connectobjective", "close", "clear"],
            0,
        ),
        identifier,
        tag: s(el, "tag"),
        header: id(el, "header"),
        text: id(el, "text"),
        icon_style: s(el, "iconstyle"),
        style: enum_or(el, "style", &["tutorial", "default"], 0),
        hide_close_button: bool_or(el, "hideclosebutton", false),
        target_tag: id(el, "targettag"),
        close_on_input: s(el, "closeoninput"),
        close_on_select_tag: id(el, "closeonselecttag"),
        close_on_pick_up_tag: id(el, "closeonpickuptag"),
        close_on_equip_tag: id(el, "closeonequiptag"),
        close_on_exit_room: id(el, "closeonexitroomname"),
        close_on_in_room: id(el, "closeoninroomname"),
        objective_tag: id(el, "objectivetag"),
        objective_can_be_completed: bool_or(el, "objectivecanbecompleted", true),
        parent_objective_id: id(el, "parentobjectiveid"),
    }
}

fn parse_log(el: &Element, issues: &mut Issues) -> EventLogDef {
    let remove = bool_or(el, "remove", false);
    let text = el
        .child("text")
        .map_or_else(|| TextDef::parse(el, "text"), TextDef::from_child);
    let id_attr = s(el, "id");
    if !remove {
        if id_attr.is_empty() {
            issues.error(format!("line {}: EventLogAction has no id", el.line));
        }
        if !text.from_child && text.tag.is_empty() {
            issues.error(format!("line {}: EventLogAction has no text", el.line));
        }
    }
    EventLogDef {
        event_identifier: id(el, "eventidentifier"),
        id: id_attr,
        text,
        target_tag: id(el, "targettag"),
        send_message: bool_or(el, "sendmessage", false),
        persistent: bool_or(el, "persistent", false),
        remove,
    }
}

/// Load-time label checks (§2.5): labels without a jump to them, gotos
/// without (or with several) labels. Warnings and errors only.
pub(crate) fn validate_labels(def: &ScriptedDef, event: &str, issues: &mut Issues) {
    let mut all = Vec::new();
    for a in &def.actions {
        a.walk(1, &mut all);
    }
    let mut labels: Vec<&str> = Vec::new();
    let mut gotos: Vec<&str> = Vec::new();
    let mut interrupt_labels: Vec<&str> = Vec::new();
    for (a, _) in &all {
        match &a.kind {
            ActionKind::Label { name } => labels.push(name),
            ActionKind::GoTo { name, .. } => gotos.push(name),
            ActionKind::Conversation(c) => interrupt_labels.push(&c.interrupted_goto_label),
            _ => {}
        }
    }
    for l in &labels {
        let used = gotos
            .iter()
            .chain(&interrupt_labels)
            .any(|g| g.eq_ignore_ascii_case(l));
        if !used {
            issues.warn(format!(
                "event \"{event}\": label \"{l}\" is not used by any GoTo"
            ));
        }
    }
    for g in &gotos {
        let n = labels.iter().filter(|l| l.eq_ignore_ascii_case(g)).count();
        if n == 0 {
            issues.error(format!(
                "event \"{event}\": GoTo \"{g}\" has no matching label"
            ));
        } else if n > 1 {
            issues.error(format!(
                "event \"{event}\": GoTo \"{g}\" matches {n} labels"
            ));
        }
    }
}
