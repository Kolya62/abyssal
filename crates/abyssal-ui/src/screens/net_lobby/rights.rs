// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a player may do: the part of their window where it is changed, and
//! the box that says that one's own rights have changed.
//! Rules: `docs/specs/net-admin.md` §4, §5.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::model::{LobbyAction, LobbyClient, RankView, RightsView};
use super::widgets::{named, px};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// The flag without which console commands do not count.
const CONSOLE_COMMANDS: u32 = 0x80;
/// Seconds after a change in which the server's answer may still be an older
/// state.
const HOLD: f32 = 1.0;
/// The least number of rows the lists show.
const LEAST_ROWS: i32 = 6;

/// The name of a rank in the player's language.
pub(super) fn rank_name(t: &dyn MenuTexts, rank: &RankView) -> String {
    let name = t.game_opt(&format!("permissionpresetname.{}", rank.name));
    name.unwrap_or_else(|| rank.name.clone())
}

/// What a rank is good for.
pub(super) fn rank_help(t: &dyn MenuTexts, rank: &RankView) -> String {
    let text = t.game_opt(&format!("permissionpresetdescription.{}", rank.name));
    text.unwrap_or_else(|| rank.description.clone())
}

fn flag_name(t: &dyn MenuTexts, name: &str) -> String {
    let text = t.game_opt(&format!("ClientPermission.{name}"));
    text.unwrap_or_else(|| name.to_owned())
}

/// A column: "all" and a list of tick boxes.
#[derive(Debug)]
struct Column<T> {
    all: NodeId,
    ticks: Vec<(NodeId, T)>,
}

/// Heights of the lines.
#[derive(Debug, Clone, Copy)]
struct Lines {
    word: i32,
    tick: i32,
    choice: i32,
    gap: i32,
}

impl Lines {
    fn of(ui: &Ui) -> Self {
        let style = |name: &str, least: f32| ui.style_height(name).unwrap_or(px(ui, least)).max(1);
        Self {
            word: px(ui, 25.0),
            tick: style("GUITickBox", 24.0).max(16),
            choice: style("GUIDropDown", 30.0),
            gap: px(ui, 8.0),
        }
    }

    /// Everything but the lists.
    fn rest(self) -> i32 {
        2 * self.word + self.choice + self.tick + 3 * self.gap
    }
}

/// The height the part needs at least.
pub(super) fn least_height(ui: &Ui) -> i32 {
    let lines = Lines::of(ui);
    lines.rest() + LEAST_ROWS * lines.tick
}

/// The part of a player's window with their rights.
#[derive(Debug)]
pub(super) struct RightsPanel {
    client: u8,
    view: Arc<RightsView>,
    rank: NodeId,
    flags: Column<u32>,
    commands: Column<String>,
    /// What is shown.
    now: (u32, BTreeSet<String>),
    hold: f32,
}

impl RightsPanel {
    /// Builds it `w` wide and `h` high at `y` in the window.
    pub fn build(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        parent: NodeId,
        [w, y, h]: [i32; 3],
        view: &Arc<RightsView>,
        c: &LobbyClient,
    ) -> Self {
        let lines = Lines::of(ui);
        let head = |ui: &mut Ui, at: [i32; 2], w: i32, key: &str| {
            let id = ui.text(
                Some(parent),
                Layout::abs(w, lines.word).offset(at[0], at[1]),
                &t.game(key),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SubHeadingFont"), false, None);
            ui.set_text_padding(id, [0.0; 4]);
            ui.set_auto_scale(id, true, false);
            ui.set_focusable(id, false);
        };
        head(ui, [0, y], w, "Rank");
        let mut names: Vec<String> = view.ranks.iter().map(|r| rank_name(t, r)).collect();
        names.push(t.game("CustomRank"));
        let rank = ui.drop_down(
            Some(parent),
            Layout::abs(w, lines.choice).offset(0, y + lines.word),
            &names,
            None,
            StyleRef::Default,
        );
        ui.set_enabled(rank, !c.me);

        let gap = w / 20;
        let half = (w - gap) / 2;
        let y = y + lines.word + lines.choice + lines.gap;
        let bottom = h - lines.rest() + lines.gap;
        let column = |ui: &mut Ui, x: i32, key: &str| {
            head(ui, [x, y], half, key);
            let all = ui.tick_box(
                Some(parent),
                Layout::abs(half, lines.tick).offset(x, y + lines.word),
                &t.game("clientpermission.all"),
                StyleRef::Default,
            );
            ui.set_auto_scale(all, true, false);
            ui.set_enabled(all, !c.me);
            let list = ui.list_box(
                Some(parent),
                Layout::abs(half, bottom.max(lines.tick))
                    .offset(x, y + lines.word + lines.tick + lines.gap / 2),
                StyleRef::Default,
            );
            ui.set_list_selectable(list, false);
            ui.recompute();
            (all, list)
        };
        let tick = |ui: &mut Ui, list: NodeId, words: &str, tip: Option<String>| {
            let content = ui.list_content(list);
            let id = ui.tick_box(
                Some(content),
                Layout::rel(1.0, 0.0).limits([0, lines.tick], [i32::MAX, lines.tick]),
                words,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SmallFont"), false, None);
            ui.set_auto_scale(id, true, false);
            ui.set_tooltip(id, tip);
            ui.set_enabled(id, !c.me);
            id
        };
        let (all, list) = column(ui, 0, "Permissions");
        let flags = { view.flags.iter() }
            .map(|(bit, name)| {
                let tip = t.game_opt(&format!("ClientPermission.{name}.description"));
                (tick(ui, list, &flag_name(t, name), tip), *bit)
            })
            .collect();
        let flags = Column { all, ticks: flags };
        let (all, list) = column(ui, half + gap, "PermittedConsoleCommands");
        // Those the player has and nobody here knows are shown too.
        let known = |name: &str| view.commands.iter().any(|c| c.0 == name);
        let foreign = c.commands.iter().filter(|n| !known(n));
        let mut names: Vec<(String, Option<String>)> = view.commands.clone();
        names.extend(foreign.map(|n| (n.clone(), None)));
        let commands = { names.into_iter() }
            .map(|(name, help)| (tick(ui, list, &name, help), name))
            .collect();
        let commands = Column {
            all,
            ticks: commands,
        };
        let mut it = Self {
            client: c.id,
            view: Arc::clone(view),
            rank,
            flags,
            commands,
            now: (0, BTreeSet::new()),
            hold: 0.0,
        };
        it.show(ui, c.flags, c.commands.iter().cloned().collect());
        it
    }

    /// Shows these rights.
    fn show(&mut self, ui: &mut Ui, flags: u32, commands: BTreeSet<String>) {
        for (id, bit) in &self.flags.ticks {
            ui.set_ticked(*id, flags & bit != 0);
        }
        for (id, name) in &self.commands.ticks {
            ui.set_ticked(*id, commands.contains(name));
        }
        let all = self.flags.ticks.iter().all(|(_, bit)| flags & bit != 0);
        ui.set_ticked(self.flags.all, all);
        let all = { self.commands.ticks.iter() }.all(|(_, name)| commands.contains(name));
        ui.set_ticked(self.commands.all, all);
        let same = |r: &RankView| r.flags == flags && r.commands.iter().eq(commands.iter());
        let ranks = &self.view.ranks;
        let rank = ranks.iter().position(same).unwrap_or(ranks.len());
        ui.select_drop_down(self.rank, rank);
        self.now = (flags, commands);
    }

    /// Each update: takes over what the server says, unless the player has
    /// just changed something.
    pub fn update(&mut self, ui: &mut Ui, dt: f32, c: &LobbyClient) {
        self.hold = (self.hold - dt).max(0.0);
        let same = self.now.0 == c.flags && self.now.1.iter().eq(c.commands.iter());
        if self.hold <= 0.0 && !same {
            self.show(ui, c.flags, c.commands.iter().cloned().collect());
        }
    }

    /// Handles an event; the new rights if the player has changed them.
    pub fn event(&mut self, ui: &mut Ui, event: &UiEvent) -> Option<LobbyAction> {
        let (mut flags, mut commands) = self.now.clone();
        match *event {
            UiEvent::Chosen(id, index) if id == self.rank => {
                // "Custom" is the last one and changes nothing.
                let rank = self.view.ranks.get(index)?;
                flags = rank.flags;
                commands = rank.commands.iter().cloned().collect();
            }
            UiEvent::Toggled(id, on) if id == self.flags.all => {
                for (_, bit) in &self.flags.ticks {
                    flags = if on { flags | bit } else { flags & !bit };
                }
            }
            UiEvent::Toggled(id, on) if id == self.commands.all => {
                let names = self.commands.ticks.iter().map(|(_, name)| name.clone());
                commands = names.filter(|_| on).collect();
            }
            UiEvent::Toggled(id, on) => {
                if let Some((_, bit)) = self.flags.ticks.iter().find(|c| c.0 == id) {
                    flags = if on { flags | bit } else { flags & !bit };
                } else {
                    let (_, name) = self.commands.ticks.iter().find(|c| c.0 == id)?;
                    if on {
                        commands.insert(name.clone());
                    } else {
                        commands.remove(name);
                    }
                }
            }
            _ => return None,
        }
        self.hold = HOLD;
        self.show(ui, flags, commands.clone());
        Some(LobbyAction::SetRights {
            client: self.client,
            flags,
            commands: commands.into_iter().collect(),
        })
    }

    /// The drop-down, both "all" and the tick boxes (tests).
    #[cfg(test)]
    pub fn parts(&self) -> (NodeId, [NodeId; 2], Vec<NodeId>, Vec<NodeId>) {
        let ids = |list: Vec<&NodeId>| list.into_iter().copied().collect();
        (
            self.rank,
            [self.flags.all, self.commands.all],
            ids(self.flags.ticks.iter().map(|t| &t.0).collect()),
            ids(self.commands.ticks.iter().map(|t| &t.0).collect()),
        )
    }
}

/// The box that says what the player may do from now on.
pub fn rights_box(
    ui: &mut Ui,
    t: &dyn MenuTexts,
    view: &RightsView,
    flags: u32,
    commands: &[String],
) -> MessageBox {
    let header = t.game("PermissionsChanged");
    let ok = [t.game("ok")];
    if flags == 0 {
        return MessageBox::build(ui, &header, &t.game("PermissionsRemoved"), &ok, None);
    }
    let lines = Lines::of(ui);
    let has: Vec<String> = { view.flags.iter() }
        .filter(|(bit, _)| flags & bit != 0)
        .map(|(_, name)| format!("- {}", flag_name(t, name)))
        .collect();
    // As high as the list of permissions needs, but on the screen.
    let high = i32::try_from(has.len()).unwrap_or(i32::MAX).max(LEAST_ROWS);
    let button = ui.style_height("GUIButton").unwrap_or(35);
    let most = ui.ui_rect().h * 9 / 10;
    let wanted = (high + 1) * lines.tick + 3 * lines.word + button + px(ui, 60.0);
    let h = ((wanted as f32 / 0.85) as i32).min(most);
    let (frame, content) =
        MessageBox::build_custom(ui, &header, &ok, [0.34, 0.1], [px(ui, 620.0), h]);
    ui.recompute();
    let room = ui.rect(content);
    let title = ui.children(content).first().copied();
    let mut used = 0;
    if let Some(id) = title {
        ui.set_text_options(id, Some("LargeFont"), true, None);
        ui.keep_words(id, 0.5);
        used = ui.text_height(id).ceil() as i32;
        ui.set_abs_size(id, [room.w, used]);
        used += 5;
    }
    let row = ui.group(
        Some(content),
        Layout::abs(room.w, (room.h - used).max(1)),
        true,
        Anchor::TopLeft,
    );
    let width = room.w * 19 / 40;
    ui.set_group(row, room.w - 2 * width, 0.0, false);
    let bright = named(ui, "TextColorBright");
    let mut rows = Vec::new();
    let mut column = |ui: &mut Ui, key: &str, lines_of: &[String]| {
        let high = room.h - used;
        let col = ui.group(
            Some(row),
            Layout::abs(width, high.max(1)),
            false,
            Anchor::TopLeft,
        );
        ui.set_fixed_size(col, true);
        let head = ui.text(
            Some(col),
            Layout::abs(width, lines.word),
            &t.game(key),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(head, Some("SubHeadingFont"), false, None);
        ui.set_text_padding(head, [0.0; 4]);
        ui.set_text_color(head, bright);
        ui.set_auto_scale(head, true, false);
        ui.set_focusable(head, false);
        let list = ui.list_box(
            Some(col),
            Layout::abs(width, (high - lines.word - 5).max(1)),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        ui.recompute();
        for line in lines_of {
            let id = ui.text(
                Some(ui.list_content(list)),
                Layout::rel(1.0, 0.0).limits([0, lines.tick], [i32::MAX, lines.tick]),
                line,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SmallFont"), true, None);
            ui.set_focusable(id, false);
            rows.push(id);
        }
    };
    column(ui, "CurrentPermissions", &has);
    if flags & CONSOLE_COMMANDS != 0 {
        column(ui, "PermittedConsoleCommands", commands);
    }
    // Long ones take two lines; twice, as a scroll bar may come with them.
    for _ in 0..2 {
        ui.recompute();
        for &id in &rows {
            ui.keep_words(id, 0.75);
            let h = (ui.text_height(id).ceil() as i32).max(lines.tick);
            ui.set_limits(id, [0, h], [i32::MAX, h]);
        }
    }
    ui.recompute();
    frame
}
