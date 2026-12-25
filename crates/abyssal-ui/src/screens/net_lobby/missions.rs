// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's mission types.
//! Rules: `docs/specs/net-lobby-screen.md` §5.

use super::model::{LobbyAction, LobbyData, LobbyMissionType};
use super::widgets::sub_header;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Opacity of what the player may not change (§7.1).
pub(super) const DIMMED: f32 = 0.8;

/// The panel.
#[derive(Debug)]
pub(super) struct Missions {
    holder: NodeId,
    list: NodeId,
    buttons: [NodeId; 2],
    /// Tick boxes and their types, in display order.
    ticks: Vec<(NodeId, String)>,
    /// The types the ticks were built from and the mode was PvP.
    built: Option<(Vec<String>, bool)>,
}

fn shown_name(t: &dyn MenuTexts, id: &str) -> String {
    t.game_opt(&format!("MissionType.{id}"))
        .unwrap_or_else(|| id.to_owned())
}

/// What select all, deselect all and a click on a box change (§5): types to
/// add and to remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    All,
    Nearly,
    Tick(usize, bool),
}

/// The actions of a change; `ticked` are the boxes after it.
fn actions(types: &[String], ticked: &[bool], change: Change) -> Vec<LobbyAction> {
    let add = |i: usize| LobbyAction::AddMissionType(types[i].clone());
    let remove = |i: usize| LobbyAction::RemoveMissionType(types[i].clone());
    if types.is_empty() {
        return Vec::new();
    }
    match change {
        Change::All => (0..types.len()).map(add).collect(),
        Change::Nearly => std::iter::once(add(0))
            .chain((1..types.len()).map(remove))
            .collect(),
        Change::Tick(i, true) => vec![add(i)],
        // One type stays: the first.
        Change::Tick(0, false) if !ticked.contains(&true) => vec![add(0)],
        Change::Tick(i, false) if !ticked.contains(&true) => vec![add(0), remove(i)],
        Change::Tick(i, false) => vec![remove(i)],
    }
}

impl Missions {
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> Self {
        let holder = ui.group(Some(parent), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(holder, 0, 0.0, true);
        sub_header(ui, holder, &t.game("MissionType"));
        let list = ui.list_box(Some(holder), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_selectable(list, false);
        let content = ui.list_content(list);
        let row = ui.group(Some(content), Layout::rel(1.0, 0.1), true, Anchor::TopLeft);
        ui.set_group(row, 0, 0.0, true);
        let buttons = ["selectall", "deselectall"].map(|key| {
            let b = ui.button(
                Some(row),
                Layout::rel(0.5, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(b, true, false);
            b
        });
        let h = ui.rect(buttons[0]).h.max(1);
        ui.set_limits(row, [0, h], [i32::MAX, h]);
        ui.dim_disabled_tree(row, DIMMED);
        Self {
            holder,
            list,
            buttons,
            ticks: Vec::new(),
            built: None,
        }
    }

    fn rebuild(&mut self, ui: &mut Ui, t: &dyn MenuTexts, d: &LobbyData) {
        for (old, _) in self.ticks.drain(..) {
            ui.remove(old);
        }
        let pvp = d.is_pvp();
        let mut types: Vec<&LobbyMissionType> = d
            .mission_types
            .iter()
            .filter(|m| if pvp { m.pvp } else { m.coop })
            .collect();
        types.sort_by_cached_key(|m| shown_name(t, &m.identifier));
        let content = ui.list_content(self.list);
        for m in types {
            let tick = ui.tick_box(
                Some(content),
                Layout::rel(1.0, 0.05),
                &shown_name(t, &m.identifier),
                StyleRef::Default,
            );
            ui.set_auto_scale(tick, true, false);
            ui.set_tooltip(
                tick,
                t.game_opt(&format!("MissionTypeDescription.{}", m.identifier)),
            );
            if let Some(c) = m.accent {
                ui.set_text_state_colors(tick, [c; 4]);
            }
            ui.dim_disabled_tree(tick, DIMMED);
            self.ticks.push((tick, m.identifier.clone()));
        }
    }

    pub fn sync(&mut self, ui: &mut Ui, t: &dyn MenuTexts, d: &LobbyData) {
        ui.set_visible(self.holder, d.has_missions());
        if !d.has_missions() {
            return;
        }
        let types: Vec<String> = d
            .mission_types
            .iter()
            .map(|m| m.identifier.clone())
            .collect();
        let built = Some((types, d.is_pvp()));
        if self.built != built {
            self.rebuild(ui, t, d);
            self.built = built;
        }
        for (tick, id) in &self.ticks {
            let m = d.mission_types.iter().find(|m| m.identifier == *id);
            ui.set_ticked(*tick, m.is_some_and(|m| m.selected));
            ui.set_tree_enabled(*tick, d.may.manage_settings);
        }
        for b in self.buttons {
            ui.set_enabled(b, d.may.manage_settings);
        }
    }

    pub fn event(&mut self, ui: &mut Ui, event: &UiEvent, out: &mut Vec<LobbyAction>) {
        let change = match *event {
            UiEvent::Clicked(id) if id == self.buttons[0] => Change::All,
            UiEvent::Clicked(id) if id == self.buttons[1] => Change::Nearly,
            UiEvent::Toggled(id, on) => match self.ticks.iter().position(|x| x.0 == id) {
                Some(i) => Change::Tick(i, on),
                None => return,
            },
            _ => return,
        };
        let types: Vec<String> = self.ticks.iter().map(|x| x.1.clone()).collect();
        let ticked: Vec<bool> = self.ticks.iter().map(|x| ui.ticked(x.0)).collect();
        let actions = actions(&types, &ticked, change);
        // The boxes follow at once; the server's answer confirms them.
        for action in &actions {
            let (id, on) = match action {
                LobbyAction::AddMissionType(id) => (id, true),
                LobbyAction::RemoveMissionType(id) => (id, false),
                _ => continue,
            };
            if let Some((tick, _)) = self.ticks.iter().find(|x| x.1 == *id) {
                ui.set_ticked(*tick, on);
            }
        }
        out.extend(actions);
    }

    /// Both buttons and the boxes (tests).
    #[cfg(test)]
    pub fn parts(&self) -> ([NodeId; 2], Vec<(NodeId, String)>) {
        (self.buttons, self.ticks.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(s: &str) -> LobbyAction {
        LobbyAction::AddMissionType(s.into())
    }

    fn remove(s: &str) -> LobbyAction {
        LobbyAction::RemoveMissionType(s.into())
    }

    #[test]
    fn one_type_always_stays() {
        let types = ["a", "b", "c"].map(str::to_owned);
        let run = |ticked: [bool; 3], c| actions(&types, &ticked, c);
        let [x, o] = [true, false];
        assert_eq!(run([o, o, o], Change::All), [add("a"), add("b"), add("c")]);
        assert_eq!(
            run([x, x, x], Change::Nearly),
            [add("a"), remove("b"), remove("c")]
        );
        assert_eq!(run([x, x, o], Change::Tick(1, true)), [add("b")]);
        assert_eq!(run([x, o, o], Change::Tick(1, false)), [remove("b")]);
        assert_eq!(
            run([o, o, o], Change::Tick(1, false)),
            [add("a"), remove("b")]
        );
        assert_eq!(run([o, o, o], Change::Tick(0, false)), [add("a")]);
        assert!(actions(&[], &[], Change::Nearly).is_empty());
    }
}
