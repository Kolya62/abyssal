// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The session document (`gamesession.xml`) of a save as a typed model that
//! writes back losslessly, and the players' characters of a multiplayer save.
//! Rules: `docs/specs/save-format.md` §4, §5, §9, §12.2–§12.6;
//! `docs/specs/net-campaign.md` §15.
//!
//! Every record keeps its [`Source`]: the element it was read from, with its
//! unknown attributes and children in place. Writing starts from the source
//! and updates only the known values whose text no longer reads back to the
//! model's value, so an unchanged document is written byte for byte (§12.3,
//! §12.4). Records created by Abyssal have no source and get the original's
//! layout. Legacy forms are migrated on write (§12.5).

mod campaign;
mod character;
mod players;
mod record;

use std::cmp::Ordering;

use abyssal_xml::{RawDocument, RawElement};

pub use campaign::{
    Campaign, CampaignKind, Cargo, CargoItem, Creature, Creatures, EventLog, EventManager,
    LogEntry, LoggedEvent, MAX_MONEY, MapData, MetaEntry, MetaValue, Metadata, Opaque,
    PendingUpgrade, PetBehavior, SettingsRecord, Stats, UnlockedRecipe, UpgradeManager, Wallet,
};
pub use character::{
    Affliction, CharacterInfo, Crew, Head, Health, Inventory, InventoryItem, Job, LimbHealth,
    Order, OrderTarget, Orders, SavedStat, SavedStats, Skill, Talent, Talents,
};
pub use players::{CharacterData, PlayerRecord, UNAUTHENTICATED, same_account, same_address};
pub use record::{Issue, Level, Source};

use record::{Ctx, Out};

/// The version Abyssal reproduces (`save-format.md` §1).
pub const TARGET_VERSION: GameVersion = GameVersion([1, 15, 41, 0]);

/// Error that refuses a session document as the original does (§7, §11).
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// Not well-formed XML.
    #[error("invalid session document: {0}")]
    Xml(#[from] abyssal_xml::XmlError),
    /// No root attribute named exactly `version` (§9.1).
    #[error("the save is not compatible with this version (no version attribute)")]
    Incompatible,
    /// The campaign element has no `map` (§5.2 step 3).
    #[error("the save was made with an older, incompatible version (no map)")]
    NoMap,
    /// A crew character without `speciesname` (§5.9.1).
    #[error("character {0:?} has no species name")]
    NoSpecies(String),
}

/// A game version `major.minor[.build[.revision]]` (`xml-reading.md` §4.9);
/// missing parts are −1 and sort first, like .NET versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GameVersion(pub [i64; 4]);

impl GameVersion {
    /// Parses `a.b[.c[.d]]` with non-negative parts.
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.trim().split('.').collect();
        if !(2..=4).contains(&parts.len()) {
            return None;
        }
        let mut out = [-1_i64; 4];
        for (slot, part) in out.iter_mut().zip(&parts) {
            let n: i64 = part.trim().parse().ok()?;
            if !(0..=i64::from(i32::MAX)).contains(&n) {
                return None;
            }
            *slot = n;
        }
        Some(Self(out))
    }
}

impl Ord for GameVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl PartialOrd for GameVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl std::fmt::Display for GameVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self
            .0
            .iter()
            .take_while(|p| **p >= 0)
            .map(i64::to_string)
            .collect();
        f.write_str(&parts.join("."))
    }
}

/// Writes a version attribute, keeping equal source text.
fn put_version(out: &mut Out, name: &str, v: GameVersion) {
    if out.el.attr(name).and_then(GameVersion::parse) != Some(v) {
        out.el.set_attr(name, v.to_string());
    }
}

/// An owned submarine (`ownedsubmarines` child, §5.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OwnedSub {
    /// `name`: locates `<name>.sub` in the archive.
    pub name: String,
    /// Source form (any element name is accepted).
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// A permadeath record (`permadeaths/account`, multiplayer data, §5.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Permadeath {
    /// `id`: an account id text.
    pub account_id: String,
    /// `permadeathcount`.
    pub count: i32,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

/// Layout of the document around the root.
#[derive(Debug, Clone, PartialEq)]
struct Layout {
    prolog: String,
    epilog: String,
    newline: String,
    indent: String,
}

impl Layout {
    /// Takes the document apart: what is around the root, and the root.
    fn split(doc: RawDocument) -> (Self, RawElement) {
        let layout = Self {
            prolog: doc.prolog,
            epilog: doc.epilog,
            newline: doc.newline,
            indent: doc.indent,
        };
        (layout, doc.root)
    }

    /// Puts it around a root again.
    fn wrap(&self, root: RawElement) -> RawDocument {
        RawDocument {
            prolog: self.prolog.clone(),
            root,
            epilog: self.epilog.clone(),
            newline: self.newline.clone(),
            indent: self.indent.clone(),
        }
    }
}

impl Default for Layout {
    fn default() -> Self {
        let d = RawDocument::with_declaration(RawElement::new("x"));
        Self {
            prolog: d.prolog,
            epilog: d.epilog,
            newline: d.newline,
            indent: d.indent,
        }
    }
}

/// The session document (§5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// `savetime`: Unix seconds (UTC).
    pub save_time: i64,
    /// `currentlocation`: the location name text key.
    pub current_location: String,
    /// `currentlocationnameformatindex` (−1 = none).
    pub current_location_name_format_index: i32,
    /// `locationtype`.
    pub location_type: String,
    /// `nextleveltype` (enum name).
    pub next_level_type: String,
    /// `accentcolor` as written, when present.
    pub accent_color: Option<String>,
    /// `ismultiplayer`.
    pub is_multiplayer: bool,
    /// `version`: the writing game's version (§9.4, §12.6).
    pub version: GameVersion,
    /// `submarine`: the current submarine's name.
    pub submarine: String,
    /// `mapseed`, written only when a map exists.
    pub map_seed: Option<String>,
    /// `selectedcontentpackagenames` (legacy `selectedcontentpackages`
    /// folded in, §9.3).
    pub content_packages: Vec<String>,
    /// `respawnmode` (enum name, `None` in single player).
    pub respawn_mode: String,
    /// `campaignid`: the server's number for a multiplayer campaign.
    pub campaign_id: Option<i32>,
    /// `ownedsubmarines` children.
    pub owned_submarines: Vec<OwnedSub>,
    /// `permadeaths` children.
    pub permadeaths: Vec<Permadeath>,
    /// The campaign element of either kind.
    pub campaign: Option<Campaign>,
    /// Root source form.
    pub source: Source,
    /// Source form of `ownedsubmarines`.
    pub owned_source: Source,
    /// Position of `ownedsubmarines`.
    pub owned_slot: Option<usize>,
    /// Source form of `permadeaths`.
    pub permadeaths_source: Source,
    /// Position of `permadeaths`.
    pub permadeaths_slot: Option<usize>,
    layout: Layout,
}

// Child kinds of the root, in the original's write order.
const R_OWNED: u8 = 0;
const R_PERMADEATHS: u8 = 1;
const R_CAMPAIGN: u8 = 2;

/// Content lookups used to find unresolved records (§12.2 class 2). Every
/// method answers "does this content exist"; the defaults say yes.
pub trait ContentIndex {
    /// An item prefab.
    fn has_item(&self, _identifier: &str) -> bool {
        true
    }
    /// An affliction prefab.
    fn has_affliction(&self, _identifier: &str) -> bool {
        true
    }
    /// A talent prefab.
    fn has_talent(&self, _identifier: &str) -> bool {
        true
    }
    /// A job prefab.
    fn has_job(&self, _identifier: &str) -> bool {
        true
    }
    /// An upgrade category and module.
    fn has_upgrade(&self, _category: &str, _prefab: &str) -> bool {
        true
    }
    /// A personality trait (also tried with spaces removed).
    fn has_personality(&self, _identifier: &str) -> bool {
        true
    }
    /// A character species.
    fn has_species(&self, _identifier: &str) -> bool {
        true
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// A new session without source: written in the original's layout
    /// (BOM, declaration, platform line breaks, two-space indentation).
    pub fn new() -> Self {
        Self {
            save_time: 0,
            current_location: String::new(),
            current_location_name_format_index: -1,
            location_type: String::new(),
            next_level_type: "Outpost".to_owned(),
            accent_color: None,
            is_multiplayer: false,
            version: TARGET_VERSION,
            submarine: String::new(),
            map_seed: None,
            content_packages: Vec::new(),
            respawn_mode: "None".to_owned(),
            campaign_id: None,
            owned_submarines: Vec::new(),
            permadeaths: Vec::new(),
            campaign: None,
            source: Source::default(),
            owned_source: Source::default(),
            owned_slot: None,
            permadeaths_source: Source::default(),
            permadeaths_slot: None,
            layout: Layout::default(),
        }
    }

    /// Parses a session document; returns the model and the reported issues
    /// (§5, §9). Fatal problems are errors as in the original (§11).
    pub fn parse(bytes: &[u8]) -> Result<(Self, Vec<Issue>), SessionError> {
        let doc = RawDocument::parse_bytes(bytes)?;
        let mut ctx = Ctx::default();
        let session = Self::from_document(doc, &mut ctx)?;
        Ok((session, ctx.issues))
    }

    fn from_document(doc: RawDocument, ctx: &mut Ctx) -> Result<Self, SessionError> {
        let (layout, root) = Layout::split(doc);
        ctx.enter(root.name().to_owned());
        // §9.1: the compatibility test uses the exact attribute name.
        let Some(version_text) = root.attr_exact("version") else {
            return Err(SessionError::Incompatible);
        };
        let version = GameVersion::parse(version_text).unwrap_or_else(|| {
            ctx.error(format!("version: invalid version {version_text:?}"));
            TARGET_VERSION
        });
        if version > TARGET_VERSION {
            ctx.warn(format!(
                "saved by a newer version ({version}); newer data is kept but not used"
            ));
        }
        let packages =
            super::SaveRecord::from_root(std::path::Path::new(""), &root.to_element()).packages;
        let mut session = Self {
            save_time: root
                .attr("savetime")
                .and_then(super::parse_save_time)
                .unwrap_or(0),
            current_location: record::string(&root, "currentlocation"),
            current_location_name_format_index: record::int(
                ctx,
                &root,
                "currentlocationnameformatindex",
                -1,
            ),
            location_type: record::string(&root, "locationtype"),
            next_level_type: record::text(&root, "nextleveltype")
                .unwrap_or("LocationConnection")
                .to_owned(),
            accent_color: root.attr("accentcolor").map(str::to_owned),
            is_multiplayer: record::boolean(ctx, &root, "ismultiplayer", false),
            version,
            submarine: record::string(&root, "submarine"),
            map_seed: root.attr("mapseed").map(str::to_owned),
            content_packages: packages,
            respawn_mode: record::text(&root, "respawnmode")
                .unwrap_or("None")
                .to_owned(),
            campaign_id: root
                .attr("campaignid")
                .map(|_| record::int(ctx, &root, "campaignid", 0)),
            owned_submarines: Vec::new(),
            permadeaths: Vec::new(),
            campaign: None,
            source: Source::default(),
            owned_source: Source::default(),
            owned_slot: None,
            permadeaths_source: Source::default(),
            permadeaths_slot: None,
            layout,
        };
        let (source, cuts) = record::split(root, |c| {
            if c.name() == "ownedsubmarines" {
                Some(R_OWNED)
            } else if c.is("permadeaths") {
                Some(R_PERMADEATHS)
            } else {
                CampaignKind::of(c).map(|_| R_CAMPAIGN)
            }
        });
        session.source = source;
        for cut in cuts {
            match cut.rank {
                R_OWNED => {
                    let (src, subs) = record::split(cut.el, |_| Some(0));
                    session.owned_source = src;
                    session.owned_slot = Some(cut.slot);
                    session.owned_submarines = subs
                        .into_iter()
                        .map(|s| OwnedSub {
                            name: record::string(&s.el, "name"),
                            source: record::leaf(s.el),
                            slot: Some(s.slot),
                        })
                        .collect();
                }
                R_PERMADEATHS => {
                    ctx.enter("permadeaths".to_owned());
                    let (src, accounts) =
                        record::split(cut.el, |c| (c.name() == "account").then_some(0));
                    session.permadeaths_source = src;
                    session.permadeaths_slot = Some(cut.slot);
                    for a in accounts {
                        let id = a.el.attr_exact("id").unwrap_or_default().to_owned();
                        let count =
                            a.el.attr_exact("permadeathcount")
                                .and_then(|v| abyssal_xml::values::parse_i32(v).ok());
                        match count {
                            Some(count) if !id.is_empty() => session.permadeaths.push(Permadeath {
                                account_id: id,
                                count,
                                source: record::leaf(a.el),
                                slot: Some(a.slot),
                            }),
                            _ => ctx.warn("skipped a permadeath record with a bad value"),
                        }
                    }
                    ctx.leave();
                }
                _ => {
                    if session.campaign.is_some() {
                        ctx.warn("duplicate campaign element; the last one is used");
                    }
                    let kind = CampaignKind::of(&cut.el).unwrap_or_default();
                    session.campaign = Some(Campaign::parse(ctx, cut.el, cut.slot, kind)?);
                }
            }
        }
        ctx.leave();
        Ok(session)
    }

    /// Finds unresolved records (content missing from the enabled set) and
    /// marks those that matter for writing; each is reported once (§12.2).
    pub fn resolve(&mut self, content: &dyn ContentIndex) -> Vec<Issue> {
        let mut ctx = Ctx::default();
        if let Some(c) = &mut self.campaign {
            c.resolve(&mut ctx, content);
        }
        ctx.issues
    }

    /// Applies the version stamp rule of §12.6 for a save written by
    /// Abyssal's runtime: the root `version` and every `Talents/@version`
    /// become the higher of `game` and the loaded value. Call it only when
    /// the data under those stamps went through Abyssal's migrating loaders
    /// (§12.6); a pure pass-through keeps the loaded stamps. The map is
    /// opaque and keeps its own stamp.
    pub fn stamp_versions(&mut self, game: GameVersion) {
        self.version = self.version.max(game);
        if let Some(c) = &mut self.campaign {
            for ch in &mut c.crew.characters {
                ch.talents.stamp(game);
            }
            for cr in &mut c.creatures.list {
                if let Some(info) = &mut cr.character_info {
                    info.talents.stamp(game);
                }
            }
        }
    }

    /// The document as a lossless XML tree.
    pub fn to_document(&self) -> RawDocument {
        let mut out = Out::new(
            &self.source,
            self.source
                .element()
                .map_or("Gamesession", RawElement::name),
        );
        // Attributes in the original's write order (§5.1).
        let cur_save_time = out.el.attr("savetime").and_then(super::parse_save_time);
        if cur_save_time != Some(self.save_time)
            || out
                .el
                .attr("savetime")
                .is_some_and(|v| v.trim().parse::<i64>().is_err())
        {
            // §12.6: always the Unix form, never the tagged form.
            out.el.set_attr("savetime", self.save_time.to_string());
        }
        out.string("currentlocation", &self.current_location);
        out.int(
            "currentlocationnameformatindex",
            i64::from(self.current_location_name_format_index),
        );
        out.string("locationtype", &self.location_type);
        out.string("nextleveltype", &self.next_level_type);
        out.opt("accentcolor", self.accent_color.as_deref(), Out::string);
        out.bool_x("ismultiplayer", self.is_multiplayer);
        put_version(&mut out, "version", self.version);
        out.string("submarine", &self.submarine);
        out.opt("mapseed", self.map_seed.as_deref(), Out::string);
        // §9.3, §12.5: the legacy path list is folded into the names.
        out.remove("selectedcontentpackages");
        let same_packages = out
            .el
            .attr("selectedcontentpackagenames")
            .is_some_and(|cur| super::split_package_names(cur) == self.content_packages);
        if !same_packages {
            let joined = self
                .content_packages
                .iter()
                .map(|p| p.replace('|', "\\|"))
                .collect::<Vec<_>>()
                .join("|");
            out.el.set_attr("selectedcontentpackagenames", joined);
        }
        out.string("respawnmode", &self.respawn_mode);
        out.opt("campaignid", self.campaign_id.map(i64::from), Out::int);

        let mut owned = Out::new(&self.owned_source, "ownedsubmarines");
        for sub in &self.owned_submarines {
            let name = sub.source.element().map_or("sub", RawElement::name);
            let mut o = Out::new(&sub.source, name);
            o.string("name", &sub.name);
            owned.child(0, sub.slot, o.finish());
        }
        out.child(R_OWNED, self.owned_slot, owned.finish());

        let mut deaths = Out::new(&self.permadeaths_source, "permadeaths");
        for d in &self.permadeaths {
            let mut o = Out::new(&d.source, "account");
            o.string("id", &d.account_id);
            o.int("permadeathcount", i64::from(d.count));
            deaths.child(0, d.slot, o.finish());
        }
        out.child(R_PERMADEATHS, self.permadeaths_slot, deaths.finish());

        if let Some(c) = &self.campaign {
            let (slot, el) = c.write();
            out.child(R_CAMPAIGN, slot, el);
        }
        self.layout.wrap(out.finish())
    }

    /// The document's bytes (§4.1).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_document().to_bytes()
    }
}

#[cfg(test)]
mod tests;
