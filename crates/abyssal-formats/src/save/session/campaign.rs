// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign element and its campaign-wide children.
//! Rules: `docs/specs/save-format.md` §5.2–§5.8, §5.10–§5.15, §9.3, §12.5;
//! multiplayer campaigns: `docs/specs/net-campaign.md` §15.1.

use abyssal_config::CampaignSettings;
use abyssal_xml::RawElement;
use abyssal_xml::format::float_s;

use super::character::{CharacterInfo, Crew, Health, Inventory};
use super::record::{self, Ctx, Out, Source};
use super::{ContentIndex, SessionError};

/// Largest money value: half the largest 32-bit int, rounded down (§5.14).
// Matches original behaviour: the wallet clamp.
pub const MAX_MONEY: i32 = 1_073_741_823;

/// Which campaign an element holds; its name in the file decides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CampaignKind {
    /// `SinglePlayerCampaign` (legacy `gamemode`).
    #[default]
    SinglePlayer,
    /// `MultiPlayerCampaign` (`net-campaign.md` §15.1).
    MultiPlayer,
}

/// The children of a campaign element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Settings,
    Stats,
    Traitors,
    Events,
    EventLog,
    Recipe,
    Creatures,
    Crew,
    Metadata,
    Map,
    Cargo,
    Upgrades,
    Wallet,
}

// Each kind has its own write order (§5.2; `net-campaign.md` §15.1).
const SINGLE_ORDER: &[Part] = &[
    Part::Settings,
    Part::Stats,
    Part::Events,
    Part::EventLog,
    Part::Recipe,
    Part::Creatures,
    Part::Crew,
    Part::Metadata,
    Part::Map,
    Part::Cargo,
    Part::Upgrades,
    Part::Wallet,
];
const MULTI_ORDER: &[Part] = &[
    Part::Settings,
    Part::Stats,
    Part::Traitors,
    Part::Wallet,
    Part::Events,
    Part::EventLog,
    Part::Recipe,
    Part::Metadata,
    Part::Map,
    Part::Cargo,
    Part::Upgrades,
    Part::Creatures,
    Part::Crew,
];

impl CampaignKind {
    /// The element's name.
    #[must_use]
    pub fn element(self) -> &'static str {
        match self {
            Self::SinglePlayer => "SinglePlayerCampaign",
            Self::MultiPlayer => "MultiPlayerCampaign",
        }
    }

    /// The kind of a child of the root, `None` for anything but a campaign.
    pub(super) fn of(el: &RawElement) -> Option<Self> {
        if el.is("SinglePlayerCampaign") || el.is("gamemode") {
            Some(Self::SinglePlayer)
        } else if el.is("MultiPlayerCampaign") {
            Some(Self::MultiPlayer)
        } else {
            None
        }
    }

    /// The element with the crew.
    fn crew_element(self) -> &'static str {
        match self {
            Self::SinglePlayer => "crew",
            Self::MultiPlayer => "bots",
        }
    }

    fn order(self) -> &'static [Part] {
        match self {
            Self::SinglePlayer => SINGLE_ORDER,
            Self::MultiPlayer => MULTI_ORDER,
        }
    }

    /// The place of a part in the write order; `None` if this kind has no such part.
    fn rank(self, part: Part) -> Option<u8> {
        let at = self.order().iter().position(|p| *p == part)?;
        u8::try_from(at).ok()
    }

    /// The part a child holds, as its place in the write order.
    fn classify(self, el: &RawElement) -> Option<u8> {
        let n = el.name().to_ascii_lowercase();
        let part = match n.as_str() {
            "campaignsettings" => Part::Settings,
            "stats" => Part::Stats,
            "traitormanager" => Part::Traitors,
            "eventmanager" => Part::Events,
            "eventlog" => Part::EventLog,
            "unlockedrecipe" => Part::Recipe,
            "creatures" | "pets" => Part::Creatures,
            "metadata" => Part::Metadata,
            "map" => Part::Map,
            "cargo" => Part::Cargo,
            "upgrademanager" | "pendingupgrades" => Part::Upgrades,
            "wallet" => Part::Wallet,
            name if name == self.crew_element() => Part::Crew,
            _ => return None,
        };
        self.rank(part)
    }
}

/// An element Abyssal writes back exactly as it was read.
#[derive(Debug, Clone, PartialEq)]
pub struct Opaque {
    /// The whole element.
    pub element: RawElement,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// The campaign element (§5.2; in a multiplayer save `net-campaign.md` §15.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Campaign {
    /// Which campaign it is.
    pub kind: CampaignKind,
    /// `purchasedlostshuttles`.
    pub purchased_lost_shuttles: bool,
    /// `purchasedhullrepairs`.
    pub purchased_hull_repairs: bool,
    /// `purchaseditemrepairs`.
    pub purchased_item_repairs: bool,
    /// `cheatsenabled`.
    pub cheats_enabled: bool,
    /// `campaignsettings` (§5.3).
    pub settings: SettingsRecord,
    /// `stats` (§5.4).
    pub stats: Stats,
    /// `eventmanager` (§5.5).
    pub event_manager: EventManager,
    /// `eventlog` (§5.6).
    pub event_log: EventLog,
    /// `unlockedrecipe` elements (§5.7).
    pub unlocked_recipes: Vec<UnlockedRecipe>,
    /// `creatures` (legacy `pets`, §5.8).
    pub creatures: Creatures,
    /// `crew` (§5.9).
    pub crew: Crew,
    /// `Metadata` (§5.10).
    pub metadata: Metadata,
    /// `map`, opaque (§5.11).
    pub map: MapData,
    /// `cargo` (§5.12).
    pub cargo: Cargo,
    /// `upgrademanager` (§5.13).
    pub upgrades: UpgradeManager,
    /// `Wallet` (§5.14); the bank of a multiplayer campaign.
    pub wallet: Wallet,
    /// `TraitorManager`: what the original's server remembers of earlier
    /// traitors. Only in a multiplayer campaign.
    pub traitors: Option<Opaque>,
    /// Source form: unknown attributes and children (plugin data, §5.15).
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Campaign {
    /// An empty multiplayer campaign as a server begins it.
    #[must_use]
    pub fn multiplayer() -> Self {
        let mut traitors = RawElement::new("TraitorManager");
        traitors.set_attr("version", super::TARGET_VERSION.to_string());
        Self {
            kind: CampaignKind::MultiPlayer,
            traitors: Some(Opaque {
                element: traitors,
                slot: None,
            }),
            ..Self::default()
        }
    }

    pub(super) fn parse(
        ctx: &mut Ctx,
        el: RawElement,
        slot: usize,
        kind: CampaignKind,
    ) -> Result<Self, SessionError> {
        ctx.enter(kind.element().to_owned());
        let mut c = Self {
            kind,
            purchased_lost_shuttles: record::boolean(ctx, &el, "purchasedlostshuttles", false),
            purchased_hull_repairs: record::boolean(ctx, &el, "purchasedhullrepairs", false),
            purchased_item_repairs: record::boolean(ctx, &el, "purchaseditemrepairs", false),
            cheats_enabled: record::boolean(ctx, &el, "cheatsenabled", false),
            settings: SettingsRecord::default(),
            stats: Stats::default(),
            event_manager: EventManager::default(),
            event_log: EventLog::default(),
            unlocked_recipes: Vec::new(),
            creatures: Creatures::default(),
            crew: Crew::default(),
            metadata: Metadata::default(),
            map: MapData::default(),
            cargo: Cargo::default(),
            upgrades: UpgradeManager::default(),
            wallet: Wallet::default(),
            traitors: None,
            source: Source::default(),
            slot: Some(slot),
        };
        // Legacy (§9.3): money before wallets; a Wallet element overrides it.
        let legacy_money = record::int(ctx, &el, "money", 0);
        let (source, cuts) = record::split(el, |child| kind.classify(child));
        c.source = source;
        let mut seen: Vec<Part> = Vec::new();
        let mut has_map = false;
        let mut has_wallet = false;
        for cut in cuts {
            let Some(&part) = kind.order().get(usize::from(cut.rank)) else {
                continue;
            };
            if part != Part::Recipe && seen.contains(&part) {
                ctx.warn(format!(
                    "duplicate {} element; the last one is used",
                    cut.el.name()
                ));
            }
            seen.push(part);
            let slot = Some(cut.slot);
            match part {
                Part::Settings => c.settings = SettingsRecord::parse(cut.el, slot),
                Part::Stats => c.stats = Stats::parse(ctx, cut.el, slot),
                Part::Events => c.event_manager = EventManager::parse(cut.el, slot),
                Part::EventLog => c.event_log = EventLog::parse(ctx, cut.el, slot),
                Part::Recipe => {
                    if let Some(r) = UnlockedRecipe::parse(ctx, cut.el, slot) {
                        c.unlocked_recipes.push(r);
                    }
                }
                Part::Creatures => c.creatures = Creatures::parse(ctx, cut.el, slot)?,
                Part::Crew => c.crew = Crew::parse(ctx, cut.el, slot, kind.crew_element())?,
                Part::Traitors => {
                    c.traitors = Some(Opaque {
                        element: cut.el,
                        slot,
                    });
                }
                Part::Metadata => c.metadata = Metadata::parse(ctx, cut.el, slot),
                Part::Map => {
                    has_map = true;
                    c.map = MapData {
                        element: cut.el,
                        slot,
                    };
                }
                Part::Cargo => c.cargo = Cargo::parse(ctx, cut.el, slot),
                Part::Upgrades => c.upgrades = UpgradeManager::parse(ctx, cut.el, slot),
                Part::Wallet => {
                    has_wallet = true;
                    c.wallet = Wallet::parse(ctx, cut.el, slot);
                }
            }
        }
        if !has_map {
            return Err(SessionError::NoMap);
        }
        if legacy_money > 0 && !has_wallet {
            c.wallet.balance = legacy_money.clamp(0, MAX_MONEY);
        }
        ctx.leave();
        Ok(c)
    }

    pub(super) fn resolve(&mut self, ctx: &mut Ctx, content: &dyn ContentIndex) {
        ctx.enter(self.kind.element().to_owned());
        let crew = self.kind.crew_element();
        for (i, ch) in self.crew.characters.iter_mut().enumerate() {
            ctx.enter(format!("{crew}/Character[{i}]"));
            ch.resolve(ctx, content);
            ctx.leave();
        }
        for (i, cr) in self.creatures.list.iter_mut().enumerate() {
            ctx.enter(format!("creatures/creature[{i}]"));
            if !content.has_species(&cr.species_name) {
                ctx.warn(format!("unknown species {:?}; kept", cr.species_name));
            }
            if let Some(info) = &mut cr.character_info {
                info.resolve(ctx, content);
            }
            if let Some(h) = &mut cr.health {
                h.resolve(ctx, content);
            }
            if let Some(inv) = &mut cr.inventory {
                inv.resolve(ctx, content);
            }
            ctx.leave();
        }
        for item in &self.cargo.items {
            if !content.has_item(&item.id) {
                ctx.warn(format!("cargo: unknown item {:?}; kept", item.id));
            }
        }
        for u in &self.upgrades.pending {
            if !content.has_upgrade(&u.category, &u.prefab) {
                ctx.warn(format!(
                    "pending upgrade {:?}/{:?} not found; kept",
                    u.category, u.prefab
                ));
            }
        }
        for e in &self.metadata.entries {
            if let MetaValue::Other { type_name, .. } = &e.value {
                ctx.warn(format!(
                    "metadata {:?}: unknown type {type_name:?}; kept",
                    e.key
                ));
            }
        }
        ctx.leave();
    }

    pub(super) fn write(&self) -> (Option<usize>, RawElement) {
        let multiplayer = self.kind == CampaignKind::MultiPlayer;
        // A part this kind does not have is not written at all, see below.
        let rank = |part| self.kind.rank(part).unwrap_or(u8::MAX);
        let mut out = Out::new(&self.source, self.kind.element());
        out.bool_x("purchasedlostshuttles", self.purchased_lost_shuttles);
        out.bool_x("purchasedhullrepairs", self.purchased_hull_repairs);
        out.bool_x("purchaseditemrepairs", self.purchased_item_repairs);
        out.bool_x("cheatsenabled", self.cheats_enabled);
        out.remove("money");
        out.child(
            rank(Part::Settings),
            self.settings.slot,
            self.settings.write(),
        );
        out.child(rank(Part::Stats), self.stats.slot, self.stats.write());
        out.child(
            rank(Part::Events),
            self.event_manager.slot,
            self.event_manager.write(),
        );
        out.child(
            rank(Part::EventLog),
            self.event_log.slot,
            self.event_log.write(),
        );
        for r in &self.unlocked_recipes {
            out.child(rank(Part::Recipe), r.slot, r.write());
        }
        // The original's server leaves the element out until there are some.
        if !multiplayer || self.creatures.slot.is_some() || !self.creatures.list.is_empty() {
            out.child(
                rank(Part::Creatures),
                self.creatures.slot,
                self.creatures.write(),
            );
        }
        out.child(rank(Part::Crew), self.crew.slot, self.crew.write(self.kind));
        out.child(
            rank(Part::Metadata),
            self.metadata.slot,
            self.metadata.write(),
        );
        out.child(rank(Part::Map), self.map.slot, self.map.element.clone());
        out.child(rank(Part::Cargo), self.cargo.slot, self.cargo.write());
        out.child(
            rank(Part::Upgrades),
            self.upgrades.slot,
            self.upgrades.write(),
        );
        out.child(rank(Part::Wallet), self.wallet.slot, self.wallet.write());
        if multiplayer && let Some(traitors) = &self.traitors {
            out.child(
                rank(Part::Traitors),
                traitors.slot,
                traitors.element.clone(),
            );
        }
        (self.slot, out.finish())
    }
}

// ---- settings, stats, events -------------------------------------------------------

/// `campaignsettings` (§5.3): the fields of `campaign-setup.md` §2.2.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsRecord {
    /// The settings.
    pub settings: CampaignSettings,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl SettingsRecord {
    fn parse(el: RawElement, slot: Option<usize>) -> Self {
        Self {
            settings: CampaignSettings::from_element(&el.to_element()),
            source: record::leaf(el),
            slot,
        }
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "campaignsettings");
        let before = self
            .source
            .element()
            .map(|e| CampaignSettings::from_element(&e.to_element()).to_attributes());
        let floats: Vec<&str> = abyssal_config::campaign::FLOAT_SETTINGS
            .iter()
            .map(|f| f.key)
            .collect();
        for (key, text) in self.settings.to_attributes() {
            let unchanged = out.el.attr(key).is_some()
                && before
                    .as_ref()
                    .and_then(|b| b.iter().find(|(k, _)| *k == key))
                    .is_some_and(|(_, t)| *t == text);
            if unchanged {
                continue;
            }
            // Path S: shortest float text (§4.3).
            let text = if floats.contains(&key) {
                self.settings.get_float(key).map_or(text, float_s)
            } else {
                text
            };
            out.el.set_attr(key, text);
        }
        out.finish()
    }
}

/// `stats` (§5.4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    /// `totalplaytime`: seconds played.
    pub total_play_time: f64,
    /// `totalpassedlevels`.
    pub total_passed_levels: i32,
    /// `divingsuitwarningshown`.
    pub diving_suit_warning_shown: bool,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Stats {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        Self {
            total_play_time: record::double(ctx, &el, "totalplaytime", 0.0),
            total_passed_levels: record::int(ctx, &el, "totalpassedlevels", 0),
            diving_suit_warning_shown: record::boolean(ctx, &el, "divingsuitwarningshown", false),
            source: record::leaf(el),
            slot,
        }
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "stats");
        out.double_x("totalplaytime", self.total_play_time);
        out.int("totalpassedlevels", i64::from(self.total_passed_levels));
        out.bool_x("divingsuitwarningshown", self.diving_suit_warning_shown);
        out.finish()
    }
}

/// `eventmanager` (§5.5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventManager {
    /// Event sets queued for the next round, in order.
    pub queued: Vec<String>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

const QUEUED: &str = "QueuedEventsForNextRound";

impl EventManager {
    fn parse(el: RawElement, slot: Option<usize>) -> Self {
        Self {
            queued: abyssal_xml::values::identifier_list(el.attr(QUEUED).unwrap_or_default())
                .map(str::to_owned)
                .collect(),
            source: record::leaf(el),
            slot,
        }
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "eventmanager");
        let same = out.el.attr(QUEUED).is_some_and(|cur| {
            abyssal_xml::values::identifier_list(cur).eq(self.queued.iter().map(String::as_str))
        });
        if !same {
            out.el.set_attr(QUEUED, self.queued.join(","));
        }
        out.finish()
    }
}

/// `eventlog` (§5.6).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventLog {
    /// Events with persistent entries.
    pub events: Vec<LoggedEvent>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One event of the event log.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoggedEvent {
    /// `identifier`.
    pub identifier: String,
    /// `state`: `Incomplete`, `Completed` or `Failed`.
    pub state: String,
    /// Persistent entries.
    pub entries: Vec<LogEntry>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One persistent log entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogEntry {
    /// `identifier`.
    pub identifier: String,
    /// `text` as logged.
    pub text: String,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

const EVENT_STATES: [&str; 3] = ["Incomplete", "Completed", "Failed"];

impl EventLog {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let (source, cuts) = record::split(el, |_| Some(0));
        let mut events = Vec::new();
        for cut in cuts {
            let identifier = record::string(&cut.el, "identifier");
            if identifier.is_empty() {
                continue;
            }
            let state = match cut.el.attr("state") {
                None => "Incomplete".to_owned(),
                Some(v) => match EVENT_STATES
                    .iter()
                    .find(|s| s.eq_ignore_ascii_case(v.trim()))
                {
                    Some(s) => (*s).to_owned(),
                    None => {
                        ctx.error(format!("eventlog: invalid event state {v:?}"));
                        "Incomplete".to_owned()
                    }
                },
            };
            let (src, entries) = record::split(cut.el, |_| Some(0));
            events.push(LoggedEvent {
                identifier,
                state,
                entries: entries
                    .into_iter()
                    .map(|e| LogEntry {
                        identifier: record::string(&e.el, "identifier"),
                        text: record::string(&e.el, "text"),
                        source: record::leaf(e.el),
                        slot: Some(e.slot),
                    })
                    .collect(),
                source: src,
                slot: Some(cut.slot),
            });
        }
        Self {
            events,
            source,
            slot,
        }
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "eventlog");
        for ev in self.events.iter().filter(|e| !e.entries.is_empty()) {
            let mut o = Out::new(&ev.source, "Event");
            o.string("identifier", &ev.identifier);
            o.string("state", &ev.state);
            for en in &ev.entries {
                let mut e = Out::new(&en.source, "Entry");
                e.string("identifier", &en.identifier);
                e.string("text", &en.text);
                o.child(0, en.slot, e.finish());
            }
            out.child(0, ev.slot, o.finish());
        }
        out.finish()
    }
}

/// An `unlockedrecipe` element (§5.7).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UnlockedRecipe {
    /// `identifier`: the item.
    pub identifier: String,
    /// `team` enum name.
    pub team: String,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

const TEAMS: [&str; 4] = ["None", "Team1", "Team2", "FriendlyNPC"];

fn team(ctx: &mut Ctx, el: &RawElement, default: &str) -> String {
    match el.attr("team") {
        None => default.to_owned(),
        Some(v) => match TEAMS.iter().find(|t| t.eq_ignore_ascii_case(v.trim())) {
            Some(t) => (*t).to_owned(),
            None => {
                ctx.error(format!("invalid team {v:?}"));
                default.to_owned()
            }
        },
    }
}

impl UnlockedRecipe {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Option<Self> {
        let identifier = record::string(&el, "identifier");
        if identifier.is_empty() {
            ctx.error("unlockedrecipe without identifier; skipped");
            return None;
        }
        Some(Self {
            identifier,
            team: team(ctx, &el, "Team1"),
            source: record::leaf(el),
            slot,
        })
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "unlockedrecipe");
        out.string("identifier", &self.identifier);
        out.string("team", &self.team);
        out.finish()
    }
}

// ---- creatures -------------------------------------------------------------------------

/// `creatures` (legacy `pets`, §5.8).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Creatures {
    /// The saved creatures.
    pub list: Vec<Creature>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One saved creature (§5.8). Child names are matched exactly (§4.4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Creature {
    /// `speciesname`.
    pub species_name: String,
    /// `seed` (default `123`).
    pub seed: String,
    /// `team` enum name.
    pub team: String,
    /// `saveposition`: relative to its submarine.
    pub save_position: Option<[f32; 2]>,
    /// `savesubmarine`.
    pub save_submarine: Option<String>,
    /// `controllerid`.
    pub controller_id: Option<i32>,
    /// `ownerhash`: the pet owner's character-info identifier.
    pub owner_hash: Option<i32>,
    /// `petbehavior` (pets only).
    pub pet: Option<PetBehavior>,
    /// The `Character` inside `characterinfo`.
    pub character_info: Option<CharacterInfo>,
    /// `health`.
    pub health: Option<Health>,
    /// `inventory`.
    pub inventory: Option<Inventory>,
    /// Source form.
    pub source: Source,
    /// Source form of the `characterinfo` wrapper.
    pub info_source: Source,
    /// Position of the `characterinfo` wrapper.
    pub info_slot: Option<usize>,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// `petbehavior` of a creature.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PetBehavior {
    /// `hunger` (default 50).
    pub hunger: f32,
    /// `happiness` (default 50).
    pub happiness: f32,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

const C_PET: u8 = 0;
const C_INFO: u8 = 1;
const C_HEALTH: u8 = 2;
const C_INVENTORY: u8 = 3;

impl Creatures {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Result<Self, SessionError> {
        let (source, cuts) = record::split(el, |_| Some(0));
        let mut list = Vec::new();
        for (i, cut) in cuts.into_iter().enumerate() {
            ctx.enter(format!("creatures/{}[{i}]", cut.el.name()));
            if let Some(c) = Creature::parse(ctx, cut.el, cut.slot)? {
                list.push(c);
            }
            ctx.leave();
        }
        Ok(Self { list, source, slot })
    }

    fn write(&self) -> RawElement {
        // §12.5: legacy `pets` is written as `creatures`.
        let mut out = Out::new(&self.source, "creatures");
        for c in &self.list {
            out.child(0, c.slot, c.write());
        }
        out.finish()
    }
}

impl Creature {
    /// A creature kept somewhere else than with the crew; none without a
    /// species.
    pub fn from_element(el: RawElement) -> Result<Option<Self>, SessionError> {
        Self::parse(&mut Ctx::default(), el, 0)
    }

    /// The element of [`Self::from_element`].
    pub fn to_element(&self) -> RawElement {
        self.write()
    }

    fn parse(ctx: &mut Ctx, el: RawElement, slot: usize) -> Result<Option<Self>, SessionError> {
        let species_name = record::string(&el, "speciesname");
        if species_name.is_empty() {
            ctx.error("creature without species; skipped");
            return Ok(None);
        }
        let mut c = Self {
            species_name,
            seed: record::text(&el, "seed").unwrap_or("123").to_owned(),
            team: team(ctx, &el, "None"),
            save_position: record::vec2(ctx, &el, "saveposition"),
            save_submarine: el.attr("savesubmarine").map(str::to_owned),
            controller_id: el
                .attr("controllerid")
                .map(|_| record::int(ctx, &el, "controllerid", 0)),
            owner_hash: el
                .attr("ownerhash")
                .map(|_| record::int(ctx, &el, "ownerhash", 0)),
            slot: Some(slot),
            ..Self::default()
        };
        // §4.4: exact child names.
        let (source, cuts) = record::split(el, |ch| match ch.name() {
            "petbehavior" => Some(C_PET),
            "characterinfo" => Some(C_INFO),
            "health" => Some(C_HEALTH),
            "inventory" => Some(C_INVENTORY),
            _ => None,
        });
        c.source = source;
        for cut in cuts {
            let s = Some(cut.slot);
            match cut.rank {
                C_PET => {
                    c.pet = Some(PetBehavior {
                        hunger: record::float(ctx, &cut.el, "hunger", 50.0),
                        happiness: record::float(ctx, &cut.el, "happiness", 50.0),
                        source: record::leaf(cut.el),
                        slot: s,
                    });
                }
                C_INFO => {
                    let (src, inner) = record::split(cut.el, |ch| ch.is("character").then_some(0));
                    c.info_source = src;
                    c.info_slot = s;
                    if let Some(first) = inner.into_iter().next() {
                        c.character_info =
                            Some(CharacterInfo::parse(ctx, first.el, Some(first.slot))?);
                    }
                }
                C_HEALTH => c.health = Some(Health::parse(ctx, cut.el, s)),
                _ => c.inventory = Some(Inventory::parse(ctx, cut.el, s)),
            }
        }
        Ok(Some(c))
    }

    fn write(&self) -> RawElement {
        let name = self.source.element().map_or("creature", RawElement::name);
        let mut out = Out::new(&self.source, name);
        out.string("speciesname", &self.species_name);
        out.string("seed", &self.seed);
        out.string("team", &self.team);
        match self.save_position {
            Some(p) => record::put_vec2(&mut out, "saveposition", p),
            None => out.remove("saveposition"),
        }
        out.opt("savesubmarine", self.save_submarine.as_deref(), Out::string);
        out.opt("controllerid", self.controller_id.map(i64::from), Out::int);
        out.opt("ownerhash", self.owner_hash.map(i64::from), Out::int);
        if let Some(p) = &self.pet {
            let mut o = Out::new(&p.source, "petbehavior");
            o.float_s("hunger", p.hunger);
            o.float_s("happiness", p.happiness);
            out.child(C_PET, p.slot, o.finish());
        }
        if let Some(info) = &self.character_info {
            let mut o = Out::new(&self.info_source, "characterinfo");
            let (slot, el) = info.write();
            o.child(0, slot, el);
            out.child(C_INFO, self.info_slot, o.finish());
        }
        if let Some(h) = &self.health {
            let (slot, el) = h.write();
            out.child(C_HEALTH, slot, el);
        }
        if let Some(inv) = &self.inventory {
            let (slot, el) = inv.write();
            out.child(C_INVENTORY, slot, el);
        }
        out.finish()
    }
}

// ---- metadata ---------------------------------------------------------------------------

/// `Metadata` (§5.10): campaign data, reputation, upgrade levels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Metadata {
    /// Stored values in insertion order.
    pub entries: Vec<MetaEntry>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One stored value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MetaEntry {
    /// `key`.
    pub key: String,
    /// The typed value.
    pub value: MetaValue,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// A metadata value with its .NET type (§5.10).
#[derive(Debug, Clone, PartialEq)]
pub enum MetaValue {
    /// `System.Boolean`.
    Bool(bool),
    /// `System.Int32`.
    Int(i32),
    /// `System.Single`.
    Float(f32),
    /// `System.String`.
    String(String),
    /// `Barotrauma.Identifier`.
    Identifier(String),
    /// Any other type, kept verbatim (unresolved, §12.2).
    Other {
        /// The `type` text.
        type_name: String,
        /// The `value` text.
        text: String,
    },
}

impl Default for MetaValue {
    fn default() -> Self {
        Self::String(String::new())
    }
}

impl MetaValue {
    /// The full .NET type name written in `type`.
    pub fn type_name(&self) -> &str {
        match self {
            Self::Bool(_) => "System.Boolean",
            Self::Int(_) => "System.Int32",
            Self::Float(_) => "System.Single",
            Self::String(_) => "System.String",
            Self::Identifier(_) => "Barotrauma.Identifier",
            Self::Other { type_name, .. } => type_name,
        }
    }

    /// The value text (path S, §5.10).
    pub fn text(&self) -> String {
        match self {
            Self::Bool(b) => abyssal_xml::format::bool_s(*b).to_owned(),
            Self::Int(n) => n.to_string(),
            Self::Float(f) => float_s(*f),
            Self::String(s) | Self::Identifier(s) => s.clone(),
            Self::Other { text, .. } => text.clone(),
        }
    }

    /// Reads a value of a .NET type name; `Err` for an unconvertible value.
    fn read(type_name: &str, text: &str) -> Result<Self, String> {
        let t = text.trim();
        Ok(match type_name {
            "System.Boolean" => Self::Bool(match t.to_ascii_lowercase().as_str() {
                "true" => true,
                "false" => false,
                _ => return Err(format!("invalid bool {text:?}")),
            }),
            "System.Int32" => Self::Int(t.parse().map_err(|_| format!("invalid int {text:?}"))?),
            "System.Single" => Self::Float(
                abyssal_xml::format::parse_float_any(t)
                    .ok_or_else(|| format!("invalid float {text:?}"))?,
            ),
            "System.String" => Self::String(text.to_owned()),
            "Barotrauma.Identifier" => Self::Identifier(text.to_owned()),
            other => Self::Other {
                type_name: other.to_owned(),
                text: text.to_owned(),
            },
        })
    }
}

impl Metadata {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let (source, cuts) = record::split(el, |c| c.is("data").then_some(0));
        let mut entries = Vec::new();
        for cut in cuts {
            let key = cut.el.attr("key").unwrap_or_default().to_owned();
            let value = cut.el.attr("value").unwrap_or_default();
            let type_name = cut.el.attr("type").unwrap_or_default();
            if key.is_empty() || value.trim().is_empty() || type_name.trim().is_empty() {
                ctx.error(format!(
                    "metadata {key:?}: empty key, value or type; skipped"
                ));
                continue;
            }
            match MetaValue::read(type_name, value) {
                Ok(v) => entries.push(MetaEntry {
                    key,
                    value: v,
                    source: record::leaf(cut.el),
                    slot: Some(cut.slot),
                }),
                Err(e) => ctx.error(format!("metadata {key:?}: {e}; skipped")),
            }
        }
        Self {
            entries,
            source,
            slot,
        }
    }

    /// The value stored under `key`.
    pub fn get(&self, key: &str) -> Option<&MetaValue> {
        self.entries
            .iter()
            .find(|e| e.key.eq_ignore_ascii_case(key))
            .map(|e| &e.value)
    }

    /// Stores a value: an existing key is replaced in place, a new one is
    /// appended.
    pub fn set(&mut self, key: &str, value: MetaValue) {
        match self
            .entries
            .iter_mut()
            .find(|e| e.key.eq_ignore_ascii_case(key))
        {
            Some(e) => e.value = value,
            None => self.entries.push(MetaEntry {
                key: key.to_owned(),
                value,
                ..MetaEntry::default()
            }),
        }
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "Metadata");
        for e in &self.entries {
            let mut o = Out::new(&e.source, "Data");
            o.string("key", &e.key);
            let same = o.el.attr("type") == Some(e.value.type_name())
                && o.el
                    .attr("value")
                    .and_then(|v| MetaValue::read(e.value.type_name(), v).ok())
                    .is_some_and(|v| same_meta(&v, &e.value));
            if !same {
                o.string("value", &e.value.text());
            }
            o.string("type", e.value.type_name());
            out.child(0, e.slot, o.finish());
        }
        out.finish()
    }
}

fn same_meta(a: &MetaValue, b: &MetaValue) -> bool {
    match (a, b) {
        (MetaValue::Float(x), MetaValue::Float(y)) => x.to_bits() == y.to_bits(),
        _ => a == b,
    }
}

// ---- map, cargo, upgrades, wallet ----------------------------------------------------------

/// The `map` element, kept opaque (§5.11; its content belongs to
/// `campaign-map.md`). Written back exactly as read, its `version` included.
#[derive(Debug, Clone, PartialEq)]
pub struct MapData {
    /// The whole element.
    pub element: RawElement,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Default for MapData {
    fn default() -> Self {
        Self {
            element: RawElement::new("map"),
            slot: None,
        }
    }
}

impl MapData {
    /// The map's own version stamp.
    pub fn version(&self) -> Option<super::GameVersion> {
        self.element
            .attr("version")
            .and_then(super::GameVersion::parse)
    }
}

/// `cargo` (§5.12).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cargo {
    /// Purchased items waiting for delivery.
    pub items: Vec<CargoItem>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One purchased item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CargoItem {
    /// `id`: item prefab identifier.
    pub id: String,
    /// `qty`.
    pub qty: i32,
    /// `storeid` (default `merchant`).
    pub store_id: String,
    /// `deliverimmediately`.
    pub deliver_immediately: bool,
    /// `buyer`: character-info identifier.
    pub buyer: i32,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Cargo {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let (source, cuts) = record::split(el, |c| c.is("item").then_some(0));
        let items = cuts
            .into_iter()
            .filter_map(|cut| {
                let id = record::string(&cut.el, "id");
                if id.is_empty() {
                    return None;
                }
                Some(CargoItem {
                    id,
                    qty: record::int(ctx, &cut.el, "qty", 0),
                    store_id: record::text(&cut.el, "storeid")
                        .unwrap_or("merchant")
                        .to_owned(),
                    deliver_immediately: record::boolean(ctx, &cut.el, "deliverimmediately", false),
                    buyer: record::int(ctx, &cut.el, "buyer", 0),
                    source: record::leaf(cut.el),
                    slot: Some(cut.slot),
                })
            })
            .collect();
        Self {
            items,
            source,
            slot,
        }
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "cargo");
        for i in &self.items {
            let mut o = Out::new(&i.source, "item");
            o.string("id", &i.id);
            o.int("qty", i64::from(i.qty));
            o.string("storeid", &i.store_id);
            o.bool_x("deliverimmediately", i.deliver_immediately);
            o.int("buyer", i64::from(i.buyer));
            out.child(0, i.slot, o.finish());
        }
        out.finish()
    }
}

/// `upgrademanager` (§5.13; legacy `pendingupgrades` directly under the
/// campaign).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UpgradeManager {
    /// Pending upgrades.
    pub pending: Vec<PendingUpgrade>,
    /// Source form of `upgrademanager`.
    pub source: Source,
    /// Source form of `PendingUpgrades`.
    pub pending_source: Source,
    /// Position of `PendingUpgrades`.
    pub pending_slot: Option<usize>,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One pending upgrade.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PendingUpgrade {
    /// `category`.
    pub category: String,
    /// `prefab`: the upgrade module.
    pub prefab: String,
    /// `level`.
    pub level: i32,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl UpgradeManager {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let mut m = Self {
            slot,
            ..Self::default()
        };
        let pending_el = if el.is("pendingupgrades") {
            // Legacy form: becomes upgrademanager/PendingUpgrades (§12.5).
            let mut el = el;
            el.reset_layout();
            el
        } else {
            let (source, cuts) = record::split(el, |c| c.is("pendingupgrades").then_some(0));
            m.source = source;
            match cuts.into_iter().last() {
                Some(cut) => {
                    m.pending_slot = Some(cut.slot);
                    cut.el
                }
                None => return m,
            }
        };
        let (psrc, cuts) = record::split(pending_el, |_| Some(0));
        m.pending_source = psrc;
        for cut in cuts {
            let category = record::string(&cut.el, "category");
            let prefab = record::string(&cut.el, "prefab");
            let level = record::int(ctx, &cut.el, "level", 0);
            if category.is_empty() || prefab.is_empty() || level < 0 {
                continue;
            }
            m.pending.push(PendingUpgrade {
                category,
                prefab,
                level,
                source: record::leaf(cut.el),
                slot: Some(cut.slot),
            });
        }
        m
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "upgrademanager");
        let mut p = Out::new(&self.pending_source, "PendingUpgrades");
        for u in &self.pending {
            let mut o = Out::new(&u.source, "PendingUpgrade");
            o.string("category", &u.category);
            o.string("prefab", &u.prefab);
            o.int("level", i64::from(u.level));
            p.child(0, u.slot, o.finish());
        }
        out.child(0, self.pending_slot, p.finish());
        out.finish()
    }
}

/// `Wallet` (§5.14).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wallet {
    /// `balance`, 0…[`MAX_MONEY`].
    pub balance: i32,
    /// `rewarddistribution` (clamped like money on read).
    pub reward_distribution: i32,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Wallet {
    pub(super) fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        Self {
            balance: record::int(ctx, &el, "balance", 0).clamp(0, MAX_MONEY),
            // Matches original behaviour: the money clamp, not 0…100.
            reward_distribution: record::int(ctx, &el, "rewarddistribution", 0).clamp(0, MAX_MONEY),
            source: record::leaf(el),
            slot,
        }
    }

    /// Sets the balance with the clamp of every set.
    pub fn set_balance(&mut self, v: i32) {
        self.balance = v.clamp(0, MAX_MONEY);
    }

    pub(super) fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "Wallet");
        out.int("balance", i64::from(self.balance));
        out.int("rewarddistribution", i64::from(self.reward_distribution));
        out.finish()
    }
}
