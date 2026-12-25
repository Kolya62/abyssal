// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the crew HUD: order prefabs from the
//! `Orders` content, the wheel data with game texts and sprites, the
//! frame's model from the simulation, crew and chat events, and the
//! actions (switching, orders, reports, chat lines) applied to the
//! simulation.
//! Rules: docs/specs/crew-and-orders.md, docs/specs/chat.md,
//! docs/specs/objectives-hud.md.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::orders::{OrderPrefab, OrderPrefabs};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::crew::{ChatEvent, ChatSender, ChatSound, CrewEvent, Order, OrderTarget};
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::crew::voice::MemberVoice;
use abyssal_ui::hud::crew::{
    Accuse, Art, CategoryDef, ChatLine, CrewAction, CrewHud, CrewInput, CrewKeys, CrewModel,
    CrewTexts, IssueTarget, MemberModel, ObjectiveIcon, OptionDef, OrderDef, OrderIcon,
    TeamHeading, WheelData, WheelTexts,
};
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::hud::portrait::Portrait;
use abyssal_ui::{
    Color, InputEvent, Key, MouseButton, Ui, UiDrawList, UiEvent, UiResources, UiSound,
};
use abyssal_world::missions::{RoundMissions, combat};
use abyssal_xml::Element;

/// The command UI atlas of the crew list sprites (`crew-and-orders.md`
/// §4.1 step 4: fixed path and rectangles in the original).
const COMMAND_ATLAS: &str = "Content/UI/CommandUIAtlas.png";

/// Looks up a game text with `[key]`-style placeholders.
struct Texts(TextStore);

impl Texts {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key).map(abyssal_l10n::unescape)
    }

    fn or_key(&self, key: &str) -> String {
        self.get(key).unwrap_or_else(|| key.to_owned())
    }
}

/// The part of its texture a sprite element names: the cell `sheetindex` of
/// a sheet of `sheetelementsize` cells, else `sourcerect`, else the whole
/// texture of `size` texels.
pub(crate) fn icon_source(el: &Element, size: Option<[f32; 2]>) -> Option<[f32; 4]> {
    let nums = |name: &str| -> Vec<f32> {
        el.attr(name)
            .unwrap_or("")
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect()
    };
    if let (&[i, j], &[w, h]) = (&nums("sheetindex")[..], &nums("sheetelementsize")[..])
        && w > 0.0
        && h > 0.0
    {
        return Some([i * w, j * h, w, h]);
    }
    if let &[x, y, w, h] = &nums("sourcerect")[..]
        && w > 0.0
        && h > 0.0
    {
        return Some([x, y, w, h]);
    }
    size.map(|[w, h]| [0.0, 0.0, w, h])
}

/// An icon from a content `<sprite>` element ([`icon_source`]).
pub(crate) fn sprite_icon(
    el: &Element,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    sizes: &mut HashMap<PathBuf, Option<[f32; 2]>>,
) -> Option<Icon> {
    let path = resolve(el.attr("texture")?.trim())?;
    let size = *sizes.entry(path.clone()).or_insert_with(|| {
        image::image_dimensions(&path)
            .ok()
            .map(|(w, h)| [w as f32, h as f32])
    });
    let source = icon_source(el, size)?;
    Some(Icon {
        texture: Arc::from(path.as_path()),
        source,
        origin: [0.5, 0.5],
    })
}

/// Fills a bot line (`ai-human.md` §5.2, `ai-objectives.md` lines):
/// `[roomname]` with the room name, each argument `[k]` with its value,
/// where `@key` values are text keys, `#room` is the room name and
/// `#or:a|b|c` offers items to choose from.
fn fill_line(
    text: &str,
    args: &[(String, String)],
    room: &str,
    lookup: &dyn Fn(&str) -> String,
) -> String {
    let mut out = text.replace("[roomname]", room);
    for (k, v) in args {
        let v = if v == "#room" {
            room.to_owned()
        } else if let Some(key) = v.strip_prefix('@') {
            lookup(key)
        } else if let Some(items) = v.strip_prefix("#or:") {
            choices(items, lookup)
        } else {
            v.clone()
        };
        out = out.replace(&format!("[{k}]"), &v);
    }
    out
}

/// "A, B or C" with the language's joining texts (`ai-objectives.md` §8.3
/// step 4).
fn choices(items: &str, lookup: &dyn Fn(&str) -> String) -> String {
    let join = |key: &str, a: &str, b: &str| {
        lookup(key)
            .replace("[treatment1]", a)
            .replace("[treatment2]", b)
    };
    let mut names = items
        .split('|')
        .map(|i| lookup(&format!("entityname.{i}")))
        .peekable();
    let mut out = names.next().unwrap_or_default();
    while let Some(n) = names.next() {
        let key = if names.peek().is_some() {
            "dialogrequiredtreatmentoptionsfirst"
        } else {
            "dialogrequiredtreatmentoptionslast"
        };
        out = join(key, &out, &n);
    }
    out
}

#[cfg(test)]
mod bot_line_tests {
    #[test]
    fn choices_are_joined() {
        let lookup = |k: &str| match k {
            "dialogrequiredtreatmentoptionsfirst" => "[treatment1], [treatment2]".to_owned(),
            "dialogrequiredtreatmentoptionslast" => "[treatment1] or [treatment2]".to_owned(),
            k => k.trim_start_matches("entityname.").to_uppercase(),
        };
        let fill = |v: &str| {
            let args = vec![("list".to_owned(), v.to_owned())];
            super::fill_line("I need [list]!", &args, "", &lookup)
        };
        assert_eq!(fill("#or:a"), "I need A!");
        assert_eq!(fill("#or:a|b"), "I need A or B!");
        assert_eq!(fill("#or:a|b|c|d"), "I need A, B, C or D!");
    }

    #[test]
    fn roomname_and_name_are_filled() {
        let lookup = |k: &str| match k {
            "entityname.pump" => "Pump".to_owned(),
            k => k.to_owned(),
        };
        assert_eq!(
            super::fill_line("Leak in [roomname]!", &[], "Engine room", &lookup),
            "Leak in Engine room!"
        );
        let args = vec![("name".to_owned(), "#room".to_owned())];
        assert_eq!(
            super::fill_line(
                "Can't get to the leak near [name]!",
                &args,
                "Bilge",
                &lookup
            ),
            "Can't get to the leak near Bilge!"
        );
        let args = vec![("name".to_owned(), "@entityname.pump".to_owned())];
        assert_eq!(
            super::fill_line("Can't reach [name]!", &args, "", &lookup),
            "Can't reach Pump!"
        );
    }
}

/// The order key, the UI style and the text key of an objective
/// identifier (`ai-human.md` §20.1, §23 item 31; `crew-and-orders.md`
/// §4.4): the identifier as is (lower case for the case-insensitive
/// lookups), spaces kept: `<id>objectiveicon`, `objective.<id>`. So only
/// single-word objectives (`idle`, `combat`) find a style; `find safety`
/// looks for `find safetyobjectiveicon` and shows no icon, as in the
/// original.
fn objective_keys(identifier: &str) -> (String, String, String) {
    let key = identifier.to_lowercase();
    let style = format!("{key}objectiveicon");
    let text = format!("objective.{key}");
    (key, style, text)
}

#[cfg(test)]
mod objective_icon_tests {
    #[test]
    fn keys_keep_spaces() {
        assert_eq!(
            super::objective_keys("idle"),
            (
                "idle".into(),
                "idleobjectiveicon".into(),
                "objective.idle".into()
            )
        );
        assert_eq!(
            super::objective_keys("Combat").1,
            "combatobjectiveicon".to_owned()
        );
        // The style `FindSafetyObjectiveIcon` and the text
        // `objective.findsafety` exist in the install but are never found.
        assert_eq!(
            super::objective_keys("find safety"),
            (
                "find safety".into(),
                "find safetyobjectiveicon".into(),
                "objective.find safety".into()
            )
        );
    }
}

/// A rectangle of a texture as an icon.
fn atlas_icon(path: &Path, rect: [f32; 4]) -> Icon {
    Icon {
        texture: Arc::from(path),
        source: rect,
        origin: [0.5, 0.5],
    }
}

/// Mouse and keys between frames.
#[derive(Debug, Default)]
struct InputState {
    mouse: [f32; 2],
    primary: bool,
    primary_down: bool,
    primary_clicked: bool,
    secondary: bool,
    secondary_clicked: bool,
    wheel: f32,
    held: Vec<String>,
    hits: Vec<String>,
    escape: bool,
}

/// What a frame of the crew HUD asks of the viewer.
#[derive(Debug, Clone, Default)]
pub struct CrewFrame {
    /// Switch control to this character.
    pub switch_to: Option<EntityId>,
    /// UI sounds.
    pub sounds: Vec<UiSound>,
    /// The mouse is on a crew HUD component.
    pub mouse_on_ui: bool,
    /// The command interface is open (digit keys and Escape are its).
    pub command_open: bool,
    /// The `TabMenuButton` was clicked (`tab-menu.md` §2.4).
    pub toggle_tab_menu: bool,
}

/// The crew HUD of the submarine view.
pub struct CrewView {
    ui: Ui,
    hud: CrewHud,
    texts: Texts,
    prefabs: Arc<OrderPrefabs>,
    crew: Arc<abyssal_content::jobs::CrewContent>,
    resolve: Box<super::screen_effects::ContentResolve>,
    sizes: HashMap<PathBuf, Option<[f32; 2]>>,
    job_icons: HashMap<String, Option<Icon>>,
    bindings: HashMap<&'static str, String>,
    input: InputState,
    model: CrewModel,
    hud_scale: f32,
    inventory_scale: f32,
    speech_bubbles: bool,
    sorted: bool,
    /// The mouse is on an inventory this frame.
    on_inventory: bool,
    time: f32,
    escape_used: bool,
    /// The settings file and the open states read from it
    /// (`chatopen`, `crewmenuopen`), written back when they change.
    settings_path: Option<PathBuf>,
    loaded_prefs: (bool, bool),
    /// Which creatures the player knows, with the file; how many the
    /// simulation knew and had killed when they were last compared.
    creatures: (abyssal_config::creatures::CreatureMetrics, Option<PathBuf>),
    creatures_seen: (usize, usize),
    /// Who hears the controlled character, as asked in this tick.
    hearing: ((u64, Option<EntityId>), HashMap<EntityId, bool>),
    /// Auto-hide events of the crew list and chat (`turret-hud.md` §2.2).
    hiding: abyssal_ui::hud::crew::hiding::Hiding,
    /// The campaign map is open: whether the chat was open before it.
    under_map: Option<bool>,
    /// The players on the server and their characters.
    players: Vec<Player>,
    /// Whom the player has just accused, or cleared.
    accusation: Option<(EntityId, bool)>,
    /// The server has traitors.
    traitors: bool,
    /// Whose voice the player wants to turn off or on.
    mute: Option<(EntityId, bool)>,
}

/// A player on the server who has a character (`net-voice.md` §7.3, §7.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Player {
    /// The character.
    pub character: EntityId,
    /// It is the player themself.
    pub me: bool,
    /// The player does not want to hear them.
    pub muted_here: bool,
    /// The server does not let them speak.
    pub muted_by_server: bool,
    /// The player can accuse them of being the traitor, and does so now or not.
    pub accused: Option<bool>,
}

impl CrewView {
    /// Builds the HUD: order prefabs (also given to the simulation), wheel
    /// data, texts and sprites.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
        sim: &mut Simulation,
        settings_path: Option<PathBuf>,
    ) -> anyhow::Result<Self> {
        let own = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        let texts = Texts(content.texts.store(&language));
        let resources_language = language.clone();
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
        let prefabs = Arc::clone(&content.crew.orders);
        tracing::info!("{} order prefabs", prefabs.orders.len());
        sim.set_order_prefabs(Arc::clone(&prefabs));
        sim.set_conversations(content.crew.conversations.of(&resources_language));
        let creatures = {
            use abyssal_config::creatures::CreatureMetrics;
            let path = settings_path.as_deref().map(CreatureMetrics::path_beside);
            let known = path
                .as_deref()
                .map(|p| CreatureMetrics::load(p, &content.install_root));
            (known.unwrap_or_default(), path)
        };
        sim.set_known_creatures(creatures.0.encountered.iter().cloned());
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let resolve: Box<super::screen_effects::ContentResolve> =
            Box::new(move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path));
        let controls = &settings.controls;
        let mut bindings = HashMap::default();
        for name in [
            "CrewOrders",
            "Command",
            "ContextualCommand",
            "SelectNextCharacter",
            "SelectPreviousCharacter",
            "ChatBox",
            "ActiveChat",
            "ToggleChatMode",
        ] {
            bindings.insert(name, controls.binding(name));
        }
        // The chat and crew list start from their preferences
        // (`chatopen`, `crewmenuopen`, default open; CO §4.1, CB §7.2).
        let prefs = (
            settings.gameplay.crew_menu_open,
            settings.gameplay.chat_open,
        );
        let mut hud = CrewHud::new(
            size.0,
            size.1,
            g.hud_scale,
            g.inventory_scale,
            prefs.0,
            prefs.1,
        );
        let mut view = Self {
            ui,
            texts,
            prefabs,
            crew: Arc::clone(&content.crew),
            resolve,
            sizes: HashMap::default(),
            job_icons: HashMap::default(),
            bindings,
            input: InputState::default(),
            model: CrewModel::default(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            speech_bubbles: settings.gameplay.chat_speech_bubbles,
            sorted: false,
            on_inventory: false,
            time: 0.0,
            escape_used: false,
            settings_path,
            creatures_seen: (creatures.0.encountered.len(), 0),
            hearing: Default::default(),
            creatures,
            loaded_prefs: prefs,
            hiding: Default::default(),
            under_map: None,
            players: Vec::new(),
            accusation: None,
            traitors: false,
            mute: None,
            hud: CrewHud::new(1, 1, 1.0, 1.0, true, true),
        };
        hud.data = view.wheel_data();
        hud.art = view.art();
        hud.reports = view.report_icons();
        view.model.texts = view.texts_model(controls);
        // The mode dropdown fits its widest option (`chat.md` §5).
        let pad = view
            .ui
            .resources()
            .styles
            .style("GUIDropDown")
            .map_or(0.0, |s| s.padding[0] + s.padding[2]);
        let widest = view
            .model
            .texts
            .chat_modes
            .clone()
            .iter()
            .map(|t| abyssal_ui::hud::character::paint::measure(&mut view.ui, "SmallFont", t)[0])
            .fold(0.0, f32::max);
        hud.mode_min = (widest + pad) as i32;
        view.hud = hud;
        // Debug hook until the debug console exists (`debug-console.md`):
        // `ABYSSAL_OBJECTIVES=add:<id>,add:<id>/<parent>,complete:<id>,
        // fail:<id>,remove:<id>` runs the list operations at start.
        if let Ok(ops) = std::env::var("ABYSSAL_OBJECTIVES") {
            view.debug_objectives(&ops);
        }
        Ok(view)
    }

    fn texts_model(&self, controls: &abyssal_config::ControlSettings) -> CrewTexts {
        let key_text = |tag: &str, input: &str| {
            self.texts
                .get(tag)
                .map(|t| {
                    t.replace("[key]", &controls.binding(input))
                        .replace("[Key]", &controls.binding(input))
                })
                .unwrap_or_default()
        };
        let draganddrop = self.texts.get("draganddropreports").unwrap_or_default();
        CrewTexts {
            buttons: [
                key_text("hudbutton.crewlist", "CrewOrders"),
                key_text("hudbutton.commandinterface", "Command"),
                key_text("hudbutton.tabmenu", "InfoTab"),
            ],
            chat_toggle: key_text("hudbutton.chatbox", "ChatBox"),
            command_tooltip: self.texts.get("inputtype.command").unwrap_or_default(),
            chat_modes: [
                self.texts.or_key("chatmode.Local"),
                self.texts.or_key("chatmode.Radio"),
            ],
            new_messages: self.texts.or_key("chat.shownewmessages"),
            objective_tooltip: self.texts.get("Tutorial.Objective").unwrap_or_default(),
            channel: abyssal_ui::hud::crew::channel::ChannelTexts {
                field_tooltip: self.texts.get("currentradiochannel").unwrap_or_default(),
                preset_tooltip: self.texts.get("radiochannelpreset").unwrap_or_default(),
                memory: self.texts.or_key("saveradiochannelbutton"),
                memory_tooltip: self
                    .texts
                    .get("saveradiochannelbuttontooltip")
                    .unwrap_or_default(),
                jammed: self.texts.or_key("radiojammedwarning"),
                jammed_hint: self.texts.get("hint.radiojammed").unwrap_or_default(),
            },
            report_tooltips: self
                .prefabs
                .report_buttons(self.traitors)
                .iter()
                .map(|o| format!("{}\n{}", self.order_name(&o.identifier), draganddrop))
                .collect(),
        }
    }

    fn order_name(&self, id: &str) -> String {
        self.texts.or_key(&format!("OrderName.{id}"))
    }

    fn option_names(&self, id: &str) -> Vec<String> {
        self.texts
            .get(&format!("OrderOptions.{id}"))
            .map(|t| t.split([',', '，']).map(|s| s.trim().to_owned()).collect())
            .unwrap_or_default()
    }

    fn wheel_data(&mut self) -> WheelData {
        let prefabs = Arc::clone(&self.prefabs);
        let cats = prefabs.available_categories();
        let categories = cats
            .iter()
            .map(|c| {
                let def = prefabs.category(*c);
                let title = self
                    .texts
                    .or_key(&format!("ordercategorytitle.{}", c.name()));
                let desc = self
                    .texts
                    .get(&format!("ordercategorydescription.{}", c.name()))
                    .filter(|d| !d.trim().is_empty());
                CategoryDef {
                    name: c.name().to_owned(),
                    tooltip: match desc {
                        Some(d) => format!("{title}\n{d}"),
                        None => title,
                    },
                    icon: def
                        .and_then(|d| d.sprite.as_ref())
                        .and_then(|el| sprite_icon(el, &*self.resolve, &mut self.sizes)),
                    color: def.map_or(Color::WHITE, |d| color(d.color)),
                }
            })
            .collect();
        let orders = prefabs
            .orders
            .iter()
            .map(|o| {
                let names = self.option_names(&o.identifier);
                OrderDef {
                    id: o.identifier.clone(),
                    name: self.order_name(&o.identifier),
                    category: o.category.and_then(|c| cats.iter().position(|x| *x == c)),
                    icon: o
                        .symbol
                        .as_ref()
                        .and_then(|el| sprite_icon(el, &*self.resolve, &mut self.sizes)),
                    color: color(prefabs.color_of(o)),
                    options: o
                        .options
                        .iter()
                        .enumerate()
                        .map(|(k, id)| OptionDef {
                            id: id.clone(),
                            name: names.get(k).cloned().unwrap_or_else(|| id.clone()),
                            icon: o
                                .option_sprites
                                .get(k)
                                .and_then(|el| sprite_icon(el, &*self.resolve, &mut self.sizes)),
                        })
                        .collect(),
                    manual: o.must_manually_assign,
                    crew_wide: o.target_all_characters,
                    report: o.is_report(),
                    hidden: o.hidden,
                    must_set_target: o.must_set_target,
                    needs_items: o.target_item_type.is_some()
                        || !o.target_items.is_empty()
                        || !o.option_target_items.is_empty()
                        || !o.require_items.is_empty(),
                    appropriate_jobs: o.appropriate_jobs.clone(),
                    preferred_jobs: o.preferred_jobs.clone(),
                }
            })
            .collect();
        let mouse = |k: &str| self.texts.get(k).unwrap_or_else(|| k.to_owned());
        let texts = WheelTexts {
            back: self.texts.or_key("commandui.return"),
            quick: format!(
                "{}: {}",
                mouse("Input.LeftMouse"),
                self.texts.or_key("commandui.quickassigntooltip")
            ),
            manual: format!(
                "{}: {}",
                mouse("Input.RightMouse"),
                self.texts.or_key("commandui.manualassigntooltip")
            ),
            no_targets: self.texts.or_key("commandui.novalidtargets"),
            nobody_hears: self.texts.or_key("nocharactercanhear"),
            cant_hear: self.texts.or_key("thischaractercanthear"),
        };
        let job_orders = self
            .crew
            .jobs
            .jobs
            .iter()
            .map(|j| (j.identifier.clone(), j.appropriate_orders.clone()))
            .collect();
        let cancel =
            (self.resolve)(COMMAND_ATLAS).map(|p| atlas_icon(&p, [512.0, 384.0, 128.0, 128.0]));
        WheelData {
            categories,
            orders,
            texts,
            job_orders,
            cancel,
        }
    }

    fn art(&mut self) -> Art {
        let atlas = (self.resolve)(COMMAND_ATLAS);
        let sound_icon = abyssal_ui::hud::character::paint::style_sprite(
            &self.ui,
            "GUISoundIcon",
            abyssal_ui::State::None,
        )
        .and_then(|s| {
            let r = s.sprite.source?;
            let tex = s.sprite.texture.clone()?;
            Some((
                Icon {
                    texture: tex,
                    source: [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32],
                    origin: [0.5, 0.5],
                },
                [r[2] as f32, r[3] as f32],
            ))
        });
        Art {
            job_disc: atlas
                .as_deref()
                .map(|p| atlas_icon(p, [0.0, 512.0, 128.0, 128.0])),
            previous_arrow: atlas
                .as_deref()
                .map(|p| atlas_icon(p, [128.0, 512.0, 128.0, 128.0])),
            sound_icon,
        }
    }

    fn job_icon(&mut self, job: &str) -> Option<Icon> {
        if !self.job_icons.contains_key(job) {
            let icon = self
                .crew
                .jobs
                .get(job)
                .and_then(|p| p.icon.clone())
                .and_then(|el| sprite_icon(&el, &*self.resolve, &mut self.sizes));
            self.job_icons.insert(job.to_owned(), icon);
        }
        self.job_icons.get(job).cloned().flatten()
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        let had_focus = self.ui.keyboard_focus().is_some();
        self.ui.input(ev);
        let i = &mut self.input;
        match ev {
            InputEvent::PointerMoved(p) => i.mouse = *p,
            InputEvent::Resized(w, h) if *w > 0 && *h > 0 => {
                self.ui.resize((*w, *h));
                self.hud
                    .resize(*w, *h, self.hud_scale, self.inventory_scale);
            }
            InputEvent::Button { button, pressed } => {
                match button {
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
                }
                if let Some(code) = super::interaction::mouse_code(*button) {
                    i.held.retain(|k| k != code);
                    if *pressed {
                        i.held.push(code.to_owned());
                        i.hits.push(code.to_owned());
                    }
                }
            }
            InputEvent::Wheel(lines) => i.wheel += lines,
            InputEvent::Key {
                key,
                pressed,
                code,
                repeat,
            } => {
                if *key == Key::Escape && *pressed {
                    i.escape = true;
                    if had_focus || self.hud.command.open {
                        self.escape_used = true;
                    }
                }
                if let Some(code) = code {
                    i.held.retain(|k| k != code);
                    if *pressed {
                        i.held.push(code.clone());
                        if !repeat {
                            i.hits.push(code.clone());
                        }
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

    /// Escape went to the crew HUD (a focused chat input or the open
    /// command interface); the viewer must not act on it.
    pub fn take_escape(&mut self) -> bool {
        std::mem::take(&mut self.escape_used)
    }

    /// The cursor the crew HUD asks for (`gui-layout.md` §6): e.g. the
    /// I-beam over the chat input or the radio channel field; `None` when
    /// it shows the default cursor.
    pub fn cursor_kind(&self) -> Option<abyssal_ui::CursorKind> {
        let kind = self.ui.cursor_kind();
        (kind != abyssal_ui::CursorKind::Default).then_some(kind)
    }

    /// The top-left buttons, their selected states and whether the
    /// command button is disabled (the tab menu draws them above its
    /// blocker, `tab-menu.md` §2.5); also marks the tab button selected.
    pub fn top_buttons(&mut self, tab_menu_open: bool) -> ([abyssal_ui::Rect; 3], [bool; 3], bool) {
        self.hud.tab_menu_open = tab_menu_open;
        let sprite = abyssal_ui::hud::character::paint::style_sprite(
            &self.ui,
            "CrewListToggleButton",
            abyssal_ui::State::None,
        )
        .and_then(|s| s.sprite.source)
        .map_or([111, 66], |r| [r[2], r[3]]);
        (
            abyssal_ui::hud::crew::layout::top_buttons(&self.hud.layout, sprite),
            [self.hud.list.open, self.hud.command.open, tab_menu_open],
            !self.model.can_issue,
        )
    }

    /// The room right of the line about respawns, which stands behind the
    /// button `last` (`net-campaign.md` §14.5).
    pub fn beside_notice(&self, last: abyssal_ui::Rect) -> abyssal_ui::Rect {
        let r = abyssal_ui::hud::crew::layout::notice(&self.hud.layout, last);
        abyssal_ui::Rect::new(r.x + r.w, r.y, r.w, r.h)
    }

    /// The campaign map opened over the HUD, or it is gone. The chat closes
    /// with it, its button stays; without the map it is as it was before
    /// (`campaign-ui/01-campaign-map.md` §2.3).
    pub fn set_under_map(&mut self, map: bool) {
        match (map, self.under_map) {
            (true, None) => {
                self.under_map = Some(self.hud.chat.open);
                self.hud.chat.open = false;
            }
            (false, Some(open)) => {
                self.under_map = None;
                self.hud.chat.open = open;
                self.ui.release_focus();
            }
            _ => {}
        }
    }

    /// The chat's toggle button and its input (tests).
    #[cfg(test)]
    pub(super) fn chat_parts(&self) -> [abyssal_ui::Rect; 2] {
        let l = self.hud.chat_layout();
        [self.hud.chat.toggle_rect(&l), l.input]
    }

    /// A point on the name in a character's row (tests).
    #[cfg(test)]
    pub(super) fn row_point(&self, character: EntityId) -> Option<[f32; 2]> {
        let rows = self.hud.list.visible_rows(&self.model);
        let row = rows
            .iter()
            .position(|&i| self.hud.list.rows[i].id == character.0)?;
        let layout = self.hud.list_layout();
        let r = self.hud.list.row_rect(&layout, row, self.hud.layout.p);
        let name = self.hud.row_layout().name;
        Some([(r.x + name.x + 3) as f32, r.center()[1] as f32])
    }

    /// A point on the entry of an open player's menu (tests).
    #[cfg(test)]
    pub(super) fn menu_entry(&self) -> Option<[f32; 2]> {
        let r = self.ui.context_menu_option(0)?;
        Some([r.center()[0] as f32, r.center()[1] as f32])
    }

    /// The chat is open (tests).
    #[cfg(test)]
    pub(super) fn chat_open(&self) -> bool {
        self.hud.chat.open
    }

    /// A game text in the player's language.
    pub fn game_text(&self, key: &str) -> Option<String> {
        self.texts.get(key)
    }

    /// The chat input has the keyboard focus.
    pub fn has_text_focus(&self) -> bool {
        self.ui.keyboard_focus().is_some()
    }

    fn binding_hit(&self, name: &str) -> bool {
        let b = self.bindings.get(name).map_or("None", String::as_str);
        self.input.hits.iter().any(|h| h.eq_ignore_ascii_case(b))
    }

    fn binding_held(&self, name: &str) -> bool {
        let b = self.bindings.get(name).map_or("None", String::as_str);
        self.input.held.iter().any(|h| h.eq_ignore_ascii_case(b))
    }

    /// Takes the crew events of the simulation (rows, orders) and the chat
    /// events (messages, bubbles); call once per frame before
    /// [`Self::update`].
    pub fn sim_events(&mut self, sim: &mut Simulation) -> Vec<UiSound> {
        let mut sounds = Vec::new();
        for ev in sim.take_crew_events() {
            match ev {
                CrewEvent::Added(id) => self.hud.list.add(id.0),
                CrewEvent::Died(id) => self.hud.list.died(id.0),
                CrewEvent::Removed { character, row } => {
                    if row {
                        self.hud.list.remove(character.0);
                    }
                }
                CrewEvent::OrdersChanged {
                    character,
                    incoming,
                } => {
                    let current: Vec<OrderIcon> = sim
                        .character_orders(character)
                        .iter()
                        .map(|o| self.order_icon(o))
                        .collect();
                    let incoming = incoming.map(|o| self.order_icon(&o));
                    if let Some(row) = self.hud.list.row_mut(character.0) {
                        row.orders_changed(&current, incoming.as_ref());
                    }
                }
                CrewEvent::Controlled(_) => {}
            }
        }
        // Bot lines (`ai-human.md` §5.2, §11.9; `chat.md` §4.2): the game
        // text with its replacements, spoken through the queue. `[roomname]`
        // is the line's hull (the target's), else the speaker's hull, named
        // by the room name rules (`room_name`).
        for line in sim.take_ai_lines() {
            let text = self
                .texts
                .get(&line.identifier)
                .or_else(|| self.texts.get(line.fallback?));
            let Some(text) = text else {
                tracing::debug!("bot line {} has no text", line.identifier);
                continue;
            };
            let hull = line
                .hull
                .or_else(|| sim.member_state(line.speaker).and_then(|m| m.hull));
            let room = self.room_name(sim, hull);
            let texts = &self.texts;
            let text = fill_line(&text, &line.args, &room, &|k| texts.or_key(k));
            let kind = line
                .order
                .then_some(abyssal_sim::sim::crew::ChatKind::Order);
            sim.speak(
                line.speaker,
                &text,
                kind,
                line.delay,
                Some(&line.key),
                line.min_interval,
            );
        }
        for ev in sim.take_chat_events() {
            match ev {
                ChatEvent::Message(m) => {
                    let speaker = match m.sender {
                        Some(ChatSender::Character(c)) => Some(c),
                        _ => None,
                    };
                    let job_color = speaker
                        .and_then(|c| sim.member_state(c))
                        .and_then(|s| s.job)
                        .and_then(|j| self.crew.jobs.get(&j).map(|p| p.ui_color))
                        .map(color);
                    let sound = match m.kind.sound() {
                        ChatSound::Chat => UiSound::ChatMessage,
                        ChatSound::Radio => UiSound::RadioMessage,
                        ChatSound::Dead => UiSound::DeadMessage,
                    };
                    let time = jiff::Zoned::now().strftime("[%H:%M] ").to_string();
                    let line = ChatLine {
                        sender: m.sender_name.clone(),
                        sender_job_color: job_color,
                        text: m.text.clone(),
                        color: color(m.color()),
                        time,
                        sound,
                    };
                    // Only the player (C) shows the speaking icon.
                    let icon = speaker
                        .filter(|c| Some(*c) == sim.controlled())
                        .map(|c| c.0);
                    sounds.push(self.hud.add_message(&mut self.ui, line, icon));
                }
                ChatEvent::Bubble {
                    entity,
                    text,
                    color: c,
                    ..
                } => {
                    if let Some(anchor) = bubble_anchor(sim, entity) {
                        self.hud.bubbles.show(
                            &mut self.ui,
                            entity.0,
                            &text,
                            color(c),
                            anchor,
                            self.speech_bubbles,
                        );
                    }
                }
                ChatEvent::Transmit { radio, text } => {
                    // Hook: the radio's chat signal (signals.md §11.5).
                    tracing::debug!("radio {} transmits {text:?}", radio.0);
                }
            }
        }
        sounds
    }

    /// One simulation tick of the speech bubbles (§10.3).
    pub fn tick(&mut self, sim: &Simulation, dt: f32) {
        // Few have something to say.
        self.hud.bubbles.update(dt, &|id| {
            let id = EntityId(id);
            let c = abyssal_sim::sim::characters::snapshot_one(sim.world(), id)?;
            Some([c.collider.position[0], c.collider.position[1] + 100.0])
        });
    }

    /// The objective icon of a bot's row (`crew-and-orders.md` §4.4 step 3,
    /// `ai-human.md` §20.1): an order objective highlights its order icon;
    /// another objective shows the option sprite, else the order symbol of
    /// an order with its identifier, else the UI style
    /// `<identifier>ObjectiveIcon`; tooltip `crewlistobjectivetooltip`
    /// with the order name or `objective.<identifier>`.
    fn objective_icon(
        &mut self,
        sim: &Simulation,
        id: EntityId,
    ) -> (Option<ObjectiveIcon>, Option<(String, String)>) {
        let Some(o) = sim.ai_objective(id) else {
            return (None, None);
        };
        if o.is_order {
            return (None, Some((o.identifier, o.option)));
        }
        let (key, style, text_key) = objective_keys(&o.identifier);
        let (icon, name) = match self.prefabs.get(&key).cloned() {
            Some(p) => {
                let el = (!o.option.is_empty())
                    .then(|| p.option_sprite(&o.option).cloned())
                    .flatten()
                    .or_else(|| p.symbol.clone());
                let icon = el.and_then(|el| sprite_icon(&el, &*self.resolve, &mut self.sizes));
                (icon, self.order_name(&p.identifier))
            }
            None => {
                let icon = self
                    .ui
                    .resources()
                    .styles
                    .style(&style)
                    .and_then(|st| st.sprites.first().map(|(_, s)| s.sprite.clone()))
                    .and_then(|sp| {
                        let texture = sp.texture?;
                        let source = sp
                            .source
                            .map(|r| r.map(|v| v as f32))
                            .unwrap_or([0.0, 0.0, sp.size[0], sp.size[1]]);
                        Some(Icon {
                            texture,
                            source,
                            origin: [0.5, 0.5],
                        })
                    });
                (icon, self.texts.or_key(&text_key))
            }
        };
        let tooltip = self
            .texts
            .get("crewlistobjectivetooltip")
            .map(|t| t.replace("[objective]", &name))
            .unwrap_or(name);
        // The frame is visible only with a sprite (§4.4 step 3).
        if icon.is_none() {
            return (None, None);
        }
        (Some(ObjectiveIcon { icon, tooltip }), None)
    }

    fn order_icon(&mut self, o: &Order) -> OrderIcon {
        let p = &o.prefab;
        let symbol = if !o.option.is_empty()
            && let Some(el) = p.option_sprite(&o.option)
        {
            Some(el.clone())
        } else {
            p.symbol.clone()
        };
        let icon = symbol.and_then(|el| sprite_icon(&el, &*self.resolve, &mut self.sizes));
        let name = self.order_name(&p.identifier);
        let option_name = (!o.option.is_empty())
            .then(|| {
                let k = p
                    .options
                    .iter()
                    .position(|x| x.eq_ignore_ascii_case(&o.option))?;
                self.option_names(&p.identifier).get(k).cloned()
            })
            .flatten();
        let tooltip = match option_name {
            Some(opt) => self
                .texts
                .get("crewlistordericontooltip")
                .map(|t| {
                    t.replace("[ordername]", &name)
                        .replace("[orderoption]", &opt)
                })
                .unwrap_or(name),
            None => name,
        };
        OrderIcon {
            identifier: p.identifier.clone(),
            option: o.option.clone(),
            priority: o.manual_priority,
            giver: o.giver.map(|g| g.0),
            icon,
            color: color(self.prefabs.color_of(p)),
            tooltip,
            colored_when_controlling_giver: p.colored_when_controlling_giver,
            dismissal: p.is_dismissal(),
        }
    }

    /// The display name of a hull's room (`[roomname]`).
    fn room_name(&self, sim: &Simulation, hull: Option<EntityId>) -> String {
        let key = hull.and_then(|h| sim.room_name_key(h)).unwrap_or_default();
        if key.is_empty() {
            return String::new();
        }
        self.texts.or_key(key)
    }

    #[allow(clippy::too_many_arguments)]
    fn issue(
        &mut self,
        sim: &mut Simulation,
        prefabs: &MapPrefabs,
        prefab: Arc<OrderPrefab>,
        option: String,
        target: OrderTarget,
        recipient: IssueTarget,
        priority: Option<i32>,
    ) {
        let Some(c) = sim.controlled() else {
            return;
        };
        let mut order = Order::new(prefab);
        order.option = option;
        order.giver = Some(c);
        order.target = target;
        let r = match recipient {
            IssueTarget::Character(id) => Some(EntityId(id)),
            IssueTarget::Quick => Some(sim.quick_assign(&order, c)),
            IssueTarget::CrewWide => None,
        };
        order.manual_priority = priority.unwrap_or_else(|| sim.new_order_priority(r, &order));
        let target_name = order
            .target_entity()
            .and_then(|t| item_name(sim, prefabs, t))
            .unwrap_or_default();
        let text = sim.order_line(&order, r, c, &target_name, &|key| self.texts.get(key));
        tracing::info!(
            "order {} ({}) to {:?}: {text}",
            order.identifier(),
            order.option,
            r.map(|r| r.0)
        );
        sim.issue_order(r, order, &text, true);
    }

    /// Writes down creatures met or killed for the first time.
    fn remember_creatures(&mut self, sim: &Simulation) {
        let Some((met, killed)) = sim.known_creatures(self.creatures_seen) else {
            return;
        };
        self.creatures_seen = (met.len(), killed.len());
        let (metrics, path) = &mut self.creatures;
        if metrics.add(met, killed)
            && let Some(p) = path
            && let Err(e) = metrics.save(p)
        {
            tracing::warn!("cannot save {}: {e}", p.display());
        }
    }

    /// One frame: model, update, actions.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        prefabs: &MapPrefabs,
        health_window: bool,
        hud_shown: bool,
        fires: &[abyssal_sim::sim::FireSnapshot],
        heads: &dyn Fn(EntityId) -> Option<Portrait>,
        dt: f32,
    ) -> CrewFrame {
        let mut frame = CrewFrame::default();
        self.time += dt;
        self.remember_creatures(sim);
        let c = sim.controlled();
        // Crew init: rows sorted by the saved index (§4.7).
        if !self.sorted && !self.hud.list.rows.is_empty() {
            self.sorted = true;
            let renumbered =
                abyssal_ui::hud::crew::list::sort_by_index(&mut self.hud.list.rows, &|id| {
                    sim.member_state(EntityId(id)).map(|m| m.list_index)
                });
            for (id, i) in renumbered {
                sim.set_crew_list_index(EntityId(id), i);
            }
        }
        // HUD hiding by the selected item (`turret-hud.md` §2.2): the crew
        // list hides when an item is selected and returns when none is; the
        // chat hides once at the first focus target of a controller use
        // and returns when that use ends.
        let cond = c.map(|c| sim.hud_conditions(c)).unwrap_or_default();
        let ev = self.hiding.step(
            c.map(|c| c.0),
            abyssal_ui::hud::crew::hiding::Conditions {
                selected: cond.selected.is_some(),
                controller_user: controller_user(sim, c),
                hide_hud: cond.hide_hud,
                locked: cond.locked,
                focus: cond.focus,
            },
        );
        if let Some(hide) = ev.crew_list {
            self.hud.hide_crew_list(hide);
        }
        if let Some(hide) = ev.chat {
            self.hud.hide_chat(hide);
        }
        self.build_model(
            sim,
            prefabs,
            health_window,
            hud_shown,
            fires,
            heads,
            cond.locked,
        );
        let typing = self.ui.keyboard_focus().is_some();
        let digit = |d: usize| {
            let code = format!("D{d}");
            self.input
                .hits
                .iter()
                .any(|h| h.eq_ignore_ascii_case(&code))
        };
        let keys = CrewKeys {
            crew_orders: !typing && self.binding_hit("CrewOrders"),
            command_held: self.binding_held("Command"),
            command_hit: self.binding_hit("Command"),
            contextual: self.binding_held("ContextualCommand"),
            next: !typing && self.binding_hit("SelectNextCharacter"),
            previous: !typing && self.binding_hit("SelectPreviousCharacter"),
            chat_box: !typing && self.binding_hit("ChatBox"),
            active_chat: !typing && self.binding_hit("ActiveChat"),
            toggle_mode: !typing && self.binding_hit("ToggleChatMode"),
            escape: self.input.escape,
            digits: std::array::from_fn(|d| !typing && digit(d)),
            shift_held: self
                .input
                .held
                .iter()
                .any(|h| h.eq_ignore_ascii_case("LeftShift")),
            up: typing && self.input.hits.iter().any(|h| h.eq_ignore_ascii_case("Up")),
            down: typing
                && self
                    .input
                    .hits
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case("Down")),
        };
        let input = CrewInput {
            mouse: self.input.mouse,
            primary_down: self.input.primary_down,
            primary_held: self.input.primary,
            primary_clicked: self.input.primary_clicked,
            secondary_clicked: self.input.secondary_clicked,
            wheel: std::mem::take(&mut self.input.wheel),
            keys,
            dt,
        };
        self.input.primary_down = false;
        self.input.primary_clicked = false;
        self.input.secondary_clicked = false;
        self.input.escape = false;
        self.input.hits.clear();
        let events: Vec<UiEvent> = self.ui.update(dt);
        let out = self.hud.update(&mut self.ui, &self.model, &input, &events);
        frame.sounds.extend(self.ui.take_sounds());
        frame.mouse_on_ui = out.mouse_on_ui;
        frame.command_open = out.command_open;
        let order_prefabs = Arc::clone(&self.prefabs);
        for a in out.actions {
            match a {
                CrewAction::Select(id) => frame.switch_to = Some(EntityId(id)),
                CrewAction::Sound(s) => frame.sounds.push(s),
                CrewAction::OpenCommand { .. } | CrewAction::PlayerMenu(_) => {}
                CrewAction::Mute { character, muted } => {
                    self.mute = Some((EntityId(character), muted));
                }
                CrewAction::Accuse { character, on } => {
                    self.accusation = Some((EntityId(character), on));
                }
                CrewAction::ToggleTabMenu => frame.toggle_tab_menu = true,
                CrewAction::Issue {
                    order,
                    option,
                    target,
                    recipient,
                } => {
                    if let Some(p) = order_prefabs.get(&order) {
                        let t =
                            target.map_or(OrderTarget::None, |t| OrderTarget::Entity(EntityId(t)));
                        self.issue(sim, prefabs, Arc::clone(p), option, t, recipient, None);
                    }
                }
                CrewAction::Reissue { character, order } => {
                    if let Some(p) = order_prefabs.get(&order.identifier) {
                        self.issue(
                            sim,
                            prefabs,
                            Arc::clone(p),
                            order.option,
                            OrderTarget::None,
                            IssueTarget::Character(character),
                            None,
                        );
                    }
                }
                CrewAction::Dismiss { character, order } => {
                    if let Some(p) = order_prefabs.dismissal() {
                        let option = if order.option.is_empty() {
                            order.identifier.clone()
                        } else {
                            format!("{}.{}", order.identifier, order.option)
                        };
                        self.issue(
                            sim,
                            prefabs,
                            Arc::clone(p),
                            option,
                            OrderTarget::None,
                            IssueTarget::Character(character),
                            Some(order.priority),
                        );
                    }
                }
                CrewAction::Report(id) => {
                    // §9.4: C's sub must exist; the report targets C's hull.
                    let hull = c.and_then(|c| sim.member_state(c)).and_then(|m| m.hull);
                    if let (Some(p), Some(h)) = (order_prefabs.get(&id), hull) {
                        self.issue(
                            sim,
                            prefabs,
                            Arc::clone(p),
                            String::new(),
                            OrderTarget::Entity(h),
                            IssueTarget::CrewWide,
                            Some(3),
                        );
                    }
                }
                CrewAction::Renumber(v) => {
                    for (id, i) in v {
                        sim.set_crew_list_index(EntityId(id), i);
                    }
                }
                CrewAction::SendChat {
                    message,
                    typed,
                    radio,
                } => {
                    sim.send_player_chat(&message, &typed, radio);
                }
                CrewAction::SetChannel { item, channel } => {
                    sim.set_radio_channel(EntityId(item), channel);
                }
                CrewAction::StorePreset {
                    item,
                    index,
                    channel,
                } => {
                    sim.set_radio_preset(EntityId(item), index, channel);
                }
            }
        }
        frame
    }

    #[allow(clippy::too_many_arguments)]
    fn build_model(
        &mut self,
        sim: &mut Simulation,
        prefabs: &MapPrefabs,
        health_window: bool,
        hud_shown: bool,
        fires: &[abyssal_sim::sim::FireSnapshot],
        heads: &dyn Fn(EntityId) -> Option<Portrait>,
        locked: bool,
    ) {
        let c = sim.controlled();
        let cs = c.and_then(|c| sim.member_state(c));
        let wheel = self.hud.command.open;
        let mut ids: Vec<EntityId> = sim.crew_members();
        for r in &self.hud.list.rows {
            if !ids.contains(&EntityId(r.id)) {
                ids.push(EntityId(r.id));
            }
        }
        let player_team = cs
            .as_ref()
            .map(|s| s.team)
            .filter(|t| *t != abyssal_content::jobs::Team::None)
            .unwrap_or(abyssal_content::jobs::Team::Team1);
        let now = (sim.ticks(), c);
        if self.hearing.0 != now {
            self.hearing = (now, HashMap::default());
        }
        let mut members = Vec::new();
        for id in ids {
            let Some(s) = sim.member_state(id) else {
                continue;
            };
            // In a duel the other team is nobody's crew.
            if sim.duel().is_some() && s.team != player_team {
                continue;
            }
            let job = s.job.clone().unwrap_or_default();
            let prefab = self.crew.jobs.get(&job).cloned();
            let job_name = if job.is_empty() {
                String::new()
            } else {
                self.texts.or_key(&format!("JobName.{job}"))
            };
            let job_color = prefab.as_ref().map_or(Color::WHITE, |p| color(p.ui_color));
            // Hearing is needed when the wheel opens (node blocking,
            // shortcuts), so it is kept current every tick.
            let known = self.hearing.1.get(&id).copied();
            let hears = match (c, known) {
                (_, Some(h)) => h,
                (Some(c), None) => sim.can_hear(id, c),
                (None, None) => true,
            };
            self.hearing.1.insert(id, hears);
            let orders: Vec<OrderIcon> = sim
                .character_orders(id)
                .iter()
                .map(|o| self.order_icon(o))
                .collect();
            // Orders and objectives of players are their own business.
            let player = self.players.iter().any(|p| p.character == id);
            let (objective, highlight) = if player || Some(id) == c {
                (None, None)
            } else {
                self.objective_icon(sim, id)
            };
            let tooltip = if job.is_empty() {
                String::new()
            } else {
                self.texts
                    .get("crewlistelementtooltip")
                    .map(|t| t.replace("[name]", &s.name).replace("[job]", &job_name))
                    .map(|t| {
                        let [r, g, b, _] = job_color.to_f32().map(|v| (v * 255.0) as u8);
                        format!("‖color:{r},{g},{b}‖{t}‖end‖")
                    })
                    .unwrap_or_default()
            };
            members.push(MemberModel {
                id: id.0,
                name: s.name.clone(),
                job_icon: self.job_icon(&job),
                head: heads(id),
                job,
                job_name,
                job_color,
                alive: s.alive,
                incapacitated: s.incapacitated,
                removed: s.removed,
                player_team: s.team == player_team || s.team == abyssal_content::jobs::Team::None,
                hears_c: hears,
                orders,
                tooltip,
                objective,
                highlight,
                voice: self.member_voice(id),
                accuse: self.accuse(id),
            });
        }
        let can_issue = cs.as_ref().is_some_and(|s| s.speech_impediment < 100.0);
        // `crew-and-orders.md` §7.1.
        let selected = c.and_then(|c| sim.hud_conditions(c).selected);
        let command_key_off =
            self.on_inventory || selected.is_some_and(|i| keeps_the_command_key(sim, prefabs, i));
        // Report buttons (§8.2): C in a hull of a submarine of C's team,
        // speech impediment < 100, a usable radio; hidden while the HUD is
        // locked (`turret-hud.md` §2.2). Wrecks are not flagged yet.
        let sub_team = cs.as_ref().and_then(|s| s.sub).and_then(|i| {
            sim.world()
                .get_resource::<abyssal_sim::sim::info::SubAccess>()
                .and_then(|a| a.0.get(i).map(|x| x.team))
        });
        let can_report = c.is_some_and(|c| sim.can_use_radio(c))
            && cs.as_ref().is_some_and(|s| {
                s.hull.is_some() && s.speech_impediment < 100.0 && sub_team == Some(s.team)
            })
            && !locked;
        let hull = cs.as_ref().and_then(|s| s.hull);
        let report_glow = self
            .hud
            .reports
            .iter()
            .map(|(id, _, _)| match id.as_str() {
                "reportfire" => hull.is_some_and(|h| fires.iter().any(|f| f.hull == h)),
                "reportbreach" => hull.is_some_and(|h| hull_breached(sim, h)),
                "reportintruders" => hull.is_some_and(|h| sim.intruders_in(h, player_team, c)),
                _ => false,
            })
            .collect();
        // Matching targets: only the wheel reads them (§7.4.2, §7.5). They
        // are looked for among all items, so not while it can neither be
        // open nor open in this frame (its key, or a click).
        let sub = cs.as_ref().and_then(|s| s.sub).unwrap_or(0);
        let i = &self.input;
        let clicks = i.primary || i.primary_down || i.primary_clicked || i.secondary_clicked;
        let needed = wheel || clicks || self.binding_held("Command");
        let targets: Vec<(String, Vec<u16>)> = self
            .prefabs
            .orders
            .iter()
            .filter(|o| needed && o.must_set_target)
            .map(|o| (o.identifier.clone(), matching_items(sim, prefabs, o, sub)))
            .collect();
        let (shortcut_reactor, shortcut_steer) = if needed {
            machine_shortcuts(sim, prefabs, sub)
        } else {
            (None, None)
        };
        let active_reports = sim
            .active_orders()
            .iter()
            .filter(|a| a.order.prefab.is_report())
            .map(|a| a.order.identifier().to_owned())
            .collect();
        let controlled_orders = cs
            .as_ref()
            .and_then(|s| s.job.as_ref())
            .and_then(|j| self.crew.jobs.get(j))
            .map(|p| p.appropriate_orders.clone())
            .unwrap_or_default();
        let texts = std::mem::take(&mut self.model.texts);
        let notice = self.model.notice.take();
        let score = self.model.score.take();
        let team = self.model.team.take();
        self.model = CrewModel {
            notice,
            score,
            team,
            controlled: c.map(|c| c.0),
            can_issue,
            command_key_off,
            switch_allowed: sim.crew_switch_allowed(),
            list_shown: !members.is_empty() && !health_window,
            members,
            hud_shown,
            map_open: self.under_map.is_some(),
            can_report,
            report_glow,
            dead_or_mute: cs
                .as_ref()
                .is_some_and(|s| !s.alive || s.speech_impediment >= 100.0),
            targets,
            assault_available: false,
            active_reports,
            controlled_orders,
            shortcut_reactor,
            shortcut_steer,
            mouse_on_portrait: false,
            texts,
            time: self.time,
            radio: c.and_then(|c| sim.chat_radio(c)).map(|r| {
                abyssal_ui::hud::crew::channel::RadioModel {
                    item: r.item.0,
                    channel: r.channel,
                    memory: r.memory,
                    jammed: r.jammed,
                }
            }),
        };
    }

    /// Icons of the crew's active orders and of the character's own top
    /// order at their targets (`character-hud.md` §11.3).
    pub fn draw_order_icons(
        &mut self,
        list: &mut UiDrawList,
        sim: &Simulation,
        me: EntityId,
        camera: &abyssal_ui::hud::character::model::HudCamera,
        drift: [f32; 2],
    ) {
        use abyssal_sim::sim::ai::enemy::perception;
        use abyssal_ui::hud::character::indicators::{self, Indicators, OrderIcon};
        // Matches original behaviour: targets in another submarine are shown
        // up to this distance only.
        const OTHER_SUB: f32 = 1000.0;
        let world = sim.world();
        let entity = |id| abyssal_sim::sim::ai::items::entity_of(world, id);
        let Some(who) = entity(me) else { return };
        let Some(my_pos) = perception::world_pos(world, who) else {
            return;
        };
        let my_sub = perception::sub_of(world, who);
        let mut orders: Vec<(Order, Option<Option<f32>>)> = sim
            .active_orders()
            .into_iter()
            .map(|a| (a.order, Some(a.fade_out)))
            .collect();
        orders.extend(
            sim.character_orders(me)
                .into_iter()
                .next()
                .map(|o| (o, None)),
        );
        let mut icons: Vec<OrderIcon> = Vec::new();
        let mut counts: Vec<(OrderTarget, usize)> = Vec::new();
        for (order, active) in orders {
            let p = &order.prefab;
            let mine = order.giver == Some(me)
                || self
                    .model
                    .controlled_orders
                    .iter()
                    .any(|o| o.eq_ignore_ascii_case(&p.identifier));
            if p.is_report() && !mine {
                continue;
            }
            let shown_at = sim.order_icon_target(&order);
            let target = shown_at.and_then(entity);
            if let Some(id) = order.target_entity()
                && !p.draw_icon_when_contained
                && sim.item_draw_state(id).is_some_and(|s| {
                    !matches!(s.place, abyssal_sim::sim::item_view::ItemPlace::Free)
                })
            {
                continue;
            }
            let (pos, sub) = match (&order.target, target) {
                (OrderTarget::Position { pos, hull }, _) => (
                    *pos,
                    hull.and_then(entity)
                        .and_then(|h| perception::sub_of(world, h)),
                ),
                (_, Some(e)) => match perception::world_pos(world, e) {
                    Some(pos) => (pos, perception::sub_of(world, e)),
                    None => continue,
                },
                _ => continue,
            };
            let far = (pos[0] - my_pos[0]).hypot(pos[1] - my_pos[1]);
            if sub != my_sub && far > OTHER_SUB {
                continue;
            }
            let (alpha, small) = match active {
                Some(fade) => (indicators::order_alpha(fade, my_pos, pos), fade.is_none()),
                None => (1.0, false),
            };
            if alpha <= 0.0 {
                continue;
            }
            let Some(icon) = p
                .symbol
                .as_ref()
                .and_then(|el| sprite_icon(el, &*self.resolve, &mut self.sizes))
            else {
                continue;
            };
            let at = shown_at.map_or_else(|| order.target.clone(), OrderTarget::Entity);
            let nth = match counts.iter_mut().find(|(t, _)| *t == at) {
                Some((_, n)) => {
                    *n += 1;
                    *n - 1
                }
                None => {
                    counts.push((at, 1));
                    0
                }
            };
            let [r, g, b, a] = p.color_with(&self.prefabs.categories);
            icons.push(OrderIcon {
                position: [pos[0] - drift[0], pos[1] - drift[1]],
                icon,
                color: Color::rgba(r, g, b, a),
                alpha,
                small,
                nth,
            });
        }
        indicators::draw_orders(
            &mut self.ui,
            list,
            &mut Indicators::default(),
            camera,
            &icons,
        );
    }

    /// Draws the speech bubbles (world pass, `chat.md` §10.3).
    pub fn draw_bubbles(
        &mut self,
        list: &mut UiDrawList,
        camera: &abyssal_render::world::Camera,
        size: (u32, u32),
        drift: [f32; 2],
        alpha: f32,
    ) {
        let project =
            |p: [f32; 2]| camera.world_to_screen([p[0] - drift[0], p[1] - drift[1]], size);
        self.hud.bubbles.draw(
            &mut self.ui,
            list,
            alpha,
            camera.zoom,
            self.input.mouse,
            &project,
        );
    }

    /// Draws the crew list, buttons, chat box, reports and objectives.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.hud.draw(&mut self.ui, list, &self.model);
        self.hud.draw_input(&mut self.ui, list, &self.model);
    }

    /// Draws the command interface and the crew HUD tooltip (on top).
    pub fn draw_front(&mut self, list: &mut UiDrawList) {
        self.hud.draw_command(&mut self.ui, list);
        self.hud.draw_tooltip(&mut self.ui, list);
    }

    /// How two teams stand and which one is the player's, until the next frame.
    pub fn set_fight(&mut self, sim: &Simulation, missions: &RoundMissions) {
        self.model.score = score_of(missions);
        let me = sim.controlled().and_then(|c| sim.character_info(c));
        let fight = missions.combat().zip(me.map(|i| i.team));
        self.model.team = fight.map(|((prefab, _), team)| {
            let second = team == combat::TEAMS[1];
            let sign = abyssal_ui::hud::crew::score::SIGNS[usize::from(second)];
            let style = self.ui.resources().styles.style(sign);
            TeamHeading {
                name: combat::team_name(&|k| self.texts.get(k), prefab, team),
                second,
                color: style.map_or(Color::WHITE, |s| s.color),
            }
        });
    }

    /// The line beside the top buttons, until the next one.
    pub fn set_notice(&mut self, notice: Option<(String, f32)>) {
        self.model.notice = notice;
    }

    /// Who plays which character on the server.
    pub fn set_players(&mut self, players: impl Iterator<Item = Player>) {
        self.players.clear();
        self.players.extend(players);
    }

    fn member_voice(&self, character: EntityId) -> Option<MemberVoice> {
        let p = self.players.iter().find(|p| p.character == character)?;
        let why = match (p.muted_here, p.muted_by_server) {
            (true, _) => Some("MutedLocally"),
            (_, true) => Some("MutedGlobally"),
            _ => None,
        };
        let entry = if p.muted_here { "Unmute" } else { "Mute" };
        Some(MemberVoice {
            muted: why.map(|key| self.texts.or_key(key)),
            menu: (!p.me).then(|| self.texts.or_key(entry)),
        })
    }

    /// The tick box that accuses a player (`net-traitors.md` §5).
    fn accuse(&self, character: EntityId) -> Option<Accuse> {
        let player = self.players.iter().find(|p| p.character == character)?;
        let (title, why) = ("traitor.blamebutton", "traitor.blamebutton.tooltip");
        let [title, why] = [title, why].map(|key| self.texts.or_key(key));
        Some(Accuse {
            on: player.accused?,
            tooltip: format!("‖color:255,255,255‖{title}‖color:end‖\n{why}"),
        })
    }

    /// Whom the player has just accused in the crew list, or cleared.
    pub fn take_accusation(&mut self) -> Option<(EntityId, bool)> {
        self.accusation.take()
    }

    /// The server has traitors: they can be reported.
    pub fn set_traitors(&mut self, on: bool) {
        if self.traitors != on {
            self.traitors = on;
            self.hud.reports = self.report_icons();
        }
    }

    /// The report buttons (`crew-and-orders.md` §8.2).
    fn report_icons(&mut self) -> Vec<(String, Option<Icon>, Color)> {
        let mut icons = Vec::new();
        for o in self.prefabs.report_buttons(self.traitors) {
            let el = o.symbol.as_ref();
            let icon = el.and_then(|el| sprite_icon(el, &*self.resolve, &mut self.sizes));
            icons.push((o.identifier.clone(), icon, color(self.prefabs.color_of(&o))));
        }
        icons
    }

    /// Whose voice the player has turned off or on in the crew list.
    pub fn take_mute(&mut self) -> Option<(EntityId, bool)> {
        self.mute.take()
    }

    /// The chat box is set to the radio.
    pub fn radio_mode(&self) -> bool {
        self.hud.chat.radio_mode
    }

    /// The player of a character is heard: the crew list shows it.
    pub fn speaks(&mut self, character: EntityId) {
        if let Some(row) = self.hud.list.row_mut(character.0) {
            row.speaking = 1.0;
        }
    }

    /// A bubble without words over a character.
    pub fn wordless_bubble(
        &mut self,
        sim: &Simulation,
        character: EntityId,
        kind: [u8; 4],
        seconds: f32,
    ) {
        let c = abyssal_sim::sim::characters::snapshot_one(sim.world(), character);
        if let Some(at) = c.map(|c| c.collider.position) {
            let anchor = [at[0], at[1] + 100.0];
            let bubbles = &mut self.hud.bubbles;
            bubbles.show_textless(character.0, color(kind), seconds, anchor);
        }
    }

    /// The mouse is on an inventory: its slots take the command key.
    pub fn set_on_inventory(&mut self, on: bool) {
        self.on_inventory = on;
    }

    /// An event points at an order in the command interface.
    pub fn highlight_order(&mut self, h: &abyssal_ui::hud::crew::OrderHighlight) {
        self.hud.highlight_order(h);
    }

    /// The objective list (event objectives, `objectives-hud.md` §2).
    pub fn objectives_mut(&mut self) -> &mut abyssal_ui::hud::crew::ObjectiveList {
        &mut self.hud.objectives
    }

    /// Runs objective list operations (`objectives-hud.md` §2.1): a
    /// comma-separated list of `add:<id>[/<parent>]`, `complete:<id>`,
    /// `fail:<id>`, `remove:<id>`. The row text is the game text of the
    /// identifier (the identifier itself without one).
    pub fn debug_objectives(&mut self, ops: &str) {
        for op in ops.split(',') {
            let Some((kind, arg)) = op.trim().split_once(':') else {
                continue;
            };
            let list = &mut self.hud.objectives;
            match kind {
                "add" => {
                    let (id, parent) = match arg.split_once('/') {
                        Some((id, p)) => (id, Some(p)),
                        None => (arg, None),
                    };
                    let text = self.texts.or_key(id);
                    list.add(id, &text, parent, true);
                }
                "complete" => {
                    list.complete(arg);
                }
                "fail" => {
                    list.fail(arg);
                }
                "remove" => {
                    list.remove(arg);
                }
                _ => tracing::warn!("unknown objective operation {kind:?}"),
            }
        }
    }
}

impl Drop for CrewView {
    /// Leaving the game screen writes the open preferences
    /// (`chatopen`, `crewmenuopen`; CO §4.5, CB §7.2).
    fn drop(&mut self) {
        let now = (self.hud.crew_preference, self.hud.chat.preference);
        if now == self.loaded_prefs {
            return;
        }
        let Some(path) = &self.settings_path else {
            return;
        };
        let mut settings = Settings::load(path).settings;
        settings.gameplay.crew_menu_open = now.0;
        settings.gameplay.chat_open = now.1;
        if let Err(e) = settings.save(path) {
            tracing::warn!("cannot save the chat and crew list states: {e}");
        }
    }
}

/// Is C the user of a controller of its selected item?
fn controller_user(sim: &Simulation, c: Option<EntityId>) -> bool {
    let Some(c) = c else {
        return false;
    };
    let world = sim.world();
    let Some(index) = world.get_resource::<abyssal_sim::sim::EntityIndex>() else {
        return false;
    };
    let Some(ce) = index.get(c) else {
        return false;
    };
    let Some(item) = world
        .get::<abyssal_sim::sim::interaction::Interactor>(ce)
        .and_then(|i| i.selected)
    else {
        return false;
    };
    world
        .get::<abyssal_sim::sim::interaction::data::ItemInteract>(item)
        .is_some_and(|ii| ii.controllers.iter().any(|u| u.user == Some(ce)))
}

/// An item's prefab, if it is on submarine `sub`.
fn item_prefab_on<'a>(
    sim: &Simulation,
    prefabs: &'a MapPrefabs,
    id: EntityId,
    sub: usize,
) -> Option<&'a abyssal_content::prefabs::ItemPrefab> {
    let world = sim.world();
    let e = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    if world
        .get::<abyssal_sim::sim::SubIndex>(e)
        .is_some_and(|s| s.0 != sub)
    {
        return None;
    }
    let r = world.get::<abyssal_sim::sim::ItemRef>(e)?;
    prefabs.items.get(r.prefab).map(|p| &**p)
}

/// The item's prefab has `disablecommandmenuwhenselected` (the circuit box).
fn keeps_the_command_key(sim: &Simulation, prefabs: &MapPrefabs, id: EntityId) -> bool {
    let world = sim.world();
    let prefab = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()
        .and_then(|x| x.get(id))
        .and_then(|e| world.get::<abyssal_sim::sim::ItemRef>(e))
        .and_then(|r| prefabs.items.get(r.prefab));
    prefab.is_some_and(|p| {
        p.attributes.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("disablecommandmenuwhenselected")
                && value.trim().eq_ignore_ascii_case("true")
        })
    })
}

/// How the teams of a fight stand, if points decide it.
#[must_use]
pub fn score_of(missions: &RoundMissions) -> Option<abyssal_ui::hud::crew::Score> {
    let (_, fight) = missions.combat()?;
    let score = abyssal_ui::hud::crew::Score {
        teams: fight.standing.scores,
        to_win: fight.win_score,
    };
    fight.rules.has_score().then_some(score)
}

/// The reactor and steering shortcut targets (CO §7.4.2 steps 1–2): a
/// reactor tagged `reactor` that produces nothing, and a powered nav
/// terminal tagged `navterminal`, each not selected by any crew member.
fn machine_shortcuts(
    sim: &Simulation,
    prefabs: &MapPrefabs,
    sub: usize,
) -> (Option<u16>, Option<u16>) {
    let selected: Vec<EntityId> = sim
        .crew_members()
        .into_iter()
        .filter_map(|m| sim.interaction(m).and_then(|v| v.selected))
        .collect();
    let tagged = |id: EntityId, tag: &str| {
        item_prefab_on(sim, prefabs, id, sub)
            .is_some_and(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
    };
    let reactor = sim
        .reactor_snapshots()
        .iter()
        .find(|r| tagged(r.id, "reactor") && r.output <= 0.0 && !selected.contains(&r.id))
        .map(|r| r.id.0);
    let powered = sim.power().snapshot();
    let steer = sim
        .steering_snapshots()
        .iter()
        .find(|s| {
            tagged(s.id, "navterminal")
                && !selected.contains(&s.id)
                && powered
                    .iter()
                    .any(|p| p.id == s.id && p.voltage > 0.0 && p.voltage >= p.min_voltage)
        })
        .map(|s| s.id.0);
    (reactor, steer)
}

fn color(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

/// Where a character's bubble wants to be: position + (0, 100).
fn bubble_anchor(sim: &Simulation, id: EntityId) -> Option<[f32; 2]> {
    sim.drawn_characters()
        .iter()
        .find(|c| c.id == id)
        .map(|c| [c.collider.position[0], c.collider.position[1] + 100.0])
}

fn item_name(sim: &Simulation, prefabs: &MapPrefabs, id: EntityId) -> Option<String> {
    let world = sim.world();
    let e = world
        .get_resource::<abyssal_sim::sim::EntityIndex>()?
        .get(id)?;
    let r = world.get::<abyssal_sim::sim::ItemRef>(e)?;
    prefabs.items.get(r.prefab).map(|p| p.name.clone())
}

/// A hull with an open outside gap (§8.2 `reportbreach`).
fn hull_breached(sim: &Simulation, hull: EntityId) -> bool {
    let world = sim.world();
    let Some(index) = world.get_resource::<abyssal_sim::sim::EntityIndex>() else {
        return false;
    };
    let Some(h) = index.get(hull) else {
        return false;
    };
    let Some(order) = world.get_resource::<abyssal_sim::sim::EntityOrder>() else {
        return false;
    };
    order.gaps.iter().any(|&g| {
        world
            .get::<abyssal_sim::sim::GapState>(g)
            .is_some_and(|s| s.links.len() == 1 && s.links[0] == h && s.open > 0.0 && !s.disabled)
    })
}

/// Items on the sub matching an order's targets (`ai-human.md` §12.2
/// target matching: tags or identifier, or a component of the target
/// type; `ReactorBase` with subclasses covers the reactor). Required items
/// and interactability are not checked yet.
pub(super) fn matching_items(
    sim: &Simulation,
    prefabs: &MapPrefabs,
    order: &OrderPrefab,
    sub: usize,
) -> Vec<u16> {
    let world = sim.world();
    let Some(list) = world.get_resource::<abyssal_sim::sim::EntityOrder>() else {
        return Vec::new();
    };
    let tag_match = |p: &abyssal_content::prefabs::ItemPrefab, wanted: &[String]| {
        wanted.iter().any(|w| {
            p.identifier.eq_ignore_ascii_case(w) || p.tags.iter().any(|t| t.eq_ignore_ascii_case(w))
        })
    };
    let mut out = Vec::new();
    for &e in &list.items {
        let (Some(r), Some(id)) = (
            world.get::<abyssal_sim::sim::ItemRef>(e),
            world.get::<abyssal_sim::sim::GameId>(e),
        ) else {
            continue;
        };
        if world
            .get::<abyssal_sim::sim::SubIndex>(e)
            .is_some_and(|s| s.0 != sub)
        {
            continue;
        }
        let Some(p) = prefabs.items.get(r.prefab) else {
            continue;
        };
        let by_items = !order.target_items.is_empty() && tag_match(p, &order.target_items);
        let by_type = order.target_item_type.as_deref().is_some_and(|t| {
            p.components.iter().any(|c| {
                c.name.eq_ignore_ascii_case(t)
                    || (order.can_type_be_subclass
                        && t.eq_ignore_ascii_case("reactorbase")
                        && super::machines::is_reactor(&c.name))
            })
        });
        let ok = if order.target_items.is_empty() {
            by_type
        } else if order.target_item_type.is_some() {
            by_items && by_type
        } else {
            by_items
        };
        if ok {
            out.push(id.0.0);
        }
    }
    out
}
