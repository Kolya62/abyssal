// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Variant elements (`variantof` / `inherit`): the parent's XML with the
//! variant's XML merged in.
//!
//! Rules: `docs/specs/content-packages.md` §5.3.

use crate::Element;
use crate::values::parse_f32;

/// The parent identifier of a variant element: `inherit`, else `variantof`.
pub fn parent_identifier(element: &Element) -> Option<&str> {
    element
        .attr("inherit")
        .or_else(|| element.attr("variantof"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Merges `variant` onto a copy of `parent`. `parent_package` is the name of
/// the parent's package when it differs from the variant's: `%ModDir%` in the
/// parent's attributes is then pinned to that package.
pub fn merge_variant(parent: &Element, variant: &Element, parent_package: Option<&str>) -> Element {
    let mut base = parent.clone();
    if let Some(name) = parent_package {
        pin_mod_dir(&mut base, name);
    }
    merge_into(&mut base, variant);
    base.name.clone_from(&variant.name);
    base.line = variant.line;
    base
}

fn pin_mod_dir(element: &mut Element, package: &str) {
    for (_, value) in &mut element.attributes {
        if let Some(pinned) = replace_mod_dir(value, package) {
            *value = pinned;
        }
    }
    for child in &mut element.children {
        pin_mod_dir(child, package);
    }
}

/// Replaces every bare `%ModDir%` (any case) with `%ModDir:<package>%`.
fn replace_mod_dir(value: &str, package: &str) -> Option<String> {
    const TOKEN: &str = "%moddir%";
    let lower = value.to_ascii_lowercase();
    if !lower.contains(TOKEN) {
        return None;
    }
    let mut out = String::with_capacity(value.len() + package.len());
    let mut rest = 0;
    for (i, _) in lower.match_indices(TOKEN) {
        out.push_str(&value[rest..i]);
        out.push_str("%ModDir:");
        out.push_str(package);
        out.push('%');
        rest = i + TOKEN.len();
    }
    out.push_str(&value[rest..]);
    Some(out)
}

fn merge_attributes(base: &mut Element, variant: &Element) {
    for (name, value) in &variant.attributes {
        let existing = base
            .attributes
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name));
        let merged = match existing.as_ref() {
            Some((_, old)) => arithmetic(old, value),
            None => None,
        }
        .unwrap_or_else(|| value.clone());
        match existing {
            Some((_, old)) => *old = merged,
            None => base.attributes.push((name.clone(), merged)),
        }
    }
}

/// `*x` multiplies and `+x` adds to the parent's number. The result is a
/// float if either string contains `.`, else an integer (truncated).
/// `None` if this is not arithmetic or a number does not parse (the value is
/// then taken as written; Abyssal's choice for a case the spec leaves open).
fn arithmetic(old: &str, new: &str) -> Option<String> {
    let (op, operand) = match new.as_bytes().first() {
        Some(b'*') => ('*', &new[1..]),
        Some(b'+') => ('+', &new[1..]),
        _ => return None,
    };
    let a = parse_f32(old.trim()).ok()?;
    let b = parse_f32(operand.trim()).ok()?;
    let r = if op == '*' { a * b } else { a + b };
    Some(if old.contains('.') || new.contains('.') {
        format!("{r}")
    } else {
        format!("{}", r.trunc() as i64)
    })
}

fn merge_into(base: &mut Element, variant: &Element) {
    merge_attributes(base, variant);
    if variant.text.is_some() {
        base.text.clone_from(&variant.text);
    }
    // Children copied from the parent are marked so `<clear/>` can remove
    // them; `from_parent[i]` tells whether base.children[i] came from there.
    let mut from_parent = vec![true; base.children.len()];
    let mut deleted = vec![false; base.children.len()];
    // Removed by `<clearall>`: gone from the parent copy, so later
    // children of the variant cannot match them (§5.3 step 6).
    let mut cleared = vec![false; base.children.len()];
    let mut seen: Vec<(String, usize)> = Vec::new();
    for (vi, child) in variant.children.iter().enumerate() {
        if child.is("clear") {
            let mut kept = Vec::new();
            for (i, c) in std::mem::take(&mut base.children).into_iter().enumerate() {
                if !from_parent.get(i).copied().unwrap_or(false)
                    && !deleted.get(i).copied().unwrap_or(false)
                {
                    kept.push(c);
                }
            }
            kept.extend(variant.children[vi + 1..].iter().cloned());
            base.children = kept;
            return;
        }
        if child.is("clearall") {
            for target in &child.children {
                for (i, c) in base.children.iter().enumerate() {
                    if from_parent[i] && c.is(&target.name) {
                        deleted[i] = true;
                        cleared[i] = true;
                    }
                }
            }
            continue;
        }
        let lower = child.name.to_ascii_lowercase();
        let nth = match seen.iter_mut().find(|(n, _)| *n == lower) {
            Some((_, count)) => {
                *count += 1;
                *count - 1
            }
            None => {
                seen.push((lower, 1));
                0
            }
        };
        let matched = base
            .children
            .iter()
            .enumerate()
            .filter(|(i, c)| from_parent[*i] && !cleared[*i] && c.is(&child.name))
            .nth(nth)
            .map(|(i, _)| i);
        match matched {
            Some(i) if child.attributes.is_empty() && child.children.is_empty() => {
                deleted[i] = true;
            }
            Some(i) => merge_into(&mut base.children[i], child),
            None => {
                base.children.push(child.clone());
                from_parent.push(false);
                deleted.push(false);
                cleared.push(false);
            }
        }
    }
    let mut i = 0;
    base.children.retain(|_| {
        let keep = !deleted[i];
        i += 1;
        keep
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;

    fn el(xml: &str) -> Element {
        Document::parse(xml).unwrap().root
    }

    #[test]
    fn attributes_replace_and_compute() {
        let parent = el(r#"<Item identifier="a" scale="0.5" price="10" tags="x"/>"#);
        let variant = el(r#"<Item identifier="b" variantof="a" scale="*2" price="+5" Tags="y"/>"#);
        let m = merge_variant(&parent, &variant, None);
        assert_eq!(m.attr("identifier"), Some("b"));
        assert_eq!(m.attr("scale"), Some("1"));
        assert_eq!(m.attr("price"), Some("15"));
        assert_eq!(m.attr("tags"), Some("y"));
        assert_eq!(parent_identifier(&variant), Some("a"));
    }

    #[test]
    fn children_match_by_name_and_position() {
        let parent = el(r#"<Item><Sprite texture="p1"/><Sprite texture="p2"/><Body/></Item>"#);
        let variant = el(r#"<Item><Sprite/><sprite texture="v2"/><Extra a="1"/></Item>"#);
        let m = merge_variant(&parent, &variant, None);
        let textures: Vec<_> = m
            .children_named("sprite")
            .map(|s| s.attr("texture"))
            .collect();
        assert_eq!(textures, vec![Some("v2")]);
        assert!(m.child("body").is_some());
        assert!(m.child("extra").is_some());
    }

    #[test]
    fn clear_and_clearall() {
        let parent = el(r#"<Item><A/><B x="1"/><B x="2"/></Item>"#);
        let m = merge_variant(
            &parent,
            &el(r#"<Item><clearall><B/></clearall></Item>"#),
            None,
        );
        assert_eq!(m.children.len(), 1);
        // Elements after `<clearall>` do not merge into the cleared ones.
        let m = merge_variant(
            &parent,
            &el(r#"<Item><clearall><B/></clearall><B y="3"/></Item>"#),
            None,
        );
        let bs: Vec<_> = m.children.iter().filter(|c| c.is("b")).collect();
        assert_eq!(bs.len(), 1);
        assert_eq!((bs[0].attr("x"), bs[0].attr("y")), (None, Some("3")));
        let m = merge_variant(&parent, &el(r#"<Item><C/><clear/><D/></Item>"#), None);
        let names: Vec<_> = m.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["C", "D"]);
    }

    #[test]
    fn mod_dir_is_pinned_across_packages() {
        let parent = el(r#"<Item><Sprite texture="%ModDir%/a.png" other="%ModDir:X%/b"/></Item>"#);
        let m = merge_variant(&parent, &el("<Item/>"), Some("Other Mod"));
        let s = m.child("sprite").unwrap();
        assert_eq!(s.attr("texture"), Some("%ModDir:Other Mod%/a.png"));
        assert_eq!(s.attr("other"), Some("%ModDir:X%/b"));
    }
}
