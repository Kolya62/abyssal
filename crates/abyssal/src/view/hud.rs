// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the character HUD: the frame's model built
//! from the simulation, the content data the HUD draws (affliction icons,
//! limb figures, job icons, crosshairs), the Health key around the
//! interaction update, messages and progress bars from simulation events.
//! Rules: `docs/specs/character-hud.md`.

use std::collections::HashMap;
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
use abyssal_sim::sim::interaction::InteractionEvent;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::sim::weapons::attack::HitKind;
use abyssal_sim::sim::{CharacterSnapshot, GameId};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::character::window::WindowAction;
use abyssal_ui::hud::character::{
    BarKey, BarRequest, CarriedItem, CharHudInput, CharHudModel, CharHudOutput, CharacterHud,
    CrosshairModel, FocusCharacter, FocusItem, FocusLine, HealthKey, HudAffliction, HudCamera,
    HudHealth, HudLimb, HudLines, LabelItem, OtherCharacter, SheetIcon, TreatmentItem,
    bar_slice_of,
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
        self.0.get(tag).map(abyssal_l10n::unescape)
    }
}

/// Display name of a binding (`key-bindings.md` §6).
fn binding_name(value: &str, texts: &dyn HudTexts) -> String {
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
    let source = match el.attr("sourcerect").and_then(parse_rect) {
        Some([x, y, w, h]) if w > 0.0 && h > 0.0 => [x, y, w, h],
        _ => {
            let [w, h] = size?;
            [0.0, 0.0, w, h]
        }
    };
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
    let silhouette = health
        .children_named("meduisilhouette")
        .next()
        .or_else(|| health.children_named("sprite").next())
        .and_then(|el| {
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
        });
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
    treatment_items: HashMap<String, TreatmentItem>,
    crew: Arc<CrewContent>,
    bindings: HashMap<String, String>,
    labels_mode: InteractionLabels,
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
}

/// The client treatment cooldown (`medical-treatment.md` §8).
// Matches original behaviour: 0.5 s of wall-clock time.
const TREATMENT_COOLDOWN: std::time::Duration = std::time::Duration::from_millis(500);

impl HudView {
    /// Builds the HUD with the install's styles, fonts, texts and the
    /// affliction and job data.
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
        let slice = bar_slice_of(&ui, "CharacterHealthBar");
        let hud = CharacterHud::new(size.0, size.1, g.hud_scale, g.inventory_scale, slice);
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let resolve: Box<super::screen_effects::ContentResolve> =
            Box::new(move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path));
        let reg = Arc::clone(&content.characters.afflictions);
        let mut sizes = HashMap::new();
        let mut icons = HashMap::new();
        for (k, p) in reg.prefabs.iter().enumerate() {
            if let Some(el) = &p.icon
                && let Some(icon) = sprite_icon(el, &*resolve, &mut sizes)
            {
                icons.insert(k, icon);
            }
        }
        // Treatment candidates: every item a suitable treatment names.
        let mut treatment_items = HashMap::new();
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
        let mut bindings = HashMap::new();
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
            species: HashMap::new(),
            jobs: HashMap::new(),
            crosshairs: HashMap::new(),
            turret_aim: None,
            treatment_items,
            crew: Arc::clone(&content.crew),
            bindings,
            labels_mode: settings.gameplay.interaction_labels,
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
        })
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
                InteractionEvent::MissingItems { character, msg, .. }
                    if sim.world().get::<GameId>(*character).map(|g| g.0) == controlled
                        && !msg.is_empty() =>
                {
                    let text = self.text_or_raw(msg);
                    if let Some(s) = self.hud.message(&text, red) {
                        sounds.push(s);
                    }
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
        self.model = self.build_model(
            sim, controlled, prefabs, characters, camera, size, drift, heads,
        );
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
        self.out.clone()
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
            }
        }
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
    pub fn hide_occluded_tags(&mut self, eye: [f32; 2], segments: &[[f32; 4]]) {
        self.model
            .others
            .retain(|o| !los_blocked(eye, o.position, segments));
    }

    /// Sets the turret the controlled character operates for the next
    /// ticks (`None`: none).
    pub fn set_turret_aim(&mut self, aim: Option<TurretAim>) {
        self.turret_aim = aim;
    }

    /// Draw steps 2–4 and 6 of §4.4: prompts, labels, progress bars and
    /// the crosshair.
    pub fn draw_prompts(&mut self, list: &mut UiDrawList) {
        self.hud
            .draw_prompts(&mut self.ui, list, &self.model, &self.texts);
    }

    /// Draw step 7: the portrait box.
    pub fn draw_portrait(&mut self, list: &mut UiDrawList) {
        self.hud.draw_portrait(&mut self.ui, list, &self.model);
    }

    /// GUI pass: the health bar and icons or the health window.
    pub fn draw_health(&mut self, list: &mut UiDrawList) {
        self.hud
            .draw_health(&mut self.ui, list, &self.model, &self.texts);
    }

    /// After the inventory front layer: messages, tooltips and the cursor.
    pub fn draw_front(&mut self, list: &mut UiDrawList, cursor: Option<CursorKind>) {
        self.hud.draw_messages(&mut self.ui, list);
        self.hud
            .draw_health_tooltips(&mut self.ui, list, &self.model, &self.texts);
        self.hud
            .draw_portrait_tooltip(&mut self.ui, list, &self.model);
        if !self.hud.cursor_hidden() {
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
        let snapshot = abyssal_sim::sim::characters::snapshot(sim.world());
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
            let lines = sim
                .interaction_prompts(c, item)
                .into_iter()
                .filter(|p| !p.msg.is_empty())
                .map(|p| {
                    let t = self.texts.text(&p.msg).unwrap_or_else(|| p.msg.clone());
                    FocusLine {
                        text: resolve_inputs(&t, &name_of),
                        visible: p.visible,
                    }
                })
                .collect();
            model.focus = Some(FocusItem {
                item: item.0,
                position: draw(rect_center(rect)),
                size: [rect[2], rect[3]],
                has_sprite: p.sprite.is_some(),
                name: crate::view::inventory::item_name(p, &self.texts),
                lines,
            });
        }
        if let Some(f) = view.focused_character
            && let Some(s) = snapshot.iter().find(|x| x.id == f)
        {
            model.focus_character = Some(FocusCharacter {
                character: f.0,
                position: draw(s.collider.position),
                name: s
                    .info
                    .as_ref()
                    .map_or_else(|| s.species.clone(), |i| i.name.clone()),
                name_color: self.name_color(s, my_team),
                can_grab: sim.can_drag_character(c, f),
                can_heal: sim.can_heal_character(c, f),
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
                        name: crate::view::inventory::item_name(p, &self.texts),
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
        for s in &snapshot {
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
            if s.info.is_none() && !damaged {
                continue;
            }
            let friendly = s.info.as_ref().is_some_and(|i| i.team == my_team);
            let show_bar = damaged && friendly;
            model.others.push(OtherCharacter {
                character: s.id.0,
                position: p,
                name: s.info.as_ref().map(|i| i.name.clone()),
                name_color: self.name_color(s, my_team),
                alive: s.alive,
                health: if show_bar { ratio } else { None },
                focused: view.focused_character == Some(s.id),
            });
        }
        // Crosshair (§13.3); an operated turret's crosshair along its
        // barrel (`turrets.md` §13), the pointer at the cursor.
        if let Some(t) = self.turret_aim
            && let Some(look) = self.crosshair_look_of(prefabs, t.prefab, "turret")
        {
            model.crosshair = Some(CrosshairModel {
                crosshair: look.crosshair.clone(),
                pointer: look.pointer.clone(),
                scale: look.scale,
                barrel: draw(t.pivot),
                rotation: -t.rotation,
                spread: 0.0,
                reloading: t.dimmed,
                active: me.alive && !me.ragdolled,
                pointer_at_cursor_scale: true,
            });
        } else if let Some((gun, reloading)) = crate::view::weapons::held_ranged(sim, c)
            && let Some(look) = self.crosshair_look(sim, prefabs, gun)
            && let Some(aim) = sim.ranged_aim(gun)
        {
            let aim_held = self.held(&self.aim_key);
            model.crosshair = Some(CrosshairModel {
                crosshair: look.crosshair.clone(),
                pointer: look.pointer.clone(),
                scale: look.scale,
                barrel: draw(aim.barrel),
                rotation: aim.rotation,
                spread: aim.spread,
                reloading,
                active: aim_held && me.alive && !me.ragdolled && view.selected.is_none(),
                pointer_at_cursor_scale: false,
            });
        }
        // Carried items (treatment suggestions).
        if let Some(store) = sim.inventories()
            && let Some(inv) = store.character_inventory(c)
        {
            let mut todo: Vec<EntityId> = store.get(inv).map(|i| i.all_items()).unwrap_or_default();
            let mut seen = std::collections::HashSet::new();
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

    fn name_color(&self, s: &CharacterSnapshot, my_team: Team) -> Color {
        let normal = self.named("gui.TextColorNormal", Color::rgba(228, 217, 167, 255));
        let red = self.named("gui.Red", Color::rgba(255, 0, 0, 255));
        let sky = Color::rgba(135, 206, 235, 255);
        let team = s.info.as_ref().map_or(Team::None, |i| i.team);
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
        let el = &c.element;
        let look = CrosshairLook {
            crosshair: el
                .children_named("crosshair")
                .next()
                .and_then(|s| sprite_icon(s, &*self.resolve, &mut self.sizes)),
            pointer: el
                .children_named("crosshairpointer")
                .next()
                .and_then(|s| sprite_icon(s, &*self.resolve, &mut self.sizes)),
            scale: attr_f32(el, "crosshairscale").unwrap_or(1.0),
        };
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
            limb.lost = of.iter().any(|x| *x);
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
            None => (
                self.texts
                    .text(&format!("Character.{}", s.species))
                    .unwrap_or_else(|| s.species.clone()),
                None,
                None,
            ),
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
            uses_window: h.params.use_health_window,
            in_pressure: s.hull.is_none(),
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
    if p.door.is_some() {
        let open = sim
            .snapshot()
            .doors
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
