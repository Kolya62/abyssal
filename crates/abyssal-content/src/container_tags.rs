// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Container tag prefabs (`ContainerTag` files) and the container type line
//! of item container windows.
//! Rules: `docs/specs/inventory-hud.md` §4.5.

use abyssal_xml::Element;
use abyssal_xml::values::parse_bool;

/// One `<ContainerTag>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerTag {
    /// `identifier`.
    pub identifier: String,
    /// `nameidentifier` (shares another tag's texts).
    pub name_identifier: Option<String>,
    /// `showincontainerui` (default true).
    pub show_in_container_ui: bool,
    /// `category`: the kind of submarine it is for.
    pub category: String,
    /// `recommendedamount`: so many containers of it a submarine should have.
    pub recommended_amount: usize,
    /// `warnifless` (default true).
    pub warn_if_less: bool,
}

impl ContainerTag {
    /// The identifier whose `tagname.*` / `tagdescription.*` texts it uses.
    pub fn text_identifier(&self) -> &str {
        self.name_identifier.as_deref().unwrap_or(&self.identifier)
    }
}

/// Reads the `<ContainerTag>` elements of a `ContainerTags` file (later
/// files replace earlier tags with the same identifier).
pub fn parse_container_tags(root: &Element, into: &mut Vec<ContainerTag>) {
    for el in root.children.iter().filter(|c| c.is("containertag")) {
        let Some(identifier) = el
            .attr("identifier")
            .map(str::trim)
            .filter(|v| !v.is_empty())
        else {
            continue;
        };
        let tag = ContainerTag {
            identifier: identifier.to_owned(),
            name_identifier: el
                .attr("nameidentifier")
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned),
            show_in_container_ui: el
                .attr("showincontainerui")
                .and_then(|v| parse_bool(v.trim()).ok())
                .unwrap_or(true),
            category: el.attr("category").unwrap_or_default().trim().to_owned(),
            recommended_amount: { el.attr("recommendedamount") }
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(0),
            warn_if_less: { el.attr("warnifless") }
                .and_then(|v| parse_bool(v.trim()).ok())
                .unwrap_or(true),
        };
        into.retain(|t| !t.identifier.eq_ignore_ascii_case(identifier));
        into.push(tag);
    }
}

/// The container type line and its tooltip (§4.5) for an item's tags.
/// `text` looks a text tag up (current language with the English
/// fallback; `None` when it does not exist). `None` when no tag counts.
pub fn container_type_line(
    tags: &[String],
    prefabs: &[ContainerTag],
    text: &dyn Fn(&str) -> Option<String>,
) -> Option<(String, String)> {
    let mut named: Vec<(String, &ContainerTag)> = Vec::new();
    for t in tags {
        let Some(p) = prefabs
            .iter()
            .find(|p| p.identifier.eq_ignore_ascii_case(t))
        else {
            continue;
        };
        if !p.show_in_container_ui || named.iter().any(|(_, q)| std::ptr::eq(*q, p)) {
            continue;
        }
        let Some(name) = text(&format!("tagname.{}", p.text_identifier())) else {
            continue;
        };
        named.push((name, p));
    }
    // Ordinal order of the names, one entry per distinct name.
    named.sort_by(|a, b| a.0.cmp(&b.0));
    named.dedup_by(|a, b| a.0 == b.0);
    let description = |p: &ContainerTag| {
        text(&format!("tagdescription.{}", p.text_identifier())).unwrap_or_default()
    };
    let line = match named.len() {
        0 => return None,
        1 => named[0].0.clone(),
        2 => text("containertype.two")
            .unwrap_or_else(|| "[tag1], [tag2]".to_owned())
            .replace("[tag1]", &named[0].0)
            .replace("[tag2]", &named[1].0),
        _ => text("containertype.multiple").unwrap_or_else(|| "Mixed storage".to_owned()),
    };
    let tooltip = if named.len() == 1 {
        description(named[0].1)
    } else {
        named
            .iter()
            .map(|(name, p)| {
                let d = description(p);
                let head = format!("‖color:gui.textcolordim‖{name}‖end‖");
                if d.is_empty() {
                    head
                } else {
                    format!("{head}\n{d}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Some((line, tooltip))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags() -> Vec<ContainerTag> {
        let doc = abyssal_xml::Document::parse(
            r#"<ContainerTags>
                 <ContainerTag identifier="engcab"/>
                 <ContainerTag identifier="wreckengcab" nameidentifier="engcab"/>
                 <ContainerTag identifier="storagecab"/>
                 <ContainerTag identifier="mineralcab"/>
                 <ContainerTag identifier="hidden" showincontainerui="false"/>
               </ContainerTags>"#,
        )
        .expect("xml");
        let mut v = Vec::new();
        parse_container_tags(&doc.root, &mut v);
        v
    }

    fn text(tag: &str) -> Option<String> {
        Some(
            match tag {
                "tagname.engcab" => "Engineering cabinet",
                "tagname.storagecab" => "Storage cabinet",
                "tagname.mineralcab" => "Mineral cabinet",
                "tagname.hidden" => "Hidden",
                "tagdescription.engcab" => "Tools.",
                "containertype.two" => "[tag1], [tag2]",
                "containertype.multiple" => "Mixed storage",
                _ => return None,
            }
            .to_owned(),
        )
    }

    #[test]
    fn type_lines_of_the_spec_examples() {
        let p = tags();
        let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            container_type_line(&s(&["engcab", "container"]), &p, &text),
            Some(("Engineering cabinet".into(), "Tools.".into()))
        );
        // Same base name counts once.
        assert_eq!(
            container_type_line(&s(&["wreckengcab", "engcab"]), &p, &text).map(|l| l.0),
            Some("Engineering cabinet".into())
        );
        assert_eq!(
            container_type_line(&s(&["storagecab", "mineralcab"]), &p, &text).map(|l| l.0),
            Some("Mineral cabinet, Storage cabinet".into())
        );
        assert_eq!(
            container_type_line(&s(&["storagecab", "mineralcab", "engcab"]), &p, &text)
                .map(|l| l.0),
            Some("Mixed storage".into())
        );
        assert_eq!(
            container_type_line(&s(&["hidden", "locker"]), &p, &text),
            None
        );
    }
}
