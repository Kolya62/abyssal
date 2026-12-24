// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Generic prefab files: plural containers, `<Override>`, `<Clear>`, base
//! definitions and the active prefab per identifier.
//! Rules: docs/specs/content-packages.md §5.2, §6.3.

use abyssal_core::collections::HashMap;

use abyssal_xml::Element;

/// One prefab file of a package.
#[derive(Debug, Clone, Copy)]
pub struct PrefabSource<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Load priority: the package's position in the load order (lower =
    /// higher priority).
    pub priority: usize,
}

/// What one prefab type looks like in its files.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shape {
    /// Plural container names (lower case).
    pub plural: &'static [&'static str],
    /// The prefab element name (lower case); empty: every other name.
    pub prefab: &'static str,
    /// The identifier attribute.
    pub id_attr: &'static str,
}

/// A prefab element found in a file.
#[derive(Debug, Clone)]
pub(crate) struct Candidate<'a> {
    pub element: &'a Element,
    pub priority: usize,
    pub is_override: bool,
    pub identifier: String,
}

fn collect<'a>(
    el: &'a Element,
    shape: Shape,
    priority: usize,
    is_override: bool,
    out: &mut Vec<Candidate<'a>>,
    clears: &mut bool,
    errors: &mut Vec<(usize, String)>,
) {
    if el.is("override") {
        for child in &el.children {
            collect(child, shape, priority, true, out, clears, errors);
        }
    } else if el.is("clear") {
        *clears = true;
    } else if shape.plural.iter().any(|p| el.is(p)) {
        for child in &el.children {
            collect(child, shape, priority, is_override, out, clears, errors);
        }
    } else if shape.prefab.is_empty() || el.is(shape.prefab) {
        let id = el.attr(shape.id_attr).unwrap_or("").trim();
        if id.is_empty() {
            errors.push((
                priority,
                format!("<{}> on line {} has no {}", el.name, el.line, shape.id_attr),
            ));
        } else {
            out.push(Candidate {
                element: el,
                priority,
                is_override,
                identifier: id.to_owned(),
            });
        }
    } else {
        errors.push((
            priority,
            format!("invalid element <{}> on line {}", el.name, el.line),
        ));
    }
}

/// The active prefab elements of every file, in first-definition order
/// (§5.2): per identifier (letter case ignored) the override of the lowest
/// priority index, else the base; a second base is an error; a `<Clear>`
/// hides files of packages with a lower index than the highest-index
/// clearing package.
pub(crate) fn active<'a>(
    files: &[PrefabSource<'a>],
    shape: Shape,
    errors: &mut Vec<(usize, String)>,
) -> Vec<Candidate<'a>> {
    let mut candidates = Vec::new();
    let mut floor: Option<usize> = None;
    for f in files {
        let mut clears = false;
        collect(
            f.root,
            shape,
            f.priority,
            false,
            &mut candidates,
            &mut clears,
            errors,
        );
        if clears {
            floor = Some(floor.map_or(f.priority, |x| x.max(f.priority)));
        }
    }
    let mut order: Vec<String> = Vec::new();
    let mut chosen: HashMap<String, Candidate<'a>> = HashMap::default();
    for c in candidates {
        if floor.is_some_and(|f| c.priority < f) {
            continue;
        }
        let key = c.identifier.to_lowercase();
        match chosen.get(&key) {
            None => {
                order.push(key.clone());
                chosen.insert(key, c);
            }
            Some(existing) => {
                if c.is_override {
                    if !existing.is_override || c.priority < existing.priority {
                        chosen.insert(key, c);
                    }
                } else if !existing.is_override {
                    errors.push((
                        c.priority,
                        format!(
                            "a {} with the identifier \"{}\" already exists; try overriding",
                            shape.prefab, c.identifier
                        ),
                    ));
                }
            }
        }
    }
    order
        .into_iter()
        .filter_map(|k| chosen.remove(&k))
        .collect()
}

/// The root elements of every loaded file of a content type, with the
/// package priority (the index of the report).
pub(crate) fn sources<'a>(
    reports: &'a [crate::PackageLoadReport],
    kind: &str,
) -> Vec<PrefabSource<'a>> {
    let mut out = Vec::new();
    for report in reports {
        for (entry, result) in &report.files {
            if !entry.kind.eq_ignore_ascii_case(kind) {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            out.push(PrefabSource {
                root: &doc.root,
                priority: report.package,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    const SHAPE: Shape = Shape {
        plural: &["things"],
        prefab: "thing",
        id_attr: "identifier",
    };

    #[test]
    fn overrides_bases_clear_and_errors() {
        let a = Document::parse(
            r#"<Things><Thing identifier="a" v="1"/><Thing identifier="b"/><Bad/></Things>"#,
        )
        .unwrap();
        let b = Document::parse(
            r#"<Things><Override><Thing identifier="A" v="2"/></Override><Thing identifier="b"/></Things>"#,
        )
        .unwrap();
        let mut errors = Vec::new();
        let files = [
            PrefabSource {
                root: &b.root,
                priority: 0,
            },
            PrefabSource {
                root: &a.root,
                priority: 1,
            },
        ];
        let got = active(&files, SHAPE, &mut errors);
        let ids: Vec<_> = got
            .iter()
            .map(|c| (c.identifier.as_str(), c.element.attr("v")))
            .collect();
        assert_eq!(ids, [("A", Some("2")), ("b", None)]);
        assert_eq!(errors.len(), 2, "{errors:?}");
        // A clearing file hides lower indices.
        let c = Document::parse(r#"<Things><Clear/><Thing identifier="c"/></Things>"#).unwrap();
        let files = [
            PrefabSource {
                root: &a.root,
                priority: 0,
            },
            PrefabSource {
                root: &c.root,
                priority: 1,
            },
        ];
        let got = active(&files, SHAPE, &mut Vec::new());
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].identifier, "c");
    }
}
