// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew manager's HUD in single player: the top-left buttons, the crew
//! list and character switching, the command interface, the report
//! buttons, the chat box, speech bubbles and the objective list.
//! Rules: docs/specs/crew-and-orders.md, docs/specs/chat.md,
//! docs/specs/objectives-hud.md.
//!
//! Like the other HUDs this does not know the simulation: the client fills
//! a [`CrewModel`] every frame, forwards crew and chat events, and applies
//! the [`CrewAction`]s an update returns. The chat input is a text box in
//! the client's GUI tree.

pub mod bubbles;
pub mod channel;
pub mod chat;
pub mod command;
pub mod hiding;
pub mod layout;
pub mod list;
pub mod objectives;
pub mod score;
#[cfg(test)]
mod tests;
pub mod voice;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::HudLayout;
use crate::hud::character::paint;
use crate::hud::inventory::Icon;
use crate::hud::portrait::Portrait;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::{TooltipPlacement, Ui, UiEvent, UiSound};

pub use bubbles::Bubbles;
pub use chat::{ChatBox, ChatLine};
pub use command::{
    CategoryDef, CommandWheel, OptionDef, OrderDef, OrderHighlight, WheelData, WheelTexts,
};
pub use layout::{ChannelLayout, ChatLayout, CrewListLayout, RowLayout};
pub use list::{CrewList, Row};
pub use objectives::ObjectiveList;
pub use score::{Score, ScoreBoard, TeamHeading};

/// A tooltip to draw at the end: target rectangle and text.
#[derive(Debug, Clone, PartialEq)]
pub struct Tip(pub Rect, pub String);

/// An order icon on a crew row (§6).
#[derive(Debug, Clone, PartialEq)]
pub struct OrderIcon {
    /// Order identifier.
    pub identifier: String,
    /// Option.
    pub option: String,
    /// Manual priority.
    pub priority: i32,
    /// Giver.
    pub giver: Option<u16>,
    /// Icon (§6.3).
    pub icon: Option<Icon>,
    /// Order colour.
    pub color: Color,
    /// Tooltip (§6.3).
    pub tooltip: String,
    /// `coloredwhencontrollinggiver`.
    pub colored_when_controlling_giver: bool,
    /// A dismissal.
    pub dismissal: bool,
}

impl OrderIcon {
    /// Same identifier and option.
    pub fn matches(&self, other: &OrderIcon) -> bool {
        self.identifier == other.identifier && self.option == other.option
    }
}

/// A crew member as the HUD sees it this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberModel {
    /// Character id.
    pub id: u16,
    /// Display name.
    pub name: String,
    /// Job identifier.
    pub job: String,
    /// Job name.
    pub job_name: String,
    /// Job UI colour.
    pub job_color: Color,
    /// Job icon.
    pub job_icon: Option<Icon>,
    /// The head for portraits (command interface centre).
    pub head: Option<Portrait>,
    /// Alive.
    pub alive: bool,
    /// Unconscious or paralysed.
    pub incapacitated: bool,
    /// Removed.
    pub removed: bool,
    /// On the player team.
    pub player_team: bool,
    /// Can hear C.
    pub hears_c: bool,
    /// Current orders (identifier, option), highest first.
    pub orders: Vec<OrderIcon>,
    /// Row tooltip (`crewlistelementtooltip`).
    pub tooltip: String,
    /// The bot's current-objective icon (§4.4 step 3); `None` = hidden
    /// (controlled character, order objectives, no AI).
    pub objective: Option<ObjectiveIcon>,
    /// The order the bot's current objective comes from (identifier,
    /// option): that order icon glows (§4.4 step 3).
    pub highlight: Option<(String, String)>,
    /// The voice, if a player on the server has this character.
    pub voice: Option<voice::MemberVoice>,
    /// The tick box that accuses them of being the traitor, if there is one.
    pub accuse: Option<Accuse>,
}

/// The tick box of a row that accuses a player (`net-traitors.md` §5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Accuse {
    /// They are accused by this player.
    pub on: bool,
    /// The tool tip.
    pub tooltip: String,
}

/// The objective icon of a crew row (§4.4, `ai-human.md` §20.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectiveIcon {
    /// The objective's sprite.
    pub icon: Option<Icon>,
    /// `crewlistobjectivetooltip` with the objective's name.
    pub tooltip: String,
}

/// Game texts of the crew HUD.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CrewTexts {
    /// `hudbutton.crewlist`, `hudbutton.commandinterface`,
    /// `hudbutton.tabmenu` with keys.
    pub buttons: [String; 3],
    /// `hudbutton.chatbox` with the key.
    pub chat_toggle: String,
    /// `inputtype.command`.
    pub command_tooltip: String,
    /// `chatmode.Local`, `chatmode.Radio`.
    pub chat_modes: [String; 2],
    /// `chat.shownewmessages`.
    pub new_messages: String,
    /// `Tutorial.Objective`.
    pub objective_tooltip: String,
    /// Report tooltips (order name + `draganddropreports`).
    pub report_tooltips: Vec<String>,
    /// Radio channel panel texts.
    pub channel: channel::ChannelTexts,
}

/// One frame of the model.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CrewModel {
    /// The controlled character.
    pub controlled: Option<u16>,
    /// Orders can be issued (C with info, impediment < 100).
    pub can_issue: bool,
    /// The key does not open the command interface now (§7.1): the selected
    /// item keeps it for itself (the circuit box pans with the same button)
    /// or the mouse is on an inventory.
    pub command_key_off: bool,
    /// Switching allowed.
    pub switch_allowed: bool,
    /// Crew members.
    pub members: Vec<MemberModel>,
    /// The crew list is shown this frame (crew characters and no health
    /// window).
    pub list_shown: bool,
    /// The HUD is shown at all.
    pub hud_shown: bool,
    /// The campaign map covers the HUD: only the chat, the reports and the
    /// objectives stay, above it (`campaign-ui/01-campaign-map.md` §2.3).
    pub map_open: bool,
    /// Can report (§8.2).
    pub can_report: bool,
    /// Report glows, report-button order.
    pub report_glow: Vec<bool>,
    /// C is dead or mute (input colour).
    pub dead_or_mute: bool,
    /// Matching targets of each order for the context (identifier, items).
    pub targets: Vec<(String, Vec<u16>)>,
    /// `assaultenemy` is available.
    pub assault_available: bool,
    /// Identifiers of active crew-wide reports.
    pub active_reports: Vec<String>,
    /// Orders C's own job is appropriate for (not delegable).
    pub controlled_orders: Vec<String>,
    /// Reactor shortcut target (§7.4.2 step 1).
    pub shortcut_reactor: Option<u16>,
    /// Steering shortcut target (step 2).
    pub shortcut_steer: Option<u16>,
    /// The mouse is over C's portrait.
    pub mouse_on_portrait: bool,
    /// Texts.
    pub texts: CrewTexts,
    /// Total time (report pulse).
    pub time: f32,
    /// C's radio for the channel panel (jamming ignored).
    pub radio: Option<channel::RadioModel>,
    /// The line beside the top buttons, and how red it is (0–1): when players come back
    /// (`net-respawn.md` §7).
    pub notice: Option<(String, f32)>,
    /// How two teams stand (`net-pvp.md` §6).
    pub score: Option<Score>,
    /// C's team in a round between two.
    pub team: Option<TeamHeading>,
}

impl CrewModel {
    /// A member by id.
    pub fn member(&self, id: u16) -> Option<&MemberModel> {
        self.members.iter().find(|m| m.id == id)
    }

    /// Matching targets of an order.
    pub fn targets(&self, id: &str) -> &[u16] {
        self.targets
            .iter()
            .find(|(i, _)| i == id)
            .map_or(&[], |(_, v)| v.as_slice())
    }
}

/// Keys of one frame (bindings already resolved by the client; text-box
/// focus already checked).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CrewKeys {
    /// `CrewOrders` hit.
    pub crew_orders: bool,
    /// `Command` held.
    pub command_held: bool,
    /// `Command` hit.
    pub command_hit: bool,
    /// `ContextualCommand` held.
    pub contextual: bool,
    /// `SelectNextCharacter` hit.
    pub next: bool,
    /// `SelectPreviousCharacter` hit.
    pub previous: bool,
    /// `ChatBox` hit.
    pub chat_box: bool,
    /// `ActiveChat` hit.
    pub active_chat: bool,
    /// `ToggleChatMode` hit.
    pub toggle_mode: bool,
    /// Escape hit.
    pub escape: bool,
    /// Digit keys D0…D9 hit.
    pub digits: [bool; 10],
    /// Shift held.
    pub shift_held: bool,
    /// Up arrow hit.
    pub up: bool,
    /// Down arrow hit.
    pub down: bool,
}

/// One frame of input.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CrewInput {
    /// Mouse position.
    pub mouse: [f32; 2],
    /// Primary pressed this frame.
    pub primary_down: bool,
    /// Primary held.
    pub primary_held: bool,
    /// Primary released this frame.
    pub primary_clicked: bool,
    /// Secondary released this frame.
    pub secondary_clicked: bool,
    /// Wheel notches.
    pub wheel: f32,
    /// Keys.
    pub keys: CrewKeys,
    /// Seconds since the last frame.
    pub dt: f32,
}

/// Who an order goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueTarget {
    /// A chosen character.
    Character(u16),
    /// Quick assignment (§9.3).
    Quick,
    /// Crew-wide (no recipient).
    CrewWide,
}

/// What the client must do.
#[derive(Debug, Clone, PartialEq)]
pub enum CrewAction {
    /// Switch control to a character (§5.3).
    Select(u16),
    /// Open the command interface (row command button).
    OpenCommand {
        /// Character context.
        character: Option<u16>,
    },
    /// Issue an order (§9.1).
    Issue {
        /// Identifier.
        order: String,
        /// Option.
        option: String,
        /// Target item.
        target: Option<u16>,
        /// Recipient.
        recipient: IssueTarget,
    },
    /// Re-issue a previous order (§6.2 click).
    Reissue {
        /// The character.
        character: u16,
        /// The order.
        order: OrderIcon,
    },
    /// Dismiss a current order (§6.1 right click).
    Dismiss {
        /// The character.
        character: u16,
        /// The order.
        order: OrderIcon,
    },
    /// Accuse a player of being the traitor, or no longer.
    Accuse {
        /// The character.
        character: u16,
        /// Accuse them.
        on: bool,
    },
    /// A report button was clicked (§9.4).
    Report(String),
    /// Crew list indices after rearranging (§4.7).
    Renumber(Vec<(u16, i32)>),
    /// Send a typed chat line (`chat.md` §4.1).
    SendChat {
        /// Message without prefix.
        message: String,
        /// Full typed text.
        typed: String,
        /// Wants the radio.
        radio: bool,
    },
    /// Set a radio's channel (`chat.md` §9).
    SetChannel {
        /// The radio item.
        item: u16,
        /// Channel.
        channel: i32,
    },
    /// Store a channel in a radio preset.
    StorePreset {
        /// The radio item.
        item: u16,
        /// Preset index.
        index: usize,
        /// Channel.
        channel: i32,
    },
    /// Open the menu of the player of a character (right click on the row).
    PlayerMenu(u16),
    /// Turn the voice of the player of a character off or on.
    Mute {
        /// The character.
        character: u16,
        /// Off.
        muted: bool,
    },
    /// Play a UI sound.
    Sound(UiSound),
    /// The `TabMenuButton` was clicked: toggle the info tab menu
    /// (`tab-menu.md` §2.4).
    ToggleTabMenu,
}

/// What an update returns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CrewOutput {
    /// Actions.
    pub actions: Vec<CrewAction>,
    /// The mouse is on a crew HUD component.
    pub mouse_on_ui: bool,
    /// The chat input has the keyboard focus.
    pub typing: bool,
    /// The command interface is open (or closed this update).
    pub command_open: bool,
}

/// Sprites of the crew list (`CommandUIAtlas.png`, §4.1 step 4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Art {
    /// Job-indicator disc.
    pub job_disc: Option<Icon>,
    /// Previous-order arrow.
    pub previous_arrow: Option<Icon>,
    /// The `GUISoundIcon` sprite and its sheet step.
    pub sound_icon: Option<(Icon, [f32; 2])>,
}

/// Draws a named style's sprite for a state with the style's colour for
/// that state (or `color`).
pub fn draw_style(
    ui: &mut Ui,
    list: &mut UiDrawList,
    style: &str,
    state: State,
    rect: Rect,
    color: Option<Color>,
) {
    let Some(st) = ui.resources().styles.style(style).cloned() else {
        return;
    };
    let c = color.unwrap_or(match state {
        State::Hover | State::HoverSelected => st.hover_color,
        State::Pressed => st.pressed_color,
        State::Selected => st.selected_color,
        State::None => st.color,
    });
    if let Some(sprite) = paint::style_sprite(ui, style, state) {
        paint::ui_sprite(ui, list, &sprite, rect, c);
    }
}

/// The text block of a text box (the first child of its frame).
pub fn text_box_block(ui: &Ui, id: crate::ui::NodeId) -> Option<crate::ui::NodeId> {
    let (frame, _) = ui.text_box_parts(id)?;
    ui.children(frame).first().copied()
}

/// Draws a child style of a named style (scroll-bar parts).
pub fn draw_child_style(ui: &mut Ui, list: &mut UiDrawList, style: &str, child: &str, rect: Rect) {
    draw_child_style_as(ui, list, style, child, rect, false);
}

/// As [`draw_child_style`], in the child style's disabled colour when
/// `disabled`.
pub fn draw_child_style_as(
    ui: &mut Ui,
    list: &mut UiDrawList,
    style: &str,
    child: &str,
    rect: Rect,
    disabled: bool,
) {
    let Some(st) = ui
        .resources()
        .styles
        .style(style)
        .and_then(|s| s.child(child))
        .cloned()
    else {
        return;
    };
    if let Some(sprite) = st.sprites_for(State::None).next().cloned() {
        let color = if disabled {
            st.disabled_color
        } else {
            st.color
        };
        paint::ui_sprite(ui, list, &sprite, rect, color);
    }
}

/// The whole crew HUD.
#[derive(Debug)]
pub struct CrewHud {
    /// HUD areas.
    pub layout: HudLayout,
    /// The crew list.
    pub list: CrewList,
    /// The command interface.
    pub command: CommandWheel,
    /// The chat box.
    pub chat: ChatBox,
    /// The objective list.
    pub objectives: ObjectiveList,
    /// The score of two teams.
    pub score: ScoreBoard,
    team: Option<TeamHeading>,
    /// Speech bubbles.
    pub bubbles: Bubbles,
    /// Wheel content.
    pub data: WheelData,
    /// Sprites.
    pub art: Art,
    /// Report button identifiers and icons, sorted by identifier.
    pub reports: Vec<(String, Option<Icon>, Color)>,
    /// Remembered crew menu preference (`crewmenuopen`).
    pub crew_preference: bool,
    /// Minimum width of the chat mode dropdown (widest option + paddings,
    /// `chat.md` §5).
    pub mode_min: i32,
    /// The info tab menu is open (its button is drawn selected,
    /// `tab-menu.md` §2.4).
    pub tab_menu_open: bool,
    scales: (u32, u32, f32, f32),
    tip: Option<Tip>,
    mouse: [f32; 2],
    player_menu: Option<voice::PlayerMenu>,
}

impl CrewHud {
    /// Flashes the order an event points at while the command interface
    /// shows it.
    pub fn highlight_order(&mut self, h: &OrderHighlight) {
        self.command.highlight(&self.data, h);
    }

    /// A HUD for a `w`×`h` screen with the open preferences.
    pub fn new(
        w: u32,
        h: u32,
        hud_scale: f32,
        inventory_scale: f32,
        crew_open: bool,
        chat_open: bool,
    ) -> Self {
        let mut list = CrewList::default();
        list.open = crew_open;
        list.open_state = if crew_open { 1.0 } else { 0.0 };
        Self {
            layout: HudLayout::new(w, h, hud_scale, inventory_scale, h as i32 - 30, 46),
            list,
            command: CommandWheel::default(),
            chat: ChatBox::new(chat_open),
            objectives: ObjectiveList::default(),
            score: ScoreBoard::default(),
            team: None,
            bubbles: Bubbles::default(),
            data: WheelData::default(),
            art: Art::default(),
            reports: Vec::new(),
            crew_preference: crew_open,
            mode_min: 0,
            tab_menu_open: false,
            scales: (w, h, hud_scale, inventory_scale),
            tip: None,
            mouse: [0.0; 2],
            player_menu: None,
        }
    }

    /// Screen or scale change (§4.9).
    pub fn resize(&mut self, w: u32, h: u32, hud_scale: f32, inventory_scale: f32) {
        if self.scales != (w, h, hud_scale, inventory_scale) {
            self.scales = (w, h, hud_scale, inventory_scale);
            self.layout = HudLayout::new(w, h, hud_scale, inventory_scale, h as i32 - 30, 46);
            self.command.close();
        }
    }

    /// The crew list geometry.
    pub fn list_layout(&self) -> CrewListLayout {
        let layout = CrewListLayout::new(&self.layout);
        if self.team.is_some() {
            layout.below(TeamHeading::height(self.layout.g))
        } else {
            layout
        }
    }

    /// The row geometry.
    pub fn row_layout(&self) -> RowLayout {
        let l = self.list_layout();
        RowLayout::new(l.row_w, l.row_h, 2)
    }

    /// The chat box geometry.
    pub fn chat_layout(&self) -> ChatLayout {
        ChatLayout::new(&self.layout, self.reports.len(), self.mode_min)
    }

    /// Toggles the crew list (§4.5).
    pub fn toggle_crew_list(&mut self) {
        self.list.open = !self.list.open;
        self.crew_preference = self.list.open;
    }

    /// Auto-hide of the crew list (C's selected item set, §4.5,
    /// `turret-hud.md` §2.2): `hide` closes it without touching the
    /// preference, else it returns to the preference (one-shot: the
    /// player can reopen it with its toggle meanwhile).
    pub fn hide_crew_list(&mut self, hide: bool) {
        self.list.open = if hide { false } else { self.crew_preference };
    }

    /// Auto-hide of the chat box (the F event of `turret-hud.md` §2.2, or
    /// switching to a character at a controller, CO §5.3), or its return
    /// to the preference.
    pub fn hide_chat(&mut self, hide: bool) {
        self.chat.auto_hide(hide);
    }

    /// The chat input has the keyboard focus.
    pub fn typing(&self, ui: &Ui) -> bool {
        self.chat.typing(ui)
    }

    /// Adds a chat message; returns its sound.
    pub fn add_message(&mut self, ui: &mut Ui, line: ChatLine, speaker: Option<u16>) -> UiSound {
        if let Some(s) = speaker
            && let Some(r) = self.list.row_mut(s)
        {
            r.speaking = 1.0;
        }
        let l = self.chat_layout();
        self.chat.add(ui, &l, line)
    }

    /// One frame (`crew-and-orders.md` §15 tick placement: switch keys;
    /// command interface; chat box; crew list; reports).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        model: &CrewModel,
        input: &CrewInput,
        events: &[UiEvent],
    ) -> CrewOutput {
        let mut out = CrewOutput::default();
        self.mouse = input.mouse;
        self.command.closed_this_update = false;
        let mut mouse_on = false;
        // Behind the map no key and no button of the hidden parts counts.
        let k = if model.map_open {
            Default::default()
        } else {
            input.keys
        };
        let typing = self.chat.typing(ui);
        if model.map_open {
            self.command.close();
        }
        if !model.hud_shown {
            self.command.close();
            return out;
        }
        // Switch keys (§5.2).
        if !typing && model.switch_allowed && !model.members.is_empty() && (k.next || k.previous) {
            let rows: Vec<u16> = self.list.rows.iter().map(|r| r.id).collect();
            let eligible = |id: u16| {
                model
                    .member(id)
                    .is_some_and(|m| m.player_team && !m.removed)
            };
            if let Some(i) = list::switch_target(&rows, model.controlled, k.next, &eligible)
                && let Some(&id) = rows.get(i)
            {
                out.actions.push(CrewAction::Select(id));
            }
        }
        // Crew list toggle (§4.5).
        if !typing && k.crew_orders {
            self.toggle_crew_list();
            out.actions.push(CrewAction::Sound(UiSound::PopupMenu));
        }
        // Top-left buttons (§3).
        let buttons = layout::top_buttons(&self.layout, self.toggle_sprite_size(ui));
        for (i, b) in buttons.iter().enumerate() {
            if b.contains(input.mouse) && !model.map_open {
                mouse_on = true;
                if input.primary_clicked {
                    out.actions.push(CrewAction::Sound(UiSound::Select));
                    match i {
                        0 => self.toggle_crew_list(),
                        1 if self.command.open => self.command.close(),
                        1 if model.can_issue => {
                            self.command.open(self.layout.g, None, &self.data, model)
                        }
                        2 => out.actions.push(CrewAction::ToggleTabMenu),
                        _ => {}
                    }
                }
            }
        }
        // Command interface by key (§7.1).
        let (w, h) = ui.screen();
        if !self.command.closed_this_update
            && k.command_held
            && !typing
            && !self.command.open
            && !self.command.clickless
            && model.can_issue
            && !model.command_key_off
        {
            let context = if model.mouse_on_portrait {
                model.controlled
            } else {
                self.list.hovered()
            };
            self.command.open(self.layout.g, context, &self.data, model);
            self.command.clickless = true;
            self.command.opening_click = true;
            out.actions.push(CrewAction::Sound(UiSound::PopupMenu));
        } else if self.command.open {
            let centre = [w as f32 / 2.0, h as f32 / 2.0];
            let data = std::mem::take(&mut self.data);
            self.command
                .update(input, centre, &data, model, &mut out.actions, &mut mouse_on);
            self.data = data;
        }
        if !self.command.open && !k.command_held {
            self.command.clickless = false;
        }
        // Chat keys (CB §8.1).
        if model.controlled.is_some() && !typing {
            if k.active_chat {
                let radio = self.chat.radio_mode;
                self.chat.start_typing(ui, radio);
            } else if k.toggle_mode {
                let radio = !self.chat.radio_mode;
                self.chat.set_mode(ui, radio);
            } else if k.chat_box {
                self.chat.toggle();
            }
        }
        let cl = self.chat_layout();
        self.chat.update(
            ui,
            &cl,
            events,
            input,
            model.controlled.is_some(),
            model.dead_or_mute,
            &model.texts.chat_modes,
            model.radio.as_ref(),
            &mut out.actions,
            &mut mouse_on,
        );
        let ll = self.list_layout();
        let rl = self.row_layout();
        if self.command.open || model.map_open {
            self.list.clear_hover();
        } else {
            // The mouse on a menu above the list is not on the list.
            let mut input = *input;
            if self.player_menu.is_some() {
                input.mouse = [-1.0; 2];
                input.primary_down = false;
                input.primary_clicked = false;
                input.secondary_clicked = false;
            }
            self.list.update(
                &ll,
                &rl,
                self.layout.p,
                model,
                &input,
                &mut out.actions,
                &mut mouse_on,
            );
        }
        // Report buttons (§8.2–§8.3).
        if model.can_report && self.chat.amount > 0.0 || model.can_report {
            let slide = self.chat.slide(&cl);
            for (i, (id, _, _)) in self.reports.iter().enumerate() {
                let mut r = cl.report_button(i);
                r.x += slide;
                if r.contains(input.mouse) {
                    mouse_on = true;
                    if input.primary_clicked && model.can_issue {
                        out.actions.push(CrewAction::Sound(UiSound::Select));
                        out.actions.push(CrewAction::Report(id.clone()));
                    }
                }
            }
        }
        self.objectives.update(input.dt);
        self.score.update(input.dt);
        self.team.clone_from(&model.team);
        if self.score.set(model.score) {
            out.actions.push(CrewAction::Sound(UiSound::UiMessage));
        }
        // Opening by the row command button.
        let opens: Vec<Option<u16>> = out
            .actions
            .iter()
            .filter_map(|a| match a {
                CrewAction::OpenCommand { character } => Some(*character),
                _ => None,
            })
            .collect();
        for c in opens {
            self.command.open(self.layout.g, c, &self.data, model);
        }
        // The menu of a player on a server (`net-voice.md` §7.4).
        if let Some(menu) = self.player_menu {
            out.actions.extend(menu.chosen(events));
            mouse_on = true;
            if !ui.context_menu_open() {
                self.player_menu = None;
            }
        }
        for a in &out.actions {
            if let CrewAction::PlayerMenu(id) = *a {
                self.player_menu = voice::PlayerMenu::open(ui, model, id);
            }
        }
        out.mouse_on_ui = mouse_on;
        out.typing = self.chat.typing(ui);
        out.command_open = self.command.open || self.command.closed_this_update;
        out
    }

    fn toggle_sprite_size(&self, ui: &Ui) -> [i32; 2] {
        paint::style_sprite(ui, "CrewListToggleButton", State::None)
            .and_then(|s| s.sprite.source)
            .map_or([111, 66], |r| [r[2], r[3]])
    }

    /// Draws everything under the command interface: crew list,
    /// top-left buttons, chat box, reports and objectives.
    pub fn draw(&mut self, ui: &mut Ui, list: &mut UiDrawList, model: &CrewModel) {
        self.tip = None;
        if !model.hud_shown {
            return;
        }
        let mouse = self.mouse;
        let mut tip = None;
        // Objectives (update order −1: under everything).
        self.objectives.draw(
            ui,
            list,
            self.layout.tutorial,
            &mut tip,
            mouse,
            &model.texts.objective_tooltip,
        );
        self.score.draw(ui, list, self.layout.tutorial);
        if model.list_shown && !model.map_open {
            let ll = self.list_layout();
            let rl = self.row_layout();
            if let Some(team) = &self.team {
                team.draw(ui, list, self.layout.crew);
            }
            self.list.draw(
                ui,
                list,
                &ll,
                &rl,
                self.layout.p,
                model,
                &self.art,
                &mut tip,
                // Under an open menu nothing explains itself.
                self.player_menu.map_or(mouse, |_| [-1.0; 2]),
            );
        }
        let mut buttons = layout::top_buttons(&self.layout, self.toggle_sprite_size(ui)).to_vec();
        if model.map_open {
            buttons.clear();
        }
        let styles = ["CrewListToggleButton", "CommandButton", "TabMenuButton"];
        let selected = [self.list.open, self.command.open, self.tab_menu_open];
        for (i, b) in buttons.iter().enumerate() {
            let hover = b.contains(mouse);
            let state = match (hover, selected[i]) {
                (true, true) => State::HoverSelected,
                (true, false) => State::Hover,
                (false, true) => State::Selected,
                _ => State::None,
            };
            let color = (i == 1 && !model.can_issue).then(|| {
                ui.resources()
                    .styles
                    .style(styles[i])
                    .map_or(Color::WHITE, |s| s.disabled_color)
            });
            draw_style(ui, list, styles[i], state, *b, color);
            if hover {
                tip = Some(Tip(*b, model.texts.buttons[i].clone()));
            }
        }
        if let (Some((text, red)), Some(last)) = (&model.notice, buttons.last()) {
            let warning = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
            let color = Color::WHITE.lerp(warning, *red);
            let r = layout::notice(&self.layout, *last);
            let text = super::events::wrap_rich(ui, "Font", text, r.w);
            let y = r.y + (r.h - text.size[1]) / 2;
            super::events::rich_block(ui, list, &text, [r.x, y], color);
        }
        let cl = self.chat_layout();
        if model.controlled.is_some() {
            self.chat.draw(
                ui,
                list,
                &cl,
                model.radio.as_ref(),
                &model.texts.channel,
                &mut tip,
                mouse,
                &model.texts.chat_toggle,
                &model.texts.new_messages,
            );
        }
        if model.can_report {
            let red = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
            let slide = self.chat.slide(&cl);
            for (i, (_, icon, color)) in self.reports.iter().enumerate() {
                let mut r = cl.report_button(i);
                r.x += slide;
                if model.report_glow.get(i).copied().unwrap_or(false) {
                    let s = 1.25 + 0.25 * (5.0 * model.time).sin();
                    let gs = r.w as f32 * 1.5 * s;
                    let gr = Rect::new(
                        (r.x as f32 + r.w as f32 / 2.0 - gs / 2.0) as i32,
                        (r.y as f32 + r.h as f32 / 2.0 - gs / 2.0) as i32,
                        gs as i32,
                        gs as i32,
                    );
                    draw_style(
                        ui,
                        list,
                        "OuterGlowCircular",
                        State::None,
                        gr,
                        Some(red.mul_alpha(0.8)),
                    );
                }
                let hover = r.contains(mouse);
                let c = if hover {
                    color.lerp(Color::WHITE, 0.5)
                } else {
                    *color
                };
                if let Some(icon) = icon {
                    // The symbol flipped horizontally.
                    let [sx, sy, sw, sh] = icon.source;
                    list.quad(
                        crate::draw::TextureKey::File(icon.texture.clone()),
                        r.to_f32(),
                        Some([sx + sw, sy, -sw, sh]),
                        c.to_f32(),
                    );
                }
                if hover && let Some(t) = model.texts.report_tooltips.get(i) {
                    tip = Some(Tip(r, t.clone()));
                }
            }
        }
        self.tip = tip;
    }

    /// Draws the chat input (the GUI tree) — call after [`Self::draw`].
    pub fn draw_input(&mut self, ui: &mut Ui, list: &mut UiDrawList, model: &CrewModel) {
        let chat = model.controlled.is_some() && self.chat.amount > 0.0;
        if model.hud_shown && (chat || ui.context_menu_open()) {
            ui.draw_layers(list, &mut |_, _, _| {});
        }
        if model.hud_shown && chat {
            let cl = self.chat_layout();
            let mouse = self.mouse;
            self.chat.draw_send(ui, list, &cl, mouse);
        }
    }

    /// Draws the command interface (update order 1, above the HUD).
    pub fn draw_command(&mut self, ui: &mut Ui, list: &mut UiDrawList) {
        let mut tip = None;
        self.command
            .draw(ui, list, &self.data, &mut tip, self.mouse);
        if tip.is_some() {
            self.tip = tip;
        }
    }

    /// Draws the tooltip of the hovered crew HUD component.
    pub fn draw_tooltip(&mut self, ui: &mut Ui, list: &mut UiDrawList) {
        if let Some(Tip(r, t)) = self.tip.take() {
            ui.draw_tooltip_at(list, r, &t, TooltipPlacement::BelowCenter);
        }
    }
}
