// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the character HUD: the frame's model built
//! from the simulation, the content data the HUD draws (affliction icons,
//! limb figures, job icons, crosshairs), the Health key around the
//! interaction update, messages and progress bars from simulation events.
//! Rules: `docs/specs/character-hud.md`.

use abyssal_core::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::{InteractionLabels, Settings};
use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_content::characters::{CharacterPrefabs, LimbType};
use abyssal_content::jobs::{CrewContent, Team};
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::hud::{ProgressColors, ProgressKey, ProgressRequest};
use abyssal_sim::sim::interaction::{InteractionEvent, Tone};
use abyssal_sim::sim::medical::TreatmentRefusal;
use abyssal_sim::sim::misc_items::furnishing::PlacementView;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::sim::weapons::attack::HitKind;
use abyssal_sim::sim::{BodySnapshot, CharacterSnapshot, GameId};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::character::floating::{Floating, Notice};
use abyssal_ui::hud::character::window::WindowAction;
use abyssal_ui::hud::character::{
    BarKey, BarRequest, CarriedItem, CharHudInput, CharHudModel, CharHudOutput, CharacterHud,
    CrosshairModel, FocusCharacter, FocusItem, FocusLine, HealthKey, HudAffliction, HudCamera,
    HudHealth, HudLimb, HudLines, LabelItem, MoodIcon, OtherCharacter, SheetIcon, SprayModel,
    TreatmentItem, bar_slice_of,
};
use abyssal_ui::hud::inventory::{HudTexts, Icon};
use abyssal_ui::{
    Color, CursorKind, InputEvent, Key, MouseButton, Ui, UiDrawList, UiResources, UiSound,
};
use abyssal_xml::Element;

/// Game texts of the active language.
struct Texts(TextStore);

impl HudTexts for Texts {
    fn text(&self, tag: &str) -> Option<String> {
        // Pinned: the interface rebuilds its texts every frame (texts.md §3.2).
        self.0.get_pinned(tag).map(abyssal_l10n::unescape)
    }
}

/// Display name of a binding (`key-bindings.md` §6).
pub fn binding_name(value: &str, texts: &dyn HudTexts) -> String {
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

/// Replaces `[InputType]` and `[InputType.X]` placeholders (case-insensitive)
/// by the bound keys' display names (`texts.md` §4).
pub fn resolve_inputs(text: &str, name_of: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let close = after.find(']');
        let nested = after.find('[');
        match close {
            Some(close) if nested.is_none_or(|n| n > close) => {
                let inner = &after[..close];
                let key = inner
                    .strip_prefix("InputType.")
                    .or_else(|| inner.strip_prefix("inputtype."))
                    .unwrap_or(inner);
                match name_of(key) {
                    Some(name) => out.push_str(&name),
                    None => {
                        out.push('[');
                        out.push_str(inner);
                        out.push(']');
                    }
                }
                rest = &after[close + 1..];
            }
            _ => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Resolves the `texture` of a sprite element (install path).
fn sprite_icon(
    el: &Element,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    sizes: &mut HashMap<PathBuf, Option<[f32; 2]>>,
) -> Option<Icon> {
    let raw = el.attr("texture")?.trim();
    let path = resolve(raw)?;
    let size = *sizes.entry(path.clone()).or_insert_with(|| {
        image::image_dimensions(&path)
            .ok()
            .map(|(w, h)| [w as f32, h as f32])
    });
    let source = super::crew::icon_source(el, size)?;
    let origin = el
        .attr("origin")
        .and_then(|v| {
            let p: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            (p.len() == 2).then(|| [p[0], p[1]])
        })
        .unwrap_or([0.5, 0.5]);
    Some(Icon {
        texture: Arc::from(path.as_path()),
        source,
        origin,
    })
}

fn parse_rect(v: &str) -> Option<[f32; 4]> {
    let p: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    (p.len() == 4).then(|| [p[0], p[1], p[2], p[3]])
}

fn attr_f32(el: &Element, name: &str) -> Option<f32> {
    el.attr(name).and_then(|v| v.trim().parse().ok())
}

/// The health window data of a species (`<health>`, §19).
#[derive(Debug, Clone, Default)]
struct SpeciesUi {
    limbs: Vec<HudLimb>,
    silhouette: Option<SheetIcon>,
    extra: Option<SheetIcon>,
    /// The limb health of each prosthetic slot type.
    prosthetic: Vec<(u32, usize)>,
    /// Limb health of each ragdoll limb (`healthindex`).
    limb_health: Vec<usize>,
}

fn species_ui(
    prefab_el: &Element,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    sizes: &mut HashMap<PathBuf, Option<[f32; 2]>>,
) -> SpeciesUi {
    let Some(health) = prefab_el.children_named("health").next() else {
        return SpeciesUi::default();
    };
    let mut sheet = |el: &Element| {
        let icon = sprite_icon(el, resolve, sizes)?;
        let n = |a: &str| {
            el.attr(a)
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(1)
                .max(1)
        };
        Some(SheetIcon {
            icon,
            columns: n("columns"),
            rows: n("rows"),
        })
    };
    let silhouette = health
        .children_named("meduisilhouette")
        .next()
        .or_else(|| health.children_named("sprite").next())
        .and_then(&mut sheet);
    let extra = health.children_named("meduiextra").next().and_then(sheet);
    let limbs = health
        .children_named("limb")
        .map(|l| {
            let sprite_el = l.children_named("sprite").next();
            let sprite = sprite_el.and_then(|s| sprite_icon(s, resolve, sizes));
            let area = sprite_el
                .and_then(|s| s.attr("highlightarea"))
                .and_then(parse_rect)
                .or_else(|| {
                    sprite
                        .as_ref()
                        .map(|s| [0.0, 0.0, s.source[2], s.source[3]])
                })
                .unwrap_or([0.0; 4]);
            let highlight = l
                .children_named("highlightsprite")
                .next()
                .and_then(|s| sprite_icon(s, resolve, sizes));
            HudLimb {
                name: l.attr("name").unwrap_or("").trim().to_owned(),
                sprite,
                highlight,
                area,
                all_severed: false,
                lost: false,
            }
        })
        .collect();
    SpeciesUi {
        limbs,
        silhouette,
        extra,
        prosthetic: Vec::new(),
        limb_health: Vec::new(),
    }
}

/// The operated turret's aim (`turrets.md` §13 crosshair).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TurretAim {
    /// The turret's prefab.
    pub prefab: usize,
    /// Barrel pivot (simulation world px).
    pub pivot: [f32; 2],
    /// Barrel rotation (rad, clockwise, `turrets.md` §3.1).
    pub rotation: f32,
    /// Dimmed: reloading, not charged or at the projectile limit.
    pub dimmed: bool,
}

/// A crosshair look of a ranged weapon prefab (§13.3).
#[derive(Debug, Clone, Default)]
struct CrosshairLook {
    crosshair: Option<Icon>,
    pointer: Option<Icon>,
    scale: f32,
}

/// The `<Crosshair>` and `<CrosshairPointer>` sprites and `crosshairscale`
/// of a component element (§13.3).
fn crosshair_look(
    el: &Element,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    sizes: &mut HashMap<PathBuf, Option<[f32; 2]>>,
) -> CrosshairLook {
    CrosshairLook {
        crosshair: el
            .children_named("crosshair")
            .next()
            .and_then(|s| sprite_icon(s, resolve, sizes)),
        pointer: el
            .children_named("crosshairpointer")
            .next()
            .and_then(|s| sprite_icon(s, resolve, sizes)),
        scale: attr_f32(el, "crosshairscale").unwrap_or(1.0),
    }
}

/// Where a crosshair aims (§13.3 HUD update inputs): the barrel in the
/// drawn frame (simulation world minus the drift), the body rotation (rad,
/// counter-clockwise, y up), the spread (rad) and the reload dimming.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CrosshairAim {
    barrel: [f32; 2],
    rotation: f32,
    spread: f32,
    reloading: bool,
}

/// A held ranged weapon's crosshair aim as the simulation has it now.
fn gun_crosshair_aim(
    sim: &Simulation,
    gun: EntityId,
    reloading: bool,
    drift: [f32; 2],
) -> Option<CrosshairAim> {
    let a = sim.ranged_aim(gun)?;
    Some(CrosshairAim {
        barrel: [a.barrel[0] - drift[0], a.barrel[1] - drift[1]],
        rotation: a.rotation,
        spread: a.spread,
        reloading,
    })
}

/// An operated turret's crosshair aim (`turrets.md` §13: along the barrel,
/// no spread).
fn turret_crosshair_aim(t: &TurretAim, drift: [f32; 2]) -> CrosshairAim {
    CrosshairAim {
        barrel: [t.pivot[0] - drift[0], t.pivot[1] - drift[1]],
        rotation: -t.rotation,
        spread: 0.0,
        reloading: t.dimmed,
    }
}

/// The crosshair model of a look and an aim; `turret`: the pointer keeps
/// the crosshair's scale (`turrets.md` §13).
fn crosshair_model(
    look: &CrosshairLook,
    aim: CrosshairAim,
    active: bool,
    turret: bool,
) -> CrosshairModel {
    CrosshairModel {
        crosshair: look.crosshair.clone(),
        pointer: look.pointer.clone(),
        scale: look.scale,
        barrel: aim.barrel,
        rotation: aim.rotation,
        spread: aim.spread,
        reloading: aim.reloading,
        active,
        pointer_at_cursor_scale: turret,
    }
}

/// Moves a crosshair model to a newer aim (the frame placement).
fn aim_crosshair(c: &mut CrosshairModel, aim: CrosshairAim) {
    c.barrel = aim.barrel;
    c.rotation = aim.rotation;
    c.spread = aim.spread;
    c.reloading = aim.reloading;
}

/// Mouse and keys between frames.
#[derive(Debug, Default)]
struct InputState {
    mouse: [f32; 2],
    primary_down: bool,
    primary_clicked: bool,
    primary: bool,
    secondary: bool,
    secondary_clicked: bool,
    escape: bool,
    held: Vec<String>,
}

/// The character HUD of the submarine view.
pub struct HudView {
    ui: Ui,
    hud: CharacterHud,
    texts: Texts,
    resolve: Box<super::screen_effects::ContentResolve>,
    sizes: HashMap<PathBuf, Option<[f32; 2]>>,
    reg: Arc<AfflictionPrefabs>,
    icons: Arc<HashMap<usize, Icon>>,
    species: HashMap<String, SpeciesUi>,
    jobs: HashMap<String, Option<Icon>>,
    crosshairs: HashMap<usize, CrosshairLook>,
    /// The turret the controlled character operates (its crosshair,
    /// `turrets.md` §13), set by the view before each tick.
    turret_aim: Option<TurretAim>,
    /// Messages above characters.
    floating: Floating,
    treatment_items: HashMap<String, TreatmentItem>,
    crew: Arc<CrewContent>,
    bindings: HashMap<String, String>,
    labels_mode: InteractionLabels,
    /// Whose damaged characters show a health bar.
    enemy_bars: abyssal_config::EnemyHealthBars,
    labels_key: String,
    contextual_key: String,
    aim_key: String,
    lines: HudLines,
    input: InputState,
    model: CharHudModel,
    hud_scale: f32,
    inventory_scale: f32,
    /// The selected character before the tick and whether the Health key
    /// went to the interaction update.
    pending: Option<(Option<EntityId>, bool)>,
    out: CharHudOutput,
    /// The client treatment cooldown runs until then
    /// (`medical-treatment.md` §2.1 step 3: 0.5 s wall clock).
    treatment_cooldown: Option<std::time::Instant>,
    /// Status HUDs of equipped items (`character-hud.md` §13.6).
    status: super::status_hud::StatusHud,
    /// The planter the goggles tell about, and what.
    plant: Option<(EntityId, abyssal_ui::hud::character::plant_info::PlantInfo)>,
    /// The link tool in hand.
    link_tool: super::link_tool::LinkTool,
    /// What the player aims to put up, and the keys for that.
    placing: Option<(PlacementView, String)>,
    /// Species thermal goggles do not see, lower case.
    no_heat: HashSet<String>,
}

/// Messages about required items and machines are in a red of their own, not
/// in the style's (`character-hud.md` §10.5).
// Matches original behaviour: pure red.
const PURE_RED: Color = Color::rgba(255, 0, 0, 255);

/// The client treatment cooldown (`medical-treatment.md` §8).
// Matches original behaviour: 0.5 s of wall-clock time.
const TREATMENT_COOLDOWN: std::time::Duration = std::time::Duration::from_millis(500);

impl HudView {
    /// Tells the player what a husk infection does (`afflictions.md` §7.2
    /// "Messages"); returns the sounds to play.
    pub fn husk_messages(
        &mut self,
        sim: &Simulation,
        events: &[abyssal_sim::sim::characters::health::HealthEvent],
        controlled: Option<EntityId>,
    ) -> Vec<UiSound> {
        use abyssal_sim::sim::characters::health::{HealthEvent, HuskStage};
        let mut sounds = Vec::new();
        for e in events {
            let HealthEvent::HuskMessage { character, stage } = e else {
                continue;
            };
            if Some(*character) != controlled {
                continue;
            }
            let line = match stage {
                HuskStage::Dormant => self.text_or_raw("HuskDormant"),
                HuskStage::Transition => self.text_or_raw("HuskCantSpeak"),
                HuskStage::Active if sim.has_appendage(*character) => {
                    let key = self.bindings.get("attack").cloned().unwrap_or_default();
                    self.text_or_raw("HuskActivate").replace("[Attack]", &key)
                }
                _ => continue,
            };
            let red = self.named("gui.Red", Color::rgba(255, 0, 0, 255));
            sounds.extend(self.hud.message(&line, red));
        }
        sounds
    }

    /// Builds the HUD with the install's styles, fonts, texts and the
    /// affliction and job data.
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
            language,
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let ui = Ui::new(resources, size)?;
        let slice = bar_slice_of(&ui, "CharacterHealthBar");
        let hud = CharacterHud::new(size.0, size.1, g.hud_scale, g.inventory_scale, slice);
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let resolve: Box<super::screen_effects::ContentResolve> =
            Box::new(move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path));
        let reg = Arc::clone(&content.characters.afflictions);
        let mut sizes = HashMap::default();
        let mut icons = HashMap::default();
        for (k, p) in reg.prefabs.iter().enumerate() {
            if let Some(el) = &p.icon
                && let Some(icon) = sprite_icon(el, &*resolve, &mut sizes)
            {
                icons.insert(k, icon);
            }
        }
        // Treatment candidates: every item a suitable treatment names.
        let mut treatment_items = HashMap::default();
        for p in &reg.prefabs {
            for (item, _) in &p.treatments {
                let key = item.to_ascii_lowercase();
                if treatment_items.contains_key(&key) {
                    continue;
                }
                if let Some(prefab) = content
                    .prefabs
                    .items
                    .iter()
                    .find(|i| i.identifier.eq_ignore_ascii_case(item))
                {
                    let look = treatment_look(prefab, &texts, &*resolve, &mut sizes);
                    treatment_items.insert(key, look);
                }
            }
        }
        let controls = &settings.controls;
        let mut bindings = HashMap::default();
        for (name, _, _) in abyssal_config::keys::INPUT_TYPES {
            bindings.insert(
                name.to_ascii_lowercase(),
                binding_name(&controls.binding(name), &texts),
            );
        }
        let name_of = |k: &str| bindings.get(&k.to_ascii_lowercase()).cloned();
        let key_text = |tag: &str, input: &str| {
            texts
                .text(tag)
                .map(|t| t.replace("[key]", &name_of(input).unwrap_or_default()))
                .map(|t| t.replace("[Key]", &name_of(input).unwrap_or_default()))
                .unwrap_or_default()
        };
        let lines = HudLines {
            contextual: texts
                .text("itemmsgcontextualorders")
                .map(|t| resolve_inputs(&t, &name_of))
                .unwrap_or_default(),
            more: texts
                .text("itemmsg.morreoptionsavailable")
                .unwrap_or_default(),
            health_tooltip: key_text("hudbutton.healthinterface", "health"),
            play_hint: key_text("PlayHint", "use"),
            grab_hint: key_text("GrabHint", "grab"),
            heal_hint: key_text("HealHint", "health"),
            primary_mouse: binding_name("PrimaryMouse", &texts),
            pressure_warning: texts.text("PressureHUDWarning").unwrap_or_default(),
            oxygen_warning: texts.text("OxygenHUDWarning").unwrap_or_default(),
        };
        Ok(Self {
            ui,
            hud,
            texts,
            resolve,
            sizes,
            reg,
            icons: Arc::new(icons),
            species: HashMap::default(),
            jobs: HashMap::default(),
            crosshairs: HashMap::default(),
            turret_aim: None,
            floating: Floating::default(),
            treatment_items,
            crew: Arc::clone(&content.crew),
            bindings,
            labels_mode: settings.gameplay.interaction_labels,
            enemy_bars: settings.gameplay.show_enemy_health_bars,
            labels_key: controls.binding("ShowInteractionLabels"),
            contextual_key: controls.binding("ContextualCommand"),
            aim_key: controls.binding("Aim"),
            lines,
            input: InputState::default(),
            model: CharHudModel::default(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            pending: None,
            out: CharHudOutput::default(),
            treatment_cooldown: None,
            status: super::status_hud::StatusHud::default(),
            link_tool: super::link_tool::LinkTool::default(),
            placing: None,
            plant: None,
            no_heat: content
                .characters
                .species
                .iter()
                .filter(|p| p.params.hide_in_thermal)
                .map(|p| p.identifier.to_lowercase())
                .collect(),
        })
    }

    /// Only the cursor position, while another screen (the open tab menu)
    /// takes the mouse: the HUD's widgets get no hover, but the cursor it
    /// draws still follows the pointer.
    pub fn track_cursor(&mut self, p: [f32; 2]) {
        self.input.mouse = p;
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        self.ui.input(ev);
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
                key, pressed, code, ..
            } => {
                if *key == Key::Escape && *pressed {
                    i.escape = true;
                }
                if let Some(code) = code {
                    i.held.retain(|k| k != code);
                    if *pressed {
                        i.held.push(code.clone());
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

    fn held(&self, binding: &str) -> bool {
        match binding {
            b if b.eq_ignore_ascii_case("None") => false,
            b if b.eq_ignore_ascii_case("PrimaryMouse") => self.input.primary,
            b if b.eq_ignore_ascii_case("SecondaryMouse") => self.input.secondary,
            b => self.input.held.iter().any(|k| k.eq_ignore_ascii_case(b)),
        }
    }

    /// Label mode: `ShowInteractionLabels` held (`interaction.md` §2.2
    /// step 5).
    pub fn label_mode(&self) -> bool {
        self.held(&self.labels_key)
    }

    /// The label under the cursor (label-mode focus).
    pub fn label_focus(&self) -> Option<EntityId> {
        self.hud.label_focus().map(EntityId)
    }

    /// A health window is open (inventory Right layout).
    pub fn window_open(&self) -> bool {
        self.hud.window_open()
    }

    /// Closes the health window (Escape); true when one was open.
    pub fn close_window(&mut self, sim: &mut Simulation, controlled: Option<EntityId>) -> bool {
        if !self.hud.window_open() {
            return false;
        }
        if self.hud.close_window(controlled.map(|c| c.0))
            && let Some(c) = controlled
        {
            sim.set_selected_character(c, None);
        }
        true
    }

    /// The Health binding hit this frame, before the ticks (§7.1). Returns
    /// true when the HUD consumed it (the interaction update must not see
    /// it).
    pub fn health_key(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        hit: bool,
    ) -> bool {
        let previous = controlled
            .and_then(|c| sim.interaction(c))
            .and_then(|v| v.selected_character);
        if !hit {
            self.pending = Some((previous, false));
            return false;
        }
        let Some(c) = controlled else {
            return false;
        };
        match self.hud.health_key(&self.model) {
            HealthKey::Pass => {
                self.pending = Some((previous, true));
                false
            }
            HealthKey::Closed { deselect } => {
                if deselect {
                    sim.set_selected_character(c, None);
                }
                self.pending = Some((None, false));
                true
            }
            HealthKey::OpenedOwn => {
                sim.select_item(c, None);
                self.pending = Some((previous, false));
                true
            }
        }
    }

    /// After a simulation tick: interaction results (windows of selected
    /// characters, messages), progress bars and HUD timers (§4.1).
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        weapon_events: &[WeaponEvent],
        interaction_events: &[InteractionEvent],
        attacked: bool,
        sounds: &mut Vec<UiSound>,
        drift: [f32; 2],
    ) {
        let dt = abyssal_sim::sim::STEP as f32;
        let selected = controlled
            .and_then(|c| sim.interaction(c))
            .and_then(|v| v.selected_character);
        if let Some((previous, passed)) = self.pending.take() {
            let uses = selected
                .and_then(|s| sim.character_health(s))
                .is_some_and(|h| h.params.use_health_window);
            self.hud.after_interaction(
                controlled.map(|c| c.0),
                selected.map(|s| s.0),
                previous.map(|s| s.0),
                passed,
                uses,
            );
        } else {
            self.hud.after_interaction(
                controlled.map(|c| c.0),
                selected.map(|s| s.0),
                selected.map(|s| s.0),
                false,
                false,
            );
        }
        let red = self
            .ui
            .resources()
            .styles
            .color("gui.Red")
            .unwrap_or(Color::rgba(255, 0, 0, 255));
        // Messages from the interaction (§10.5): missing items, skills.
        for e in interaction_events {
            match e {
                InteractionEvent::Taken { character, .. }
                    if sim.world().get::<GameId>(*character).map(|g| g.0) == controlled =>
                {
                    sounds.push(UiSound::PickItem);
                }
                InteractionEvent::Refused {
                    character, notice, ..
                } if sim.world().get::<GameId>(*character).map(|g| g.0) == controlled => {
                    let text = self.text_or_raw(&notice.text);
                    let color = match notice.tone {
                        Tone::Styled => red,
                        Tone::Plain | Tone::PickFail => PURE_RED,
                    };
                    let sound = self.hud.message(&text, color);
                    sounds.extend(match notice.tone {
                        Tone::PickFail => Some(UiSound::PickItemFail),
                        Tone::Plain | Tone::Styled => sound,
                    });
                }
                InteractionEvent::InsufficientSkills {
                    character,
                    skill,
                    level,
                } if sim.world().get::<GameId>(*character).map(|g| g.0) == controlled => {
                    let skill_name = self
                        .texts
                        .text(&format!("SkillName.{skill}"))
                        .unwrap_or_else(|| skill.clone());
                    if let Some(t) = self.texts.text("InsufficientSkills") {
                        let t = t
                            .replace("[requiredskill]", &skill_name)
                            .replace("[requiredlevel]", &level.to_string());
                        if let Some(s) = self.hud.message(&t, red) {
                            sounds.push(s);
                        }
                    }
                }
                _ => {}
            }
        }
        for e in weapon_events {
            let WeaponEvent::AttachRefused {
                user,
                attached,
                limit,
                bounds,
            } = e
            else {
                continue;
            };
            if Some(*user) != controlled {
                continue;
            }
            use abyssal_sim::sim::weapons::hold::attach::Bounds as B;
            let key = match bounds {
                None => "itemmsgcannotattachotherteam",
                Some(B::Talent) if *limit == 0 => "itemmsgrequiretraining",
                Some(B::Talent | B::Submarine) => "itemmsgtotalnumberlimited",
                Some(B::Outpost) => "itemmsgtotalnumberlimitedoutpost",
                Some(B::Module) => "toomanyattachedinmodule",
                Some(B::Hull) => "toomanyattachedinhull",
            };
            let mut line = self.text_or_raw(key);
            let counts = !key.ends_with("training") && bounds.is_some();
            if counts {
                line.push_str(&format!(" ({attached}/{limit})"));
            }
            sounds.extend(self.hud.message(&line, PURE_RED));
        }
        // Progress bars (§10.4).
        let lookup = |k: &str| self.texts.text(k);
        let health_low = self.named("HealthBarColorLow", Color::rgba(255, 0, 0, 255));
        let health_high = self.named("HealthBarColorHigh", Color::rgba(78, 114, 88, 255));
        let green = self.named("gui.Green", Color::rgba(0, 255, 0, 255));
        // §10.4 "Position frame": requests come in simulation world
        // coordinates; the HUD draws in the viewer's drawn frame (minus the
        // drift); a new bar's parent is C's current sub.
        let draw = |p: [f32; 2]| [p[0] - drift[0], p[1] - drift[1]];
        let subs = sub_draw_positions(sim, drift);
        let parent = controlled
            .and_then(|c| sim.character(c))
            .and_then(|(_, rd)| rd.sub);
        let mut requests = Vec::new();
        for r in sim.take_progress_requests() {
            if Some(r.character) != controlled {
                continue;
            }
            let mut b = self.bar_of(&r, red, green, health_low, health_high);
            b.position = draw(b.position);
            requests.push(b);
        }
        if let Some(c) = controlled {
            // The timed pick (`interaction.md` §11.2).
            if let Some((item, progress)) = sim.interaction(c).and_then(|v| v.picking)
                && let Some((rect, _)) = sim.item_interaction_rects(item)
            {
                let prefab = prefab_of(sim, item).and_then(|p| prefabs.items.get(p));
                let key = prefab.map(|p| picking_text(p, sim, item));
                requests.push(BarRequest {
                    key: BarKey::Entity(item.0),
                    position: draw(rect_center(rect)),
                    parent: None,
                    progress,
                    empty: red,
                    full: green,
                    text_key: key,
                    size: [100.0, 20.0],
                });
            }
            // Item health bars from weapon hits (§10.4).
            for e in weapon_events {
                if let WeaponEvent::Impact {
                    target: HitKind::Item(item),
                    user,
                    ..
                } = e
                    && *user == Some(c)
                    && let Some(p) = prefab_of(sim, *item).and_then(|p| prefabs.items.get(p))
                    && item_flag(p, "showhealthbar", true)
                    && let Some((rect, _)) = sim.item_interaction_rects(*item)
                {
                    let cond = condition(sim, *item);
                    let name = item_flag(p, "shownameinhealthbar", false)
                        .then(|| crate::view::inventory::item_name(p, &self.texts));
                    requests.push(BarRequest {
                        key: BarKey::Entity(item.0),
                        position: draw(rect_center(rect)),
                        parent: None,
                        progress: cond,
                        empty: health_low,
                        full: health_high,
                        text_key: name,
                        size: [100.0, 20.0],
                    });
                }
            }
        }
        for mut r in requests {
            r.parent = parent;
            self.hud.request_bar(r, &lookup, &subs);
        }
        self.hud
            .tick(&self.ui, &self.model, &self.texts, attacked, dt);
    }

    fn named(&self, name: &str, fallback: Color) -> Color {
        self.ui.resources().styles.color(name).unwrap_or(fallback)
    }

    /// Shows a text of the game as a red message without a sound.
    pub fn complain(&mut self, key: &str) {
        let red = self.named("gui.Red", Color::rgba(245, 105, 105, 255));
        let line = self.text_or_raw(key);
        let _ = self.hud.message(&line, red);
    }

    /// Tells why a treatment did not work (`medical-treatment.md` §2.2);
    /// returns the sound to play.
    pub fn treatment_refused(&mut self, why: TreatmentRefusal) -> Option<UiSound> {
        let line = match why {
            TreatmentRefusal::Hands { required: 0 | 1 } => {
                self.text_or_raw("Warning.RequiresUserIntactHand")
            }
            TreatmentRefusal::Hands { required } => self
                .text_or_raw("Warning.RequiresUserIntactHands")
                .replace("[count]", &required.to_string()),
            TreatmentRefusal::NothingToAmputate => self.text_or_raw("Warning.NothingToAmputate"),
            TreatmentRefusal::RequiresLimbSelection => {
                self.text_or_raw("Warning.RequiresLimbSelection")
            }
            TreatmentRefusal::Unknown | TreatmentRefusal::Dead | TreatmentRefusal::NotTreatment => {
                return None;
            }
        };
        let red = self.named("gui.Red", Color::rgba(245, 105, 105, 255));
        self.hud.message(&line, red)
    }

    fn text_or_raw(&self, key: &str) -> String {
        let name_of = |k: &str| self.bindings.get(&k.to_ascii_lowercase()).cloned();
        let t = self.texts.text(key).unwrap_or_else(|| key.to_owned());
        resolve_inputs(&t, &name_of)
    }

    fn bar_of(
        &self,
        r: &ProgressRequest,
        red: Color,
        green: Color,
        low: Color,
        high: Color,
    ) -> BarRequest {
        let (empty, full) = match r.colors {
            ProgressColors::RedGreen => (red, green),
            ProgressColors::Weld => (Color::rgba(169, 169, 169, 255).mul_alpha(0.5), Color::WHITE),
            ProgressColors::Health => (low, high),
            ProgressColors::Custom(a, b) => (
                Color::rgba(a[0], a[1], a[2], a[3]),
                Color::rgba(b[0], b[1], b[2], b[3]),
            ),
        };
        BarRequest {
            key: match r.key {
                ProgressKey::Entity(e) => BarKey::Entity(e.0),
                ProgressKey::WallSection { wall, section } => BarKey::Section(wall.0, section),
            },
            position: r.position,
            progress: r.progress,
            empty,
            full,
            text_key: r.text.clone(),
            size: r.size,
            parent: None,
        }
    }

    /// One frame: the model and the HUD's input. `drift` shifts simulation
    /// points into the drawn frame.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        sim: &Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        characters: &CharacterPrefabs,
        camera: &abyssal_render::world::Camera,
        size: (u32, u32),
        drift: [f32; 2],
        inventory: (bool, bool, bool),
        heads: &dyn Fn(EntityId) -> Option<(Arc<Path>, [f32; 4])>,
        dt: f32,
    ) -> CharHudOutput {
        let people = abyssal_sim::sim::characters::snapshot(sim.world());
        self.model = self.build_model(
            sim, &people, controlled, prefabs, characters, camera, size, drift, heads,
        );
        self.update_status(sim, &people, controlled, prefabs, drift, dt);
        let (on_inventory, dragging, slot_selected) = inventory;
        self.model.mouse_on_inventory = on_inventory;
        self.model.dragging = dragging;
        self.model.slot_selected = slot_selected;
        let input = CharHudInput {
            mouse: self.input.mouse,
            primary_down: self.input.primary_down,
            primary_clicked: self.input.primary_clicked,
            secondary_clicked: self.input.secondary_clicked,
            escape: false,
            contextual: self.held(&self.contextual_key),
            dt,
        };
        self.input.primary_down = false;
        self.input.primary_clicked = false;
        self.input.secondary_clicked = false;
        self.input.escape = false;
        self.out = self.hud.update(&mut self.ui, &self.model, &input);
        if let Some((_, info)) = self.plant.clone() {
            self.out.mouse_on_hud |= self.on_plant_panel(&info);
        }
        for _ in 0..self.floating.update(dt) {
            self.out.sounds.push(UiSound::UiMessage);
        }
        self.out.clone()
    }

    /// The planter information of the botanist's goggles (`growables.md`
    /// §16), before [`Self::update`].
    pub fn update_plant_info(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
    ) {
        let last = self.plant.take();
        let on_panel = last.as_ref().is_some_and(|(_, i)| self.on_plant_panel(i));
        let last = last.map(|(id, _)| id);
        self.plant = super::plant_info::target(sim, controlled, prefabs, last, on_panel)
            .and_then(|id| Some((id, super::plant_info::read(sim, id, prefabs, &self.texts)?)));
    }

    /// What an item is called; a blueprint after what it is for.
    fn name_of(
        &self,
        sim: &Simulation,
        id: EntityId,
        p: &ItemPrefab,
        prefabs: &MapPrefabs,
    ) -> String {
        let plan = crate::view::inventory::blueprint(sim, id, prefabs, &self.texts);
        plan.map_or_else(
            || crate::view::inventory::item_name(p, &self.texts),
            |(name, _)| name,
        )
    }

    /// A red message: something does not work.
    pub fn refuse(&mut self, key: &str) -> Option<UiSound> {
        let line = self.text_or_raw(key);
        self.hud.message(&line, PURE_RED)
    }

    /// What the controlled character aims to put up, after
    /// [`Self::update`].
    pub fn update_placing(&mut self, sim: &Simulation, controlled: Option<EntityId>) {
        let bindings = &self.bindings;
        let key = |k: &str| bindings.get(&k.to_ascii_lowercase()).cloned();
        self.placing = controlled.and_then(|c| sim.placement(c)).map(|v| {
            let hint = super::placing::hint(&v, &self.texts, &key);
            (v, hint)
        });
    }

    /// The link tool in the hands of the controlled character
    /// (`home-harbor/08-devices.md` §9), after [`Self::update`].
    pub fn update_link_tool(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        mouse_on_ui: bool,
        dt: f32,
    ) -> Option<UiSound> {
        let bindings = &self.bindings;
        let key = |k: &str| bindings.get(&k.to_ascii_lowercase()).cloned();
        let texts = (&self.texts as &dyn HudTexts, &key as &dyn Fn(&str) -> _);
        let tool = &mut self.link_tool;
        let (sound, problem) = tool.update(sim, controlled, prefabs, texts, mouse_on_ui, dt);
        if let Some(text) = problem {
            self.hud.line(&text, super::link_tool::RED, Some(5.0));
        }
        sound
    }

    fn on_plant_panel(&mut self, info: &abyssal_ui::hud::character::plant_info::PlantInfo) -> bool {
        abyssal_ui::hud::character::plant_info::frame(&mut self.ui, info, &self.texts)
            .contains(self.input.mouse)
    }

    /// The status HUDs of equipped items (`character-hud.md` §13.6); a
    /// character they show information for gets no hover texts (§10.2).
    fn update_status(
        &mut self,
        sim: &Simulation,
        snapshot: &[CharacterSnapshot],
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        drift: [f32; 2],
        dt: f32,
    ) {
        let my_team = controlled
            .and_then(|c| snapshot.iter().find(|s| s.id == c))
            .and_then(|s| s.info.as_ref())
            .map_or(Team::Team1, |i| i.team);
        let colors = [
            self.named("gui.TextColorNormal", Color::rgba(228, 217, 167, 255)),
            self.named("gui.Red", Color::rgba(255, 0, 0, 255)),
            self.named("gui.Green", Color::rgba(0, 255, 0, 255)),
            self.named("gui.Orange", Color::rgba(255, 165, 0, 255)),
        ];
        let language = self.ui.resources().language.clone();
        let mut status = std::mem::take(&mut self.status);
        let name_color = |s: &CharacterSnapshot| self.name_color(sim, s, my_team);
        status.update(
            &super::status_hud::Inputs {
                sim,
                controlled,
                prefabs,
                afflictions: &self.reg,
                texts: &self.texts,
                language: &language,
                characters: snapshot,
                drift,
                colors,
                name_color: &name_color,
            },
            dt,
        );
        self.status = status;
        if self
            .model
            .focus_character
            .as_ref()
            .is_some_and(|f| self.status.covers(EntityId(f.character)))
        {
            self.model.focus_character = None;
        }
    }

    /// Debug wiring from an equipped status HUD (`wiring.md` §5.9).
    pub fn debug_wiring(&self) -> bool {
        self.status.debug_wiring()
    }

    /// Applies the window actions of the last update.
    pub fn apply(&mut self, sim: &mut Simulation, controlled: Option<EntityId>) {
        let Some(c) = controlled else {
            return;
        };
        if self.out.deselect_character {
            sim.set_selected_character(c, None);
        }
        if self.out.clear_selected_item {
            sim.select_item(c, None);
        }
        for a in std::mem::take(&mut self.out.actions) {
            match a {
                WindowAction::Treat { item, limb } => {
                    // A recommended-treatment button (`medical-treatment.md`
                    // §2.2): the first carried item of that prefab, on the
                    // selected limb health of the open window.
                    let Some(patient) = self.hud.window_owner().map(EntityId) else {
                        continue;
                    };
                    if !self.treatment_ready() {
                        continue;
                    }
                    let Some(found) = sim.carried_item(c, &item) else {
                        continue;
                    };
                    match sim.treat_limb_health(c, patient, found, limb) {
                        Ok(()) => self.start_treatment_cooldown(),
                        Err(e) => tracing::info!("treatment {item} refused: {e:?}"),
                    }
                }
                // `cpr-and-dragging.md` §4.1.
                WindowAction::Cpr => {
                    sim.toggle_cpr(c);
                }
                // The window shows it by itself.
                WindowAction::Panel => {}
            }
        }
    }

    /// The quick action of a prosthesis (`inventory-hud.md` §8.6): the
    /// health window of the character in hand, else the own one, with the
    /// prosthesis panel on.
    pub fn open_prosthetics(&mut self, sim: &mut Simulation, controlled: Option<EntityId>) -> bool {
        let Some(me) = controlled else { return false };
        let of = sim
            .interaction(me)
            .and_then(|v| v.selected_character)
            .unwrap_or(me);
        let uses =
            |h: &abyssal_sim::sim::characters::health::CharacterHealth| h.params.use_health_window;
        if !sim.character_health(of).is_some_and(uses) || !sim.inventory_open_to(of, me) {
            return false;
        }
        self.hud.open_panel(me.0, of.0);
        sim.select_item(me, None);
        true
    }

    /// The open prosthesis panel, for the inventory interface.
    pub fn health_panel(&self) -> Option<abyssal_ui::hud::inventory::HealthPanel> {
        self.hud.health_panel(&self.model)
    }

    /// The character HUD itself (tests).
    #[cfg(test)]
    pub fn hud(&self) -> &CharacterHud {
        &self.hud
    }

    /// The client treatment cooldown has run out.
    pub fn treatment_ready(&self) -> bool {
        self.treatment_cooldown
            .is_none_or(|t| std::time::Instant::now() >= t)
    }

    /// Starts the client treatment cooldown (§2.1 step 3, and the Health
    /// key selecting a patient, §2.2).
    pub fn start_treatment_cooldown(&mut self) {
        self.treatment_cooldown = Some(std::time::Instant::now() + TREATMENT_COOLDOWN);
    }

    /// The open health window as an inventory drop target
    /// (`medical-treatment.md` §2.2).
    pub fn treat_target(&self) -> Option<super::inventory::TreatTarget> {
        let patient = self.hud.window_owner().map(EntityId)?;
        let f = self.hud.window_frame()?;
        Some(super::inventory::TreatTarget {
            patient,
            hovered: self.hud.window_limb(true),
            selected: self.hud.window_limb(false),
            frame: [f.x as f32, f.y as f32, f.w as f32, f.h as f32],
            ready: self.treatment_ready(),
        })
    }

    /// Draw step 0 (world pass, §12): name tags and health bars.
    pub fn draw_world(&mut self, list: &mut UiDrawList) {
        self.hud.draw_world(&mut self.ui, list, &self.model);
    }

    /// Drops the name tags and health bars of characters the LOS pass hides
    /// from `eye` (`character-hud.md` §12.3): in the original they are
    /// world-space draws that the LOS darkening covers, so a character
    /// behind a wall shows no name. `segments` are this frame's LOS
    /// segments (draw frame).
    pub fn hide_occluded_tags(
        &mut self,
        eye: [f32; 2],
        segments: &[[f32; 4]],
        below: &dyn Fn(EntityId) -> bool,
    ) {
        self.model
            .others
            .retain(|o| !los_blocked(eye, o.position, segments) && !below(EntityId(o.character)));
        self.status
            .hide_occluded(&|p| los_blocked(eye, p, segments));
    }

    /// Moves the world-space parts of the model to this frame: this frame's
    /// camera, the characters' interpolated draw positions
    /// (`character-hud.md` §10.2 and §12.3 place them at the "draw
    /// position", `ragdoll.md` §11) and the crosshair's barrel pose
    /// (§13.3). The model is built before the frame's ticks, from the last
    /// tick's positions and the previous frame's camera, while the world is
    /// drawn interpolated under this frame's camera; without this a name tag
    /// that moves along with the camera (a bot walking beside the player)
    /// jumps by up to one tick's travel every frame, and the crosshair
    /// trails the pointer whenever the view moves. Call after the frame's
    /// camera is set and before [`Self::hide_occluded_tags`] and the draws.
    pub fn place_for_frame(
        &mut self,
        sim: &Simulation,
        people: &[CharacterSnapshot],
        controlled: Option<EntityId>,
        camera: &abyssal_render::world::Camera,
        alpha: f32,
        drift: [f32; 2],
    ) {
        let at = |id: u16| {
            people
                .iter()
                .find(|s| s.id.0 == id)
                .map(|s| frame_position(&s.collider, alpha, drift))
        };
        let own = controlled.and_then(|c| at(c.0));
        let camera = HudCamera {
            position: camera.position,
            zoom: camera.zoom,
            rotation: camera.rotation,
            screen: self.model.camera.screen,
        };
        place_world_parts(&mut self.model, camera, own, &at);
        self.status.place(&at);
        if let Some(c) = controlled {
            let hidden = &self.no_heat;
            self.status.sense_heat(
                sim,
                c,
                people,
                &|species| !hidden.contains(&species.to_lowercase()),
                &|b| frame_position(b, alpha, drift),
            );
        }
        // The crosshair's barrel (§13.3): the pose after this frame's
        // ticks, as the held item is drawn (held items are not
        // interpolated), so the crosshair and the pointer under this frame's
        // camera and cursor come from the same frame.
        let aim = match &self.model.crosshair {
            Some(c) if c.pointer_at_cursor_scale => {
                self.turret_aim.map(|t| turret_crosshair_aim(&t, drift))
            }
            Some(_) => controlled
                .and_then(|c| crate::view::weapons::held_ranged(sim, c))
                .and_then(|(gun, reloading)| gun_crosshair_aim(sim, gun, reloading, drift)),
            None => None,
        };
        if let (Some(c), Some(aim)) = (&mut self.model.crosshair, aim) {
            aim_crosshair(c, aim);
        }
    }

    #[cfg(test)]
    pub(crate) fn layout(&self) -> &abyssal_ui::hud::character::layout::HudLayout {
        self.hud.layout()
    }

    #[cfg(test)]
    pub(crate) fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// A line at the top of the screen, without a sound (§10.5).
    pub fn top_line(&mut self, line: &super::round_lines::Line) {
        self.hud.line(&line.text, line.color, line.lifetime);
    }

    /// A message floating above a character (`character-hud.md` §10.7),
    /// `None`: above the controlled one. Returns the sound to play now.
    pub fn message_above(
        &mut self,
        who: Option<EntityId>,
        controlled: Option<EntityId>,
        notice: Notice,
    ) -> Option<UiSound> {
        let c = who.or(controlled)?;
        let own = who.is_none() || controlled == Some(c);
        self.floating
            .add(c.0, notice, own)
            .then_some(UiSound::UiMessage)
    }

    /// Draws the messages above the characters.
    pub fn draw_messages_above(
        &mut self,
        list: &mut UiDrawList,
        people: &[CharacterSnapshot],
        alpha: f32,
        drift: [f32; 2],
    ) {
        let at = |id: u16| {
            people
                .iter()
                .find(|s| s.id.0 == id)
                .map(|s| frame_position(&s.collider, alpha, drift))
        };
        self.floating
            .draw(&mut self.ui, list, &self.model.camera, &at);
    }

    /// The HUD's camera this frame (after [`Self::place_for_frame`]).
    pub fn hud_camera(&self) -> HudCamera {
        self.model.camera
    }

    /// The other characters whose name tags are drawn this frame.
    pub fn others(&self) -> &[OtherCharacter] {
        &self.model.others
    }

    /// Sets the turret the controlled character operates for the next
    /// ticks (`None`: none).
    pub fn set_turret_aim(&mut self, aim: Option<TurretAim>) {
        self.turret_aim = aim;
    }

    /// Draw steps 2–4 and 6 of §4.4: prompts, labels, progress bars and
    /// the crosshair.
    pub fn draw_prompts(&mut self, list: &mut UiDrawList) {
        // Pass B (§4.4 step 6, §13.8 part 3): status HUD overlays and
        // health information.
        self.status
            .draw(&mut self.ui, list, &self.model.camera, self.input.mouse);
        self.hud
            .draw_prompts(&mut self.ui, list, &self.model, &self.texts);
    }

    /// Draw step 7: the portrait box.
    pub fn draw_portrait(&mut self, list: &mut UiDrawList) {
        self.hud.draw_portrait(&mut self.ui, list, &self.model);
    }

    /// The affliction the hint about them would show: the first displayed
    /// one that is neither a buff nor the lack of oxygen (`hints.md` §3).
    pub fn hint_affliction(&self) -> Option<(&str, Option<Icon>, Color)> {
        use abyssal_ui::hud::character::health;
        let me = self.model.own.as_ref()?;
        let has_icon = |i: usize| self.icons.contains_key(&i);
        let list = health::displayed_afflictions(&self.reg, &me.afflictions, &has_icon);
        list.iter().find_map(|a| {
            let p = self.reg.prefabs.get(a.prefab)?;
            (!p.is_buff && !p.identifier.eq_ignore_ascii_case("oxygenlow")).then(|| {
                (
                    p.identifier.as_str(),
                    self.icons.get(&a.prefab).cloned(),
                    health::icon_color(&self.ui, p, a.strength),
                )
            })
        })
    }

    /// GUI pass: the health bar and icons or the health window.
    pub fn draw_health(&mut self, list: &mut UiDrawList) {
        self.hud
            .draw_health(&mut self.ui, list, &self.model, &self.texts);
    }

    /// The links the link tool shows, drawn with the items of the world.
    pub fn add_links(
        &self,
        items: &mut super::items::ItemViews,
        prefabs: &MapPrefabs,
        place: &dyn Fn([f32; 2]) -> [f32; 2],
        frame: &mut super::items::ItemFrame,
        register: &mut dyn FnMut(&Path) -> u32,
    ) {
        let colors = [
            ("Green", Color::rgba(154, 213, 163, 255)),
            ("Blue", Color::rgba(126, 211, 224, 255)),
            ("Red", Color::rgba(245, 105, 105, 255)),
        ]
        .map(|(name, d)| self.ui.resources().styles.color(name).unwrap_or(d));
        let square = (10.0 * self.ui.scale().scale).trunc();
        let look = (square, colors);
        self.link_tool
            .add_to(items, prefabs, look, place, frame, register);
    }

    /// Adds what the player aims to put up to the drawn items.
    pub fn add_placing(
        &self,
        items: &mut super::items::ItemViews,
        prefabs: &MapPrefabs,
        place: &dyn Fn([f32; 2]) -> [f32; 2],
        frame: &mut super::items::ItemFrame,
        register: &mut dyn FnMut(&Path) -> u32,
    ) {
        if let Some((v, _)) = &self.placing {
            super::placing::add_to(v, items, prefabs, place, frame, register);
        }
    }

    /// The keys below what the player aims to put up.
    pub(super) fn draw_placing(&mut self, list: &mut UiDrawList, camera: &HudCamera) {
        if let Some((v, hint)) = &self.placing {
            let below = 30.0 * self.ui.scale().y_scale;
            let at = camera.to_screen([v.at[0] - 2.0, v.at[1] - below]);
            abyssal_ui::hud::character::placing::draw(&mut self.ui, list, at, hint);
        }
    }

    /// The link the link tool is making; returns the hint beside the mouse.
    pub(super) fn draw_link_tool(
        &mut self,
        list: &mut UiDrawList,
        camera: &HudCamera,
        mouse: [f32; 2],
    ) -> Option<String> {
        let links = self.link_tool.hud(camera, mouse)?;
        abyssal_ui::hud::character::link_tool::draw(&mut self.ui, list, &links);
        Some(links.hint)
    }

    /// After the inventory front layer: messages and tooltips.
    /// `menu_over` = the pause menu covers the HUD: no tooltips
    /// (`pause-menu.md` §10).
    pub fn draw_front(&mut self, list: &mut UiDrawList, menu_over: bool) {
        let camera = self.model.camera;
        self.draw_link_tool(list, &camera, self.input.mouse);
        self.draw_placing(list, &camera);
        if let Some((_, info)) = &self.plant {
            abyssal_ui::hud::character::plant_info::draw(&mut self.ui, list, info, &self.texts);
        }
        self.hud.draw_messages(&mut self.ui, list);
        if menu_over {
            return;
        }
        self.hud
            .draw_health_tooltips(&mut self.ui, list, &self.model, &self.texts);
        self.hud
            .draw_portrait_tooltip(&mut self.ui, list, &self.model);
    }

    /// The game's one cursor, drawn after every other GUI layer
    /// (`character-hud.md` §14), unless a crosshair hides it (§13.3) or a
    /// menu over the HUD draws its own (`menu_over`, `pause-menu.md` §10).
    /// `cursor` = what the GUI under the mouse asks for.
    pub fn draw_cursor(
        &mut self,
        list: &mut UiDrawList,
        cursor: Option<CursorKind>,
        menu_over: bool,
    ) {
        if !menu_over && !self.hud.cursor_hidden() {
            // A focused interactable item in the world shows the hand
            // (observed in the original, `character-hud.md` §14).
            let focus =
                (self.model.focus.is_some() && !self.out.mouse_on_hud).then_some(CursorKind::Hand);
            let kind = self
                .out
                .cursor
                .or(cursor)
                .or(focus)
                .unwrap_or(CursorKind::Default);
            self.ui.draw_cursor_at(list, self.input.mouse, kind);
        }
    }

    /// World indicators of §4.4 step 2: the broken-item icons (§11.4) at
    /// draw-frame positions.
    pub fn draw_broken_items(
        &mut self,
        list: &mut UiDrawList,
        character: [f32; 2],
        items: &[abyssal_ui::hud::character::indicators::BrokenItem],
    ) {
        let mut used = abyssal_ui::hud::character::indicators::Indicators::default();
        abyssal_ui::hud::character::indicators::draw_broken_items(
            &mut self.ui,
            list,
            &mut used,
            &self.model.camera,
            character,
            items,
        );
    }

    /// The HUD's layout (inventory top changes).
    pub fn set_inventory_top(&mut self, top: i32) {
        self.hud.set_inventory_top(top);
    }

    // ---- the model ----

    #[allow(clippy::too_many_arguments)]
    fn build_model(
        &mut self,
        sim: &Simulation,
        snapshot: &[CharacterSnapshot],
        controlled: Option<EntityId>,
        prefabs: &MapPrefabs,
        characters: &CharacterPrefabs,
        camera: &abyssal_render::world::Camera,
        size: (u32, u32),
        drift: [f32; 2],
        heads: &dyn Fn(EntityId) -> Option<(Arc<Path>, [f32; 4])>,
    ) -> CharHudModel {
        let draw = |p: [f32; 2]| [p[0] - drift[0], p[1] - drift[1]];
        let mut model = CharHudModel {
            afflictions: Arc::clone(&self.reg),
            affliction_icons: Arc::clone(&self.icons),
            camera: HudCamera {
                position: camera.position,
                zoom: camera.zoom,
                rotation: camera.rotation,
                screen: [size.0 as f32, size.1 as f32],
            },
            treatment_items: self.treatment_items.clone(),
            lines: self.lines.clone(),
            sub_positions: sub_draw_positions(sim, drift),
            ..CharHudModel::default()
        };
        let Some(c) = controlled else {
            return model;
        };
        let Some(me) = snapshot.iter().find(|s| s.id == c) else {
            return model;
        };
        let view = sim.interaction(c).unwrap_or_default();
        model.doing_cpr = sim.doing_cpr(c);
        model.own_position = draw(me.collider.position);
        model.stun = me.stun;
        let own_health = self.health_of(sim, me, characters, heads);
        let incapacitated = sim
            .character_health(c)
            .is_some_and(|h| h.incapacitated(&self.reg));
        model.incapacitated = incapacitated;
        model.allow_input = me.alive && !incapacitated && me.stun <= 0.0;
        model.own = own_health;
        model.selected = view
            .selected_character
            .and_then(|s| snapshot.iter().find(|x| x.id == s))
            .and_then(|s| self.health_of(sim, s, characters, heads));
        // Locked HUD (§1, `turret-hud.md` §2.1 L): the selected item's
        // controller is used by C and hides the HUD.
        model.hud_locked = sim.hud_conditions(c).locked;
        let my_team = me.info.as_ref().map_or(Team::Team1, |i| i.team);
        // Focus (§10.1, §10.2).
        if let Some(item) = view.focused_item
            && let Some((rect, _)) = sim.item_interaction_rects(item)
            && let Some(p) = prefab_of(sim, item).and_then(|p| prefabs.items.get(p))
        {
            let name_of = |k: &str| self.bindings.get(&k.to_ascii_lowercase()).cloned();
            let lines = if sim.item_examinable(item) {
                // `npc-interactions.md` §6.6: instead of the components'.
                self.texts
                    .text("CampaignInteraction.Examine")
                    .map(|t| FocusLine {
                        text: t.replace("[key]", &name_of("Use").unwrap_or_default()),
                        visible: true,
                    })
                    .into_iter()
                    .collect()
            } else {
                sim.interaction_prompts(c, item)
                    .into_iter()
                    .filter(|p| !p.msg.is_empty())
                    .map(|p| {
                        let t = self.texts.text(&p.msg).unwrap_or_else(|| p.msg.clone());
                        FocusLine {
                            text: resolve_inputs(&t, &name_of),
                            visible: p.visible,
                        }
                    })
                    .collect()
            };
            model.focus = Some(FocusItem {
                item: item.0,
                position: draw(rect_center(rect)),
                size: [rect[2], rect[3]],
                has_sprite: p.sprite.is_some(),
                name: self.name_of(sim, item, p, prefabs),
                lines,
            });
        }
        if let Some(f) = view.focused_character
            && let Some(s) = snapshot.iter().find(|x| x.id == f)
        {
            let npc = sim.npc_view(f);
            let name_of = |k: &str| self.bindings.get(&k.to_ascii_lowercase()).cloned();
            model.focus_character = Some(FocusCharacter {
                character: f.0,
                position: draw(s.collider.position),
                name: s.info.as_ref().map_or_else(
                    || self.creature_name(sim, characters, s),
                    |i| i.shown_name.clone(),
                ),
                name_color: self.npc_name_color(sim, npc.as_ref(), s, my_team),
                can_play: sim.can_play_with(f, c),
                can_grab: sim.can_drag_character(c, f),
                can_heal: sim.can_heal_character(c, f),
                title: self.npc_title(npc.as_ref(), s, sim),
                hint: npc
                    .as_ref()
                    .and_then(|n| crate::view::npcs::hover_hint(n, &self.texts, &name_of)),
            });
        }
        // Labels (§10.3).
        if self.label_mode() && view.view_target.is_none_or(|v| v == c) {
            let mut items = Vec::new();
            for (id, rect) in sim.interactables_in_range(c) {
                let Some(pi) = prefab_of(sim, id) else {
                    continue;
                };
                let Some(p) = prefabs.items.get(pi) else {
                    continue;
                };
                let keep = match self.labels_mode {
                    InteractionLabels::Everything => true,
                    InteractionLabels::InteractionAvailable => {
                        sim.interaction_prompts(c, id).iter().any(|x| x.visible)
                    }
                    InteractionLabels::LooseItems => {
                        p.inventory.is_pickable() && sim.physics().body(id).is_some()
                    }
                };
                if keep {
                    items.push(LabelItem {
                        item: id.0,
                        prefab: pi,
                        position: draw(rect_center(rect)),
                        name: self.name_of(sim, id, p, prefabs),
                    });
                }
            }
            model.labels = Some(items);
        }
        // Other characters (§12).
        let view_half = [
            size.0 as f32 / 2.0 / camera.zoom.max(0.01),
            size.1 as f32 / 2.0 / camera.zoom.max(0.01),
        ];
        for s in snapshot {
            if s.id == c {
                continue;
            }
            let p = draw(s.collider.position);
            let visible = (p[0] - camera.position[0]).abs() < view_half[0] + 200.0
                && (p[1] - camera.position[1]).abs() < view_half[1] + 200.0;
            if !visible {
                continue;
            }
            let health = s.health.as_ref();
            let ratio = health.map(|h| {
                if h.max_vitality > 0.0 {
                    (h.vitality / h.max_vitality).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            });
            let damaged = ratio.is_some_and(|r| r < 0.98);
            let mood = sim.pet_mood(s.id).map(|m| MoodIcon {
                style: m.icon_style(),
                head: head_of(s, p, &draw),
            });
            if (s.info.is_none() && !damaged && mood.is_none()) || sim.invisible(s.id) {
                continue;
            }
            let friendly = s.info.as_ref().is_some_and(|i| i.team == my_team);
            // Everybody's by default, monsters included; the setting keeps
            // it to friends (`character-hud.md` §12).
            let wanted = friendly || self.enemy_bars == abyssal_config::EnemyHealthBars::ShowAll;
            let show_bar = damaged
                && s.alive
                && wanted
                && characters
                    .get(&s.species)
                    .is_none_or(|p| p.params.show_health_bar);
            let npc = sim.npc_view(s.id);
            model.others.push(OtherCharacter {
                character: s.id.0,
                position: p,
                name: s.info.as_ref().map(|i| i.shown_name.clone()),
                name_color: self.npc_name_color(sim, npc.as_ref(), s, my_team),
                alive: s.alive,
                health: if show_bar { ratio } else { None },
                focused: view.focused_character == Some(s.id),
                title: self.npc_title(npc.as_ref(), s, sim),
                interaction: npc
                    .as_ref()
                    .is_some_and(|n| n.kind != abyssal_sim::sim::npcs::InteractionType::None),
                mood,
            });
        }
        // Crosshair (§13.3); an operated turret's crosshair along its
        // barrel (`turrets.md` §13), the pointer at the cursor.
        if let Some(t) = self.turret_aim
            && let Some(look) = self.crosshair_look_of(prefabs, t.prefab, "turret")
        {
            model.crosshair = Some(crosshair_model(
                &look,
                turret_crosshair_aim(&t, drift),
                me.alive && !me.ragdolled,
                true,
            ));
        } else if let Some((gun, reloading)) = crate::view::weapons::held_ranged(sim, c)
            && let Some(look) = self.crosshair_look(sim, prefabs, gun)
            && let Some(aim) = gun_crosshair_aim(sim, gun, reloading, drift)
        {
            let aim_held = self.held(&self.aim_key);
            let active = aim_held && me.alive && !me.ragdolled && view.selected.is_none();
            model.crosshair = Some(crosshair_model(&look, aim, active, false));
        } else if self.held(&self.aim_key)
            && let Some(mark) = sim.spray_mark(c)
            && let Some(pi) = sim.held_sprayer(c).and_then(|i| prefab_of(sim, i))
            && let Some(look) = self.crosshair_look_of(prefabs, pi, "sprayer")
        {
            model.spray = Some(SprayModel {
                crosshair: look.crosshair,
                pointer: look.pointer,
                center: draw(mark.center),
                section: mark.section,
                across: mark.across,
            });
        }
        // Carried items (treatment suggestions).
        if let Some(store) = sim.inventories()
            && let Some(inv) = store.character_inventory(c)
        {
            let mut todo: Vec<EntityId> = store.get(inv).map(|i| i.all_items()).unwrap_or_default();
            let mut seen = HashSet::default();
            while let Some(id) = todo.pop() {
                if !seen.insert(id) {
                    continue;
                }
                if let Some(p) = prefab_of(sim, id).and_then(|p| prefabs.items.get(p)) {
                    model.carried.push(CarriedItem {
                        id: id.0,
                        identifier: p.identifier.clone(),
                    });
                }
                for &sub in store.owned_by(id) {
                    if let Some(i) = store.get(sub) {
                        todo.extend(i.all_items());
                    }
                }
            }
        }
        model
    }

    /// The name colour of a character offering a campaign interaction: its
    /// bubble style's colour while the interaction is allowed
    /// (`npc-interactions.md` §6.2), else [`Self::name_color`].
    fn npc_name_color(
        &self,
        sim: &Simulation,
        npc: Option<&abyssal_sim::sim::npcs::NpcView>,
        s: &CharacterSnapshot,
        my_team: Team,
    ) -> Color {
        npc.filter(|n| n.allowed)
            .and_then(|n| crate::view::npcs::bubble_style(n.kind))
            .and_then(|st| self.ui.resources().styles.style(&st).map(|x| x.color))
            .unwrap_or_else(|| self.name_color(sim, s, my_team))
    }

    /// The name of a character without an info: a pet's name tag, else the
    /// species' own or translated name (`pets.md` §5).
    fn creature_name(
        &self,
        sim: &Simulation,
        characters: &CharacterPrefabs,
        s: &CharacterSnapshot,
    ) -> String {
        if let Some(n) = sim.pet_name(s.id) {
            return n;
        }
        let attr = |name: &str| {
            let v = characters.get(&s.species)?.element.attr(name)?.trim();
            (!v.is_empty()).then(|| v.to_owned())
        };
        let key = attr("speciestranslationoverride").unwrap_or_else(|| s.species.clone());
        attr("displayname")
            .or_else(|| self.texts.text(&format!("Character.{key}")))
            .unwrap_or_else(|| s.species.clone())
    }

    /// An NPC's title for name tags and hover texts (not team 1,
    /// `character-hud.md` §10.2, §12.3).
    fn npc_title(
        &self,
        npc: Option<&abyssal_sim::sim::npcs::NpcView>,
        s: &CharacterSnapshot,
        sim: &Simulation,
    ) -> Option<String> {
        if s.info.as_ref().is_some_and(|i| i.team == Team::Team1) {
            return None;
        }
        // Who lives in the player's outpost is called after their work.
        if npc?.resident {
            return self.texts.text(sim.work_title(s.id)?);
        }
        crate::view::npcs::title(npc?, &self.texts)
    }

    /// The colour a mission gave the character, else its team's.
    fn name_color(&self, sim: &Simulation, s: &CharacterSnapshot, my_team: Team) -> Color {
        if let Some([r, g, b, a]) = sim.name_color(s.id) {
            return Color::rgba(r, g, b, a);
        }
        let normal = self.named("gui.TextColorNormal", Color::rgba(228, 217, 167, 255));
        let red = self.named("gui.Red", Color::rgba(255, 0, 0, 255));
        let sky = Color::rgba(135, 206, 235, 255);
        // Creatures have a team too (pets).
        let team = match &s.info {
            Some(i) => i.team,
            None => sim.character_brief(s.id).map_or(Team::None, |b| b.team),
        };
        if team == Team::FriendlyNpc {
            return sky;
        }
        if my_team == Team::FriendlyNpc {
            return if team == Team::None { red } else { sky };
        }
        if team != my_team { red } else { normal }
    }

    fn crosshair_look(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        gun: EntityId,
    ) -> Option<CrosshairLook> {
        let pi = prefab_of(sim, gun)?;
        self.crosshair_look_of(prefabs, pi, "rangedweapon")
    }

    /// The crosshair sprites of prefab `pi`'s first `component` element.
    fn crosshair_look_of(
        &mut self,
        prefabs: &MapPrefabs,
        pi: usize,
        component: &str,
    ) -> Option<CrosshairLook> {
        if let Some(l) = self.crosshairs.get(&pi) {
            return Some(l.clone());
        }
        let p = prefabs.items.get(pi)?;
        let c = p
            .components
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(component))?;
        let look = crosshair_look(&c.element, &*self.resolve, &mut self.sizes);
        self.crosshairs.insert(pi, look.clone());
        Some(look)
    }

    fn health_of(
        &mut self,
        sim: &Simulation,
        s: &CharacterSnapshot,
        characters: &CharacterPrefabs,
        heads: &dyn Fn(EntityId) -> Option<(Arc<Path>, [f32; 4])>,
    ) -> Option<HudHealth> {
        let h = sim.character_health(s.id)?;
        let snap = s.health.as_ref()?;
        if !self.species.contains_key(&s.species) {
            let mut ui = characters
                .get(&s.species)
                .map(|p| species_ui(&p.element, &*self.resolve, &mut self.sizes))
                .unwrap_or_default();
            ui.limb_health = characters
                .scaled_ragdoll(&s.species)
                .map(|r| {
                    r.limbs
                        .iter()
                        .map(|l| l.health_index.max(0) as usize)
                        .collect()
                })
                .unwrap_or_default();
            use abyssal_content::prefabs::inventory::slot;
            ui.prosthetic = slot::NAMES
                .iter()
                .filter_map(|(_, t)| {
                    let kind = abyssal_sim::sim::characters::prosthetics::slot_limb(*t)?;
                    let limb = s.limbs.iter().find(|l| l.limb_type == kind)?;
                    Some((*t, *ui.limb_health.get(limb.index)?))
                })
                .collect();
            self.species.insert(s.species.clone(), ui);
        }
        let species = self.species.get(&s.species).cloned().unwrap_or_default();
        let m = h.max_vitality;
        let afflictions = h
            .afflictions()
            .filter(|(a, _)| a.strength > 0.0)
            .filter_map(|(a, limb)| {
                let p = self.reg.prefabs.get(a.prefab)?;
                let multiplier = limb
                    .and_then(|l| h.limbs.get(l))
                    .map_or(1.0, |l| l.multiplier(&p.identifier, &p.affliction_type));
                Some(HudAffliction {
                    prefab: a.prefab,
                    strength: a.strength,
                    dps: a.dps,
                    limb_health: limb,
                    vitality_decrease: a.vitality_decrease(p, m) * multiplier,
                    multiplier,
                })
            })
            .collect();
        let mut limbs = species.limbs.clone();
        let main = s
            .limbs
            .iter()
            .find(|l| l.limb_type == LimbType::Torso)
            .and_then(|l| species.limb_health.get(l.index).copied());
        for (k, limb) in limbs.iter_mut().enumerate() {
            let of: Vec<bool> = s
                .limbs
                .iter()
                .filter(|l| species.limb_health.get(l.index) == Some(&k))
                .map(|l| l.severed)
                .collect();
            limb.all_severed = !of.is_empty() && of.iter().all(|x| *x);
            limb.lost = of.iter().any(|x| *x)
                || s.limbs.iter().any(|l| {
                    species.limb_health.get(l.index) == Some(&k) && sim.limb_replaced(s.id, l.index)
                });
        }
        let (name, job_name, job_icon) = match &s.info {
            Some(i) => {
                let job = i.job.as_deref();
                let job_name = job.map(|j| {
                    self.texts
                        .text(&format!("JobName.{j}"))
                        .unwrap_or_else(|| j.to_owned())
                });
                let icon = job.and_then(|j| self.job_icon(j));
                (i.name.clone(), job_name, icon)
            }
            None => (self.creature_name(sim, characters, s), None, None),
        };
        Some(HudHealth {
            character: s.id.0,
            name,
            job_name,
            job_icon,
            head: heads(s.id).map(|(texture, source)| Icon {
                texture,
                source,
                origin: [0.5, 0.5],
            }),
            vitality: snap.vitality,
            max_vitality: m,
            min_vitality: h.min_vitality(),
            alive: snap.alive,
            // `cpr-and-dragging.md` §1: stun above 1 s or incapacitated.
            knocked_down: h.incapacitated(&self.reg) || s.stun > 1.0,
            afflictions,
            limbs,
            main_limb_health: main,
            silhouette: species.silhouette.clone(),
            extra: species.extra.clone(),
            prosthetic_limbs: species.prosthetic.clone(),
            panel_access: sim
                .controlled()
                .is_some_and(|me| sim.inventory_open_to(s.id, me)),
            uses_window: h.params.use_health_window,
            // §6.6 step 2: no hull, or the hull's lethal pressure > 0.
            in_pressure: s
                .hull
                .is_none_or(|hull| sim.hull_lethal_pressure(hull).is_some_and(|p| p > 0.0)),
            hull_oxygen: s
                .hull
                .and_then(|hull| sim.hull_oxygen_fraction(hull))
                .map(|f| f * 100.0),
        })
    }

    fn job_icon(&mut self, job: &str) -> Option<(Icon, Color)> {
        let prefab = self.crew.jobs.get(job)?.clone();
        if !self.jobs.contains_key(job) {
            let icon = prefab
                .icon
                .as_ref()
                .and_then(|el| sprite_icon(el, &*self.resolve, &mut self.sizes));
            self.jobs.insert(job.to_owned(), icon);
        }
        let icon = self.jobs.get(job)?.clone()?;
        let c = prefab.ui_color;
        Some((icon, Color::rgba(c[0], c[1], c[2], c[3])))
    }
}

/// Every submarine's position in the drawn frame (simulation world minus
/// the drift), by index.
fn sub_draw_positions(sim: &Simulation, drift: [f32; 2]) -> Vec<[f32; 2]> {
    let physics = sim.physics();
    (0..physics.submarine_count())
        .map(|i| {
            let p = physics.submarine_world_position(i).unwrap_or([0.0; 2]);
            [p[0] - drift[0], p[1] - drift[1]]
        })
        .collect()
}

fn rect_center(r: [f32; 4]) -> [f32; 2] {
    [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0]
}

fn prefab_of(sim: &Simulation, id: EntityId) -> Option<usize> {
    let world = sim.world();
    let e = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    world.get::<abyssal_sim::sim::ItemRef>(e).map(|r| r.prefab)
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    let world = sim.world();
    world
        .get_resource::<abyssal_sim::sim::EntityIndex>()
        .and_then(|i| i.get(id))
        .and_then(|e| world.get::<abyssal_sim::sim::ItemCondition>(e))
        .map_or(0.0, |c| if c.max > 0.0 { c.value / c.max } else { 0.0 })
}

/// A boolean root attribute of an item prefab.
fn item_flag(p: &ItemPrefab, name: &str, default: bool) -> bool {
    p.attributes
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .and_then(|(_, v)| abyssal_xml::values::parse_bool(v).ok())
        .unwrap_or(default)
}

/// The timed pick's text key (§10.4 table, first row).
fn picking_text(p: &ItemPrefab, sim: &Simulation, item: EntityId) -> String {
    if let Some(msg) = p
        .components
        .iter()
        .find_map(|c| c.element.attr("pickingmsg").map(str::to_owned))
        .filter(|m| !m.trim().is_empty())
    {
        return msg;
    }
    if let Some(text) = sim.planter_work_text(item) {
        return text.to_owned();
    }
    if p.door.is_some() {
        let open = sim
            .doors()
            .iter()
            .find(|d| d.id == item)
            .is_some_and(|d| d.open);
        return if open {
            "progressbar.closing".to_owned()
        } else {
            "progressbar.opening".to_owned()
        };
    }
    "progressbar.deattaching".to_owned()
}

fn treatment_look(
    p: &ItemPrefab,
    texts: &dyn HudTexts,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    sizes: &mut HashMap<PathBuf, Option<[f32; 2]>>,
) -> TreatmentItem {
    let ui = &p.inventory_ui;
    let (icon, color) = match &ui.icon {
        Some(s) => (sprite_def_icon(s, resolve, sizes), ui.icon_color),
        None => (
            p.sprite
                .as_ref()
                .and_then(|s| sprite_def_icon(s, resolve, sizes)),
            p.sprite_color,
        ),
    };
    let key = ui
        .description_identifier
        .as_deref()
        .unwrap_or(&p.identifier);
    TreatmentItem {
        name: crate::view::inventory::item_name(p, texts),
        description: texts
            .text(&format!("EntityDescription.{key}"))
            .unwrap_or_else(|| ui.description.clone()),
        icon,
        color: Color::rgba(color[0], color[1], color[2], color[3]),
    }
}

fn sprite_def_icon(
    s: &abyssal_content::prefabs::SpriteDef,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    sizes: &mut HashMap<PathBuf, Option<[f32; 2]>>,
) -> Option<Icon> {
    let texture: Arc<Path> = match &s.texture {
        Some(t) => Arc::clone(t),
        None => Arc::from(resolve(&s.texture_raw)?.as_path()),
    };
    let [x, y, mut w, mut h] = s.source;
    if w <= 0.0 || h <= 0.0 {
        let size = *sizes.entry(texture.to_path_buf()).or_insert_with(|| {
            image::image_dimensions(texture.as_ref())
                .ok()
                .map(|(w, h)| [w as f32, h as f32])
        });
        let [tw, th] = size?;
        w = tw;
        h = th;
    }
    Some(Icon {
        texture,
        source: [x, y, w, h],
        origin: s.origin,
    })
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod notices_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_placeholders_resolve() {
        let names = |k: &str| match k.to_ascii_lowercase().as_str() {
            "select" => Some("Left mouse".to_owned()),
            "use" => Some("E".to_owned()),
            _ => None,
        };
        assert_eq!(
            resolve_inputs("[[select]] Pick up", &names),
            "[Left mouse] Pick up"
        );
        assert_eq!(resolve_inputs("[[Use]] Repair", &names), "[E] Repair");
        assert_eq!(resolve_inputs("[InputType.Use]", &names), "E");
        assert_eq!(resolve_inputs("[Shift] More…", &names), "[Shift] More…");
        assert_eq!(resolve_inputs("a [b", &names), "a [b");
    }

    /// The icons of what talents do are cells of a sheet (reported from play
    /// 2026-12-23: the health window showed the whole sheet for one buff).
    #[test]
    fn an_icon_is_one_cell_of_its_sheet() {
        let source = |attributes: &str| {
            let xml = format!(r#"<Icon texture="a.png" {attributes}/>"#);
            let doc = abyssal_xml::Document::parse(&xml).expect("xml");
            crate::view::crew::icon_source(&doc.root, Some([1024.0, 512.0]))
        };
        let sheet = r#"sheetindex="7,2" sheetelementsize="128,64""#;
        assert_eq!(source(sheet), Some([896.0, 128.0, 128.0, 64.0]));
        let both = format!(r#"{sheet} sourcerect="1,2,3,4""#);
        assert_eq!(source(&both), Some([896.0, 128.0, 128.0, 64.0]));
        let rect = r#"sourcerect="1,2,3,4""#;
        assert_eq!(source(rect), Some([1.0, 2.0, 3.0, 4.0]));
        assert_eq!(source(""), Some([0.0, 0.0, 1024.0, 512.0]));
    }

    /// Every affliction whose icon is a cell of a sheet shows that cell.
    #[test]
    #[ignore = "needs ABYSSAL_GAME_DIR"]
    fn affliction_icons_are_cells() {
        let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let settings = Settings::default();
        let content = crate::play::load_content(&install, &settings).expect("content");
        let resolver = CaseInsensitiveResolver::new();
        let resolve = |raw: &str| {
            resolver
                .resolve(&content.install_root.join(raw))
                .map(|r| r.path)
        };
        let (mut sizes, mut cells) = (HashMap::default(), 0);
        for p in &content.characters.afflictions.prefabs {
            let Some(el) = p.icon.as_ref().filter(|e| e.attr("sheetindex").is_some()) else {
                continue;
            };
            let Some(icon) = sprite_icon(el, &resolve, &mut sizes) else {
                continue;
            };
            let [x, y, w, h] = icon.source;
            let whole = sizes.values().flatten().any(|s| [w, h] == *s);
            assert!(!whole && x >= 0.0 && y >= 0.0, "{}", p.identifier);
            cells += 1;
        }
        assert!(cells > 50, "{cells}");
    }
}

/// A body's draw position in the drawn frame (`ragdoll.md` §11): between
/// the last two ticks by the accumulator fraction, placed the way the
/// character renderer places the body.
pub fn frame_position(b: &BodySnapshot, alpha: f32, drift: [f32; 2]) -> [f32; 2] {
    let a = alpha.clamp(0.0, 1.0);
    let lerp = |p: f32, q: f32| p + (q - p) * a;
    [
        lerp(b.prev_position[0], b.position[0]) - drift[0],
        lerp(b.prev_position[1], b.position[1]) - drift[1],
    ]
}

/// Where a character's head is drawn, at the last tick; 100 px above the
/// character without one.
fn head_of(
    s: &CharacterSnapshot,
    position: [f32; 2],
    draw: &dyn Fn([f32; 2]) -> [f32; 2],
) -> [f32; 2] {
    s.limbs
        .iter()
        .find(|l| l.limb_type == LimbType::Head)
        .map_or([position[0], position[1] + 100.0], |l| {
            draw(l.body.position)
        })
}

/// Puts the model's world-space parts under `camera`: the own position,
/// the name tags and health bars, and the focused character's hover texts
/// at the positions `at` gives (characters it does not know keep theirs).
fn place_world_parts(
    model: &mut CharHudModel,
    camera: HudCamera,
    own: Option<[f32; 2]>,
    at: &dyn Fn(u16) -> Option<[f32; 2]>,
) {
    model.camera = camera;
    if let Some(p) = own {
        model.own_position = p;
    }
    for o in &mut model.others {
        if let Some(p) = at(o.character) {
            if let Some(m) = &mut o.mood {
                m.head[0] += p[0] - o.position[0];
                m.head[1] += p[1] - o.position[1];
            }
            o.position = p;
        }
    }
    if let Some(f) = &mut model.focus_character
        && let Some(p) = at(f.character)
    {
        f.position = p;
    }
}

#[cfg(test)]
mod frame_placement_tests {
    use super::*;

    fn body(prev: [f32; 2], now: [f32; 2]) -> BodySnapshot {
        BodySnapshot {
            position: now,
            rotation: 0.0,
            prev_position: prev,
            prev_rotation: 0.0,
            enabled: true,
        }
    }

    fn tag(x: f32) -> OtherCharacter {
        OtherCharacter {
            character: 2,
            position: [x, 0.0],
            name: Some("Bot".to_owned()),
            name_color: Color::WHITE,
            alive: true,
            health: None,
            focused: false,
            title: None,
            interaction: false,
            mood: None,
        }
    }

    /// The reported bug: the player (id 1) and a bot (id 2) walk side by
    /// side at 4 px per tick, the camera following the player's draw
    /// position; 60 Hz ticks, 144 Hz frames. The bot keeps its distance, so
    /// its name tag must stand still on screen. Placed as the model was
    /// built (last tick's position, previous frame's camera) it jumps back
    /// and forth; placed for the frame it holds still.
    #[test]
    fn a_tag_walking_with_the_camera_holds_still_on_screen() {
        let (speed, gap, drift) = (4.0f32, 80.0f32, [10.0f32, -5.0]);
        let x = |n: i32, x0: f32| x0 + speed * n as f32;
        let screen = [1920.0, 1080.0];
        let (tick, frame) = (1.0 / 60.0f64, 1.0 / 144.0f64);
        let (mut acc, mut n) = (0.0f64, 10i32);
        let mut previous_camera: Option<HudCamera> = None;
        let (mut built, mut placed) = (Vec::new(), Vec::new());
        for _ in 0..48 {
            let mut model = CharHudModel::default();
            // Built before the ticks: the last tick, the previous camera.
            if let Some(cam) = previous_camera {
                model.camera = cam;
                model.others.push(tag(x(n, gap) - drift[0]));
                built.push(model.camera.to_screen(model.others[0].position)[0]);
            } else {
                model.others.push(tag(x(n, gap) - drift[0]));
            }
            acc += frame;
            while acc >= tick {
                acc -= tick;
                n += 1;
            }
            let alpha = (acc / tick) as f32;
            let me = body([x(n - 1, 0.0), 0.0], [x(n, 0.0), 0.0]);
            let bot = body([x(n - 1, gap), 0.0], [x(n, gap), 0.0]);
            let camera = HudCamera {
                position: frame_position(&me, alpha, drift),
                zoom: 1.0,
                screen,
                ..HudCamera::default()
            };
            let at = |id: u16| (id == 2).then(|| frame_position(&bot, alpha, drift));
            place_world_parts(&mut model, camera, Some(camera.position), &at);
            placed.push(model.camera.to_screen(model.others[0].position)[0]);
            assert_eq!(model.own_position, camera.position);
            previous_camera = Some(camera);
        }
        let spread = |v: &[f32]| {
            let (lo, hi) = v
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), &x| (l.min(x), h.max(x)));
            hi - lo
        };
        assert!(
            spread(&built) > 2.0,
            "the stale placement jitters: {built:?}"
        );
        assert!(spread(&placed) < 1e-3, "{placed:?}");
        assert!((placed[0] - (screen[0] / 2.0 + gap)).abs() < 1e-3);
    }

    #[test]
    fn the_focused_character_and_unknown_tags() {
        let mut model = CharHudModel::default();
        model.others.push(tag(5.0));
        model.others.push(OtherCharacter {
            character: 9,
            ..tag(7.0)
        });
        model.focus_character = Some(FocusCharacter {
            character: 2,
            position: [0.0; 2],
            name: "Bot".to_owned(),
            name_color: Color::WHITE,
            can_play: false,
            can_grab: false,
            can_heal: false,
            title: None,
            hint: None,
        });
        let at = |id: u16| (id == 2).then_some([50.0, 60.0]);
        place_world_parts(&mut model, HudCamera::default(), None, &at);
        assert_eq!(model.others[0].position, [50.0, 60.0]);
        assert_eq!(model.others[1].position, [7.0, 0.0], "unknown: kept");
        assert_eq!(
            model.focus_character.map(|f| f.position),
            Some([50.0, 60.0])
        );
    }
}

/// True when the segment `eye`→`target` crosses one of the LOS segments
/// (proper crossing; touching an end does not count).
fn los_blocked(eye: [f32; 2], target: [f32; 2], segments: &[[f32; 4]]) -> bool {
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    segments.iter().any(|s| {
        let (p, q) = ([s[0], s[1]], [s[2], s[3]]);
        let d1 = cross(p, q, eye);
        let d2 = cross(p, q, target);
        let d3 = cross(eye, target, p);
        let d4 = cross(eye, target, q);
        d1 * d2 < 0.0 && d3 * d4 < 0.0
    })
}

#[cfg(test)]
mod los_tag_tests {
    use super::los_blocked;

    #[test]
    fn a_wall_between_eye_and_character_hides_the_tag() {
        let wall = [[100.0, -50.0, 100.0, 50.0]];
        assert!(los_blocked([0.0, 0.0], [200.0, 0.0], &wall));
        assert!(!los_blocked([0.0, 0.0], [50.0, 0.0], &wall));
        // Past the wall's end the view is open.
        assert!(!los_blocked([0.0, 0.0], [200.0, 200.0], &wall));
        assert!(!los_blocked([0.0, 0.0], [200.0, 0.0], &[]));
    }
}

#[cfg(test)]
mod crosshair_install_tests {
    use super::*;
    use abyssal_platform::GameInstall;
    use abyssal_sim::sim::characters::MovementInput;
    use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
    use abyssal_sim::sim::{EntityOrder, HullState};
    use abyssal_sim::{SimOptions, World};
    use abyssal_ui::DrawCmd;
    use abyssal_ui::hud::character::world::{draw_crosshair, place_crosshair};

    /// The crosshair and the pointer as drawn: their quad centres (§13.3
    /// draw, both around the sprite origin).
    fn drawn(c: &CrosshairModel, camera: &HudCamera, mouse: [f32; 2]) -> Vec<[f32; 2]> {
        let size = c.crosshair.as_ref().map(|i| [i.source[2], i.source[3]]);
        let place = place_crosshair(c, camera, mouse, size);
        let mut list = UiDrawList::new((1920, 1080));
        draw_crosshair(&mut list, c, &place, mouse);
        list.cmds
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCmd::Quad { dst, .. } => Some([dst[0] + dst[2] / 2.0, dst[1] + dst[3] / 2.0]),
                _ => None,
            })
            .collect()
    }

    /// Every vanilla item prefab with crosshair sprites (handheld ranged
    /// weapons and turrets, §13.3, `turrets.md` §13):
    /// - both sprites load (texture found, source rectangle inside it);
    /// - with a settled aim, i.e. the barrel line through the cursor, the
    ///   crosshair and the pointer are drawn concentric at the cursor;
    /// - every handheld one, held and aimed by a human in Humpback until the
    ///   aim settles, goes through the HUD's own path (simulation aim → model
    ///   → placement → draw): its crosshair lies on the barrel line at the
    ///   cursor's distance from the barrel. The barrel line is parallel to
    ///   the aim line from the shoulder to the cursor but offset from it by
    ///   the weapon's `aimpos`/`barrelpos` (`holdable.md` §6.2, HW §3.3), so
    ///   the remaining offset of the crosshair from the pointer is the
    ///   distance of the cursor from the barrel line; it is printed per
    ///   weapon.
    ///
    /// `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal --bin
    /// abyssal crosshair_install -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    #[allow(clippy::print_stderr)]
    fn every_vanilla_crosshair_is_drawn_concentric_on_a_settled_aim() {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = crate::play::load_content(&install, &Settings::default()).expect("content");
        let root = install.root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let resolve = |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
        let mut sizes = HashMap::default();
        let camera = HudCamera {
            position: [0.0, 0.0],
            zoom: 1.3,
            screen: [1920.0, 1080.0],
            ..HudCamera::default()
        };
        let mut problems = Vec::new();
        let mut handheld = Vec::new();
        let mut count = 0;
        for (pi, p) in content.prefabs.items.iter().enumerate() {
            for c in &p.components {
                let el = &c.element;
                let has_cross = el.children_named("crosshair").next().is_some();
                let has_pointer = el.children_named("crosshairpointer").next().is_some();
                if !has_cross && !has_pointer {
                    continue;
                }
                count += 1;
                let look = crosshair_look(el, &resolve, &mut sizes);
                for (what, wanted, icon) in [
                    ("crosshair", has_cross, &look.crosshair),
                    ("pointer", has_pointer, &look.pointer),
                ] {
                    match icon {
                        None if wanted => {
                            problems.push(format!("{}: {what} does not load", p.identifier));
                        }
                        Some(i) => {
                            let size = sizes.get(i.texture.as_ref()).copied().flatten();
                            let [x, y, w, h] = i.source;
                            if size.is_none_or(|[tw, th]| {
                                x < 0.0 || y < 0.0 || x + w > tw || y + h > th
                            }) {
                                problems.push(format!(
                                    "{}: {what} source {:?} outside {size:?}",
                                    p.identifier, i.source
                                ));
                            }
                        }
                        None => {}
                    }
                }
                let turret = c.name.eq_ignore_ascii_case("turret");
                let mouse = [1400.0, 300.0];
                for barrel_screen in [[960.0f32, 540.0], [300.0, 900.0], [1800.0, 100.0]] {
                    let barrel = camera.to_world(barrel_screen);
                    let target = camera.to_world(mouse);
                    let aim = CrosshairAim {
                        barrel,
                        rotation: (target[1] - barrel[1]).atan2(target[0] - barrel[0]),
                        spread: 0.05,
                        reloading: false,
                    };
                    let model = crosshair_model(&look, aim, true, turret);
                    for q in drawn(&model, &camera, mouse) {
                        if (q[0] - mouse[0]).abs() > 0.01 || (q[1] - mouse[1]).abs() > 0.01 {
                            problems.push(format!(
                                "{}: part drawn at {q:?}, cursor {mouse:?}",
                                p.identifier
                            ));
                        }
                    }
                }
                if c.name.eq_ignore_ascii_case("rangedweapon") {
                    handheld.push((pi, look));
                }
            }
        }
        eprintln!("{count} crosshair components, {} handheld", handheld.len());
        assert!(count >= 31, "vanilla has 31 crosshair components: {count}");
        // The handheld ones, held and aimed in Humpback.
        let path = install.root.join("Content/Submarines/Humpback.sub");
        let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
        let mut records = World::new();
        records
            .load_submarine(&doc.root, &content.prefabs, [0.0; 2])
            .expect("loads");
        let mut not_held = Vec::new();
        for (pi, look) in &handheld {
            let identifier = &content.prefabs.items[*pi].identifier;
            let mut sim = Simulation::new(&records, &content.prefabs, SimOptions::default());
            let origin = sim
                .physics()
                .submarine_world_position(0)
                .unwrap_or([0.0; 2]);
            let world = sim.world();
            let [left, bottom, width] = world
                .resource::<EntityOrder>()
                .hulls
                .iter()
                .filter_map(|&e| world.get::<HullState>(e))
                .map(|h| {
                    [
                        h.rect.x as f32,
                        (h.rect.y - h.rect.h) as f32,
                        h.rect.w as f32,
                    ]
                })
                .max_by(|a, b| a[2].total_cmp(&b[2]))
                .expect("hulls");
            let human = sim
                .spawn_crew_human(
                    &content.characters,
                    [origin[0] + left + width * 0.25, origin[1] + bottom + 100.0],
                )
                .expect("human");
            sim.set_character_input(human, Some(MovementInput::default()));
            for _ in 0..60 {
                sim.tick();
            }
            let gun = sim
                .spawn_item_in_inventory(human, identifier)
                .expect("spawns");
            sim.hold_item(human, gun);
            let collider = |sim: &Simulation| {
                sim.snapshot()
                    .characters
                    .into_iter()
                    .find(|c| c.id == human)
                    .map(|c| c.collider.position)
                    .expect("human")
            };
            let mut offsets = Vec::new();
            for off in [[300.0f32, 0.0], [250.0, 150.0], [-300.0, -60.0]] {
                let mut cursor = [0.0; 2];
                for _ in 0..120 {
                    let at = collider(&sim);
                    cursor = [at[0] + off[0], at[1] + off[1]];
                    sim.set_character_cursor(human, Some(cursor));
                    sim.set_interaction_input(
                        human,
                        InteractionInput {
                            aim: KeyState {
                                held: true,
                                hit: false,
                            },
                            ..InteractionInput::default()
                        },
                    );
                    sim.tick();
                }
                let Some(aim) = gun_crosshair_aim(&sim, gun, false, [0.0; 2]) else {
                    not_held.push(identifier.clone());
                    break;
                };
                // The camera on the character, the cursor on screen where
                // the simulation's cursor is.
                let camera = HudCamera {
                    position: collider(&sim),
                    ..camera
                };
                let mouse = camera.to_screen(cursor);
                let model = crosshair_model(look, aim, true, false);
                let parts = drawn(&model, &camera, mouse);
                assert_eq!(parts.len(), 2, "{identifier}: crosshair and pointer");
                let [cross, pointer] = [parts[0], parts[1]];
                assert!(
                    (pointer[0] - mouse[0]).abs() < 0.01 && (pointer[1] - mouse[1]).abs() < 0.01,
                    "{identifier}: the pointer is at the cursor"
                );
                // On the barrel line, at the cursor's distance from the
                // barrel.
                let b = camera.to_screen(aim.barrel);
                let d = [aim.rotation.cos(), -aim.rotation.sin()];
                let to_cross = [cross[0] - b[0], cross[1] - b[1]];
                let across = to_cross[0] * d[1] - to_cross[1] * d[0];
                let along = to_cross[0] * d[0] + to_cross[1] * d[1];
                let range = (mouse[0] - b[0]).hypot(mouse[1] - b[1]);
                assert!(
                    across.abs() < 0.01 && (along - range).abs() < 0.01,
                    "{identifier}: crosshair off the barrel line ({across}, {along} vs {range})"
                );
                // The cursor's distance from the barrel line: the only
                // offset left between the two parts.
                let to_mouse = [mouse[0] - b[0], mouse[1] - b[1]];
                let line_gap = (to_mouse[0] * d[1] - to_mouse[1] * d[0]).abs();
                let gap = (cross[0] - pointer[0]).hypot(cross[1] - pointer[1]);
                assert!(
                    gap <= line_gap * 1.01 + 0.01,
                    "{identifier}: {gap} px apart, the barrel line passes {line_gap} px from the cursor"
                );
                offsets.push(gap);
            }
            if offsets.len() == 3 {
                eprintln!(
                    "{identifier:40} crosshair-to-pointer at zoom 1.3: {:.1} / {:.1} / {:.1} px",
                    offsets[0], offsets[1], offsets[2]
                );
            }
        }
        if !not_held.is_empty() {
            eprintln!("not in a hand after hold_item (skipped): {not_held:?}");
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
