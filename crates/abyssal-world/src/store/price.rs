// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Buy and sell prices, the reputation modifier and the reputation effect
//! the store screen shows.
//!
//! Rules: `docs/specs/store.md` §4 (all arithmetic in 32-bit float in the
//! spec's order), §3.8 (pricing faction), §9.3 (reputation effect).

use super::content::{StoreItem, StoreSettings};
use super::id_eq;
use super::model::StoreRecord;

/// A faction's standing in the campaign (§2.5).
#[derive(Debug, Clone, PartialEq)]
pub struct FactionStanding {
    /// Faction identifier.
    pub identifier: String,
    /// Current reputation.
    pub value: f32,
    /// Minimum reputation (int, §4.3).
    pub min: i32,
    /// Maximum reputation (int).
    pub max: i32,
}

/// Talent stat types the stores read (§2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatType {
    /// `StoreBuyMultiplierAffiliated`.
    StoreBuyMultiplierAffiliated,
    /// `StoreBuyMultiplier`.
    StoreBuyMultiplier,
    /// `StoreSellMultiplier`.
    StoreSellMultiplier,
    /// `ExtraSpecialSalesCount`.
    ExtraSpecialSalesCount,
}

/// One crew character's stat values (`character-info.md` §4.7).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CrewMemberStats {
    /// Current (non-saved) values from talent abilities.
    pub current: Vec<(StatType, f32)>,
    /// Saved (permanent) values keyed by (stat, identifier).
    pub saved: Vec<(StatType, String, f32)>,
}

impl CrewMemberStats {
    fn current(&self, stat: StatType) -> f32 {
        self.current
            .iter()
            .filter(|(s, _)| *s == stat)
            .map(|(_, v)| *v)
            .sum()
    }

    fn saved(&self, stat: StatType, id: &str) -> f32 {
        self.saved
            .iter()
            .filter(|(s, i, _)| *s == stat && id_eq(i, id))
            .map(|(_, _, v)| *v)
            .sum()
    }
}

/// The crew's stat values (empty = no crew characters).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CrewStats {
    /// Crew characters in crew order.
    pub members: Vec<CrewMemberStats>,
}

impl CrewStats {
    /// Crew without any talent values (`n` characters).
    pub fn without_talents(n: usize) -> Self {
        Self {
            members: vec![CrewMemberStats::default(); n],
        }
    }

    /// The crew has characters.
    pub fn has_crew(&self) -> bool {
        !self.members.is_empty()
    }

    fn max(&self, f: impl Fn(&CrewMemberStats) -> f32) -> f32 {
        self.members.iter().map(f).fold(f32::NEG_INFINITY, f32::max)
    }

    /// The largest `ExtraSpecialSalesCount` of any crew character,
    /// truncated (0 without crew, §3.6).
    pub fn extra_special_sales(&self) -> i32 {
        if !self.has_crew() {
            return 0;
        }
        self.max(|m| m.current(StatType::ExtraSpecialSalesCount)) as i32
    }
}

/// `lerp(a, b, t)` = a + (b − a) × t, unclamped, in float.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Truncation with the target runtime's conversion: NaN and out-of-range
/// values become the smallest int, so the price floors at 1 (§4).
fn price_of(x: f32) -> i32 {
    // 2^31 as f32.
    const LIMIT: f32 = 2_147_483_648.0;
    if !x.is_finite() || x >= LIMIT || x < -LIMIT {
        return 1;
    }
    (x as i32).max(1)
}

/// Round half to even (the original's `Math.Round`).
fn round_even(x: f32) -> i32 {
    x.round_ties_even() as i32
}

/// The inputs of the price formulas (§4).
#[derive(Debug, Clone, Copy)]
pub struct Pricing<'a> {
    /// The store settings of the store's location type.
    pub settings: &'a StoreSettings,
    /// The campaign's factions with their reputation.
    pub factions: &'a [FactionStanding],
    /// The location's primary faction.
    pub location_faction: Option<&'a str>,
    /// The campaign setting `ShopPriceMultiplier`.
    pub shop_multiplier: f32,
    /// Crew stat values.
    pub crew: &'a CrewStats,
}

/// The colour of the reputation effect text (§9.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectColor {
    /// `ColorReputationNeutral`.
    Neutral,
    /// `ColorReputationLow`.
    Low,
    /// `ColorReputationHigh`.
    High,
}

impl<'a> Pricing<'a> {
    /// The store's pricing faction (§3.8): its merchant faction, else the
    /// location's primary faction.
    pub fn pricing_faction(&self, store: &'a StoreRecord) -> Option<&'a str> {
        if store.merchant_faction.trim().is_empty() {
            self.location_faction.filter(|f| !f.is_empty())
        } else {
            Some(store.merchant_faction.as_str())
        }
    }

    /// The standing of a faction.
    pub fn standing(&self, faction: &str) -> Option<&FactionStanding> {
        self.factions.iter().find(|f| id_eq(&f.identifier, faction))
    }

    /// The reputation modifier (§4.3).
    pub fn reputation_modifier(&self, store: &StoreRecord, buying: bool) -> f32 {
        let Some(f) = self.pricing_faction(store).and_then(|id| self.standing(id)) else {
            return 1.0;
        };
        let s = self.settings;
        let v = f.value;
        if v > 0.0 {
            let t = v / f.max as f32;
            if buying {
                lerp(1.0, 1.0 - s.max_reputation_modifier, t)
            } else {
                lerp(1.0, 1.0 + s.max_reputation_modifier, t)
            }
        } else {
            let t = v / f.min as f32;
            if buying {
                lerp(1.0, 1.0 + s.min_reputation_modifier, t)
            } else {
                lerp(1.0, 1.0 - s.min_reputation_modifier, t)
            }
        }
    }

    /// "Positive affiliation" with a faction: its reputation is strictly
    /// higher than every other faction's (§4.1 step 9).
    pub fn affiliation_positive(&self, faction: &str) -> bool {
        let Some(f) = self.standing(faction) else {
            return false;
        };
        self.factions
            .iter()
            .filter(|o| !id_eq(&o.identifier, &f.identifier))
            .all(|o| f.value > o.value)
    }

    /// The per-unit buy price (§4.1). `deal` = apply the daily special
    /// discount (false gives the struck-through "undiscounted" price).
    pub fn buy_price(&self, store: &StoreRecord, item: &StoreItem, deal: bool) -> i32 {
        let Some(info) = item.price_info(&store.key) else {
            return price_of(0.0);
        };
        let s = self.settings;
        let mut x = s.buy_price_modifier * info.price as f32;
        x *= (100.0 + store.price_modifier as f32) / 100.0;
        x *= info.buying_multiplier;
        if deal && store.is_special(&item.identifier) {
            x *= s.daily_special_price_modifier;
        }
        if store.is_requested(&item.identifier) {
            x *= s.request_good_buy_price_modifier;
        }
        x *= self.reputation_modifier(store, true);
        x *= self.shop_multiplier;
        let crew = self.crew;
        if crew.has_crew() {
            use StatType::{StoreBuyMultiplier as Buy, StoreBuyMultiplierAffiliated as Aff};
            if let Some(faction) = self.pricing_faction(store)
                && self.affiliation_positive(faction)
            {
                x *= 1.0 - crew.max(|m| m.current(Aff));
                x *= 1.0 - crew.max(|m| m.saved(Aff, "all"));
                let faction_extra = info
                    .required_faction
                    .as_deref()
                    .is_some_and(|r| id_eq(r, faction))
                    && !item.has_tag(faction);
                x *= 1.0
                    - crew.max(|m| {
                        let mut sum: f32 = item.tags.iter().map(|t| m.saved(Aff, t)).sum();
                        if faction_extra {
                            sum += m.saved(Aff, faction);
                        }
                        sum
                    });
            }
            x *= 1.0 - crew.max(|m| m.current(Buy));
            x *= 1.0 - crew.max(|m| item.tags.iter().map(|t| m.saved(Buy, t)).sum());
        }
        price_of(x)
    }

    /// The per-unit sell price (§4.2). `deal` = apply the requested-good
    /// factor.
    pub fn sell_price(&self, store: &StoreRecord, item: &StoreItem, deal: bool) -> i32 {
        let base = item.price_info(&store.key).map_or(0, |i| i.price);
        let s = self.settings;
        let mut x = s.sell_price_modifier * base as f32;
        x *= (100.0 - store.price_modifier as f32) / 100.0;
        if deal && store.is_requested(&item.identifier) {
            x *= s.request_good_price_modifier;
        }
        x *= self.reputation_modifier(store, false);
        let crew = self.crew;
        if crew.has_crew() {
            use StatType::StoreSellMultiplier as Sell;
            x *= 1.0 + crew.max(|m| m.current(Sell));
            x *= 1.0
                + crew.max(|m| {
                    item.tags.iter().map(|t| m.saved(Sell, t)).sum::<f32>() + m.saved(Sell, "all")
                });
        }
        price_of(x)
    }

    /// The reputation effect of the store screen (§9.3): the rounded
    /// percentage and its colour.
    pub fn reputation_effect(&self, store: &StoreRecord, buying: bool) -> (i32, EffectColor) {
        let r = round_even((self.reputation_modifier(store, buying) - 1.0) * 100.0);
        let color = match (r, buying) {
            (0, _) => EffectColor::Neutral,
            (r, true) if r > 0 => EffectColor::Low,
            (_, true) => EffectColor::High,
            (r, false) if r > 0 => EffectColor::High,
            (_, false) => EffectColor::Low,
        };
        (r, color)
    }
}

/// The text of a reputation effect: "+r%" for r > 0, "r%" otherwise.
pub fn effect_text(r: i32) -> String {
    if r > 0 {
        format!("+{r}%")
    } else {
        format!("{r}%")
    }
}
