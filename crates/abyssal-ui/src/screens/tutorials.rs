// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The tutorial list the main menu shows.
//! Rules: `docs/specs/tutorials.md` §1–3, §5.

use std::path::PathBuf;

use abyssal_xml::{Element, values};

use crate::style::SpriteDef;

/// What the Tutorials panel needs of one tutorial.
#[derive(Debug, Clone, PartialEq)]
pub struct TutorialInfo {
    /// Prefab identifier.
    pub identifier: String,
    /// Sort key (default the largest int).
    pub order: i32,
    /// Banner sprite.
    pub banner: Option<SpriteDef>,
    /// Loaded from an `<Override>`.
    pub is_override: bool,
}

impl TutorialInfo {
    /// Text key of the name (also the completion name, §2).
    pub fn name_key(&self) -> String {
        format!("tutorial.{}", self.identifier)
    }

    /// Text key of the description.
    pub fn description_key(&self) -> String {
        format!("tutorial.{}.description", self.identifier)
    }
}

/// Reads one `Tutorials` file. Unknown elements where tutorials are
/// expected are errors (§1.2); a tutorial without an identifier fails the
/// file (§1.3).
pub fn parse_file(
    root: &Element,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
) -> Result<Vec<TutorialInfo>, String> {
    let mut out = Vec::new();
    walk(root, false, resolve, &mut out)?;
    Ok(out)
}

fn walk(
    e: &Element,
    is_override: bool,
    resolve: &dyn Fn(&str) -> Option<PathBuf>,
    out: &mut Vec<TutorialInfo>,
) -> Result<(), String> {
    if e.is("tutorials") || e.is("override") {
        let flag = is_override || e.is("override");
        for child in &e.children {
            walk(child, flag, resolve, out)?;
        }
        Ok(())
    } else if e.is("clear") {
        Ok(())
    } else if e.is("tutorial") {
        let identifier = e
            .attr("identifier")
            .map(str::trim)
            .filter(|i| !i.is_empty())
            .ok_or_else(|| format!("tutorial without identifier (line {})", e.line))?;
        let order = match e.attr("order") {
            Some(v) => {
                values::parse_i32(v).map_err(|err| format!("tutorial {identifier}: {err}"))?
            }
            None => i32::MAX,
        };
        let banner = e.child("banner").map(|b| SpriteDef::parse(b, resolve));
        if banner.as_ref().is_some_and(|b| b.texture.is_none())
            && e.child("banner").and_then(|b| b.attr("texture")).is_none()
        {
            return Err(format!("tutorial {identifier}: banner without texture"));
        }
        out.push(TutorialInfo {
            identifier: identifier.to_owned(),
            order,
            banner,
            is_override,
        });
        Ok(())
    } else {
        Err(format!("invalid element <{}> in a tutorials file", e.name))
    }
}

/// Combines the files of all enabled packages (highest priority first) into
/// the list order: overrides replace the base with the same identifier;
/// sorted by `order`, ties by identifier (Abyssal's deterministic choice,
/// §3.2).
pub fn combine(files: Vec<Vec<TutorialInfo>>) -> Vec<TutorialInfo> {
    let mut list: Vec<TutorialInfo> = Vec::new();
    // Lowest priority first, so higher-priority overrides win.
    for file in files.into_iter().rev() {
        for t in file {
            match list
                .iter_mut()
                .find(|x| x.identifier.eq_ignore_ascii_case(&t.identifier))
            {
                Some(existing) if t.is_override => *existing = t,
                Some(_) => {
                    tracing::warn!("tutorial {} already exists; try overriding", t.identifier)
                }
                None => list.push(t),
            }
        }
    }
    list.sort_by(|a, b| {
        a.order.cmp(&b.order).then_with(|| {
            a.identifier
                .to_lowercase()
                .cmp(&b.identifier.to_lowercase())
        })
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn parses_orders_and_overrides() {
        let resolve = |p: &str| Some(PathBuf::from(p));
        let base = Document::parse(
            r#"<Tutorials><Tutorial identifier="roles" order="2"/><Tutorial identifier="basic" order="1"><Banner texture="b.png"/></Tutorial><Tutorial identifier="zzz"/></Tutorials>"#,
        )
        .unwrap();
        let modded =
            Document::parse(r#"<Override><Tutorial identifier="ROLES" order="0"/></Override>"#)
                .unwrap();
        let list = combine(vec![
            parse_file(&modded.root, &resolve).unwrap(),
            parse_file(&base.root, &resolve).unwrap(),
        ]);
        let ids: Vec<&str> = list.iter().map(|t| t.identifier.as_str()).collect();
        assert_eq!(ids, ["ROLES", "basic", "zzz"]);
        assert!(list[1].banner.is_some());
        assert_eq!(list[2].order, i32::MAX);
        assert_eq!(list[1].name_key(), "tutorial.basic");
        let bad = Document::parse(r#"<Tutorials><Other/></Tutorials>"#).unwrap();
        assert!(parse_file(&bad.root, &resolve).is_err());
        let bad = Document::parse(r#"<Tutorial order="1"/>"#).unwrap();
        assert!(parse_file(&bad.root, &resolve).is_err());
    }
}
