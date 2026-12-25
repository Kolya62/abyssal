// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Crew records: characters, jobs, talents, inventories, health and orders.
//! Rules: `docs/specs/save-format.md` §5.9, §9.3, §12.2.

use abyssal_xml::RawElement;

use super::record::{self, Ctx, Issue, Out, Source};
use super::{CampaignKind, ContentIndex, GameVersion, SessionError, put_version};

/// `crew` (§5.9), in a multiplayer campaign `bots`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Crew {
    /// Crew members in crew-list order (reserve bench included).
    pub characters: Vec<CharacterInfo>,
    /// Legacy `activeorders`: read for the first round, never written (§9.3).
    pub legacy_active_orders: Option<RawElement>,
    /// `hasbots` of a multiplayer campaign: the bots of the server's
    /// settings have joined already (`net-campaign.md` §15.1).
    pub has_bots: bool,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Crew {
    pub(super) fn parse(
        ctx: &mut Ctx,
        el: RawElement,
        slot: Option<usize>,
        name: &str,
    ) -> Result<Self, SessionError> {
        let has_bots = record::boolean(ctx, &el, "hasbots", false);
        let (source, cuts) = record::split(el, |c| {
            if c.is("character") {
                Some(0)
            } else if c.is("activeorders") {
                Some(1)
            } else {
                None
            }
        });
        let mut crew = Self {
            source,
            slot,
            has_bots,
            ..Self::default()
        };
        for (i, cut) in cuts.into_iter().enumerate() {
            if cut.rank == 1 {
                crew.legacy_active_orders = Some(cut.el);
                continue;
            }
            ctx.enter(format!("{name}/Character[{i}]"));
            crew.characters
                .push(CharacterInfo::parse(ctx, cut.el, Some(cut.slot))?);
            ctx.leave();
        }
        Ok(crew)
    }

    pub(super) fn write(&self, kind: CampaignKind) -> RawElement {
        let mut out = match kind {
            CampaignKind::SinglePlayer => Out::new(&self.source, "crew"),
            CampaignKind::MultiPlayer => {
                let mut out = Out::new(&self.source, "bots");
                out.bool_x("hasbots", self.has_bots);
                out
            }
        };
        for c in &self.characters {
            let (slot, el) = c.write();
            out.child(0, slot, el);
        }
        out.finish()
    }
}

/// Head appearance of a character (§5.9.1, attributes 15–22).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Head {
    /// `tags`: head preset tags.
    pub tags: Vec<String>,
    /// `hairindex` (−1 = none).
    pub hair_index: i32,
    /// `beardindex`.
    pub beard_index: i32,
    /// `moustacheindex`.
    pub moustache_index: i32,
    /// `faceattachmentindex`.
    pub face_attachment_index: i32,
    /// `skincolor` (RGBA; transparent = not set).
    pub skin_color: [u8; 4],
    /// `haircolor`.
    pub hair_color: [u8; 4],
    /// `facialhaircolor`.
    pub facial_hair_color: [u8; 4],
}

/// A `Character` element (§5.9.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CharacterInfo {
    /// `name`.
    pub name: String,
    /// `originalname` (missing → `name`).
    pub original_name: String,
    /// `speciesname` (required).
    pub species_name: String,
    /// `salary` (default 1000).
    pub salary: i32,
    /// `experiencepoints`.
    pub experience_points: i32,
    /// `additionaltalentpoints`.
    pub additional_talent_points: i32,
    /// `talentResetCount`.
    pub talent_reset_count: i32,
    /// `startitemsgiven`.
    pub start_items_given: bool,
    /// `personality` (`None` = no trait).
    pub personality: Option<String>,
    /// `refundpoints`.
    pub refund_points: i32,
    /// `lastrewarddistribution` (−1 = never set).
    pub last_reward_distribution: i32,
    /// `permanentlydead`.
    pub permanently_dead: bool,
    /// `IsOnReserveBench`.
    pub is_on_reserve_bench: bool,
    /// `renamingenabled`.
    pub renaming_enabled: bool,
    /// Head attributes, written only when the character has a head.
    pub head: Option<Head>,
    /// `npcsetid`.
    pub npc_set_id: Option<String>,
    /// `npcid`.
    pub npc_id: Option<String>,
    /// `missionscompletedsincedeath`.
    pub missions_completed_since_death: i32,
    /// `factionId` and `minreputation`.
    pub faction: Option<(String, f32)>,
    /// The number of the character's info while the game runs, for somebody of a multiplayer crew who is
    /// not in the round (0: none yet). Neither read nor written.
    pub info_id: u16,
    /// `hull`: runtime id of the hull the character stands in (write-only).
    pub hull: Option<i32>,
    /// `crewlistindex` (−1 = none).
    pub crew_list_index: i32,
    /// `lastcontrolled`.
    pub last_controlled: bool,
    /// `job` (§5.9.2).
    pub job: Option<Job>,
    /// `savedstatvalues` (§5.9.3).
    pub saved_stats: SavedStats,
    /// `Talents` (§5.9.3).
    pub talents: Talents,
    /// `inventory` (§5.9.4).
    pub inventory: Option<Inventory>,
    /// `health` (§5.9.5).
    pub health: Option<Health>,
    /// `orders` (§5.9.6).
    pub orders: Option<Orders>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

const CH_JOB: u8 = 0;
const CH_STATS: u8 = 1;
const CH_TALENTS: u8 = 2;
const CH_INVENTORY: u8 = 3;
const CH_HEALTH: u8 = 4;
const CH_ORDERS: u8 = 5;

const HEAD_ATTRS: [&str; 10] = [
    "tags",
    "hairindex",
    "beardindex",
    "moustacheindex",
    "faceattachmentindex",
    "skincolor",
    "haircolor",
    "facialhaircolor",
    "gender",
    "headspriteid",
];

/// Reads a colour (`r,g,b,a` bytes; other colour forms as content colours).
fn color(el: &RawElement, name: &str) -> [u8; 4] {
    el.attr(name).map_or([0; 4], parse_color)
}

fn parse_color(text: &str) -> [u8; 4] {
    let parts: Vec<Option<u8>> = text.split(',').map(|p| p.trim().parse().ok()).collect();
    if let [Some(r), Some(g), Some(b), Some(a)] = parts.as_slice() {
        return [*r, *g, *b, *a];
    }
    abyssal_xml::color::parse_color(text, &|_| None).unwrap_or([0; 4])
}

fn put_color(out: &mut Out, name: &str, c: [u8; 4]) {
    if out.el.attr(name).map(parse_color) != Some(c) {
        out.el
            .set_attr(name, format!("{},{},{},{}", c[0], c[1], c[2], c[3]));
    }
}

impl CharacterInfo {
    /// A person kept somewhere else than in the crew.
    pub fn from_element(el: RawElement) -> Result<Self, SessionError> {
        Self::parse(&mut Ctx::default(), el, None)
    }

    /// The element of [`Self::from_element`].
    pub fn to_element(&self) -> RawElement {
        self.write().1
    }

    pub(super) fn parse(
        ctx: &mut Ctx,
        el: RawElement,
        slot: Option<usize>,
    ) -> Result<Self, SessionError> {
        let name = record::string(&el, "name");
        let species_name = record::string(&el, "speciesname");
        if species_name.is_empty() {
            return Err(SessionError::NoSpecies(name));
        }
        let original_name =
            record::text(&el, "originalname").map_or_else(|| name.clone(), str::to_owned);
        let head = HEAD_ATTRS.iter().any(|a| el.attr(a).is_some()).then(|| {
            let mut tags: Vec<String> =
                abyssal_xml::values::identifier_list(el.attr("tags").unwrap_or_default())
                    .map(str::to_owned)
                    .collect();
            // §9.3: legacy gender and head sprite id become tags.
            if let Some(g) = record::text(&el, "gender") {
                tags.push(g.to_ascii_lowercase());
            }
            if let Some(id) = record::text(&el, "headspriteid") {
                tags.push(format!("head{id}"));
            }
            Head {
                tags,
                hair_index: -1,
                beard_index: -1,
                moustache_index: -1,
                face_attachment_index: -1,
                skin_color: color(&el, "skincolor"),
                hair_color: color(&el, "haircolor"),
                facial_hair_color: color(&el, "facialhaircolor"),
            }
        });
        let mut c = Self {
            name,
            original_name,
            species_name,
            salary: record::int(ctx, &el, "salary", 1000),
            experience_points: record::int(ctx, &el, "experiencepoints", 0),
            additional_talent_points: record::int(ctx, &el, "additionaltalentpoints", 0),
            talent_reset_count: record::int(ctx, &el, "talentResetCount", 0),
            start_items_given: record::boolean(ctx, &el, "startitemsgiven", false),
            personality: record::text(&el, "personality").map(str::to_owned),
            refund_points: 0,
            last_reward_distribution: -1,
            permanently_dead: record::boolean(ctx, &el, "permanentlydead", false),
            is_on_reserve_bench: record::boolean(ctx, &el, "IsOnReserveBench", false),
            renaming_enabled: record::boolean(ctx, &el, "renamingenabled", false),
            head,
            npc_set_id: record::text(&el, "npcsetid").map(str::to_owned),
            npc_id: record::text(&el, "npcid").map(str::to_owned),
            missions_completed_since_death: record::int(ctx, &el, "missionscompletedsincedeath", 0),
            faction: record::text(&el, "factionId")
                .map(|f| (f.to_owned(), record::float(ctx, &el, "minreputation", 0.0))),
            hull: el.attr("hull").map(|_| record::int(ctx, &el, "hull", 0)),
            crew_list_index: record::int(ctx, &el, "crewlistindex", -1),
            last_controlled: record::boolean(ctx, &el, "lastcontrolled", false),
            slot,
            ..Self::default()
        };
        let refund_points = record::int(ctx, &el, "refundpoints", 0);
        let last_reward = record::int(ctx, &el, "lastrewarddistribution", -1);
        let indices = [
            record::int(ctx, &el, "hairindex", -1),
            record::int(ctx, &el, "beardindex", -1),
            record::int(ctx, &el, "moustacheindex", -1),
            record::int(ctx, &el, "faceattachmentindex", -1),
        ];
        let (source, cuts) = record::split(el, |ch| {
            let n = ch.name().to_ascii_lowercase();
            Some(match n.as_str() {
                "job" => CH_JOB,
                "savedstatvalues" => CH_STATS,
                "talents" => CH_TALENTS,
                "inventory" => CH_INVENTORY,
                "health" => CH_HEALTH,
                "orders" => CH_ORDERS,
                _ => return None,
            })
        });
        c.source = source;
        let mut complete = true;
        for cut in cuts {
            let s = Some(cut.slot);
            match cut.rank {
                CH_JOB => c.job = Some(Job::parse(ctx, cut.el, s)),
                CH_STATS => {
                    let (stats, ok) = SavedStats::parse(ctx, cut.el, s);
                    c.saved_stats = stats;
                    if !ok {
                        // §5.9.3: the reader returns early; the rest of the
                        // character keeps its defaults.
                        complete = false;
                        break;
                    }
                }
                CH_TALENTS => c.talents = Talents::parse(ctx, cut.el, s),
                CH_INVENTORY => c.inventory = Some(Inventory::parse(ctx, cut.el, s)),
                CH_HEALTH => c.health = Some(Health::parse(ctx, cut.el, s)),
                _ => c.orders = Some(Orders::parse(ctx, cut.el, s)),
            }
        }
        if complete {
            c.refund_points = refund_points;
            if last_reward >= 0 {
                c.last_reward_distribution = last_reward;
            }
            if let Some(h) = &mut c.head {
                [
                    h.hair_index,
                    h.beard_index,
                    h.moustache_index,
                    h.face_attachment_index,
                ] = indices;
            }
        }
        Ok(c)
    }

    pub(super) fn resolve(&mut self, ctx: &mut Ctx, content: &dyn ContentIndex) {
        if let Some(job) = &self.job
            && !content.has_job(&job.identifier)
        {
            ctx.warn(format!("unknown job {:?}; kept", job.identifier));
        }
        if let Some(p) = &self.personality
            && !content.has_personality(p)
            && !content.has_personality(&p.replace(' ', ""))
        {
            ctx.warn(format!("unknown personality {p:?}; kept"));
        }
        for t in &self.talents.talents {
            if !content.has_talent(&t.identifier) {
                ctx.warn(format!("unknown talent {:?}; kept", t.identifier));
            }
        }
        if let Some(inv) = &mut self.inventory {
            inv.resolve(ctx, content);
        }
        if let Some(h) = &mut self.health {
            h.resolve(ctx, content);
        }
    }

    pub(super) fn write(&self) -> (Option<usize>, RawElement) {
        let mut out = Out::new(&self.source, "Character");
        out.string("name", &self.name);
        out.string("originalname", &self.original_name);
        out.string("speciesname", &self.species_name);
        out.int("salary", i64::from(self.salary));
        out.int("experiencepoints", i64::from(self.experience_points));
        out.int(
            "additionaltalentpoints",
            i64::from(self.additional_talent_points),
        );
        out.int("talentResetCount", i64::from(self.talent_reset_count));
        out.bool_x("startitemsgiven", self.start_items_given);
        out.string(
            "personality",
            self.personality.as_deref().unwrap_or_default(),
        );
        out.int("refundpoints", i64::from(self.refund_points));
        out.int(
            "lastrewarddistribution",
            i64::from(self.last_reward_distribution),
        );
        out.bool_x("permanentlydead", self.permanently_dead);
        out.bool_x("IsOnReserveBench", self.is_on_reserve_bench);
        out.bool_x("renamingenabled", self.renaming_enabled);
        out.remove("gender");
        out.remove("headspriteid");
        match &self.head {
            Some(h) => {
                let same_tags = out.el.attr("tags").is_some_and(|cur| {
                    abyssal_xml::values::identifier_list(cur).eq(h.tags.iter().map(String::as_str))
                });
                if !same_tags {
                    out.el.set_attr("tags", h.tags.join(","));
                }
                out.int("hairindex", i64::from(h.hair_index));
                out.int("beardindex", i64::from(h.beard_index));
                out.int("moustacheindex", i64::from(h.moustache_index));
                out.int("faceattachmentindex", i64::from(h.face_attachment_index));
                put_color(&mut out, "skincolor", h.skin_color);
                put_color(&mut out, "haircolor", h.hair_color);
                put_color(&mut out, "facialhaircolor", h.facial_hair_color);
            }
            None => {
                for a in &HEAD_ATTRS[..8] {
                    out.remove(a);
                }
            }
        }
        out.opt("npcsetid", self.npc_set_id.as_deref(), Out::string);
        out.opt("npcid", self.npc_id.as_deref(), Out::string);
        out.int(
            "missionscompletedsincedeath",
            i64::from(self.missions_completed_since_death),
        );
        match &self.faction {
            Some((id, rep)) => {
                out.string("factionId", id);
                out.float_x("minreputation", *rep);
            }
            None => {
                out.remove("factionId");
                out.remove("minreputation");
            }
        }
        out.opt("hull", self.hull.map(i64::from), Out::int);
        // Only a client knows the crew list: a server's records are without it.
        let of_server = self.source.element().is_some() && out.el.attr("crewlistindex").is_none();
        if self.crew_list_index != -1 || !of_server {
            out.int("crewlistindex", i64::from(self.crew_list_index));
        }
        if self.last_controlled {
            out.bool_x("lastcontrolled", true);
        } else {
            out.remove("lastcontrolled");
        }
        if let Some(job) = &self.job {
            out.child(CH_JOB, job.slot, job.write());
        }
        out.child(CH_STATS, self.saved_stats.slot, self.saved_stats.write());
        out.child(CH_TALENTS, self.talents.slot, self.talents.write());
        if let Some(inv) = &self.inventory {
            let (slot, el) = inv.write();
            out.child(CH_INVENTORY, slot, el);
        }
        if let Some(h) = &self.health {
            let (slot, el) = h.write();
            out.child(CH_HEALTH, slot, el);
        }
        if let Some(o) = &self.orders {
            out.child(CH_ORDERS, o.slot, o.write());
        }
        (self.slot, out.finish())
    }
}

// ---- job, stats, talents ------------------------------------------------------------------

/// `job` (§5.9.2).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Job {
    /// `name`: display name at save time (write-only).
    pub name: String,
    /// `identifier`: job prefab.
    pub identifier: String,
    /// Skills.
    pub skills: Vec<Skill>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One `skill` of a job.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Skill {
    /// `identifier`.
    pub identifier: String,
    /// `level` (float, path X).
    pub level: f32,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Job {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let name = record::string(&el, "name");
        let identifier = record::string(&el, "identifier");
        let (source, cuts) = record::split(el, |c| c.is("skill").then_some(0));
        Self {
            name,
            identifier,
            skills: cuts
                .into_iter()
                .map(|cut| Skill {
                    identifier: record::string(&cut.el, "identifier"),
                    level: record::float(ctx, &cut.el, "level", 0.0),
                    source: record::leaf(cut.el),
                    slot: Some(cut.slot),
                })
                .collect(),
            source,
            slot,
        }
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "job");
        out.string("name", &self.name);
        out.string("identifier", &self.identifier);
        for s in &self.skills {
            let mut o = Out::new(&s.source, "skill");
            o.string("identifier", &s.identifier);
            o.float_x("level", s.level);
            out.child(0, s.slot, o.finish());
        }
        out.finish()
    }
}

/// `savedstatvalues` (§5.9.3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedStats {
    /// Non-zero saved stats.
    pub stats: Vec<SavedStat>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One `savedstatvalue`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedStat {
    /// `stattype`: stat type enum name.
    pub stat_type: String,
    /// `statidentifier`.
    pub identifier: String,
    /// `statvalue`.
    pub value: f32,
    /// `removeondeath` (default true).
    pub remove_on_death: bool,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl SavedStats {
    /// Returns the stats and false when an empty identifier stopped the
    /// character's loading (§5.9.3).
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> (Self, bool) {
        let (source, cuts) = record::split(el, |c| c.is("savedstatvalue").then_some(0));
        let mut out = Self {
            stats: Vec::new(),
            source,
            slot,
        };
        for cut in cuts {
            let stat_type = record::string(&cut.el, "stattype");
            if stat_type.is_empty() {
                ctx.error("saved stat without a type; skipped");
                continue;
            }
            let value = record::float(ctx, &cut.el, "statvalue", 0.0);
            if value == 0.0 {
                continue;
            }
            let identifier = record::string(&cut.el, "statidentifier");
            if identifier.is_empty() {
                ctx.error(
                    "saved stat without an identifier; the rest of the character is not loaded",
                );
                return (out, false);
            }
            let remove_on_death = record::boolean(ctx, &cut.el, "removeondeath", true);
            out.stats.push(SavedStat {
                stat_type,
                identifier,
                value,
                remove_on_death,
                source: record::leaf(cut.el),
                slot: Some(cut.slot),
            });
        }
        (out, true)
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "savedstatvalues");
        for s in self.stats.iter().filter(|s| s.value != 0.0) {
            let mut o = Out::new(&s.source, "savedstatvalue");
            o.string("stattype", &s.stat_type);
            o.string("statidentifier", &s.identifier);
            o.float_x("statvalue", s.value);
            o.bool_x("removeondeath", s.remove_on_death);
            out.child(0, s.slot, o.finish());
        }
        out.finish()
    }
}

/// `Talents` (§5.9.3).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Talents {
    /// `version`: compared by talent migrations; `None` = missing (the
    /// running version is assumed).
    pub version: Option<GameVersion>,
    /// Unlocked talents.
    pub talents: Vec<Talent>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One unlocked talent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Talent {
    /// `identifier`.
    pub identifier: String,
    /// `resettable` (default false).
    pub resettable: bool,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Talents {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let version = el.attr("version").and_then(GameVersion::parse);
        let (source, cuts) = record::split(el, |c| c.is("talent").then_some(0));
        Self {
            version,
            talents: cuts
                .into_iter()
                .filter_map(|cut| {
                    let identifier = record::string(&cut.el, "identifier");
                    if identifier.is_empty() {
                        return None;
                    }
                    Some(Talent {
                        identifier,
                        resettable: record::boolean(ctx, &cut.el, "resettable", false),
                        source: record::leaf(cut.el),
                        slot: Some(cut.slot),
                    })
                })
                .collect(),
            source,
            slot,
        }
    }

    pub(super) fn stamp(&mut self, game: GameVersion) {
        self.version = Some(self.version.map_or(game, |v| v.max(game)));
    }

    fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "Talents");
        put_version(
            &mut out,
            "version",
            self.version.unwrap_or(super::TARGET_VERSION),
        );
        for t in &self.talents {
            let mut o = Out::new(&t.source, "Talent");
            o.string("identifier", &t.identifier);
            o.bool_x("resettable", t.resettable);
            out.child(0, t.slot, o.finish());
        }
        out.finish()
    }
}

// ---- inventory ------------------------------------------------------------------------------

/// An `inventory` element (§5.9.4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inventory {
    /// Items in inventory order.
    pub items: Vec<InventoryItem>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// An item in an inventory: the item element as in a submarine file (kept
/// as read, except `i` and the nested inventories) plus its slots.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InventoryItem {
    /// `i`: every slot the item occupies.
    pub slots: Vec<i32>,
    /// One per item container component, in component order.
    pub inventories: Vec<Inventory>,
    /// The prefab is missing from the enabled content (§12.2 class 2).
    pub unresolved: bool,
    /// Source form: the `Item` element with its nested inventories cut out.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl InventoryItem {
    /// A new item from an element written by the item writer (without `i`
    /// and nested inventories).
    pub fn new(element: RawElement, slots: Vec<i32>, inventories: Vec<Inventory>) -> Self {
        Self {
            slots,
            inventories,
            unresolved: false,
            source: record::leaf(element),
            slot: None,
        }
    }

    /// The element without `i` and nested inventories.
    pub fn element(&self) -> Option<&RawElement> {
        self.source.element()
    }

    /// `identifier`.
    pub fn identifier(&self) -> &str {
        self.element()
            .and_then(|e| e.attr("identifier"))
            .unwrap_or_default()
    }

    /// `ID`: the runtime id at save time (discarded on load).
    pub fn id(&self) -> Option<u32> {
        self.element()
            .and_then(|e| e.attr("ID"))
            .and_then(|v| v.trim().parse().ok())
    }
}

impl Inventory {
    /// An inventory from items.
    pub fn new(items: Vec<InventoryItem>) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }

    pub(super) fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let (source, cuts) = record::split(el, |c| c.is("item").then_some(0));
        let items = cuts
            .into_iter()
            .map(|cut| {
                let slots = record::int_list(ctx, &cut.el, "i");
                let (src, inner) = record::split(cut.el, |c| c.is("inventory").then_some(0));
                InventoryItem {
                    slots,
                    inventories: inner
                        .into_iter()
                        .map(|i| Inventory::parse(ctx, i.el, Some(i.slot)))
                        .collect(),
                    unresolved: false,
                    source: src,
                    slot: Some(cut.slot),
                }
            })
            .collect();
        Self {
            items,
            source,
            slot,
        }
    }

    pub(super) fn resolve(&mut self, ctx: &mut Ctx, content: &dyn ContentIndex) {
        for item in &mut self.items {
            item.unresolved = !content.has_item(item.identifier());
            if item.unresolved {
                ctx.warn(format!("unknown item {:?}; kept", item.identifier()));
            }
            for inv in &mut item.inventories {
                inv.resolve(ctx, content);
            }
        }
    }

    /// Replaces the items with a freshly captured inventory, keeping the
    /// unresolved items whose slots are still free; the others are dropped
    /// with a warning (§12.2).
    pub fn replace_keeping_unresolved(&mut self, fresh: Vec<InventoryItem>) -> Vec<Issue> {
        let mut ctx = Ctx::default();
        let old = std::mem::replace(&mut self.items, fresh);
        for item in old.into_iter().filter(|i| i.unresolved) {
            let taken = item
                .slots
                .iter()
                .any(|s| self.items.iter().any(|f| f.slots.contains(s)));
            if taken {
                ctx.warn(format!(
                    "unresolved item {:?} dropped: its slot is now used",
                    item.identifier()
                ));
            } else {
                self.items.push(item);
            }
        }
        ctx.issues
    }

    pub(super) fn write(&self) -> (Option<usize>, RawElement) {
        let mut out = Out::new(&self.source, "inventory");
        for item in &self.items {
            let mut o = Out::new(&item.source, "Item");
            record::put_int_list(&mut o, "i", &item.slots);
            for inv in &item.inventories {
                let (slot, el) = inv.write();
                o.child(0, slot, el);
            }
            out.child(0, item.slot, o.finish());
        }
        (self.slot, out.finish())
    }
}

// ---- health ---------------------------------------------------------------------------------

/// `health` (§5.9.5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Health {
    /// `severedjoints`: severed limb joint indices.
    pub severed_joints: Vec<i32>,
    /// Afflictions not tied to a limb.
    pub afflictions: Vec<Affliction>,
    /// One per limb-health slot.
    pub limbs: Vec<LimbHealth>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// `LimbHealth`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LimbHealth {
    /// `i`: limb-health index.
    pub index: i32,
    /// Afflictions on this limb.
    pub afflictions: Vec<Affliction>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// An `Affliction`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Affliction {
    /// `identifier`.
    pub identifier: String,
    /// `strength` (float, path S).
    pub strength: f32,
    /// The prefab is missing from the enabled content (§12.2 class 2).
    pub unresolved: bool,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

impl Affliction {
    /// A new affliction.
    pub fn new(identifier: &str, strength: f32) -> Self {
        Self {
            identifier: identifier.to_owned(),
            strength,
            ..Self::default()
        }
    }

    fn parse(ctx: &mut Ctx, el: RawElement, slot: usize) -> Self {
        Self {
            identifier: record::string(&el, "identifier"),
            strength: record::float(ctx, &el, "strength", 0.0),
            unresolved: false,
            source: record::leaf(el),
            slot: Some(slot),
        }
    }

    fn write(&self) -> RawElement {
        let mut o = Out::new(&self.source, "Affliction");
        o.string("identifier", &self.identifier);
        o.float_s("strength", self.strength);
        o.finish()
    }
}

const H_AFFLICTION: u8 = 0;
const H_LIMB: u8 = 1;

impl LimbHealth {
    /// A new limb-health slot.
    pub fn new(index: i32, afflictions: Vec<Affliction>) -> Self {
        Self {
            index,
            afflictions,
            ..Self::default()
        }
    }
}

impl Health {
    pub(super) fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let severed_joints = record::int_list(ctx, &el, "severedjoints");
        let (source, cuts) = record::split(el, |c| {
            if c.is("affliction") {
                Some(H_AFFLICTION)
            } else if c.is("limbhealth") {
                Some(H_LIMB)
            } else {
                None
            }
        });
        let mut h = Self {
            severed_joints,
            source,
            slot,
            ..Self::default()
        };
        for cut in cuts {
            if cut.rank == H_AFFLICTION {
                h.afflictions.push(Affliction::parse(ctx, cut.el, cut.slot));
                continue;
            }
            let index = record::int(ctx, &cut.el, "i", 0);
            let (src, aff) = record::split(cut.el, |c| c.is("affliction").then_some(0));
            h.limbs.push(LimbHealth {
                index,
                afflictions: aff
                    .into_iter()
                    .map(|a| Affliction::parse(ctx, a.el, a.slot))
                    .collect(),
                source: src,
                slot: Some(cut.slot),
            });
        }
        h
    }

    pub(super) fn resolve(&mut self, ctx: &mut Ctx, content: &dyn ContentIndex) {
        let all = self
            .afflictions
            .iter_mut()
            .chain(self.limbs.iter_mut().flat_map(|l| l.afflictions.iter_mut()));
        for a in all {
            a.unresolved = !content.has_affliction(&a.identifier);
            if a.unresolved {
                ctx.warn(format!("unknown affliction {:?}; kept", a.identifier));
            }
        }
    }

    /// Replaces the afflictions with freshly captured health, keeping the
    /// unresolved afflictions (§12.2): non-limb ones are appended, limb ones
    /// go back to the limb with the same index.
    pub fn replace_keeping_unresolved(&mut self, fresh: Health) {
        let source = std::mem::take(&mut self.source);
        let slot = self.slot;
        let mut old = std::mem::replace(self, fresh);
        self.source = source;
        self.slot = slot;
        // Limb slots keep their source form (unknown attributes and children).
        for limb in &mut self.limbs {
            if let Some(prev) = old.limbs.iter_mut().find(|l| l.index == limb.index) {
                limb.source = std::mem::take(&mut prev.source);
                limb.slot = prev.slot.take();
            }
        }
        self.afflictions
            .extend(old.afflictions.into_iter().filter(|a| a.unresolved));
        for limb in old.limbs {
            let kept: Vec<Affliction> = limb
                .afflictions
                .into_iter()
                .filter(|a| a.unresolved)
                .collect();
            if kept.is_empty() {
                continue;
            }
            match self.limbs.iter_mut().find(|l| l.index == limb.index) {
                Some(l) => l.afflictions.extend(kept),
                None => self.limbs.push(LimbHealth::new(limb.index, kept)),
            }
        }
    }

    pub(super) fn write(&self) -> (Option<usize>, RawElement) {
        let mut out = Out::new(&self.source, "health");
        record::put_int_list(&mut out, "severedjoints", &self.severed_joints);
        for a in self.afflictions.iter().filter(|a| a.strength > 0.0) {
            out.child(H_AFFLICTION, a.slot, a.write());
        }
        for l in &self.limbs {
            let mut o = Out::new(&l.source, "LimbHealth");
            o.int("i", i64::from(l.index));
            for a in l.afflictions.iter().filter(|a| a.strength > 0.0) {
                o.child(0, a.slot, a.write());
            }
            out.child(H_LIMB, l.slot, o.finish());
        }
        (self.slot, out.finish())
    }
}

// ---- orders ---------------------------------------------------------------------------------

/// `orders` (§5.9.6).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Orders {
    /// Current orders, highest priority first.
    pub orders: Vec<Order>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// One `order`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Order {
    /// `id`: order identifier.
    pub id: String,
    /// `priority`.
    pub priority: i32,
    /// `targettype`: 0 entity, 1 position, 2 wall section.
    pub target_type: i32,
    /// `option`.
    pub option: Option<String>,
    /// `ordergiver`: character-info identifier.
    pub order_giver: Option<i32>,
    /// `onmainsub`.
    pub on_main_sub: bool,
    /// `linkedsubindex`.
    pub linked_sub_index: Option<i32>,
    /// `targetid`: entity id in the same save's submarine.
    pub target_id: Option<u32>,
    /// `ordertarget` child.
    pub target: Option<OrderTarget>,
    /// `structureid`.
    pub structure_id: Option<u32>,
    /// `wallsectionindex`.
    pub wall_section_index: Option<i32>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// `ordertarget` of a position order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OrderTarget {
    /// `hullid`.
    pub hull_id: Option<u32>,
    /// `position`: relative to the hull if any.
    pub position: [f32; 2],
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

fn uint(el: &RawElement, name: &str) -> Option<u32> {
    el.attr(name).and_then(|v| v.trim().parse().ok())
}

impl Orders {
    pub(super) fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Self {
        let (source, cuts) = record::split(el, |c| c.is("order").then_some(0));
        let orders = cuts
            .into_iter()
            .map(|cut| {
                let mut o = Order {
                    id: record::string(&cut.el, "id"),
                    priority: record::int(ctx, &cut.el, "priority", 0),
                    target_type: record::int(ctx, &cut.el, "targettype", 0),
                    option: record::text(&cut.el, "option").map(str::to_owned),
                    order_giver: cut
                        .el
                        .attr("ordergiver")
                        .map(|_| record::int(ctx, &cut.el, "ordergiver", 0)),
                    on_main_sub: record::boolean(ctx, &cut.el, "onmainsub", false),
                    linked_sub_index: cut
                        .el
                        .attr("linkedsubindex")
                        .map(|_| record::int(ctx, &cut.el, "linkedsubindex", 0)),
                    target_id: uint(&cut.el, "targetid"),
                    structure_id: uint(&cut.el, "structureid"),
                    wall_section_index: cut
                        .el
                        .attr("wallsectionindex")
                        .map(|_| record::int(ctx, &cut.el, "wallsectionindex", 0)),
                    slot: Some(cut.slot),
                    ..Order::default()
                };
                let (src, targets) = record::split(cut.el, |c| c.is("ordertarget").then_some(0));
                o.source = src;
                o.target = targets.into_iter().last().map(|t| OrderTarget {
                    hull_id: uint(&t.el, "hullid"),
                    position: record::vec2(ctx, &t.el, "position").unwrap_or_default(),
                    source: record::leaf(t.el),
                    slot: Some(t.slot),
                });
                o
            })
            .collect();
        Self {
            orders,
            source,
            slot,
        }
    }

    pub(super) fn write(&self) -> RawElement {
        let mut out = Out::new(&self.source, "orders");
        for o in &self.orders {
            let mut w = Out::new(&o.source, "order");
            w.string("id", &o.id);
            w.int("priority", i64::from(o.priority));
            w.int("targettype", i64::from(o.target_type));
            w.opt("option", o.option.as_deref(), Out::string);
            w.opt("ordergiver", o.order_giver.map(i64::from), Out::int);
            if o.on_main_sub {
                w.bool_x("onmainsub", true);
            } else {
                w.remove("onmainsub");
            }
            w.opt(
                "linkedsubindex",
                o.linked_sub_index.map(i64::from),
                Out::int,
            );
            w.opt("targetid", o.target_id.map(i64::from), Out::int);
            w.opt("structureid", o.structure_id.map(i64::from), Out::int);
            w.opt(
                "wallsectionindex",
                o.wall_section_index.map(i64::from),
                Out::int,
            );
            if let Some(t) = &o.target {
                let mut tw = Out::new(&t.source, "ordertarget");
                tw.opt("hullid", t.hull_id.map(i64::from), Out::int);
                record::put_vec2(&mut tw, "position", t.position);
                w.child(0, t.slot, tw.finish());
            }
            out.child(0, o.slot, w.finish());
        }
        out.finish()
    }
}
