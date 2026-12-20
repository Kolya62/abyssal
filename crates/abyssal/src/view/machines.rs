// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the machine interfaces: which interfaces
//! the controlled character's selected item shows (`interaction.md`
//! §14.2), their models built from the simulation and the prefabs, the
//! actions applied to the simulation, and the item sounds they trigger.
//! Rules: `docs/specs/machine-interfaces.md`, `docs/specs/fabricators.md`
//! §8–§9.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_content::round_sound::RoundSound;
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::fabricators::FabState as SimFabState;
use abyssal_sim::sim::inventory::InvId;
use abyssal_sim::sim::power::{PoweredKind, Role};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::inventory::{HudTexts, Icon, InvKey};
use abyssal_ui::hud::machines::{
    BatteryModel, Blueprint, CustomElement, CustomElementKind, CustomModel, DeconstructorModel,
    EngineModel, FabState, FabricatorModel, FinderEntry, FrameTexts, GuiFrameDef, HudProps,
    MachineAction, MachineHud, MachineInput, MachineKeys, MachineModel, MachineOutput,
    MonitorDevice, MonitorDoor, MonitorGap, MonitorHull, MonitorModel, PanelKind, PanelModel,
    PreviewEntry, PumpModel, ReactorAction, ReactorModel, ReactorSprites, RecipeState, RecipeView,
    RequirementView, TerminalModel, TransferModel,
};
use abyssal_ui::{Color, InputEvent, MouseButton, Rect, UiDrawList, UiResources};

/// Game texts of the active language.
struct Texts(TextStore);

impl HudTexts for Texts {
    fn text(&self, tag: &str) -> Option<String> {
        self.0.get(tag).map(abyssal_l10n::unescape)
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
    fab: Option<FabCache>,
    reactor_sprites: HashMap<usize, ReactorSprites>,
    boost_sounds: HashMap<usize, [Option<RoundSound>; 2]>,
    /// Item sounds to play: (sound, world position).
    sounds: Vec<(RoundSound, [f32; 2])>,
    /// Item finder suggestion names (built once).
    finder_entries: Option<Vec<String>>,
    /// Wall clock of the status monitor's stale reset.
    started: std::time::Instant,
    /// The static scene and the sub's world position it was built at
    /// (blueprint bake).
    scene: Option<(Arc<abyssal_render::world::WorldScene>, [f32; 2])>,
    /// Baked blueprints by monitor item and container size.
    blueprints: HashMap<(EntityId, u32, u32), Blueprint>,
    /// Decoded textures for the bake.
    bake_textures: super::blueprint::TextureCache,
    /// Next run-time image id.
    next_image: u64,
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
        let texts = Texts(TextStore::build(&content.text_files, &language));
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::new(content.styles.clone()),
            fonts: Arc::new(content.fonts.clone()),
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
            hud: MachineHud::new(resources, size)?,
            texts,
            language,
            install_root: content.install_root.clone(),
            resolver: CaseInsensitiveResolver::new(),
            sizes: HashMap::new(),
            frame_texts,
            input: InputState::default(),
            keys,
            model: None,
            fab: None,
            reactor_sprites: HashMap::new(),
            boost_sounds: HashMap::new(),
            sounds: Vec::new(),
            finder_entries: None,
            started: std::time::Instant::now(),
            scene: None,
            blueprints: HashMap::new(),
            bake_textures: super::blueprint::TextureCache::default(),
            next_image: 1,
        })
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        let focused = self.hud.ui().keyboard_focus().is_some();
        self.hud.event(ev);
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
                _ => {}
            },
            InputEvent::Key {
                key, pressed, code, ..
            } => {
                if *key == abyssal_ui::Key::Escape && *pressed && !focused {
                    i.escape = true;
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
    }

    /// Is an interface open?
    pub fn is_open(&self) -> bool {
        self.hud.is_open()
    }

    /// Containers drawn inside the interfaces.
    pub fn embedded(&self) -> Vec<(InvKey, Rect)> {
        self.hud.embedded()
    }

    /// The open frames.
    pub fn frames(&self) -> Vec<Rect> {
        self.hud.frames()
    }

    /// Item sounds the interfaces triggered (boost sounds).
    pub fn take_sounds(&mut self) -> Vec<(RoundSound, [f32; 2])> {
        std::mem::take(&mut self.sounds)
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
        };
        self.input.primary_down = false;
        self.input.secondary_clicked = false;
        self.input.escape = false;
        self.model = self.build_model(sim, controlled, prefabs, hud_area, dt);
        let out = self.hud.update(&input, self.model.as_ref(), &self.texts);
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
        out
    }

    /// Draws the frames (before the container slots).
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.hud.draw(list, self.model.as_ref());
    }

    /// Draws over the container slots.
    pub fn draw_overlays(
        &mut self,
        list: &mut UiDrawList,
        inventory: &mut super::inventory::InventoryView,
    ) {
        let slots = |inv: InvKey| inventory.embedded_slots(inv);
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

    /// Draws the tooltip layer.
    pub fn draw_tooltip(&mut self, list: &mut UiDrawList) {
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
        let source = s
            .attr("sourcerect")
            .map(|v| {
                v.split(',')
                    .filter_map(|x| abyssal_xml::values::parse_f32(x.trim()).ok())
                    .collect::<Vec<f32>>()
            })
            .filter(|v| v.len() >= 4)
            .map(|v| [v[0], v[1], v[2], v[3]])
            .or_else(|| size.map(|[w, h]| [0.0, 0.0, w, h]))?;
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

    #[allow(clippy::too_many_lines)]
    fn build_model(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        hud_area: Rect,
        dt: f32,
    ) -> Option<MachineModel> {
        let controlled = controlled?;
        let item = sim.interaction(controlled)?.selected?;
        let pidx = prefab_index(sim, item)?;
        let prefab = prefabs.items.get(pidx)?;
        let mut panels = Vec::new();
        for (k, def) in prefab.components.iter().enumerate() {
            let selectable = def
                .element
                .attr("canbeselected")
                .and_then(|v| abyssal_xml::values::parse_bool(v.trim()).ok())
                .unwrap_or(false);
            let Some(frame_el) = def.element.children.iter().find(|c| c.is("guiframe")) else {
                continue;
            };
            if !selectable {
                continue;
            }
            let frame = match GuiFrameDef::parse(frame_el) {
                Ok(f) => f,
                Err(e) => {
                    tracing::error!("{}: {e}", prefab.identifier);
                    continue;
                }
            };
            let props = HudProps::parse(&def.element, None);
            let kind = match def.name.to_ascii_lowercase().as_str() {
                "reactor" => self.reactor_model(sim, item, k, pidx, &def.element),
                "fabricator" => self.fabricator_model(sim, item, controlled, prefabs, dt),
                "deconstructor" => self.deconstructor_model(sim, item, prefabs),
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
                "minimap" => self.monitor_model(sim, item, controlled, prefabs, dt),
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
            self.fab = None;
            return None;
        }
        panels.sort_by_key(|(layer, _)| std::cmp::Reverse(*layer));
        let title = super::inventory::item_name(prefab, &self.texts);
        Some(MachineModel {
            item: item.0,
            title,
            panels: panels.into_iter().map(|(_, p)| p).collect(),
            hud_area,
            disallowed: Vec::new(),
            language: self.language.clone(),
            texts: self.frame_texts.clone(),
        })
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
                    unlocked: false,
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

    fn deconstructor_model(
        &mut self,
        sim: &Simulation,
        item: EntityId,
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
                tooltip: super::inventory::item_name(p, &self.texts),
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
        let info_text = if d.info_text.is_empty() {
            String::new()
        } else {
            self.texts
                .text(&d.info_text)
                .unwrap_or_else(|| d.info_text.clone())
        };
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
            button_text: text(self, &d.button_text),
            button_enabled: !items.is_empty(),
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

    /// The static scene the status monitor's blueprint is baked from.
    pub fn set_scene(&mut self, scene: Arc<abyssal_render::world::WorldScene>, origin: [f32; 2]) {
        self.scene = Some((scene, origin));
        self.blueprints.clear();
    }

    /// The blueprint of monitor `item` for its current container size
    /// (`status-monitor.md` §7.1), baked on first need. The size comes from
    /// the interface's last layout, so the first frame has none.
    fn blueprint(&mut self, item: EntityId, borders: [f32; 4]) -> Option<Blueprint> {
        let size = self
            .model
            .as_ref()
            .and_then(|m| self.hud.monitor_container(item.0, m))?;
        let key = (item, size[0] as u32, size[1] as u32);
        if let Some(b) = self.blueprints.get(&key) {
            return Some(b.clone());
        }
        let (scene, origin) = self.scene.as_ref()?;
        let started = std::time::Instant::now();
        let (dims, rgba) = super::blueprint::bake(
            &super::blueprint::BakeInput {
                scene,
                origin: *origin,
                borders,
                container: size,
            },
            &mut self.bake_textures,
        )?;
        tracing::debug!(
            "status monitor blueprint {}×{} baked in {:.0} ms",
            dims[0],
            dims[1],
            started.elapsed().as_secs_f64() * 1000.0
        );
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
            blueprint: self.blueprint(item, v.borders),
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
            MachineAction::InterfaceElement(item, k, ref state) => match state {
                None => {
                    sim.press_interface_button(EntityId(item), k);
                }
                Some(s) => {
                    sim.set_interface_tick_box(EntityId(item), k, s == "true");
                }
            },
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
            .and_then(|p| {
                p.components
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case("reactor"))
            })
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

fn prefab_index(sim: &Simulation, id: EntityId) -> Option<usize> {
    let world = sim.world();
    let e = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    world.get::<abyssal_sim::sim::ItemRef>(e).map(|r| r.prefab)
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
