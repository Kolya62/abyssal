// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the machine interfaces: which interfaces
//! the controlled character's selected item shows (`interaction.md`
//! §14.2), their models built from the simulation and the prefabs, the
//! actions applied to the simulation, and the item sounds they trigger.
//! Rules: `docs/specs/machine-interfaces.md`, `docs/specs/fabricators.md`
//! §8–§9.

use abyssal_core::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::prefabs::editable::PropertyValue;
use abyssal_content::prefabs::gardening::SEAWATER;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_content::round_sound::RoundSound;
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::Destination;
use abyssal_sim::sim::fabricators::FabState as SimFabState;
use abyssal_sim::sim::gardening::{Plant, SeedChoice, Work};
use abyssal_sim::sim::genetics::Mixing;
use abyssal_sim::sim::inventory::InvId;
use abyssal_sim::sim::power::{PoweredKind, Role};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::inventory::{HudTexts, Icon, InvKey, ItemId};
use abyssal_ui::hud::machines::{
    BatteryModel, Blueprint, CustomElement, CustomElementKind, CustomModel, DeconstructorModel,
    DeviceSound, EngineModel, FabState, FabricatorModel, FinderEntry, FrameTexts, GuiFrameDef,
    GunPanelModel, HudProps, LaunchModel, LevelEnd, MachineAction, MachineHud, MachineInput,
    MachineKeys, MachineModel, MachineOutput, MonitorDevice, MonitorDoor, MonitorGap, MonitorHull,
    MonitorModel, PanelKind, PanelModel, PlanterModel, PlanterPlant, PlanterSalt, PlanterSupply,
    PreviewEntry, PumpModel, ReactorAction, ReactorModel, ReactorSprites, RecipeState, RecipeView,
    RequirementView, SingularityModel, SonarAction, SonarContact, SonarEcho, SonarLine, SonarModel,
    SonarPingView, SonarSprites, SteeringAction, SteeringDestination, SteeringModel, SteeringView,
    TerminalModel, TransferModel,
};
use abyssal_ui::{Color, InputEvent, MouseButton, Rect, UiDrawList, UiResources};

/// Game texts of the active language.
#[path = "machines_catalog.rs"]
mod catalog;
#[path = "machines_wiring.rs"]
mod wiring;

#[path = "machines_repair.rs"]
mod repair;

struct Texts(TextStore);

impl HudTexts for Texts {
    fn text(&self, tag: &str) -> Option<String> {
        // Pinned: the interface rebuilds its texts every frame (texts.md §3.2).
        self.0.get_pinned(tag).map(abyssal_l10n::unescape)
    }
}

/// Mouse and key state between frames.
#[derive(Debug, Default)]
struct InputState {
    mouse: [f32; 2],
    primary: bool,
    primary_down: bool,
    secondary: bool,
    secondary_clicked: bool,
    escape: bool,
    wheel: f32,
    held: Vec<String>,
    middle: bool,
    delete: bool,
}

// Matches original behaviour: salt below this does not count (`growables.md`
// §15.2).
const FAINT_SALT: f32 = 0.1;

/// The name of what grows from a seed.
pub(super) fn plant_name(plant: &Plant, seed: &ItemPrefab, texts: &dyn HudTexts) -> String {
    plant
        .def
        .plant_name
        .as_ref()
        .and_then(|k| texts.text(k))
        .unwrap_or_else(|| super::inventory::item_name(seed, texts))
}

/// Cached interface data of one fabricator (built when it opens).
struct FabCache {
    item: EntityId,
    recipes: Arc<Vec<RecipeView>>,
    states: Vec<RecipeState>,
    fits: Vec<bool>,
    timer: f32,
    revision: u64,
}

/// Debug: gives the controlled human what the machine screenshots need
/// (a fuel rod, fabrication materials, items to deconstruct).
pub fn give_materials(sim: &mut Simulation, character: EntityId) {
    for identifier in [
        "fuelrod",
        "aluminium",
        "aluminium",
        "ethanol",
        "crowbar",
        "scrap",
    ] {
        if sim.spawn_item_in_inventory(character, identifier).is_none() {
            tracing::warn!("cannot give {identifier}");
        }
    }
}

/// The machine interfaces of the submarine view.
pub struct MachineView {
    hud: MachineHud,
    texts: Texts,
    language: String,
    install_root: PathBuf,
    resolver: CaseInsensitiveResolver,
    sizes: HashMap<Arc<Path>, Option<[f32; 2]>>,
    frame_texts: FrameTexts,
    input: InputState,
    keys: [String; 6],
    model: Option<MachineModel>,
    /// `InventoryUIAtlas.png`, once looked for.
    slot_atlas: Option<Option<Arc<Path>>>,
    /// The first item the player drags.
    dragged: Option<ItemId>,
    /// The mouse is on an inventory slot.
    on_inventory: bool,
    fab: Option<FabCache>,
    reactor_sprites: HashMap<usize, ReactorSprites>,
    /// Line and tile of the singularity reactors.
    singularity_sprites: HashMap<usize, [Option<Icon>; 2]>,
    boost_sounds: HashMap<usize, [Option<RoundSound>; 2]>,
    /// Sounds from the data of devices, by prefab and component.
    device_sounds: HashMap<(usize, usize, DeviceSound), Option<RoundSound>>,
    /// Item sounds to play: (sound, world position).
    sounds: Vec<(RoundSound, [f32; 2])>,
    /// The catalog in hand.
    catalog: catalog::CatalogDesk,
    /// The navigation terminal whose docking button was pressed.
    dock: Option<EntityId>,
    /// Item finder suggestion names (built once).
    finder_entries: Option<Vec<String>>,
    /// Wall clock of the status monitor's stale reset.
    started: std::time::Instant,
    /// The static scene and the world positions of the submarines it was
    /// built at (blueprint bake).
    scene: Option<(Arc<abyssal_render::world::WorldScene>, Vec<[f32; 2]>)>,
    /// Baked blueprints by monitor item and container size.
    blueprints: HashMap<(EntityId, u32, u32), Blueprint>,
    /// Blueprints being baked in the background.
    baking: HashMap<(EntityId, u32, u32), crossbeam_channel::Receiver<super::blueprint::Baked>>,
    /// Next run-time image id.
    next_image: u64,
    /// Sonar sprites by prefab.
    sonar_sprites: HashMap<usize, SonarSprites>,
    /// Steering sprites by prefab.
    steering_sprites: HashMap<usize, [Option<Icon>; 3]>,
    /// The selected item and its side-by-side linked items, in panel
    /// component-offset order.
    panel_items: Vec<EntityId>,
    /// The last tick the sonar read explosions for.
    sonar_tick: u64,
    /// How far each sonar's passive ring had come, 0 to 1 (`sonar.md` §9).
    passive_ring: HashMap<EntityId, f32>,
    /// Outposts whose walls every sonar shows.
    structures_on_sonar: HashSet<usize>,
    /// The round's generated level (the sonar's level lines).
    level: Option<Arc<abyssal_world::level::Level>>,
    /// The level's start and end locations.
    ends: [LocationEnd; 2],
    /// Name of every submarine, and whether it is a linked one.
    sub_names: Vec<(String, bool)>,
    /// Cached path distances of the sonar's markers.
    marker_distances: HashMap<MarkerKey, CachedDistance>,
    /// The sonar's display offset in docking mode (world px,
    /// `machine-interfaces.md` §7.1).
    display_offset: [f32; 2],
    /// Connection panel and circuit box state (`wiring.md`,
    /// `circuit-box.md`).
    wiring: wiring::WiringUi,
    /// Repair interface state (`repair.md` §7.6, §8).
    repair: repair::RepairClient,
    /// Interfaces of equipped items (`character-hud.md` §13.8): one HUD
    /// per item, laid out independently of the selected item's.
    equipped: Vec<EquippedHud>,
    /// What a new equipped-item HUD is built with.
    resources: UiResources,
    /// The screen size.
    screen: (u32, u32),
}

/// A start or end location on the sonar and the nav terminal.
#[derive(Debug, Clone, Default)]
struct LocationEnd {
    /// Display name (`None`: no location).
    name: Option<String>,
    /// Its outpost (submarine index).
    outpost: Option<usize>,
    /// The outpost is only an entrance.
    entrance: bool,
}

/// What a sonar marker marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum MarkerKey {
    /// The start (0) or end (1) location.
    Location(usize),
    /// A mission marker, by its own number.
    Mission(u64),
    /// A submarine.
    Submarine(usize),
}

/// A marker distance (`sonar-level-content.md` §8.8).
#[derive(Debug, Clone, Copy)]
struct CachedDistance {
    from: [f32; 2],
    to: [f32; 2],
    /// Path length (px); `None`: no path.
    length: Option<f32>,
    /// Game time from which it may be refreshed.
    deadline: f64,
}

impl CachedDistance {
    /// Both the deadline has passed and an end moved more than 500 px.
    fn stale(&self, from: [f32; 2], to: [f32; 2], now: f64) -> bool {
        let moved = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) > 500.0;
        now >= self.deadline && (moved(self.from, from) || moved(self.to, to))
    }
}

/// The interfaces of one equipped item (`character-hud.md` §13.8).
struct EquippedHud {
    item: EntityId,
    hud: MachineHud,
    model: Option<MachineModel>,
}

impl MachineView {
    /// Builds the interfaces with the install's styles, fonts and texts.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let own = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        let texts = Texts(content.texts.store(&language));
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let t = |k: &str| texts.text(k).unwrap_or_else(|| k.to_owned());
        let frame_texts = FrameTexts {
            reset_position: t("item.resetuiposition"),
            lock_position: t("item.lockuiposition"),
            unlock_position: t("item.unlockuiposition"),
        };
        let c = &settings.controls;
        let keys = [
            c.binding("Left"),
            c.binding("Right"),
            c.binding("Up"),
            c.binding("Down"),
            c.binding("Run"),
            c.binding("Crouch"),
        ];
        Ok(Self {
            hud: MachineHud::new(resources.clone(), size)?,
            texts,
            language,
            install_root: content.install_root.clone(),
            resolver: CaseInsensitiveResolver::new(),
            sizes: HashMap::default(),
            frame_texts,
            input: InputState::default(),
            keys,
            model: None,
            slot_atlas: None,
            dragged: None,
            on_inventory: false,
            fab: None,
            singularity_sprites: HashMap::default(),
            reactor_sprites: HashMap::default(),
            boost_sounds: HashMap::default(),
            device_sounds: HashMap::default(),
            sounds: Vec::new(),
            catalog: catalog::CatalogDesk::default(),
            dock: None,
            finder_entries: None,
            started: std::time::Instant::now(),
            scene: None,
            blueprints: HashMap::default(),
            baking: HashMap::default(),
            next_image: 1,
            sonar_sprites: HashMap::default(),
            steering_sprites: HashMap::default(),
            panel_items: Vec::new(),
            sonar_tick: 0,
            passive_ring: HashMap::default(),
            structures_on_sonar: HashSet::default(),
            level: None,
            ends: Default::default(),
            sub_names: Vec::new(),
            marker_distances: HashMap::default(),
            display_offset: [0.0; 2],
            wiring: wiring::WiringUi::new(own.tr("circuitbox-filter")),
            repair: repair::RepairClient::default(),
            equipped: Vec::new(),
            resources,
            screen: size,
        })
    }

    /// Sets the round's level: the sonar draws its walls and markers, the
    /// nav terminal names its start and end locations (`session`'s current
    /// and selected location, fixed at the round's start).
    /// `structures_on_sonar`: outposts whose walls every ping shows.
    pub fn set_round(
        &mut self,
        round: &abyssal_world::round::RoundLevel,
        session: Option<&abyssal_world::session::GameSession>,
        records: &abyssal_sim::World,
        structures_on_sonar: HashSet<usize>,
    ) {
        self.level.clone_from(&round.level);
        self.structures_on_sonar = structures_on_sonar;
        self.marker_distances.clear();
        self.sub_names = records
            .submarines
            .iter()
            .map(|s| (s.name.clone(), s.parent.is_some()))
            .collect();
        let names = match session {
            Some(s) => [s.map.current_location, s.map.selected_location]
                .map(|i| Some(s.map.locations.get(i?)?.display_name.clone())),
            // Abyssal choice for the `play --level` test round, which has no
            // locations: the literal names of the original's tips.
            None if round.generated() => ["Start", "End"].map(|n| Some(n.to_owned())),
            None => [None, None],
        };
        let outposts = [round.start_outpost, round.end_outpost];
        for (k, (name, outpost)) in names.into_iter().zip(outposts).enumerate() {
            // A connection level gets only the entrance module, a pre-built
            // file with the entrance tag (`sonar-level-content.md` §8.2).
            let entrance = outpost.is_some_and(|o| {
                round
                    .generated_outposts
                    .iter()
                    .any(|g| g.submarine == o && g.prebuilt.is_some())
            });
            self.ends[k] = LocationEnd {
                name,
                outpost,
                entrance,
            };
        }
    }

    /// Feeds one window event.
    /// The open interfaces.
    #[cfg(test)]
    pub(crate) fn window(&self) -> &MachineHud {
        &self.hud
    }

    /// The window of the item in the hands.
    #[cfg(test)]
    pub(crate) fn equipped_window(&self) -> Option<&MachineHud> {
        self.equipped.first().map(|e| &e.hud)
    }

    /// Presses the mouse at a place of the screen.
    #[cfg(test)]
    pub(crate) fn click(&mut self, at: [f32; 2]) {
        self.event(&InputEvent::PointerMoved(at));
        self.event(&InputEvent::Button {
            button: MouseButton::Left,
            pressed: true,
        });
    }

    /// Lets the mouse button go.
    #[cfg(test)]
    pub(crate) fn release(&mut self) {
        self.event(&InputEvent::Button {
            button: MouseButton::Left,
            pressed: false,
        });
    }

    pub fn event(&mut self, ev: &InputEvent) {
        let focused = self.has_text_focus();
        self.hud.event(ev);
        for e in &mut self.equipped {
            e.hud.event(ev);
        }
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
        {
            self.screen = (*w, *h);
        }
        let i = &mut self.input;
        match ev {
            InputEvent::PointerMoved(p) => i.mouse = *p,
            InputEvent::Button { button, pressed } => match button {
                MouseButton::Left => {
                    if *pressed {
                        i.primary_down = true;
                    }
                    i.primary = *pressed;
                }
                MouseButton::Right => {
                    if !*pressed && i.secondary {
                        i.secondary_clicked = true;
                    }
                    i.secondary = *pressed;
                }
                MouseButton::Middle => i.middle = *pressed,
                _ => {}
            },
            InputEvent::Key {
                key, pressed, code, ..
            } => {
                if *key == abyssal_ui::Key::Escape && *pressed && !focused {
                    i.escape = true;
                }
                let ctrl = i.held.iter().any(|k| k.ends_with("Control"));
                if *pressed
                    && !focused
                    && (*key == abyssal_ui::Key::Delete || (code.as_deref() == Some("D") && ctrl))
                {
                    i.delete = true;
                }
                if let Some(code) = code {
                    i.held.retain(|k| k != code);
                    if *pressed {
                        i.held.push(code.clone());
                    }
                }
            }
            InputEvent::Wheel(lines) => i.wheel += *lines,
            InputEvent::Focused(false) => {
                i.primary = false;
                i.secondary = false;
                i.held.clear();
            }
            _ => {}
        }
    }

    /// Does a text box of an interface have keyboard focus?
    pub fn has_text_focus(&self) -> bool {
        self.hud.ui().keyboard_focus().is_some()
            || self
                .equipped
                .iter()
                .any(|e| e.hud.ui().keyboard_focus().is_some())
    }

    /// Is an interface open?
    pub fn is_open(&self) -> bool {
        self.hud.is_open()
    }

    /// What the first interface shows (tests).
    #[cfg(test)]
    pub(crate) fn shown(&self) -> Option<PanelKind> {
        let m = self.model.as_ref()?;
        m.panels.first().map(|p| p.kind.clone())
    }

    /// The seed slot of an open planter interface (`growables.md` §15.3).
    pub fn seed_slot(&self) -> Option<(ItemId, Rect)> {
        self.hud.seed_slot()
    }

    /// Whether the mouse is on an inventory slot, for the next update.
    pub fn set_on_inventory(&mut self, on: bool) {
        self.on_inventory = on;
    }

    /// The first item the player drags, for the next update.
    pub fn set_dragged(&mut self, item: Option<ItemId>) {
        self.dragged = item;
    }

    /// Containers drawn inside the interfaces.
    pub fn embedded(&self) -> Vec<(InvKey, Rect)> {
        let mut out = self.hud.embedded();
        for e in &self.equipped {
            out.extend(e.hud.embedded());
        }
        out
    }

    /// The open frames.
    pub fn frames(&self) -> Vec<Rect> {
        let mut out = self.hud.frames();
        for e in &self.equipped {
            out.extend(e.hud.frames());
        }
        out
    }

    /// The navigation terminal whose docking button was pressed since the
    /// last call; the campaign may ask before it docks (`machine-interfaces.md`
    /// §6.5).
    pub fn take_dock(&mut self) -> Option<EntityId> {
        self.dock.take()
    }

    /// Item sounds the interfaces triggered (boost sounds).
    pub fn take_sounds(&mut self) -> Vec<(RoundSound, [f32; 2])> {
        std::mem::take(&mut self.sounds)
    }

    /// Tagged item sounds the interfaces triggered (hanging wire sparks,
    /// `wiring.md` §5.10): (tag, world position).
    pub fn take_tag_sounds(&mut self) -> Vec<(String, [f32; 2])> {
        std::mem::take(&mut self.wiring.tag_sounds)
    }

    /// Where the rewiring loop (`rewire`) plays this frame (§5.10).
    pub fn rewire_loop(&self, sim: &Simulation) -> Option<[f32; 2]> {
        self.wiring.rewire_loop(sim)
    }

    /// Runs one frame: builds the model of the controlled character's
    /// selected item, updates the interfaces and applies their actions.
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        hud_area: Rect,
        dt: f32,
    ) -> MachineOutput {
        let held = |name: &str| {
            !name.eq_ignore_ascii_case("None")
                && self.input.held.iter().any(|k| k.eq_ignore_ascii_case(name))
        };
        let keys = MachineKeys {
            left: held(&self.keys[0]) || held("Left"),
            right: held(&self.keys[1]) || held("Right"),
            up: held(&self.keys[2]) || held("Up"),
            down: held(&self.keys[3]) || held("Down"),
            run: held(&self.keys[4]),
            crouch: held(&self.keys[5]),
            arrows: ["Left", "Right", "Up", "Down"].map(&held),
        };
        let input = MachineInput {
            mouse: self.input.mouse,
            primary_held: self.input.primary,
            primary_down: self.input.primary_down,
            secondary_clicked: self.input.secondary_clicked,
            escape: self.input.escape,
            keys,
            wheel: std::mem::take(&mut self.input.wheel),
            dt,
            modifiers: [
                self.input.held.iter().any(|k| k.ends_with("Shift")),
                self.input.held.iter().any(|k| k.ends_with("Control")),
                self.input.held.iter().any(|k| k.ends_with("Alt")),
            ],
            middle_held: self.input.middle,
            delete: std::mem::take(&mut self.input.delete),
            on_inventory: self.on_inventory,
        };
        self.input.primary_down = false;
        self.input.secondary_clicked = false;
        self.input.escape = false;
        self.wiring_frame(sim, controlled, dt);
        let hitch = tracing::trace_span!(target: "abyssal::hitch", "machine_model").entered();
        self.model = self.build_model(sim, controlled, prefabs, hud_area, dt);
        drop(hitch);
        let hitch = tracing::trace_span!(target: "abyssal::hitch", "machine_ui").entered();
        let mut out = self.hud.update(&input, self.model.as_ref(), &self.texts);
        drop(hitch);
        if out.close || !out.actions.is_empty() {
            tracing::debug!(
                "machine interface: close {} actions {:?}",
                out.close,
                out.actions
            );
        }
        if let Some(c) = controlled {
            for a in &out.actions {
                self.apply(sim, c, prefabs, a);
            }
        }
        out.sounds.append(&mut self.repair.sounds);
        // Equipped items' interfaces (`character-hud.md` §13.8): their
        // actions apply like the selected item's; they never close.
        let hitch = tracing::trace_span!(target: "abyssal::hitch", "machine_equipped").entered();
        let equipped = self.equipped_frame(sim, controlled, prefabs, hud_area, dt, &input);
        drop(hitch);
        out.sounds.extend(equipped.sounds);
        out
    }

    /// Builds, updates and applies the interfaces of the controlled
    /// character's equipped items (`character-hud.md` §13.8 parts 1–2):
    /// every component with `drawhudwhenequipped` and a frame, of every
    /// item in a non-`Any` slot, while the character is not stunned or
    /// incapacitated.
    fn equipped_frame(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        hud_area: Rect,
        dt: f32,
        input: &MachineInput,
    ) -> MachineOutput {
        let mut out = MachineOutput::default();
        let selected = controlled.and_then(|c| sim.interaction(c)?.selected);
        let items: Vec<EntityId> = match controlled {
            Some(c) if sim.equipped_huds_allowed(c) => sim
                .equipped_items(c)
                .into_iter()
                // A selected item shows through the selected path.
                .filter(|&i| Some(i) != selected)
                .collect(),
            _ => Vec::new(),
        };
        self.equipped.retain(|e| items.contains(&e.item));
        let Some(viewer) = controlled else {
            return out;
        };
        for item in items {
            // A remote control shows what it works
            // (`misc-item-components.md` §14.4).
            let model = match sim.remote_target(item, viewer) {
                Some(target) => {
                    let shown = std::mem::take(&mut self.panel_items);
                    let model = self.item_model(sim, viewer, target, prefabs, hud_area, dt);
                    self.panel_items = shown;
                    model
                }
                None => self.equipped_model(sim, item, viewer, prefabs, hud_area, dt),
            };
            let Some(model) = model else {
                self.equipped.retain(|e| e.item != item);
                continue;
            };
            if !self.equipped.iter().any(|e| e.item == item) {
                match MachineHud::new(self.resources.clone(), self.screen) {
                    Ok(hud) => self.equipped.push(EquippedHud {
                        item,
                        hud,
                        model: None,
                    }),
                    Err(e) => {
                        tracing::error!("equipped interface: {e}");
                        continue;
                    }
                }
            }
            let Some(slot) = self.equipped.iter_mut().find(|e| e.item == item) else {
                continue;
            };
            slot.model = Some(model);
            let o = slot.hud.update(input, slot.model.as_ref(), &self.texts);
            out.sounds.extend(o.sounds);
            out.actions.extend(o.actions);
        }
        if let Some(c) = controlled {
            for a in std::mem::take(&mut out.actions) {
                self.apply(sim, c, prefabs, &a);
            }
        }
        out
    }

    /// The equipped-item model of one item: its `drawhudwhenequipped`
    /// components with a frame (`character-hud.md` §13.8, table).
    fn equipped_model(
        &mut self,
        sim: &mut Simulation,
        item: EntityId,
        viewer: EntityId,
        prefabs: &MapPrefabs,
        hud_area: Rect,
        dt: f32,
    ) -> Option<MachineModel> {
        let pi = prefab_index(sim, item)?;
        let prefab = prefabs.items.get(pi)?;
        let mut panels = Vec::new();
        for (k, def) in prefab.components.iter().enumerate() {
            let equipped = def
                .element
                .attr("drawhudwhenequipped")
                .and_then(|v| abyssal_xml::values::parse_bool(v.trim()).ok())
                .unwrap_or(false);
            if !equipped {
                continue;
            }
            let Some(frame_el) = def.element.children.iter().find(|c| c.is("guiframe")) else {
                continue;
            };
            let frame = match GuiFrameDef::parse(frame_el) {
                Ok(f) => f,
                Err(e) => {
                    tracing::error!("{}: {e}", prefab.identifier);
                    continue;
                }
            };
            let props = window_props(sim, item, k, &def.element);
            let kind = match def.name.to_ascii_lowercase().as_str() {
                "sonar" => self.sonar_model(sim, prefabs, item, k, pi, &def.element, None),
                "terminal" => self.terminal_model(sim, item, k, &def.element),
                "custominterface" => custom_model(sim, item, k),
                "minimap" => self.monitor_model(sim, item, viewer, prefabs, dt),
                "itemcatalog" => self.catalog_model(sim, prefabs, item, pi),
                _ => None,
            };
            if let Some(kind) = kind {
                panels.push((
                    props.hud_layer,
                    PanelModel {
                        component: k,
                        frame,
                        props,
                        kind,
                    },
                ));
            }
        }
        if panels.is_empty() {
            return None;
        }
        panels.sort_by_key(|(layer, _)| std::cmp::Reverse(*layer));
        Some(MachineModel {
            item: item.0,
            title: super::inventory::item_name(prefab, &self.texts),
            panels: panels.into_iter().map(|(_, p)| p).collect(),
            hud_area,
            disallowed: Vec::new(),
            language: self.language.clone(),
            texts: self.frame_texts.clone(),
            in_use: None,
        })
    }

    /// Draws the frames (before the container slots).
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "machine_draw").entered();
        // Equipped items' frames first; the selected item's on top.
        for e in &mut self.equipped {
            e.hud.draw(list, e.model.as_ref());
        }
        self.hud.draw(list, self.model.as_ref());
    }

    /// Draws over the container slots.
    pub fn draw_overlays(
        &mut self,
        list: &mut UiDrawList,
        inventory: &mut super::inventory::InventoryView,
    ) {
        let slots = |inv: InvKey| inventory.embedded_slots(inv);
        for e in &mut self.equipped {
            e.hud.draw_overlays(list, e.model.as_ref(), &slots);
        }
        self.hud.draw_overlays(list, self.model.as_ref(), &slots);
        for (inv, slot, color) in self.hud.take_highlights() {
            inventory.hud_mut().flash_slot(
                abyssal_ui::hud::inventory::SlotRef { inv, slot },
                color,
                0.5,
                0.5,
            );
        }
    }

    /// Flashes the components an event's `UIHighlightAction` names
    /// (`event-actions.md` §11.6); true when one matched.
    pub fn highlight_element(&mut self, id: &str) -> bool {
        self.hud.highlight_element(id)
    }

    /// Client states the tutorial conditionals read
    /// (`tutorial-runtime.md` §3.3, §4.5): the open reactor's infographic
    /// (opened when an event wrote `TriggerInfographic`, its visibility
    /// written back) and the open fabricator's selected recipe. `last` is
    /// the reactor whose visibility was set true last (to clear it).
    pub fn sync_client_states(&mut self, sim: &mut Simulation, last: &mut Option<EntityId>) {
        let reactor = self.hud.reactor_infographic();
        if let Some((item, shown)) = reactor {
            let id = EntityId(item);
            if !shown && sim.take_infographic_trigger(id) {
                self.hud.show_reactor_infographic();
            }
        }
        let now = self
            .hud
            .reactor_infographic()
            .filter(|(_, shown)| *shown)
            .map(|(item, _)| EntityId(item));
        if *last != now {
            if let Some(old) = *last {
                sim.set_reactor_infographic_visible(old, false);
            }
            if let Some(new) = now {
                sim.set_reactor_infographic_visible(new, true);
            }
            *last = now;
        }
        if let Some((item, target)) = self.hud.fabricator_selection(self.model.as_ref()) {
            sim.set_fabricator_selection(EntityId(item), target.as_deref());
        }
    }

    /// Draws the tooltip layer.
    pub fn draw_tooltip(&mut self, list: &mut UiDrawList) {
        for e in &mut self.equipped {
            e.hud.draw_tooltip(list);
        }
        self.hud.draw_tooltip(list);
    }

    // ---- the model ----

    fn icon(&mut self, sprite: &abyssal_content::prefabs::SpriteDef) -> Option<Icon> {
        let texture = match &sprite.texture {
            Some(t) => Arc::clone(t),
            None => Arc::from(
                self.resolver
                    .resolve(&self.install_root.join(&sprite.texture_raw))?
                    .path
                    .as_path(),
            ),
        };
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

    /// A `<Name><Sprite …/></Name>` child sprite of a component element.
    fn child_sprite(&mut self, el: &abyssal_xml::Element, name: &str) -> Option<Icon> {
        let holder = el.children.iter().find(|c| c.is(name))?;
        let s = holder.children.iter().find(|c| c.is("sprite"))?;
        self.element_sprite(s)
    }

    /// A sprite given by an element's own attributes (`texture`,
    /// `sourcerect`, `origin`).
    fn element_sprite(&mut self, s: &abyssal_xml::Element) -> Option<Icon> {
        let texture = s.attr("texture")?.trim();
        let path: Arc<Path> = Arc::from(
            self.resolver
                .resolve(&self.install_root.join(texture))?
                .path
                .as_path(),
        );
        let size = *self.sizes.entry(Arc::clone(&path)).or_insert_with(|| {
            image::image_dimensions(path.as_ref())
                .ok()
                .map(|(w, h)| [w as f32, h as f32])
        });
        let source = super::crew::icon_source(s, size)?;
        let origin = s
            .attr("origin")
            .and_then(|o| abyssal_xml::values::parse_vec2(o).ok())
            .unwrap_or([0.5, 0.5]);
        Some(Icon {
            texture: path,
            source,
            origin,
        })
    }

    fn item_icon(&mut self, p: &ItemPrefab) -> (Option<Icon>, Color) {
        let bytes = |c: [u8; 4]| Color::rgba(c[0], c[1], c[2], c[3]);
        match &p.inventory_ui.icon {
            Some(icon) => (self.icon(icon), bytes(p.inventory_ui.icon_color)),
            None => match &p.sprite {
                Some(s) => (self.icon(s), bytes(p.sprite_color)),
                None => (None, Color::WHITE),
            },
        }
    }

    fn build_model(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        hud_area: Rect,
        dt: f32,
    ) -> Option<MachineModel> {
        let controlled = controlled?;
        let selected = sim.interaction(controlled)?.selected?;
        self.item_model(sim, controlled, selected, prefabs, hud_area, dt)
    }

    /// The interfaces of the item `selected` for a character.
    #[allow(clippy::too_many_lines)]
    fn item_model(
        &mut self,
        sim: &mut Simulation,
        controlled: EntityId,
        selected: EntityId,
        prefabs: &MapPrefabs,
        hud_area: Rect,
        dt: f32,
    ) -> Option<MachineModel> {
        let pidx = prefab_index(sim, selected)?;
        let prefab = prefabs.items.get(pidx)?;
        // The connection panel in use (screwdriver, priority 10) is the only
        // interface (`interaction.md` §14.2, `wiring.md` §5).
        if let Some((k, kind)) = self.connection_panel_kind(sim, prefabs, controlled, selected)
            && let Some(def) = prefab.components.get(k)
            && let Some(frame_el) = def.element.children.iter().find(|c| c.is("guiframe"))
            && let Ok(frame) = GuiFrameDef::parse(frame_el)
        {
            self.panel_items = vec![selected];
            // The repair interface shares the panel's priority 10
            // (`machine-interfaces.md` §14: the two can be active together).
            let mut panels = vec![PanelModel {
                component: k,
                frame,
                props: window_props(sim, selected, k, &def.element),
                kind,
            }];
            panels.extend(self.repair_panels(sim, controlled, selected, prefab, dt));
            return Some(MachineModel {
                item: selected.0,
                title: super::inventory::item_name(prefab, &self.texts),
                panels,
                hud_area,
                disallowed: Vec::new(),
                language: self.language.clone(),
                texts: self.frame_texts.clone(),
                in_use: None,
            });
        }
        // Candidate items (`interaction.md` §14.2): the selected item, then
        // its linked items marked "display side by side when linked".
        let mut items = vec![selected];
        {
            let world = sim.world();
            let index = world.resource::<abyssal_sim::sim::EntityIndex>();
            if let Some(ii) = index
                .get(selected)
                .and_then(|e| world.get::<abyssal_sim::sim::interaction::ItemInteract>(e))
            {
                for &l in &ii.links {
                    if let Some(li) = world.get::<abyssal_sim::sim::interaction::ItemInteract>(l)
                        && li.display_side_by_side
                        && let Some(g) = world.get::<abyssal_sim::sim::GameId>(l)
                    {
                        items.push(g.0);
                    }
                }
            }
        }
        // Selectable components with a frame, per candidate item.
        let mut candidates: Vec<(usize, EntityId, usize, usize)> = Vec::new();
        for (n, &item) in items.iter().enumerate() {
            let Some(pi) = prefab_index(sim, item) else {
                continue;
            };
            let Some(p) = prefabs.items.get(pi) else {
                continue;
            };
            for (k, def) in p.components.iter().enumerate() {
                // Repair interfaces have their own should-draw rule
                // (`repair.md` §7.1), added below.
                if def.name.eq_ignore_ascii_case("repairable") {
                    continue;
                }
                let selectable = def
                    .element
                    .attr("canbeselected")
                    .and_then(|v| abyssal_xml::values::parse_bool(v.trim()).ok())
                    .unwrap_or(false);
                if selectable && def.element.children.iter().any(|c| c.is("guiframe")) {
                    candidates.push((n, item, pi, k));
                }
            }
        }
        let several = candidates.len() > 1;
        let mut panels = Vec::new();
        for (n, item, pi, k) in candidates {
            let Some(def) = prefabs.items.get(pi).and_then(|p| p.components.get(k)) else {
                continue;
            };
            let Some(frame_el) = def.element.children.iter().find(|c| c.is("guiframe")) else {
                continue;
            };
            // With more than one active interface the component's
            // <AlternativeLayout> overrides the frame's attributes
            // (`machine-interfaces.md` §2.4).
            let alt = several
                .then(|| {
                    def.element
                        .children
                        .iter()
                        .find(|c| c.is("alternativelayout"))
                })
                .flatten();
            let frame_el = match alt {
                Some(a) => {
                    let mut f = frame_el.clone();
                    for (name, value) in &a.attributes {
                        match f
                            .attributes
                            .iter_mut()
                            .find(|(n2, _)| n2.eq_ignore_ascii_case(name))
                        {
                            Some(slot) => slot.1 = value.clone(),
                            None => f.attributes.push((name.clone(), value.clone())),
                        }
                    }
                    f
                }
                None => frame_el.clone(),
            };
            let frame = match GuiFrameDef::parse(&frame_el) {
                Ok(f) => f,
                Err(e) => {
                    tracing::error!("{}: {e}", prefab.identifier);
                    continue;
                }
            };
            let props = window_props(sim, item, k, &def.element);
            let kind = match def.name.to_ascii_lowercase().as_str() {
                "reactor" => self.reactor_model(sim, item, k, pi, &def.element),
                "singularityreactor" => self.singularity_model(sim, item, k, pi, &def.element),
                "fabricator" => self.fabricator_model(sim, item, controlled, prefabs, dt),
                "deconstructor" => self.deconstructor_model(sim, item, controlled, prefabs),
                "planter" => self.planter_model(sim, item, prefabs),
                "pump" => pump_model(sim, item, k),
                "engine" => engine_model(sim, item, k),
                "powertransfer" | "relaycomponent" => transfer_model(
                    sim,
                    item,
                    k,
                    def.name.eq_ignore_ascii_case("relaycomponent"),
                ),
                "powercontainer" => battery_model(sim, item, k, &def.element),
                "terminal" => self.terminal_model(sim, item, k, &def.element),
                "custominterface" => custom_model(sim, item, k),
                "turretcontrolpanel" => self.gun_panel_model(sim, prefabs, item, k),
                "launchbutton" => Some(PanelKind::Launch(Box::new(LaunchModel {
                    tooltip: self.named_text(def.element.attr("buttontext").unwrap_or("")),
                    launched: sim.launched(item, k),
                }))),
                "minimap" => self.monitor_model(sim, item, controlled, prefabs, dt),
                "steering" => {
                    follow_docking_target(sim, item, k, dt);
                    self.steering_model(sim, item, k)
                }
                "circuitbox" => self.circuit_box_kind(sim, prefabs, controlled, item),
                "sonar" => {
                    let steering = prefabs.items.get(pi).and_then(|p| {
                        p.components
                            .iter()
                            .enumerate()
                            .find(|(_, c)| c.name.eq_ignore_ascii_case("steering"))
                            .map(|(sk, c)| (sk, &c.element))
                    });
                    let steering =
                        steering.map(|(sk, e)| (sk + n * LINKED_COMPONENT_STRIDE, sk, e));
                    self.sonar_model(sim, prefabs, item, k, pi, &def.element, steering)
                }
                _ => None,
            };
            if let Some(kind) = kind {
                panels.push((
                    props.hud_layer,
                    PanelModel {
                        // Linked items' components get distinct indices.
                        component: k + n * LINKED_COMPONENT_STRIDE,
                        frame,
                        props,
                        kind,
                    },
                ));
            }
        }
        let item = selected;
        self.panel_items = items;
        for p in self.repair_panels(sim, controlled, selected, prefab, dt) {
            panels.push((p.props.hud_layer, p));
        }
        // `interaction.md` §14.2: only the highest `hudpriority` when any
        // is above 0 (a damaged machine shows only its repair interface).
        repair::by_priority(&mut panels);
        if panels.is_empty() {
            self.fab = None;
            return None;
        }
        panels.sort_by_key(|(layer, _)| std::cmp::Reverse(*layer));
        let title = super::inventory::item_name(prefab, &self.texts);
        let in_use = self.in_use_text(sim, controlled, item);
        Some(MachineModel {
            item: item.0,
            title,
            panels: panels.into_iter().map(|(_, p)| p).collect(),
            hud_area,
            disallowed: Vec::new(),
            language: self.language.clone(),
            texts: self.frame_texts.clone(),
            in_use,
        })
    }

    /// The "item in use" warning (`machine-interfaces.md` §2.5): another
    /// character, not attached to a controller, has the item selected.
    fn in_use_text(
        &self,
        sim: &Simulation,
        controlled: EntityId,
        item: EntityId,
    ) -> Option<String> {
        let world = sim.world();
        let index = world.resource::<abyssal_sim::sim::EntityIndex>();
        let item_e = index.get(item)?;
        let me = index.get(controlled);
        let attached: Vec<_> = world
            .get::<abyssal_sim::sim::interaction::ItemInteract>(item_e)
            .map(|ii| ii.controllers.iter().filter_map(|c| c.user).collect())
            .unwrap_or_default();
        let other = world
            .resource::<abyssal_sim::sim::EntityOrder>()
            .characters
            .iter()
            .copied()
            .find(|&c| {
                Some(c) != me
                    && !attached.contains(&c)
                    && world
                        .get::<abyssal_sim::sim::interaction::Interactor>(c)
                        .is_some_and(|i| i.selected == Some(item_e))
            })?;
        let id = world.get::<abyssal_sim::sim::GameId>(other)?.0;
        let name = sim
            .character_info(id)
            .map(|i| i.name.clone())
            .unwrap_or_default();
        Some(
            self.texts
                .text("ItemInUse")
                .unwrap_or_else(|| "ItemInUse".to_owned())
                .replace("[character]", &name),
        )
    }

    /// The window of a singularity reactor (`home-harbor/10-singularity.md`).
    fn singularity_model(
        &mut self,
        sim: &Simulation,
        item: EntityId,
        component: usize,
        prefab: usize,
        el: &abyssal_xml::Element,
    ) -> Option<PanelKind> {
        let r = sim.reactor(item)?;
        let s = r.singular.as_deref()?;
        if !self.singularity_sprites.contains_key(&prefab) {
            let sprites = ["GraphLine", "MeterBar"].map(|n| self.child_sprite(el, n));
            self.singularity_sprites.insert(prefab, sprites);
        }
        let device = sim.power().device_of(item, component);
        let (output, load) = device.map_or((0.0, 0.0), |d| match &d.role {
            Role::Reactor(p) => (-d.curr_consumption, p.load),
            _ => (0.0, 0.0),
        });
        let pumps = sim.stabilizers(item);
        let fuel = sim.inventories().and_then(|s| first_container(s, item));
        Some(PanelKind::Singularity(Box::new(SingularityModel {
            feeding: [r.fission_rate(), r.target_fission_rate],
            containment: [r.containment(), r.target_containment()],
            most: s.most,
            output,
            load,
            power_on: r.power_on,
            automatic: r.auto_temp,
            strength: s.strength.unwrap_or(0.0),
            instability: s.instability_at(r.containment()),
            escaping: s.is_escaping(),
            critical: sim.reactor_is_critical(item),
            broken_stabilizer: pumps.iter().any(|(whole, _)| !whole),
            dry_stabilizer: pumps.iter().any(|(_, wet)| !wet),
            fuel: r.previous_fuel,
            fuel_use: r.rod_loss_rate() * 60.0,
            shape: s.field.own,
            error: s.field.error,
            curves: [&s.field.wanted_curve, &s.field.own_curve]
                .map(|c| c.iter().copied().collect()),
            since: s.field.since / abyssal_sim::sim::machines::singular::POINT,
            fuel_inventory: fuel.map(|i| InvKey(i.0)),
            sprites: self
                .singularity_sprites
                .get(&prefab)
                .cloned()
                .unwrap_or_default(),
        })))
    }

    fn reactor_model(
        &mut self,
        sim: &Simulation,
        item: EntityId,
        component: usize,
        prefab: usize,
        el: &abyssal_xml::Element,
    ) -> Option<PanelKind> {
        let r = sim.reactor(item)?;
        if !self.reactor_sprites.contains_key(&prefab) {
            let s = ReactorSprites {
                fission_meter: self.child_sprite(el, "FissionRateMeter"),
                turbine_meter: self.child_sprite(el, "TurbineOutputMeter"),
                pointer: self.child_sprite(el, "MeterPointer"),
                sector: self.child_sprite(el, "SectorSprite"),
                temp_frame: self.child_sprite(el, "TempMeterFrame"),
                temp_bar: self.child_sprite(el, "TempMeterBar"),
                temp_range: self.child_sprite(el, "TempRangeIndicator"),
                graph_line: self.child_sprite(el, "GraphLine"),
            };
            self.reactor_sprites.insert(prefab, s);
            let root = self.install_root.clone();
            let resolver = CaseInsensitiveResolver::new();
            let resolve = |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
            let mut errors = Vec::new();
            let sound = |name: &str, errors: &mut Vec<String>| {
                el.children.iter().find(|c| c.is(name)).and_then(|c| {
                    abyssal_content::round_sound::parse_round_sound(c, &resolve, errors)
                })
            };
            let up = sound("TemperatureBoostSoundUp", &mut errors);
            let down = sound("TemperatureBoostSoundDown", &mut errors);
            for e in errors {
                tracing::warn!("reactor sounds: {e}");
            }
            self.boost_sounds.insert(prefab, [up, down]);
        }
        let (output, load) = sim
            .power()
            .device_of(item, component)
            .map_or((0.0, 0.0), |d| {
                let load = match &d.role {
                    Role::Reactor(p) => p.load,
                    _ => 0.0,
                };
                (-d.curr_consumption, load)
            });
        let condition = condition_of(sim, item).map_or(100.0, |c| c.0);
        let pair = |v: (f32, f32)| [v.0, v.1];
        let fuel = sim
            .inventories()
            .and_then(|s| first_container(s, item))
            .map(|i| InvKey(i.0));
        Some(PanelKind::Reactor(Box::new(ReactorModel {
            temperature: r.temperature(),
            fission_rate: r.fission_rate(),
            turbine_output: r.turbine_output(),
            target_fission: r.target_fission_rate,
            target_turbine: r.target_turbine_output,
            output,
            load,
            power_on: r.power_on,
            auto_temp: r.auto_temp,
            optimal_fission: pair(r.ranges.optimal_fission),
            allowed_fission: pair(r.ranges.allowed_fission),
            optimal_turbine: pair(r.ranges.optimal_turbine),
            allowed_turbine: pair(r.ranges.allowed_turbine),
            optimal_temperature: pair(r.ranges.optimal_temperature),
            allowed_temperature: pair(r.ranges.allowed_temperature),
            previous_fuel: r.previous_fuel,
            meltdown_timer: r.meltdown_timer,
            meltdown_delay: r.meltdown_delay(),
            condition,
            fuel_inventory: fuel,
            sprites: self
                .reactor_sprites
                .get(&prefab)
                .cloned()
                .unwrap_or_default(),
        })))
    }

    #[allow(clippy::too_many_lines)]
    fn fabricator_model(
        &mut self,
        sim: &mut Simulation,
        item: EntityId,
        viewer: EntityId,
        prefabs: &MapPrefabs,
        dt: f32,
    ) -> Option<PanelKind> {
        let view = sim.fabricator_view(item)?;
        if self.fab.as_ref().is_none_or(|f| f.item != item) {
            let lib = sim.fabrication_library()?.clone();
            let mut recipes = Vec::new();
            for &(p, k, hash) in &view.table {
                let (Some(target), Some(facts)) = (prefabs.items.get(p), lib.prefabs.get(p)) else {
                    continue;
                };
                let Some(r) = facts.recipes.get(k) else {
                    continue;
                };
                recipes.push(self.recipe_view(
                    target,
                    r,
                    hash,
                    prefabs,
                    &lib,
                    view.skill_multiplier,
                ));
            }
            self.fab = Some(FabCache {
                item,
                recipes: Arc::new(recipes),
                states: Vec::new(),
                fits: Vec::new(),
                timer: 0.0,
                revision: u64::MAX,
            });
        }
        let revision = sim.inventories().map_or(0, |s| s.revision);
        let cache = self.fab.as_mut()?;
        cache.timer -= dt;
        if cache.timer <= 0.0 || cache.revision != revision {
            let states = sim.fabricator_recipe_states(item, Some(viewer));
            cache.fits = states.iter().map(|s| s.fits).collect();
            cache.states = states
                .iter()
                .map(|s| RecipeState {
                    can: s.can,
                    degree: s.degree,
                    time: s.time,
                    unlocked: !s.missing_recipe,
                    sold_out: s.sold_out,
                })
                .collect();
            cache.timer = 1.0;
            cache.revision = revision;
        }
        let store = sim.inventories()?;
        let lib = sim.fabrication_library()?;
        let ident = |id: EntityId| -> Option<(String, Vec<String>)> {
            let p = prefab_index(sim, id)?;
            let f = lib.prefabs.get(p)?;
            Some((f.identifier.clone(), f.tags.clone()))
        };
        let (input_items, input_tags): (Vec<Option<String>>, Vec<Vec<String>>) = view
            .input
            .and_then(|i| store.get(i))
            .map(|inv| {
                inv.slots
                    .iter()
                    .map(|s| {
                        s.first()
                            .and_then(|&x| ident(x))
                            .map_or((None, Vec::new()), |(i, t)| (Some(i), t))
                    })
                    .unzip()
            })
            .unwrap_or_default();
        let input_counts: Vec<u32> = view
            .input
            .and_then(|i| store.get(i))
            .map(|inv| inv.slots.iter().map(|s| s.len() as u32).collect())
            .unwrap_or_default();
        let output_has_items = view
            .output
            .and_then(|o| store.get(o))
            .is_some_and(|o| o.slots.iter().any(|s| !s.is_empty()));
        let input_capacity = view
            .input
            .and_then(|i| store.get(i))
            .map_or(0, |i| i.slots.len());
        let state = match view.state {
            SimFabState::Stopped => FabState::Stopped,
            SimFabState::Active => FabState::Active,
            SimFabState::Paused => FabState::Paused,
        };
        let text = |k: &str| self.texts.text(k).unwrap_or_else(|| k.to_owned());
        Some(PanelKind::Fabricator(Box::new(FabricatorModel {
            recipes: Arc::clone(&cache.recipes),
            states: cache.states.clone(),
            show_sort: view.interface[0],
            show_available_only: view.interface[1],
            show_categories: view.interface[2],
            create_text: text(&view.texts.0),
            limit_text: text(&view.texts.1),
            state,
            running: view.recipe,
            progress: view.progress,
            remaining: view.remaining,
            amount_remaining: view.amount_remaining,
            input: view.input.map(|i| InvKey(i.0)),
            input_capacity,
            output: view.output.map(|i| InvKey(i.0)),
            output_has_items,
            input_items,
            input_tags,
            input_counts,
            output_fits: cache.fits.clone(),
            available: Vec::new(),
            traitor: false,
            viewer: Some(viewer.0),
        })))
    }

    fn recipe_view(
        &mut self,
        target: &ItemPrefab,
        r: &abyssal_content::prefabs::recipes::Recipe,
        hash: u32,
        prefabs: &MapPrefabs,
        lib: &abyssal_sim::sim::fabricators::FabricationLibrary,
        skill_multiplier: f32,
    ) -> RecipeView {
        let t = |s: &Self, k: &str| s.texts.text(k);
        let target_name = super::inventory::item_name(target, &self.texts);
        let name = match &r.display_name {
            Some(d) => t(self, &format!("DisplayName.{d}")).map_or_else(
                || target_name.clone(),
                |s| s.replace("[itemname]", &target_name),
            ),
            None => target_name.clone(),
        };
        let label = if r.amount > 1 {
            t(self, "fabricationrecipenamewithamount").map_or_else(
                || format!("{name} x{}", r.amount),
                |f| {
                    f.replace("[name]", &name)
                        .replace("[amount]", &r.amount.to_string())
                },
            )
        } else {
            name.clone()
        };
        let description = {
            let ui = &target.inventory_ui;
            let key = ui
                .description_identifier
                .as_deref()
                .unwrap_or(&target.identifier);
            t(self, &format!("EntityDescription.{key}")).unwrap_or_else(|| ui.description.clone())
        };
        let (icon, icon_color) = self.item_icon(target);
        let requirements = r
            .items
            .iter()
            .map(|req| {
                let cands = lib.candidates(req);
                let candidates: Vec<(String, String, Option<Icon>, Color)> = cands
                    .iter()
                    .filter_map(|&p| prefabs.items.get(p))
                    .map(|p| {
                        let (i, c) = self.item_icon(p);
                        (
                            p.identifier.clone(),
                            super::inventory::item_name(p, &self.texts),
                            i,
                            c,
                        )
                    })
                    .collect();
                let default_index = req
                    .default_item
                    .as_ref()
                    .and_then(|d| candidates.iter().position(|c| c.0.eq_ignore_ascii_case(d)));
                let mut tooltip = match &req.header {
                    Some(h) => t(self, h).unwrap_or_else(|| h.clone()),
                    None => {
                        let mut names: Vec<String> =
                            candidates.iter().map(|c| c.1.clone()).collect();
                        names.dedup();
                        names.join(", ")
                    }
                };
                if req.use_condition && req.min_condition < 1.0 {
                    tooltip.push_str(&format!(" {}%", (req.min_condition * 100.0).round() as i32));
                } else if req.max_condition < 1.0 {
                    if req.max_condition <= 0.0 {
                        tooltip.push_str(" 0%");
                    } else {
                        tooltip.push_str(&format!(
                            " 0-{}%",
                            (req.max_condition * 100.0).round() as i32
                        ));
                    }
                }
                let desc = req
                    .description
                    .as_ref()
                    .and_then(|d| t(self, d))
                    .unwrap_or_default();
                if !desc.is_empty() {
                    tooltip.push('\n');
                    tooltip.push_str(&desc);
                }
                RequirementView {
                    candidates,
                    default_index,
                    amount: req.amount,
                    min_condition: req.min_condition,
                    max_condition: req.max_condition,
                    use_condition: req.use_condition,
                    identifier: req.identifier.clone(),
                    tag: req.tag.clone(),
                    tooltip,
                }
            })
            .collect();
        let skills = r
            .skills
            .iter()
            .map(|s| {
                let n = t(self, &format!("SkillName.{}", s.identifier))
                    .unwrap_or_else(|| s.identifier.clone());
                (n, (s.level as f32 * skill_multiplier).round() as i32)
            })
            .collect();
        let max_stack = target.inventory.max_stack_size.max(1);
        RecipeView {
            hash,
            label,
            name,
            description,
            target: target.identifier.clone(),
            icon,
            icon_color,
            categories: target.categories,
            requires_recipe: r.requires_recipe,
            hide_if_no_recipe: r.hide_if_no_recipe,
            hide_for_non_traitors: r.hide_for_non_traitors,
            skills,
            skill_sum: r.skills.iter().map(|s| s.level as f32).sum(),
            price: target.default_price.unwrap_or(0),
            money: r.required_money,
            base_time: r.required_time,
            requirements,
            max_amount: (max_stack / r.amount.max(1)).max(1),
            amount: r.amount,
        }
    }

    /// A planter for its interface (`growables.md` §15.2).
    fn planter_model(
        &mut self,
        sim: &mut Simulation,
        item: EntityId,
        prefabs: &MapPrefabs,
    ) -> Option<PanelKind> {
        let v = sim.planter_view(item)?;
        let soil = sim.planter_soil(item)?;
        let mut m = PlanterModel {
            powered: v.powered,
            busy: v.busy,
            forbidden: v.forbidden,
            slot: self.small_slot(),
            seed_dragged: self
                .dragged
                .is_some_and(|d| matches!(sim.seed_choice(item, EntityId(d)), SeedChoice::Fits(_))),
            ..PlanterModel::default()
        };
        {
            let p = sim.planter(item)?;
            let [water, fertilizer] = p.levels();
            m.levels = [water, fertilizer, p.salinity() / SEAWATER];
            m.can_empty = p.has_contents();
            m.target = p.def.show_target.then(|| p.target_water());
        }
        if soil.salinity < FAINT_SALT {
            m.salt = PlanterSalt::None;
        }
        let Some(seed) = v.seed else {
            return Some(PanelKind::Planter(Box::new(m)));
        };
        let prefab = prefab_index(sim, seed).and_then(|p| prefabs.items.get(p))?;
        let (icon, icon_color) = self.item_icon(prefab);
        let plant = sim.plant(seed)?;
        let c = plant.condition(&soil);
        let p = &plant.props;
        let supply = |low: bool, high: bool| match (low, high) {
            (true, _) => PlanterSupply::Low,
            (_, true) => PlanterSupply::High,
            _ => PlanterSupply::Fine,
        };
        m.water = supply(soil.water < p.too_dry, soil.water > p.overwater);
        m.fertilizer = supply(
            soil.fertilizer < p.underfertilized,
            soil.fertilizer > p.overfertilized,
        );
        if m.salt != PlanterSalt::None {
            m.salt = match c.salt {
                s if s > 0.0 => PlanterSalt::Good,
                s if s < 0.0 => PlanterSalt::Bad,
                _ => PlanterSalt::Neutral,
            };
        }
        m.plant = Some(PlanterPlant {
            name: plant_name(plant, prefab, &self.texts),
            icon,
            icon_color,
            description: super::inventory::description(prefab, &self.texts),
            decayed: plant.decayed,
            grown: plant.grown,
            vines: plant.vines.len(),
            vine_fraction: plant.vine_fraction(),
            health: plant.vitality(),
            optimal: c.optimal,
            light: supply(c.dark != 0.0, c.bright != 0.0),
        });
        Some(PanelKind::Planter(Box::new(m)))
    }

    /// The small slot of the inventory atlas.
    /// A text tag's text, else the words themselves.
    fn named_text(&self, tag: &str) -> String {
        self.texts.text(tag).unwrap_or_else(|| tag.to_owned())
    }

    /// The control panel of turrets (`home-harbor/08-devices.md` §5).
    fn gun_panel_model(
        &mut self,
        sim: &mut Simulation,
        prefabs: &MapPrefabs,
        item: EntityId,
        k: usize,
    ) -> Option<PanelKind> {
        let v = sim.gun_panel(item, k)?;
        let prefab = prefab_index(sim, item).and_then(|p| prefabs.items.get(p))?;
        let el = &prefab.components.get(k)?.element;
        let mut picture = |name: &str| {
            let child = el.children.iter().find(|c| c.is(name))?;
            let (resolver, root) = (&self.resolver, &self.install_root);
            let ctx = abyssal_content::prefabs::TextureContext {
                folder: "",
                resolve: &|raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path),
            };
            let s = abyssal_content::prefabs::sprite::parse_sprite(child, ctx, false).ok()?;
            self.icon(&s)
        };
        let knob = [picture("rotationknob"), picture("rotationknobbackground")];
        let button = match v.button.trim() {
            "" => "tutorial.basics.fire",
            b => b,
        };
        let label = match v.label.trim() {
            "" => super::inventory::item_name(prefab, &self.texts),
            l => self.named_text(l),
        };
        Some(PanelKind::GunPanel(Box::new(GunPanelModel {
            label,
            button: self.named_text(button),
            rotation: v.rotation,
            shows_battery: v.shows_battery,
            charge: v.charge,
            ready: v.ready,
            knob,
        })))
    }

    /// Plays a sound that the data of a device gives.
    fn device_sound(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        (item, k): (EntityId, usize),
        which: DeviceSound,
    ) {
        let prefab = prefab_index(sim, item);
        let Some(p) = prefab else { return };
        let known = self.device_sounds.entry((p, k, which));
        let sound = known.or_insert_with(|| {
            let name = match which {
                DeviceSound::Knob => "rotateknobsound",
                DeviceSound::Lid => "lidopensound",
                DeviceSound::Press => "presssound",
                DeviceSound::Launch => "launchsound",
            };
            let el = &prefabs.items.get(p)?.components.get(k)?.element;
            let el = el.children.iter().find(|c| c.is(name))?;
            let (resolver, root) = (&self.resolver, &self.install_root);
            let resolve = |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
            abyssal_content::round_sound::parse_round_sound(el, &resolve, &mut Vec::new())
        });
        if let Some(sound) = sound.clone() {
            let at = sim.item_world_position(item).unwrap_or([0.0; 2]);
            self.sounds.push((sound, at));
        }
    }

    fn small_slot(&mut self) -> Option<Icon> {
        let atlas = self.slot_atlas.get_or_insert_with(|| {
            CaseInsensitiveResolver::new()
                .resolve(&self.install_root.join("Content/UI/InventoryUIAtlas.png"))
                .map(|r| Arc::from(r.path.as_path()))
        });
        Some(Icon {
            texture: atlas.clone()?,
            source: abyssal_ui::hud::inventory::SMALL_SLOT,
            origin: [0.5; 2],
        })
    }

    /// Button and info text of an idle deconstructor, and whether the
    /// button can be pressed (`fabricators.md` §9.4, `genetics.md` §7).
    fn station_texts(
        &self,
        sim: &Simulation,
        d: &abyssal_sim::sim::fabricators::DeconstructorState,
        items: &[EntityId],
        me: &ItemPrefab,
        controlled: EntityId,
        prefabs: &MapPrefabs,
    ) -> (String, String, bool) {
        let words = |k: &str| match k {
            "" => String::new(),
            k => self.texts.text(k).unwrap_or_else(|| k.to_owned()),
        };
        let prefab = |i: EntityId| prefab_index(sim, i).and_then(|p| prefabs.items.get(p));
        let asked = |list: &[String], i: EntityId| {
            prefab(i).is_some_and(|p| {
                list.iter().any(|r| {
                    r.eq_ignore_ascii_case(&p.identifier)
                        || p.tags.iter().any(|t| t.eq_ignore_ascii_case(r))
                })
            })
        };
        let pairs = || {
            items.iter().flat_map(|&i| {
                prefab(i)
                    .and_then(|p| p.deconstruct.as_ref())
                    .into_iter()
                    .flat_map(|dc| &dc.outputs)
                    .filter(|o| o.valid_for(&me.identifier, &me.tags))
                    .map(move |o| (i, o))
            })
        };
        // Two genes have something to say about it themselves.
        let genes = |i: EntityId, button: &mut String, info: &mut String| {
            let [a, b] = items else { return };
            let other = if *a == i { *b } else { *a };
            let Some((mixing, risk)) = sim.gene_mixing(i, other, Some(controlled)) else {
                return;
            };
            match mixing {
                Mixing::Nothing => *info = words("researchstation.novalidcombination"),
                Mixing::Refined => {
                    *button = words("researchstation.refine");
                    *info = words("researchstation.refine.infotext")
                        .replace("[taintedprobability]", &((risk * 100.0) as i32).to_string());
                }
                Mixing::Combined => {
                    *button = words("researchstation.combine");
                    *info = words("researchstation.combine.infotext");
                }
            }
        };
        let mut found = false;
        for (i, o) in pairs() {
            let fits = o.required_other_item.is_empty()
                || items.iter().any(|&x| {
                    x != i
                        && asked(&o.required_other_item, x)
                        && sim
                            .gene_mixing(i, x, None)
                            .is_none_or(|(m, _)| m != Mixing::Nothing)
                });
            if !fits {
                continue;
            }
            found = true;
            if let Some(b) = o.activate_button_text.as_deref().filter(|b| !b.is_empty()) {
                let mut button = words(b);
                let mut info = words(o.info_text.as_deref().unwrap_or_default());
                genes(i, &mut button, &mut info);
                return (button, info, true);
            }
        }
        let mut button = words(&d.button_text);
        let mut info = words(&d.info_text);
        if !found {
            for (i, o) in pairs() {
                info.clear();
                if let (Some(first), Some(key)) = (
                    o.required_other_item.first(),
                    o.info_text_on_other_item_missing.as_deref(),
                ) {
                    let name = words(&format!("entityname.{first}"));
                    info = words(key).replace("[itemname]", &name);
                }
                genes(i, &mut button, &mut info);
            }
        }
        (button, info, found || !items.is_empty())
    }

    fn deconstructor_model(
        &mut self,
        sim: &Simulation,
        item: EntityId,
        controlled: EntityId,
        prefabs: &MapPrefabs,
    ) -> Option<PanelKind> {
        let d = sim.deconstructor(item)?.clone();
        let store = sim.inventories()?;
        let owned = store.owned_by(item);
        let input = owned.first().copied();
        let output = owned.get(1).copied();
        let items: Vec<EntityId> = input
            .and_then(|i| store.get(i))
            .map(|i| i.all_items())
            .unwrap_or_default();
        let occupied: Vec<bool> = input
            .and_then(|i| store.get(i))
            .map(|i| i.slots.iter().map(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        let me = prefab_index(sim, item).and_then(|p| prefabs.items.get(p))?;
        let (my_id, my_tags) = (me.identifier.clone(), me.tags.clone());
        let non_deconstructable_slot = input.and_then(|i| store.get(i)).and_then(|inv| {
            inv.slots.iter().position(|s| {
                s.first().is_some_and(|&x| {
                    prefab_index(sim, x)
                        .and_then(|p| prefabs.items.get(p))
                        .is_some_and(|p| p.deconstruct.is_none())
                })
            })
        });
        // Output preview (§9.3).
        let mut preview: Vec<PreviewEntry> = Vec::new();
        let mut random = false;
        let mut counts: Vec<(String, i32)> = Vec::new();
        for &x in &items {
            let Some(p) = prefab_index(sim, x).and_then(|p| prefabs.items.get(p)) else {
                continue;
            };
            let Some(dc) = &p.deconstruct else { continue };
            if dc.choose_random {
                random = true;
                continue;
            }
            let fraction =
                condition_of(sim, x).map_or(1.0, |(v, m)| if m > 0.0 { v / m } else { 0.0 });
            for o in &dc.outputs {
                if o.valid_for(&my_id, &my_tags) && o.condition_ok(fraction) {
                    match counts
                        .iter_mut()
                        .find(|c| c.0.eq_ignore_ascii_case(&o.identifier))
                    {
                        Some(c) => c.1 += o.amount,
                        None => counts.push((o.identifier.clone(), o.amount)),
                    }
                }
            }
        }
        let text = |s: &Self, k: &str| s.texts.text(k).unwrap_or_else(|| k.to_owned());
        for (id, amount) in counts {
            let Some(p) = prefabs
                .items
                .iter()
                .find(|p| p.identifier.eq_ignore_ascii_case(&id))
            else {
                continue;
            };
            let (icon, color) = self.item_icon(p);
            preview.push(PreviewEntry {
                identifier: id,
                amount,
                icon,
                color,
                tooltip: super::inventory::prefab_tooltip(p, &self.texts),
            });
        }
        if random {
            preview.push(PreviewEntry {
                identifier: "?".to_owned(),
                amount: 0,
                icon: None,
                color: Color::WHITE,
                tooltip: text(self, "deconstructor.unknownitemsoutput"),
            });
        }
        let (button_text, info_text, button_enabled) =
            self.station_texts(sim, &d, &items, me, controlled, prefabs);
        let powered = sim
            .component_power(item, d.component)
            .is_none_or(|p| p.voltage >= p.min_voltage);
        Some(PanelKind::Deconstructor(Box::new(DeconstructorModel {
            active: d.active,
            progress: d.progress,
            powered,
            input: input.map(|i| InvKey(i.0)),
            output: output.map(|i| InvKey(i.0)),
            input_empty: items.is_empty(),
            simultaneous: d.simultaneous,
            non_deconstructable_slot,
            occupied,
            button_text,
            button_enabled,
            info_text,
            info_area_width: d.info_area_width,
            show_output: d.show_output,
            preview,
        })))
    }

    fn terminal_model(
        &self,
        sim: &Simulation,
        item: EntityId,
        component: usize,
        el: &abyssal_xml::Element,
    ) -> Option<PanelKind> {
        use abyssal_sim::sim::signals::logic::Logic;
        let parts = sim.signal_components(item)?;
        let t = parts.0.iter().find_map(|s| match &s.kind {
            Logic::Terminal(t) if s.component == component => Some(t),
            _ => None,
        })?;
        let rgba = |c: [u8; 4]| Color::rgba(c[0], c[1], c[2], c[3]);
        let attr_f = |n: &str, d: f32| {
            el.attr(n)
                .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
                .unwrap_or(d)
        };
        let auto_scroll = el
            .attr("autoscrolltobottom")
            .and_then(|v| abyssal_xml::values::parse_bool(v.trim()).ok())
            .unwrap_or(true);
        Some(PanelKind::Terminal(Box::new(TerminalModel {
            lines: t
                .history
                .iter()
                .map(|l| {
                    let text = self.texts.text(&l.text).unwrap_or_else(|| l.text.clone());
                    (text, rgba(l.color))
                })
                .collect(),
            readonly: t.readonly,
            monospace: t.monospace,
            text_color: rgba(t.text_color),
            line_start: t.line_start.clone(),
            margin_multiplier: attr_f("marginmultiplier", 1.0),
            auto_scroll,
        })))
    }

    /// The static scene the status monitors' blueprints are baked from and
    /// the world position of each submarine in it.
    pub fn set_scene(
        &mut self,
        scene: Arc<abyssal_render::world::WorldScene>,
        origins: Vec<[f32; 2]>,
    ) {
        self.scene = Some((scene, origins));
        self.blueprints.clear();
        self.baking.clear();
    }

    /// The blueprint of monitor `item` for its current container size
    /// (`status-monitor.md` §7.1), baked on first need in the background: the
    /// monitor shows itself without it for a fraction of a second. The size
    /// comes from the interface's last layout.
    fn blueprint(&mut self, item: EntityId, sub: usize, borders: [f32; 4]) -> Option<Blueprint> {
        let size = self
            .model
            .as_ref()
            .and_then(|m| self.hud.monitor_container(item.0, m))?;
        let key = (item, size[0] as u32, size[1] as u32);
        if let Some(b) = self.blueprints.get(&key) {
            return Some(b.clone());
        }
        let Some(baking) = self.baking.get(&key) else {
            let (scene, origins) = self.scene.as_ref()?;
            let (scene, origin) = (Arc::clone(scene), *origins.get(sub)?);
            let (send, receive) = crossbeam_channel::bounded(1);
            rayon::spawn(move || {
                let started = std::time::Instant::now();
                let baked = super::blueprint::bake(&super::blueprint::BakeInput {
                    scene: &scene,
                    sub,
                    origin,
                    borders,
                    container: size,
                });
                tracing::debug!(
                    "status monitor blueprint baked in {:.0} ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
                // Nobody waits any more when the round is over.
                if let Some(baked) = baked {
                    let _ = send.send(baked);
                }
                crate::memory::workers_hand_back();
            });
            self.baking.insert(key, receive);
            return None;
        };
        // Without an answer it is not ready, or there is nothing to show.
        let (dims, rgba) = baking.try_recv().ok()?;
        self.baking.remove(&key);
        let id = self.next_image;
        self.next_image += 1;
        let b = Blueprint {
            image: Arc::new(abyssal_ui::UiImage {
                id,
                size: dims,
                rgba,
            }),
            container: size,
        };
        self.blueprints.insert(key, b.clone());
        Some(b)
    }

    /// The item finder's blip sprite: the mini map uses the sonar's ping
    /// circle texture (`status-monitor.md` §11.3), a fixed content path.
    fn ping_icon(&mut self) -> Option<Icon> {
        let sprite = abyssal_content::prefabs::SpriteDef {
            texture_raw: "Content/Items/Command/pingCircle.png".to_owned(),
            texture: None,
            source: [0.0; 4],
            origin: [0.5, 0.5],
            size: [1.0, 1.0],
            depth: 0.0,
            can_flip: [false; 2],
            flip: [false; 2],
            color: [255; 4],
        };
        self.icon(&sprite)
    }

    /// The sonar element sprites (§7.4): children with the sprite on the
    /// element itself.
    fn sonar_sprites(&mut self, el: &abyssal_xml::Element) -> SonarSprites {
        let get = |s: &mut Self, name: &str| {
            el.children
                .iter()
                .find(|c| c.is(name))
                .and_then(|c| s.element_sprite(c))
        };
        let mut buttons: [Option<Icon>; 3] = [None, None, None];
        for c in el.children.iter().filter(|c| c.is("directionalpingbutton")) {
            let i = c
                .attr("index")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if i < 3 {
                buttons[i] = self.element_sprite(c);
            }
        }
        SonarSprites {
            background: get(self, "screenbackground"),
            overlay: get(self, "screenoverlay"),
            ping: get(self, "pingcircle"),
            directional_ping: get(self, "directionalpingcircle"),
            directional_background: get(self, "directionalpingbackground"),
            directional_button: buttons,
            blip: get(self, "blip"),
            line: get(self, "linesprite"),
        }
    }

    /// The path distance shown for a marker at `to` beyond the sonar's
    /// `range`, from the cache or searched (`sonar-level-content.md` §8.8).
    fn marker_distance(
        &mut self,
        sim: &mut Simulation,
        key: MarkerKey,
        from: [f32; 2],
        to: [f32; 2],
        range: f32,
    ) -> Option<f32> {
        let straight = (to[0] - from[0]).hypot(to[1] - from[1]);
        if straight <= range {
            return None;
        }
        let now = sim.ticks() as f64 / 60.0;
        let cached = self
            .marker_distances
            .get(&key)
            .filter(|c| !c.stale(from, to, now));
        let c = match cached {
            Some(c) => *c,
            None => {
                let length = sim.waypoint_distance(from, to);
                // The original draws U(1, 5) s, U(4, 7) s without a path.
                let u = (now * 0.618).fract();
                let wait = if length.is_some() {
                    1.0 + 4.0 * u
                } else {
                    4.0 + 3.0 * u
                };
                let c = CachedDistance {
                    from,
                    to,
                    length,
                    deadline: now + wait,
                };
                self.marker_distances.insert(key, c);
                c
            }
        };
        Some(c.length.unwrap_or(straight))
    }

    /// The icon `wanted` of a sonar element (`sonar-level-content.md`
    /// §8.7).
    fn marker_icon(&mut self, sonar: &abyssal_xml::Element, wanted: &str) -> Option<Icon> {
        let el = sonar.children.iter().find(|c| {
            c.is("icon")
                && c.attr("identifier")
                    .is_some_and(|i| i.eq_ignore_ascii_case(wanted))
        })?;
        self.element_sprite(el)
    }

    /// The missions' markers (`sonar-level-content.md` §8.5).
    fn mission_markers(
        &mut self,
        sim: &mut Simulation,
        sonar: &abyssal_xml::Element,
        centre: [f32; 2],
        range: f32,
    ) -> Vec<abyssal_ui::hud::machines::SonarMarker> {
        let markers = sim.mission_markers().to_vec();
        let mut out = Vec::with_capacity(markers.len());
        for m in markers {
            out.push(abyssal_ui::hud::machines::SonarMarker {
                icon: self.marker_icon(sonar, &m.icon),
                position: m.position,
                inner_rim: !m.cave,
                label_on_hover: false,
                path_distance: self.marker_distance(
                    sim,
                    MarkerKey::Mission(m.key),
                    centre,
                    m.position,
                    range,
                ),
                label: m.label,
            });
        }
        out
    }

    /// The mineral scanner's markers (`sonar-level-content.md` §8.6).
    fn mineral_markers(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        sonar: &abyssal_xml::Element,
        so: &abyssal_sim::sim::SonarState,
        centre: [f32; 2],
    ) -> Vec<abyssal_ui::hud::machines::SonarMarker> {
        // The display's y points down.
        let sector = so
            .current_ping
            .and_then(|i| so.pings.get(i))
            .filter(|p| p.directional)
            .map(|p| [p.direction[0], -p.direction[1]]);
        let icon = self.marker_icon(sonar, "mineral");
        sim.mineral_clusters()
            .into_iter()
            .filter(|c| {
                let d = [c.centre[0] - centre[0], c.centre[1] - centre[1]];
                let far = d[0].hypot(d[1]);
                far <= so.range()
                    && sector.is_none_or(|s| {
                        // Matches original behaviour: half the sector of a
                        // directional ping is 15°.
                        far <= 0.0
                            || (d[0] * s[0] + d[1] * s[1]) / far >= 15.0f32.to_radians().cos()
                    })
            })
            .filter_map(|c| {
                let state = sim.item_draw_state(*c.items.first()?)?;
                Some(abyssal_ui::hud::machines::SonarMarker {
                    label: super::inventory::item_name(
                        prefabs.items.get(state.prefab)?,
                        &self.texts,
                    ),
                    icon: icon.clone(),
                    position: c.centre,
                    inner_rim: true,
                    label_on_hover: true,
                    path_distance: None,
                })
            })
            .collect()
    }

    /// The markers of other submarines (`machine-interfaces.md` §7.8) for a
    /// sonar in submarine `own` that belongs to `group`.
    fn submarine_markers(
        &mut self,
        sim: &mut Simulation,
        sonar: &abyssal_xml::Element,
        own: Option<usize>,
        group: &[usize],
        centre: [f32; 2],
        range: f32,
    ) -> Vec<abyssal_ui::hud::machines::SonarMarker> {
        let mut out = Vec::new();
        for s in sim.sonar_marked_subs(own, group) {
            let (Some(position), Some((name, linked))) = (
                sim.physics().submarine_world_position(s),
                self.sub_names.get(s).cloned(),
            ) else {
                continue;
            };
            out.push(abyssal_ui::hud::machines::SonarMarker {
                label: name,
                // Linked submarines are shuttles (the file's `Shuttle` tag is
                // not loaded).
                icon: self.marker_icon(sonar, if linked { "shuttle" } else { "submarine" }),
                position,
                inner_rim: true,
                label_on_hover: false,
                path_distance: self.marker_distance(
                    sim,
                    MarkerKey::Submarine(s),
                    centre,
                    position,
                    range,
                ),
            });
        }
        out
    }

    /// The start and end location markers (`sonar-level-content.md` §8.2)
    /// of a sonar with range `range` centred at `centre`.
    fn location_markers(
        &mut self,
        sim: &mut Simulation,
        sonar: &abyssal_xml::Element,
        centre: [f32; 2],
        range: f32,
    ) -> Vec<abyssal_ui::hud::machines::SonarMarker> {
        let Some(route) = sim.level_route() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (k, exit) in [route.start_exit, route.end_exit].into_iter().enumerate() {
            let end = self.ends[k].clone();
            let Some(name) = end.name.filter(|_| k == 0 || route.connection) else {
                continue;
            };
            let mut position = exit;
            let port = sim
                .docking_ports()
                .into_iter()
                .find(|p| p.sub.is_some() && p.sub == end.outpost && !p.docked);
            if let Some(p) = port.and_then(|p| sim.item_world_position(p.id)) {
                position[0] = p[0];
            }
            let label = if route.connection && end.entrance {
                self.texts
                    .text("sonarlabel.outpostentrance")
                    .map_or_else(|| name.clone(), |t| t.replace("[locationname]", &name))
            } else {
                name
            };
            let wanted = if end.outpost.is_some() {
                "outpost"
            } else {
                "location"
            };
            let icon = self.marker_icon(sonar, wanted);
            let key = MarkerKey::Location(k);
            let path_distance = self.marker_distance(sim, key, centre, position, range);
            out.push(abyssal_ui::hud::machines::SonarMarker {
                label,
                icon,
                position,
                inner_rim: false,
                label_on_hover: false,
                path_distance,
            });
        }
        out
    }

    /// The steering component (§6.3–§6.4).
    fn steering_model(&mut self, sim: &Simulation, item: EntityId, k: usize) -> Option<PanelKind> {
        let st = sim.steering(item)?;
        let powered = has_power(sim, item, k);
        let (descent, velocity, depth) = sub_motion(sim, item);
        Some(PanelKind::Steering(Box::new(SteeringModel {
            powered,
            disabled: sim.component_flag(item, "disablecontrols"),
            autopilot: st.autopilot(),
            maintain_pos: st.maintain_pos(),
            level_selected: [st.level_start_selected(), st.level_end_selected()],
            level_names: [self.ends[0].name.clone(), self.ends[1].name.clone()],
            outpost_level: sim.level_route().is_some_and(|r| !r.connection),
            zoom: sim.sonar(item).map_or(1.0, |s| s.zoom()),
            status: [descent, velocity, depth],
            ..docking_model(sim, item)
        })))
    }

    /// The sonar component (§7, §8), with the steering view of the same
    /// item on a nav terminal.
    #[allow(clippy::too_many_arguments)]
    fn sonar_model(
        &mut self,
        sim: &mut Simulation,
        prefabs: &MapPrefabs,
        item: EntityId,
        k: usize,
        prefab: usize,
        el: &abyssal_xml::Element,
        steering_el: Option<(usize, usize, &abyssal_xml::Element)>,
    ) -> Option<PanelKind> {
        let so = sim.sonar(item)?.clone();
        let range = so.range();
        if !self.sonar_sprites.contains_key(&prefab) {
            let s = self.sonar_sprites(el);
            self.sonar_sprites.insert(prefab, s);
        }
        let sprites = self.sonar_sprites.get(&prefab).cloned().unwrap_or_default();
        let world = sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(item)?;
        let sub = world.get::<abyssal_sim::sim::SubIndex>(e).map(|s| s.0);
        // With transducers the display belongs to their submarine (a
        // drone's terminal in the mother ship shows the drone's
        // surroundings).
        let shown = sim.sonar_frame(item)?;
        let steered = steered_sub(sim, item);
        let sub_pos = steered
            .and_then(|s| sim.physics().submarine_world_position(s))
            .unwrap_or(shown.centre);
        let signal = if so.use_transducers {
            so.transducers
                .iter()
                .map(|t| t.strength)
                .fold(0.0f32, f32::max)
        } else {
            1.0
        };
        let distortion = world
            .get::<abyssal_sim::sim::ItemCondition>(e)
            .map_or(0.0, |c| {
                if c.max > 0.0 {
                    (1.0 - c.value / c.max).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            });
        // `machine-interfaces.md` §7.1, `sonar.md` §13.5: a sonar item
        // with a body (handheld) centres on the item; inside a hull it
        // shows only that room, outside every sub's outline and the
        // level.
        let centre = shown.centre;
        // §13.5: a sonar that feels walls shows nothing but the room it is
        // in.
        let in_room = so.detect_submarine_walls && sim.item_hull_rect(item).is_some();
        // §7.1: in docking mode the view glides to the middle of the two
        // ports.
        let in_sub = sub.is_some() && !so.detect_submarine_walls;
        let docking = steering_el.and_then(|_| sim.docking_approach(item));
        let centre = if in_sub {
            let focus = docking.map_or([0.0; 2], |d| {
                [
                    (d.source[0] + d.target[0]) / 2.0 - centre[0],
                    (d.source[1] + d.target[1]) / 2.0 - centre[1],
                ]
            });
            let o = &mut self.display_offset;
            for k in 0..2 {
                o[k] += (focus[k] - o[k]) * 0.1;
            }
            [centre[0] + o[0], centre[1] + o[1]]
        } else {
            centre
        };
        let mut markers = Vec::new();
        if signal > 0.5 {
            markers = self.location_markers(sim, el, centre, range);
            markers.extend(self.mission_markers(sim, el, centre, range));
            let scans = so.has_mineral_scanner && so.use_mineral_scanner && so.active;
            if scans && (in_sub || !in_room) && has_power(sim, item, k) {
                markers.extend(self.mineral_markers(sim, prefabs, el, &so, centre));
            }
            markers.extend(self.submarine_markers(sim, el, sub, &shown.group, centre, range));
        }
        let ports = match sub.filter(|_| in_sub) {
            Some(own) => sim.sonar_ports(own),
            None => Vec::new(),
        };
        let ports = ports
            .into_iter()
            .map(|p| abyssal_ui::hud::machines::SonarPortView {
                position: p.position,
                size: p.size,
                horizontal: p.horizontal,
            })
            .collect();
        let docking = docking
            .filter(|_| in_sub)
            .map(|d| abyssal_ui::hud::machines::DockingView {
                source: d.source,
                target: d.target,
                tolerance: d.tolerance,
                threshold: d.threshold,
            });
        let sim = &*sim;
        let sub_outline = |s: usize| {
            let o = sim.physics().submarine_world_position(s)?;
            Some(
                sim.submarine_outline(s)?
                    .iter()
                    .map(|p| [p[0] * 100.0 + o[0], p[1] * 100.0 + o[1]])
                    .collect::<Vec<[f32; 2]>>(),
            )
        };
        // The connected subs' outlines (§7.4 step 6) when the sonar is in a
        // submarine and does not detect sub walls.
        let outlines = if in_sub {
            shown.group.iter().filter_map(|&s| sub_outline(s)).collect()
        } else {
            Vec::new()
        };
        let contacts = sim
            .sonar_sources()
            .into_iter()
            .filter(|_| !in_room)
            .map(|c| SonarContact {
                position: c.position,
                offset: c.offset,
                fade: c.fade,
                scale: c.scale,
                radius_check: c.radius_check,
            })
            .collect();
        // Explosions since the last frame (`sonar-level-content.md` §7).
        let now = sim.ticks();
        let explosions = sim
            .sonar_explosions_since(self.sonar_tick.min(now))
            .into_iter()
            .map(|x| (x.position, x.range, x.damaging, x.emp))
            .collect();
        self.sonar_tick = now;
        let pings: Vec<SonarPingView> = so.pings[..so.active_pings.min(so.pings.len())]
            .iter()
            .enumerate()
            .map(|(i, p)| SonarPingView {
                state: p.state,
                directional: p.directional,
                direction: p.direction,
                current: so.current_ping == Some(i),
            })
            .collect();
        let steering = steering_el.and_then(|(panel_k, sk, sel)| {
            let st = sim.steering(item)?;
            if !self.steering_sprites.contains_key(&prefab) {
                let s = [
                    self.element_sprite_child(sel, "steeringindicator"),
                    self.element_sprite_child(sel, "maintainposindicator"),
                    self.element_sprite_child(sel, "maintainposoriginindicator"),
                ];
                self.steering_sprites.insert(prefab, s);
            }
            // `sonar-level-content.md` §9: deeper than both crush depths
            // − 500 m in a level.
            let pressure = steered.and_then(|s| {
                let level = sim.level()?;
                let crush = *sim
                    .world()
                    .get_resource::<abyssal_sim::sim::sub_level::SubDepths>()?
                    .crush
                    .get(s)?;
                level.at_cosmetic_damage_depth(sub_pos[1], crush).then(|| {
                    abyssal_ui::hud::machines::PressureWarning {
                        damage_depth: level.at_damage_depth(sub_pos[1], crush),
                        crush_depth: crush,
                    }
                })
            });
            Some(SteeringView {
                powered: has_power(sim, item, sk),
                pressure,
                autopilot: st.autopilot(),
                maintain: st.position.filter(|_| st.maintain_pos()),
                destination: match st.destination() {
                    Destination::Maintain => None,
                    Destination::LevelStart => Some((LevelEnd::Start, self.ends[0].name.clone())),
                    Destination::LevelEnd => Some((LevelEnd::End, self.ends[1].name.clone())),
                },
                ice_spire: st.nav.ice_spire_warning,
                input: st.steering_input(),
                target_velocity: st.target_velocity(),
                sub_position: sub_pos,
                sprites: self
                    .steering_sprites
                    .get(&prefab)
                    .cloned()
                    .unwrap_or_default(),
                component: panel_k,
            })
        });
        let level = self.level.as_ref().filter(|_| !in_room);
        let lines = if pings.is_empty() {
            Vec::new()
        } else {
            let walls = &self.structures_on_sonar;
            sonar_echoes(sim, level, walls, item, centre, so.range() / so.zoom())
        };
        // What the ring of the passive sonar passes in this frame (§7.5).
        let ring = (now as f64 * abyssal_sim::sim::STEP).rem_euclid(1.0) as f32;
        let heard_before = self.passive_ring.insert(item, ring).unwrap_or(ring);
        let pinging = so.active && so.current_ping.is_some();
        let noises = if pinging || signal <= 0.0 {
            Vec::new()
        } else {
            let walls = &self.structures_on_sonar;
            sim.sonar_noises()
                .into_iter()
                .filter(|n| {
                    let d = (n.position[0] - centre[0]).hypot(n.position[1] - centre[1]);
                    d <= n.range * std::f32::consts::SQRT_2
                        && d > heard_before * range
                        && d <= ring * range
                })
                .map(|n| abyssal_ui::hud::machines::SonarNoiseView {
                    position: n.position,
                    range: n.range,
                    sector: n.sector,
                    lines: sonar_echoes(sim, level, walls, item, n.position, range),
                })
                .collect()
        };
        let objects = sim.sonar_objects(centre, range);
        let jammers = if pings.is_empty() {
            Vec::new()
        } else {
            let by_objects = objects.iter().filter(|o| o.disruption > 0.0).map(|o| {
                abyssal_ui::hud::machines::SonarJammerView {
                    position: o.position,
                    strength: o.disruption,
                    mask: o.disruption,
                    limited: false,
                }
            });
            let others = sim.sonar_jammers(centre, range).into_iter().map(|j| {
                abyssal_ui::hud::machines::SonarJammerView {
                    position: j.position,
                    strength: j.strength,
                    mask: j.mask,
                    limited: true,
                }
            });
            by_objects.chain(others).collect()
        };
        let currents = objects
            .iter()
            .flat_map(|o| &o.currents)
            .map(|c| abyssal_ui::hud::machines::SonarCurrentView {
                position: c.position,
                radius: c.radius,
                flow: c.flow,
                falloff: c.falloff,
                spores: c.spores,
            })
            .collect();
        let drift = sim.level().map_or(0.0, |l| {
            0.001 * ((-centre[0]).max(0.0) - (centre[0] - l.width).max(0.0))
        });
        let distant = sim
            .distant_creatures()
            .into_iter()
            .map(|c| abyssal_ui::hud::machines::SonarDistantView {
                position: c.position,
                mass: c.mass,
                range: c.range,
            })
            .collect();
        Some(PanelKind::Sonar(Box::new(SonarModel {
            powered: has_power(sim, item, k),
            active: so.active,
            zoom: so.zoom(),
            directional: so.directional,
            direction: so.direction,
            mineral_scanner: [so.has_mineral_scanner, so.use_mineral_scanner],
            pings,
            signal,
            range: so.range(),
            center: centre,
            distortion,
            outlines,
            contacts,
            sprites,
            ports,
            docking,
            markers,
            steering,
            explosions,
            lines,
            noises,
            jammers,
            currents,
            drift,
            distant,
            right_layout: el
                .attr("rightlayout")
                .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
                .unwrap_or(false),
        })))
    }

    fn element_sprite_child(&mut self, el: &abyssal_xml::Element, name: &str) -> Option<Icon> {
        let c = el.children.iter().find(|c| c.is(name))?;
        self.element_sprite(c)
    }

    /// The status monitor (`status-monitor.md`): the simulation's view plus
    /// names, icons and the item finder's data.
    fn monitor_model(
        &mut self,
        sim: &mut Simulation,
        item: EntityId,
        viewer: EntityId,
        prefabs: &MapPrefabs,
        dt: f32,
    ) -> Option<PanelKind> {
        let clock = self.started.elapsed().as_secs_f64();
        let v = sim.status_monitor_update(item, dt, clock, None)?;
        let _ = viewer;
        let text = |s: &Self, k: &str| s.texts.text(k);
        let hulls = v
            .hulls
            .iter()
            .map(|h| MonitorHull {
                rect: h.rect,
                name: text(self, &h.name)
                    .or_else(|| text(self, &format!("roomname.{}", h.name)))
                    .unwrap_or_else(|| h.name.clone()),
                wet: h.wet,
                oxygen: h.oxygen,
                water: h.water,
                fill_water: h.fill_water,
                breach: h.breach,
                linked: h.linked.clone(),
                distorted: h.distorted,
            })
            .collect();
        let name_of = |s: &Self, id: EntityId| {
            prefab_index(sim, id)
                .and_then(|p| prefabs.items.get(p))
                .map(|p| super::inventory::item_name(p, &s.texts))
                .unwrap_or_default()
        };
        let doors = v
            .doors
            .iter()
            .map(|d| MonitorDoor {
                rect: d.rect,
                name: name_of(self, d.id),
            })
            .collect();
        let mut devices = Vec::new();
        for d in &v.devices {
            let Some(p) = prefabs.items.get(d.prefab) else {
                continue;
            };
            let icon = p.upgrade_preview.clone().and_then(|s| self.icon(&s));
            devices.push(MonitorDevice {
                rect: d.rect,
                name: super::inventory::item_name(p, &self.texts),
                icon,
                durability: d.durability,
                battery: d.battery,
                junction: d.junction,
            });
        }
        // Item finder (§11.1): pickable items of the sub, outermost
        // container's position, not in a character inventory.
        let mut finder_items = Vec::new();
        if let Some(store) = sim.inventories() {
            let world = sim.world();
            let index = world.resource::<abyssal_sim::sim::EntityIndex>();
            let sub = index
                .get(item)
                .and_then(|e| world.get::<abyssal_sim::sim::SubIndex>(e))
                .map(|s| s.0);
            for (&id, &e) in &index.0 {
                let Some(p) = world.get::<abyssal_sim::sim::ItemRef>(e).map(|r| r.prefab) else {
                    continue;
                };
                let Some(prefab) = prefabs.items.get(p) else {
                    continue;
                };
                if prefab.inventory.pickables.is_empty() || prefab.wire.is_some() {
                    continue;
                }
                if store.owning_character_inventory(id).is_some() {
                    continue;
                }
                let root = store.root_container(id).unwrap_or(id);
                let Some(re) = index.get(root) else { continue };
                if world.get::<abyssal_sim::sim::SubIndex>(re).map(|s| s.0) != sub {
                    continue;
                }
                let Some(r) = world.get::<abyssal_sim::sim::LocalRect>(re) else {
                    continue;
                };
                let c = r.0.center();
                finder_items.push((super::inventory::item_name(prefab, &self.texts), c));
            }
        }
        if self.finder_entries.is_none() {
            let mut names: Vec<String> = prefabs
                .items
                .iter()
                .filter(|p| p.inventory_ui.icon.is_some() || p.sprite.is_some())
                .filter(|p| !p.inventory.pickables.is_empty())
                .map(|p| super::inventory::item_name(p, &self.texts))
                .collect();
            names.sort();
            names.dedup();
            self.finder_entries = Some(names);
        }
        let suggestions = self
            .finder_entries
            .as_ref()
            .map(|names| {
                names
                    .iter()
                    .map(|n| FinderEntry {
                        key: n.clone(),
                        name: n.clone(),
                        present: finder_items.iter().any(|(k, _)| k == n),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(PanelKind::Monitor(Box::new(MonitorModel {
            powered: v.powered,
            in_sub: v.in_sub,
            enable: v.enable,
            show_hull_integrity: v.show_hull_integrity,
            borders: v.borders,
            hulls,
            gaps: v
                .gaps
                .iter()
                .map(|g| MonitorGap {
                    rect: g.rect,
                    open: g.open,
                })
                .collect(),
            doors,
            devices,
            you_are_here: v.you_are_here,
            suggestions: Arc::new(suggestions),
            finder_items,
            blueprint: v.sub.and_then(|s| self.blueprint(item, s, v.borders)),
            ping: self.ping_icon(),
        })))
    }

    // ---- actions ----

    fn apply(
        &mut self,
        sim: &mut Simulation,
        controlled: EntityId,
        prefabs: &MapPrefabs,
        action: &MachineAction,
    ) {
        match *action {
            MachineAction::Reactor(item, a) => {
                self.apply_reactor(sim, controlled, prefabs, EntityId(item), a)
            }
            MachineAction::StartFabrication {
                item,
                recipe,
                amount,
            } => {
                let ok = sim.start_fabrication(EntityId(item), recipe, Some(controlled), amount);
                tracing::info!("fabrication of recipe {recipe} in {item}: started = {ok}");
                if let Some(f) = &mut self.fab {
                    f.timer = 0.0;
                }
            }
            MachineAction::CancelFabrication(item) => {
                sim.cancel_fabrication(EntityId(item));
                if let Some(f) = &mut self.fab {
                    f.timer = 0.0;
                }
            }
            MachineAction::Deconstruct(item, active) => {
                sim.set_deconstructor_active(EntityId(item), active, Some(controlled));
            }
            MachineAction::Uproot(item) => {
                sim.start_planter_work(controlled, EntityId(item), Work::PlantOrUproot);
            }
            MachineAction::EmptyPlanter(item) => {
                sim.start_planter_work(controlled, EntityId(item), Work::Empty);
            }
            MachineAction::PlanterTarget(item, percent) => {
                sim.set_planter_target(EntityId(item), percent);
            }
            MachineAction::PumpToggle(item) => {
                let id = EntityId(item);
                if let Some((comp, active)) = pump_component(sim, id) {
                    sim.power_mut().set_active(id, comp, !active);
                    if let Some(mut p) = sim.pump_mut(id) {
                        p.target_level = None;
                    }
                }
            }
            MachineAction::PumpFlow(item, v) => {
                if let Some(mut p) = sim.pump_mut(EntityId(item)) {
                    p.target_level = None;
                    p.set_flow(v);
                }
            }
            MachineAction::EngineForce(item, v) => {
                let user = sim
                    .world()
                    .get_resource::<abyssal_sim::sim::EntityIndex>()
                    .and_then(|i| i.get(controlled));
                if let Some(mut e) = sim.engine_mut(EntityId(item)) {
                    e.last_received = None;
                    e.target_force = v;
                    e.user = user;
                }
            }
            MachineAction::TerminalInput(item, ref text) => {
                sim.enter_terminal_text(EntityId(item), text);
            }
            MachineAction::MoveWindow(item, k, offset) => {
                let offset = PropertyValue::Point(offset);
                sim.edit_property(EntityId(item), Some(k), "GuiFrameOffset", &offset);
            }
            MachineAction::LockWindow(item, k, locked) => {
                let locked = PropertyValue::Bool(locked);
                sim.edit_property(EntityId(item), Some(k), "LockGuiFramePosition", &locked);
            }
            MachineAction::GunPanel(item, k, fire) => {
                sim.work_gun_panel(EntityId(item), k, fire, controlled);
            }
            MachineAction::GunPanelTurn(item, k, to) => {
                sim.turn_gun_panel(EntityId(item), k, to, controlled);
            }
            MachineAction::Furnish(item, _, offer) => {
                self.catalog.buy(EntityId(item), offer);
            }
            MachineAction::Launch(item, k) => {
                sim.launch(EntityId(item), k, controlled);
            }
            MachineAction::DeviceSound(item, k, which) => {
                self.device_sound(sim, prefabs, (EntityId(item), k), which);
            }
            MachineAction::InterfaceElement(item, k, ref state) => match state {
                None => {
                    sim.press_interface_button(EntityId(item), k);
                }
                Some(s) => {
                    sim.set_interface_tick_box(EntityId(item), k, s == "true");
                }
            },
            MachineAction::Sonar(item, k, a) => {
                let item = self.panel_item(item, k);
                if let Some(mut s) = sim.sonar_mut(item) {
                    match a {
                        SonarAction::Active(on) => s.active = on,
                        SonarAction::Zoom(z) => s.set_zoom(z),
                        SonarAction::Directional(on) => s.directional = on,
                        SonarAction::Direction(d) => s.direction = d,
                        SonarAction::MineralScanner(on) => s.use_mineral_scanner = on,
                    }
                }
            }
            MachineAction::Steering(item, k, a) => {
                let item = self.panel_item(item, k);
                self.apply_steering(sim, controlled, item, a);
            }
            MachineAction::Rewire { item, wire, target } => {
                self.apply_rewire(sim, controlled, EntityId(item), EntityId(wire), target);
            }
            MachineAction::CircuitBox(item, ref a) => {
                self.apply_box(sim, controlled, EntityId(item), a);
            }
            MachineAction::Repair {
                item,
                component,
                request,
            } => {
                self.apply_repair(sim, controlled, EntityId(item), component, request);
            }
            MachineAction::RechargeSpeed(item, v) => {
                let id = EntityId(item);
                let mut net = sim.power_mut();
                let comps: Vec<usize> = (0..32).collect();
                for c in comps {
                    if let Some(d) = net.device_of_mut(id, c)
                        && let Role::Battery(b) = &mut d.role
                    {
                        b.set_recharge_speed(v);
                        break;
                    }
                }
            }
        }
    }

    /// The item a panel component belongs to (linked items' components are
    /// offset by [`LINKED_COMPONENT_STRIDE`]).
    fn panel_item(&self, item: u16, k: usize) -> EntityId {
        self.panel_items
            .get(k / LINKED_COMPONENT_STRIDE)
            .copied()
            .unwrap_or(EntityId(item))
    }

    /// Steering controls (`engine-steering.md` §14 HUD rules).
    fn apply_steering(
        &mut self,
        sim: &mut Simulation,
        controlled: EntityId,
        item: EntityId,
        a: SteeringAction,
    ) {
        let user = sim
            .world()
            .get_resource::<abyssal_sim::sim::EntityIndex>()
            .and_then(|i| i.get(controlled));
        let sub_pos = {
            let world = sim.world();
            world
                .resource::<abyssal_sim::sim::EntityIndex>()
                .get(item)
                .and_then(|e| world.get::<abyssal_sim::sim::SubIndex>(e))
                .and_then(|s| sim.physics().submarine_world_position(s.0))
        };
        match a {
            SteeringAction::Autopilot(on) => {
                sim.set_autopilot(item, on);
            }
            SteeringAction::Destination(d) => {
                let d = match d {
                    SteeringDestination::Maintain => Destination::Maintain,
                    SteeringDestination::Level(LevelEnd::Start) => Destination::LevelStart,
                    SteeringDestination::Level(LevelEnd::End) => Destination::LevelEnd,
                };
                sim.select_destination(item, d, Some(controlled));
            }
            SteeringAction::Nudge(delta) => {
                if let (Some(p), Some(mut s)) = (sub_pos, sim.steering_mut(item)) {
                    s.nudge(delta, p);
                }
            }
            SteeringAction::Input(v) => {
                if let Some(mut s) = sim.steering_mut(item) {
                    s.set_steering_input(v);
                    s.user = user;
                }
            }
            SteeringAction::Position(p) => {
                if let Some(mut s) = sim.steering_mut(item) {
                    s.position = Some(p);
                    s.user = user;
                }
            }
            // The campaign may ask first (`view/campaign.rs`).
            SteeringAction::ToggleDocking => self.dock = Some(item),
            SteeringAction::Keys(delta, set_user) => {
                if let Some(mut s) = sim.steering_mut(item) {
                    let cur = s.steering_input();
                    s.set_steering_input([cur[0] + delta[0], cur[1] + delta[1]]);
                    if set_user {
                        s.user = user;
                    }
                }
            }
        }
    }

    fn apply_reactor(
        &mut self,
        sim: &mut Simulation,
        controlled: EntityId,
        prefabs: &MapPrefabs,
        item: EntityId,
        a: ReactorAction,
    ) {
        let pidx = prefab_index(sim, item);
        // Degree of success of the operator for the reactor's required
        // skills (`reactor.md` §2.3): mean of (level − required) mapped.
        let success = pidx
            .and_then(|p| prefabs.items.get(p))
            .and_then(|p| p.components.iter().find(|c| is_reactor(&c.name)))
            .map(|c| {
                let skills: Vec<(String, f32)> = c
                    .element
                    .children
                    .iter()
                    .filter(|x| x.is("requiredskill"))
                    .map(|x| {
                        (
                            x.attr("identifier").unwrap_or("").to_owned(),
                            x.attr("level")
                                .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
                                .unwrap_or(0.0),
                        )
                    })
                    .collect();
                if skills.is_empty() {
                    return 1.0;
                }
                let sum: f32 = skills
                    .iter()
                    .map(|(s, l)| sim.skill_level(controlled, s) - l)
                    .sum();
                (sum / skills.len() as f32 + 100.0) / 200.0
            })
            .unwrap_or(1.0);
        let position = sim.item_audio(item).map(|a| a.position);
        let Some(mut r) = sim.reactor_mut(item) else {
            return;
        };
        match a {
            ReactorAction::SetFission(v) => {
                r.target_fission_rate = v.clamp(0.0, 100.0);
                r.set_last_user(Some((success, true)));
            }
            ReactorAction::SetTurbine(v) => {
                r.target_turbine_output = v.clamp(0.0, 100.0);
                r.set_last_user(Some((success, true)));
            }
            ReactorAction::SetContainment(v) => {
                r.set_target_containment(v);
                r.set_last_user(Some((success, true)));
            }
            ReactorAction::SetAmplitude(v) | ReactorAction::SetOffset(v) => {
                let k = usize::from(matches!(a, ReactorAction::SetOffset(_)));
                if let Some(s) = &mut r.singular {
                    s.field.own[k] = v.clamp(if k == 1 { -1.0 } else { 0.0 }, 1.0);
                }
                r.set_last_user(Some((success, true)));
            }
            ReactorAction::TogglePower => {
                r.power_on = !r.power_on;
                r.set_last_user(Some((success, true)));
            }
            ReactorAction::ToggleAutoTemp => {
                r.auto_temp = !r.auto_temp;
                r.set_last_user(Some((success, true)));
            }
            ReactorAction::Boost(up) => {
                let before = r.boost().abs();
                r.press_boost(up);
                let after = r.boost().abs();
                // reactor.md §6: the sound plays when |b| crosses 22.5.
                if before <= 22.5
                    && after > 22.5
                    && let (Some(p), Some(pos)) = (pidx, position)
                    && let Some(sounds) = self.boost_sounds.get(&p)
                    && let Some(s) = &sounds[usize::from(!up)]
                {
                    self.sounds.push((s.clone(), pos));
                }
            }
            ReactorAction::KeepActive => {}
        }
    }
}

pub(super) fn prefab_index(sim: &Simulation, id: EntityId) -> Option<usize> {
    let world = sim.world();
    let e = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    world.get::<abyssal_sim::sim::ItemRef>(e).map(|r| r.prefab)
}

/// The component of a reactor.
pub(super) fn is_reactor(component: &str) -> bool {
    ["reactor", "singularityreactor"]
        .iter()
        .any(|n| component.eq_ignore_ascii_case(n))
}

/// How the window of a component behaves; where players have moved it in this round, it hangs.
fn window_props(
    sim: &Simulation,
    item: EntityId,
    component: usize,
    el: &abyssal_xml::Element,
) -> HudProps {
    let mut props = HudProps::parse(el, None);
    let (offset, locked) = sim.window_place(item, component);
    props.frame_offset = offset.unwrap_or(props.frame_offset);
    props.lock_position = locked.unwrap_or(props.lock_position);
    props
}

fn condition_of(sim: &Simulation, id: EntityId) -> Option<(f32, f32)> {
    let e = sim
        .world()
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    sim.world()
        .get::<abyssal_sim::sim::ItemCondition>(e)
        .map(|c| (c.value, c.max))
}

fn first_container(
    store: &abyssal_sim::sim::inventory::Inventories,
    item: EntityId,
) -> Option<InvId> {
    store
        .owned_by(item)
        .iter()
        .copied()
        .find(|&i| store.get(i).and_then(|x| x.container()).is_some())
}

fn pump_component(sim: &Simulation, id: EntityId) -> Option<(usize, bool)> {
    let comp = sim.pump(id)?.component;
    let active = sim
        .power()
        .device_of(id, comp)
        .is_some_and(|d| d.is_active());
    Some((comp, active))
}

fn pump_model(sim: &Simulation, item: EntityId, component: usize) -> Option<PanelKind> {
    let p = sim.pump(item)?;
    let net = sim.power();
    let d = net.device_of(item, component);
    let active = d.is_some_and(|d| d.is_active());
    let powered = d.is_some_and(|d| net.has_power(d)) && !p.disabled;
    Some(PanelKind::Pump(PumpModel {
        flow: p.flow_percentage,
        active,
        powered,
        auto_controlled: p.is_auto_controlled(),
        active_locked: p.active_lock > 0.0,
        speed_locked: p.speed_lock > 0.0,
    }))
}

fn engine_model(sim: &Simulation, item: EntityId, component: usize) -> Option<PanelKind> {
    let s = sim.engine(item)?;
    let net = sim.power();
    let d = net.device_of(item, component);
    Some(PanelKind::Engine(EngineModel {
        target_force: s.target_force,
        min_thrust: s.min_thrust(),
        powered: d.is_some_and(|d| d.is_active() && net.has_power(d)),
        locked: s.lock_timer > 0.0,
    }))
}

fn transfer_model(
    sim: &Simulation,
    item: EntityId,
    component: usize,
    relay: bool,
) -> Option<PanelKind> {
    let net = sim.power();
    let d = net.device_of(item, component)?;
    if !matches!(
        d.kind(),
        PoweredKind::Transfer | PoweredKind::Relay | PoweredKind::Distributor
    ) {
        return None;
    }
    let first = d.power_in.or_else(|| d.power_outs.first().copied());
    let grid = first.and_then(|c| net.connection_grid(c));
    let voltage = grid.map_or(0.0, |g| g.2);
    let transfer_load = match &d.role {
        Role::Transfer(t) | Role::Relay(t, _) | Role::Distributor(t, _) => t.transfer_load,
        _ => 0.0,
    };
    let (power, load) = if relay {
        let out_load = d
            .power_outs
            .first()
            .and_then(|&c| net.connection_grid(c))
            .map_or(0.0, |g| g.1);
        (
            if transfer_load < 0.0 {
                -transfer_load
            } else {
                0.0
            },
            out_load,
        )
    } else {
        let power = match grid {
            Some(g) => g.0,
            None if transfer_load < 0.0 => -transfer_load,
            None => 0.0,
        };
        let load = grid.map_or(transfer_load, |g| g.1).max(0.0);
        (power, load)
    };
    Some(PanelKind::Transfer(TransferModel {
        active: d.is_active(),
        voltage,
        power,
        load,
    }))
}

fn custom_model(sim: &Simulation, item: EntityId, component: usize) -> Option<PanelKind> {
    use abyssal_sim::sim::signals::logic::Logic;
    use abyssal_sim::sim::signals::panels::ElementKind;
    let parts = sim.signal_components(item)?;
    let c = parts.0.iter().find_map(|s| match &s.kind {
        Logic::CustomInterface(c) if s.component == component => Some(c),
        _ => None,
    })?;
    let net = sim.power();
    let elements = c
        .elements
        .iter()
        .map(|e| CustomElement {
            kind: match e.kind {
                ElementKind::Button => CustomElementKind::Button,
                ElementKind::TickBox => CustomElementKind::TickBox,
                ElementKind::TextBox | ElementKind::NumberInput => CustomElementKind::Text,
            },
            label: e.label.clone(),
            // §12.3: shown with a property name or a wired connection
            // (status effects of elements are not modelled).
            visible: e.property.is_some()
                || e.connection
                    .as_deref()
                    .is_some_and(|n| net.connection_wire_count(item, n) > 0),
            state: e.state,
            signal: e.signal.clone(),
        })
        .collect();
    Some(PanelKind::Custom(Box::new(CustomModel {
        elements,
        enabled: c.enabled,
    })))
}

fn battery_model(
    sim: &Simulation,
    item: EntityId,
    component: usize,
    el: &abyssal_xml::Element,
) -> Option<PanelKind> {
    let net = sim.power();
    let d = net.device_of(item, component)?;
    let Role::Battery(b) = &d.role else {
        return None;
    };
    let level = |n: &str| {
        el.attr(n)
            .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
            .unwrap_or(0.0)
    };
    Some(PanelKind::Battery(BatteryModel {
        consumption: d.curr_consumption,
        recharge_speed: b.recharge_speed(),
        max_recharge_speed: b.max_recharge_speed(),
        charge: b.charge(),
        capacity: b.effective_capacity(),
        warning: [
            level("rechargewarningindicatorlow"),
            level("rechargewarningindicatorhigh"),
        ],
    }))
}

/// Component indices of linked items' panels are offset by this per link
/// so they never collide with the selected item's.
pub const LINKED_COMPONENT_STRIDE: usize = 1000;

/// Whether component `k` of item `id` has power (`power.md` §5.2); a
/// component outside the power net has power.
fn has_power(sim: &Simulation, id: EntityId, k: usize) -> bool {
    let net = sim.power();
    net.device_of(id, k).is_none_or(|d| net.has_power(d))
}

/// The submarine a nav terminal steers: its own, or its transducers'.
fn steered_sub(sim: &Simulation, item: EntityId) -> Option<usize> {
    sim.steering(item)?.controlled_sub
}

/// What a ping of sonar `item` from `source` with range `range` can meet
/// (`sonar-level-content.md` §4.1 steps 1 to 3): submarines, those in
/// `structures` with all their walls, then the level's edges.
fn sonar_echoes(
    sim: &Simulation,
    level: Option<&Arc<abyssal_world::level::Level>>,
    structures: &HashSet<usize>,
    item: EntityId,
    source: [f32; 2],
    range: f32,
) -> Vec<SonarLine> {
    use abyssal_sim::sim::sonar_view::EchoKind;
    let walls = |s: &abyssal_sim::sim::sonar_view::StructureEcho| SonarLine {
        a: s.a,
        b: s.b,
        line_step: 50.0,
        z_step: 5.0,
        strength: Some(2.0),
        ..SonarLine::default()
    };
    // The room a sonar is in keeps to a noise's sector, other walls do not.
    let in_room = sim
        .sonar(item)
        .is_some_and(|s| s.detect_submarine_walls && sim.item_hull_rect(item).is_some());
    let submarines = sim
        .structure_echoes(item, source, range, structures)
        .into_iter()
        .map(|s| match s.kind {
            EchoKind::Outline => SonarLine {
                line_step: 200.0,
                z_step: 2.0,
                strength: Some(1.0),
                blur: if s.own { 500.0 } else { 0.0 },
                ..walls(&s)
            },
            EchoKind::Wall => SonarLine {
                everywhere: !in_room,
                ..walls(&s)
            },
            EchoKind::Door => SonarLine {
                echo: SonarEcho::Door,
                everywhere: true,
                ..walls(&s)
            },
        });
    let rock = level.into_iter().flat_map(|level| {
        let live = |i: usize| {
            let wall = level.extra_walls.get(i)?;
            if wall.body.is_static {
                return None;
            }
            let t = sim.level_body_transform(wall.body_id?)?;
            Some((
                abyssal_world::level::Vec2::new(t.position[0], t.position[1]),
                !t.enabled,
            ))
        };
        let q = abyssal_world::level::Vec2::new(source[0], source[1]);
        abyssal_world::level::sonar::sonar_lines(level, q, range, &live)
    });
    let rock = rock.map(|l| SonarLine {
        a: l.a,
        b: l.b,
        line_step: l.line_step,
        z_step: l.z_step,
        echo: if l.destructible {
            SonarEcho::Destructible
        } else {
            SonarEcho::Plain
        },
        ..SonarLine::default()
    });
    submarines.chain(rock).collect()
}

/// The status box values (§6.4): descent velocity and velocity (km/h) and
/// real-world depth (m; −world y ÷ 100 without a level) of the item's sub.
fn sub_motion(sim: &Simulation, item: EntityId) -> (f32, f32, f32) {
    let Some(sub) = steered_sub(sim, item) else {
        return (0.0, 0.0, -1000.0);
    };
    let v = sim.physics().submarine_velocity(sub);
    let p = sim
        .physics()
        .submarine_world_position(sub)
        .unwrap_or([0.0; 2]);
    let depth = sim.submarine_depth(sub).unwrap_or(-p[1] / 100.0);
    // Sim velocity is in m/s.
    (-v.y * 3.6, v.x * 3.6, depth)
}

/// In docking mode the autopilot's position to maintain moves with the
/// target submarine while the terminal's interface is open
/// (`engine-steering.md` §11).
fn follow_docking_target(sim: &mut Simulation, item: EntityId, k: usize, dt: f32) {
    let holding = sim
        .steering(item)
        .is_some_and(|s| s.autopilot() && s.position.is_some());
    if !holding || !has_power(sim, item, k) {
        return;
    }
    let Some(target) = sim.docking_assist(item).target_sub else {
        return;
    };
    let v = sim.physics().submarine_velocity(target);
    if let Some(mut s) = sim.steering_mut(item)
        && let Some(p) = &mut s.position
    {
        *p = [p[0] + v.x * 100.0 * dt, p[1] + v.y * 100.0 * dt];
    }
}

/// The docking box state of a nav terminal (`machine-interfaces.md` §6.4,
/// `engine-steering.md` §11).
fn docking_model(sim: &Simulation, item: EntityId) -> SteeringModel {
    let assist = sim.docking_assist(item);
    SteeringModel {
        docking_mode: assist.mode,
        docking_undock: assist.docked,
        ..SteeringModel::default()
    }
}
