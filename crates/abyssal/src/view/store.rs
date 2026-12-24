// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The game screen's side of the store: the store screen's model from the
//! campaign session and the simulation (stock, prices, deals, sellable
//! items, owned counts, crates), the screen's actions (crates, purchase
//! with immediate or cargo delivery, sale with item removal), the money
//! change sounds and the round-start cargo notification.
//!
//! Rules: docs/specs/store.md §5, §6, §9, §10; round-flow.md §18.1.
//!
//! The store opens from an outpost merchant ([`StoreView::open_from_merchant`],
//! `npc-interactions.md` §4.2) with the merchant's faction as the store's
//! merchant faction (§3.8), and closes when the merchant's wait routine
//! ends (§5.3). Debug: the console command `abyssal.store [store key]`
//! opens a store of the current location without a merchant.

use abyssal_core::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs, SpriteDef};
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::sim::trade::TradeItem;
use abyssal_sim::{EntityId, EntityKind, Simulation};
use abyssal_ui::hud::inventory::{HudTexts, Icon, skill_lines, with_equipment};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::store::{
    CrateRow, StoreAction, StoreModel, StoreRow, StoreScreen, StoreTab, TabModel,
};
use abyssal_ui::{Color, InputEvent, UiDrawList, UiResources, UiSound};
use abyssal_world::session::GameSession;
use abyssal_world::store::{
    ContainerFacts, CrewStats, EffectColor, ItemFacts, ItemPlace, LocationView, Pricing,
    SellableGroup, StoreContent, StoreItem, StoreRecord, Tab, can_buy, effect_text,
    sellable_groups,
};

/// Game texts of the active language (pinned, `texts.md` §3.2).
pub(super) struct Texts(pub(super) TextStore);

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        self.0
            .get_pinned(key)
            .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
    }

    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }

    fn game_opt(&self, key: &str) -> Option<String> {
        self.0.get_pinned(key).map(abyssal_l10n::unescape)
    }
}

impl HudTexts for Texts {
    fn text(&self, tag: &str) -> Option<String> {
        self.0.get_pinned(tag).map(abyssal_l10n::unescape)
    }
}

fn tab_of(t: StoreTab) -> Tab {
    match t {
        StoreTab::Buy => Tab::Buy,
        StoreTab::Sell => Tab::Sell,
        StoreTab::SellSub => Tab::SellSub,
    }
}

/// How often the owned counts and the sub's sellable items are recounted
/// (§9.7).
const RECOUNT: f32 = 1.5;

/// The store of the game screen.
pub struct StoreView {
    screen: StoreScreen,
    texts: Texts,
    content: StoreContent,
    resolver: CaseInsensitiveResolver,
    install_root: Arc<Path>,
    sizes: HashMap<Arc<Path>, Option<[f32; 2]>>,
    icons: HashMap<usize, Option<(Icon, Color)>>,
    /// The active store's key.
    key: Option<String>,
    /// Items of non-player subs when the round started (§6.1 rule 2).
    outpost_items: HashSet<EntityId>,
    items: Vec<TradeItem>,
    recount: f32,
    signature: Option<(u64, i32, u64, String, usize)>,
    scan_revision: u64,
    model: StoreModel,
    location: Option<usize>,
    map: Arc<abyssal_world::map::MapContent>,
    player_subs: Vec<usize>,
    controlled: Option<EntityId>,
    rooms: HashMap<EntityId, String>,
    model_counter: u64,
    /// `ColorReputationNeutral`, `…Low`, `…High`.
    rep_colors: [Color; 3],
    /// The names of what clothes protect from.
    afflictions: Arc<abyssal_content::afflictions::AfflictionPrefabs>,
}

impl StoreView {
    /// A closed store view; `records` are the round's loaded entities.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
        records: &abyssal_sim::World,
        sim: &Simulation,
    ) -> anyhow::Result<Self> {
        let own = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let player = sim.player_subs();
        let rooms = records
            .submarines
            .iter()
            .flat_map(|s| s.entities.iter())
            .filter_map(|e| match &e.kind {
                EntityKind::Hull(h) => Some((e.id, h.room_name.clone())),
                _ => None,
            })
            .collect();
        let outpost_items = records
            .submarines
            .iter()
            .enumerate()
            .filter(|(i, _)| !player.contains(i))
            .flat_map(|(_, s)| s.entities.iter())
            .filter(|e| matches!(e.kind, EntityKind::Item(_)))
            .map(|e| e.id)
            .collect();
        Ok(Self {
            screen: StoreScreen::new(resources, size)?,
            texts: Texts(content.texts.store(&language)),
            content: StoreContent::build(&content.prefabs, &content.outposts, &content.map),
            resolver: CaseInsensitiveResolver::new(),
            install_root: Arc::from(content.install_root.as_path()),
            sizes: HashMap::default(),
            icons: HashMap::default(),
            key: None,
            outpost_items,
            items: Vec::new(),
            recount: 0.0,
            signature: None,
            scan_revision: 0,
            model: StoreModel::default(),
            location: None,
            map: Arc::clone(&content.map),
            player_subs: player,
            controlled: None,
            rooms,
            model_counter: 0,
            afflictions: Arc::clone(&content.characters.afflictions),
            rep_colors: [
                content
                    .styles
                    .color("ColorReputationNeutral")
                    .unwrap_or(Color::rgba(228, 217, 167, 255)),
                content
                    .styles
                    .color("ColorReputationLow")
                    .unwrap_or(Color::rgba(203, 145, 23, 255)),
                content
                    .styles
                    .color("ColorReputationHigh")
                    .unwrap_or(Color::rgba(51, 152, 64, 255)),
            ],
        })
    }

    /// The screen (or its notice) takes the input.
    pub fn blocks_input(&self) -> bool {
        self.screen.blocks_input()
    }

    /// Whether `ev` belongs to the store only (presses, typing, the mouse);
    /// releases still reach the world so nothing stays held.
    pub fn captures(&self, ev: &InputEvent) -> bool {
        self.blocks_input()
            && matches!(
                ev,
                InputEvent::PointerMoved(_)
                    | InputEvent::Wheel(_)
                    | InputEvent::Text(_)
                    | InputEvent::Button { pressed: true, .. }
                    | InputEvent::Key { pressed: true, .. }
            )
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        self.screen.event(ev);
    }

    /// Opens the store with `key` at the current location (§9.1); the
    /// first store of the location when `key` is `None`. Returns an error
    /// text for the console when there is none.
    pub fn open(
        &mut self,
        key: Option<&str>,
        session: Option<&mut GameSession>,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        controlled: Option<EntityId>,
    ) -> Result<String, String> {
        self.controlled = controlled;
        let Some(session) = session else {
            return Err("the store needs a campaign round".to_owned());
        };
        let Some(cur) = session.map.current_location else {
            return Err("no current location".to_owned());
        };
        let Some(loc) = session.map.locations.get(cur) else {
            return Err("no current location".to_owned());
        };
        let records = loc.stores.records();
        let found = match key {
            Some(k) => records.iter().find(|r| r.key.eq_ignore_ascii_case(k)),
            None => records.first(),
        };
        let Some(store) = found else {
            let keys: Vec<&str> = records.iter().map(|r| r.key.as_str()).collect();
            return Err(format!(
                "no such store at {} (stores: {})",
                loc.display_name,
                keys.join(", ")
            ));
        };
        let key = store.key.clone();
        if self.location != Some(cur) {
            self.screen.reset();
            self.location = Some(cur);
        }
        self.key = Some(key.clone());
        self.items = sim.trade_items();
        self.scan_revision += 1;
        self.signature = None;
        self.refresh(session, sim, prefabs);
        self.screen.open(&self.model, &self.texts);
        Ok(key)
    }

    /// Opens the store from a merchant (`npc-interactions.md` §4.2): the
    /// location's store with the merchant's key takes the merchant's
    /// faction (`store.md` §3.8), then opens as [`Self::open`].
    pub fn open_from_merchant(
        &mut self,
        key: &str,
        faction: &str,
        mut session: Option<&mut GameSession>,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        controlled: Option<EntityId>,
    ) -> Result<String, String> {
        if let Some(s) = session.as_deref_mut()
            && let Some(cur) = s.map.current_location
            && let Some(loc) = s.map.locations.get_mut(cur)
            && let Some(r) = loc.stores.get_mut(key)
        {
            r.merchant_faction = faction.trim().to_owned();
        }
        self.open(Some(key), session, sim, prefabs, controlled)
    }

    /// The store screen is open.
    pub fn is_open(&self) -> bool {
        self.screen.is_open()
    }

    /// Closes the store screen (`npc-interactions.md` §5.3).
    pub fn close(&mut self) {
        self.screen.close();
    }

    /// Shows a notice box with an OK button.
    pub fn show_notice(&mut self, text: &str) {
        self.screen.show_notice(text, &self.texts);
    }

    /// One frame: the screen, its actions, the recount (§9.7) and the
    /// round-start cargo notification. Returns the UI sounds.
    pub fn update(
        &mut self,
        dt: f32,
        session: Option<&mut GameSession>,
        sim: &mut Simulation,
        prefabs: &MapPrefabs,
        controlled: Option<EntityId>,
    ) -> Vec<UiSound> {
        self.controlled = controlled;
        let Some(session) = session else {
            return Vec::new();
        };
        // §5.6 step 4: the cargo notification after the round-start
        // delivery.
        if let Some(d) = session.trade.last_delivery.take()
            && d.notify
        {
            let room = d
                .room
                .and_then(|h| self.room_name(sim, h))
                .unwrap_or_default();
            let text = self
                .texts
                .game("CargoSpawnNotification")
                .replace("[roomname]", &room);
            self.screen.show_notice(&text, &self.texts);
        }
        if !self.screen.is_open() {
            return self.screen.update(dt, &self.model, &self.texts).sounds;
        }
        self.recount -= dt;
        if self.recount <= 0.0 {
            self.recount = RECOUNT;
            let items = sim.trade_items();
            if items != self.items {
                self.items = items;
                self.scan_revision += 1;
            }
        }
        self.refresh(session, sim, prefabs);
        let out = self.screen.update(dt, &self.model, &self.texts);
        let mut sounds = out.sounds;
        for a in out.actions {
            self.apply(a, session, sim, controlled, &mut sounds);
        }
        sounds
    }

    /// Texts of the rows that do not fit (tests).
    #[cfg(test)]
    pub(super) fn layout_problems(&self) -> Vec<String> {
        self.screen.layout_problems()
    }

    /// Draws the screen or the notice.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.screen.draw(list);
    }

    fn room_name(&self, _sim: &Simulation, hull: EntityId) -> Option<String> {
        let raw = self.rooms.get(&hull)?;
        Some(self.texts.game_opt(raw).unwrap_or_else(|| raw.clone()))
    }

    // ---- actions ---------------------------------------------------------------------------

    #[allow(clippy::too_many_lines)]
    fn apply(
        &mut self,
        action: StoreAction,
        session: &mut GameSession,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
        sounds: &mut Vec<UiSound>,
    ) {
        let Some(key) = self.key.clone() else { return };
        let Some(cur) = session.map.current_location else {
            return;
        };
        match action {
            StoreAction::Change { tab, item, delta } => {
                let limit = match tab {
                    StoreTab::Buy => {
                        let stores = &session.map.locations[cur].stores;
                        session.trade.buy_availability(stores, &key, &item)
                    }
                    t => self
                        .groups(t, session)
                        .iter()
                        .find(|g| g.item.eq_ignore_ascii_case(&item))
                        .map_or(0, |g| g.ids.len() as i32),
                };
                session
                    .trade
                    .change_crate(&key, tab_of(tab), &item, delta, limit);
            }
            StoreAction::Clear(tab) => session.trade.clear_crate(&key, tab_of(tab)),
            StoreAction::Purchase { immediate } => {
                let buyer = controlled
                    .and_then(|c| sim.character_info(c))
                    .map_or(0, |i| i.identity_hash());
                let crew = CrewStats::of(sim);
                // Items a talent of the crew opens the store for (§5.1).
                let content = &self.content;
                let members = sim.crew_members();
                let unlocked = |id: &str| {
                    let item = content.item(id);
                    let open =
                        |c: &EntityId| item.is_some_and(|i| sim.has_store_access(*c, &i.tags));
                    members.iter().any(open)
                };
                let factions =
                    abyssal_world::store::campaign::factions(session.campaign(), &self.map);
                let shop = session.settings().shop_price_multiplier;
                let mut bank = session.campaign().map_or(0, |c| c.wallet.balance);
                let loc = &mut session.map.locations[cur];
                let settings = self.content.settings_for(&loc.location_type).clone();
                let view = LocationView {
                    settings: &settings,
                    type_keys: self.content.keys_for(&loc.location_type),
                    difficulty: loc.level.as_ref().map_or(0.0, |l| l.difficulty),
                    faction: loc.faction.as_deref(),
                    secondary_faction: loc.secondary_faction.as_deref(),
                    steps_since_visited: loc.world_steps_since_visited,
                    extra_specials: crew.extra_special_sales(),
                    own_outpost: loc.outpost.as_ref().is_some_and(|o| o.player_owned),
                };
                let pricing = Pricing {
                    settings: &settings,
                    factions: &factions,
                    location_faction: loc.faction.as_deref(),
                    shop_multiplier: shop,
                    crew: &crew,
                };
                let out = session.trade.purchase(
                    &key,
                    &mut loc.stores,
                    &view,
                    &self.content,
                    &pricing,
                    immediate,
                    buyer,
                    &unlocked,
                    &mut bank,
                );
                if let Some(c) = session.campaign_mut() {
                    c.wallet.set_balance(bank);
                }
                if let Some(out) = out {
                    for change in &out.money {
                        abyssal_world::home_harbor::outpost::money_spent(
                            &mut session.map,
                            &self.map,
                            -change.0,
                        );
                    }
                    if !out.money.is_empty() {
                        // round-flow §18.1: one merged message, one sound.
                        sounds.push(UiSound::UiMessage);
                    }
                    for (item, qty, _) in out.immediate {
                        match controlled {
                            Some(c) => {
                                let main = sim.player_subs().first().copied().unwrap_or(0);
                                for id in sim.deliver_to_character(c, &item, qty) {
                                    sim.initialize_bought_card(id, c, main);
                                }
                            }
                            None => {
                                tracing::error!(
                                    "immediate delivery without a controlled character: \"{item}\" goes to the sub"
                                );
                                if let Some(&main) = sim.player_subs().first() {
                                    sim.deliver_cargo(main, &[(item, qty)]);
                                }
                            }
                        }
                    }
                    self.items = sim.trade_items();
                    self.scan_revision += 1;
                }
            }
            StoreAction::Sell(tab) => {
                let groups = self.groups(tab, session);
                let crew = CrewStats::of(sim);
                let factions =
                    abyssal_world::store::campaign::factions(session.campaign(), &self.map);
                let shop = session.settings().shop_price_multiplier;
                let mut bank = session.campaign().map_or(0, |c| c.wallet.balance);
                let loc = &mut session.map.locations[cur];
                let settings = self.content.settings_for(&loc.location_type).clone();
                let pricing = Pricing {
                    settings: &settings,
                    factions: &factions,
                    location_faction: loc.faction.as_deref(),
                    shop_multiplier: shop,
                    crew: &crew,
                };
                let out = session.trade.sell(
                    &key,
                    tab_of(tab),
                    &mut loc.stores,
                    &self.content,
                    &pricing,
                    &groups,
                    &mut bank,
                );
                if let Some(c) = session.campaign_mut() {
                    c.wallet.set_balance(bank);
                }
                if let Some(out) = out {
                    if !out.money.is_empty() {
                        sounds.push(UiSound::UiMessage);
                    }
                    // Single player: the sold items leave the game now.
                    for id in out.removed {
                        sim.remove_item(id);
                    }
                    self.items = sim.trade_items();
                    self.scan_revision += 1;
                }
            }
            StoreAction::TabChanged(_) => {}
            StoreAction::Closed => {
                self.key = None;
            }
        }
    }
}

/// Round half to even (the reputation requirement check, §9.4).
fn round_even(v: f32) -> i32 {
    v.round_ties_even() as i32
}

/// The price info's reputation requirement checked by a row (§9.4): the
/// pricing faction if required, else the first required location faction,
/// else none.
fn requirement<'a>(
    item: &'a StoreItem,
    store: &StoreRecord,
    pricing_faction: Option<&str>,
    view: &LocationView<'_>,
) -> Option<(&'a str, f32)> {
    let info = item.price_info(store.price_key(&item.identifier))?;
    if info.reputation.is_empty() {
        return None;
    }
    let find = |f: &str| {
        info.reputation
            .iter()
            .find(|(r, _)| r.eq_ignore_ascii_case(f))
            .map(|(r, v)| (r.as_str(), *v))
    };
    if let Some(r) = pricing_faction.and_then(find) {
        return Some(r);
    }
    info.reputation
        .iter()
        .find(|(r, _)| {
            view.faction.is_some_and(|f| f.eq_ignore_ascii_case(r))
                || view
                    .secondary_faction
                    .is_some_and(|f| f.eq_ignore_ascii_case(r))
        })
        .map(|(r, v)| (r.as_str(), *v))
}

/// Name, icon and base tooltip of an item.
type Described = (String, Option<(Icon, Color)>, String);

/// Owned counts of one prefab (§9.4).
#[derive(Debug, Clone, Copy, Default)]
struct Owned {
    total: i32,
    /// Owned items above 5 % condition.
    non_empty: i32,
}

impl StoreView {
    /// The facts of the sell rules for a tab's items (§6.2/§6.3).
    fn facts(&self, tab: StoreTab) -> Vec<ItemFacts> {
        let eq = abyssal_world::store::EQUIPMENT_SLOTS;
        self.items
            .iter()
            .filter_map(|t| {
                let place = match tab {
                    StoreTab::Sell => {
                        if t.character.is_none() || t.character != self.controlled {
                            return None;
                        }
                        ItemPlace::Character {
                            slots: t.slots,
                            allowed: t.allowed_slots.clone(),
                        }
                    }
                    StoreTab::SellSub => {
                        if t.character.is_some()
                            || !t.sub.is_some_and(|s| self.player_subs.contains(&s))
                        {
                            return None;
                        }
                        ItemPlace::Sub {
                            attached: t.attached,
                            connected_wire: t.connected_wire,
                            interactable: t.interactable,
                        }
                    }
                    StoreTab::Buy => return None,
                };
                Some(ItemFacts {
                    id: t.id,
                    item: t.prefab.clone(),
                    condition_percent: t.condition_percent,
                    disallow_selling: false,
                    spawned_in_non_player: self.outpost_items.contains(&t.id)
                        || t.placed_non_player,
                    allow_selling_spawned: false,
                    containers: t
                        .containers
                        .iter()
                        .map(|c| ContainerFacts {
                            draws_inventory: c.draws_inventory,
                            accessible: c.accessible,
                            dont_sell: c.dont_sell,
                            interactable: c.interactable,
                            in_equipment_slot: c.character_slots & eq != 0,
                        })
                        .collect(),
                    contents: t.contents.clone(),
                    removes_contents_on_deconstruct: t.removes_contents_on_deconstruct,
                    place,
                })
            })
            .collect()
    }

    /// The sellable item groups of a sell tab.
    fn groups(&self, tab: StoreTab, session: &GameSession) -> Vec<SellableGroup> {
        let facts = self.facts(tab);
        let trade = &session.trade;
        sellable_groups(
            &facts,
            tab == StoreTab::SellSub,
            &self.content,
            &|id| trade.is_sold(id),
            false,
        )
    }

    /// Owned counts per prefab (lower-case identifier): the player subs'
    /// loose and contained items and the crew's inventories (§9.4).
    fn owned(&self, crew: &[EntityId]) -> HashMap<String, Owned> {
        let mut out: HashMap<String, Owned> = HashMap::default();
        for t in &self.items {
            let counts = match t.character {
                Some(c) => crew.contains(&c),
                None => {
                    t.sub.is_some_and(|s| self.player_subs.contains(&s))
                        && !t.attached
                        && !t.connected_wire
                        && t.interactable
                        && t.containers.iter().all(|c| c.interactable)
                }
            };
            if !counts {
                continue;
            }
            let o = out.entry(t.prefab.to_ascii_lowercase()).or_default();
            o.total += 1;
            if t.condition_percent > 5.0 {
                o.non_empty += 1;
            }
        }
        out
    }

    fn icon(&mut self, sprite: &SpriteDef) -> Option<Icon> {
        let texture = match &sprite.texture {
            Some(t) => Arc::clone(t),
            None => Arc::from(
                self.resolver
                    .resolve(&self.install_root.join(&sprite.texture_raw))?
                    .path
                    .as_path(),
            ),
        };
        let [x, y, mut w, mut h] = sprite.source;
        if w <= 0.0 || h <= 0.0 {
            let size = *self.sizes.entry(Arc::clone(&texture)).or_insert_with(|| {
                image::image_dimensions(texture.as_ref())
                    .ok()
                    .map(|(w, h)| [w as f32, h as f32])
            });
            let [tw, th] = size?;
            if w <= 0.0 {
                w = tw;
            }
            if h <= 0.0 {
                h = th;
            }
        }
        Some(Icon {
            texture,
            source: [x, y, w, h],
            origin: sprite.origin,
        })
    }

    /// The inventory icon (or sprite) of a prefab and its colour.
    fn item_icon(&mut self, prefab: usize, p: &ItemPrefab) -> Option<(Icon, Color)> {
        if let Some(cached) = self.icons.get(&prefab) {
            return cached.clone();
        }
        let bytes = |c: [u8; 4]| Color::rgba(c[0], c[1], c[2], c[3]);
        let icon = match &p.inventory_ui.icon {
            Some(icon) => self
                .icon(icon)
                .map(|i| (i, bytes(p.inventory_ui.icon_color))),
            None => p
                .sprite
                .clone()
                .and_then(|s| self.icon(&s).map(|i| (i, bytes(p.sprite_color)))),
        };
        self.icons.insert(prefab, icon.clone());
        icon
    }

    /// Names, icons and base tooltips of items (cached per refresh).
    fn describe(
        &mut self,
        ids: &[String],
        prefabs: &MapPrefabs,
        sim: &Simulation,
    ) -> HashMap<String, Described> {
        let mut out = HashMap::default();
        for id in ids {
            let key = id.to_ascii_lowercase();
            if out.contains_key(&key) {
                continue;
            }
            let Some(item) = self.content.item(id) else {
                continue;
            };
            let prefab = item.prefab;
            let Some(p) = prefabs.items.get(prefab) else {
                continue;
            };
            let name = super::inventory::item_name(p, &self.texts);
            let icon = self.item_icon(prefab, p);
            let about = super::inventory::prefab_tooltip(p, &self.texts);
            let lines = super::inventory::equipment_lines(p, &self.afflictions, &self.texts);
            let mut tip = with_equipment(&about, &lines);
            let hints = super::inventory::skill_hints(p, sim, &self.texts);
            tip.push_str(&skill_lines(&hints, &self.texts));
            out.insert(key, (name, icon, tip));
        }
        out
    }

    /// Rebuilds the model when anything it shows changed.
    #[allow(clippy::too_many_lines)]
    fn refresh(&mut self, session: &GameSession, sim: &Simulation, prefabs: &MapPrefabs) {
        let Some(key) = self.key.clone() else {
            return;
        };
        let bank = session.campaign().map_or(0, |c| c.wallet.balance);
        let cur = session.map.current_location.unwrap_or(usize::MAX);
        let signature = (
            session.trade.revision,
            bank,
            self.scan_revision,
            key.clone(),
            cur,
        );
        if self.signature.as_ref() == Some(&signature) {
            return;
        }
        self.signature = Some(signature);
        self.model_counter += 1;
        let mut model = StoreModel {
            revision: self.model_counter,
            bank,
            categories: self.content.buyable_categories,
            ..StoreModel::default()
        };
        let Some(loc) = session.map.locations.get(cur) else {
            self.model = model;
            return;
        };
        model.location = loc.display_name.clone();
        let Some(store) = loc.stores.get(&key).cloned() else {
            tracing::error!("store \"{key}\" is not at the current location");
            self.model = model;
            return;
        };
        let trade = &session.trade;
        let sell_groups = [
            self.groups(StoreTab::Sell, session),
            self.groups(StoreTab::SellSub, session),
        ];
        // Every item a row may show.
        let mut ids: Vec<String> = store.stock.iter().map(|e| e.item.clone()).collect();
        ids.extend(store.daily_specials.iter().cloned());
        ids.extend(store.requested_goods.iter().cloned());
        for g in sell_groups.iter().flatten() {
            ids.push(g.item.clone());
        }
        for tab in [Tab::Buy, Tab::Sell, Tab::SellSub] {
            ids.extend(trade.crate_lines(&key, tab).iter().map(|l| l.item.clone()));
        }
        let described = self.describe(&ids, prefabs, sim);
        let t = &self.texts;
        model.active = true;
        let name_key = match abyssal_world::store::own_shop::is(&store) {
            true => "dwellerjob.storekeeper".to_owned(),
            false => abyssal_world::store::display_name_key(&key, |k| t.game_opt(k).is_some()),
        };
        model.title = t.game(&name_key);
        model.store_balance = store.balance;
        model.deals_info = t.game("campaignstore.dailyspecials.info").replace(
            "[worldsteps]",
            &(3 - store.steps_since_specials_updated).max(0).to_string(),
        );
        let crew_ids = sim.crew_members();
        let crew = CrewStats::of(sim);
        let factions = abyssal_world::store::campaign::factions(session.campaign(), &self.map);
        let settings = self.content.settings_for(&loc.location_type).clone();
        let view = LocationView {
            settings: &settings,
            type_keys: self.content.keys_for(&loc.location_type),
            difficulty: loc.level.as_ref().map_or(0.0, |l| l.difficulty),
            faction: loc.faction.as_deref(),
            secondary_faction: loc.secondary_faction.as_deref(),
            steps_since_visited: loc.world_steps_since_visited,
            extra_specials: crew.extra_special_sales(),
            own_outpost: loc.outpost.as_ref().is_some_and(|o| o.player_owned),
        };
        let pricing = Pricing {
            settings: &settings,
            factions: &factions,
            location_faction: loc.faction.as_deref(),
            shop_multiplier: session.settings().shop_price_multiplier,
            crew: &crew,
        };
        let pricing_faction = pricing.pricing_faction(&store).map(str::to_owned);
        let owned = self.owned(&crew_ids);
        let colors = self.rep_colors;
        let color = |c: EffectColor| match c {
            EffectColor::Neutral => colors[0],
            EffectColor::Low => colors[1],
            EffectColor::High => colors[2],
        };
        let owned_text = |item: &StoreItem| -> (String, String) {
            let o = owned
                .get(&item.identifier.to_ascii_lowercase())
                .copied()
                .unwrap_or_default();
            let total = o.total + trade.cargo_quantity(&key, &item.identifier);
            if total == 0 {
                return (String::new(), String::new());
            }
            let non_empty_mode = item
                .price_info(store.price_key(&item.identifier))
                .is_some_and(|i| i.display_non_empty)
                && o.non_empty < o.total;
            if non_empty_mode {
                let label = t
                    .game("campaignstore.ownedspecific")
                    .replace("[nonempty]", &o.non_empty.to_string())
                    .replace("[total]", &total.to_string());
                let tip = format!(
                    "{}\n{}",
                    t.game("campaignstore.ownednonempty")
                        .replace("[amount]", &o.non_empty.to_string()),
                    t.game("campaignstore.ownedtotal")
                        .replace("[amount]", &total.to_string())
                );
                (label, tip)
            } else {
                let label = t
                    .game("campaignstore.owned")
                    .replace("[amount]", &total.to_string());
                (label.clone(), label)
            }
        };
        let rep_line = |item: &StoreItem| -> (i32, String) {
            let Some((faction, min)) = requirement(item, &store, pricing_faction.as_deref(), &view)
            else {
                return (0, String::new());
            };
            let met = factions
                .iter()
                .find(|f| f.identifier.eq_ignore_ascii_case(faction))
                .is_some_and(|f| round_even(f.value) as f32 >= min);
            let line = t
                .game("campaignstore.reputationrequired")
                .replace("[amount]", &(min as i32).to_string())
                .replace("[faction]", &t.game(&format!("faction.{faction}")));
            let c = if met { "gui.Green" } else { "gui.Orange" };
            (
                if met { 0 } else { min as i32 },
                format!("‖color:{c}‖{line}‖end‖"),
            )
        };
        // (name, icon, tooltip, owned label, locked value) of an item.
        let row_parts = |item: &StoreItem| {
            let (name, icon, mut tip) = described
                .get(&item.identifier.to_ascii_lowercase())
                .cloned()
                .unwrap_or_else(|| (item.identifier.clone(), None, item.identifier.clone()));
            let (owned_label, owned_tip) = owned_text(item);
            if !owned_tip.is_empty() {
                tip.push_str("\n\n");
                tip.push_str(&owned_tip);
            }
            let (locked, line) = rep_line(item);
            if !line.is_empty() {
                tip.push_str("\n\n");
                tip.push_str(&line);
            }
            (name, icon, tip, owned_label, locked)
        };
        let content = &self.content;
        // Buy tab.
        let mut buy = TabModel::default();
        let buyable = |item: &StoreItem| {
            can_buy(item, store.price_key(&item.identifier), &view)
                && (!item
                    .prices
                    .default
                    .as_ref()
                    .is_some_and(|d| d.requires_unlock)
                    || self
                        .controlled
                        .is_some_and(|c| sim.has_store_access(c, &item.tags)))
        };
        let shown = |item: &StoreItem| {
            (trade.buy_availability(&loc.stores, &key, &item.identifier)
                - trade.crate_quantity(&key, Tab::Buy, &item.identifier))
            .max(0)
        };
        for entry in &store.stock {
            let Some(item) = content.item(&entry.item) else {
                continue;
            };
            if !buyable(item) {
                continue;
            }
            buy.categories |= item.categories;
            let (name, icon, tooltip, owned, locked) = row_parts(item);
            buy.rows.push(StoreRow {
                item: item.identifier.clone(),
                name,
                icon,
                price: pricing.buy_price(&store, item, true),
                undiscounted: None,
                quantity: shown(item),
                owned,
                tooltip,
                deal: false,
                categories: item.categories,
                permitted: true,
                locked,
            });
        }
        for special in &store.daily_specials {
            let Some(item) = content.item(special) else {
                continue;
            };
            if !buyable(item) {
                continue;
            }
            let (name, icon, tooltip, owned, locked) = row_parts(item);
            buy.deals.push(StoreRow {
                item: item.identifier.clone(),
                name,
                icon,
                price: pricing.buy_price(&store, item, true),
                undiscounted: Some(pricing.buy_price(&store, item, false)),
                quantity: shown(item),
                owned,
                tooltip,
                deal: true,
                categories: item.categories,
                permitted: true,
                locked,
            });
        }
        for line in trade.crate_lines(&key, Tab::Buy) {
            let Some(item) = content.item(&line.item) else {
                continue;
            };
            let (name, icon, tooltip, owned, _) = row_parts(item);
            buy.crate_rows.push(CrateRow {
                item: item.identifier.clone(),
                name,
                icon,
                price: pricing.buy_price(&store, item, true),
                quantity: line.quantity,
                max: trade
                    .buy_availability(&loc.stores, &key, &item.identifier)
                    .min(abyssal_world::store::MAX_CRATE_QUANTITY),
                owned,
                categories: item.categories,
                tooltip,
                deal: store.is_special(&item.identifier),
            });
        }
        buy.total = trade.crate_total(&key, Tab::Buy, &loc.stores, content, &pricing);
        buy.affordable = bank >= buy.total;
        let (r, c) = pricing.reputation_effect(&store, true);
        buy.reputation = (effect_text(r), color(c));
        // Sell tabs.
        let mut sells = [TabModel::default(), TabModel::default()];
        for (k, tab) in [StoreTab::Sell, StoreTab::SellSub].into_iter().enumerate() {
            let m = &mut sells[k];
            let groups = &sell_groups[k];
            let wtab = tab_of(tab);
            let count = |id: &str| {
                groups
                    .iter()
                    .find(|g| g.item.eq_ignore_ascii_case(id))
                    .map_or(0, |g| g.ids.len() as i32)
            };
            let left = |id: &str| (count(id) - trade.crate_quantity(&key, wtab, id)).max(0);
            for g in groups {
                let Some(item) = content.item(&g.item) else {
                    continue;
                };
                m.categories |= item.categories;
                let (name, icon, tooltip, owned, _) = row_parts(item);
                m.rows.push(StoreRow {
                    item: item.identifier.clone(),
                    name,
                    icon,
                    price: pricing.sell_price(&store, item, true),
                    undiscounted: None,
                    quantity: left(&item.identifier),
                    owned,
                    tooltip,
                    deal: false,
                    categories: item.categories,
                    permitted: true,
                    locked: 0,
                });
            }
            for req in &store.requested_goods {
                let Some(item) = content.item(req) else {
                    continue;
                };
                let (name, icon, tooltip, owned, _) = row_parts(item);
                m.deals.push(StoreRow {
                    item: item.identifier.clone(),
                    name,
                    icon,
                    price: pricing.sell_price(&store, item, true),
                    undiscounted: Some(pricing.sell_price(&store, item, false)),
                    quantity: left(&item.identifier),
                    owned,
                    tooltip,
                    deal: true,
                    categories: item.categories,
                    permitted: true,
                    locked: 0,
                });
            }
            for line in trade.crate_lines(&key, wtab) {
                let Some(item) = content.item(&line.item) else {
                    continue;
                };
                let (name, icon, tooltip, owned, _) = row_parts(item);
                m.crate_rows.push(CrateRow {
                    item: item.identifier.clone(),
                    name,
                    icon,
                    price: pricing.sell_price(&store, item, true),
                    quantity: line.quantity,
                    max: count(&item.identifier),
                    owned,
                    categories: item.categories,
                    tooltip,
                    deal: store.is_requested(&item.identifier),
                });
            }
            m.total = trade.crate_total(&key, wtab, &loc.stores, content, &pricing);
            m.affordable = m.total <= store.balance;
            let (r, c) = pricing.reputation_effect(&store, false);
            m.reputation = (effect_text(r), color(c));
        }
        let [sell, sell_sub] = sells;
        model.tabs = [buy, sell, sell_sub];
        self.model = model;
    }
}
