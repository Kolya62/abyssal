// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the dialog for saving says of a submarine: its rows and where each
//! value goes in the header.
//! Rules: `docs/specs/sub-editor/05-sub-info-and-load.md` §4.3 to §5.7, §9.

use abyssal_editor::layers::Layers;
use abyssal_formats::sub_info::{SubInfo, SubType};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::sub_editor::form::{Field, Range, Row};
use abyssal_xml::lossless::RawElement;

use abyssal_content::factions::FactionPrefabs;
use abyssal_content::outposts::OutpostContent;

/// The content that lists in the dialog are made of.
#[derive(Debug, Clone)]
pub struct Lists {
    /// The factions.
    pub factions: std::sync::Arc<FactionPrefabs>,
    /// Kinds of modules and places.
    pub outposts: std::sync::Arc<OutpostContent>,
}

/// Where the value of a row goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Into this attribute.
    Attribute(&'static str),
    /// The kind of submarine: other rows then.
    Kind,
    /// Its class, or that it is a shuttle.
    Class,
    /// It is in no menu.
    Hidden,
    /// The smallest and the largest crew.
    Crew,
    /// The layers that a round shows; the header has the others.
    Layers,
    /// A beacon station that hangs from the ceiling.
    Ceiling,
}

const KINDS: [&str; 6] = [
    "Player",
    "Outpost",
    "OutpostModule",
    "Wreck",
    "BeaconStation",
    "AIControlled",
];
const SIDES: [&str; 4] = ["Right", "Left", "Top", "Bottom"];

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
}

/// Attributes of the tags a header has.
fn tags(header: &RawElement) -> Vec<String> {
    let tags = header.attr("tags").unwrap_or_default().split(',');
    let tags = tags.map(str::trim).filter(|t| !t.is_empty() && *t != "0");
    tags.map(str::to_owned).collect()
}

fn set_tag(header: &mut RawElement, tag: &str, on: bool) {
    let mut all = tags(header);
    all.retain(|t| !t.eq_ignore_ascii_case(tag));
    if on {
        all.push(tag.to_owned());
    }
    let text = if all.is_empty() {
        "0".to_owned()
    } else {
        all.join(", ")
    };
    header.set_attr("tags", text);
}

/// The least a submarine costs: by the room it has and what is in it (§5.2).
pub fn base_price(session: &abyssal_editor::session::Session) -> i32 {
    let (mut volume, mut items) = (0.0_f32, 0.0_f32);
    for shape in &session.shapes().all {
        if shape.sort == abyssal_editor::shapes::Sort::Hull {
            volume += shape.rect.w as f32 * shape.rect.h as f32;
        }
    }
    let prefabs = session.prefabs();
    let identifiers = { session.document().entities().iter() }
        .filter(|e| e.kind == abyssal_editor::document::EntityType::Item)
        .filter_map(|e| e.element.attr("identifier"));
    for prefab in identifiers.filter_map(|i| prefabs.items.get(prefabs.item(i.trim())?)) {
        let prices = &prefab.prices;
        let all = prices.default.iter().chain(&prices.pools).map(|p| p.price);
        items += all.min().unwrap_or(0) as f32;
    }
    ((volume / 500.0 + items / 100.0) as i32).max(1000)
}

/// The rows for the submarine as its header is now, and where their values go.
pub fn rows(
    header: &RawElement,
    layers: &Layers,
    price: i32,
    content: &Lists,
    t: &dyn MenuTexts,
) -> (Vec<Row>, Vec<Place>) {
    let info = SubInfo::from_root(std::path::Path::new(""), &header.to_element());
    let mut out: Vec<(Row, Place)> = Vec::new();
    let mut add = |label: String, tip: &str, field: Field, value: String, place: Place| {
        let tip = if tip.is_empty() {
            String::new()
        } else {
            t.game_opt(tip).unwrap_or_default()
        };
        out.push((
            Row {
                label,
                tip,
                field,
                value: Some(value),
            },
            place,
        ));
    };
    let text = |name: &str| header.attr(name).unwrap_or_default().to_owned();
    let or = |name: &str, default: &str| header.attr(name).unwrap_or(default).to_owned();
    let named = |value: &str, key: String| (value.to_owned(), t.game(&key));
    let kinds = KINDS
        .map(|k| named(k, format!("SubmarineType.{k}")))
        .to_vec();
    let kind = abyssal_editor::header::type_name(info.kind).to_owned();
    add(
        t.game("submarinetype"),
        "",
        Field::Choice(kinds),
        kind,
        Place::Kind,
    );
    if !layers.all().is_empty() {
        let hidden = text("layerhiddenbydefault");
        let hidden: Vec<&str> = hidden.split(',').map(str::trim).collect();
        let all: Vec<(String, String)> = layers
            .all()
            .iter()
            .map(|l| (l.name.clone(), capital(&l.name)))
            .collect();
        let shown = all.iter().map(|(n, _)| n.as_str());
        let shown: Vec<&str> = shown
            .filter(|n| !hidden.iter().any(|h| h.eq_ignore_ascii_case(n)))
            .collect();
        let shown = shown.join(",");
        add(
            t.game("editor.layer.visiblebydefault"),
            "",
            Field::Many(all),
            shown,
            Place::Layers,
        );
    }
    let attribute = Place::Attribute;
    let number = |least, most| Field::Number(Range::whole(least, most));
    match info.kind {
        SubType::Player => {
            let value = info.price.max(price).to_string();
            add(
                t.game("subeditor.price"),
                "",
                number(price, 999_999),
                value,
                attribute("price"),
            );
            let factions = content.factions.factions.iter();
            let factions = factions
                .map(|f| named(&f.identifier, format!("faction.{}", f.identifier)))
                .collect();
            add(
                t.game("subeditor.soldbyfaction"),
                "",
                Field::Many(factions),
                text("SoldByFaction"),
                attribute("SoldByFaction"),
            );
            let value = (info.min_reputation as i32).to_string();
            add(
                t.game("subeditor.minreputation"),
                "",
                number(0, 100),
                value,
                attribute("MinReputationToBuy"),
            );
            let mut classes = ["Undefined", "Scout", "Attack", "Transport"]
                .map(|c| named(c, format!("SubmarineClass.{c}")))
                .to_vec();
            classes.push(named("Shuttle", "Shuttle".to_owned()));
            let class = if info.shuttle {
                "Shuttle".to_owned()
            } else {
                info.class.key().to_owned()
            };
            add(
                t.game("submarineclass"),
                "submarineclass.description",
                Field::Choice(classes),
                class,
                Place::Class,
            );
            add(
                t.game("subeditor.tier"),
                "submarinetier.description",
                number(1, 3),
                info.tier.clamp(1, 3).to_string(),
                attribute("tier"),
            );
            let crew = info.crew_size.map(|c| c.max(1));
            let field = Field::Numbers(&["≥", "≤"], Range::whole(1, 128));
            add(
                t.game("RecommendedCrewSize"),
                "",
                field,
                format!("{},{}", crew[0], crew[1]),
                Place::Crew,
            );
            let levels = [
                "CrewExperienceLow",
                "CrewExperienceMid",
                "CrewExperienceHigh",
            ]
            .map(|l| named(l, l.to_owned()))
            .to_vec();
            let level = info
                .experience
                .map_or("CrewExperienceLow", |e| e.key())
                .to_owned();
            add(
                t.game("RecommendedCrewExperience"),
                "",
                Field::Choice(levels),
                level,
                attribute("recommendedcrewexperience"),
            );
            add(
                t.game("HideInMenus"),
                "",
                Field::Tick,
                info.hide_in_menus.to_string(),
                Place::Hidden,
            );
            let value = info.manually_outfitted.to_string();
            add(
                t.game("ManuallyOutfitted"),
                "manuallyoutfittedtooltip",
                Field::Tick,
                value,
                attribute("ismanuallyoutfitted"),
            );
        }
        SubType::OutpostModule | SubType::Ruin => {
            let mut kinds: Vec<String> = Vec::new();
            let params = content
                .outposts
                .params
                .iter()
                .chain(&content.outposts.ruin_params);
            let counts = params
                .flat_map(|p| &p.module_counts)
                .map(|c| c.flag.as_str());
            let own = or("flags", "");
            for flag in counts
                .chain(own.split(','))
                .map(str::trim)
                .filter(|f| !f.is_empty())
            {
                if !flag.eq_ignore_ascii_case("none")
                    && !kinds.iter().any(|k| k.eq_ignore_ascii_case(flag))
                {
                    kinds.push(flag.to_owned());
                }
            }
            kinds.sort_by_key(|k| k.to_lowercase());
            let shown = |all: &[String]| {
                all.iter()
                    .map(|k| (k.clone(), capital(k)))
                    .collect::<Vec<_>>()
            };
            add(
                t.game("outpostmoduletype"),
                "",
                Field::Many(shown(&kinds)),
                own,
                attribute("flags"),
            );
            let any = std::iter::once("any".to_owned());
            let to: Vec<String> = any.clone().chain(kinds).collect();
            add(
                t.game("outpostmoduleallowattachto"),
                "",
                Field::Many(shown(&to)),
                or("allowattachto", "any"),
                attribute("allowattachto"),
            );
            let mut places: Vec<String> = content
                .outposts
                .location_types
                .iter()
                .map(|l| l.identifier.clone())
                .collect();
            places.sort_by_key(|p| p.to_lowercase());
            let label = t.game("outpostmoduleallowedlocationtypes");
            add(
                label,
                "",
                Field::Many(shown(&places)),
                text("allowedlocationtypes"),
                attribute("allowedlocationtypes"),
            );
            let sides: Vec<String> = SIDES.map(str::to_owned).to_vec();
            add(
                t.game("outpostmodulegappositions"),
                "",
                Field::Many(shown(&sides)),
                text("GapPositions"),
                attribute("GapPositions"),
            );
            let value = or("CanAttachToPrevious", &SIDES.join(","));
            add(
                t.game("canattachtoprevious"),
                "canattachtoprevious.tooltip",
                Field::Many(shown(&sides)),
                value,
                attribute("CanAttachToPrevious"),
            );
            add(
                t.game("OutPostModuleMaxCount"),
                "OutPostModuleMaxCountToolTip",
                number(0, 1000),
                or("MaxCount", "100"),
                attribute("MaxCount"),
            );
            let part = Range {
                least: 0.0,
                most: 100.0,
                step: 1.0,
                digits: 1,
            };
            add(
                t.game("subeditor.outpostcommonness"),
                "",
                Field::Number(part),
                or("Commonness", "10"),
                attribute("Commonness"),
            );
        }
        SubType::Outpost => {
            let field = || Field::Text(None, 1);
            add(
                t.game("sp.item.tags.name"),
                "",
                field(),
                text("outposttags"),
                attribute("outposttags"),
            );
            let (key, tip) = (
                "outpost.triggeroutpostmissionevents",
                "outpost.triggeroutpostmissionevents.tooltip",
            );
            add(
                t.game(key),
                tip,
                field(),
                text("triggeroutpostmissionevents"),
                attribute("triggeroutpostmissionevents"),
            );
        }
        SubType::Wreck | SubType::BeaconStation | SubType::AiControlled => {
            add(
                t.game("minleveldifficulty"),
                "",
                number(0, 100),
                or("MinLevelDifficulty", "0"),
                attribute("MinLevelDifficulty"),
            );
            add(
                t.game("maxleveldifficulty"),
                "",
                number(0, 100),
                or("MaxLevelDifficulty", "100"),
                attribute("MaxLevelDifficulty"),
            );
            let (key, tip) = ("subeditor.missiontags", "subeditor.missiontags.tooltip");
            add(
                t.game(key),
                tip,
                Field::Text(None, 1),
                text("MissionTags"),
                attribute("MissionTags"),
            );
            if info.kind == SubType::AiControlled {
                add(
                    t.game("enemysub.reward"),
                    "",
                    number(0, 999_999),
                    or("Reward", "4000"),
                    attribute("Reward"),
                );
                add(
                    t.game("preferreddifficulty"),
                    "",
                    number(0, 100),
                    or("PreferredDifficulty", "50"),
                    attribute("PreferredDifficulty"),
                );
                let part = Range {
                    least: 0.0,
                    most: 100.0,
                    step: 1.0,
                    digits: 1,
                };
                add(
                    t.game("subeditor.outpostcommonness"),
                    "",
                    Field::Number(part),
                    or("Commonness", "100"),
                    attribute("Commonness"),
                );
            }
            if info.kind == SubType::BeaconStation {
                for (key, name) in [
                    ("allowdamagedwalls", "AllowDamagedWalls"),
                    ("allowdamageddevices", "AllowDamagedDevices"),
                    ("allowdisconnectedwires", "AllowDisconnectedWires"),
                ] {
                    add(
                        t.game(key),
                        "",
                        Field::Tick,
                        or(name, "True"),
                        attribute(name),
                    );
                }
                let top = text("Placement").eq_ignore_ascii_case("top");
                add(
                    t.game("beaconstationplacement"),
                    "",
                    Field::Tick,
                    top.to_string(),
                    Place::Ceiling,
                );
            }
        }
    }
    out.into_iter().unzip()
}

/// Puts a value into the header.
pub fn set(header: &mut RawElement, layers: &Layers, place: Place, value: &str) {
    match place {
        Place::Attribute("allowattachto") => {
            // Any only counts alone.
            let all: Vec<&str> = value.split(',').filter(|v| !v.is_empty()).collect();
            let some: Vec<&str> = all
                .iter()
                .copied()
                .filter(|v| !v.eq_ignore_ascii_case("any"))
                .collect();
            let text = if some.is_empty() {
                "any".to_owned()
            } else {
                some.join(",")
            };
            header.set_attr("allowattachto", text);
        }
        Place::Attribute(name @ ("GapPositions" | "CanAttachToPrevious")) => {
            let sides = value.replace(',', ", ");
            header.set_attr(
                name,
                if sides.is_empty() {
                    "None".to_owned()
                } else {
                    sides
                },
            );
        }
        Place::Attribute(name) => {
            header.set_attr(name, value);
        }
        Place::Kind => {
            header.set_attr("type", value);
        }
        Place::Class => {
            let shuttle = value == "Shuttle";
            set_tag(header, "Shuttle", shuttle);
            header.set_attr("class", if shuttle { "Undefined" } else { value });
        }
        Place::Hidden => set_tag(header, "HideInMenus", value == "True"),
        Place::Crew => {
            let mut parts = value
                .split(',')
                .map(|p| p.trim().parse::<i32>().unwrap_or(1));
            let least = parts.next().unwrap_or(1);
            let most = parts.next().unwrap_or(least).max(least);
            header.set_attr("recommendedcrewsizemin", least.to_string());
            header.set_attr("recommendedcrewsizemax", most.to_string());
        }
        Place::Layers => {
            let shown: Vec<&str> = value.split(',').collect();
            let hidden = { layers.all().iter() }.map(|l| l.name.as_str());
            let hidden: Vec<&str> = hidden.filter(|n| !shown.contains(n)).collect();
            header.set_attr("layerhiddenbydefault", hidden.join(", "));
        }
        Place::Ceiling => {
            header.set_attr("Placement", if value == "True" { "Top" } else { "Bottom" });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_find_their_place() {
        let mut header = RawElement::new("Submarine");
        let mut layers = Layers::default();
        for name in ["Upper", "Lower"] {
            layers.add(name, true, false);
        }
        let mut put = |place, value: &str| set(&mut header, &layers, place, value);
        put(Place::Class, "Shuttle");
        put(Place::Hidden, "True");
        put(Place::Crew, "4,2");
        put(Place::Layers, "Lower");
        put(Place::Attribute("allowattachto"), "any,hall");
        put(Place::Attribute("GapPositions"), "Left,Top");
        let all: Vec<(&str, &str)> = header
            .attrs()
            .iter()
            .map(|a| (a.name.as_str(), a.value()))
            .collect();
        assert_eq!(
            all,
            [
                ("tags", "Shuttle, HideInMenus"),
                ("class", "Undefined"),
                ("recommendedcrewsizemin", "4"),
                ("recommendedcrewsizemax", "4"),
                ("layerhiddenbydefault", "Upper"),
                ("allowattachto", "hall"),
                ("GapPositions", "Left, Top"),
            ]
        );
        set(&mut header, &layers, Place::Class, "Scout");
        set(&mut header, &layers, Place::Hidden, "False");
        assert_eq!(
            (header.attr("tags"), header.attr("class")),
            (Some("0"), Some("Scout"))
        );
    }
}
