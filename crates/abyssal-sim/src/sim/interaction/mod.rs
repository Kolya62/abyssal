// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character–item interaction: the controlled character's inputs, focus
//! under the cursor, the reach and line-of-sight tests, the interaction
//! update with `TryInteract`, the selected items over time, ladders,
//! controllers, using held and selected items, timed picks.
//!
//! Rules: `docs/specs/interaction.md` (§2 inputs, §3 predicates, §4 focus,
//! §5 interaction update, §6 `TryInteract`, §7 selection, §8 ladders, §9
//! controllers, §10 use, §11 picking, §15 tick order).
//!
//! Design: every character gets an [`Interactor`] (species flags, the
//! inputs of this tick, the selection and focus state); every item with
//! interaction data an [`ItemInteract`] (built at load from the prefab's
//! `InteractionDef` with the instance's overrides). The character stage
//! runs [`before_characters`] (timed picks, then the interaction update of
//! controlled characters: focus, ladder auto-grab, decision chain) and
//! [`after_characters`] (forced deselection, the `Control` item use of
//! §10.1, must-deselect, the ladder grip handed to the animation) around
//! the body update of every character; the original interleaves those per
//! character (§15), which only differs when several characters interact
//! with each other in the same tick. Controllers update their users in the
//! item loop ([`controller::item_update`]).
//!
//! Every trigger point (`OnPicked`, `OnUse`, `OnSecondaryUse`, door
//! `OnOpen`/`OnClose`, `OnActive` of controllers, selection changes, door
//! failures, repairs) is reported as an [`InteractionEvent`] in
//! [`InteractionEvents`] (drained by [`crate::Simulation::take_interaction_events`]
//! or read by later systems of the tick); the status effects of the first
//! four are applied right there through `effects` (see [`emit`]). Sounds,
//! messages and HUDs are client hooks.

pub mod act;
pub mod controller;
pub mod data;
pub mod focus;
pub mod geometry;
pub mod ladders;
pub mod picking;
pub mod reach;
pub mod usage;

mod api;

use abyssal_content::characters::params::CharacterParams;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

pub use act::Force;
pub use api::{Holding, InteractionView, Prompt, Seat};
pub use data::{ControllerUse, ItemInteract, Ladders};

use super::characters::Character;

/// One input's state this tick (`key-bindings.md` §3.2): *hit* fires once
/// (keyboard on press, mouse buttons on release), *held* while down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyState {
    /// Down.
    pub held: bool,
    /// Hit this tick.
    pub hit: bool,
}

/// The interaction inputs of a controlled character for one tick (§2.1).
/// Movement, crouch, run and ragdoll come from the movement input
/// ([`crate::sim::characters::MovementInput`]).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct InteractionInput {
    /// `Select`.
    pub select: KeyState,
    /// `Use`.
    pub use_key: KeyState,
    /// `Aim`.
    pub aim: KeyState,
    /// `Shoot`.
    pub shoot: KeyState,
    /// `Deselect`.
    pub deselect: KeyState,
    /// `Grab`.
    pub grab: KeyState,
    /// `Health`.
    pub health: KeyState,
    /// `DropItem`.
    pub drop_item: KeyState,
    /// `Attack`.
    pub attack: KeyState,
    /// `Select` and `Deselect` share a binding (§5 "same binding").
    pub select_deselect_same: bool,
    /// `Select` is bound like `Shoot` (§2.2 step 6).
    pub select_like_shoot: bool,
    /// `Use` is bound like `Shoot` (§2.2 step 6).
    pub use_like_shoot: bool,
    /// The cursor is over a UI element (§2.2 step 3, §4.1, §6.1).
    pub cursor_over_ui: bool,
    /// The primary mouse button is down (the focus is kept, §4.1).
    pub primary_mouse_held: bool,
    /// Label mode (§2.2 step 5, §4.6): `ShowInteractionLabels` held; the
    /// focused item is then [`InteractionInput::label_focus`] instead of
    /// the item under the cursor, and no character is focused.
    pub label_mode: bool,
    /// The item whose label is under the cursor (client, label mode).
    pub label_focus: Option<crate::EntityId>,
}

/// A timed pick in progress (`inventory.md` §7.2, `doors.md` §5.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedPick {
    /// The item.
    pub item: Entity,
    /// Component index.
    pub component: usize,
    /// Seconds so far.
    pub elapsed: f32,
    /// Seconds needed.
    pub required: f32,
}

impl TimedPick {
    /// Progress 0…1 for the progress bar hook (§11.2).
    pub fn progress(&self) -> f32 {
        if self.required > 0.0 {
            (self.elapsed / self.required).min(1.0)
        } else {
            1.0
        }
    }
}

/// The camera hook of a controller's focus target (§9.5 step 3, §9.8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraHook {
    /// The view target item.
    pub target: Entity,
    /// Its position (world px; turrets: the barrel pivot).
    pub position: [f32; 2],
    /// Wanted camera offset amount (px).
    pub offset: f32,
}

/// Interaction state of a character (§1.1).
#[derive(Component, Debug, Clone, Default)]
pub struct Interactor {
    /// Species `caninteract`.
    pub can_interact_param: bool,
    /// Species `canclimb`.
    pub can_climb_param: bool,
    /// Species `caneat`.
    pub can_eat_param: bool,
    /// Species `eatingspeed` (`animation.md` §16.8).
    pub eating_speed: f32,
    /// Inputs of this tick (controlled characters).
    pub input: InteractionInput,
    /// Aim and Shoot were both held (§2.2 steps 2, 6).
    pub was_firing: bool,
    /// The selected (primary) item.
    pub selected: Option<Entity>,
    /// The selected secondary item (ladders, secondary controllers).
    pub secondary: Option<Entity>,
    /// The selected character (dragging, treating; §12). Change it through
    /// [`crate::sim::characters::drag`] so the bookkeeping stays right.
    pub selected_character: Option<Entity>,
    /// One character that holds this one (`cpr-and-dragging.md` §2.3).
    pub selected_by: Option<Entity>,
    /// The item under the cursor.
    pub focused_item: Option<Entity>,
    /// The character under the cursor.
    pub focused_character: Option<Entity>,
    /// Focus refresh timer (§4.1).
    pub focus_timer: f32,
    /// Skip the next interaction update once (§1.1).
    pub disable_interact: bool,
    /// The running timed pick.
    pub picking: Option<TimedPick>,
    /// The entity the camera follows instead of the character (§9.5).
    pub view_target: Option<Entity>,
    /// Camera hook set by a controller's secondary use this tick.
    pub camera: Option<CameraHook>,
    /// The ladder the auto-grab scan found this tick (highlight hook).
    pub ladder_candidate: Option<Entity>,
    /// The animation's ladder grip comes from the selected ladder (the
    /// debug grip of `set_character_ladder` is left alone).
    pub climbing_selected: bool,
    /// What a player on another machine points at; it takes the place of
    /// the search under the cursor (`net-character-control.md` §7).
    pub told_focus: Option<ToldFocus>,
}

/// What a player on another machine points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ToldFocus {
    /// An item.
    pub item: Option<Entity>,
    /// A character.
    pub character: Option<Entity>,
}

impl Interactor {
    /// Has selected any item (§1.1).
    pub fn has_selected_any(&self) -> bool {
        self.selected.is_some() || self.secondary.is_some()
    }

    /// `e` is the primary or the secondary item.
    pub fn is_selected(&self, e: Entity) -> bool {
        self.selected == Some(e) || self.secondary == Some(e)
    }
}

/// A red message about something that did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Text tag, or the text itself.
    pub text: String,
    /// How it looks and sounds.
    pub tone: Tone,
}

/// The looks and sound of a [`Notice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    /// Pure red, with the sound of messages.
    #[default]
    Plain,
    /// The red of the interface style.
    Styled,
    /// Pure red, with the sound of an item that cannot be picked.
    PickFail,
}

impl Notice {
    /// A pure red message.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Plain,
        }
    }
}

/// A trigger point for status effects, sounds and UI (§6–§10).
#[derive(Debug, Clone, PartialEq)]
pub enum InteractionEvent {
    /// A component's pick or select succeeded through `TryInteract`:
    /// apply its `OnPicked` effects (dt 1.0, the user; §6.1 step 3.5).
    Picked {
        /// The user.
        character: Entity,
        /// The item.
        item: Entity,
        /// Component index.
        component: usize,
    },
    /// An item went from the world into a character's inventory by hand
    /// (`inventory.md` §7.3): its picker hears `PickItem`.
    Taken {
        /// Who took it.
        character: Entity,
        /// The item.
        item: Entity,
    },
    /// The item's on-interact hook (mods, events; §6.1 step 6).
    Interacted {
        /// The user.
        character: Entity,
        /// The item.
        item: Entity,
    },
    /// A component was used: `OnUse` effects (§9.3, §10.2) or, with
    /// `secondary`, `OnSecondaryUse` (dt per the caller: 1.0 for picks,
    /// the tick for continuous use).
    Used {
        /// The user, if any.
        character: Option<Entity>,
        /// The item.
        item: Entity,
        /// Component index.
        component: usize,
        /// Secondary use.
        secondary: bool,
        /// Effect delta time.
        dt: f32,
        /// `deleteonuse`: the item should be removed (removal hook).
        delete: bool,
    },
    /// A controller with a user ran its update: `OnActive` effects with the
    /// user (§9.4 step 9).
    ControllerActive {
        /// The controller item.
        item: Entity,
        /// Component index.
        component: usize,
        /// The user.
        user: Entity,
    },
    /// The selected item changed (talent hook "on item selected", the
    /// previous item's on-deselect callback, HUD hooks; §7.1).
    Selected {
        /// The character.
        character: Entity,
        /// The new item (`None` = cleared).
        item: Option<Entity>,
        /// The previous item.
        previous: Option<Entity>,
    },
    /// The secondary item changed (no side effects in the original; for
    /// the client).
    SecondarySelected {
        /// The character.
        character: Entity,
        /// The new item.
        item: Option<Entity>,
    },
    /// A door refused an interaction (`OnFailure` sound, shake; `doors.md`
    /// §5.3).
    DoorFailed {
        /// The door item.
        item: Entity,
        /// Who tried.
        character: Option<Entity>,
    },
    /// A door was toggled by a character: `OnOpen`/`OnClose` effects and
    /// the interaction sound (`doors.md` §5.1 steps 3, 5).
    DoorToggled {
        /// The door item.
        item: Entity,
        /// The new open flag.
        open: bool,
        /// Forced with a crowbar (`OnPicked` sound).
        forced: bool,
    },
    /// The interaction happened although the user lacks a required skill
    /// (§6.1 step 8: "insufficient skills" message hook).
    InsufficientSkills {
        /// The user.
        character: Entity,
        /// Skill identifier.
        skill: String,
        /// ⌊level × multiplier⌋.
        level: i32,
    },
    /// Something did not work and the player reads why (§3.8, §6.1).
    Refused {
        /// Who tried.
        character: Entity,
        /// The item.
        item: Entity,
        /// What to tell.
        notice: Notice,
    },
    /// The character selected an item through its `Repairable` component
    /// (`Use` key with the required tools, §13): the repair system's start
    /// hook. Continuing is [`selected_repairable`] each tick.
    RepairStarted {
        /// The repairer.
        character: Entity,
        /// The item.
        item: Entity,
        /// The `Repairable` component's index.
        component: usize,
    },
    /// A component of a treatment item was applied through the health
    /// interface (`medical-treatment.md` §2.1 step 4.3: the client plays
    /// the component's success/failure and `OnUse` sounds).
    Treated {
        /// The healer.
        healer: Entity,
        /// The patient.
        patient: Entity,
        /// The item.
        item: Entity,
        /// Component index.
        component: usize,
        /// The skill roll succeeded.
        success: bool,
    },
    /// A timed pick completed (`OnPicked` of the component; `inventory.md`
    /// §7.3).
    TimedPickDone {
        /// The picker.
        character: Entity,
        /// The item.
        item: Entity,
        /// Component index.
        component: usize,
    },
}

/// Outbox of [`InteractionEvent`]s of the current tick (cleared at the
/// start of each character stage, so consumers later in the same tick see
/// them).
#[derive(Resource, Debug, Default)]
pub struct InteractionEvents {
    /// Tick the events belong to.
    pub tick: u64,
    /// Events in order.
    pub events: Vec<InteractionEvent>,
    /// Events not yet taken by [`crate::Simulation::take_interaction_events`].
    pub pending: Vec<InteractionEvent>,
}

/// Pushes an event and applies the status effects of its trigger point:
/// `OnPicked` of the component for [`InteractionEvent::Picked`] and for a
/// completed crowbar forcing, `OnUse`/`OnSecondaryUse` of the component for
/// [`InteractionEvent::Used`] (secondary use: use target = the user),
/// `OnOpen`/`OnClose` of the door item for [`InteractionEvent::DoorToggled`].
/// `OnActive` of a controller runs in its own update with its user, so
/// [`InteractionEvent::ControllerActive`] is only reported.
pub(crate) fn emit(world: &mut World, event: InteractionEvent) {
    use abyssal_content::status_effects::ActionType;
    match &event {
        InteractionEvent::Picked {
            character,
            item,
            component,
        } => apply_effects(
            world,
            *item,
            Some(*component),
            ActionType::OnPicked,
            Some(*character),
            1.0,
            false,
        ),
        InteractionEvent::TimedPickDone {
            character,
            item,
            component,
        } => {
            let door = world
                .get::<ItemInteract>(*item)
                .and_then(|i| i.components.get(*component))
                .is_some_and(|c| {
                    c.role == abyssal_content::prefabs::interaction::ComponentRole::Door
                });
            if door {
                apply_effects(
                    world,
                    *item,
                    Some(*component),
                    ActionType::OnPicked,
                    Some(*character),
                    1.0,
                    false,
                );
            }
        }
        InteractionEvent::Used {
            character,
            item,
            component,
            secondary,
            dt,
            ..
        } => {
            let action = if *secondary {
                ActionType::OnSecondaryUse
            } else {
                ActionType::OnUse
            };
            apply_effects(
                world,
                *item,
                Some(*component),
                action,
                *character,
                *dt,
                *secondary,
            );
        }
        InteractionEvent::DoorToggled { item, open, .. } => {
            let action = if *open {
                ActionType::OnOpen
            } else {
                ActionType::OnClose
            };
            apply_effects(world, *item, None, action, None, 1.0, false);
        }
        _ => {}
    }
    push_event(world, event);
}

/// Pushes an event without effects.
pub(crate) fn push_event(world: &mut World, event: InteractionEvent) {
    let tick = world.get_resource::<super::TickCount>().map_or(0, |t| t.0);
    if let Some(mut out) = world.get_resource_mut::<InteractionEvents>() {
        if out.tick != tick {
            out.tick = tick;
            out.events.clear();
        }
        out.events.push(event.clone());
        out.pending.push(event);
        // Bound the backlog when nobody drains it.
        if out.pending.len() > 4096 {
            out.pending.drain(..2048);
        }
    }
}

/// Applies status effects of an interaction trigger point: component `k`'s
/// list, or the whole item's (`None`), for `action` with `character` as
/// the user (`status-effects.md` §3.2, §4.2).
pub(crate) fn apply_effects(
    world: &mut World,
    item: Entity,
    component: Option<usize>,
    action: abyssal_content::status_effects::ActionType,
    character: Option<Entity>,
    dt: f32,
    use_target_is_user: bool,
) {
    use super::effects::{ApplyArgs, Target, apply_component_effects, apply_item_effects};
    let user = character.and_then(|c| world.get::<super::GameId>(c).map(|g| g.0));
    let args = ApplyArgs {
        character,
        user,
        use_target: if use_target_is_user {
            character.map(Target::Character)
        } else {
            None
        },
        ..ApplyArgs::new(dt)
    };
    match component {
        Some(k) => apply_component_effects(world, item, k, action, &args),
        None => apply_item_effects(world, item, action, &args),
    }
}

/// The repair hook (§13): the character's selected item and its
/// `Repairable` component, while the character still has that component's
/// required items (tools) and reaches the item. The repair system calls
/// this every tick to continue a repair started by
/// [`InteractionEvent::RepairStarted`].
pub fn selected_repairable(world: &World, character: Entity) -> Option<(Entity, usize)> {
    let item = world.get::<Interactor>(character)?.selected?;
    let ii = world.get::<ItemInteract>(item)?;
    let k = ii
        .components
        .iter()
        .position(|c| c.role == abyssal_content::prefabs::interaction::ComponentRole::Repairable)?;
    reach::has_required_items(world, character, item, k)
        .0
        .then_some((item, k))
}

/// Inserts the interaction state of a freshly spawned character.
pub(crate) fn on_spawn(world: &mut World, e: Entity, params: &CharacterParams) {
    world.entity_mut(e).insert(Interactor {
        can_interact_param: params.can_interact,
        can_climb_param: params.can_climb,
        can_eat_param: params.can_eat,
        eating_speed: params.eating_speed,
        ..Interactor::default()
    });
}

/// Builds the item data and the resources after the item loop parts and
/// inventories exist.
pub fn build(
    world: &mut World,
    records: &crate::World,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) {
    data::build(world, records, prefabs);
    world.insert_resource(InteractionEvents::default());
}

/// Character stage, before the body update (§15 steps 1): timed picks,
/// then the interaction update of every controlled character.
pub(crate) fn before_characters(world: &mut World) {
    if !world.contains_resource::<Ladders>() {
        return;
    }
    let chars = super::characters::control::order(world);
    picking::advance(world, &chars);
    for &e in &chars {
        let controlled = world.get::<Character>(e).is_some_and(|c| c.input.is_some());
        if controlled && world.get::<Interactor>(e).is_some() {
            act::sample_input(world, e);
            act::interaction_update(world, e);
        }
    }
    let spaces = reach::Spaces::capture(world);
    for &e in &chars {
        super::characters::use_item::plan_reach(world, e, &spaces);
    }
    // The control step reads `CanRunWhileDragging` (`cpr-and-dragging.md`
    // §1, `animation.md` §4.1).
    super::characters::drag::refresh_run_flags(world);
}

/// The end of the control step lets locked hands go bit by bit
/// (`cpr-and-dragging.md` §2.6); characters that cannot act do not get here.
fn unlock_hands(world: &mut World, e: Entity) {
    let Some(ch) = world.get::<Character>(e) else {
        return;
    };
    let acts = ch.enabled
        && world
            .get::<super::characters::Ragdoll>(e)
            .is_some_and(|rd| rd.hands_locked() && ch.can_move(rd));
    if acts && let Some(mut rd) = world.get_mut::<super::characters::Ragdoll>(e) {
        rd.write_lock_hands(false);
    }
}

/// Character stage, after the body update (§15 steps 3–7): forced
/// deselection, `Control` item use, must-deselect, and the ladder grip for
/// the animation.
pub(crate) fn after_characters(world: &mut World) {
    if !world.contains_resource::<Ladders>() {
        return;
    }
    let chars = super::characters::control::order(world);
    // The reach check of `Control` (`cpr-and-dragging.md` §2.5).
    super::characters::drag::reach_check(world);
    for &e in &chars {
        if world.get::<Interactor>(e).is_none() {
            continue;
        }
        act::forced_deselection(world, e);
        usage::control_use(world, e);
        act::must_deselect(world, e);
        unlock_hands(world, e);
        ladders::sync_grip(world, e);
        if let Some(mut st) = world.get_mut::<Interactor>(e) {
            // Hits are consumed by this tick.
            let i = &mut st.input;
            for k in [
                &mut i.select,
                &mut i.use_key,
                &mut i.aim,
                &mut i.shoot,
                &mut i.deselect,
                &mut i.grab,
                &mut i.health,
                &mut i.drop_item,
            ] {
                k.hit = false;
            }
        }
    }
}
