// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a campaign keeps of the DLC besides its locations: research, items
//! taken out of outposts, the ids of generators.
//!
//! Rules: `docs/specs/home-harbor/01-data-and-saves.md` §5–§7.

use abyssal_content::home_harbor::HomeHarbor;
use abyssal_content::home_harbor::modules::SwapStorage;
use abyssal_content::home_harbor::research::{ResearchFacts, ResearchState, Technology};
use abyssal_formats::save::session::{Campaign, MetaValue, Metadata};
use abyssal_xml::{RawElement, values};

use super::outpost::raw;
use super::spreading::Settlers;
use crate::campaign::talents::{forget_recipe, learn_recipe};
use crate::map::CampaignMap;

const RESEARCH: &str = "ResearchManager";
const SWAPS: &str = "ItemSwapStorage";
const LAST_ID: &str = "LastAssignedUniqueId";
const HAS_OWNED: &str = "PlayerHasOwnedOutpost";
const SHORTCUTS: &str = "ShortcutsUnlocked";
const SPREADING: &str = "DescendantsSpreadingEnabled";
const SPREADING_STEPS: &str = "DescendantsWorldStepsPerSpreadAttempt";
const SPREADING_DISTANCE: &str = "DescendantsMaxDistanceFromShortcut";
const SPREADING_LEFT: &str = "DescendantsToAdd";

/// The DLC's part of a campaign.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// Technologies; `None`: nobody has asked for them yet.
    research: Option<ResearchState>,
    /// Items taken out of outposts.
    pub swaps: SwapStorage,
    /// The last id a generator got.
    pub last_id: i32,
    /// The player has an outpost, or had one the save tells of.
    pub has_owned: bool,
    /// The shortcuts across the map can be used.
    pub shortcuts_open: bool,
    /// How far the Descendants spread.
    pub settlers: Settlers,
}

/// What research asks of the campaign.
pub struct Facts<'a> {
    /// The map with the player's outposts.
    pub map: &'a CampaignMap,
    /// The campaign's metadata.
    pub metadata: &'a Metadata,
}

impl ResearchFacts for Facts<'_> {
    fn tier_unlocked(&self, tier: &str) -> bool {
        let known = self.map.discovered.iter();
        known
            .filter_map(|&l| self.map.locations.get(l)?.outpost.as_ref())
            .filter(|o| o.player_owned)
            .flat_map(|o| &o.generators)
            .any(|g| g.active && g.def.tiers.iter().any(|t| t.eq_ignore_ascii_case(tier)))
    }

    fn metadata(&self, key: &str) -> bool {
        matches!(self.metadata.get(key), Some(MetaValue::Bool(true)))
    }
}

impl Progress {
    /// Reads it from the campaign of a save; `None` without the DLC.
    pub fn load(
        data: &HomeHarbor,
        known_item: &dyn Fn(&str) -> bool,
        campaign: &mut Campaign,
        map: &CampaignMap,
    ) -> Option<Self> {
        if data.resources.is_empty() {
            return None;
        }
        let mut errors = Vec::new();
        let el = campaign.source.element();
        let attr = |name: &str| el.and_then(|e| e.attr(name)).unwrap_or("").trim();
        let child = |name: &str| Some(el?.child(name)?.to_element());
        let mut out = Self {
            last_id: values::parse_i32(attr(LAST_ID)).unwrap_or(0),
            has_owned: values::parse_bool(attr(HAS_OWNED)).unwrap_or(false) || owns_outpost(map),
            shortcuts_open: values::parse_bool(attr(SHORTCUTS)).unwrap_or(false),
            ..Self::default()
        };
        // Older saves only tell of the shortcuts.
        let spread = values::parse_bool(attr(SPREADING));
        out.settlers.on = spread.unwrap_or(out.shortcuts_open);
        if let Ok(n) = values::parse_i32(attr(SPREADING_STEPS)) {
            out.settlers.every = n.max(1);
        }
        if let Ok(n) = values::parse_i32(attr(SPREADING_DISTANCE)) {
            out.settlers.distance = n.max(0);
        }
        let left = attr(SPREADING_LEFT).split(',').map(|n| n.trim().parse());
        let left: Result<Vec<i32>, _> = left.collect();
        out.settlers.left = left.ok().filter(|l| !l.is_empty());
        if let Some(el) = child(SWAPS) {
            out.swaps = SwapStorage::load(&el, known_item, &mut errors);
        }
        let mut recipes = Vec::new();
        if let Some(el) = child(RESEARCH) {
            let (research, new) = ResearchState::load(data, &el, &mut errors);
            out.research = Some(research);
            recipes = new;
        }
        for item in recipes {
            learn_recipe(campaign, item);
        }
        for e in errors {
            tracing::error!("save: {e}");
        }
        Some(out)
    }

    /// Writes it into the campaign's element.
    pub fn write(&self, campaign: &mut Campaign) {
        let source = &mut campaign.source;
        if self.last_id != 0 || source.element().is_some_and(|e| e.attr(LAST_ID).is_some()) {
            source.set_attr(LAST_ID, &self.last_id.to_string());
        }
        let yes = |on: bool| if on { "true" } else { "false" };
        source.set_attr(HAS_OWNED, yes(self.has_owned));
        source.set_attr(SHORTCUTS, yes(self.shortcuts_open));
        let s = &self.settlers;
        source.set_attr(SPREADING, yes(s.on));
        if s.every > 0 {
            source.set_attr(SPREADING_STEPS, &s.every.to_string());
        }
        if s.distance >= 0 {
            source.set_attr(SPREADING_DISTANCE, &s.distance.to_string());
        }
        if let Some(left) = &s.left {
            let left: Vec<String> = left.iter().map(i32::to_string).collect();
            source.set_attr(SPREADING_LEFT, &left.join(","));
        }
        let had = |name: &str| {
            let el = campaign.source.element();
            el.is_some_and(|e| e.child(name).is_some())
        };
        let mut new: Vec<RawElement> = Vec::new();
        if self.swaps != SwapStorage::default() || had(SWAPS) {
            new.push(raw(&self.swaps.save()));
        }
        new.extend(self.research.iter().map(|r| raw(&r.save())));
        for el in new {
            campaign.source.set_child(el);
        }
    }

    /// The technologies.
    pub fn research(&mut self, data: &HomeHarbor, campaign: &mut Campaign) -> &mut ResearchState {
        self.research.get_or_insert_with(|| {
            let (state, recipes) = ResearchState::new(data);
            for item in recipes {
                learn_recipe(campaign, item);
            }
            state
        })
    }

    /// Whether a technology is finished.
    pub fn has_finished(&self, data: &HomeHarbor, technology: &str) -> bool {
        match &self.research {
            Some(r) => r.is_finished(technology),
            None => ResearchState::new(data).0.is_finished(technology),
        }
    }

    /// Whether a technology is finished or some points have gone to it.
    pub fn has_begun(&self, data: &HomeHarbor, technology: &str) -> bool {
        match &self.research {
            Some(r) => r.has_begun(technology),
            None => ResearchState::new(data).0.has_begun(technology),
        }
    }

    /// The technology the points go to.
    pub fn active(&self) -> Option<&str> {
        self.research.as_ref()?.active.as_deref()
    }

    /// Finishes a technology at once.
    pub fn unlock(&mut self, data: &HomeHarbor, campaign: &mut Campaign, t: &Technology) {
        for item in self.research(data, campaign).unlock(data, t) {
            learn_recipe(campaign, item);
        }
    }

    /// The points go to this technology from now on.
    pub fn select(&mut self, data: &HomeHarbor, campaign: &mut Campaign, t: &Technology) {
        self.research(data, campaign).select(t);
    }

    /// Nothing is researched.
    pub fn cancel(&mut self) {
        if let Some(r) = &mut self.research {
            r.active = None;
        }
    }

    /// Points a technology has.
    pub fn points(&self, technology: &str) -> i32 {
        let all = self.research.iter().flat_map(|r| &r.list);
        let found = { all }.find(|r| r.technology.eq_ignore_ascii_case(technology));
        found.map_or(0, |r| r.progress)
    }

    /// The research points of the last world steps come in (also none: what
    /// cannot be researched any more is given up); a finished technology
    /// teaches its recipes.
    pub fn add_points(
        &mut self,
        data: &HomeHarbor,
        campaign: &mut Campaign,
        map: &CampaignMap,
        points: i32,
    ) {
        let facts = Facts {
            map,
            metadata: &campaign.metadata,
        };
        let state = self.research.as_mut();
        let recipes = state.map_or_else(Vec::new, |r| r.add_points(data, points, &facts));
        for item in recipes {
            learn_recipe(campaign, item);
        }
    }

    /// An outpost has become the player's, or is not any more.
    pub fn outposts_changed(&mut self, map: &CampaignMap) {
        self.has_owned = owns_outpost(map);
    }

    /// The story starts over: technologies that hang on it are forgotten.
    pub fn reset_story(&mut self, data: &HomeHarbor, campaign: &mut Campaign) {
        let state = self.research.as_mut();
        for item in state.map_or_else(Vec::new, |r| r.reset_metadata(data)) {
            forget_recipe(campaign, &item);
        }
    }
}

pub(super) fn owns_outpost(map: &CampaignMap) -> bool {
    let outposts = map.locations.iter().filter_map(|l| l.outpost.as_ref());
    outposts.into_iter().any(|o| o.player_owned)
}
