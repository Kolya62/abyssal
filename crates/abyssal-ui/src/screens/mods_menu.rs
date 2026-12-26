// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The settings menu's Mods tab, editable variant without Steam: core
//! package dropdown, enabled and disabled lists with drag and drop, search
//! and filters, context menu, presets and the dependency info box.
//! Rules: `docs/specs/workshop-menu.md` §3–§9 (no-Steam behaviour §10.2,
//! Abyssal decisions §12). The read-only in-game variant (§2) comes with the
//! in-game pause menu. Package data comes from the client; this module only
//! shows it and reports what the user asks for.

use abyssal_core::collections::HashMap;
use std::path::PathBuf;

use crate::color::Color;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::text::Alignment;
use crate::ui::{DragMode, Layout, MenuOption, NodeId, SelectMode, StyleRef, Ui, UiEvent, UiSound};

/// Where a package comes from (§4.5 accent colours, §5.1 order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSource {
    /// The vanilla core package.
    Vanilla,
    /// A DLC package.
    Dlc,
    /// A package in `LocalMods`.
    Local,
    /// An installed Workshop item.
    Workshop,
}

/// One installed package as the Mods tab shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ModInfo {
    /// Identity across refreshes (the manifest path).
    pub key: PathBuf,
    /// Display name.
    pub name: String,
    /// Source.
    pub source: ModSource,
    /// Core package.
    pub is_core: bool,
    /// Name colour: accent colour, or the marker colour (§5.2).
    pub color: Color,
    /// Marker tooltip (empty: none).
    pub tooltip: String,
    /// A red marker applies (core dropdown text colour, §4.3).
    pub has_error: bool,
    /// Package folder (edit button).
    pub dir: PathBuf,
    /// The package declares dependencies (context menu row 8).
    pub has_dependencies: bool,
    /// Passes `ShowOnlySubs` (§5.6).
    pub only_subs: bool,
    /// Passes `ShowOnlyItemAssemblies`.
    pub only_item_assemblies: bool,
    /// Passes both filters together.
    pub only_subs_or_assemblies: bool,
}

/// Everything the tab shows (§5.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModsData {
    /// Installed packages; indices below refer to this list.
    pub mods: Vec<ModInfo>,
    /// Core packages in dropdown order.
    pub core_order: Vec<usize>,
    /// The applied core package.
    pub applied_core: usize,
    /// The applied enabled regular packages, top first.
    pub applied_regular: Vec<usize>,
    /// Disabled regular packages in display order.
    pub disabled: Vec<usize>,
    /// `autoordermodlist`.
    pub auto_order: bool,
}

/// A preset for the load dialog (§8.3), resolved by the client.
#[derive(Debug, Clone, PartialEq)]
pub struct PresetInfo {
    /// Displayed name.
    pub name: String,
    /// Its file.
    pub path: PathBuf,
    /// The original's presets are listed read-only (§12 decision).
    pub read_only: bool,
    /// Core package, if installed.
    pub core: Option<usize>,
    /// Installed regular packages in preset order.
    pub regular: Vec<usize>,
    /// Tooltip (name, core, regular packages; rich text).
    pub tooltip: String,
}

/// One row of the dependency info box (§9.5).
#[derive(Debug, Clone, PartialEq)]
pub struct DependencyRow {
    /// Resolved package name or display name.
    pub name: String,
    /// Non-optional.
    pub required: bool,
    /// `Some(true)` = above, `Some(false)` = below.
    pub above: Option<bool>,
    /// The resolved installed package.
    pub target: Option<usize>,
}

/// What the tab asks the client to do.
#[derive(Debug, Clone, PartialEq)]
pub enum ModsAction {
    /// Open a folder in the file manager.
    OpenFolder(PathBuf),
    /// Rebuild the data (rescan) and call [`ModsPage::populate`].
    Refresh,
    /// The auto-order tick box changed (§5.9).
    AutoOrder(bool),
    /// Save a preset (§8.2).
    SavePreset {
        /// Name as typed.
        name: String,
        /// Pending core.
        core: usize,
        /// Pending enabled list.
        regular: Vec<usize>,
    },
    /// List presets, then call [`ModsPage::open_load_dialog`].
    ListPresets,
    /// Delete a preset file (§8.3).
    DeletePreset(PathBuf),
    /// Compute the rows, then call [`ModsPage::open_dependency_info`].
    DependencyInfo(usize),
}

/// Context menu actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuAct {
    Swap,
    Nothing,
    DependencyInfo(usize),
}

/// The two filters of the popup (no Steam, §4.7.2).
const FILTERS: [&str; 2] = ["ShowOnlySubs", "ShowOnlyItemAssemblies"];

#[derive(Debug)]
struct LoadDialog {
    mb: MessageBox,
    list: NodeId,
    rows: Vec<(NodeId, Option<NodeId>, PresetInfo)>,
}

#[derive(Debug)]
struct DependencyDialog {
    mb: MessageBox,
    buttons: Vec<(NodeId, NodeId, usize)>,
}

/// The editable Mods tab.
#[derive(Debug)]
pub struct ModsPage {
    data: ModsData,
    page: NodeId,
    /// All of it, below the bar of the Workshop.
    content: NodeId,
    core_drop: NodeId,
    core_selected: usize,
    enabled: NodeId,
    disabled: NodeId,
    swap_right: NodeId,
    swap_left: NodeId,
    /// Entry frame → package.
    entries: HashMap<NodeId, usize>,
    /// Edit buttons of local mods → package.
    edit_buttons: Vec<(NodeId, usize)>,
    refresh: NodeId,
    auto_order: NodeId,
    load: NodeId,
    save: NodeId,
    search: NodeId,
    placeholder: NodeId,
    clear: NodeId,
    filter_button: NodeId,
    filter_popup: NodeId,
    filter_ticks: [NodeId; 2],
    filters: [bool; 2],
    drag_origin: Option<NodeId>,
    menu: Option<(NodeId, Vec<MenuAct>)>,
    save_dialog: Option<(MessageBox, NodeId)>,
    load_dialog: Option<LoadDialog>,
    dependency_dialog: Option<DependencyDialog>,
}

impl ModsPage {
    /// Builds the tab into the settings menu's Mods page (§3–§4).
    pub fn build(ui: &mut Ui, page: NodeId, t: &dyn MenuTexts, data: ModsData) -> Self {
        Self::build_below(ui, page, t, data, 0)
    }

    /// The same below something `top` pixels high: the bar of the Workshop (§3.1).
    pub fn build_below(
        ui: &mut Ui,
        page: NodeId,
        t: &dyn MenuTexts,
        data: ModsData,
        top: i32,
    ) -> Self {
        let scale = ui.scale().scale;
        // §3.1: without Steam the sub-tab bar has no size but its spacing
        // stays, so the content frame starts trunc(4 × scale) px lower.
        let gap = top.max((4.0 * scale) as i32);
        let page_rect = ui.rect(page);
        let content = ui.frame(
            Some(page),
            Layout::abs(page_rect.w, (page_rect.h - gap).max(1)).anchor(Anchor::BottomCenter),
            StyleRef::None,
        );
        ui.set_focusable(content, false);
        let installed = ui.frame(
            Some(content),
            Layout::rel(0.98, 0.98).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(installed, false);

        // §4.2 Main column.
        let column = ui.group(
            Some(installed),
            Layout::rel(1.0, 1.0),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(column, (5.0 * scale) as i32, 0.0, true);
        let three = |ui: &mut Ui, h: f32| {
            let row = ui.group(Some(column), Layout::rel(1.0, h), true, Anchor::TopLeft);
            let left = ui.group(Some(row), Layout::rel(0.475, 1.0), false, Anchor::TopLeft);
            let gap = ui.frame(Some(row), Layout::rel(0.05, 1.0), StyleRef::None);
            ui.set_focusable(gap, false);
            let right = ui.group(Some(row), Layout::rel(0.475, 1.0), false, Anchor::TopLeft);
            (left, gap, right)
        };

        // §4.3 Top row.
        let (top_left, _, top_right) = three(ui, 0.13);
        ui.set_group(top_left, 0, 0.0, true);
        let label = |ui: &mut Ui, parent: NodeId, key: &str| {
            let l = ui.text(
                Some(parent),
                Layout::rel(1.0, 0.06),
                &key.is_empty()
                    .then(String::new)
                    .unwrap_or_else(|| t.game(key)),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(l, Some("SubHeadingFont"), false, None);
            l
        };
        label(ui, top_left, "enabledcore");
        let core_drop = ui.drop_down(
            Some(top_left),
            Layout::rel(1.0, 0.1),
            &[],
            None,
            StyleRef::Default,
        );
        label(ui, top_left, "");
        // The refresh button ends ≈ 14 px from the column's right edge
        // (§4.3, derived).
        let refresh = ui.button(
            Some(top_right),
            Layout::rel(0.5, 0.5)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::CenterRight)
                .offset((14.0 * scale) as i32, 0),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIReloadButton"),
        );
        ui.set_ignore_layout(refresh, true);
        ui.set_tooltip(refresh, Some(t.game("RefreshModLists")));

        // §4.4 Lists row.
        let (list_left, list_gap, list_right) = three(ui, 0.8);
        let header = label(ui, list_left, "enabledregular");
        let side = ui.rect(header).h;
        let info = ui.image(
            Some(header),
            Layout::abs(side, side).anchor(Anchor::CenterRight),
            StyleRef::Named("GUIButtonInfo"),
        );
        ui.set_tooltip(info, Some(t.game("ModLoadOrderExplanation")));
        let enabled = ui.list_box(Some(list_left), Layout::rel(1.0, 0.93), StyleRef::Default);
        label(ui, list_right, "disabledregular");
        let disabled = ui.list_box(Some(list_right), Layout::rel(1.0, 0.93), StyleRef::Default);
        for (list, stop) in [(enabled, UiSound::Increase), (disabled, UiSound::Decrease)] {
            ui.set_list_select_mode(list, SelectMode::RequireShift);
            // The drop sound depends on where the drag started; the page
            // plays it (§5.5), so the list's own stop sound stays off.
            let _ = stop;
            ui.set_list_drag(
                list,
                DragMode::OutsideBox,
                true,
                Some(UiSound::Select),
                None,
            );
            ui.set_list_select_sound(list, true);
        }
        let swap = |ui: &mut Ui, style: &str| {
            let b = ui.button(
                Some(list_gap),
                Layout::rel(0.95, 0.95)
                    .basis(ScaleBasis::BothWidth)
                    .anchor(Anchor::Center),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            );
            ui.set_visible(b, false);
            // Its own click sound is off (§5.8); the move plays its own.
            ui.set_click_silent(b);
            b
        };
        let swap_right = swap(ui, "GUIButtonToggleRight");
        let swap_left = swap(ui, "GUIButtonToggleLeft");

        // §4.7 Filter row.
        let filter_row = ui.group(
            Some(column),
            Layout::rel(1.0, 0.06),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(filter_row, 0, 0.01, true);
        let auto_order = ui.tick_box(
            Some(filter_row),
            Layout::rel(0.2, 1.0),
            &t.game("workshop.autoorder"),
            StyleRef::Default,
        );
        ui.set_tooltip(auto_order, Some(t.game("workshop.autoorder.tip")));
        ui.set_ticked(auto_order, data.auto_order);
        let square = |ui: &mut Ui, style: &str, tip: Option<String>| {
            let b = ui.button(
                Some(filter_row),
                Layout::rel(1.0, 1.0).basis(ScaleBasis::BothHeight),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            );
            ui.set_tooltip(b, tip);
            b
        };
        let load = square(ui, "OpenButton", Some(t.game("LoadModListPresetHeader")));
        let save = square(ui, "SaveButton", Some(t.game("SaveModListPresetHeader")));
        let pad = ui.frame(Some(filter_row), Layout::rel(0.05, 1.0), StyleRef::None);
        ui.set_focusable(pad, false);
        let holder = ui.frame(Some(filter_row), Layout::rel(0.5, 1.0), StyleRef::None);
        ui.set_focusable(holder, false);
        let (search, placeholder, clear) = search_box(ui, holder, t);
        let filter_button = square(ui, "SetupVisibilityButton", None);
        let pad = ui.frame(Some(filter_row), Layout::rel(0.25, 1.0), StyleRef::None);
        ui.set_focusable(pad, false);

        // §4.7.2 Filter popup (two rows without Steam).
        let filter_popup = ui.frame(
            Some(installed),
            Layout::abs(10, 10),
            StyleRef::Named("InnerFrame"),
        );
        ui.set_visible(filter_popup, false);
        let popup_column = ui.group(
            Some(filter_popup),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let filter_ticks = FILTERS.map(|f| {
            ui.tick_box(
                Some(popup_column),
                Layout::rel(1.0, 0.5),
                &t.game(&format!("ModFilter.{f}")),
                StyleRef::Default,
            )
        });

        let mut menu = Self {
            core_selected: data.applied_core,
            data: ModsData::default(),
            page,
            content,
            core_drop,
            enabled,
            disabled,
            swap_right,
            swap_left,
            entries: HashMap::default(),
            edit_buttons: Vec::new(),
            refresh,
            auto_order,
            load,
            save,
            search,
            placeholder,
            clear,
            filter_button,
            filter_popup,
            filter_ticks,
            filters: [false; 2],
            drag_origin: None,
            menu: None,
            save_dialog: None,
            load_dialog: None,
            dependency_dialog: None,
        };
        menu.populate(ui, t, data, true);
        menu
    }

    /// The part of the page with the installed mods.
    #[must_use]
    pub fn content(&self) -> NodeId {
        self.content
    }

    /// The page node.
    pub fn root(&self) -> NodeId {
        self.page
    }

    /// Rebuilds the lists (§5.1). `after_apply`: show the applied list;
    /// otherwise the pending enabled list survives (minus removed
    /// packages). The core choice always resets to the applied core.
    pub fn populate(&mut self, ui: &mut Ui, t: &dyn MenuTexts, data: ModsData, after_apply: bool) {
        let pending: Vec<PathBuf> = self
            .enabled_order(ui)
            .into_iter()
            .filter_map(|i| self.data.mods.get(i).map(|m| m.key.clone()))
            .collect();
        let first = self.data.mods.is_empty();
        self.data = data;
        let enabled: Vec<usize> = if after_apply || first {
            self.data.applied_regular.clone()
        } else {
            pending
                .iter()
                .filter_map(|k| self.data.mods.iter().position(|m| &m.key == k))
                .filter(|i| !self.data.mods[*i].is_core)
                .collect()
        };
        let disabled: Vec<usize> = {
            let mut rest: Vec<usize> = self
                .data
                .disabled
                .iter()
                .chain(&self.data.applied_regular)
                .copied()
                .filter(|i| !enabled.contains(i))
                .collect();
            rest.dedup();
            rest
        };

        // Core dropdown (§4.6, §5.1 step 3).
        let names: Vec<String> = self
            .data
            .core_order
            .iter()
            .filter_map(|i| self.data.mods.get(*i).map(|m| m.name.clone()))
            .collect();
        let old = self.core_drop;
        let layout = Layout::rel(1.0, 0.1);
        let parent = ui.node_parent(old);
        let selected = self
            .data
            .core_order
            .iter()
            .position(|i| *i == self.data.applied_core);
        let drop = ui.drop_down(parent, layout, &names, selected, StyleRef::Default);
        if let Some(parent) = parent {
            let mut order = ui.children(parent);
            order.retain(|c| *c != drop);
            if let Some(pos) = order.iter().position(|c| *c == old) {
                order[pos] = drop;
            }
            ui.remove(old);
            ui.set_children_order(parent, order);
        }
        for (pos, i) in self.data.core_order.clone().into_iter().enumerate() {
            let m = &self.data.mods[i];
            let tip = (!m.tooltip.is_empty()).then(|| m.tooltip.clone());
            ui.set_drop_down_item_style(drop, pos, tip, Some(m.color));
        }
        self.core_drop = drop;
        self.core_selected = self.data.applied_core;

        // Lists (§5.1 step 6).
        for list in [self.enabled, self.disabled] {
            ui.set_list_selection(list, &[]);
            for item in ui.list_items(list) {
                ui.remove(item);
            }
        }
        self.entries.clear();
        self.edit_buttons.clear();
        for i in enabled {
            self.add_entry(ui, t, self.enabled, i);
        }
        for i in disabled {
            self.add_entry(ui, t, self.disabled, i);
        }
        ui.set_ticked(self.auto_order, self.data.auto_order);
        ui.set_visible(self.swap_left, false);
        ui.set_visible(self.swap_right, false);
        self.apply_visibility(ui);
    }

    /// One mod entry (§4.5).
    fn add_entry(&mut self, ui: &mut Ui, t: &dyn MenuTexts, list: NodeId, index: usize) {
        let Some(m) = self.data.mods.get(index).cloned() else {
            return;
        };
        let content = ui.list_content(list);
        let entry = ui.frame(
            Some(content),
            Layout::rel(1.0, 0.08),
            StyleRef::Named("ListBoxElement"),
        );
        if !m.tooltip.is_empty() {
            ui.set_tooltip(entry, Some(m.tooltip.clone()));
        }
        let row = ui.group(
            Some(entry),
            Layout::rel(0.95, 0.9).anchor(Anchor::Center),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(row, 0, 0.02, true);
        let handle = ui.button(
            Some(row),
            Layout::rel(0.5, 0.5).basis(ScaleBasis::BothHeight),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIDragIndicator"),
        );
        ui.set_focusable(handle, false);
        let clip = ui.frame(Some(row), Layout::rel(0.8, 1.0), StyleRef::None);
        ui.set_focusable(clip, false);
        ui.set_clip_children(clip, true);
        let name = ui.text(
            Some(clip),
            Layout::rel(1.0, 1.0),
            &m.name,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_focusable(name, false);
        ui.set_text_color(name, m.color);
        match m.source {
            ModSource::Local => {
                let b = ui.button(
                    Some(row),
                    Layout::rel(1.0, 1.0).basis(ScaleBasis::Smallest),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("WorkshopMenu.EditButton"),
                );
                ui.set_tooltip(b, Some(t.game("OpenLocalModInExplorer")));
                self.edit_buttons.push((b, index));
            }
            ModSource::Workshop => {
                // Without Steam: the downloaded icon, disabled (§10.2).
                let b = ui.button(
                    Some(row),
                    Layout::rel(1.0, 1.0).basis(ScaleBasis::Smallest),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("WorkshopMenu.DownloadedIcon"),
                );
                ui.set_tooltip(b, Some(t.game("DownloadedWorkshopMod")));
                ui.set_enabled(b, false);
            }
            ModSource::Vanilla | ModSource::Dlc => {}
        }
        self.entries.insert(entry, index);
    }

    /// Packages in the enabled list, UI order (hidden entries included).
    fn enabled_order(&self, ui: &Ui) -> Vec<usize> {
        ui.list_items(self.enabled)
            .iter()
            .filter_map(|e| self.entries.get(e).copied())
            .collect()
    }

    /// The pending core and enabled list (§7.2 step 2).
    pub fn pending(&self, ui: &Ui) -> (usize, Vec<usize>) {
        (self.core_selected, self.enabled_order(ui))
    }

    /// Whether a package is in the pending enabled list.
    pub fn is_enabled(&self, ui: &Ui, package: usize) -> bool {
        self.enabled_order(ui).contains(&package)
    }

    /// Moves a package to the end of the other list; nothing if it is there.
    pub fn set_enabled(&mut self, ui: &mut Ui, package: usize, on: bool) {
        let (from, to) = if on {
            (self.disabled, self.enabled)
        } else {
            (self.enabled, self.disabled)
        };
        let entry =
            { ui.list_items(from).into_iter() }.find(|e| self.entries.get(e) == Some(&package));
        if let Some(entry) = entry {
            ui.move_list_item(entry, to);
        }
    }

    /// Unsaved mod-list changes (§7.1).
    pub fn has_changes(&self, ui: &Ui) -> bool {
        !self.data.mods.is_empty()
            && (self.core_selected != self.data.applied_core
                || self.enabled_order(ui) != self.data.applied_regular)
    }

    /// The packages shown, by index.
    pub fn data(&self) -> &ModsData {
        &self.data
    }

    /// Re-applies search and filters (§5.6).
    fn apply_visibility(&self, ui: &mut Ui) {
        let text = ui.text_box_text(self.search);
        for (entry, index) in &self.entries {
            let Some(m) = self.data.mods.get(*index) else {
                continue;
            };
            let files = match self.filters {
                [true, true] => m.only_subs_or_assemblies,
                [true, false] => m.only_subs,
                [false, true] => m.only_item_assemblies,
                [false, false] => true,
            };
            // Expansions have a tab of their own (`settings-menu.md` §10).
            let visible = files
                && m.source != ModSource::Dlc
                && abyssal_content::mod_list::name_matches(&m.name, &text);
            ui.set_visible(*entry, visible);
        }
    }

    /// Moves the selection of `from` to the end of the other list, in
    /// selection order (§5.4).
    fn swap(&mut self, ui: &mut Ui, from: NodeId) {
        let to = if from == self.enabled {
            self.disabled
        } else {
            self.enabled
        };
        let moved = ui.list_selection(from);
        if moved.is_empty() {
            return;
        }
        for item in &moved {
            ui.move_list_item(*item, to);
        }
        ui.set_list_selection(to, &moved);
        self.selected_in(ui, to);
    }

    /// A selection was made in `list` (§5.3): deselect the other list and
    /// point the swap button at it.
    fn selected_in(&self, ui: &mut Ui, list: NodeId) {
        let other = if list == self.enabled {
            self.disabled
        } else {
            self.enabled
        };
        if !ui.list_selection(list).is_empty() {
            ui.set_list_selection(other, &[]);
        }
        ui.set_visible(self.swap_right, list == self.enabled);
        ui.set_visible(self.swap_left, list == self.disabled);
    }

    /// The list the selection lives in, if any.
    fn selection_list(&self, ui: &Ui) -> Option<NodeId> {
        [self.enabled, self.disabled]
            .into_iter()
            .find(|l| !ui.list_selection(*l).is_empty())
    }

    /// Handles this update's events.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        t: &dyn MenuTexts,
    ) -> Vec<ModsAction> {
        let mut actions = Vec::new();
        if self.update_dialogs(ui, events, t, &mut actions) {
            return actions;
        }
        let over_lists = ui.mouse_is_on(self.enabled) || ui.mouse_is_on(self.disabled);
        let mods = ui.modifiers();
        for event in events {
            match *event {
                UiEvent::Chosen(id, index) if id == self.core_drop => {
                    if let Some(i) = self.data.core_order.get(index) {
                        self.core_selected = *i;
                    }
                }
                UiEvent::SelectionChanged(list) | UiEvent::Chosen(list, _)
                    if list == self.enabled || list == self.disabled =>
                {
                    self.selected_in(ui, list);
                }
                UiEvent::Clicked(id) if id == self.swap_right || id == self.swap_left => {
                    let from = if id == self.swap_right {
                        self.enabled
                    } else {
                        self.disabled
                    };
                    ui.push_sound(if from == self.enabled {
                        UiSound::Decrease
                    } else {
                        UiSound::Increase
                    });
                    self.swap(ui, from);
                }
                UiEvent::MouseClicked { double, .. } => {
                    if double && over_lists && !mods.ctrl && !mods.shift {
                        if let Some(from) = self.selection_list(ui) {
                            self.swap(ui, from);
                        }
                    } else if !over_lists && !ui.context_menu_open() {
                        ui.set_list_selection(self.enabled, &[]);
                        ui.set_list_selection(self.disabled, &[]);
                    }
                    let on_filter =
                        ui.mouse_is_on(self.filter_button) || ui.mouse_is_on(self.filter_popup);
                    if !on_filter {
                        ui.set_selected(self.filter_button, false);
                    }
                }
                UiEvent::SecondaryClicked(Some(on)) => self.open_menu(ui, t, on),
                UiEvent::MenuChosen(menu, index) => {
                    if let Some((id, acts)) = self.menu.take() {
                        if id != menu {
                            self.menu = Some((id, acts));
                            continue;
                        }
                        match acts.get(index) {
                            Some(MenuAct::Swap) => {
                                if let Some(from) = self.selection_list(ui) {
                                    self.swap(ui, from);
                                }
                            }
                            Some(MenuAct::DependencyInfo(i)) => {
                                actions.push(ModsAction::DependencyInfo(*i));
                            }
                            Some(MenuAct::Nothing) | None => {}
                        }
                    }
                }
                UiEvent::Clicked(id) if id == self.refresh => actions.push(ModsAction::Refresh),
                UiEvent::Clicked(id) => {
                    if let Some((_, i)) = self.edit_buttons.iter().find(|(b, _)| *b == id)
                        && let Some(m) = self.data.mods.get(*i)
                    {
                        actions.push(ModsAction::OpenFolder(m.dir.clone()));
                    } else if id == self.save {
                        self.open_save_dialog(ui, t);
                    } else if id == self.load {
                        actions.push(ModsAction::ListPresets);
                    } else if id == self.clear {
                        ui.set_text_box_text(self.search, "");
                        ui.flash(self.search, Some(Color::WHITE));
                        self.apply_visibility(ui);
                    } else if id == self.filter_button {
                        // No click handler: a click toggles its state.
                        let on = !ui.is_selected(self.filter_button);
                        ui.set_selected(self.filter_button, on);
                    }
                }
                UiEvent::Toggled(id, value) if id == self.auto_order => {
                    actions.push(ModsAction::AutoOrder(value));
                }
                UiEvent::Toggled(id, value) => {
                    if let Some(f) = self.filter_ticks.iter().position(|x| *x == id) {
                        self.filters[f] = value;
                        self.apply_visibility(ui);
                    }
                }
                UiEvent::TextChanged(id) if id == self.search => self.apply_visibility(ui),
                UiEvent::Submitted(id) if id == self.search => ui.release_focus(),
                UiEvent::Reordered(list) => {
                    if self.drag_origin.is_some_and(|o| o != list) {
                        ui.push_sound(if list == self.enabled {
                            UiSound::Increase
                        } else {
                            UiSound::Decrease
                        });
                    }
                    self.drag_origin = None;
                }
                _ => {}
            }
        }

        // §5.5: a drag over the other list moves there.
        for (a, b) in [(self.enabled, self.disabled), (self.disabled, self.enabled)] {
            if ui.list_dragged(a).is_some() {
                if self.drag_origin.is_none() {
                    self.drag_origin = Some(a);
                }
                if ui.rect(b).contains(ui.mouse_pos()) {
                    ui.hand_over_list_drag(a, b);
                    self.selected_in(ui, b);
                    break;
                }
            }
        }

        // The placeholder shows only on an unfocused, empty box (§4.7.1).
        let show =
            ui.keyboard_focus() != Some(self.search) && ui.text_box_text(self.search).is_empty();
        if ui.is_visible(self.placeholder) != show {
            ui.set_visible(self.placeholder, show);
        }
        self.place_filter_popup(ui);
        actions
    }

    /// Sizes the filter popup and puts it above the filter button
    /// (§4.7.2).
    fn place_filter_popup(&self, ui: &mut Ui) {
        let open = ui.is_selected(self.filter_button);
        ui.set_visible(self.filter_popup, open);
        if !open {
            return;
        }
        let tick_h = ui.rect(self.filter_ticks[0]).h.max(1);
        let widest = self
            .filter_ticks
            .iter()
            .map(|t| ui.text_width(*t))
            .fold(0.0_f32, f32::max);
        let w = widest as i32 + 4 * tick_h;
        let h = tick_h * self.filter_ticks.len() as i32 + tick_h / 2;
        let button = ui.rect(self.filter_button);
        let parent = ui.rect(ui.node_parent(self.filter_popup).unwrap_or(self.page));
        ui.set_abs_size(self.filter_popup, [w, h]);
        ui.set_offset(
            self.filter_popup,
            [
                button.x + button.w / 2 - w / 2 - parent.x,
                button.y - h - parent.y,
            ],
        );
    }

    /// The context menu of a mod entry (§6, no Steam, §12 decisions).
    fn open_menu(&mut self, ui: &mut Ui, t: &dyn MenuTexts, on: NodeId) {
        let Some(&index) = self.entries.get(&on) else {
            return;
        };
        let list = if ui.list_items(self.enabled).contains(&on) {
            self.enabled
        } else {
            self.disabled
        };
        if ui.list_dragged(list).is_some() {
            return;
        }
        let mut selection = ui.list_selection(list);
        if !selection.contains(&on) {
            let mods = ui.modifiers();
            if mods.ctrl || mods.shift {
                selection.push(on);
            } else {
                selection = vec![on];
            }
            ui.set_list_selection(list, &selection);
            self.selected_in(ui, list);
        }
        let selected: Vec<usize> = selection
            .iter()
            .filter_map(|e| self.entries.get(e).copied())
            .collect();
        let Some(m) = self.data.mods.get(index).cloned() else {
            return;
        };
        let many = selected.len() > 1;
        let key = match (list == self.enabled, many) {
            (true, false) => "DisableWorkshopMod",
            (true, true) => "DisableSelectedWorkshopMods",
            (false, false) => "EnableWorkshopMod",
            (false, true) => "EnableSelectedWorkshopMods",
        };
        let read_only = t.own("mods-folder-readonly", &[]);
        let disabled = |label: String| MenuOption {
            enabled: false,
            tooltip: Some(read_only.clone()),
            ..MenuOption::new(label)
        };
        let mut options = vec![MenuOption::new(t.game(key))];
        let mut acts = vec![MenuAct::Swap];
        let all_local = selected.iter().all(|i| {
            self.data
                .mods
                .get(*i)
                .is_some_and(|m| m.source == ModSource::Local)
        });
        match m.source {
            ModSource::Workshop if !many => {
                // Offered without Steam but does nothing (§10.2).
                options.push(MenuOption::new(t.game("ViewWorkshopModDetails")));
                acts.push(MenuAct::Nothing);
                options.push(disabled(t.game("CopyWorkshopToLocal")));
                acts.push(MenuAct::Nothing);
            }
            ModSource::Local => {
                if !many {
                    options.push(disabled(t.game("RenamePackage")));
                    acts.push(MenuAct::Nothing);
                }
                if all_local && many {
                    options.push(disabled(t.game("MergeSelectedMods")));
                    acts.push(MenuAct::Nothing);
                }
                if all_local {
                    options.push(disabled(t.game("Delete")));
                    acts.push(MenuAct::Nothing);
                }
            }
            _ => {}
        }
        if m.has_dependencies {
            options.push(MenuOption::new(t.game("workshop.viewdependencyinfo")));
            acts.push(MenuAct::DependencyInfo(index));
        }
        let id = ui.open_context_menu(&m.name, options);
        self.menu = Some((id, acts));
    }

    // ---- dialogs ------------------------------------------------------

    /// Handles the open dialog's events; true while a dialog is open.
    fn update_dialogs(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        t: &dyn MenuTexts,
        actions: &mut Vec<ModsAction>,
    ) -> bool {
        if let Some((mb, text_box)) = self.save_dialog.take() {
            match mb.clicked(events) {
                Some(0) => {
                    let name = ui.text_box_text(text_box);
                    if name.is_empty() {
                        let red = ui.resources().styles.color("Red");
                        ui.flash(text_box, red);
                        self.save_dialog = Some((mb, text_box));
                    } else {
                        let (core, regular) = self.pending(ui);
                        actions.push(ModsAction::SavePreset {
                            name,
                            core,
                            regular,
                        });
                        mb.close(ui);
                    }
                }
                Some(_) => mb.close(ui),
                None => self.save_dialog = Some((mb, text_box)),
            }
            return true;
        }
        if let Some(dialog) = self.load_dialog.take() {
            for event in events {
                if let UiEvent::Clicked(id) = *event
                    && let Some(pos) = dialog.rows.iter().position(|(_, d, _)| *d == Some(id))
                {
                    let mut dialog = dialog;
                    let (row, _, preset) = dialog.rows.remove(pos);
                    ui.remove(row);
                    actions.push(ModsAction::DeletePreset(preset.path));
                    self.load_dialog = Some(dialog);
                    return true;
                }
            }
            match dialog.mb.clicked(events) {
                Some(0) => {
                    let chosen = ui
                        .list_selection(dialog.list)
                        .first()
                        .and_then(|s| dialog.rows.iter().find(|(r, _, _)| r == s))
                        .map(|(_, _, p)| p.clone());
                    if let Some(preset) = chosen {
                        self.load_preset(ui, t, &preset);
                    }
                    dialog.mb.close(ui);
                }
                Some(_) => dialog.mb.close(ui),
                None => self.load_dialog = Some(dialog),
            }
            return true;
        }
        if let Some(dialog) = self.dependency_dialog.take() {
            for event in events {
                if let UiEvent::Clicked(id) = *event
                    && let Some((button, row, target)) =
                        dialog.buttons.iter().find(|(b, _, _)| *b == id).copied()
                {
                    ui.set_enabled(button, false);
                    let green = ui.resources().styles.color("Green");
                    ui.flash(row, green);
                    if let Some(entry) = self
                        .entries
                        .iter()
                        .find(|(e, i)| **i == target && ui.list_items(self.disabled).contains(e))
                        .map(|(e, _)| *e)
                    {
                        ui.move_list_item(entry, self.enabled);
                        ui.flash(entry, green);
                    }
                }
            }
            if dialog.mb.clicked(events).is_some() {
                dialog.mb.close(ui);
            } else {
                self.dependency_dialog = Some(dialog);
            }
            return true;
        }
        false
    }

    /// The save dialog (§8.2).
    fn open_save_dialog(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        let (mb, content) = MessageBox::build_custom(
            ui,
            &t.game("SaveModListPresetHeader"),
            &[t.game("Save"), t.game("Cancel")],
            [0.4, 0.2],
            [0, 0],
        );
        let text_box = ui.text_box(
            Some(content),
            Layout::rel(1.0, 0.3),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.focus_text_box(text_box);
        self.save_dialog = Some((mb, text_box));
    }

    /// The load dialog (§8.3) with the presets the client found.
    pub fn open_load_dialog(&mut self, ui: &mut Ui, t: &dyn MenuTexts, presets: Vec<PresetInfo>) {
        let (mb, content) = MessageBox::build_custom(
            ui,
            &t.game("LoadModListPresetHeader"),
            &[t.game("Load"), t.game("Cancel")],
            [0.4, 0.6],
            [0, 0],
        );
        let list = ui.list_box(Some(content), Layout::rel(1.0, 0.7), StyleRef::Default);
        let items = ui.list_content(list);
        let mut rows = Vec::new();
        for preset in presets {
            let row = ui.frame(
                Some(items),
                Layout::rel(1.0, 0.09),
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_rich_tooltip(row, Some(preset.tooltip.clone()));
            let name = ui.text(
                Some(row),
                Layout::rel(1.0, 1.0),
                &preset.name,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_focusable(name, false);
            let delete = (!preset.read_only).then(|| {
                ui.button(
                    Some(row),
                    Layout::rel(0.2, 1.0).anchor(Anchor::CenterRight),
                    &t.game("Delete"),
                    Alignment::CENTER,
                    StyleRef::Named("GUIButtonSmall"),
                )
            });
            rows.push((row, delete, preset));
        }
        self.load_dialog = Some(LoadDialog { mb, list, rows });
    }

    /// Redistributes the entries by a preset (§8.3 `Load`).
    fn load_preset(&mut self, ui: &mut Ui, _t: &dyn MenuTexts, preset: &PresetInfo) {
        let entry_of = |me: &Self, ui: &Ui, i: usize| {
            ui.list_items(me.enabled)
                .into_iter()
                .chain(ui.list_items(me.disabled))
                .find(|e| me.entries.get(e) == Some(&i))
        };
        let others: Vec<NodeId> = ui
            .list_items(self.enabled)
            .into_iter()
            .chain(ui.list_items(self.disabled))
            .filter(|e| {
                self.entries
                    .get(e)
                    .is_some_and(|i| !preset.regular.contains(i))
            })
            .collect();
        for i in &preset.regular {
            if let Some(e) = entry_of(self, ui, *i) {
                ui.move_list_item(e, self.enabled);
            }
        }
        for e in others {
            ui.move_list_item(e, self.disabled);
        }
        ui.set_list_selection(self.enabled, &[]);
        ui.set_list_selection(self.disabled, &[]);
        if let Some(core) = preset.core
            && let Some(pos) = self.data.core_order.iter().position(|c| *c == core)
        {
            ui.select_drop_down(self.core_drop, pos);
            self.core_selected = core;
        }
    }

    /// The dependency info box (§9.5).
    pub fn open_dependency_info(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        index: usize,
        rows: Vec<DependencyRow>,
    ) {
        let name = self
            .data
            .mods
            .get(index)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        let scale = ui.scale().scale;
        let min = (650.0 * scale) as i32;
        let (mb, content) = MessageBox::build_custom(
            ui,
            &t.game("workshop.dependencyinfo.header"),
            &[t.game("ok")],
            [0.35, 0.0],
            [min, min],
        );
        let text = ui.text(
            Some(content),
            Layout::rel(1.0, 0.15),
            &t.game("workshop.dependencyinfo.text")
                .replace("[name]", &name),
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(text, None, true, None);
        let list = ui.list_box(
            Some(content),
            Layout::rel(1.0, 0.75).anchor(Anchor::BottomCenter),
            StyleRef::Default,
        );
        ui.set_list_select_mode(list, SelectMode::None);
        let items = ui.list_content(list);
        let color = |ui: &Ui, n: &str| ui.resources().styles.color(n).unwrap_or(Color::WHITE);
        let mut rows = rows;
        rows.sort_by_key(|r| !r.required);
        let disabled_now: Vec<usize> = ui
            .list_items(self.disabled)
            .iter()
            .filter_map(|e| self.entries.get(e).copied())
            .collect();
        let mut buttons = Vec::new();
        for r in rows {
            let row = ui.frame(
                Some(items),
                Layout::rel(1.0, 0.1),
                StyleRef::Named("ListBoxElement"),
            );
            let group = ui.group(Some(row), Layout::rel(1.0, 1.0), true, Anchor::CenterLeft);
            let cell = |ui: &mut Ui, w: f32, text: &str, c: Option<Color>| {
                let id = ui.text(
                    Some(group),
                    Layout::rel(w, 1.0),
                    text,
                    Alignment::CENTER_LEFT,
                    StyleRef::Default,
                );
                ui.set_focusable(id, false);
                if let Some(c) = c {
                    ui.set_text_color(id, c);
                }
                id
            };
            cell(ui, 0.5, &r.name, None);
            let (req, req_color) = if r.required {
                ("workshop.required", color(ui, "Orange"))
            } else {
                ("workshop.optional", color(ui, "Blue"))
            };
            cell(ui, 0.15, &t.game(req), Some(req_color));
            let order = cell(
                ui,
                0.15,
                &match r.above {
                    Some(true) => t.game("workshop.orderabove"),
                    Some(false) => t.game("workshop.orderbelow"),
                    None => String::new(),
                },
                None,
            );
            if let Some(above) = r.above {
                let key = if above {
                    "workshop.orderabove.tip"
                } else {
                    "workshop.orderbelow.tip"
                };
                ui.set_focusable(order, true);
                ui.set_tooltip(order, Some(t.game(key).replace("[PackageName]", &r.name)));
            }
            let label = if r.target.is_some() {
                t.game("workshopitemenabled")
            } else {
                t.game("unknown")
            };
            let button = ui.button(
                Some(group),
                Layout::rel(0.2, 0.9),
                &label,
                Alignment::CENTER,
                StyleRef::Default,
            );
            let can = r.target.is_some_and(|i| disabled_now.contains(&i));
            ui.set_enabled(button, can);
            if let Some(target) = r.target {
                buttons.push((button, row, target));
            }
        }
        self.dependency_dialog = Some(DependencyDialog { mb, buttons });
    }
}

/// The search box with clear button and placeholder (§4.7.1).
fn search_box(ui: &mut Ui, holder: NodeId, t: &dyn MenuTexts) -> (NodeId, NodeId, NodeId) {
    let search = ui.text_box(
        Some(holder),
        Layout::rel(1.0, 1.0).anchor(Anchor::TopLeft),
        "",
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    let (frame, icon) = ui.text_box_parts(search).unwrap_or((search, None));
    let clear = ui.button(
        Some(frame),
        Layout::rel(0.6, 0.6)
            .anchor(Anchor::CenterRight)
            .offset(5, 0)
            .basis(ScaleBasis::BothHeight),
        "",
        Alignment::CENTER,
        StyleRef::Named("GUICancelButton"),
    );
    if let Some(icon) = icon {
        // The pen icon moves left of the clear button.
        let w = ui.rect(clear).w;
        ui.set_offset(icon, [5 + (1.2 * w as f32) as i32, 0]);
    }
    let placeholder = ui.text(
        Some(frame),
        Layout::rel(1.0, 1.0).anchor(Anchor::TopLeft),
        &format!("{}{}", t.game("Search"), t.game("ellipsis")),
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_focusable(placeholder, false);
    // DarkGray × 0.6, alpha included.
    ui.set_text_color(placeholder, Color::rgba(169, 169, 169, 255).scale(0.6));
    (search, placeholder, clear)
}
