// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the panel of properties shows of the selection: which properties, in
//! which order, with which values.
//! Rules: `docs/specs/sub-editor/03-properties.md` §1, §3.4, §4.

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs, StructurePrefab};
use abyssal_xml::Element;
use abyssal_xml::lossless::RawElement;

use crate::catalogue::{ITEM, Kind, Mark, Property, STRUCTURE, Type, When, component};
use crate::document::{Document, Entity, EntityType, Handle};
use crate::history::{Edit, Label};
use crate::parts::{part_mut, place_of, set};
use crate::session::Session;

/// A property in the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The kind that declares it: its texts have that name.
    pub kind: &'static str,
    /// The property.
    pub property: &'static Property,
    /// Its value; `None`: the selected things have different ones.
    pub value: Option<String>,
}

/// Properties of one thing: of the entity, or of a component of an item.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// The component's place in the prefab.
    pub part: Option<usize>,
    /// The component's name; empty for the entity itself.
    pub title: String,
    /// The key of a title within the section and the properties under it; the first group has none.
    pub groups: Vec<(Option<&'static str>, Vec<Line>)>,
}

/// Rooms: what is no property of all entities.
pub static HULL: Kind = Kind {
    name: "Hull",
    base: Some(&crate::catalogue::MAP_ENTITY),
    own: &HULL_OWN,
};
static HULL_OWN: [Property; 4] = [
    Property::plain("RoomName", Type::Text, ""),
    Property::plain("AmbientLight", Type::Color, "0,0,0,0"),
    Property::plain("IsWetRoom", Type::Bool, "False"),
    Property::plain("AvoidStaying", Type::Bool, "False"),
];

/// Openings.
pub static GAP: Kind = Kind {
    name: "Gap",
    base: None,
    own: &GAP_OWN,
};
static GAP_OWN: [Property; 1] = [Property::plain("HiddenInGame", Type::Bool, "False")];

/// Points of paths.
pub static WAY_POINT: Kind = Kind {
    name: "WayPoint",
    base: None,
    own: &[],
};

/// Spawn points; their texts are not those of properties.
pub static SPAWN_POINT: Kind = Kind {
    name: "WayPoint",
    base: None,
    own: &SPAWN_OWN,
};
/// What a spawn point can be for (`04-hulls-gaps-waypoints.md` §7.6).
pub const SPAWNS: [&str; 7] = [
    "Human",
    "Enemy",
    "Cargo",
    "Corpse",
    "Submarine",
    "ExitPoint",
    "Disabled",
];
static SPAWN_OWN: [Property; 5] = [
    Property::plain("spawn", Type::Choice(&SPAWNS), "Human"),
    Property::plain("idcarddesc", Type::Text, ""),
    Property::plain("idcardtags", Type::Text, ""),
    Property::plain("tags", Type::Text, ""),
    Property::plain("job", Type::Identifier, ""),
];

enum Prefab<'a> {
    Item(&'a ItemPrefab),
    Structure(&'a StructurePrefab),
    None,
}

fn prefab<'a>(entity: &Entity, prefabs: &'a MapPrefabs) -> Prefab<'a> {
    let identifier = entity.element.attr("identifier").unwrap_or_default().trim();
    match entity.kind {
        EntityType::Item => {
            { prefabs.item(identifier) }.map_or(Prefab::None, |i| Prefab::Item(&prefabs.items[i]))
        }
        EntityType::Structure => { prefabs.structure(identifier) }
            .map_or(Prefab::None, |i| Prefab::Structure(&prefabs.structures[i])),
        _ => Prefab::None,
    }
}

/// The kind of an entity's own properties.
#[must_use]
pub fn kind_of(entity: &Entity) -> Option<&'static Kind> {
    match entity.kind {
        EntityType::Item => Some(&ITEM),
        EntityType::Structure => Some(&STRUCTURE),
        EntityType::Hull => Some(&HULL),
        EntityType::Gap => Some(&GAP),
        EntityType::WayPoint => {
            let path = entity
                .element
                .attr("spawn")
                .is_none_or(|s| s.trim().eq_ignore_ascii_case("path"));
            Some(if path { &WAY_POINT } else { &SPAWN_POINT })
        }
        EntityType::LinkedSubmarine => None,
    }
}

fn is_component(prefab: &ItemPrefab, kinds: &[&str]) -> bool {
    { prefab.components.iter() }.any(|c| {
        kinds
            .iter()
            .any(|k| component(&c.name).name.eq_ignore_ascii_case(k))
    })
}

fn yes(element: &Element, name: &str) -> bool {
    element
        .attr(name)
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
}

/// Whether the editor shows a property (§1.1).
fn shown(property: &Property, prefab: &Prefab<'_>, part: Option<usize>) -> bool {
    let Mark::When(when, _) = property.mark else {
        return true;
    };
    match prefab {
        Prefab::Structure(p) => match when {
            When::HasBody | When::BodyByDefault => p.body,
            When::Rotatable => p.editing.rotatable,
            _ => false,
        },
        Prefab::Item(p) => {
            let panel = is_component(p, &["ConnectionPanel"]);
            let own = part.and_then(|k| p.components.get(k)).map(|c| &c.element);
            match when {
                When::Server => false,
                When::WifiChat => true,
                When::Swappable => p.editing.swappable,
                When::Rotatable => {
                    p.allow_rotating && (p.body.is_none() || p.static_body.is_some())
                }
                When::Impacts => p.editing.impacts,
                When::Pickable => is_component(
                    p,
                    &[
                        "Pickable",
                        "Holdable",
                        "Wearable",
                        "MeleeWeapon",
                        "Throwable",
                        "RangedWeapon",
                        "RepairTool",
                        "IdCard",
                        "Sprayer",
                        "Growable",
                    ],
                ),
                When::Turret => is_component(p, &["Turret"]),
                When::HasBody | When::BodyByDefault => p.has_body,
                When::Attachable => p.attachable,
                When::HasPanel => panel,
                When::ToggleController => panel && own.is_some_and(|e| yes(e, "istoggle")),
                When::IntegratedButtons => own.is_some_and(|e| yes(e, "hasintegratedbuttons")),
            }
        }
        Prefab::None => false,
    }
}

/// The value of a property: of the thing itself, or of its prefab, or the usual one.
fn value(entity: &Entity, prefab: &Prefab<'_>, part: Option<usize>, property: &Property) -> String {
    let name = property.name;
    let written = |text: &str| property.text(text).unwrap_or_else(|| text.to_owned());
    let own: Option<&RawElement> = match (part, prefab) {
        (None, _) => Some(&entity.element),
        (Some(k), Prefab::Item(p)) => place_of(&entity.element, p, k).and_then(|place| {
            entity
                .element
                .elements()
                .find(|(i, _)| *i == place)
                .map(|(_, e)| e)
        }),
        _ => None,
    };
    if let Some(value) = own.and_then(|e| e.attr(name)) {
        return written(value);
    }
    let of_prefab = match (part, prefab) {
        (Some(k), Prefab::Item(p)) => p
            .components
            .get(k)
            .and_then(|c| c.element.attr(name))
            .map(str::to_owned),
        (None, Prefab::Item(p)) => match name {
            "SpriteDepth" => p.sprite.as_ref().map(|s| s.depth.to_string()),
            "Tags" => Some(p.tags.join(",")),
            "Condition" | "MaxCondition" => Some(p.max_condition.to_string()),
            _ => {
                let mut all = p.attributes.iter();
                all.find(|(n, _)| n.eq_ignore_ascii_case(name))
                    .map(|(_, v)| v.clone())
            }
        },
        (None, Prefab::Structure(p)) => match name {
            "SpriteDepth" => p.sprite.as_ref().map(|s| s.depth.to_string()),
            "Scale" => Some(p.scale.to_string()),
            "MaxHealth" => Some(p.health.to_string()),
            "CastShadow" => Some(p.cast_shadow.to_string()),
            "NoAITarget" => Some(p.no_ai_target.to_string()),
            "SpriteColor" => Some(p.sprite_color.map(|c| c.to_string()).join(",")),
            "TextureScale" => Some(p.texture_scale.map(|c| c.to_string()).join(",")),
            _ => None,
        },
        _ => None,
    };
    let value = of_prefab.or_else(|| property.default.map(str::to_owned));
    written(&value.unwrap_or_default())
}

fn section(
    document: &Document,
    prefabs: &MapPrefabs,
    some: &[Handle],
    part: Option<usize>,
    title: String,
    kind: &'static Kind,
) -> Section {
    let entities: Vec<(&Entity, Prefab<'_>)> = { some.iter() }
        .filter_map(|h| document.get(*h))
        .map(|e| (e, prefab(e, prefabs)))
        .collect();
    let mut groups: Vec<(Option<&'static str>, Vec<Line>)> = vec![(None, Vec::new())];
    let mut under = None;
    let first = entities.first();
    for (owner, property) in kind.properties() {
        under = property.header.or(under);
        if !first.is_some_and(|(_, p)| shown(property, p, part)) {
            continue;
        }
        let mut values = entities.iter().map(|(e, p)| value(e, p, part, property));
        let one = values.next().unwrap_or_default();
        let same = values.all(|v| property.same(&v, &one));
        let line = Line {
            kind: owner.name,
            property,
            value: same.then_some(one),
        };
        match groups.iter_mut().find(|(h, _)| *h == under) {
            Some((_, lines)) => lines.push(line),
            None => groups.push((under, vec![line])),
        }
    }
    groups.retain(|(_, lines)| !lines.is_empty());
    Section {
        part,
        title,
        groups,
    }
}

impl Session {
    /// The selected things that are changed together with the first one: those of its kind, and for components those of
    /// the same prefab.
    #[must_use]
    pub fn fellows(&self, first: Handle, part: Option<usize>) -> Vec<Handle> {
        let document = self.document();
        let of = |h: Handle| document.get(h);
        let identifier = |e: &Entity| {
            e.element
                .attr("identifier")
                .unwrap_or_default()
                .to_ascii_lowercase()
        };
        let Some(one) = of(first) else {
            return Vec::new();
        };
        let mut all = vec![first];
        all.extend(self.selection.iter().filter(|h| *h != first).filter(|h| {
            of(*h).is_some_and(|e| {
                let kind = std::ptr::eq(
                    kind_of(e).map_or(std::ptr::null(), |k| k),
                    kind_of(one).map_or(std::ptr::null(), |k| k),
                );
                kind && (part.is_none() || identifier(e) == identifier(one))
            })
        }));
        all
    }

    /// Everything the panel shows of an entity (§4.3).
    #[must_use]
    pub fn sections(&self, first: Handle) -> Vec<Section> {
        let document = self.document();
        let Some(entity) = document.get(first) else {
            return Vec::new();
        };
        let prefabs = self.prefabs();
        let mut out = Vec::new();
        if let Some(kind) = kind_of(entity) {
            let fellows = self.fellows(first, None);
            out.push(section(
                document,
                prefabs,
                &fellows,
                None,
                String::new(),
                kind,
            ));
        }
        if let Prefab::Item(p) = prefab(entity, prefabs) {
            let fellows = self.fellows(first, Some(0));
            for (k, part) in p.components.iter().enumerate() {
                let kind = component(&part.name);
                let s = section(
                    document,
                    prefabs,
                    &fellows,
                    Some(k),
                    part.name.clone(),
                    kind,
                );
                if !s.groups.is_empty() {
                    out.push(s);
                }
            }
        }
        out
    }

    /// Takes away what was changed: the things are as their prefabs make them (§4.7).
    pub fn reset(&mut self, some: &[Handle]) {
        const KEPT: [&str; 6] = ["name", "identifier", "ID", "rect", "linked", "Layer"];
        let prefabs = std::sync::Arc::clone(self.prefabs());
        let label = Label {
            key: "resettoprefab",
            args: Vec::new(),
        };
        let some = some.to_vec();
        self.command(label, |edit: &mut Edit<'_>| {
            for handle in some {
                let parts: Option<Vec<String>> =
                    edit.document()
                        .get(handle)
                        .and_then(|e| match prefab(e, &prefabs) {
                            Prefab::Item(p) => {
                                Some(p.components.iter().map(|c| c.name.clone()).collect())
                            }
                            Prefab::Structure(_) => Some(Vec::new()),
                            Prefab::None => None,
                        });
                let Some(parts) = parts else { continue };
                edit.change(handle, |element| {
                    let known = |a: &abyssal_xml::lossless::RawAttr| {
                        let property = ITEM
                            .property(&a.name)
                            .or_else(|| STRUCTURE.property(&a.name));
                        property.is_none() || KEPT.iter().any(|k| a.name.eq_ignore_ascii_case(k))
                    };
                    element.retain_attrs(known);
                    for child in element.children_mut() {
                        if let abyssal_xml::lossless::RawNode::Element(e) = &mut child.node
                            && parts.iter().any(|p| e.is(p))
                        {
                            let kind = component(e.name());
                            e.retain_attrs(|a| kind.property(&a.name).is_none());
                        }
                    }
                });
            }
        });
    }
}

/// Sets a property of an element or of one of its parts; whether the value was one.
pub(crate) fn put(
    element: &mut RawElement,
    prefab: Option<&ItemPrefab>,
    part: Option<usize>,
    property: &Property,
    value: &str,
) -> bool {
    match (part, prefab) {
        (None, _) => set(element, property, value),
        (Some(k), Some(prefab)) => {
            part_mut(element, prefab, k).is_some_and(|e| set(e, property, value))
        }
        (Some(_), None) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{handle, session};

    fn names(section: &Section) -> Vec<&str> {
        let lines = section.groups.iter().flat_map(|(_, l)| l);
        lines.map(|l| l.property.name).collect()
    }

    #[test]
    fn a_lamp_and_a_wall() {
        let mut s = session();
        let (lamp, other, wall) = (handle(&s, 3), handle(&s, 4), handle(&s, 2));
        s.choose(&[lamp], false);
        let all = s.sections(lamp);
        let titles: Vec<&str> = all.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, ["", "LightComponent", "ConnectionPanel"]);
        // It can be turned, but it is nothing that is carried.
        for (name, there) in [
            ("Rotation", true),
            ("SpriteColor", true),
            ("InventoryIconColor", false),
        ] {
            assert_eq!(names(&all[0]).contains(&name), there, "{name}");
        }
        let range = |s: &Session| {
            let all = s.sections(lamp);
            let mut lines = all[1].groups.iter().flat_map(|(_, l)| l.clone());
            lines.find(|l| l.property.name == "Range").unwrap()
        };
        // From the prefab, until the lamp has a value of its own.
        assert_eq!(range(&s).value.as_deref(), Some("100"));
        let property = range(&s).property;
        assert!(s.set_property(&[lamp], Some(0), property, "300"));
        assert_eq!(range(&s).value.as_deref(), Some("300"));
        // Two lamps that differ show nothing; the wall is something else.
        s.choose(&[lamp, other, wall], false);
        assert_eq!(range(&s).value, None);
        // The cable between them is an item too.
        assert_eq!(s.fellows(lamp, None), [lamp, other, handle(&s, 5)]);
        s.reset(&[lamp]);
        assert_eq!(range(&s).value.as_deref(), Some("100"));
        assert!(s.undo());
        assert_eq!(range(&s).value, None);
        let of_wall = s.sections(wall);
        assert_eq!(of_wall.len(), 1);
        assert!(names(&of_wall[0]).contains(&"MaxHealth"));
    }

    #[test]
    fn rooms_openings_and_points() {
        let mut s = session();
        let (hull, gap) = (handle(&s, 1), handle(&s, 9));
        assert_eq!(
            names(&s.sections(hull)[0])[..4],
            ["RoomName", "AmbientLight", "IsWetRoom", "AvoidStaying"]
        );
        assert_eq!(names(&s.sections(gap)[0]), ["HiddenInGame"]);
        let mut point = RawElement::new("WayPoint");
        point.set_attr("x", "0");
        point.set_attr("y", "0");
        point.set_attr("spawn", "Cargo");
        let point = s.place(EntityType::WayPoint, point).unwrap();
        let spawn = &s.sections(point)[0].groups[0].1[0];
        assert_eq!(
            (spawn.property.name, spawn.value.as_deref()),
            ("spawn", Some("Cargo"))
        );
    }
}
