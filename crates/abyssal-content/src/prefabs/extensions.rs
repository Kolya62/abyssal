// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Components that a package adds to items of other packages
//! (`ItemExtensions` files).
//! Rules: `docs/specs/home-harbor/02-resources.md` §10.

use abyssal_xml::{Element, values};

use crate::prefab_files::{PrefabSource, Shape, active, sources};
use crate::prefabs::attrs::str_or;

/// Components for some items.
#[derive(Debug, Clone, PartialEq)]
struct Extension {
    items: Vec<String>,
    tags: Vec<String>,
    components: Vec<Element>,
}

/// Every active extension, in definition order.
#[derive(Debug, Clone, Default)]
pub struct Extensions {
    list: Vec<Extension>,
    /// Package index and message.
    pub errors: Vec<(usize, String)>,
}

impl Extensions {
    /// From the loaded packages.
    pub fn from_reports(reports: &[crate::PackageLoadReport]) -> Self {
        Self::build(&sources(reports, "ItemExtensions"))
    }

    /// From the files' roots.
    pub fn build(files: &[PrefabSource<'_>]) -> Self {
        let shape = Shape {
            plural: &["itemextensions"],
            prefab: "",
            id_attr: "identifier",
        };
        let mut errors = Vec::new();
        let names = |el: &Element, a: &str| -> Vec<String> {
            let parts = str_or(el, a).split(',').map(str::trim);
            parts.filter(|x| !x.is_empty()).map(str::to_owned).collect()
        };
        let list = active(files, shape, &mut errors)
            .iter()
            .map(|c| Extension {
                // Without a list its own name is that of the item.
                items: if c.element.attr("items").is_some() {
                    names(c.element, "items")
                } else {
                    vec![c.identifier.clone()]
                },
                tags: names(c.element, "tags"),
                components: c.element.children.clone(),
            })
            .collect();
        Self { list, errors }
    }

    /// The components added to the item with this element: first by its
    /// identifier, then by its sorted tags; no extension twice.
    pub fn of(&self, identifier: &str, item: &Element) -> Vec<Element> {
        if self.list.is_empty() {
            return Vec::new();
        }
        let among = |list: &[String], what: &str| list.iter().any(|x| x.eq_ignore_ascii_case(what));
        let mut taken: Vec<usize> = Vec::new();
        for (i, e) in self.list.iter().enumerate() {
            if among(&e.items, identifier) {
                taken.push(i);
            }
        }
        let mut tags: Vec<&str> = values::identifier_list(str_or(item, "tags")).collect();
        tags.sort_unstable();
        for tag in tags {
            for (i, e) in self.list.iter().enumerate() {
                if among(&e.tags, tag) && !taken.contains(&i) {
                    taken.push(i);
                }
            }
        }
        let components = taken.into_iter().flat_map(|i| &self.list[i].components);
        components.cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn components_come_by_name_then_by_tag_and_once() {
        let doc = Document::parse(
            r#"<ItemExtensions>
                 <Extension identifier="_a" tags="zinc,apple"><A/></Extension>
                 <Extension identifier="lamp"><B/><C/></Extension>
                 <Extension identifier="lamp2" items="box, lamp" tags="apple"><D/></Extension>
                 <Extension identifier="_e" tags="bolt"><E/></Extension>
               </ItemExtensions>"#,
        )
        .unwrap();
        let e = Extensions::build(&[PrefabSource {
            root: &doc.root,
            priority: 0,
        }]);
        assert_eq!(e.errors, []);
        let of = |id: &str, tags: &[&str]| -> String {
            let item = Element {
                attributes: vec![("tags".to_owned(), tags.join(","))],
                ..Element::default()
            };
            e.of(id, &item).iter().map(|c| c.name.as_str()).collect()
        };
        assert_eq!(of("Lamp", &["zinc", "bolt", "Apple"]), "BCDAE");
        assert_eq!(of("box", &[]), "D");
        assert_eq!(of("lamp2", &[]), "", "it names its items");
        assert_eq!(of("other", &["none"]), "");
    }
}
