// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the DLC's event actions ask of an outpost and do to it.
//! Rules: `docs/specs/home-harbor/02-resources.md` §11.

use abyssal_xml::Element;

use super::economy::{Condition, MissionTrigger, Operator};
use super::text;
use crate::prefabs::attrs::{bool_or, f32_or, i32_or};

/// Which location an action means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum At {
    /// The one the player is at.
    #[default]
    Current,
    /// The one a mission comes from, else the level's start.
    Start,
    /// The one a mission goes to, else the level's end.
    End,
}

impl At {
    fn read(el: &Element, default: Self) -> Self {
        match text(el, "targetlocation").to_ascii_lowercase().as_str() {
            "startlocation" | "missionstartlocation" => Self::Start,
            "endlocation" | "missionendlocation" => Self::End,
            "currentlocation" => Self::Current,
            _ => default,
        }
    }
}

/// A question an event branches on. The campaign answers it.
#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    /// `CheckResourceAction`.
    Resource {
        /// What must hold.
        condition: Condition,
        /// Having half of what is asked is a chance of one half.
        by_chance: bool,
        /// Which outpost.
        at: At,
        /// The items in the outpost are counted first.
        recount: bool,
    },
    /// `CheckTechnologyAction`: it is finished.
    Technology(String),
    /// `CheckOutpostConqueredAction`: the current outpost was taken by force.
    Conquered,
    /// `WaitForPlayerOwnedOutpostAction`: the player is at an outpost of
    /// theirs. The event waits until it is so.
    Owned,
    /// `TryTriggerResourceMissionAction`: an outpost can send a mission, and
    /// does.
    Mission {
        /// What for, and under which conditions.
        trigger: Box<MissionTrigger>,
        /// From the current location to a neighbour, not the other way.
        from_here: bool,
        /// The player is told.
        notification: bool,
    },
    /// `CheckModuleConstructionAction`: a module stands or is being built.
    Module {
        /// Which one; empty: any.
        module: String,
        /// Of which category; empty: of any.
        category: String,
        /// How far it is.
        state: ModuleState,
    },
    /// `UnlockMissionToUnvisitedLocationAction`: there is a mission to a
    /// place where the player has not been, and it is offered.
    Expedition {
        /// The mission, or a tag it has.
        mission: String,
        /// The tag.
        tag: String,
        /// How far it may be.
        distance: [i32; 2],
        /// It may start at another end of the shortcuts.
        shortcuts: bool,
        /// The player is told.
        notification: bool,
    },
}

/// What `MissionActionExtended` asks of the place that gets the mission.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MissionPlace {
    /// It is the player's.
    pub owned: bool,
    /// It has an end of the shortcuts.
    pub shortcut: bool,
    /// It gets one.
    pub makes_shortcut: bool,
}

impl MissionPlace {
    /// Reads it from the action.
    pub fn read(el: &Element) -> Self {
        Self {
            owned: bool_or(el, "requireplayerowned", false),
            shortcut: bool_or(el, "requireshortcut", false),
            makes_shortcut: bool_or(el, "createshortcut", false),
        }
    }
}

/// How far a module is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModuleState {
    /// It is being built.
    InProgress,
    /// It is being built, or stands.
    #[default]
    Either,
    /// It stands.
    Done,
}

/// `CheckWorkstationAction`: somebody works at one of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    /// The tag of whoever is asked about.
    pub npc_tag: String,
    /// Items with the workstation.
    pub items: Vec<String>,
}

/// What happens to people of the player's outpost. The event waits until
/// the player is at one and somebody has the tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeopleDeed {
    /// The tag.
    pub tag: String,
    /// What happens.
    pub what: Move,
}

/// What becomes of somebody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Move {
    /// `ConvertNPCToDwellerAction`: they live there from now on.
    In,
    /// `RemoveNPCDwellerAction`: they do not any more.
    Out,
    /// `SetDwellerUnavailableAction`: they do not work for so many world
    /// steps; below 0: until told otherwise.
    OffWork(i32, String),
}

/// A talk whose words the campaign finds.
#[derive(Debug, Clone, PartialEq)]
pub struct Talk {
    /// The tag of who speaks.
    pub speaker_tag: String,
    /// What about.
    pub what: Service,
}

/// What somebody of the outpost does for the player.
#[derive(Debug, Clone, PartialEq)]
pub enum Service {
    /// `CollectOutpostMoneyAction`: hands over the taxes.
    Money,
    /// `CleanupSubmarineItemsAction`: takes things out of the submarine.
    Cleanup {
        /// Things of these identifiers.
        items: Vec<String>,
        /// Or with these tags.
        tags: Vec<String>,
        /// Only with nothing in them.
        empty: bool,
        /// Only in a worse condition than this (percent).
        below: f32,
        /// What they say.
        text: String,
    },
    /// `OutpostStatusConversationAction`: tells how the outpost does.
    Status,
}

/// Which people a `DwellerTagAction` means.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Residents {
    /// Nobody who offers a service.
    pub without_service: bool,
    /// Only those who work at one of these.
    pub posts: Vec<String>,
}

/// Something an event does.
#[derive(Debug, Clone, PartialEq)]
pub enum Deed {
    /// `ModifyResourceAction`.
    Resource(ResourceDeed),
    /// `UnlockTechnologyAction`.
    Technology(String),
    /// `SetOutpostOwnershipAction`.
    Ownership {
        /// It becomes the player's, or stops being it.
        owned: bool,
        /// Whatever speaks against a change of its type.
        force: bool,
        /// The current location, or an end of the mission.
        at: At,
    },
    /// `SetOutpostConqueredAction`: the current outpost was taken by force.
    Conquered(bool),
    /// `CreateShortcutAction`: at the current location.
    Shortcut,
    /// `EnableShortcutNetworkAction`: the shortcuts are open.
    Shortcuts,
    /// `EnableDescendantsSpreadingAction`.
    Spreading(Spreading),
    /// `OpenOutpostManagementUIAction`.
    Manage,
    /// `OpenCampaignInteractionAction`: the window of a service.
    Menu {
        /// Whose service.
        speaker_tag: String,
        /// Who has to be the player for it.
        target_tag: String,
        /// `InteractionType`.
        kind: String,
    },
    /// `OutpostCeasefireAction`: the outpost's people do not fight.
    Ceasefire(bool),
    /// `DlcEndingAction`: the story ends with this slideshow.
    Ending(String),
    /// `DiscoverLocationAction`.
    Discover {
        /// Which location.
        at: At,
        /// It counts as visited too.
        visited: bool,
    },
}

/// How the Descendants spread over the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spreading {
    /// They do.
    pub on: bool,
    /// World steps between two attempts.
    pub every: i32,
    /// How far from a shortcut.
    pub distance: i32,
    /// How many outposts they want in each zone, at least and at most.
    pub wanted: [Vec<i32>; 2],
}

impl Default for Spreading {
    fn default() -> Self {
        // Matches original behaviour: the defaults of the action.
        Self {
            on: true,
            every: 2,
            distance: 2,
            wanted: [vec![1, 2, 3, 4, 5], vec![2, 4, 6, 6, 6]],
        }
    }
}

fn numbers(el: &Element, name: &str, default: &[i32]) -> Vec<i32> {
    match el.attr(name) {
        Some(v) => v
            .split(',')
            .map(|n| n.trim().parse().unwrap_or(0))
            .collect(),
        None => default.to_vec(),
    }
}

fn names(el: &Element, name: &str) -> Vec<String> {
    let value = text(el, name);
    let all = value.split([',', ';']).map(str::trim);
    all.filter(|n| !n.is_empty()).map(str::to_owned).collect()
}

/// Reads `CheckWorkstationAction`; `None` for another action.
pub fn post(el: &Element, errors: &mut Vec<String>) -> Option<Post> {
    el.is("CheckWorkstationAction").then(|| {
        let out = Post {
            npc_tag: text(el, "npctag"),
            items: names(el, "workstationidentifier"),
        };
        if out.npc_tag.is_empty() || out.items.is_empty() {
            errors.push("npctag and workstationidentifier must be set".to_owned());
        }
        out
    })
}

/// Reads what happens to people; `None` for another action.
pub fn people(el: &Element, errors: &mut Vec<String>) -> Option<PeopleDeed> {
    let what = if el.is("ConvertNPCToDwellerAction") {
        Move::In
    } else if el.is("RemoveNPCDwellerAction") {
        Move::Out
    } else if el.is("SetDwellerUnavailableAction") {
        if el.attr("workshifts").is_none() {
            errors.push("workshifts must be set".to_owned());
        }
        Move::OffWork(i32_or(el, "workshifts", 0), text(el, "reason"))
    } else {
        return None;
    };
    Some(PeopleDeed {
        tag: text(el, "targettag"),
        what,
    })
}

/// Reads a talk; `None` for another action.
pub fn talk(el: &Element, errors: &mut Vec<String>) -> Option<Talk> {
    let what = if el.is("CollectOutpostMoneyAction") {
        Service::Money
    } else if el.is("OutpostStatusConversationAction") {
        Service::Status
    } else if el.is("CleanupSubmarineItemsAction") {
        let own = text(el, "text");
        let (items, tags) = (names(el, "itemidentifiers"), names(el, "itemtags"));
        if items.is_empty() && tags.is_empty() {
            errors.push("neither itemidentifiers nor itemtags are set".to_owned());
        }
        Service::Cleanup {
            items,
            tags,
            empty: bool_or(el, "requireempty", false),
            below: f32_or(el, "removebelowcondition", f32::MAX),
            text: if own.is_empty() {
                "outpostservice.willremoveitems".to_owned()
            } else {
                own
            },
        }
    } else {
        return None;
    };
    Some(Talk {
        speaker_tag: text(el, "speakertag"),
        what,
    })
}

/// Reads whom a `DwellerTagAction` means; `None` for another action.
pub fn residents(el: &Element) -> Option<Residents> {
    el.is("DwellerTagAction").then(|| Residents {
        without_service: bool_or(el, "disallowdwellerswithcampaigninteraction", false),
        posts: names(el, "requireworkstation"),
    })
}

/// `ModifyResourceAction`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceDeed {
    /// The resource.
    pub resource: String,
    /// What to do with the value.
    pub op: Operator,
    /// The value.
    pub value: f32,
    /// For so many world steps; 0: for good.
    pub duration: i32,
    /// Which outpost.
    pub at: At,
    /// Why, for the log.
    pub source: DeedSource,
    /// The log's text; empty: by the source.
    pub log_text: String,
}

/// Why an event changes a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeedSource {
    /// Nothing the log tells.
    #[default]
    Unknown,
    /// Cargo has come.
    CargoArrived,
    /// People have come back.
    CrewReturned,
    /// A talk with an inhabitant.
    Talk,
}

impl Question {
    /// Asked again until the answer is yes.
    pub fn waits(&self) -> bool {
        matches!(self, Self::Owned)
    }
}

/// Reads a question; `None` for another action.
pub fn question(el: &Element, errors: &mut Vec<String>) -> Option<Question> {
    if el.is("CheckTechnologyAction") {
        return Some(Question::Technology(text(el, "technologyidentifier")));
    }
    if el.is("CheckOutpostConqueredAction") {
        return Some(Question::Conquered);
    }
    if el.is("WaitForPlayerOwnedOutpostAction") {
        return Some(Question::Owned);
    }
    if el.is("TryTriggerResourceMissionAction") {
        return Some(Question::Mission {
            trigger: Box::new(MissionTrigger::read(el, errors)),
            from_here: text(el, "direction").eq_ignore_ascii_case("fromcurrentlocation"),
            notification: bool_or(el, "createunlocknotification", true),
        });
    }
    if el.is("CheckModuleConstructionAction") {
        let (module, category) = (text(el, "identifier"), text(el, "category"));
        if module.is_empty() && category.is_empty() {
            errors.push("neither identifier nor category is set".to_owned());
        }
        return Some(Question::Module {
            module,
            category,
            state: match text(el, "state").to_ascii_lowercase().as_str() {
                "inprogress" => ModuleState::InProgress,
                "done" => ModuleState::Done,
                _ => ModuleState::Either,
            },
        });
    }
    if el.is("UnlockMissionToUnvisitedLocationAction") {
        let (mission, tag) = (text(el, "missionidentifier"), text(el, "missiontag"));
        if mission.is_empty() && tag.is_empty() {
            errors.push("neither missionidentifier nor missiontag is set".to_owned());
        }
        return Some(Question::Expedition {
            mission,
            tag,
            distance: [i32_or(el, "mindistance", 2), i32_or(el, "maxdistance", 4)],
            shortcuts: bool_or(el, "useshortcuts", true),
            notification: bool_or(el, "createunlocknotification", true),
        });
    }
    if !el.is("CheckResourceAction") {
        return None;
    }
    let mut asked = el.clone();
    if text(el, "condition").is_empty() {
        let value = ("condition".to_owned(), text(el, "value"));
        asked
            .attributes
            .retain(|(a, _)| !a.eq_ignore_ascii_case("condition"));
        asked.attributes.push(value);
    }
    match Condition::read(&asked) {
        Ok(condition) => Some(Question::Resource {
            condition,
            by_chance: bool_or(el, "probabilitybased", false),
            at: At::read(el, At::Current),
            recount: bool_or(el, "recountoutpostitems", false),
        }),
        Err(e) => {
            errors.push(e);
            None
        }
    }
}

/// Reads a deed; `None` for another action.
pub fn deed(el: &Element) -> Option<Deed> {
    if el.is("UnlockTechnologyAction") {
        return Some(Deed::Technology(text(el, "technologyidentifier")));
    }
    if el.is("SetOutpostOwnershipAction") {
        return Some(Deed::Ownership {
            owned: bool_or(el, "isplayerowned", true),
            force: bool_or(el, "force", false),
            at: At::read(el, At::Current),
        });
    }
    if el.is("SetOutpostConqueredAction") {
        return Some(Deed::Conquered(bool_or(el, "conquered", true)));
    }
    if el.is("CreateShortcutAction") {
        return Some(Deed::Shortcut);
    }
    if el.is("EnableShortcutNetworkAction") {
        return Some(Deed::Shortcuts);
    }
    if el.is("EnableDescendantsSpreadingAction") {
        let usual = Spreading::default();
        return Some(Deed::Spreading(Spreading {
            on: bool_or(el, "enabled", usual.on),
            every: i32_or(el, "worldstepsperspreadattempt", usual.every),
            distance: i32_or(el, "maxdistancefromshortcut", usual.distance),
            wanted: [
                numbers(el, "minoutpostsperzone", &usual.wanted[0]),
                numbers(el, "maxoutpostsperzone", &usual.wanted[1]),
            ],
        }));
    }
    if el.is("OpenOutpostManagementUIAction") {
        return Some(Deed::Manage);
    }
    if el.is("OpenCampaignInteractionAction") {
        return Some(Deed::Menu {
            speaker_tag: text(el, "speakertag"),
            target_tag: text(el, "targettag"),
            kind: text(el, "interactiontype"),
        });
    }
    if el.is("OutpostCeasefireAction") {
        return Some(Deed::Ceasefire(bool_or(el, "enabled", true)));
    }
    if el.is("DlcEndingAction") {
        return Some(Deed::Ending(text(el, "slideshowprefab")));
    }
    if el.is("DiscoverLocationAction") {
        return Some(Deed::Discover {
            at: At::read(el, At::End),
            visited: bool_or(el, "markasvisited", false),
        });
    }
    el.is("ModifyResourceAction").then(|| {
        Deed::Resource(ResourceDeed {
            resource: text(el, "resource"),
            op: Operator::parse(&text(el, "operation")).unwrap_or(Operator::Set),
            value: f32_or(el, "value", 0.0),
            duration: i32_or(el, "duration", 0),
            at: At::read(el, At::Current),
            source: match text(el, "source").to_ascii_lowercase().as_str() {
                "cargoarrived" => DeedSource::CargoArrived,
                "crewreturned" => DeedSource::CrewReturned,
                "eventdwellerinteraction" => DeedSource::Talk,
                _ => DeedSource::Unknown,
            },
            log_text: text(el, "logtexttag"),
        })
    })
}
