// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the inventory interface: the frame's
//! model built from the simulation and the prefabs, the backend that runs
//! the simulation's inventory operations, and the input bookkeeping.
//! Rules: `docs/specs/inventory-hud.md` (§10 for the calls).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::prefabs::inventory::PickableKind;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs, SpriteDef};
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::inventory::{InvId, Inventories, QuickAction, QuickFlags};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::inventory::{
    DropResult, FrameSpec, HudAtlas, HudCharacter, HudContainer, HudInput, HudItem, HudModel,
    HudOutput, HudTexts, HudWindow, Icon, Indicator, InvKey, InventoryBackend, InventoryHud,
    ItemId, QuickKind, QuickResult, QuickUse,
};
use abyssal_ui::{Color, InputEvent, MouseButton, Ui, UiDrawList, UiResources};

/// Game texts of the active language.
struct Texts(TextStore);

impl HudTexts for Texts {
    fn text(&self, tag: &str) -> Option<String> {
        // Pinned: the interface rebuilds its texts every frame (texts.md §3.2).
        self.0.get_pinned(tag).map(abyssal_l10n::unescape)
    }
}

/// Display name of a binding (`key-bindings.md` §6).
fn binding_name(value: &str, texts: &Texts) -> String {
    match value {
        "PrimaryMouse" => texts
            .text("Input.LeftMouse")
            .unwrap_or_else(|| value.to_owned()),
        "SecondaryMouse" => texts
            .text("Input.RightMouse")
            .unwrap_or_else(|| value.to_owned()),
        "MiddleMouse" | "MouseButton4" | "MouseButton5" | "MouseWheelUp" | "MouseWheelDown" => {
            texts
                .text(&format!("Input.{value}"))
                .unwrap_or_else(|| value.to_owned())
        }
        v if v.len() == 2 && v.starts_with('D') && v[1..].chars().all(|c| c.is_ascii_digit()) => {
            v[1..].to_owned()
        }
        v => v.to_owned(),
    }
}

/// The display name of an item prefab (`map-entity-prefabs.md` §1.6).
pub fn item_name(prefab: &ItemPrefab, texts: &dyn HudTexts) -> String {
    let ui = &prefab.inventory_ui;
    let key = ui.name_identifier.as_deref().unwrap_or(&prefab.identifier);
    let name = texts
        .text(&format!("EntityName.{key}"))
        .or_else(|| {
            ui.fallback_name_identifier
                .as_ref()
                .and_then(|f| texts.text(&format!("EntityName.{f}")))
        })
        .unwrap_or_else(|| {
            if prefab.name.is_empty() {
                prefab.identifier.clone()
            } else {
                prefab.name.clone()
            }
        });
    if ui.wrecked
        && let Some(format) = texts.text("wreckeditemformat")
    {
        return format.replace("[name]", &name);
    }
    name
}

fn description(prefab: &ItemPrefab, texts: &dyn HudTexts) -> String {
    let ui = &prefab.inventory_ui;
    let key = ui
        .description_identifier
        .as_deref()
        .unwrap_or(&prefab.identifier);
    texts
        .text(&format!("EntityDescription.{key}"))
        .unwrap_or_else(|| ui.description.clone())
}

/// The `Wearable` tooltip lines of an item prefab (`inventory-hud.md` §9.4).
fn equipment_lines(
    prefab: &ItemPrefab,
    afflictions: &abyssal_content::afflictions::AfflictionPrefabs,
    texts: &dyn HudTexts,
) -> Vec<abyssal_ui::hud::inventory::EquipmentLine> {
    let name = |id: &str| {
        afflictions
            .get(id)
            .map(|p| abyssal_ui::hud::character::window::affliction_name(p, texts))
    };
    abyssal_ui::hud::inventory::equipment::wearable_lines(&prefab.wearables, &name, texts)
}

fn bytes(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

fn quick_flags(kind: QuickKind) -> QuickFlags {
    match kind {
        QuickKind::DoubleClick => QuickFlags::DOUBLE_CLICK,
        QuickKind::EquipButton => QuickFlags::EQUIP_BUTTON,
        QuickKind::Hotkey => QuickFlags::HOTKEY,
    }
}

fn quick_use(a: QuickAction) -> QuickUse {
    match a {
        QuickAction::None => QuickUse::None,
        QuickAction::UseTreatment => QuickUse::UseTreatment,
        QuickAction::Equip => QuickUse::Equip,
        QuickAction::Unequip => QuickUse::Unequip,
        QuickAction::Drop => QuickUse::Drop,
        QuickAction::PutToContainer => QuickUse::PutToContainer,
        QuickAction::PutToCharacter => QuickUse::PutToCharacter,
        QuickAction::TakeFromCharacter => QuickUse::TakeFromCharacter,
        QuickAction::TakeFromContainer => QuickUse::TakeFromContainer,
        QuickAction::PutToEquippedItem => QuickUse::PutToEquippedItem,
        QuickAction::OpenProstheticInterface => QuickUse::OpenProstheticInterface,
    }
}

/// The prefab index of an item entity.
fn prefab_of(sim: &Simulation, id: EntityId) -> Option<usize> {
    let world = sim.world();
    let e = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    world.get::<abyssal_sim::sim::ItemRef>(e).map(|r| r.prefab)
}

fn condition_of(sim: &Simulation, id: EntityId) -> Option<abyssal_sim::sim::ItemCondition> {
    let world = sim.world();
    let e = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    world.get::<abyssal_sim::sim::ItemCondition>(e).copied()
}

fn first_container(inv: &Inventories, item: EntityId) -> Option<InvId> {
    inv.owned_by(item)
        .iter()
        .copied()
        .find(|&i| inv.get(i).and_then(|x| x.container()).is_some())
}

/// A character inventory for the interface.
fn hud_character(sim: &Simulation, store: &Inventories, owner: EntityId) -> Option<HudCharacter> {
    let id = store.character_inventory(owner)?;
    let inv = store.get(id)?;
    Some(HudCharacter {
        owner: owner.0,
        inv: InvKey(id.0),
        slot_limits: inv
            .slots
            .iter()
            .enumerate()
            .map(|(k, s)| s.first().map_or(0, |&f| sim.stack_limit(f, id, Some(k))))
            .collect(),
        slots: inv
            .slots
            .iter()
            .map(|s| s.iter().map(|e| e.0).collect())
            .collect(),
        types: sim.character_slot_types(owner),
        locked: inv.locked,
        handcuffed: false,
    })
}

/// The open health window as a drop target (`medical-treatment.md` §2.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreatTarget {
    /// Whose health the window shows.
    pub patient: EntityId,
    /// The hovered limb health.
    pub hovered: Option<usize>,
    /// The selected limb health.
    pub selected: Option<usize>,
    /// The window frame (x, y, w, h; screen px).
    pub frame: [f32; 4],
    /// The client treatment cooldown has run out (§2.1 step 3).
    pub ready: bool,
}

/// The simulation behind the interface.
struct SimBackend<'a> {
    sim: &'a mut Simulation,
    controlled: EntityId,
    names: &'a HashMap<ItemId, String>,
    prefabs: &'a MapPrefabs,
    treat: Option<TreatTarget>,
    treated: &'a mut bool,
}

impl InventoryBackend for SimBackend<'_> {
    fn can_put(&self, inv: InvKey, slot: usize, item: ItemId) -> bool {
        self.sim.can_put_in_slot(InvId(inv.0), slot, EntityId(item))
    }

    fn container_can_take(&self, container: ItemId, item: ItemId) -> bool {
        self.sim
            .container_can_take(EntityId(container), EntityId(item))
    }

    fn character_can_take(&self, character: ItemId, item: ItemId) -> bool {
        self.sim
            .character_can_take_any(EntityId(character), EntityId(item))
    }

    fn can_give_to(&self, character: ItemId, item: ItemId) -> bool {
        // Single player allows drag-and-drop give to friendly characters;
        // hand lockers only to bots and pets, which do not exist yet
        // (`inventory-hud.md` §8.5 step 3, §14 quirk 12).
        let handlocker = prefab_of(self.sim, EntityId(item))
            .and_then(|p| self.prefabs.items.get(p))
            .is_some_and(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case("handlocker")));
        character != self.controlled.0
            && !handlocker
            && self
                .sim
                .inventories()
                .is_some_and(|i| i.character_inventory(EntityId(character)).is_some())
    }

    fn slot_limit(&self, item: ItemId, inv: InvKey, slot: usize) -> i32 {
        self.sim
            .stack_limit(EntityId(item), InvId(inv.0), Some(slot))
    }

    fn quick_choice(
        &self,
        actor: ItemId,
        selector: Option<ItemId>,
        item: ItemId,
        kind: QuickKind,
        open_equipped: &[ItemId],
    ) -> QuickUse {
        let open: Vec<EntityId> = open_equipped.iter().map(|&i| EntityId(i)).collect();
        let ctx = self
            .sim
            .quick_context(EntityId(actor), selector.map(EntityId), &open, false);
        quick_use(
            self.sim
                .quick_action_choice(EntityId(item), quick_flags(kind), &ctx),
        )
    }

    fn quick_use(
        &mut self,
        actor: ItemId,
        selector: Option<ItemId>,
        items: &[ItemId],
        kind: QuickKind,
        open_equipped: &[ItemId],
    ) -> QuickResult {
        let open: Vec<EntityId> = open_equipped.iter().map(|&i| EntityId(i)).collect();
        let ctx = self
            .sim
            .quick_context(EntityId(actor), selector.map(EntityId), &open, false);
        let ids: Vec<EntityId> = items.iter().map(|&i| EntityId(i)).collect();
        let out = self.sim.quick_action(&ids, quick_flags(kind), &ctx);
        tracing::debug!("quick action {:?}: {} moved", out.action, out.moved.len());
        QuickResult {
            action: out.action.map(quick_use),
            moved: out.moved.iter().map(|e| e.0).collect(),
            receivers: out.receivers.iter().map(|e| e.0).collect(),
        }
    }

    fn drop_on_slot(&mut self, items: &[ItemId], inv: InvKey, slot: usize) -> DropResult {
        let ids: Vec<EntityId> = items.iter().map(|&i| EntityId(i)).collect();
        let out = self
            .sim
            .drop_on_slot(&ids, InvId(inv.0), slot, self.controlled);
        DropResult {
            moved: out.moved.iter().map(|e| e.0).collect(),
            redirected: out.redirected,
        }
    }

    fn put_into(&mut self, items: &[ItemId], target: ItemId) -> usize {
        let ids: Vec<EntityId> = items.iter().map(|&i| EntityId(i)).collect();
        self.sim
            .put_into_target(&ids, EntityId(target), self.controlled)
            .len()
    }

    fn drop_to_floor(&mut self, items: &[ItemId]) {
        let ids: Vec<EntityId> = items.iter().map(|&i| EntityId(i)).collect();
        // Dropped stacks are formed by the server only (INV §8.4); single
        // player forms none here.
        self.sim.drop_items(&ids, Some(self.controlled));
    }

    fn sort(&mut self, container: ItemId) {
        let names = self.names;
        self.sim.sort_container(EntityId(container), &|id| {
            names.get(&id.0).cloned().unwrap_or_default()
        });
    }

    fn merge(&mut self, container: ItemId) {
        self.sim.merge_container(EntityId(container));
    }

    fn slots_of(&self, item: ItemId) -> Vec<(InvKey, usize)> {
        let Some(inv) = self.sim.inventories() else {
            return Vec::new();
        };
        let Some(p) = inv.parent(EntityId(item)) else {
            return Vec::new();
        };
        inv.get(p)
            .map(|i| {
                i.find_all(EntityId(item))
                    .into_iter()
                    .map(|k| (InvKey(p.0), k))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn can_interact(&self, item: ItemId) -> bool {
        self.sim
            .inventories()
            .is_some_and(|i| i.parent(EntityId(item)).is_some())
    }

    fn treat(&mut self, item: ItemId, mouse: Option<[f32; 2]>) -> bool {
        use abyssal_sim::sim::medical::TreatmentRefusal as R;
        let Some(t) = self.treat else {
            return false;
        };
        if let Some(m) = mouse {
            let [x, y, w, h] = t.frame;
            if m[0] < x || m[1] < y || m[0] > x + w || m[1] > y + h {
                return false;
            }
        }
        // The client cooldown swallows the drop (§2.1 step 3).
        if !t.ready {
            return true;
        }
        let limb = if mouse.is_some() {
            t.hovered.or(t.selected)
        } else {
            t.selected
        };
        match self
            .sim
            .treat_limb_health(self.controlled, t.patient, EntityId(item), limb)
        {
            Ok(()) => {
                *self.treated = true;
                true
            }
            // Dead patients and other items are refused but handled (§2.2).
            Err(R::Dead | R::NotTreatment) => true,
            Err(R::Unknown) => false,
            Err(e) => {
                // UI warnings (`Warning.RequiresUserIntactHand`, …): hook.
                tracing::info!("treatment refused: {e:?}");
                true
            }
        }
    }
}

/// Mouse and keyboard state between frames.
#[derive(Debug, Default)]
struct InputState {
    mouse: [f32; 2],
    primary: bool,
    primary_down: bool,
    primary_clicked: bool,
    secondary: bool,
    secondary_clicked: bool,
    held: Vec<String>,
    hits: Vec<String>,
}

/// The inventory interface of the submarine view.
pub struct InventoryView {
    ui: Ui,
    hud: InventoryHud,
    texts: Texts,
    install_root: PathBuf,
    resolver: CaseInsensitiveResolver,
    atlas: HudAtlas,
    sizes: HashMap<Arc<Path>, Option<[f32; 2]>>,
    inventory_keys: Vec<String>,
    take_one: String,
    take_half: String,
    contextual: String,
    hotkey_names: Vec<String>,
    take_names: [String; 2],
    command_name: String,
    input: InputState,
    model: HudModel,
    hud_scale: f32,
    inventory_scale: f32,
    /// Containers drawn inside machine interfaces and the interfaces'
    /// frames (`machine-interfaces.md` §2.6, §5.2).
    machine_embedded: Vec<(InvKey, abyssal_ui::Rect)>,
    machine_frames: Vec<abyssal_ui::Rect>,
    /// Container tag prefabs (`inventory-hud.md` §4.5).
    container_tags: Vec<abyssal_content::container_tags::ContainerTag>,
    /// A health window is open (`character-hud.md` §7.1: Right layout).
    health_window_open: bool,
    /// The open health window as a treatment drop target.
    treat_target: Option<TreatTarget>,
    /// A treatment was applied since [`InventoryView::take_treated`].
    treated: bool,
    /// H and L of `turret-hud.md` §2.1: the own inventory is hidden /
    /// gets no input.
    hud_hidden: bool,
    hud_locked: bool,
    /// The operated turret's HUD (`turret-hud.md`).
    turret: Option<abyssal_ui::hud::inventory::turret::TurretHud>,
    /// Affliction prefabs: labels of the equipment lines
    /// (`inventory-hud.md` §9.4.2 step 5).
    afflictions: Arc<abyssal_content::afflictions::AfflictionPrefabs>,
}

impl InventoryView {
    /// Builds the interface with the install's styles, fonts and texts.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let own = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        let texts = Texts(TextStore::build(&content.text_files, &language));
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::new(content.styles.clone()),
            fonts: Arc::new(content.fonts.clone()),
            install_root: Arc::from(content.install_root.as_path()),
            language,
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let ui = Ui::new(resources, size)?;
        let resolver = CaseInsensitiveResolver::new();
        let atlas = HudAtlas {
            inventory: resolver
                .resolve(&content.install_root.join("Content/UI/InventoryUIAtlas.png"))
                .map(|r| Arc::from(r.path.as_path())),
        };
        if atlas.inventory.is_none() {
            tracing::warn!("Content/UI/InventoryUIAtlas.png not found: no inventory slots drawn");
        }
        let controls = &settings.controls;
        let inventory_keys: Vec<String> = (0..10)
            .map(|k| {
                controls
                    .inventory
                    .get(k)
                    .cloned()
                    .unwrap_or_else(|| abyssal_config::keys::INVENTORY_DEFAULTS[k].to_owned())
            })
            .collect();
        let hotkey_names = inventory_keys
            .iter()
            .map(|k| binding_name(k, &texts))
            .collect();
        let take_one = controls.binding("TakeOneFromInventorySlot");
        let take_half = controls.binding("TakeHalfFromInventorySlot");
        let contextual = controls.binding("ContextualCommand");
        let take_names = [
            binding_name(&take_one, &texts),
            binding_name(&take_half, &texts),
        ];
        let command_name = binding_name(&controls.binding("Command"), &texts);
        Ok(Self {
            ui,
            hud: InventoryHud::new(size.0, size.1, g.hud_scale, g.inventory_scale),
            texts,
            install_root: content.install_root.clone(),
            resolver,
            atlas,
            sizes: HashMap::new(),
            inventory_keys,
            take_one,
            take_half,
            contextual,
            hotkey_names,
            take_names,
            command_name,
            input: InputState::default(),
            model: HudModel::default(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            machine_embedded: Vec::new(),
            machine_frames: Vec::new(),
            container_tags: content.container_tags.clone(),
            health_window_open: false,
            treat_target: None,
            treated: false,
            hud_hidden: false,
            hud_locked: false,
            turret: None,
            afflictions: Arc::clone(&content.characters.afflictions),
        })
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        let i = &mut self.input;
        match ev {
            InputEvent::PointerMoved(p) => i.mouse = *p,
            InputEvent::Resized(w, h) if *w > 0 && *h > 0 => {
                self.ui.resize((*w, *h));
                self.hud
                    .resize(*w, *h, self.hud_scale, self.inventory_scale);
            }
            InputEvent::Button { button, pressed } => match button {
                MouseButton::Left => {
                    if *pressed {
                        i.primary_down = true;
                    } else if i.primary {
                        i.primary_clicked = true;
                    }
                    i.primary = *pressed;
                }
                MouseButton::Right => {
                    if !*pressed && i.secondary {
                        i.secondary_clicked = true;
                    }
                    i.secondary = *pressed;
                }
                _ => {}
            },
            InputEvent::Key {
                pressed,
                repeat,
                code: Some(code),
                ..
            } => {
                i.held.retain(|k| k != code);
                if *pressed {
                    i.held.push(code.clone());
                    if !*repeat {
                        i.hits.push(code.clone());
                    }
                }
            }
            InputEvent::Focused(false) => {
                i.primary = false;
                i.secondary = false;
                i.held.clear();
            }
            _ => {}
        }
    }

    /// HUD hiding by a selected controller (`turret-hud.md` §2.2): `hidden`
    /// (H) does not draw the own inventory, `locked` (L) turns its input
    /// off (no hotkeys, clicks or drags; the update does not run).
    pub fn set_hud_hiding(&mut self, hidden: bool, locked: bool) {
        self.hud_hidden = hidden;
        self.hud_locked = locked;
    }

    /// Tells the interface whether a health window is open (the own
    /// inventory takes the Right layout, `inventory-hud.md` §2.3).
    pub fn set_health_window_open(&mut self, open: bool) {
        self.health_window_open = open;
    }

    /// An inventory slot is selected (hovered, `inventory-hud.md` §1.2).
    pub fn slot_selected(&self) -> bool {
        self.hud.selected_slot().is_some()
    }

    /// The inventory's top (`character-hud.md` §2.1).
    pub fn inventory_top(&self) -> i32 {
        self.hud.areas().inventory_top
    }

    /// The cursor the inventory asks for (`inventory-hud.md` §8.10).
    pub fn cursor_kind(&self) -> Option<abyssal_ui::CursorKind> {
        self.hud.cursor_kind()
    }

    /// The items being dragged.
    pub fn dragging(&self) -> bool {
        !self.hud.dragged().is_empty()
    }

    /// Drops every drag without moving anything (`pause-menu.md` §3.1).
    pub fn cancel_drag(&mut self) {
        self.hud.cancel_drag();
    }

    /// Is a container window open?
    pub fn window_open(&self) -> bool {
        self.hud.window_frame().is_some()
    }

    /// Runs one frame: builds the model, updates the interface and runs
    /// the simulation calls it asks for.
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        dt: f32,
    ) -> HudOutput {
        let held = |name: &str| {
            !name.eq_ignore_ascii_case("None")
                && self.input.held.iter().any(|k| k.eq_ignore_ascii_case(name))
        };
        let mut hotkeys = [false; 10];
        for (k, key) in self.inventory_keys.iter().enumerate() {
            hotkeys[k] = self.input.hits.iter().any(|h| h.eq_ignore_ascii_case(key));
        }
        let input = HudInput {
            mouse: self.input.mouse,
            primary_held: self.input.primary,
            primary_down: self.input.primary_down,
            primary_clicked: self.input.primary_clicked,
            secondary_held: self.input.secondary,
            secondary_clicked: self.input.secondary_clicked,
            take_half: held(&self.take_half),
            take_one: held(&self.take_one),
            contextual: held(&self.contextual),
            hotkeys,
            dt,
        };
        self.input.primary_down = false;
        self.input.primary_clicked = false;
        self.input.secondary_clicked = false;
        self.input.hits.clear();
        self.model = self.build_model(sim, controlled, prefabs);
        self.model.own_hidden = self.hud_hidden;
        if self.hud_locked {
            return HudOutput::default();
        }
        let Some(controlled) = controlled.filter(|_| self.model.own.is_some()) else {
            return HudOutput::default();
        };
        let names: HashMap<ItemId, String> = self
            .model
            .items
            .iter()
            .map(|(k, v)| (*k, v.name.clone()))
            .collect();
        let mut treated = false;
        let mut backend = SimBackend {
            sim,
            controlled,
            names: &names,
            prefabs,
            treat: self.treat_target,
            treated: &mut treated,
        };
        let out = self.hud.update(&input, &self.model, &mut backend);
        self.treated |= treated;
        out
    }

    /// The open health window as a treatment drop target for the next
    /// update (`medical-treatment.md` §2.2).
    pub fn set_treat_target(&mut self, target: Option<TreatTarget>) {
        self.treat_target = target;
    }

    /// A treatment was applied through the inventory since the last call
    /// (the client starts its cooldown).
    pub fn take_treated(&mut self) -> bool {
        std::mem::take(&mut self.treated)
    }

    /// The containers machine interfaces draw inside their frames and the
    /// frames of those interfaces, for the next update.
    pub fn set_machine_context(
        &mut self,
        embedded: Vec<(InvKey, abyssal_ui::Rect)>,
        frames: Vec<abyssal_ui::Rect>,
    ) {
        self.machine_embedded = embedded;
        self.machine_frames = frames;
    }

    /// Draw order step 1 (`inventory-hud.md` §7): character inventories.
    pub fn draw_characters(&mut self, list: &mut UiDrawList) {
        self.hud
            .draw_characters(&mut self.ui, &self.model, &self.texts, list);
    }

    /// Draw order step 2: container windows and machine containers.
    pub fn draw_windows(&mut self, list: &mut UiDrawList) {
        self.hud
            .draw_windows(&mut self.ui, &self.model, &self.texts, list);
    }

    /// Draw order step 3: the front layer.
    pub fn draw_front_layer(&mut self, list: &mut UiDrawList) {
        self.hud
            .draw_front_layer(&mut self.ui, &self.model, &self.texts, list);
    }

    /// The slot rectangles of a machine container.
    pub fn embedded_slots(&self, inv: InvKey) -> Vec<abyssal_ui::Rect> {
        self.hud.embedded_slots(inv)
    }

    /// The inventory interface state (slot highlights).
    pub fn hud_mut(&mut self) -> &mut InventoryHud {
        &mut self.hud
    }

    /// Sets the operated turret's HUD for the next frames
    /// (`turret-hud.md` §4): its ammunition entries become HUD items.
    pub fn set_turret(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        data: Option<&super::turrets::TurretHudData>,
    ) {
        let Some(d) = data else {
            self.turret = None;
            return;
        };
        let mut items = HashMap::new();
        if let Some(store) = sim.inventories() {
            for id in d.entries.iter().flatten() {
                if let Some(x) = self.hud_item(sim, store, prefabs, *id) {
                    items.insert(id.0, x);
                }
            }
        }
        self.turret = Some(abyssal_ui::hud::inventory::turret::TurretHud {
            tint: d.tint,
            show_charge: d.show_charge,
            show_projectile: d.show_projectile,
            battery: d.battery,
            entries: d.entries.iter().map(|e| e.map(|i| i.0)).collect(),
            items,
            flags: d.flashes.flags,
            flash_time: d.flashes.timer,
            bar_scale: d.bar_scale,
            no_signal: d.no_signal,
        });
    }

    /// Draws the operated turret's HUD (item HUD pass, before the
    /// crosshair, `turret-hud.md` §3).
    pub fn draw_turret(&mut self, list: &mut UiDrawList) {
        if let Some(t) = &self.turret {
            self.hud.draw_turret(
                &mut self.ui,
                list,
                t,
                self.atlas.inventory.as_ref(),
                &self.texts,
            );
        }
    }

    /// The item HUD area (clamp area of interface frames).
    pub fn item_hud_area(&self) -> abyssal_ui::Rect {
        self.hud.areas().item_hud
    }

    // ---- the model ----

    fn icon(&mut self, sprite: &SpriteDef) -> Option<Icon> {
        let texture = sprite.texture.clone()?;
        let [x, y, mut w, mut h] = sprite.source;
        if w <= 0.0 || h <= 0.0 {
            let size = *self.sizes.entry(Arc::clone(&texture)).or_insert_with(|| {
                image::image_dimensions(texture.as_ref())
                    .ok()
                    .map(|(w, h)| [w as f32, h as f32])
            });
            let [tw, th] = size?;
            if w <= 0.0 {
                w = tw;
            }
            if h <= 0.0 {
                h = th;
            }
        }
        Some(Icon {
            texture,
            source: [x, y, w, h],
            origin: sprite.origin,
        })
    }

    fn resolve_icon_texture(&self, sprite: &SpriteDef) -> SpriteDef {
        if sprite.texture.is_some() {
            return sprite.clone();
        }
        let mut s = sprite.clone();
        s.texture = self
            .resolver
            .resolve(&self.install_root.join(&sprite.texture_raw))
            .map(|r| Arc::from(r.path.as_path()));
        s
    }

    #[allow(clippy::too_many_lines)]
    fn build_model(
        &mut self,
        sim: &Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
    ) -> HudModel {
        let mut model = HudModel {
            health_window_open: self.health_window_open,
            hotkey_names: self.hotkey_names.clone(),
            take_keys: self.take_names.clone(),
            command_key: self.command_name.clone(),
            atlas: self.atlas.clone(),
            ..HudModel::default()
        };
        let Some(controlled) = controlled else {
            return model;
        };
        let Some(store) = sim.inventories() else {
            return model;
        };
        let view = sim.interaction(controlled);
        model.own = hud_character(sim, store, controlled);
        if model.own.is_none() {
            return model;
        }
        model.grabbed = view
            .as_ref()
            .and_then(|v| v.selected_character)
            .filter(|&c| c != controlled)
            .and_then(|c| hud_character(sim, store, c));
        // Items to describe: the shown inventories and everything inside.
        let mut todo: Vec<(EntityId, usize)> = Vec::new();
        for c in [&model.own, &model.grabbed].into_iter().flatten() {
            for s in &c.slots {
                todo.extend(s.iter().map(|&i| (EntityId(i), 0)));
            }
        }
        let own_inv = store.character_inventory(controlled);
        let selected = view.as_ref().and_then(|v| v.selected);
        model.has_selected_item = selected.is_some();
        // Containers drawn inside the selected machine's interfaces.
        let mut embedded_owner = false;
        for (key, area) in self.machine_embedded.clone() {
            let cid = InvId(key.0);
            let Some(owner) = store.get(cid).and_then(|i| i.owner_item()) else {
                continue;
            };
            let Some(p) = prefab_of(sim, owner).and_then(|p| prefabs.items.get(p)) else {
                continue;
            };
            let Some(container) = self.hud_container(sim, store, owner, cid, p) else {
                continue;
            };
            for slot in &container.slots {
                todo.extend(slot.iter().map(|&i| (EntityId(i), 1)));
            }
            embedded_owner |= Some(owner) == selected;
            model
                .embedded
                .push(abyssal_ui::hud::inventory::HudEmbedded {
                    item: owner.0,
                    container,
                    area,
                });
        }
        model.other_frames = self.machine_frames.clone();
        if let Some(sel) = selected
            && !embedded_owner
            && store.owning_character_inventory(sel) != own_inv
            && store.parent(sel).is_none_or(|p| Some(p) != own_inv)
            && let Some(p) = prefab_of(sim, sel).and_then(|p| prefabs.items.get(p))
            && let Some(def) = p.inventory.containers.first()
            && def.draw_inventory
            && first_container(store, sel).is_some()
        {
            let label = match &def.ui.ui_label {
                None => item_name(p, &self.texts),
                Some(v) if v.is_empty() => String::new(),
                Some(v) => self
                    .texts
                    .text(&format!("UILabel.{v}"))
                    .or_else(|| self.texts.text(v))
                    .unwrap_or_else(|| v.clone()),
            };
            // The container type line (§4.5): windows with a frame,
            // `showcontainertype` and a label; instance and prefab tags.
            let container_type =
                (def.ui.gui_frame.is_some() && def.ui.show_container_type && !label.is_empty())
                    .then(|| {
                        let mut tags: Vec<String> = sim
                            .world()
                            .get_resource::<abyssal_sim::sim::inventory::Placements>()
                            .and_then(|pl| pl.0.get(&sel))
                            .map(|pl| pl.tags.clone())
                            .unwrap_or_default();
                        for t in &p.tags {
                            if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                                tags.push(t.clone());
                            }
                        }
                        let texts = &self.texts;
                        abyssal_content::container_tags::container_type_line(
                            &tags,
                            &self.container_tags,
                            &|k| texts.text(k),
                        )
                    })
                    .flatten();
            model.window = Some(HudWindow {
                item: sel.0,
                frame: def.ui.gui_frame.as_ref().map(FrameSpec::parse),
                label,
                container_type,
                sort_button: def.ui.show_sort_button,
                merge_button: def.ui.show_merge_button,
            });
            todo.push((sel, 0));
        }
        let mut seen = std::collections::HashSet::new();
        while let Some((id, depth)) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(item) = self.hud_item(sim, store, prefabs, id) else {
                continue;
            };
            if let Some(c) = &item.container
                && depth < 6
            {
                for s in &c.slots {
                    todo.extend(s.iter().map(|&i| (EntityId(i), depth + 1)));
                }
            }
            model.items.insert(id.0, item);
        }
        // World focus for drops and the drag label (§8.4): while dragging,
        // only containers that can take the first dragged item.
        let dragged = self.hud.dragged().first().copied();
        model.focused_item = view
            .as_ref()
            .and_then(|v| v.focused_item)
            .filter(|&f| dragged.is_none_or(|d| sim.container_can_take(f, EntityId(d))))
            .and_then(|f| {
                let p = prefab_of(sim, f).and_then(|p| prefabs.items.get(p))?;
                Some((f.0, item_name(p, &self.texts)))
            });
        model.focused_character = view
            .as_ref()
            .and_then(|v| v.focused_character)
            .map(|c| (c.0, String::new()));
        model
    }

    /// The interface view of one of an item's containers.
    fn hud_container(
        &mut self,
        sim: &Simulation,
        store: &Inventories,
        id: EntityId,
        cid: InvId,
        prefab: &ItemPrefab,
    ) -> Option<HudContainer> {
        let ui = &prefab.inventory_ui;
        let inv = store.get(cid)?;
        let c = inv.container()?;
        let index = c.index;
        let def = &c.def;
        let capacity = inv.slots.len();
        let style = def
            .ui
            .indicator_style
            .clone()
            .unwrap_or_else(|| "Default".to_owned());
        let icons = ui.slot_icons.get(index).cloned().unwrap_or_default();
        let slot_icons = (0..capacity)
            .map(|k| {
                icons
                    .iter()
                    .rev()
                    .find(|s| s.covers(k))
                    .and_then(|s| self.icon(&self.resolve_icon_texture(&s.sprite)))
            })
            .collect();
        Some(HudContainer {
            inv: InvKey(cid.0),
            slot_limits: inv
                .slots
                .iter()
                .enumerate()
                .map(|(k, s)| s.first().map_or(0, |&f| sim.stack_limit(f, cid, Some(k))))
                .collect(),
            slots: inv
                .slots
                .iter()
                .map(|s| s.iter().map(|e| e.0).collect())
                .collect(),
            slots_per_row: usize::try_from(def.ui.slots_per_row).unwrap_or(5).max(1),
            draw_inventory: def.draw_inventory,
            allow_drag_and_drop: def.allow_drag_and_drop,
            locked: inv.locked,
            keep_open_when_equipped: def.ui.keep_open_when_equipped,
            movable_frame: def.ui.movable_frame,
            indicator: (def.ui.show_indicator && capacity > 0).then(|| Indicator {
                value: sim.indicator_value(id).unwrap_or(0.0),
                custom_style: !style.eq_ignore_ascii_case("default"),
                style,
            }),
            condition_in_indicator: def.ui.show_condition_in_indicator,
            slot_icons,
            non_interactable: false,
        })
    }

    fn hud_item(
        &mut self,
        sim: &Simulation,
        store: &Inventories,
        prefabs: &MapPrefabs,
        id: EntityId,
    ) -> Option<HudItem> {
        let prefab = prefabs.items.get(prefab_of(sim, id)?)?;
        let condition = condition_of(sim, id);
        let ui = &prefab.inventory_ui;
        let (icon, color) = match &ui.icon {
            Some(icon) => {
                let s = self.resolve_icon_texture(icon);
                (self.icon(&s), bytes(ui.icon_color))
            }
            None => match &prefab.sprite {
                Some(sprite) => (self.icon(sprite), bytes(prefab.sprite_color)),
                None => (None, Color::WHITE),
            },
        };
        let inv_def = &prefab.inventory;
        let container = first_container(store, id)
            .and_then(|cid| self.hud_container(sim, store, id, cid, prefab));
        // The contained item's colour for `usecontainedinventoryiconcolor`.
        let color = if ui.use_contained_icon_color
            && let Some(first) = container
                .as_ref()
                .and_then(|c| c.slots.iter().flatten().next().copied())
            && let Some(p) = prefab_of(sim, EntityId(first)).and_then(|p| prefabs.items.get(p))
        {
            bytes(p.inventory_ui.container_color)
        } else {
            color
        };
        let mut counts: Vec<(String, usize)> = Vec::new();
        if ui.show_contents_in_tooltip
            && let Some(c) = &container
        {
            for &x in c.slots.iter().flatten() {
                let name = prefab_of(sim, EntityId(x))
                    .and_then(|p| prefabs.items.get(p))
                    .map(|p| item_name(p, &self.texts))
                    .unwrap_or_default();
                match counts.iter_mut().find(|(n, _)| *n == name) {
                    Some(e) => e.1 += 1,
                    None => counts.push((name, 1)),
                }
            }
        }
        let equipment = equipment_lines(prefab, &self.afflictions, &self.texts);
        Some(HudItem {
            id: id.0,
            identifier: prefab.identifier.clone(),
            name: item_name(prefab, &self.texts),
            icon,
            color,
            condition: condition.map_or(100.0, |c| c.value),
            max_condition: condition.map_or(100.0, |c| c.max),
            hide_condition_bar: ui.hide_condition_bar,
            hide_condition_in_tooltip: ui.hide_condition_in_tooltip,
            prefab_max_stack: inv_def.max_stack_size,
            allowed_slots: inv_def.allowed_slots(),
            interactable: true,
            stuck_in_hand: sim.stuck_in_hand(id),
            cannot_be_unheld: inv_def
                .pickables
                .iter()
                .any(|p| p.kind == PickableKind::Holdable && !p.can_be_unheld),
            medical: prefab
                .tags
                .iter()
                .any(|t| t.eq_ignore_ascii_case("medical")),
            quality: 0,
            has_quality: prefab
                .components
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case("quality")),
            illegitimate: false,
            container,
            description: description(prefab, &self.texts),
            equipment,
            contents: counts,
            package: None,
        })
    }
}

/// Debug: gives the controlled human the equipment of the screenshot
/// scenario of `inventory-hud.md` §15.2 A (headset, jumpsuit, toolbelt,
/// wrench, 12 revolver rounds).
pub fn give_test_kit(sim: &mut Simulation, id: EntityId) {
    for (identifier, equip, count) in [
        ("headset", true, 1),
        ("orangejumpsuit1", true, 1),
        ("toolbelt", true, 1),
        ("wrench", false, 1),
        // Rewiring (`wiring.md` §4): equipped so panels open.
        ("screwdriver", true, 1),
        ("revolverround", false, 12),
    ] {
        for _ in 0..count {
            match sim.spawn_item_in_inventory(id, identifier) {
                Some(item) => {
                    if equip && !sim.equip_item(id, item) {
                        tracing::warn!("{identifier} could not be equipped");
                    }
                }
                None => tracing::warn!("no room or no prefab for {identifier}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Keys(HashMap<&'static str, &'static str>);
    impl HudTexts for Keys {
        fn text(&self, tag: &str) -> Option<String> {
            self.0.get(tag).map(|s| (*s).to_owned())
        }
    }

    /// A name key defined twice (vanilla Russian does this for the diving
    /// suit locker): the name drawn every frame keeps one variant.
    #[test]
    fn item_name_keeps_one_variant() {
        let file = abyssal_l10n::TextFile::from_element(
            &abyssal_xml::Document::parse(
                r#"<infotexts language="Russian"><EntityName.t>a</EntityName.t><entityname.t>b</entityname.t></infotexts>"#,
            )
            .unwrap()
            .root,
        );
        let texts = Texts(TextStore::build([&file], "Russian"));
        let prefab = crate::view::items::tests::empty_prefab();
        let first = item_name(&prefab, &texts);
        assert!(first == "a" || first == "b");
        assert!((0..64).all(|_| item_name(&prefab, &texts) == first));
    }

    #[test]
    fn binding_display_names() {
        let texts = Texts(TextStore::default());
        assert_eq!(binding_name("D1", &texts), "1");
        assert_eq!(binding_name("D0", &texts), "0");
        assert_eq!(binding_name("LeftShift", &texts), "LeftShift");
    }

    #[test]
    fn quick_flag_mapping() {
        assert_eq!(
            quick_flags(QuickKind::EquipButton),
            QuickFlags::EQUIP_BUTTON
        );
        assert_eq!(quick_use(QuickAction::Drop), QuickUse::Drop);
        assert_eq!(
            quick_use(QuickAction::PutToEquippedItem).tag(),
            "PutToEquippedItem"
        );
        let _ = Keys(HashMap::new());
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    use abyssal_platform::GameInstall;
    use abyssal_ui::{StyleRegistry, StyleSource};

    /// Loads every style, font, fixed sprite and item icon the inventory
    /// interface draws (`inventory-hud.md` §13.2) and checks that each
    /// texture exists and each source rectangle lies inside its image.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn every_inventory_sprite_and_style_loads() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let resolver = CaseInsensitiveResolver::new();
        let root = install.root.clone();
        let resolve = |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
        let style_path = resolve("Content/UI/style.xml").expect("style.xml");
        let bytes = std::fs::read(&style_path).expect("read style.xml");
        let doc = abyssal_xml::Document::parse_bytes(&bytes).expect("parse style.xml");
        let styles = StyleRegistry::build(&[StyleSource {
            root: &doc.root,
            priority: 0,
            resolve: &resolve,
        }]);
        let fonts = abyssal_font::collect_fonts(&[abyssal_font::StyleFile {
            root: &doc.root,
            priority: 0,
            resolve: &resolve,
        }]);
        let problems: std::cell::RefCell<Vec<String>> = std::cell::RefCell::new(Vec::new());
        let quirks: std::cell::RefCell<Vec<String>> = std::cell::RefCell::new(Vec::new());
        let sizes: std::cell::RefCell<HashMap<PathBuf, [i32; 2]>> =
            std::cell::RefCell::new(HashMap::new());
        let check = |what: &str, path: Option<&Path>, src: Option<[i32; 4]>| {
            let Some(path) = path else {
                problems.borrow_mut().push(format!("{what}: no texture"));
                return;
            };
            let size = *sizes
                .borrow_mut()
                .entry(path.to_path_buf())
                .or_insert_with(|| {
                    image::image_dimensions(path)
                        .map(|(w, h)| [w as i32, h as i32])
                        .unwrap_or([0, 0])
                });
            if size == [0, 0] {
                problems
                    .borrow_mut()
                    .push(format!("{what}: unreadable {}", path.display()));
                return;
            }
            if let Some([x, y, w, h]) = src
                && (x < 0 || y < 0 || x + w > size[0] || y + h > size[1])
            {
                // Vanilla data has a few such icons (rum, party banner,
                // scribbles): reported, drawn as the original's sampler does.
                let message = format!("{what}: source {x},{y},{w},{h} outside {size:?}");
                if what.starts_with("item ") {
                    quirks.borrow_mut().push(message);
                } else {
                    problems.borrow_mut().push(message);
                }
            }
        };
        // Sprite slots and component styles (§13.2).
        let glow = styles.sprite("UIGlow").expect("UIGlow");
        check("UIGlow", glow.sprite.texture.as_deref(), glow.sprite.source);
        let mut names: Vec<String> = [
            "InnerGlowSmall",
            "OuterGlow",
            "LockIcon",
            "GUIDragIndicator",
            "GUIDragIndicatorHorizontal",
            "ItemUI",
            "GUIToolTip",
            "SortItemsButton",
            "MergeStacksButton",
            "EditContainerTagsButton",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        for s in [
            "Default",
            "Spear",
            "Syringe",
            "Battery",
            "Bullet",
            "Tank",
            "Explosive",
        ] {
            names.push(format!("ContainedStateIndicator.{s}"));
        }
        for s in [
            "Headset",
            "InnerClothes",
            "Card",
            "Head",
            "OuterClothes",
            "Bag",
            "LeftHand",
            "RightHand",
        ] {
            names.push(format!("InventorySlot.{s}"));
        }
        for name in &names {
            let Some(style) = styles.style(name) else {
                problems.borrow_mut().push(format!("style {name} missing"));
                continue;
            };
            let mut any = false;
            for state in [abyssal_ui::State::None, abyssal_ui::State::Hover] {
                for sprite in style.sprites_for(state) {
                    any = true;
                    check(name, sprite.sprite.texture.as_deref(), sprite.sprite.source);
                }
            }
            if !any {
                problems
                    .borrow_mut()
                    .push(format!("style {name} has no sprite"));
            }
            if name.starts_with("ContainedStateIndicator.")
                && style.sprites_for(abyssal_ui::State::Hover).next().is_none()
            {
                problems
                    .borrow_mut()
                    .push(format!("{name}: no hover (empty) sprite"));
            }
        }
        for font in ["Font", "SmallFont", "SubHeadingFont", "HotkeyFont"] {
            if !fonts.contains_key(font) {
                problems.borrow_mut().push(format!("font {font} missing"));
            }
        }
        // The fixed sprites of the inventory atlas.
        let atlas = resolve("Content/UI/InventoryUIAtlas.png");
        for (what, src) in [
            ("slot", [10, 6, 119, 120]),
            ("hotkey", [258, 7, 120, 120]),
            ("equip indicators", [550, 137, 87, 116]),
        ] {
            check(what, atlas.as_deref(), Some(src));
        }
        // Every item prefab's inventory icon (or sprite), slot icons and
        // indicator style.
        let discovery = abyssal_content::discover(&install, None, &[]);
        let mut shipped: Vec<_> = discovery
            .packages
            .iter()
            .filter(|p| {
                matches!(
                    p.origin,
                    abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
                )
            })
            .cloned()
            .collect();
        shipped.sort_by_key(|p| !p.is_core);
        let reports = abyssal_content::load_package_files(
            &shipped,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let prefabs = abyssal_content::prefabs::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        );
        let mut icons = 0;
        let mut indicator_styles = std::collections::BTreeSet::new();
        for p in &prefabs.items {
            let ui = &p.inventory_ui;
            let sprite = ui.icon.as_ref().or(p.sprite.as_ref());
            if let Some(s) = sprite {
                let path = s
                    .texture
                    .as_deref()
                    .map(Path::to_path_buf)
                    .or_else(|| resolve(&s.texture_raw));
                let [x, y, w, h] = s.source.map(|v| v as i32);
                // Only items that can be in an inventory need their icon's
                // source inside the texture (some vanilla wall props have
                // world sprites a few texels outside theirs).
                let src = (w > 0 && h > 0 && p.inventory.is_pickable()).then_some([x, y, w, h]);
                check(&format!("item {} icon", p.identifier), path.as_deref(), src);
                icons += 1;
            }
            for (k, list) in ui.slot_icons.iter().enumerate() {
                for icon in list {
                    let path = icon
                        .sprite
                        .texture
                        .as_deref()
                        .map(Path::to_path_buf)
                        .or_else(|| resolve(&icon.sprite.texture_raw));
                    let [x, y, w, h] = icon.sprite.source.map(|v| v as i32);
                    check(
                        &format!("item {} slot icon {k}", p.identifier),
                        path.as_deref(),
                        (w > 0 && h > 0).then_some([x, y, w, h]),
                    );
                }
            }
            for c in &p.inventory.containers {
                if let Some(style) = &c.ui.indicator_style {
                    indicator_styles.insert(style.to_ascii_lowercase());
                    if styles
                        .style(&format!("ContainedStateIndicator.{style}"))
                        .is_none()
                    {
                        problems
                            .borrow_mut()
                            .push(format!("{}: indicator style {style}", p.identifier));
                    }
                }
                if let Some(frame) = &c.ui.gui_frame {
                    let spec = FrameSpec::parse(frame);
                    if styles.style(&spec.style).is_none() {
                        problems
                            .borrow_mut()
                            .push(format!("{}: frame style {}", p.identifier, spec.style));
                    }
                }
            }
        }
        println!(
            "{} item prefabs, {icons} icons, indicator styles {indicator_styles:?}",
            prefabs.items.len()
        );
        assert!(icons > 1000, "{icons} item icons");
        println!("data quirks: {:#?}", quirks.borrow());
        let problems = problems.into_inner();
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
