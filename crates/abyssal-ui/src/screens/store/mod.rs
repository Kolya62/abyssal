// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The store screen of the campaign interface: the store panel (name,
//! balance, reputation effect, Buy / Sell / Sell-from-sub tabs, category
//! buttons, sorting, filter, item rows with deal groups) and the crate
//! panel (bank balance, crate rows with number inputs, totals, confirm and
//! clear buttons), the delivery and sell confirmation boxes and the UI
//! sounds. The client builds a [`StoreModel`] from the campaign and applies
//! the returned [`StoreAction`]s.
//!
//! Rules: `docs/specs/store.md` §9, §10.

mod model;
#[cfg(test)]
mod tests;

pub use model::{CrateRow, StoreAction, StoreModel, StoreRow, StoreTab, TabModel};

use abyssal_core::collections::HashMap;

use crate::UiDrawList;
use crate::color::Color;
use crate::hud::character::paint::icon_fit;
use crate::hud::inventory::Icon;
use crate::input::{InputEvent, Key};
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

// Matches original behaviour: store.md §9.3–§9.4.
const ROW_HEIGHT: f32 = 80.0;
const MAX_WIDTH_NARROW: f32 = 650.0;
const MAX_WIDTH_WIDE: f32 = 560.0;
const WIDE_ASPECT: f32 = 1.4;
/// `MapEntityCategory` names in enum order (`fabricators.md` §8.2).
const CATEGORY_NAMES: [&str; 15] = [
    "Structure",
    "Decorative",
    "Machine",
    "Medical",
    "Weapon",
    "Diving",
    "Equipment",
    "Fuel",
    "Electrical",
    "Material",
    "Alien",
    "Wrecked",
    "ItemAssembly",
    "Legacy",
    "Misc",
];

/// Sorting of a store list (§9.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortMode {
    /// `sortingmethod.AlphabeticalAsc`.
    #[default]
    Alphabetical,
    /// `sortingmethod.PriceAsc`.
    PriceAsc,
    /// `sortingmethod.PriceDesc`.
    PriceDesc,
}

impl SortMode {
    const ALL: [SortMode; 3] = [
        SortMode::Alphabetical,
        SortMode::PriceAsc,
        SortMode::PriceDesc,
    ];

    fn key(self) -> &'static str {
        match self {
            SortMode::Alphabetical => "sortingmethod.AlphabeticalAsc",
            SortMode::PriceAsc => "sortingmethod.PriceAsc",
            SortMode::PriceDesc => "sortingmethod.PriceDesc",
        }
    }
}

/// An open confirmation box.
#[derive(Debug, Clone)]
enum Prompt {
    /// The delivery choice of a purchase (§5.2 step 3).
    Delivery(MessageBox),
    /// The sell warning (§6.4).
    SellWarning(MessageBox, StoreTab),
    /// An information box with one OK button (purchase to the sub).
    Info(MessageBox),
}

/// What a row's controls refer to.
#[derive(Debug, Clone, PartialEq)]
enum Control {
    Add(StoreTab, String),
    Remove(StoreTab, String),
    Minus(StoreTab, String),
    Plus(StoreTab, String),
    Input(StoreTab, String, i32, i32),
}

/// A built row: its frame and the data visibility needs.
#[derive(Debug, Clone)]
struct BuiltRow {
    tab: StoreTab,
    frame: NodeId,
    name: String,
    categories: u32,
    quantity: i32,
}

/// The built nodes.
#[derive(Debug, Clone, Default)]
struct Built {
    root: Option<NodeId>,
    tabs: Vec<(StoreTab, NodeId)>,
    categories: Vec<(Option<u32>, NodeId)>,
    sort: Option<NodeId>,
    filter: Option<NodeId>,
    filter_clear: Option<NodeId>,
    lists: [Option<NodeId>; 3],
    crate_lists: [Option<NodeId>; 3],
    confirm: Option<NodeId>,
    clear_all: Option<NodeId>,
    rows: Vec<BuiltRow>,
    controls: HashMap<NodeId, Control>,
    icons: HashMap<NodeId, (Icon, Color)>,
    /// Named parts for layout tests.
    parts: Vec<(&'static str, NodeId)>,
    /// Names to cut with an ellipsis once the rows are laid out.
    truncate: Vec<(NodeId, String)>,
    /// Row parts for layout tests: (row frame, name, price, old price,
    /// deal icon, button).
    row_parts: Vec<RowParts>,
}

/// The parts of one built row (layout tests).
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
struct RowParts {
    frame: NodeId,
    name: NodeId,
    /// The name column's texts (name, quantity, owned label).
    texts: [Option<NodeId>; 3],
    price: NodeId,
    old_price: Option<NodeId>,
    deal_icon: Option<NodeId>,
    button: NodeId,
}

/// Output of one update.
#[derive(Debug, Clone, Default)]
pub struct StoreOutput {
    /// What the client must do.
    pub actions: Vec<StoreAction>,
    /// UI sounds to play.
    pub sounds: Vec<UiSound>,
}

/// The store screen.
pub struct StoreScreen {
    ui: Ui,
    open: bool,
    built: Built,
    tab: StoreTab,
    category: Option<u32>,
    search: String,
    sort: [SortMode; 3],
    screen: (u32, u32),
    resized: bool,
    revision: Option<u64>,
    prompt: Option<Prompt>,
    escape: bool,
    /// An in-game notice box (the cargo notification, §5.6 step 4).
    notice: Option<MessageBox>,
}

impl std::fmt::Debug for StoreScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreScreen")
            .field("open", &self.open)
            .field("tab", &self.tab)
            .finish_non_exhaustive()
    }
}

fn rel(w: f32, h: f32) -> Layout {
    Layout::rel(w, h)
}

/// `currencyformat` with the amount grouped by thousands.
pub fn currency(t: &dyn MenuTexts, amount: i32) -> String {
    let n = crate::screens::new_game::group_thousands(i64::from(amount));
    match t.game_opt("currencyformat") {
        Some(f) => f.replace("[credits]", &n),
        None => n,
    }
}

impl StoreScreen {
    /// A closed screen with its own GUI tree.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(res, screen)?,
            open: false,
            built: Built::default(),
            tab: StoreTab::Buy,
            category: None,
            search: String::new(),
            sort: [SortMode::Alphabetical; 3],
            screen,
            resized: false,
            revision: None,
            prompt: None,
            escape: false,
            notice: None,
        })
    }

    /// The GUI tree (tests, measurements).
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// The screen is shown.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The screen or a notice box takes the input.
    pub fn blocks_input(&self) -> bool {
        self.open || self.notice.is_some()
    }

    /// Shows a notice box with an OK button (the cargo notification of
    /// §5.6 step 4: no header).
    pub fn show_notice(&mut self, text: &str, t: &dyn MenuTexts) {
        if !self.open && self.notice.is_none() {
            self.ui.clear();
            self.built = Built::default();
        }
        if let Some(old) = self.notice.take() {
            old.close(&mut self.ui);
        }
        let b = MessageBox::build(&mut self.ui, "", text, &[t.game("Ok")], None);
        self.notice = Some(b);
    }

    /// The notice's OK button or Escape closes it.
    fn notice_update(&mut self, events: &[UiEvent], escape: bool) -> bool {
        let Some(b) = self.notice.clone() else {
            return false;
        };
        if escape || b.clicked(events).is_some() {
            b.close(&mut self.ui);
            self.notice = None;
            if !self.open {
                self.ui.clear();
            }
            return true;
        }
        false
    }

    /// The active tab.
    pub fn tab(&self) -> StoreTab {
        self.tab
    }

    /// Named components (layout tests).
    pub fn parts(&self) -> Vec<(&'static str, Rect)> {
        self.built
            .parts
            .iter()
            .map(|(n, id)| (*n, self.ui.rect(*id)))
            .collect()
    }

    /// The visible row frames of a tab's store list with their item names,
    /// in list order (tests).
    pub fn visible_rows(&self, tab: StoreTab) -> Vec<String> {
        self.built
            .rows
            .iter()
            .filter(|r| r.tab == tab && self.ui.is_visible(r.frame))
            .map(|r| r.name.clone())
            .collect()
    }

    /// The location changed (§9.1): category, search text and tab reset.
    pub fn reset(&mut self) {
        self.category = None;
        self.search.clear();
        self.tab = StoreTab::Buy;
    }

    /// Opens the screen.
    pub fn open(&mut self, model: &StoreModel, t: &dyn MenuTexts) {
        self.open = true;
        self.build(model, t);
    }

    /// Closes the screen (and an open prompt, §9.1).
    pub fn close(&mut self) {
        self.open = false;
        self.prompt = None;
        self.notice = None;
        self.ui.clear();
        self.built = Built::default();
        self.revision = None;
    }

    /// Feeds one window event (only while open).
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
            && self.screen != (*w, *h)
        {
            self.screen = (*w, *h);
            self.ui.resize((*w, *h));
            self.resized = true;
        }
        if !self.blocks_input() {
            return;
        }
        if let InputEvent::Key {
            key: Key::Escape,
            pressed: true,
            ..
        } = ev
        {
            self.escape = true;
        }
        self.ui.input(ev);
    }

    /// Selects a tab (§9.6).
    pub fn select_tab(&mut self, tab: StoreTab, model: &StoreModel, t: &dyn MenuTexts) {
        self.tab = tab;
        if self.open {
            self.build(model, t);
        }
    }

    /// One frame.
    pub fn update(&mut self, dt: f32, model: &StoreModel, t: &dyn MenuTexts) -> StoreOutput {
        let mut out = StoreOutput::default();
        if !self.open {
            if self.notice.is_some() {
                let events = self.ui.update(dt);
                let escape = std::mem::take(&mut self.escape);
                self.notice_update(&events, escape);
                out.sounds = self.ui.take_sounds();
            }
            return out;
        }
        // New numbers wait for the answer: a rebuild drops an open box, and
        // the items aboard may change at any time.
        let asking = self.prompt.is_some() || self.notice.is_some();
        let stale = self.revision != Some(model.revision);
        if std::mem::take(&mut self.resized) || (stale && !asking) {
            self.build(model, t);
        }
        let events = self.ui.update(dt);
        let escape = std::mem::take(&mut self.escape);
        if self.notice.is_some() {
            self.notice_update(&events, escape);
            out.sounds = self.ui.take_sounds();
            return out;
        }
        if escape && self.prompt.is_some() && self.ui.keyboard_focus().is_none() {
            self.close_prompt();
        } else if escape && self.ui.keyboard_focus().is_none() {
            self.close();
            out.actions.push(StoreAction::Closed);
            return out;
        }
        if self.prompt.is_some() {
            self.prompt_events(&events, &mut out, model, t);
        } else {
            self.handle(&events, &mut out, model, t);
        }
        out.sounds = self.ui.take_sounds();
        out
    }

    fn close_prompt(&mut self) {
        if let Some(p) = self.prompt.take() {
            let b = match p {
                Prompt::Delivery(b) | Prompt::SellWarning(b, _) | Prompt::Info(b) => b,
            };
            b.close(&mut self.ui);
        }
    }

    fn prompt_events(
        &mut self,
        events: &[UiEvent],
        out: &mut StoreOutput,
        model: &StoreModel,
        t: &dyn MenuTexts,
    ) {
        let Some(prompt) = self.prompt.clone() else {
            return;
        };
        match prompt {
            Prompt::Delivery(b) => {
                if let Some(i) = b.clicked(events) {
                    self.close_prompt();
                    let immediate = i == 0;
                    out.actions.push(StoreAction::Purchase { immediate });
                    if !immediate {
                        let header = t.game("newsupplies");
                        let body = t
                            .game("suppliespurchasedmessage")
                            .replace("[location]", &model.location);
                        let ok = [t.game("Ok")];
                        let b = MessageBox::build(&mut self.ui, &header, &body, &ok, None);
                        self.prompt = Some(Prompt::Info(b));
                    }
                }
            }
            Prompt::SellWarning(b, tab) => {
                if let Some(i) = b.clicked(events) {
                    self.close_prompt();
                    if i == 0 {
                        out.actions.push(StoreAction::Sell(tab));
                    }
                }
            }
            Prompt::Info(b) => {
                if b.clicked(events).is_some() {
                    self.close_prompt();
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn handle(
        &mut self,
        events: &[UiEvent],
        out: &mut StoreOutput,
        model: &StoreModel,
        t: &dyn MenuTexts,
    ) {
        for ev in events {
            match ev {
                UiEvent::SecondaryClicked(_) => {
                    // §9.1: the right mouse button closes the interface
                    // (single player).
                    self.close();
                    out.actions.push(StoreAction::Closed);
                    return;
                }
                UiEvent::Clicked(id) => {
                    if let Some(&(tab, _)) = self.built.tabs.iter().find(|(_, b)| b == id) {
                        if tab != self.tab {
                            self.tab = tab;
                            out.actions.push(StoreAction::TabChanged(tab));
                            self.build(model, t);
                        }
                        return;
                    }
                    if let Some(&(c, _)) = self.built.categories.iter().find(|(_, b)| b == id) {
                        // §9.6: a new category clears the search; the
                        // selected one (or All) clears the category.
                        if c.is_some() && c != self.category {
                            self.category = c;
                            self.search.clear();
                            if let Some(f) = self.built.filter {
                                self.ui.set_text_box_text(f, "");
                            }
                        } else {
                            self.category = None;
                        }
                        self.refilter();
                        self.scroll_top();
                        return;
                    }
                    if Some(*id) == self.built.filter_clear {
                        self.search.clear();
                        if let Some(f) = self.built.filter {
                            self.ui.set_text_box_text(f, "");
                        }
                        self.refilter();
                        continue;
                    }
                    if Some(*id) == self.built.confirm {
                        self.confirm(t);
                        return;
                    }
                    if Some(*id) == self.built.clear_all {
                        out.actions.push(StoreAction::Clear(self.tab));
                        return;
                    }
                    match self.built.controls.get(id).cloned() {
                        Some(Control::Add(tab, item)) => {
                            out.actions.push(StoreAction::Change {
                                tab,
                                item,
                                delta: 1,
                            });
                            self.ui.push_sound(UiSound::Cart);
                        }
                        Some(Control::Remove(tab, item)) => {
                            let q = model.tabs[tab.index()]
                                .crate_rows
                                .iter()
                                .find(|r| r.item == item)
                                .map_or(0, |r| r.quantity);
                            out.actions.push(StoreAction::Change {
                                tab,
                                item,
                                delta: -q,
                            });
                            self.ui.push_sound(UiSound::Cart);
                        }
                        Some(Control::Minus(tab, item)) => {
                            out.actions.push(StoreAction::Change {
                                tab,
                                item,
                                delta: -1,
                            });
                        }
                        Some(Control::Plus(tab, item)) => {
                            out.actions.push(StoreAction::Change {
                                tab,
                                item,
                                delta: 1,
                            });
                        }
                        _ => {}
                    }
                }
                UiEvent::Chosen(id, index) if Some(*id) == self.built.sort => {
                    if let Some(&m) = SortMode::ALL.get(*index)
                        && self.sort[self.tab.index()] != m
                    {
                        self.sort[self.tab.index()] = m;
                        self.build(model, t);
                        return;
                    }
                }
                UiEvent::TextChanged(id) if Some(*id) == self.built.filter => {
                    self.search = self.ui.text_box_text(*id);
                    // §9.6: typing clears the selected category.
                    self.category = None;
                    self.refilter();
                }
                UiEvent::Submitted(id) | UiEvent::FocusLost(id) => {
                    if let Some(Control::Input(tab, item, current, max)) =
                        self.built.controls.get(id).cloned()
                    {
                        let typed = self.ui.text_box_text(*id);
                        let value = typed
                            .trim()
                            .parse::<i64>()
                            .map_or(current, |v| v.clamp(0, i64::from(max)) as i32);
                        if value != current {
                            out.actions.push(StoreAction::Change {
                                tab,
                                item,
                                delta: value - current,
                            });
                        } else {
                            self.ui.set_text_box_text(*id, &current.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The confirm button (§9.8): the delivery box on Buy, the sell warning
    /// on the sell tabs.
    fn confirm(&mut self, t: &dyn MenuTexts) {
        match self.tab {
            StoreTab::Buy => {
                let buttons = [
                    t.game("suppliespurchased.deliverymethod.deliverimmediately"),
                    t.game("suppliespurchased.deliverymethod.delivertosub"),
                ];
                let b = MessageBox::build(
                    &mut self.ui,
                    &t.game("newsupplies"),
                    &t.game("suppliespurchased.deliverymethod"),
                    &buttons,
                    None,
                );
                self.prompt = Some(Prompt::Delivery(b));
            }
            tab => {
                let buttons = [t.game("Yes"), t.game("No")];
                let b = MessageBox::build(
                    &mut self.ui,
                    &t.game("FireWarningHeader"),
                    &t.game("CampaignStore.SellWarningText"),
                    &buttons,
                    None,
                );
                if let Some(&yes) = b.buttons().first() {
                    self.ui.set_click_sound(yes, UiSound::ConfirmTransaction);
                }
                self.prompt = Some(Prompt::SellWarning(b, tab));
            }
        }
    }

    fn scroll_top(&mut self) {
        if let Some(l) = self.built.lists[self.tab.index()] {
            self.ui.set_list_scroll(l, 0.0);
        }
    }

    /// Row visibility (§9.6): (Buy or quantity > 0) and category and name.
    fn refilter(&mut self) {
        let search = self.search.to_lowercase();
        let category = self.category;
        let tab = self.tab;
        for r in &self.built.rows {
            let visible = (tab == StoreTab::Buy || r.quantity > 0)
                && category.is_none_or(|c| r.categories & (1 << c) != 0)
                && (search.is_empty() || r.name.to_lowercase().contains(&search));
            self.ui.set_visible(r.frame, visible);
        }
        for &(c, b) in &self.built.categories {
            self.ui.set_selected(b, c == category);
        }
    }

    /// Draws the screen, its tooltip and the cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        if !self.blocks_input() {
            return;
        }
        let icons = std::mem::take(&mut self.built.icons);
        self.ui.draw_layers(list, &mut |ui, id, list| {
            if let Some((icon, color)) = icons.get(&id) {
                icon_fit(list, icon, ui.rect(id).to_f32(), *color, 1.0);
            }
        });
        self.built.icons = icons;
        self.ui.draw_tooltip_layer(list);
        let pos = self.ui.mouse_pos();
        let kind = self.ui.cursor_kind();
        self.ui.draw_cursor_at(list, pos, kind);
    }

    // ---- building ------------------------------------------------------------------------

    /// Builds the whole screen (§9.2–§9.5), keeping the scroll positions.
    #[allow(clippy::too_many_lines)]
    fn build(&mut self, model: &StoreModel, t: &dyn MenuTexts) {
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "layout").entered();
        let scrolls: Vec<Option<f32>> = self
            .built
            .lists
            .iter()
            .chain(self.built.crate_lists.iter())
            .map(|l| l.map(|l| self.ui.list_scroll(l).0))
            .collect();
        let focus_filter = self
            .built
            .filter
            .is_some_and(|f| self.ui.keyboard_focus() == Some(f));
        self.prompt = None;
        self.notice = None;
        self.ui.clear();
        self.built = Built::default();
        self.revision = Some(model.revision);
        let ui = &mut self.ui;
        let canvas = ui.canvas();
        // §9.2 containers.
        let full_w = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
        let frame = ui.frame(
            Some(canvas),
            rel(full_w, 1.0).anchor(Anchor::Center),
            StyleRef::Named("InnerGlow"),
        );
        ui.set_color(frame, Color::BLACK);
        let tab_frame = ui.frame(Some(frame), rel(1.0, 1.0), StyleRef::None);
        ui.set_color(tab_frame, Color::rgba(0, 0, 0, 230));
        let glow = ui.frame(
            Some(tab_frame),
            rel(1.25, 1.25).anchor(Anchor::Center),
            StyleRef::Named("OuterGlow"),
        );
        ui.set_color(glow, Color::rgba(0, 0, 0, 178));
        ui.set_focusable(glow, false);
        let container = ui.frame(
            Some(tab_frame),
            rel(0.95, 0.95).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(container, false);
        ui.recompute();
        let scale = ui.scale();
        let cr = ui.rect(container);
        let aspect = ui.screen().0 as f32 / ui.screen().1.max(1) as f32;
        let max_w = (if aspect < WIDE_ASPECT {
            MAX_WIDTH_NARROW
        } else {
            MAX_WIDTH_WIDE
        } * scale.x_scale) as i32;
        // The panels end below the HUD's top button area (§9.3;
        // `character-hud.md` §2.2: (p, p, W − 2p, int(50 g)), p = int(11 g)).
        let g = scale.scale;
        let top_area_bottom = (11.0 * g) as i32 + (50.0 * g) as i32;
        let max_h = cr.h - top_area_bottom;
        let panel = |ui: &mut Ui, anchor: Anchor| {
            let p = ui.group(
                Some(container),
                rel(0.45, 1.0)
                    .anchor(anchor)
                    .limits([0, 0], [max_w.max(1), max_h.max(1)]),
                false,
                Anchor::TopLeft,
            );
            ui.set_group(p, 0, 0.01, true);
            p
        };
        let store_panel = panel(ui, Anchor::BottomLeft);
        let crate_panel = panel(ui, Anchor::BottomRight);
        let row = |h: f32| rel(1.0, h / 14.0);
        let tab = self.tab;
        let tm = &model.tabs[tab.index()];

        // 1. Header.
        let header = ui.group(Some(store_panel), row(0.95), true, Anchor::CenterLeft);
        ui.set_group(header, 0, 0.005, true);
        ui.image(
            Some(header),
            rel(1.0, 1.0).basis(ScaleBasis::BothHeight),
            StyleRef::Named("StoreTradingIcon"),
        );
        let title = if model.active {
            model.title.clone()
        } else {
            t.game("store")
        };
        let title_id = ui.text(
            Some(header),
            rel(1.0, 1.0),
            &title,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title_id, Some("LargeFont"), false, Some(true));
        // 2. Balance row.
        let balance_row = ui.group(Some(store_panel), row(0.75), true, Anchor::TopLeft);
        ui.set_group(balance_row, 0, 0.005, true);
        let left = ui.group(Some(balance_row), rel(0.5, 1.0), false, Anchor::TopLeft);
        let label = ui.text(
            Some(left),
            rel(1.0, 0.5),
            &t.game("campaignstore.storebalance"),
            Alignment::BOTTOM_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(label, Some("Font"), false, Some(true));
        ui.set_auto_scale(label, false, true);
        let value = ui.text(
            Some(left),
            rel(1.0, 0.5),
            &if model.active {
                currency(t, model.store_balance)
            } else {
                String::new()
            },
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(value, Some("SubHeadingFont"), false, None);
        ui.set_text_scale(value, 1.1);
        ui.set_text_color(value, Color::WHITE);
        let right = ui.group(Some(balance_row), rel(0.5, 1.0), false, Anchor::TopLeft);
        let rep_label = ui.text(
            Some(right),
            rel(1.0, 0.5),
            &t.game("reputationmodifier"),
            Alignment::BOTTOM_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(rep_label, Some("Font"), false, Some(true));
        ui.set_auto_scale(rep_label, false, true);
        ui.set_tooltip(rep_label, Some(t.game("campaignstore.reputationtooltip")));
        let rep = ui.text(
            Some(right),
            rel(1.0, 0.5),
            &tm.reputation.0,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(rep, Some("SubHeadingFont"), false, None);
        ui.set_text_scale(rep, 1.1);
        ui.set_text_color(rep, tm.reputation.1);
        ui.set_tooltip(rep, Some(t.game("campaignstore.reputationtooltip")));
        // 3. Tab row.
        let tab_row = ui.group(Some(store_panel), row(0.4), true, Anchor::BottomLeft);
        let tab_keys = ["campaignstoretab.Buy", "campaignstoretab.Sell", "submarine"];
        let mut tabs = Vec::new();
        for (k, st) in StoreTab::ALL.into_iter().enumerate() {
            let b = ui.button(
                Some(tab_row),
                rel(0.25, 1.0),
                &t.game(tab_keys[k]),
                Alignment::CENTER,
                StyleRef::Named("GUITabButton"),
            );
            ui.set_selected(b, st == tab);
            tabs.push((st, b));
        }
        // 4. List area.
        let list_frame = ui.frame(Some(store_panel), row(11.9), StyleRef::Default);
        let inner = ui.group(
            Some(list_frame),
            rel(0.9, 0.95).anchor(Anchor::Center),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(inner, 0, 0.015, true);
        let category_col = ui.group(Some(inner), rel(0.08, 1.0), false, Anchor::TopCenter);
        ui.set_group(category_col, 0, 0.02, false);
        let mut categories = Vec::new();
        let all = ui.button(
            Some(category_col),
            Layout::abs(1, 1),
            "",
            Alignment::CENTER,
            StyleRef::Named("CategoryButton.All"),
        );
        ui.set_tooltip(all, Some(t.game("MapEntityCategory.All")));
        categories.push((None, all));
        for (c, name) in CATEGORY_NAMES.iter().enumerate() {
            if model.categories & (1 << c) == 0 {
                continue;
            }
            let style = format!("CategoryButton.{name}");
            let b = ui.button(
                Some(category_col),
                Layout::abs(1, 1),
                "",
                Alignment::CENTER,
                StyleRef::Named(&style),
            );
            ui.set_tooltip(b, Some(t.game(&format!("MapEntityCategory.{name}"))));
            ui.set_enabled(b, tm.categories & (1 << c) != 0);
            categories.push((Some(c as u32), b));
        }
        let right_col = ui.group(Some(inner), rel(0.92, 1.0), false, Anchor::TopLeft);
        ui.set_group(right_col, 0, 0.015, true);
        let sort_row = ui.group(Some(right_col), rel(1.0, 0.08), true, Anchor::TopLeft);
        ui.set_group(sort_row, 0, 0.015, true);
        let sort_group = ui.group(Some(sort_row), rel(0.4, 1.0), false, Anchor::TopLeft);
        let sl = ui.text(
            Some(sort_group),
            rel(1.0, 0.5),
            &t.game("campaignstore.sortby"),
            Alignment::BOTTOM_LEFT,
            StyleRef::Default,
        );
        ui.set_auto_scale(sl, false, true);
        let entries: Vec<String> = SortMode::ALL.iter().map(|m| t.game(m.key())).collect();
        let current = SortMode::ALL
            .iter()
            .position(|m| *m == self.sort[tab.index()])
            .unwrap_or(0);
        let sort = ui.drop_down(
            Some(sort_group),
            rel(1.0, 0.5),
            &entries,
            Some(current),
            StyleRef::Default,
        );
        let filter_group = ui.group(Some(sort_row), rel(0.6, 1.0), false, Anchor::TopLeft);
        let fl = ui.text(
            Some(filter_group),
            rel(1.0, 0.5),
            &t.game("serverlog.filter"),
            Alignment::BOTTOM_LEFT,
            StyleRef::Default,
        );
        ui.set_auto_scale(fl, false, true);
        let filter = ui.text_box(
            Some(filter_group),
            rel(1.0, 0.5),
            &self.search,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_clip_children(filter, true);
        // The clear button at the box's right end; the pen moves left of it.
        let (filter_frame, pen) = ui.text_box_parts(filter).unwrap_or((filter, None));
        let clear_button = ui.button(
            Some(filter_frame),
            rel(0.6, 0.6)
                .anchor(Anchor::CenterRight)
                .offset(5, 0)
                .basis(ScaleBasis::BothHeight),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUICancelButton"),
        );
        let filter_clear = Some(clear_button);
        let mut lists = [None; 3];
        for st in StoreTab::ALL {
            let l = ui.list_box(Some(right_col), rel(1.0, 0.92), StyleRef::Default);
            ui.set_list_scroll_always(l, true);
            ui.set_list_selectable(l, false);
            ui.set_visible(l, st == tab);
            ui.set_ignore_layout(l, st != tab);
            lists[st.index()] = Some(l);
        }

        // Crate panel: 1. header, right-anchored: the title, then the
        // crate icon at the right edge.
        let ch = ui.frame(Some(crate_panel), row(0.75), StyleRef::None);
        ui.set_focusable(ch, false);
        let crate_icon = ui.image(
            Some(ch),
            rel(1.0, 1.0)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::CenterRight),
            StyleRef::Named("StoreShoppingCrateIcon"),
        );
        let crate_title = ui.text(
            Some(ch),
            rel(1.0, 1.0).anchor(Anchor::CenterRight),
            &t.game("campaignstore.shoppingcrate"),
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(crate_title, Some("LargeFont"), false, Some(true));
        // 2. Player balance.
        let pb = ui.frame(Some(crate_panel), row(0.75), StyleRef::None);
        ui.set_focusable(pb, false);
        let pcol = ui.group(
            Some(pb),
            rel(1.0, 1.0)
                .anchor(Anchor::TopRight)
                .limits([0, 0], [(120.0 * scale.scale) as i32, i32::MAX]),
            false,
            Anchor::TopRight,
        );
        let bl = ui.text(
            Some(pcol),
            rel(1.0, 0.5),
            &t.game("campaignstore.balance"),
            Alignment::BOTTOM_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(bl, Some("Font"), false, Some(true));
        ui.set_auto_scale(bl, true, false);
        let bank = ui.text(
            Some(pcol),
            rel(1.0, 0.5),
            &currency(t, model.bank),
            Alignment::TOP_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(bank, Some("SubHeadingFont"), false, None);
        ui.set_text_scale(bank, 1.1);
        ui.set_text_color(bank, Color::WHITE);
        ui.set_auto_scale(bank, true, false);
        // 3. Divider.
        let div = ui.frame(Some(crate_panel), row(0.6), StyleRef::None);
        ui.set_focusable(div, false);
        ui.image(
            Some(div),
            rel(1.0, 0.1).anchor(Anchor::BottomCenter),
            StyleRef::Named("HorizontalLine"),
        );
        // 4. Crate area.
        let crate_frame = ui.frame(Some(crate_panel), row(11.9), StyleRef::Default);
        let crate_inner = ui.group(
            Some(crate_frame),
            rel(0.9, 0.95).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(crate_inner, 0, 0.015, true);
        let mut crate_lists = [None; 3];
        for st in StoreTab::ALL {
            let l = ui.list_box(Some(crate_inner), rel(1.0, 0.8), StyleRef::Default);
            ui.set_list_selectable(l, false);
            ui.set_visible(l, st == tab);
            ui.set_ignore_layout(l, st != tab);
            crate_lists[st.index()] = Some(l);
        }
        let money_row = |ui: &mut Ui, label: &str, amount: String, color: Color| {
            let r = ui.frame(Some(crate_inner), rel(1.0, 0.05), StyleRef::None);
            ui.set_focusable(r, false);
            let l = ui.text(
                Some(r),
                rel(0.5, 1.0),
                label,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_auto_scale(l, false, true);
            let v = ui.text(
                Some(r),
                rel(0.5, 1.0).anchor(Anchor::TopRight),
                &amount,
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            ui.set_text_options(v, Some("SubHeadingFont"), false, None);
            ui.set_text_scale(v, 1.1);
            ui.set_text_color(v, color);
            v
        };
        let (rel_label, rel_amount) = if tab == StoreTab::Buy {
            (t.game("campaignstore.balance"), model.bank)
        } else {
            (t.game("campaignstore.storebalance"), model.store_balance)
        };
        money_row(ui, &rel_label, currency(t, rel_amount), Color::WHITE);
        let red = ui
            .resources()
            .styles
            .color("Red")
            .unwrap_or(Color::rgba(255, 0, 0, 255));
        money_row(
            ui,
            &t.game("campaignstore.total"),
            currency(t, tm.total),
            if tm.affordable { Color::WHITE } else { red },
        );
        let buttons = ui.group(Some(crate_inner), rel(1.0, 0.1), true, Anchor::CenterRight);
        ui.set_group(buttons, 0, 0.02, false);
        let confirm_key = if tab == StoreTab::Buy {
            "CampaignStore.Purchase"
        } else {
            "CampaignStoreTab.Sell"
        };
        let confirm = ui.button(
            Some(buttons),
            rel(0.35, 1.0),
            &t.game(confirm_key),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(confirm, None, false, Some(true));
        let clear_all = ui.button(
            Some(buttons),
            rel(0.35, 1.0),
            &t.game("campaignstore.clearall"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(clear_all, None, false, Some(true));
        let has_crate = !tm.crate_rows.is_empty();
        ui.set_enabled(confirm, model.active && has_crate && tm.affordable);
        ui.set_visible(confirm, model.active);
        ui.set_enabled(clear_all, has_crate);
        if tab == StoreTab::Buy {
            ui.set_click_sound(confirm, UiSound::ConfirmTransaction);
        }
        ui.set_click_sound(clear_all, UiSound::Cart);
        ui.recompute();

        if let Some(pen) = pen {
            let w = ui.rect(clear_button).w;
            ui.set_offset(pen, [5 + (1.2 * w as f32) as i32, 0]);
        }
        {
            let hr = ui.rect(ch);
            let iw = ui.rect(crate_icon).w;
            ui.set_abs_size(crate_title, [(hr.w - iw - (10.0 * g) as i32).max(1), hr.h]);
            ui.set_offset(crate_title, [iw + (10.0 * g) as i32, 0]);
        }
        // Category buttons: square, then the sprite's aspect ratio.
        let col = ui.rect(category_col);
        let size = col.w.max(1);
        for &(c, b) in &categories {
            let style = match c {
                Some(c) => format!("CategoryButton.{}", CATEGORY_NAMES[c as usize]),
                None => "CategoryButton.All".to_owned(),
            };
            let h = ui
                .resources()
                .styles
                .style(&style)
                .and_then(|s| s.sprites_for(crate::style::State::None).next())
                .and_then(|sp| sp.sprite.source)
                .filter(|src| src[2] > 0)
                .map_or(size, |src| {
                    (size as f32 * src[3] as f32 / src[2] as f32) as i32
                });
            ui.set_abs_size(b, [size, h]);
        }
        ui.relayout_group(category_col);
        ui.recompute();

        self.built.root = Some(canvas);
        self.built.tabs = tabs;
        self.built.categories = categories;
        self.built.sort = Some(sort);
        self.built.filter = Some(filter);
        self.built.filter_clear = filter_clear;
        self.built.lists = lists;
        self.built.crate_lists = crate_lists;
        self.built.confirm = Some(confirm);
        self.built.clear_all = Some(clear_all);
        self.built.parts = vec![
            ("store_panel", store_panel),
            ("crate_panel", crate_panel),
            ("list", lists[tab.index()].unwrap_or(store_panel)),
            (
                "crate_list",
                crate_lists[tab.index()].unwrap_or(crate_panel),
            ),
            ("confirm", confirm),
            ("category_all", all),
            ("crate_icon", crate_icon),
            ("crate_title", crate_title),
            ("filter_clear", clear_button),
        ];

        if model.active {
            for st in StoreTab::ALL {
                self.build_list(st, model, t);
                self.build_crate(st, model, t);
            }
            // Names are cut to their laid-out width (§9.4).
            self.ui.recompute();
            for (id, text) in std::mem::take(&mut self.built.truncate) {
                // Setting the text resets the block's scale: keep it.
                let scale = self.ui.text_scale(id);
                self.ui.set_text_truncated(id, &text);
                self.ui.set_text_scale(id, scale);
            }
        }
        let ui = &mut self.ui;
        for (l, s) in lists.iter().chain(crate_lists.iter()).zip(scrolls.iter()) {
            if let (Some(l), Some(s)) = (l, s) {
                ui.set_list_scroll(*l, *s);
            }
        }
        if focus_filter {
            ui.focus_text_box(filter);
        }
        self.refilter();
        self.ui.update(0.0);
    }

    /// Texts of the rows that are wider than their place (`AGENTS.md` §5):
    /// the layout tests expect none.
    pub fn layout_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for r in &self.built.row_parts {
            let texts = r.texts.iter().flatten().chain([&r.price]);
            for &id in texts.chain(r.old_price.as_ref()) {
                let (w, rect) = (self.ui.text_width(id), self.ui.rect(id));
                let frame = self.ui.rect(r.frame);
                if w > rect.w as f32 + 1.0 || rect.x < frame.x || rect.right() > frame.right() {
                    out.push(format!("{w} px of text in {rect:?} of {frame:?}"));
                }
            }
        }
        out
    }

    fn row_height(&self) -> i32 {
        (ROW_HEIGHT * self.ui.scale().y_scale) as i32
    }

    fn deal_color(&self) -> Color {
        self.ui
            .resources()
            .styles
            .style("StoreDealIcon")
            .map_or(Color::rgba(40, 108, 46, 255), |s| s.color)
    }

    /// Sorts rows (§9.6): unmet reputation first key, then alphabetical,
    /// then the price pass with the runtime's list sort.
    fn sorted(rows: &[StoreRow], mode: SortMode) -> Vec<&StoreRow> {
        let mut v: Vec<&StoreRow> = rows.iter().collect();
        let cmp_i = |o: std::cmp::Ordering| o as i32;
        abyssal_core::dotnet_sort::introsort_by(&mut v, |a, b| {
            cmp_i(
                a.locked
                    .cmp(&b.locked)
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.item.to_lowercase().cmp(&b.item.to_lowercase())),
            )
        });
        match mode {
            SortMode::Alphabetical => {}
            SortMode::PriceAsc => abyssal_core::dotnet_sort::introsort_by(&mut v, |a, b| {
                cmp_i(a.locked.cmp(&b.locked).then(a.price.cmp(&b.price)))
            }),
            SortMode::PriceDesc => abyssal_core::dotnet_sort::introsort_by(&mut v, |a, b| {
                cmp_i(a.locked.cmp(&b.locked).then(b.price.cmp(&a.price)))
            }),
        }
        v
    }

    #[allow(clippy::too_many_lines)]
    fn build_list(&mut self, tab: StoreTab, model: &StoreModel, t: &dyn MenuTexts) {
        let Some(list) = self.built.lists[tab.index()] else {
            return;
        };
        let tm = &model.tabs[tab.index()];
        let row_h = self.row_height();
        let content = self.ui.list_content(list);
        let row_w = self.ui.rect(content).w.max(1);
        let mode = self.sort[tab.index()];
        let deal_color = self.deal_color();
        if !tm.deals.is_empty() {
            // §9.5: the deal group header, the deal rows and a line.
            let ui = &mut self.ui;
            let header = ui.group(
                Some(content),
                Layout::abs(row_w, row_h),
                true,
                Anchor::CenterLeft,
            );
            ui.set_group(header, 0, 0.01, false);
            ui.set_fixed_size(header, true);
            ui.image(
                Some(header),
                rel(0.9, 0.9).basis(ScaleBasis::BothHeight),
                StyleRef::Named("StoreDealIcon"),
            );
            let key = if tab == StoreTab::Buy {
                "campaignstore.dailyspecials"
            } else {
                "campaignstore.requestedgoods"
            };
            let text = t.game(key);
            let h = ui.text(
                Some(header),
                rel(0.7, 1.0),
                &text,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(h, Some("LargeFont"), false, None);
            ui.set_text_color(h, deal_color);
            let info = ui.button(
                Some(header),
                rel(0.5, 0.5).basis(ScaleBasis::BothHeight),
                "",
                Alignment::CENTER,
                StyleRef::Named("GUIButtonInfo"),
            );
            ui.set_tooltip(info, Some(model.deals_info.clone()));
            for r in Self::sorted(&tm.deals, mode) {
                self.store_row(content, tab, r, row_w, row_h, deal_color, true, t);
            }
            let ui = &mut self.ui;
            let line = ui.image(
                Some(content),
                Layout::abs(row_w, 3),
                StyleRef::Named("HorizontalLine"),
            );
            ui.set_fixed_size(line, true);
        }
        for r in Self::sorted(&tm.rows, mode) {
            self.store_row(content, tab, r, row_w, row_h, deal_color, false, t);
        }
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn store_row(
        &mut self,
        content: NodeId,
        tab: StoreTab,
        r: &StoreRow,
        row_w: i32,
        row_h: i32,
        deal_color: Color,
        in_deals: bool,
        t: &dyn MenuTexts,
    ) {
        let enabled = r.permitted && (tab != StoreTab::Buy || r.locked == 0) && r.quantity > 0;
        let ui = &mut self.ui;
        let frame = ui.frame(
            Some(content),
            Layout::abs(row_w, row_h),
            StyleRef::Named("ListBoxElement"),
        );
        ui.set_fixed_size(frame, true);
        ui.set_rich_tooltip(frame, Some(r.tooltip.clone()));
        // The row's parts (§9.4): icon, name and quantity, price, button;
        // shares of the 95 % group so that they fit it exactly.
        // 1 % spacing between the four parts comes out of the two
        // relative columns.
        let group_w = (row_w as f32 * 0.95 * 0.97).max(1.0);
        let g = ui.group(
            Some(frame),
            rel(0.95, 1.0).anchor(Anchor::Center),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(g, 0, 0.01, false);
        let dim = |c: Color| if enabled { c } else { c.mul_alpha(0.7) };
        let icon_w = (row_h as f32 * 0.9) as i32;
        let share = icon_w as f32 / group_w;
        if let Some((icon, color)) = &r.icon {
            let id = ui.custom(Some(g), Layout::abs(icon_w, icon_w));
            let c = if r.permitted {
                *color
            } else {
                color.mul_alpha(0.5)
            };
            self.built.icons.insert(id, (icon.clone(), c));
        } else {
            let id = ui.frame(Some(g), Layout::abs(icon_w, icon_w), StyleRef::None);
            ui.set_focusable(id, false);
        }
        let ui = &mut self.ui;
        let (name_w, price_w) = columns(
            ui,
            row_w,
            icon_w,
            &currency(t, r.price),
            r.undiscounted
                .filter(|_| r.deal)
                .map(|u| currency(t, u))
                .as_deref(),
        );
        let _ = share;
        let name_area = ui.frame(Some(g), Layout::abs(name_w, row_h), StyleRef::None);
        ui.set_focusable(name_area, false);
        // A deal icon at the area's centre-right (half of a 0.9-height
        // square): the texts stop before it.
        let deal_s = (row_h as f32 * 0.45) as i32;
        let text_w = if r.deal {
            (1.0 - (deal_s as f32 + 4.0) / name_w.max(1) as f32).max(0.3)
        } else {
            1.0
        };
        let col = ui.group(Some(name_area), rel(text_w, 1.0), false, Anchor::TopLeft);
        let name = ui.text(
            Some(col),
            rel(1.0, 0.4),
            &r.name,
            Alignment::BOTTOM_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(name, Some("SubHeadingFont"), false, None);
        ui.set_text_scale(name, 0.85);
        ui.set_text_color(name, dim(Color::WHITE));
        self.built.truncate.push((name, r.name.clone()));
        let qty_key = match tab {
            StoreTab::Buy => "campaignstore.instock",
            StoreTab::Sell => "campaignstore.ownedinventory",
            StoreTab::SellSub => "campaignstore.ownedsub",
        };
        let qty_text = t.game(qty_key).replace("[amount]", &r.quantity.to_string());
        let qty = ui.text(
            Some(col),
            rel(1.0, 0.3),
            &qty_text,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(qty, Some("Font"), false, None);
        ui.set_text_scale(qty, 0.85);
        self.built.truncate.push((qty, qty_text));
        let normal = ui
            .resources()
            .styles
            .color("TextColorNormal")
            .unwrap_or(Color::WHITE);
        ui.set_text_color(qty, dim(normal));
        let owned = ui.text(
            Some(col),
            rel(1.0, 0.3),
            &r.owned,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(owned, Some("Font"), false, None);
        ui.set_text_scale(owned, 0.85);
        ui.set_text_color(owned, dim(normal));
        self.built.truncate.push((owned, r.owned.clone()));
        let mut deal_icon = None;
        if r.deal {
            let d = ui.image(
                Some(name_area),
                Layout::abs(deal_s, deal_s).anchor(Anchor::CenterRight),
                StyleRef::Named("StoreDealIcon"),
            );
            ui.set_ignore_layout(d, true);
            if !enabled {
                ui.set_color(d, deal_color.mul_alpha(0.7));
            }
            deal_icon = Some(d);
        }
        let price_area = ui.frame(Some(g), Layout::abs(price_w, row_h), StyleRef::None);
        ui.set_focusable(price_area, false);
        let price_color = if r.deal { deal_color } else { Color::WHITE };
        let (price, old_price) = price_texts(
            ui,
            price_area,
            r.price,
            r.undiscounted.filter(|_| r.deal),
            t,
        );
        ui.set_text_color(price, dim(price_color));
        if let Some(old) = old_price {
            ui.set_text_color(old, dim(normal));
        }
        let add = ui.button(
            Some(g),
            Layout::abs(icon_w, icon_w),
            "",
            Alignment::CENTER,
            StyleRef::Named("StoreAddToCrateButton"),
        );
        ui.set_click_silent(add);
        ui.set_enabled(add, enabled);
        self.built
            .controls
            .insert(add, Control::Add(tab, r.item.clone()));
        self.built.row_parts.push(RowParts {
            frame,
            name,
            texts: [Some(name), Some(qty), Some(owned)],
            price,
            old_price,
            deal_icon,
            button: add,
        });
        if !in_deals {
            self.built.rows.push(BuiltRow {
                tab,
                frame,
                name: r.name.clone(),
                categories: r.categories,
                quantity: r.quantity,
            });
        }
    }

    #[allow(clippy::too_many_lines)]
    fn build_crate(&mut self, tab: StoreTab, model: &StoreModel, t: &dyn MenuTexts) {
        let Some(list) = self.built.crate_lists[tab.index()] else {
            return;
        };
        let tm = &model.tabs[tab.index()];
        let row_h = self.row_height();
        let content = self.ui.list_content(list);
        let row_w = self.ui.rect(content).w.max(1);
        let deal_color = self.deal_color();
        // The crate lists sort by category (§9.6).
        let mut rows: Vec<&CrateRow> = tm.crate_rows.iter().collect();
        let cmp_i = |o: std::cmp::Ordering| o as i32;
        abyssal_core::dotnet_sort::introsort_by(&mut rows, |a, b| {
            cmp_i(
                a.name
                    .cmp(&b.name)
                    .then_with(|| a.item.to_lowercase().cmp(&b.item.to_lowercase())),
            )
        });
        abyssal_core::dotnet_sort::introsort_by(&mut rows, |a, b| {
            cmp_i(a.categories.cmp(&b.categories))
        });
        for r in rows {
            let ui = &mut self.ui;
            let frame = ui.frame(
                Some(content),
                Layout::abs(row_w, row_h),
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_fixed_size(frame, true);
            ui.set_rich_tooltip(frame, Some(r.tooltip.clone()));
            let n = ui
                .resources()
                .styles
                .style("ListBoxElement")
                .map(|s| s.color);
            if let Some(c) = n {
                ui.set_state_colors(frame, [c, Color::TRANSPARENT, Color::TRANSPARENT, c, c]);
            }
            let group_w = (row_w as f32 * 0.95 * 0.97).max(1.0);
            let g = ui.group(
                Some(frame),
                rel(0.95, 1.0).anchor(Anchor::Center),
                true,
                Anchor::CenterLeft,
            );
            ui.set_group(g, 0, 0.01, false);
            let icon_w = (row_h as f32 * 0.9) as i32;
            let icon_share = icon_w as f32 / group_w;
            if let Some((icon, color)) = &r.icon {
                let id = ui.custom(Some(g), Layout::abs(icon_w, icon_w));
                self.built.icons.insert(id, (icon.clone(), *color));
            } else {
                let id = ui.frame(Some(g), Layout::abs(icon_w, icon_w), StyleRef::None);
                ui.set_focusable(id, false);
            }
            let ui = &mut self.ui;
            let _ = icon_share;
            let (area_w, price_w) = columns(ui, row_w, icon_w, &currency(t, r.price), None);
            let area = ui.group(Some(g), Layout::abs(area_w, row_h), false, Anchor::TopLeft);
            let name = ui.text(
                Some(area),
                rel(1.0, 0.4),
                &r.name,
                Alignment::BOTTOM_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(name, Some("SubHeadingFont"), false, None);
            ui.set_text_scale(name, 0.85);
            self.built.truncate.push((name, r.name.clone()));
            // The number input (40 % of the area: minus, box, plus) and
            // the owned label (60 %), sized from the known widths.
            let input_h = (row_h as f32 * 0.6) as i32;
            let s_btn = (input_h as f32 * 0.8) as i32;
            let number_w = (area_w as f32 * 0.4) as i32;
            let input_row = ui.group(Some(area), rel(1.0, 0.6), true, Anchor::CenterLeft);
            let number = ui.group(
                Some(input_row),
                Layout::abs(number_w, s_btn),
                true,
                Anchor::CenterLeft,
            );
            // The number input with its plus/minus buttons stacked in a
            // button area at its right end (`campaign-setup.md` §5.4).
            let bw = (s_btn / 2).max(1);
            let input = ui.text_box(
                Some(number),
                Layout::abs((number_w - bw).max(1), s_btn),
                &r.quantity.to_string(),
                Alignment::CENTER,
                StyleRef::Named("GUITextBoxNoIcon"),
            );
            let buttons = ui.group(Some(number), Layout::abs(bw, s_btn), false, Anchor::TopLeft);
            let plus = ui.button(
                Some(buttons),
                Layout::abs(bw, bw),
                "",
                Alignment::CENTER,
                StyleRef::Named("GUIPlusButton"),
            );
            ui.set_click_sound(plus, UiSound::Increase);
            ui.set_enabled(plus, r.quantity < r.max);
            let minus = ui.button(
                Some(buttons),
                Layout::abs(bw, bw),
                "",
                Alignment::CENTER,
                StyleRef::Named("GUIMinusButton"),
            );
            ui.set_click_sound(minus, UiSound::Decrease);
            ui.set_enabled(minus, r.quantity > 0);
            let owned = ui.text(
                Some(input_row),
                Layout::abs((area_w - number_w - 4).max(1), input_h),
                &r.owned,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_padding(owned, [4.0, 0.0, 0.0, 0.0]);
            self.built.truncate.push((owned, r.owned.clone()));
            ui.set_text_options(owned, Some("Font"), false, None);
            ui.set_text_scale(owned, 0.85);
            let price_area = ui.frame(Some(g), Layout::abs(price_w, row_h), StyleRef::None);
            ui.set_focusable(price_area, false);
            let (price, _) = price_texts(ui, price_area, r.price, None, t);
            ui.set_text_color(price, if r.deal { deal_color } else { Color::WHITE });
            let remove = ui.button(
                Some(g),
                Layout::abs(icon_w, icon_w),
                "",
                Alignment::CENTER,
                StyleRef::Named("StoreRemoveFromCrateButton"),
            );
            ui.set_click_silent(remove);
            let c = &mut self.built.controls;
            c.insert(remove, Control::Remove(tab, r.item.clone()));
            c.insert(minus, Control::Minus(tab, r.item.clone()));
            c.insert(plus, Control::Plus(tab, r.item.clone()));
            c.insert(
                input,
                Control::Input(tab, r.item.clone(), r.quantity, r.max.max(r.quantity)),
            );
            self.built.row_parts.push(RowParts {
                frame,
                name,
                texts: [Some(name), Some(owned), None],
                price,
                old_price: None,
                deal_icon: None,
                button: remove,
            });
        }
    }
}

/// The price column of a row (§9.4): the per-unit price right-aligned in
/// the middle; with a deal, the price in the upper part and the
/// struck-through price without the deal (`SmallFont`) below it, both
/// inside the row. The texts shrink to fit the column.
fn price_texts(
    ui: &mut Ui,
    area: NodeId,
    price: i32,
    old: Option<i32>,
    t: &dyn MenuTexts,
) -> (NodeId, Option<NodeId>) {
    let (layout, old_layout) = match old {
        Some(_) => (
            rel(1.0, 0.4).anchor(Anchor::Center).rel_offset(0.0, -0.12),
            Some(rel(1.0, 0.25).anchor(Anchor::Center).rel_offset(0.0, 0.2)),
        ),
        None => (rel(1.0, 0.5).anchor(Anchor::CenterRight), None),
    };
    let p = ui.text(
        Some(area),
        layout,
        &currency(t, price),
        Alignment::CENTER_RIGHT,
        StyleRef::Default,
    );
    ui.set_text_options(p, Some("SubHeadingFont"), false, None);
    // No padding: the column is sized from the measured text (`columns`).
    ui.set_text_padding(p, [0.0, 0.0, 2.0, 0.0]);
    ui.set_auto_scale(p, true, false);
    let old_id = old.zip(old_layout).map(|(o, l)| {
        let id = ui.text(
            Some(area),
            l,
            &currency(t, o),
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(id, Some("SmallFont"), false, None);
        ui.set_text_padding(id, [0.0, 0.0, 2.0, 0.0]);
        ui.set_auto_scale(id, true, false);
        ui.set_strikethrough(id, Some((1.0, 2.0)));
        id
    });
    (p, old_id)
}

/// The widths of a row's name and price columns (§9.4): 0.635 and 0.365
/// of the row's 95 % group minus the icon's and the button's share; a
/// price that does not fit its column widens it (the price is always
/// shown whole) and the name column gives the room.
fn columns(ui: &mut Ui, row_w: i32, icon_w: i32, price: &str, old: Option<&str>) -> (i32, i32) {
    let gw = row_w as f32 * 0.95;
    // Three 1 % gaps between the four parts.
    let free = gw * 0.97 - 2.0 * icon_w as f32;
    let share = icon_w as f32 / (gw * 0.97);
    let spec_price = ((0.365 - share).max(0.05) * gw * 0.97) as i32;
    let measure = |ui: &mut Ui, font: &'static str, text: &str| -> f32 {
        ui.font(font)
            .and_then(|f| ui.text_renderer().measure(&f, text).ok().map(|m| m.0))
            .unwrap_or(0.0)
    };
    let need =
        measure(ui, "SubHeadingFont", price).max(old.map_or(0.0, |o| measure(ui, "SmallFont", o)));
    // At most 55 % of the two columns go to the price; a longer price
    // shrinks to fit instead (`price_texts`).
    let cap = (free * 0.55) as i32;
    let price_w = spec_price
        .max(need.ceil() as i32 + 6)
        .min(cap.max(spec_price));
    let name_w = (free as i32 - price_w).max(10);
    (name_w, price_w)
}
