// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The settings menu's Extra Content tab: the expansions of the game, with their covers.
//!
//! Rules: `docs/specs/settings-menu.md` §10. The client says which there are and how they stand;
//! whether one is enabled is part of the mod list, so the button asks for it with an action.

use std::path::Path;
use std::sync::Arc;

use crate::color::Color;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::style::SpriteDef;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

/// How fast a cover turns: from one side to the other in a fifth of a second.
const TURN: f32 = 10.0;
/// The back of a cover, behind the description.
const BACK: Color = Color::rgba(38, 38, 38, 255);

/// How an expansion stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlcState {
    /// It is here: its package in the mod list.
    Here(usize),
    /// The player has it, but it is not installed.
    Missing,
    /// The player does not have it, as Steam says; its package if it is on the disk.
    NotOwned(Option<usize>),
}

impl DlcState {
    /// Its package in the mod list.
    fn package(self) -> Option<usize> {
        match self {
            Self::Here(package) => Some(package),
            Self::Missing => None,
            Self::NotOwned(package) => package,
        }
    }
}

/// A picture: its file and size.
pub type Cover = (Arc<Path>, [i32; 2]);

/// An expansion as the tab shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DlcInfo {
    /// Its number at Steam.
    pub app: u32,
    /// Its name.
    pub name: String,
    /// What it is.
    pub description: String,
    /// The cover, and the same without colours.
    pub covers: [Option<Cover>; 2],
    /// How it stands.
    pub state: DlcState,
}

/// What the player wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlcAction {
    /// Look again what there is.
    Refresh,
    /// Switch the expansion with this package on or off.
    Switch(usize, bool),
    /// See this app in Steam's store.
    Store(u32),
    /// Have Steam install this app.
    Install(u32),
}

#[derive(Debug)]
struct Entry {
    cover: NodeId,
    words: NodeId,
    /// 1: the cover; −1: its back.
    side: f32,
    bright: bool,
    button: NodeId,
    store: Option<NodeId>,
}

/// The tab.
#[derive(Debug)]
pub struct DlcPage {
    page: NodeId,
    refresh: NodeId,
    /// What is shown: the expansions and which are enabled.
    shown: Vec<(DlcInfo, bool)>,
    entries: Vec<Entry>,
}

fn sprite(cover: &Cover) -> SpriteDef {
    SpriteDef {
        texture: Some(Arc::clone(&cover.0)),
        source: Some([0, 0, cover.1[0], cover.1[1]]),
        size: [1.0; 2],
        overrides: Vec::new(),
    }
}

impl DlcPage {
    /// Fills the page. `enabled`: whether a package is enabled in the pending mod list.
    pub fn build(
        ui: &mut Ui,
        page: NodeId,
        t: &dyn MenuTexts,
        dlcs: Vec<DlcInfo>,
        enabled: &dyn Fn(usize) -> bool,
    ) -> Self {
        for child in ui.children(page) {
            ui.remove(child);
        }
        let refresh = ui.button(
            Some(page),
            Layout::rel(0.066, 0.066)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::TopRight),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIReloadButton"),
        );
        ui.set_tooltip(refresh, Some(t.game("RefreshModLists")));
        let mut it = Self {
            page,
            refresh,
            shown: { dlcs.into_iter() }
                .map(|d| {
                    let on = d.state.package().is_some_and(enabled);
                    (d, on)
                })
                .collect(),
            entries: Vec::new(),
        };
        let layout = ui.group(Some(page), Layout::rel(1.0, 1.0), false, Anchor::Center);
        if it.shown.is_empty() {
            Self::nothing(ui, layout, t);
            return it;
        }
        let only = it.shown.len() == 1;
        let (width, from) = if only {
            (0.5, Anchor::Center)
        } else {
            (1.0, Anchor::TopLeft)
        };
        let row = ui.group(Some(layout), Layout::rel(width, 0.8), true, from);
        ui.set_group(row, 0, 0.0, true);
        it.entries = { it.shown.iter() }
            .map(|(dlc, on)| Self::entry(ui, row, t, dlc, *on))
            .collect();
        it
    }

    /// Without Steam and without an expansion on the disk.
    fn nothing(ui: &mut Ui, layout: NodeId, t: &dyn MenuTexts) {
        let main = ui.group(Some(layout), Layout::rel(0.5, 0.8), false, Anchor::Center);
        let error = ui.group(Some(main), Layout::rel(1.0, 0.4), false, Anchor::TopLeft);
        let line = |ui: &mut Ui, key: &str| {
            ui.text(
                Some(error),
                Layout::rel(1.0, 0.4),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            )
        };
        let heading = line(ui, "dlcnodlcs");
        ui.set_text_options(heading, Some("SubHeadingFont"), false, None);
        let red = ui.resources().styles.color("Red").unwrap_or(Color::WHITE);
        ui.set_text_color(heading, red);
        let body = line(ui, "dlcnodlcsdescription");
        ui.set_text_options(body, None, true, None);
    }

    fn entry(ui: &mut Ui, row: NodeId, t: &dyn MenuTexts, dlc: &DlcInfo, on: bool) -> Entry {
        let frame = ui.frame(Some(row), Layout::rel(0.45, 1.0), StyleRef::None);
        ui.set_focusable(frame, false);
        let at = Layout::rel(0.9, 0.9).anchor(Anchor::Center);
        let art = ui.group(Some(frame), at, false, Anchor::TopCenter);
        let holder = ui.frame(Some(art), Layout::rel(1.0, 0.9), StyleRef::None);
        ui.set_focusable(holder, false);
        let not_owned = matches!(dlc.state, DlcState::NotOwned(_));
        let bright = on && !not_owned;
        let cover = &dlc.covers[usize::from(!bright)];
        let at = Layout::rel(0.85, 1.0).anchor(Anchor::Center);
        let empty = SpriteDef {
            texture: None,
            source: None,
            size: [1.0; 2],
            overrides: Vec::new(),
        };
        let picture = ui.image_sprite(Some(holder), at, empty, ScaleMode::SmallestExtent);
        ui.set_image_sprite(picture, cover.as_ref().map(sprite));
        let words = ui.text(
            Some(picture),
            Layout::rel(0.9, 0.9).anchor(Anchor::Center),
            &dlc.description,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(words, None, true, None);
        ui.set_focusable(words, false);
        ui.set_visible(words, false);

        let below = ui.group(
            Some(art),
            Layout::rel(0.85, 0.1),
            true,
            Anchor::BottomCenter,
        );
        let named = |key: &str| t.game(key);
        let (text, color) = match dlc.state {
            // Whoever does not have it can still switch it off.
            _ if on => (named("dlcdisable"), Some("Red")),
            DlcState::Here(_) => (named("dlcenable"), Some("Green")),
            DlcState::Missing | DlcState::NotOwned(_) => (named("dlcinstall"), None),
        };
        let at = Layout::rel(1.0, 0.6);
        let button = ui.button(Some(below), at, &text, Alignment::CENTER, StyleRef::Default);
        if let Some(color) = color.and_then(|c| ui.resources().styles.color(c)) {
            ui.set_normal_button_color(button, color);
        }
        let store = not_owned.then(|| {
            // Nothing can be installed or switched on that the player does not have.
            ui.set_enabled(button, on);
            ui.set_tooltip(button, Some(named("dlcnotowned")));
            let at = Layout::rel(0.25, 0.15).anchor(Anchor::BottomRight);
            let store = ui.button(
                Some(picture),
                at,
                "",
                Alignment::CENTER,
                StyleRef::Named("StoreAddToCrateButton"),
            );
            ui.set_rel_offset(store, [0.05, 0.05]);
            let tip = named("dlcbuylinktooltip").replace("[dlcname]", &dlc.name);
            ui.set_tooltip(store, Some(tip));
            store
        });
        if dlc.state == DlcState::Missing {
            ui.set_tooltip(button, Some(named("dlcnotinstalled")));
        }
        Entry {
            cover: picture,
            words,
            side: 1.0,
            bright,
            button,
            store,
        }
    }

    /// Whether the page shows this already.
    #[must_use]
    pub fn shows(&self, dlcs: &[DlcInfo], enabled: &dyn Fn(usize) -> bool) -> bool {
        self.shown.len() == dlcs.len() && { self.shown.iter().zip(dlcs) }.all(|((old, on), new)| {
            let now = new.state.package().is_some_and(enabled);
            old == new && *on == now
        })
    }

    /// The page's frame.
    #[must_use]
    pub fn page(&self) -> NodeId {
        self.page
    }

    /// The buttons of the expansions (tests).
    #[must_use]
    pub fn buttons(&self) -> Vec<NodeId> {
        self.entries.iter().map(|e| e.button).collect()
    }

    /// The covers of the expansions (tests).
    #[must_use]
    pub fn covers(&self) -> Vec<NodeId> {
        self.entries.iter().map(|e| e.cover).collect()
    }

    /// One frame: what the player wants, and the covers turn.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent], dt: f32) -> Vec<DlcAction> {
        let mut out = Vec::new();
        for event in events {
            let UiEvent::Clicked(id) = *event else {
                continue;
            };
            if id == self.refresh {
                out.push(DlcAction::Refresh);
            }
            for ((dlc, on), entry) in self.shown.iter().zip(&self.entries) {
                if entry.store == Some(id) {
                    out.push(DlcAction::Store(dlc.app));
                } else if entry.button == id {
                    out.extend(match (dlc.state, dlc.state.package()) {
                        (DlcState::Here(package), _) => Some(DlcAction::Switch(package, !on)),
                        (DlcState::Missing, _) => Some(DlcAction::Install(dlc.app)),
                        (DlcState::NotOwned(_), Some(package)) if *on => {
                            Some(DlcAction::Switch(package, false))
                        }
                        (DlcState::NotOwned(_), _) => None,
                    });
                }
            }
        }
        let mouse = ui.mouse_on();
        for entry in &mut self.entries {
            let open = mouse.is_some_and(|m| m == entry.cover || Some(m) == entry.store);
            let to = if open { -1.0 } else { 1.0 };
            if entry.side == to {
                continue;
            }
            let step = TURN * dt;
            entry.side = if open {
                (entry.side - step).max(-1.0)
            } else {
                (entry.side + step).min(1.0)
            };
            ui.set_image_turn(entry.cover, entry.side);
            let back = entry.side < 0.0;
            ui.set_color(entry.cover, if back { BACK } else { Color::WHITE });
            ui.set_visible(entry.words, entry.side <= -1.0);
        }
        out
    }

    /// Whether a cover is shown in its colours (tests).
    #[must_use]
    pub fn is_bright(&self, entry: usize) -> bool {
        self.entries.get(entry).is_some_and(|e| e.bright)
    }
}
