// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The header of a submarine file as it is written: which attributes, in which
//! order.
//! Rules: `docs/specs/sub-editor/06-saving.md` §5.3. What nobody knows stays, before the name.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_formats::sub_info::{SubInfo, SubType};
use abyssal_sim::outpost::dock::own_borders;
use abyssal_sim::{EntityKind, World};
use abyssal_xml::format::{bool_x, float_s, parse_float_any};
use abyssal_xml::lossless::RawElement;
use abyssal_xml::values;

use crate::document::{Document, GAME_VERSION};

/// The condition all fuel rods together must have for the fuel not to be low.
const ENOUGH_FUEL: f32 = 200.0;

/// What the header says of the submarine as it is now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    /// The name of the file.
    pub name: String,
    /// Another number for every save: players of one round compare it.
    pub check: i32,
    /// There is too little fuel aboard.
    pub low_fuel: bool,
    /// How many crates have a place.
    pub cargo: i32,
    /// Width and height.
    pub size: [i32; 2],
}

impl Facts {
    /// Looks at the submarine as the game would load it.
    #[must_use]
    pub fn of(document: &Document, prefabs: &MapPrefabs, name: &str, check: i32) -> Self {
        let mut facts = Self {
            name: name.to_owned(),
            check,
            ..Self::default()
        };
        let mut world = World::new();
        let root = document.root(document.header().clone()).to_element();
        let Ok(index) = world.load_submarine(&root, prefabs, [0.0; 2]) else {
            return facts;
        };
        let sub = &world.submarines[index];
        let borders = own_borders(sub, prefabs);
        facts.size = [borders.w, borders.h];
        let mut fuel = 0.0;
        for entity in &sub.entities {
            let EntityKind::Item(item) = &entity.kind else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(item.prefab) else {
                continue;
            };
            let has = |tag: &str| item.tags.iter().any(|t| t.eq_ignore_ascii_case(tag));
            if has("reactorfuel") {
                fuel += prefab.max_condition * item.condition / 100.0;
            }
            let holds = has("cargocontainer") && !has("disallowcargo");
            let reachable = !item.non_interactable && !entity.hidden_in_game;
            if holds
                && reachable
                && let Some(container) = &prefab.container
            {
                facts.cargo += container.capacity;
            }
        }
        // Those of submarines that belong to it say it themselves.
        let linked = { document.entities().iter() }
            .filter_map(|e| e.element.attr("cargocapacity"))
            .filter_map(|v| values::parse_i32(v).ok());
        facts.cargo += linked.map(|c| c.max(0)).sum::<i32>();
        facts.low_fuel = fuel < ENOUGH_FUEL;
        facts
    }
}

/// How a value of the block that depends on the type is written.
#[derive(Clone, Copy)]
enum Form {
    /// As it is: names with commas between them.
    Names,
    Bool,
    Int,
    Float,
    /// Left out when it is this value.
    Unless(&'static str),
}

/// The attributes that only some types have, with their defaults.
fn of_type(kind: SubType) -> &'static [(&'static str, Form, &'static str)] {
    const SIDES: &str = "Right, Left, Top, Bottom";
    match kind {
        SubType::OutpostModule => &[
            ("flags", Form::Names, ""),
            ("allowattachto", Form::Names, ""),
            ("allowedlocationtypes", Form::Names, ""),
            ("MaxCount", Form::Int, "100"),
            ("Commonness", Form::Float, "10"),
            ("GapPositions", Form::Unless("None"), "None"),
            ("CanAttachToPrevious", Form::Unless(SIDES), SIDES),
        ],
        SubType::BeaconStation => &[
            ("MissionTags", Form::Names, ""),
            ("AllowDamagedWalls", Form::Bool, "True"),
            ("AllowDamagedDevices", Form::Bool, "True"),
            ("AllowDisconnectedWires", Form::Bool, "True"),
            ("Placement", Form::Names, "Bottom"),
            ("MinLevelDifficulty", Form::Float, "0"),
            ("MaxLevelDifficulty", Form::Float, "100"),
        ],
        SubType::Wreck => &[
            ("MissionTags", Form::Names, ""),
            ("WreckContainsThalamus", Form::Unless("Unknown"), "Unknown"),
            ("MinLevelDifficulty", Form::Float, "0"),
            ("MaxLevelDifficulty", Form::Float, "100"),
        ],
        SubType::AiControlled => &[
            ("Reward", Form::Float, "4000"),
            ("PreferredDifficulty", Form::Float, "50"),
            ("Commonness", Form::Float, "100"),
            ("MinLevelDifficulty", Form::Float, "0"),
            ("MaxLevelDifficulty", Form::Float, "100"),
            ("MissionTags", Form::Names, ""),
        ],
        SubType::Player | SubType::Outpost | SubType::Ruin => &[],
    }
}

/// The name of a type in a file.
#[must_use]
pub fn type_name(kind: SubType) -> &'static str {
    match kind {
        SubType::Player => "Player",
        SubType::Outpost => "Outpost",
        SubType::OutpostModule => "OutpostModule",
        SubType::Wreck => "Wreck",
        SubType::BeaconStation => "BeaconStation",
        SubType::AiControlled => "AIControlled",
        SubType::Ruin => "Ruin",
    }
}

/// Attributes that are written, and by whom they are not kept as unknown: those above, and what has another name now.
const KNOWN: &[&str] = &[
    "description",
    "checkval",
    "price",
    "SoldByFaction",
    "MinReputationToBuy",
    "tier",
    "initialsuppliesspawned",
    "noitems",
    "lowfuel",
    "type",
    "ismanuallyoutfitted",
    "class",
    "tags",
    "outposttags",
    "triggeroutpostmissionevents",
    "gameversion",
    "dimensions",
    "cargocapacity",
    "recommendedcrewsizemin",
    "recommendedcrewsizemax",
    "recommendedcrewexperience",
    "requiredcontentpackages",
    "layerhiddenbydefault",
    "name",
    "previewimage",
    "moduletypes",
];

fn is_known(name: &str) -> bool {
    let types = [
        SubType::OutpostModule,
        SubType::BeaconStation,
        SubType::Wreck,
        SubType::AiControlled,
    ];
    let mut special = types.iter().flat_map(|t| of_type(*t));
    KNOWN.iter().any(|k| k.eq_ignore_ascii_case(name))
        || special.any(|(k, ..)| k.eq_ignore_ascii_case(name))
}

/// The header with all attributes in the original's order.
#[must_use]
pub fn write(old: &RawElement, facts: &Facts) -> RawElement {
    let read = old.to_element();
    let info = SubInfo::from_root(std::path::Path::new(&facts.name), &read);
    let text = |name: &str| old.attr(name).unwrap_or_default().to_owned();
    let flag = |name: &str| {
        let value = old.attr(name).and_then(|v| values::parse_bool(v).ok());
        bool_x(value.unwrap_or(false)).to_owned()
    };
    let shuttle = info.shuttle;
    let mut out = RawElement::new("Submarine");
    let mut set = |name: &str, value: String| out.set_attr(name, value);
    set("description", info.description.clone());
    set("checkval", facts.check.to_string());
    set("price", info.price.to_string());
    set("SoldByFaction", info.sold_by.join(","));
    set(
        "MinReputationToBuy",
        (info.min_reputation as i32).to_string(),
    );
    set("tier", info.tier.to_string());
    set("initialsuppliesspawned", flag("initialsuppliesspawned"));
    set("noitems", bool_x(info.no_items).to_owned());
    set("lowfuel", bool_x(facts.low_fuel).to_owned());
    set("type", type_name(info.kind).to_owned());
    set(
        "ismanuallyoutfitted",
        bool_x(info.manually_outfitted).to_owned(),
    );
    if info.kind == SubType::Player && !shuttle {
        set("class", info.class.key());
    }
    let tags = [(shuttle, "Shuttle"), (info.hide_in_menus, "HideInMenus")];
    let tags: Vec<&str> = tags
        .iter()
        .filter(|(has, _)| *has)
        .map(|(_, t)| *t)
        .collect();
    let tags = if tags.is_empty() {
        "0".to_owned()
    } else {
        tags.join(", ")
    };
    set("tags", tags);
    set("outposttags", text("outposttags"));
    set(
        "triggeroutpostmissionevents",
        text("triggeroutpostmissionevents"),
    );
    let version = old.attr("gameversion").unwrap_or(GAME_VERSION);
    set("gameversion", version.to_owned());
    set("dimensions", format!("{},{}", facts.size[0], facts.size[1]));
    set("cargocapacity", facts.cargo.to_string());
    set("recommendedcrewsizemin", info.crew_size[0].to_string());
    set("recommendedcrewsizemax", info.crew_size[1].to_string());
    let experience = info.experience.map_or("Unknown", |e| e.key());
    set("recommendedcrewexperience", experience.to_owned());
    set("requiredcontentpackages", info.required_packages.join(", "));
    let hidden = text("layerhiddenbydefault");
    if !hidden.trim().is_empty() {
        set("layerhiddenbydefault", hidden);
    }
    for (name, form, default) in of_type(info.kind) {
        let old_name = (*name == "flags")
            .then(|| old.attr("moduletypes"))
            .flatten();
        let value = old.attr(name).or(old_name).unwrap_or(default);
        let value = match form {
            Form::Names => value.to_owned(),
            Form::Bool => {
                let yes = values::parse_bool(value).unwrap_or(default == &"True");
                if yes { "True" } else { "False" }.to_owned()
            }
            Form::Int => {
                let number = values::parse_i32(value).ok();
                number.map_or_else(|| (*default).to_owned(), |n| n.to_string())
            }
            Form::Float => {
                let number = parse_float_any(value);
                number.map_or_else(|| (*default).to_owned(), float_s)
            }
            Form::Unless(usual) if value.trim().eq_ignore_ascii_case(usual) => continue,
            Form::Unless(_) => value.to_owned(),
        };
        set(name, value);
    }
    let unknown = old.attrs().iter().filter(|a| !is_known(&a.name));
    for a in unknown {
        set(&a.name, a.value().to_owned());
    }
    set("name", facts.name.clone());
    if info.kind == SubType::Player
        && let Some(image) = old.attr("previewimage").filter(|v| !v.is_empty())
    {
        set("previewimage", image.to_owned());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::lossless::RawDocument;

    fn written(xml: &str) -> Vec<(String, String)> {
        let old = RawDocument::parse(xml).unwrap().root;
        let facts = Facts {
            name: "Tub".to_owned(),
            check: 5,
            low_fuel: true,
            cargo: 12,
            size: [300, 200],
        };
        let new = write(&old, &facts);
        let all = new.attrs().iter();
        all.map(|a| (a.name.clone(), a.value().to_owned()))
            .collect()
    }

    fn names(all: &[(String, String)]) -> String {
        all.iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    const FIRST: &str = "description checkval price SoldByFaction MinReputationToBuy tier \
        initialsuppliesspawned noitems lowfuel type ismanuallyoutfitted";
    const THEN: &str = "tags outposttags triggeroutpostmissionevents gameversion dimensions \
        cargocapacity recommendedcrewsizemin recommendedcrewsizemax recommendedcrewexperience \
        requiredcontentpackages";

    #[test]
    fn a_player_submarine() {
        let all = written(
            r#"<Submarine name="Old" class="Scout" type="Player" price="9000" mystery="x"
                previewimage="aGk=" recommendedcrewexperience="Beginner" lowfuel="false"
                layerhiddenbydefault="A" requiredcontentpackages="A,B"/>"#,
        );
        let wanted = format!("{FIRST} class {THEN} layerhiddenbydefault mystery name previewimage");
        assert_eq!(names(&all), wanted);
        let value = |n: &str| all.iter().find(|(k, _)| k == n).unwrap().1.as_str();
        assert_eq!((value("name"), value("checkval")), ("Tub", "5"));
        assert_eq!((value("lowfuel"), value("noitems")), ("true", "false"));
        assert_eq!((value("tags"), value("dimensions")), ("0", "300,200"));
        assert_eq!(value("recommendedcrewexperience"), "CrewExperienceLow");
        assert_eq!(value("requiredcontentpackages"), "A, B");
        // A shuttle has no class.
        let shuttle = written(r#"<Submarine class="Scout" tags="Shuttle"/>"#);
        assert_eq!(names(&shuttle), format!("{FIRST} {THEN} name"));
    }

    #[test]
    fn other_types_have_attributes_of_their_own() {
        let module = written(
            r#"<Submarine type="OutpostModule" moduletypes="airlock" commonness="2.50"
                gappositions="Right" canattachtoprevious="Right, Left, Top, Bottom" class="Scout"/>"#,
        );
        let block = "flags allowattachto allowedlocationtypes MaxCount Commonness GapPositions";
        assert_eq!(names(&module), format!("{FIRST} {THEN} {block} name"));
        assert!(module.contains(&("flags".to_owned(), "airlock".to_owned())));
        assert!(module.contains(&("Commonness".to_owned(), "2.5".to_owned())));
        let beacon = written(r#"<Submarine type="BeaconStation" allowdamagedwalls="false"/>"#);
        let block = "MissionTags AllowDamagedWalls AllowDamagedDevices AllowDisconnectedWires \
            Placement MinLevelDifficulty MaxLevelDifficulty";
        assert_eq!(names(&beacon), format!("{FIRST} {THEN} {block} name"));
        assert!(beacon.contains(&("AllowDamagedWalls".to_owned(), "False".to_owned())));
        let wreck = written(r#"<Submarine type="Wreck" wreckcontainsthalamus="Yes"/>"#);
        let block = "MissionTags WreckContainsThalamus MinLevelDifficulty MaxLevelDifficulty";
        assert_eq!(names(&wreck), format!("{FIRST} {THEN} {block} name"));
    }
}
