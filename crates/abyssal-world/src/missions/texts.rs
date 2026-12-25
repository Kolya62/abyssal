// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the player reads about a mission: its description, reward and
//! reputation lines with every variable filled in. The map list, the
//! Mission tab, the message boxes and the round summary all use these.
//!
//! Rules: `docs/specs/missions.md` §2.5, §7.2 (`[monster]`), §7.3 (cargo
//! rewards), §7.6 (the resources of mineral missions), §9.1.

use abyssal_content::missions::{MissionClass, MissionPrefab};
use abyssal_sim::Simulation;

use super::cargo::{self, Plan};
use super::elements::text;
use crate::campaign::reputation;
use crate::campaign::talents::MissionPay;
use crate::map::CampaignMap;
use crate::map::content::FactionDef;
use crate::map::missions::Mission;
use crate::round::{RoundContent, RoundTexts, RoundView};
use crate::session::GameSession;
use crate::store::CrewStats;

/// What a mission pays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reward {
    /// The whole reward.
    pub total: i32,
    /// Cargo missions: the crates it is paid for.
    pub cargo: Option<CargoReward>,
}

/// The crates of a cargo mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CargoReward {
    /// Planned crates.
    pub crates: usize,
    /// The most crates the mission has.
    pub max: i32,
    /// The reward of one crate when all are worth the same.
    pub per_crate: Option<i32>,
}

/// A base reward in a campaign with this reward multiplier (§3.3).
pub fn scaled(base: i32, multiplier: f32) -> i32 {
    // Matches original behaviour: ties go to the even number.
    (base as f32 * multiplier).round_ties_even() as i32
}

impl Reward {
    pub(super) fn of_plan(plan: &Plan, multiplier: f32) -> Self {
        Self {
            total: scaled(plan.reward, multiplier),
            cargo: Some(CargoReward {
                crates: plan.crates.len(),
                max: plan.max,
                per_crate: plan.per_crate.map(|r| scaled(r, multiplier)),
            }),
        }
    }
}

/// The cargo plan a mission would have if the round started now: the cargo
/// missions selected before it that go the same way fill the containers
/// first (§7.3).
fn preview_plan(
    map: &CampaignMap,
    sim: &Simulation,
    main_sub: usize,
    mission: &Mission,
) -> Option<Plan> {
    let kinds = |p: &MissionPrefab| {
        cargo::kinds(p, |e| {
            sim.preview_item_prefab(text(e, "identifier"), text(e, "tag"))
        })
    };
    let mut plans: Vec<Plan> = Vec::new();
    let selected = map
        .locations
        .get(mission.locations[0])
        .into_iter()
        .flat_map(|l| l.missions.selected())
        .filter(|m| m.prefab.class == Some(MissionClass::Cargo))
        .take_while(|m| *m != mission)
        .filter(|m| m.locations[1] == mission.locations[1]);
    for m in selected {
        if let Some(k) = kinds(&m.prefab) {
            let prior: Vec<&Plan> = plans.iter().collect();
            let plan = Plan::for_sub(sim, main_sub, &k, &prior);
            plans.push(plan);
        }
    }
    let prior: Vec<&Plan> = plans.iter().collect();
    Some(Plan::for_sub(
        sim,
        main_sub,
        &kinds(&mission.prefab)?,
        &prior,
    ))
}

/// The reward of a mission the campaign offers or the round plays. An
/// encounter without a reward of its own pays for its submarine, which is
/// chosen when the round begins: nothing until then (§7.9). Cargo rewards depend on what is selected: ask again
/// after every change.
pub fn reward(round: &RoundView<'_>, mission: &Mission) -> Option<Reward> {
    let map = super::places(round)?;
    let multiplier = reward_multiplier(round);
    if let Some(m) = mission
        .round_slot
        .and_then(|s| round.campaign.missions.list.get(s))
        && let Some(r) = m.reward(multiplier)
    {
        return Some(r);
    }
    let plain = Reward {
        total: scaled(mission.prefab.reward, multiplier),
        cargo: None,
    };
    match mission.prefab.class {
        Some(MissionClass::SubmarineEncounter) if !mission.prefab.reward_defined => Some(Reward {
            total: 0,
            cargo: None,
        }),
        Some(MissionClass::Cargo) => Some(
            preview_plan(map, round.sim, round.info.main_sub, mission)
                .map_or(plain, |p| Reward::of_plan(&p, multiplier)),
        ),
        _ => Some(plain),
    }
}

/// The factor on every reward: a campaign setting, 1 in other rounds.
pub fn reward_multiplier(round: &RoundView<'_>) -> f32 {
    { round.session.as_deref() }.map_or(1.0, |s| s.settings().mission_reward_multiplier)
}

/// A number with thousands separators, as the original's invariant format.
pub fn thousands(v: i32) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0 {
        out.insert(0, '-');
    }
    out
}

/// Rich text in the orange of mission variables.
fn orange(s: &str) -> String {
    format!("‖color:gui.orange‖{s}‖end‖")
}

fn or_tag(texts: &RoundTexts, tag: &str) -> String {
    texts.lookup(tag).unwrap_or_else(|| tag.to_owned())
}

fn money(texts: &RoundTexts, amount: i32) -> String {
    or_tag(texts, "currencyformat").replace("[credits]", &thousands(amount))
}

/// The reward line (§9.1, §7.3); `extra` = what talents added to it.
pub fn reward_line(texts: &RoundTexts, r: &Reward, extra: i32) -> String {
    let total = orange(&money(texts, r.total));
    let line = match r.cargo {
        Some(CargoReward {
            crates,
            max,
            per_crate,
        }) => {
            let tag = if per_crate.is_some() {
                "missionrewardcargopercrate"
            } else {
                "missionrewardcargo"
            };
            or_tag(texts, tag)
                .replace(
                    "[rewardpercrate]",
                    &per_crate.map_or_else(String::new, |r| money(texts, r)),
                )
                .replace("[itemcount]", &crates.to_string())
                .replace("[maxitemcount]", &max.to_string())
                .replace("[totalreward]", &total)
        }
        None => or_tag(texts, "missionreward").replace("[reward]", &total),
    };
    if extra > 0 {
        format!("{line} + {}", thousands(extra))
    } else {
        line
    }
}

/// Looks a text tag up in the current language.
type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Fills in what a mineral mission wants (§7.6), each value as `shown`
/// writes it. Texts of other missions stay as they are.
fn resources(
    t: Lookup<'_>,
    prefab: &MissionPrefab,
    source: String,
    shown: fn(&str) -> String,
) -> String {
    if prefab.class != Some(MissionClass::Mineral) || !source.contains('[') {
        return source;
    }
    let mut out = source;
    for (i, (item, amount)) in super::mineral::wanted(prefab).iter().enumerate() {
        let name = t(&format!("entityname.{item}")).unwrap_or_default();
        out = out
            .replace(&format!("[resourcename{}]", i + 1), &shown(&name))
            .replace(
                &format!("[resourcequantity{}]", i + 1),
                &shown(&amount.to_string()),
            );
    }
    // Matches original behaviour: ties go to the even number.
    let share = (super::mineral::handover(prefab) * 100.0).round_ties_even() as i32;
    let percent = t("percentageformat")
        .unwrap_or_else(|| "[value]%".to_owned())
        .replace("[value]", &share.to_string());
    out.replace("[handoverpercentage]", &shown(&percent))
}

/// A short text of a mission without colours: a name or a sonar label.
pub fn plain(t: Lookup<'_>, prefab: &MissionPrefab, source: String) -> String {
    resources(t, prefab, source, str::to_owned)
}

/// The name of a mission with its variables.
pub fn name(t: Lookup<'_>, prefab: &MissionPrefab) -> String {
    plain(t, prefab, prefab.display_name(t))
}

/// The name of a mission with the line of its package.
pub fn header(t: Lookup<'_>, prefab: &MissionPrefab) -> String {
    plain(t, prefab, prefab.name_with_package(t))
}

/// Fills the variables of a mission text (§2.5). An unknown reward shows as
/// "?".
pub fn fill(
    texts: &RoundTexts,
    map: &CampaignMap,
    mission: &Mission,
    reward: Option<Reward>,
    source: &str,
) -> String {
    let name = |i: usize| orange(map.locations.get(i).map_or("", |l| &l.display_name));
    let amount = reward.map_or_else(|| "?".to_owned(), |r| thousands(r.total));
    let mut out = source
        .replace("[location1]", &name(mission.locations[0]))
        .replace("[location2]", &name(mission.locations[1]))
        .replace("[destination]", &name(mission.destination()))
        .replace("[reward]", &orange(&amount));
    if mission.prefab.class == Some(MissionClass::Monster) && out.contains("[monster]") {
        let species = super::monster::first_species(&mission.prefab).unwrap_or("");
        let shown = texts
            .lookup(&format!("character.{species}"))
            .unwrap_or_else(|| species.to_owned());
        out = out.replace("[monster]", &shown);
    }
    resources(&|t| texts.lookup(t), &mission.prefab, out, orange)
}

/// The description with its variables.
pub fn description(
    content: &RoundContent,
    map: &CampaignMap,
    mission: &Mission,
    reward: Option<Reward>,
) -> String {
    let t = |tag: &str| content.texts.lookup(tag);
    let raw = mission.prefab.description_text(&t);
    fill(&content.texts, map, mission, reward, &raw)
}

/// The colour of a normalised reputation (`tab-menu.md` §7.3).
fn reputation_color(v: f32) -> &'static str {
    match v {
        v if v < 0.2 => "ColorReputationVeryLow",
        v if v < 0.4 => "ColorReputationLow",
        v if v < 0.6 => "ColorReputationNeutral",
        v if v < 0.8 => "ColorReputationHigh",
        _ => "ColorReputationVeryHigh",
    }
}

fn faction_name(texts: &RoundTexts, f: &FactionDef) -> String {
    f.name
        .as_deref()
        .map(|n| or_tag(texts, n))
        .or_else(|| texts.lookup(&format!("faction.{}", f.identifier)))
        .unwrap_or_else(|| "Unnamed".to_owned())
}

/// What a mission does to a faction's reputation.
#[derive(Debug, Clone, Copy)]
pub struct ReputationChange<'a> {
    /// The faction.
    pub faction: &'a FactionDef,
    /// The change, before talents and multipliers.
    pub amount: f32,
    /// The share of the opposing faction: talents leave it alone.
    pub opposing: bool,
}

/// The factions a mission's result changes and by how much (§6.6 step 5,
/// §9.1): (faction, change before the faction's own multiplier).
pub fn reputation_changes<'a>(
    content: &'a RoundContent,
    map: &CampaignMap,
    mission: &Mission,
) -> Vec<ReputationChange<'a>> {
    let mut out = Vec::new();
    for r in &mission.prefab.reputation_rewards {
        let faction = if r.identifier.eq_ignore_ascii_case("location") {
            mission
                .origin
                .and_then(|o| map.locations.get(o))
                .and_then(|l| l.faction.as_deref())
        } else {
            Some(r.identifier.as_str())
        };
        let Some(f) = faction.and_then(|f| content.map.faction(f)) else {
            continue;
        };
        out.push(ReputationChange {
            faction: f,
            amount: r.amount,
            opposing: false,
        });
        if r.opposing_amount.abs() > 0.0001
            && let Some(o) = content.map.faction(&f.opposing_faction)
        {
            out.push(ReputationChange {
                faction: o,
                amount: r.opposing_amount,
                opposing: true,
            });
        }
    }
    out
}

/// The reputation line (§9.1) as its label and value, which the client joins
/// by its language's colon rule. `None` without reputation rewards.
pub fn reputation_line(
    content: &RoundContent,
    session: &GameSession,
    sim: &Simulation,
    mission: &Mission,
) -> Option<(String, String)> {
    session.campaign()?;
    let crew = CrewStats::of(sim);
    let pay = MissionPay::of(content, session, mission);
    let texts = &content.texts;
    let parts: Vec<String> = reputation_changes(content, &session.map, mission)
        .into_iter()
        .map(|c| {
            let (f, amount) = (c.faction, c.amount);
            let amount = if c.opposing {
                amount
            } else {
                pay.preview_reputation(sim, amount)
            };
            let change = amount * reputation::multiplier(&crew, f, amount);
            let value = match change.round_ties_even() as i32 {
                0 => "0".to_owned(),
                v => format!("{v:+}"),
            };
            let [r, g, b, a] = f.icon_color;
            or_tag(texts, "reputationformat")
                .replace(
                    "[reputationname]",
                    &format!("‖color:{r},{g},{b},{a}‖{}‖end‖", faction_name(texts, f)),
                )
                .replace(
                    "[reputationvalue]",
                    &format!(
                        "‖color:{}‖{value}‖end‖",
                        reputation_color((change + 100.0) / 200.0)
                    ),
                )
        })
        .collect();
    (!parts.is_empty()).then(|| (or_tag(texts, "reputation"), parts.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §7.6: every resource by its number, in the order it is first named,
    /// and the share to hand over. Names and sonar labels have no colours
    /// (reported from play 2026-12-23: the map showed the variables).
    #[test]
    fn mineral_missions_name_what_they_want() {
        let xml = r#"<Missions><MineralMission identifier="m" resourcehandoveramount="0.75"
            name="Mine [resourcename1]" sonarlabel="[resourcename2]">
            <Items><Item identifier="ore"/><Item identifier="salt"/><Item identifier="ORE"/></Items>
            </MineralMission></Missions>"#;
        let prefab = |xml: &str| {
            let doc = abyssal_xml::Document::parse(xml).expect("xml");
            let c = abyssal_content::missions::MissionContent::build(&[
                abyssal_content::missions::MissionSource {
                    root: &doc.root,
                    priority: 0,
                    package: Default::default(),
                    folder: String::new(),
                    resolve: &|_| None,
                },
            ]);
            (*c.prefabs[0]).clone()
        };
        let p = prefab(xml);
        let t = |k: &str| match k {
            "entityname.ore" => Some("Iron ore".to_owned()),
            "percentageformat" => Some("[value] %".to_owned()),
            _ => None,
        };
        assert_eq!(name(&t, &p), "Mine Iron ore");
        let text = "[resourcequantity1] [resourcename1], [resourcequantity2] \
                    [resourcename2], [handoverpercentage]";
        assert_eq!(
            plain(&t, &p, text.to_owned()),
            "2 Iron ore, 1 , 75 %",
            "an unknown item has no name"
        );
        assert_eq!(
            resources(&t, &p, "[resourcename1]".to_owned(), orange),
            "‖color:gui.orange‖Iron ore‖end‖"
        );
        let other = prefab(&xml.replace("MineralMission", "BeaconMission"));
        assert_eq!(name(&t, &other), "Mine [resourcename1]");
    }

    #[test]
    fn numbers_and_ties() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(950), "950");
        assert_eq!(thousands(12_345), "12,345");
        assert_eq!(thousands(-1_000_000), "-1,000,000");
        assert_eq!(scaled(5, 0.5), 2);
        assert_eq!(scaled(7, 0.5), 4);
        assert_eq!(scaled(1000, 1.5), 1500);
    }
}
