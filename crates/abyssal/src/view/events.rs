// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of scripted events: the simulation's event
//! messages turned into the HUD (tutorial message boxes, the conversation
//! dialog, the objective list, item, inventory and interface highlights,
//! tutorial icons and `Talk` markers) and the player's answers sent back
//! (conversation options, closed dialogs, using an NPC that offers an
//! interaction).
//!
//! Rules: `docs/specs/tutorial-runtime.md` §4, `docs/specs/event-actions.md`
//! §5.6, §10.33, §11.2–§11.6, `docs/specs/npc-interactions.md` §6–§8.

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use abyssal_config::{ControlSettings, Settings};
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::events::EventUi;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::crew::objectives::SyncRow;
use abyssal_ui::hud::events::markers::{self, Bubble, IconTarget};
use abyssal_ui::hud::events::{
    CloseOn, EventHud, EventInput, EventSprite, Portrait, Row, TutorialBox,
};
use abyssal_ui::hud::inventory::{HudTexts, InvKey, SlotRef};
use abyssal_ui::{Color, Ui, UiDrawList, UiResources, UiSound};

/// Game texts of the active language (pinned: the HUD resolves them
/// every frame, `texts.md` §3.2).
struct Texts(TextStore);

impl HudTexts for Texts {
    fn text(&self, tag: &str) -> Option<String> {
        self.0.get_pinned(tag).map(abyssal_l10n::unescape)
    }
}

/// Matches original behaviour: highlights are orange (XNA `Orange`).
const ORANGE: Color = Color::rgba(255, 165, 0, 255);
/// Matches original behaviour: inventory slot highlights fade in and out
/// over 0.5 s each (`event-actions.md` §11.5).
const SLOT_FADE: f32 = 0.5;
/// Matches original behaviour: the bubble shows only above zoom 0.4
/// (`npc-interactions.md` §6.2).
const BUBBLE_MIN_ZOOM: f32 = 0.4;
/// Matches original behaviour: `Examine` icons show within 500 units of
/// the player (`npc-interactions.md` §6.3).
const EXAMINE_RANGE: f32 = 500.0;

/// A binding that is a mouse button (`key-bindings.md` §3.1).
fn is_mouse(code: &str) -> bool {
    matches!(
        code,
        "PrimaryMouse"
            | "SecondaryMouse"
            | "MiddleMouse"
            | "MouseButton4"
            | "MouseButton5"
            | "MouseWheelUp"
            | "MouseWheelDown"
    )
}

/// What a frame of the event HUD asks of the view.
#[derive(Debug, Default)]
pub struct EventFrame {
    /// UI sounds to play.
    pub sounds: Vec<UiSound>,
    /// The pointer is over a box: no world clicks.
    pub mouse_on_ui: bool,
    /// The player used a service NPC (`npc-interactions.md` §4): the window
    /// the game screen opens.
    pub service: Option<super::npcs::ServiceWindow>,
}

/// The event HUD of the view.
pub struct EventView {
    ui: Ui,
    hud: EventHud,
    texts: Texts,
    controls: ControlSettings,
    /// The close key's binding (`Use`, else `Select`, unless both are mouse
    /// buttons; `tutorial-runtime.md` §4.2).
    close_key: Option<String>,
    use_key: String,
    content: Arc<abyssal_content::events::EventContent>,
    install_root: std::path::PathBuf,
    sprites: HashMap<String, Option<EventSprite>>,
    /// Message boxes that objective rows reopen, by objective id.
    reopen: HashMap<String, TutorialBox>,
    /// Tutorial icons: (entity, style).
    icons: Vec<(EntityId, String)>,
    /// Items with an event highlight.
    highlighted: Vec<EntityId>,
    /// The reactor whose infographic visibility was set last.
    last_reactor: Option<EntityId>,
    /// Interfaces highlighted this frame (`UIHighlightAction`).
    ui_highlights: Vec<String>,
    /// A service an event opens.
    service: Option<super::npcs::ServiceWindow>,
    /// Inventory highlights waiting for the inventory HUD.
    slot_highlights: Vec<(u32, usize)>,
    reported: Vec<String>,
    /// The missions' progress bars.
    mission_bars: abyssal_ui::hud::character::mission_bars::MissionBars,
    /// Bosses hit since the last frame by somebody of the player's team.
    boss_hits: Vec<EntityId>,
    /// The setting for enemies' health bars hides all of them.
    hide_bosses: bool,
    /// Sizes of the mission icons' textures.
    icon_sizes: HashMap<std::path::PathBuf, Option<[f32; 2]>>,
}

impl EventView {
    /// Builds the HUD with the content's styles, fonts and texts.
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
        let controls = settings.controls.clone();
        let use_key = controls.binding("Use");
        let select = controls.binding("Select");
        let close_key = if !is_mouse(&use_key) {
            Some(use_key.clone())
        } else if !is_mouse(&select) {
            Some(select)
        } else {
            None
        };
        let mut hud = EventHud::default();
        hud.close_text = texts.text("Close").unwrap_or_else(|| "Close".to_owned());
        hud.close_key_name = close_key
            .as_deref()
            .map(|k| super::hud::binding_name(k, &texts));
        Ok(Self {
            ui,
            hud,
            texts,
            controls,
            close_key,
            use_key,
            content: Arc::clone(&content.events),
            install_root: content.install_root.clone(),
            sprites: HashMap::default(),
            reopen: HashMap::default(),
            icons: Vec::new(),
            highlighted: Vec::new(),
            last_reactor: None,
            ui_highlights: Vec::new(),
            service: None,
            slot_highlights: Vec::new(),
            reported: Vec::new(),
            mission_bars: Default::default(),
            boss_hits: Vec::new(),
            hide_bosses: settings.gameplay.show_enemy_health_bars
                == abyssal_config::EnemyHealthBars::HideAll,
            icon_sizes: HashMap::default(),
        })
    }

    /// Replaces `[InputType.X]` placeholders by the bound keys' names,
    /// coloured when `color` (`texts.md` §4).
    fn inputs(&self, text: &str, color: bool) -> String {
        let name_of = |key: &str| {
            let code = self.controls.binding(key);
            if code.is_empty() {
                return None;
            }
            let name = super::hud::binding_name(&code, &self.texts);
            Some(if color {
                // The highlight colour is not specified (UNVERIFIED,
                // `tutorial-runtime.md` implementation status): orange.
                format!("\u{2016}color:gui.Orange\u{2016}{name}\u{2016}end\u{2016}")
            } else {
                name
            })
        };
        super::hud::resolve_inputs(text, &name_of)
    }

    fn sprite(&mut self, id: &str) -> Option<EventSprite> {
        if id.trim().is_empty() {
            return None;
        }
        let key = id.to_ascii_lowercase();
        if let Some(s) = self.sprites.get(&key) {
            return s.clone();
        }
        let found = self.content.sprite(id).and_then(|d| {
            let resolver = CaseInsensitiveResolver::new();
            let path = resolver.resolve(&self.install_root.join(&d.texture))?.path;
            let source = match d.source {
                Some(r) => r,
                None => {
                    let (w, h) = image::image_dimensions(&path).ok()?;
                    [0.0, 0.0, w as f32, h as f32]
                }
            };
            Some(EventSprite {
                texture: Arc::from(path.as_path()),
                source,
            })
        });
        if found.is_none() {
            // A missing sprite is ignored (`events.md` §2.6).
            tracing::debug!("event sprite {id} not found");
        }
        self.sprites.insert(key, found.clone());
        found
    }

    /// Shows a campaign message box (`missions.md` §9.3): it waits while a
    /// dialog is open.
    pub fn notify(
        &mut self,
        b: &abyssal_world::campaign::round_state::NoticeBox,
        missions: &abyssal_content::missions::MissionContent,
    ) {
        use abyssal_world::campaign::round_state::BoxIcon;
        let (icon, style) = match &b.icon {
            BoxIcon::Style(s) => (None, *s),
            BoxIcon::Mission(id) => {
                let icon = missions.get(id).and_then(|p| {
                    let el = &p.presentation.icon.as_ref()?.element;
                    let file = |raw: &str| Some(std::path::PathBuf::from(raw));
                    let i = super::crew::sprite_icon(el, &file, &mut HashMap::default())?;
                    let c = p.icon_color();
                    Some((i, Color::rgba(c[0], c[1], c[2], c[3])))
                });
                (icon, "")
            }
        };
        let text = self.inputs(&b.text, true);
        let mut shown = TutorialBox::notification(&text, icon, style);
        shown.header.clone_from(&b.header);
        self.hud.notify(shown);
    }

    fn report(&mut self, what: &str) {
        if !self.reported.iter().any(|r| r == what) {
            tracing::warn!("event UI: {what} is not drawn yet");
            self.reported.push(what.to_owned());
        }
    }

    /// One frame: the simulation's messages, the boxes' input and
    /// animation, the answers back to the simulation. `hits`/`held` are the
    /// binding codes hit and held this frame; while a conversation dialog
    /// exists the controls are locked and both are cleared
    /// (`npc-interactions.md` §8.4). `head` gives a speaker's head sprite.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        crew: &mut super::crew::CrewView,
        inventory: &mut super::inventory::InventoryView,
        machines: &mut super::machines::MachineView,
        dt: f32,
        mouse: [f32; 2],
        size: (u32, u32),
        hits: &mut Vec<String>,
        held: &mut Vec<String>,
        head: &dyn Fn(EntityId) -> Option<(Arc<Path>, [f32; 4])>,
    ) -> EventFrame {
        let mut out = EventFrame::default();
        if self.ui.screen() != size {
            self.ui.resize(size);
        }
        for m in sim.take_event_ui() {
            self.apply(sim, crew, m, head);
        }
        let inventory_top = inventory.inventory_top();
        let clicked = hits.iter().any(|h| h == "PrimaryMouse");
        let close_key = self
            .close_key
            .as_ref()
            .is_some_and(|k| hits.iter().any(|h| h == k));
        let controls = &self.controls;
        let held_now = held.clone();
        let input_held = move |name: &str| {
            let code = controls.binding(name);
            !code.is_empty() && held_now.contains(&code)
        };
        let sim_ref: &Simulation = sim;
        let condition = |kind: u8, value: &str| {
            controlled.is_some_and(|c| sim_ref.message_box_close_condition(c, kind, value))
        };
        let result = self.hud.update(
            &mut self.ui,
            &EventInput {
                dt,
                mouse,
                clicked,
                close_key,
                input_held: &input_held,
                condition: &condition,
                inventory_top,
            },
        );
        if clicked && !self.hud.dialogs.is_empty() {
            tracing::debug!(
                "event UI: click at {mouse:?}, responses {:?}",
                result.responses
            );
        }
        for (id, option) in &result.responses {
            sim.event_conversation_response(*id, *option);
        }
        if result.conversation_closed {
            sim.event_conversation_closed();
        }
        out.sounds.extend(result.sounds);
        out.mouse_on_ui = result.mouse_on_ui;
        // Objective rows of message boxes reopen their box (§11.4).
        if clicked
            && !out.mouse_on_ui
            && let Some(id) = crew.objectives_mut().clickable_at(mouse).map(str::to_owned)
            && let Some(b) = self.reopen.get(&id)
        {
            let mut b = b.clone();
            b.slide = Default::default();
            self.hud.open_box(b);
            out.sounds.push(UiSound::Select);
            out.mouse_on_ui = true;
        }
        // Using an NPC that offers an interaction (`npc-interactions.md` §3):
        // events take `Talk`/`Examine`, service types open their window.
        out.service = self.service.take();
        if let Some(c) = controlled
            && hits.contains(&self.use_key)
            && let Some(view) = sim.interaction(c)
            && let Some(npc) = view.focused_character
        {
            if sim
                .event_snapshot()
                .interactions
                .iter()
                .any(|(n, _)| *n == npc)
            {
                sim.event_interact(npc, c);
            } else if sim.npc_view(npc).is_some_and(|v| v.kind.is_service()) {
                out.service = super::npcs::use_service(sim, npc, c);
            }
        }
        // Interface and inventory highlights of this frame.
        for id in std::mem::take(&mut self.ui_highlights) {
            if id == "messageboxclosebutton" {
                if let Some(b) = self.hud.tutorial.first_mut()
                    && b.button_flash.is_none()
                {
                    b.button_flash = Some(abyssal_ui::hud::events::Flash {
                        color: ORANGE,
                        left: abyssal_ui::hud::events::FLASH_TIME,
                        duration: abyssal_ui::hud::events::FLASH_TIME,
                    });
                }
            } else if !machines.highlight_element(&id) && id == "cprbutton" {
                self.report("the CPR button highlight");
            }
        }
        for (inv, slot) in std::mem::take(&mut self.slot_highlights) {
            inventory.hud_mut().flash_slot(
                SlotRef {
                    inv: InvKey(inv),
                    slot,
                },
                ORANGE,
                SLOT_FADE,
                SLOT_FADE,
            );
        }
        machines.sync_client_states(sim, &mut self.last_reactor);
        if result.conversation_open {
            hits.clear();
            held.clear();
        }
        out
    }

    fn apply(
        &mut self,
        sim: &mut Simulation,
        crew: &mut super::crew::CrewView,
        m: EventUi,
        head: &dyn Fn(EntityId) -> Option<(Arc<Path>, [f32; 4])>,
    ) {
        match m {
            EventUi::Conversation {
                id,
                speaker,
                text,
                options,
                ending,
                sprite,
                dialog_type,
                continue_conversation,
                fade_to_black,
                hide_close_button,
            } => {
                let sprite = self.sprite(&sprite);
                let portrait = if sprite.is_none() {
                    speaker
                        .and_then(head)
                        .map(|(texture, source)| Portrait { texture, source })
                } else {
                    None
                };
                let row = Row {
                    action: id,
                    text: self.inputs(&text, false),
                    options: options.iter().map(|o| self.inputs(o, false)).collect(),
                    ending,
                    portrait,
                    chosen: None,
                    disabled: false,
                    greyed: false,
                    age: None,
                    delay: 0.0,
                };
                self.hud.conversation(
                    row,
                    sprite,
                    dialog_type,
                    continue_conversation,
                    hide_close_button,
                    fade_to_black,
                );
            }
            EventUi::CloseConversation { id } => self.hud.close_conversation(id),
            EventUi::MessageBox {
                identifier,
                tag,
                header,
                text,
                icon_style,
                style,
                hide_close_button,
                close_on,
                objective,
            } => {
                if style != 0 {
                    // Default-style boxes (centred, OK button) are not used
                    // by the vanilla tutorials; shown as tutorial boxes.
                    self.report("the default message box style");
                }
                let mut b = TutorialBox::new(
                    &identifier,
                    &tag,
                    &header,
                    &self.inputs(&text, true),
                    &icon_style,
                    !hide_close_button,
                    close_on.map(|(k, v)| CloseOn::from_kind(k, &v)),
                );
                if let Some(o) = objective {
                    b.objective = Some(o.clone());
                    crew.objectives_mut().connect_message_box(&o);
                    self.reopen.insert(o, b.clone());
                }
                self.hud.open_box(b);
            }
            EventUi::CloseMessageBoxes { tag } => self.hud.close_tag(&tag),
            EventUi::ClearMessageBoxes => {
                if self.hud.clear() {
                    sim.event_conversation_closed();
                }
            }
            EventUi::Objectives(list) => {
                let texts: Vec<String> = list.iter().map(|o| self.inputs(&o.text, false)).collect();
                let rows: Vec<SyncRow<'_>> = list
                    .iter()
                    .zip(&texts)
                    .map(|(o, t)| SyncRow {
                        id: &o.id,
                        text: t,
                        parent: &o.parent,
                        can_complete: o.can_be_completed,
                        completed: o.completed,
                        failed: o.failed,
                        removing: o.removing,
                    })
                    .collect();
                let objectives = crew.objectives_mut();
                objectives.sync(&rows);
                for o in &list {
                    if self.reopen.contains_key(&o.id) {
                        objectives.connect_message_box(&o.id);
                    }
                }
            }
            EventUi::Highlight { entity, on } => {
                self.highlighted.retain(|e| *e != entity);
                if on {
                    self.highlighted.push(entity);
                }
            }
            EventUi::InventoryHighlight {
                owner,
                container_index,
                item,
                recursive,
            } => {
                self.slot_highlights.extend(sim.inventory_highlight_slots(
                    owner,
                    container_index,
                    &item,
                    recursive,
                ));
            }
            EventUi::UiHighlight {
                id,
                entity_identifier,
                order: (order, option, category, tag),
                multiple,
                ..
            } => {
                if !id.is_empty() && !id.eq_ignore_ascii_case("none") {
                    self.ui_highlights.push(id.to_ascii_lowercase());
                } else if !entity_identifier.is_empty() {
                    self.report("entity UI highlights (treatment suggestions)");
                } else if !order.is_empty() {
                    let targets = (!tag.is_empty()).then(|| {
                        let items = sim.items_with_tag(&tag);
                        items.into_iter().map(|i| i.0).collect()
                    });
                    crew.highlight_order(&abyssal_ui::hud::crew::OrderHighlight {
                        order,
                        option,
                        category,
                        targets,
                        multiple,
                    });
                }
            }
            EventUi::TutorialIcons(list) => self.icons = list,
            EventUi::TutorialComplete => {
                tracing::info!("tutorial completed (the end sequence is the tutorial mode's)");
            }
            EventUi::LogEntry { .. } | EventUi::LogRemove { .. } => {}
            EventUi::Service { npc, kind } => {
                self.service = super::npcs::offered_service(sim, npc, kind);
            }
            EventUi::InfoBox { video_file, .. } => {
                // The info box (`tutorial-runtime.md` §4.6) is not built yet;
                // its video panel exists (`abyssal_ui::hud::events::
                // video_panel`, `play --video-panel`). The path it would use:
                let path = abyssal_ui::hud::events::video_panel::segment_video_path(&video_file);
                tracing::debug!("info box video: {path}");
                self.report("the obsolete info box (EventObjectiveAction Trigger)");
            }
        }
    }

    /// Items with an event highlight (for the highlight map).
    pub fn highlighted_items(&self) -> &[EntityId] {
        &self.highlighted
    }

    /// World markers (`npc-interactions.md` §6.2–§6.3): `Talk` bubbles of
    /// near NPCs with a name tag, then the interaction icons of NPCs and
    /// of the tutorial icon list. Positions are this frame's draw
    /// positions (`alpha`, `drift`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_world(
        &mut self,
        list: &mut UiDrawList,
        sim: &Simulation,
        people: &[abyssal_sim::sim::characters::CharacterSnapshot],
        controlled: Option<EntityId>,
        hud: &super::hud::HudView,
        alpha: f32,
        drift: [f32; 2],
        mouse: [f32; 2],
    ) {
        let Some(c) = controlled else {
            return;
        };
        let me = people.iter().find(|s| s.id == c);
        let Some(me) = me.filter(|s| s.alive && s.stun <= 0.0) else {
            return;
        };
        let viewer = super::hud::frame_position(&me.collider, alpha, drift);
        let camera = hud.hud_camera();
        let npcs = sim.npc_views();
        // Bubbles beside the heads of NPCs whose name tag is drawn, while
        // their interaction is allowed (§6.2).
        let mut bubbles = Vec::new();
        if camera.zoom > BUBBLE_MIN_ZOOM {
            for o in hud.others() {
                if o.name.is_none() || o.focused {
                    continue;
                }
                let Some(n) = npcs.iter().find(|n| n.id.0 == o.character) else {
                    continue;
                };
                let Some(style) = super::npcs::bubble_style(n.kind).filter(|_| n.allowed) else {
                    continue;
                };
                let Some(s) = people.iter().find(|s| s.id.0 == o.character) else {
                    continue;
                };
                let head = s
                    .limbs
                    .iter()
                    .find(|l| l.limb_type == abyssal_content::characters::LimbType::Head)
                    .map(|l| super::hud::frame_position(&l.body, alpha, drift))
                    .unwrap_or_else(|| {
                        let p = super::hud::frame_position(&s.collider, alpha, drift);
                        [p[0], p[1] + 100.0]
                    });
                bubbles.push(Bubble { head, style });
            }
        }
        markers::draw_bubbles(&mut self.ui, list, &camera, &bubbles);
        // Interaction icons: characters with a type (character list order,
        // §6.3), then the tutorial icons.
        let mut targets = Vec::new();
        let mut push = |id: EntityId, style: &str, examine: bool, label: Option<String>| {
            let Some(s) = people.iter().find(|s| s.id == id) else {
                return;
            };
            if !s.alive || s.stun > 0.0 {
                return;
            }
            let position = super::hud::frame_position(&s.collider, alpha, drift);
            if examine
                && ((position[0] - viewer[0]).hypot(position[1] - viewer[1]) > EXAMINE_RANGE
                    || !sim.clear_line_between(me.id, id))
            {
                return;
            }
            targets.push(IconTarget {
                position,
                style: style.to_owned(),
                label,
                same_hull: s.hull.is_some() && s.hull == me.hull,
                examine,
                item: false,
            });
        };
        for n in &npcs {
            let Some(style) = super::npcs::icon_style(n.kind) else {
                continue;
            };
            let label = super::npcs::title(n, &self.texts);
            push(
                n.id,
                &style,
                n.kind == abyssal_sim::sim::npcs::InteractionType::Examine,
                label,
            );
        }
        for (e, style) in &self.icons {
            push(*e, style, false, None);
        }
        // Items an event wants examined and delivered goods (§6.6), near
        // ones in view only.
        let examined = sim.event_snapshot().interactions.into_iter();
        let marked = examined
            .map(|(id, _)| (id, "CampaignInteractionIcon.Examine"))
            .chain(
                sim.waiting_cargo()
                    .iter()
                    .map(|&id| (id, "CampaignInteractionIcon.Cargo")),
            );
        for (id, style) in marked {
            let Some((r, _)) = sim.item_interaction_rects(id) else {
                continue;
            };
            let centre = [r[0] + r[2] / 2.0 - drift[0], r[1] - r[3] / 2.0 - drift[1]];
            if (centre[0] - viewer[0]).hypot(centre[1] - viewer[1]) > EXAMINE_RANGE
                || !sim.clear_line_between(me.id, id)
            {
                continue;
            }
            targets.push(IconTarget {
                position: [centre[0], centre[1] + r[3] * 0.65],
                style: style.to_owned(),
                label: None,
                same_hull: false,
                examine: true,
                item: true,
            });
        }
        markers::draw_icons(&mut self.ui, list, &camera, viewer, &targets, mouse);
    }

    /// After a tick: bosses that were hit get a bar (`character-hud.md`
    /// §15).
    pub fn note_hits(
        &mut self,
        sim: &mut Simulation,
        characters: &abyssal_content::characters::CharacterPrefabs,
    ) {
        let hits = sim.take_monster_hits();
        if hits.is_empty() {
            return;
        }
        let team = |id| sim.character_brief(id).map(|b| b.team);
        let Some(mine) = sim.controlled().and_then(team) else {
            return;
        };
        for (monster, by) in hits {
            let boss = sim
                .character_brief(monster)
                .and_then(|b| characters.get(&b.species))
                .is_some_and(|p| p.params.boss_health_bar);
            if boss && team(by) == Some(mine) && !self.boss_hits.contains(&monster) {
                self.boss_hits.push(monster);
            }
        }
    }

    /// The bosses with a bar or a new hit.
    fn boss_health(
        &mut self,
        sim: &Simulation,
        characters: &abyssal_content::characters::CharacterPrefabs,
    ) -> Vec<abyssal_ui::hud::character::mission_bars::BossHealth> {
        let hits = std::mem::take(&mut self.boss_hits);
        let mut all = self.mission_bars.bosses();
        for h in &hits {
            if !all.contains(&h.0) {
                all.push(h.0);
            }
        }
        all.into_iter()
            .filter_map(|id| {
                let b = sim.character_brief(EntityId(id)).filter(|b| !b.removed)?;
                Some(abyssal_ui::hud::character::mission_bars::BossHealth {
                    id,
                    name: characters.get(&b.species).map_or_else(
                        || b.species.clone(),
                        |p| p.shown_name(&|t| self.texts.text(t)),
                    ),
                    ratio: b.vitality_ratio,
                    poisoned: sim.poisoned(EntityId(id)),
                    dead: !b.alive,
                    hit: hits.contains(&EntityId(id)),
                })
            })
            .collect()
    }

    /// Draws the icons over the missions' targets, the missions' bars and
    /// those of bosses (`character-hud.md` §11.3, §15); `button`: the
    /// end-round button is shown; `give_in`: height of the "give in"
    /// button.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_missions(
        &mut self,
        list: &mut UiDrawList,
        sim: &Simulation,
        controlled: Option<EntityId>,
        hud: &super::hud::HudView,
        missions: &abyssal_content::missions::MissionContent,
        characters: &abyssal_content::characters::CharacterPrefabs,
        drift: [f32; 2],
        dt: f32,
        button: bool,
        give_in: i32,
    ) {
        use abyssal_ui::hud::character::mission_bars::{MissionProgress, TargetIcon, draw_targets};
        let (targets, stands) = sim.mission_hud();
        let progress: Vec<MissionProgress> = stands
            .iter()
            .filter_map(|m| {
                let p = &missions.get(&m.mission)?;
                let shown = &p.presentation;
                let tag = &p.progress_bar_label;
                Some(MissionProgress {
                    key: m.key,
                    label: self.texts.text(tag).unwrap_or_else(|| tag.clone()),
                    state: [m.state, shown.max_progress_state],
                    numbers: shown.progress_in_numbers,
                    color: shown.progress_bar_color,
                    running: !m.failed,
                    over: m.failed,
                })
            })
            .collect();
        self.mission_bars.update(&progress, dt);
        let bosses = self.boss_health(sim, characters);
        self.mission_bars
            .update_bosses(&bosses, self.hide_bosses, dt);
        let screen = self.ui.screen();
        // Matches original behaviour: 1.5 × the height of the button
        // (`round-flow.md` §7.6: 40 px at 1080p).
        let height = (40.0 * self.ui.scale().y_scale) as i32;
        let push = if button { height } else { give_in } * 3 / 2;
        let screen = [screen.0 as i32, screen.1 as i32];
        self.mission_bars.draw(&mut self.ui, list, screen, push);
        let me = controlled
            .and_then(|c| sim.character_brief(c))
            .filter(|b| b.alive);
        let Some(me) = me.filter(|_| !targets.is_empty()) else {
            return;
        };
        let mut icons = Vec::new();
        for t in targets.iter().filter(|t| t.sub == me.sub) {
            let Some(p) = missions.get(&t.mission) else {
                continue;
            };
            let shown = &p.presentation;
            let Some(sprite) = shown.hud_icon.as_ref().or(shown.icon.as_ref()) else {
                continue;
            };
            let file = |raw: &str| Some(std::path::PathBuf::from(raw));
            let Some(icon) = super::crew::sprite_icon(&sprite.element, &file, &mut self.icon_sizes)
            else {
                continue;
            };
            let [r, g, b, a] = sprite.color.unwrap_or_else(|| p.icon_color());
            icons.push(TargetIcon {
                position: [t.position[0] - drift[0], t.position[1] - drift[1]],
                icon,
                color: Color::rgba(r, g, b, a),
                max_distance: shown.hud_icon_max_distance,
            });
        }
        let at = [me.position[0] - drift[0], me.position[1] - drift[1]];
        draw_targets(&mut self.ui, list, &hud.hud_camera(), at, &icons);
    }

    /// A conversation is open.
    pub fn talking(&self) -> bool {
        !self.hud.dialogs.is_empty()
    }

    /// Draws the message boxes and the dialog (GUI pass, above the HUD).
    pub fn draw(&mut self, list: &mut UiDrawList, inventory_top: i32) {
        self.hud.draw(&mut self.ui, list, inventory_top);
    }

    /// Draws the close button's tooltip (front layer).
    pub fn draw_tooltip(&mut self, list: &mut UiDrawList) {
        self.hud.draw_tooltip(&mut self.ui, list);
    }
}

#[cfg(test)]
#[path = "events_notice_tests.rs"]
mod notice_tests;

#[cfg(test)]
mod tests {
    //! The round trip: a conversation of the simulation shown by the HUD,
    //! an option clicked, the answer back in the simulation
    //! (`event-actions.md` §5.6–§5.7 single player).

    use std::path::PathBuf;
    use std::sync::Arc;

    use abyssal_content::events::{EventContent, EventSource};
    use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
    use abyssal_sim::sim::events::{EventSpawnContent, EventUi, MetaValue};
    use abyssal_sim::{SimOptions, Simulation, World};
    use abyssal_ui::hud::events::{EventHud, EventInput, Row, conversation, wrap_rich};
    use abyssal_ui::{StyleRegistry, Ui, UiResources};
    use abyssal_xml::Document;

    const EVENT: &str = r#"<RandomEvents><EventPrefabs>
      <ScriptedEvent identifier="talk">
        <ConversationAction text="Hello">
          <Option text="Left"><SetDataAction identifier="left" value="true"/></Option>
          <Option text="Right" endconversation="true"><SetDataAction identifier="right" value="true"/></Option>
        </ConversationAction>
      </ScriptedEvent>
    </EventPrefabs></RandomEvents>"#;

    fn sim() -> Simulation {
        let none = |_: &str| -> Option<PathBuf> { None };
        let items = Document::parse("<Items/>").expect("items");
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        }]);
        let sub = Document::parse(
            r#"<Submarine name="T" gameversion="1.15.40.0"><Hull ID="1" rect="-100,100,200,200"/></Submarine>"#,
        )
        .expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&sub.root, &prefabs, [0.0; 2])
            .expect("loads");
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let ev = Document::parse(EVENT).expect("events");
        let content = EventContent::build(
            &[EventSource {
                root: &ev.root,
                priority: 0,
                package: "Test",
                path: "e.xml",
                core: true,
            }],
            &[],
        );
        sim.set_event_content(Arc::new(content), None, EventSpawnContent::default());
        sim.set_event_campaign(true);
        sim
    }

    fn ui() -> Ui {
        let res = UiResources {
            styles: Arc::new(StyleRegistry::default()),
            fonts: Arc::new(abyssal_core::collections::HashMap::default()),
            install_root: Arc::from(std::path::Path::new("/nonexistent")),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        };
        Ui::new(res, (1920, 1080)).expect("ui")
    }

    /// Feeds the simulation's dialog messages to the HUD.
    fn show(sim: &mut Simulation, hud: &mut EventHud) {
        for m in sim.take_event_ui() {
            match m {
                EventUi::Conversation {
                    id,
                    text,
                    options,
                    ending,
                    dialog_type,
                    continue_conversation,
                    hide_close_button,
                    fade_to_black,
                    ..
                } => hud.conversation(
                    Row {
                        action: id,
                        text,
                        options,
                        ending,
                        portrait: None,
                        chosen: None,
                        disabled: false,
                        greyed: false,
                        age: None,
                        delay: 0.0,
                    },
                    None,
                    dialog_type,
                    continue_conversation,
                    hide_close_button,
                    fade_to_black,
                ),
                EventUi::CloseConversation { id } => hud.close_conversation(id),
                _ => {}
            }
        }
    }

    #[test]
    fn a_clicked_option_reaches_the_simulation() {
        let mut sim = sim();
        let mut ui = ui();
        let mut hud = EventHud::default();
        sim.start_event("talk").expect("starts");
        for _ in 0..5 {
            sim.tick();
            show(&mut sim, &mut hud);
        }
        assert_eq!(hud.dialogs.len(), 1, "the dialog opened");
        assert!(sim.event_snapshot().conversation_open);
        let held = |_: &str| false;
        let cond = |_: u8, _: &str| false;
        let frame = |hud: &mut EventHud, ui: &mut Ui, mouse, clicked| {
            hud.update(
                ui,
                &EventInput {
                    dt: 0.1,
                    mouse,
                    clicked,
                    close_key: false,
                    input_held: &held,
                    condition: &cond,
                    inventory_top: 900,
                },
            )
        };
        for _ in 0..6 {
            frame(&mut hud, &mut ui, [-1.0; 2], false);
        }
        // Click the second option ("Right", an ending option).
        let d = hud.dialogs.first_mut().expect("dialog");
        let geo =
            conversation::geometry(&mut ui, d, 900, &mut |ui, t, w| wrap_rich(ui, "Font", t, w));
        let r = geo.at(geo.rows[0].buttons[1].0);
        let at = [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32];
        let out = frame(&mut hud, &mut ui, at, true);
        assert_eq!(out.responses.len(), 1);
        let (id, option) = out.responses[0];
        assert_eq!(option, 1);
        sim.event_conversation_response(id, option);
        if out.conversation_closed {
            sim.event_conversation_closed();
        }
        for _ in 0..5 {
            sim.tick();
            show(&mut sim, &mut hud);
        }
        assert_eq!(sim.event_metadata("right"), Some(MetaValue::Bool(true)));
        assert_eq!(sim.event_metadata("left"), None);
        assert!(!sim.event_snapshot().conversation_open);
    }
}
