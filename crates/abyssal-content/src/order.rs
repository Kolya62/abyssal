// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Automatic ordering of the enabled regular packages by their dependencies'
//! `order`. Rules: `docs/specs/content-packages.md` §1.4.1.

use std::collections::BTreeSet;

use crate::path::satisfies;
use crate::{ContentPackage, DependencyOrder};

/// The constraints contain a cycle (or a package that depends on itself);
/// the original then keeps the list unchanged and reports one error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the mod list could not be ordered automatically: the order constraints form a cycle")]
pub struct OrderCycle;

/// Sorts `list` (indices into `packages`, top = highest priority) so that
/// every `Above`/`Below` constraint holds, changing as little as possible:
/// a package is placed once everything that must be above it is placed, and
/// among the ready packages the one highest in the input goes first. A list
/// that already satisfies all constraints comes back unchanged.
///
/// Each dependency resolves to the first package of `list` it matches;
/// dependencies matching nothing in `list` add no constraint.
pub fn auto_order(list: &[usize], packages: &[ContentPackage]) -> Result<Vec<usize>, OrderCycle> {
    let n = list.len();
    // (above, below) pairs of positions in `list`.
    let mut edges: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (position, &index) in list.iter().enumerate() {
        let Some(package) = packages.get(index) else {
            continue;
        };
        for dependency in &package.dependencies {
            if dependency.order == DependencyOrder::None {
                continue;
            }
            let Some(target) = list.iter().position(|&other| {
                packages
                    .get(other)
                    .is_some_and(|p| satisfies(dependency, p))
            }) else {
                continue;
            };
            if target == position {
                return Err(OrderCycle);
            }
            edges.insert(match dependency.order {
                DependencyOrder::Above => (position, target),
                DependencyOrder::Below => (target, position),
                DependencyOrder::None => continue,
            });
        }
    }
    let mut waiting_for = vec![0usize; n];
    for &(_, below) in &edges {
        waiting_for[below] += 1;
    }
    let mut placed = vec![false; n];
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let Some(next) = (0..n).find(|&p| !placed[p] && waiting_for[p] == 0) else {
            return Err(OrderCycle);
        };
        placed[next] = true;
        out.push(list[next]);
        for &(above, below) in &edges {
            if above == next {
                waiting_for[below] -= 1;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PackageOrigin;
    use abyssal_xml::Document;
    use std::path::Path;

    /// Builds packages from `(name, dependencies XML)` and sorts them in the
    /// given order; returns the names in the result order.
    fn run(
        specs: &[(&str, &str)],
        extra_attrs: &[(&str, &str)],
    ) -> Result<Vec<String>, OrderCycle> {
        let packages: Vec<ContentPackage> = specs
            .iter()
            .map(|(name, deps)| {
                let attrs = extra_attrs
                    .iter()
                    .find(|(n, _)| n == name)
                    .map_or("", |(_, a)| a);
                let xml =
                    format!(r#"<contentpackage name="{name}" {attrs}>{deps}</contentpackage>"#);
                let doc = Document::parse(&xml).unwrap();
                ContentPackage::from_element(
                    &doc.root,
                    Path::new("/m/filelist.xml"),
                    PackageOrigin::Local,
                )
            })
            .collect();
        let list: Vec<usize> = (0..packages.len()).collect();
        auto_order(&list, &packages).map(|o| o.iter().map(|&i| packages[i].name.clone()).collect())
    }

    fn dep(names: &str, order: &str) -> String {
        format!(r#"<Dependency identifier="d" names="{names}" order="{order}"/>"#)
    }

    #[test]
    fn e1_no_constraints_keeps_the_list() {
        assert_eq!(
            run(&[("A", ""), ("B", ""), ("C", "")], &[]).unwrap(),
            ["A", "B", "C"]
        );
    }

    #[test]
    fn e2_e3_above_and_below() {
        let above = dep("A", "Above");
        assert_eq!(
            run(&[("A", ""), ("B", ""), ("C", &above)], &[]).unwrap(),
            ["B", "C", "A"]
        );
        let below = dep("C", "Below");
        assert_eq!(
            run(&[("A", &below), ("B", ""), ("C", "")], &[]).unwrap(),
            ["B", "C", "A"]
        );
    }

    #[test]
    fn e4_already_satisfied() {
        let (a, c) = (dep("C", "Above"), dep("A", "Below"));
        assert_eq!(
            run(&[("A", &a), ("B", ""), ("C", &c)], &[]).unwrap(),
            ["A", "B", "C"]
        );
    }

    #[test]
    fn e5_chain() {
        let (b, c) = (dep("A", "Below"), dep("B", "Below"));
        assert_eq!(
            run(&[("C", &c), ("B", &b), ("A", ""), ("D", "")], &[]).unwrap(),
            ["A", "B", "C", "D"]
        );
    }

    #[test]
    fn e6_e7_ties_follow_input_order() {
        let a = format!(
            "{}{}{}",
            dep("B", "Above"),
            dep("C", "Above"),
            dep("D", "Above")
        );
        assert_eq!(
            run(&[("D", ""), ("C", ""), ("B", ""), ("A", &a)], &[]).unwrap(),
            ["A", "D", "C", "B"]
        );
        let below_b = dep("B", "Below");
        assert_eq!(
            run(
                &[
                    ("X", ""),
                    ("P", &below_b),
                    ("Y", ""),
                    ("Q", &below_b),
                    ("B", "")
                ],
                &[]
            )
            .unwrap(),
            ["X", "Y", "B", "P", "Q"]
        );
    }

    #[test]
    fn e8_above_and_below_mixed() {
        let patch = format!("{}{}", dep("Base", "Above"), dep("Lib", "Below"));
        assert_eq!(
            run(
                &[("Base", ""), ("Patch", &patch), ("Lib", ""), ("Other", "")],
                &[]
            )
            .unwrap(),
            ["Lib", "Patch", "Base", "Other"]
        );
    }

    #[test]
    fn e9_e10_missing_and_optional_dependencies() {
        let a = format!("{}{}", dep("Z", "Above"), dep("B", "Below"));
        assert_eq!(run(&[("A", &a), ("B", "")], &[]).unwrap(), ["B", "A"]);
        let addon = r#"<Dependency identifier="l" names="Lib" order="Below" isoptional="true"/>"#;
        let other =
            r#"<Dependency identifier="x" names="Absent" order="Below" isoptional="true"/>"#;
        assert_eq!(
            run(&[("Addon", addon), ("Other", other), ("Lib", "")], &[]).unwrap(),
            ["Other", "Lib", "Addon"]
        );
    }

    #[test]
    fn e11_e12_e13_cycles_keep_the_list() {
        let (a, b, c) = (dep("B", "Above"), dep("C", "Above"), dep("A", "Above"));
        let d = dep("E", "Above");
        assert_eq!(
            run(&[("A", &a), ("B", &b), ("C", &c), ("D", &d)], &[]),
            Err(OrderCycle)
        );
        let (a, b) = (dep("B", "Below"), dep("A", "Below"));
        assert_eq!(
            run(&[("X", ""), ("A", &a), ("B", &b)], &[]),
            Err(OrderCycle)
        );
        let selfdep = dep("A", "Above");
        assert_eq!(run(&[("A", &selfdep), ("B", "")], &[]), Err(OrderCycle));
    }

    #[test]
    fn e14_first_match_only() {
        let m = dep("F1,F2", "Below");
        assert_eq!(
            run(&[("M", &m), ("F2", ""), ("F1", "")], &[]).unwrap(),
            ["F2", "M", "F1"]
        );
    }

    #[test]
    fn e15_independent_groups() {
        let (e, b) = (dep("A", "Below"), dep("D", "Below"));
        assert_eq!(
            run(
                &[("A", ""), ("B", &b), ("C", ""), ("D", ""), ("E", &e)],
                &[]
            )
            .unwrap(),
            ["A", "C", "D", "B", "E"]
        );
    }

    #[test]
    fn e16_dlc_by_app_id_and_e17_none() {
        let m = r#"<Dependency identifier="dlc" steamappids="3714450" order="Above"/>"#;
        assert_eq!(
            run(
                &[("DLC", ""), ("M", m)],
                &[("DLC", r#"steamappid="3714450""#)]
            )
            .unwrap(),
            ["M", "DLC"]
        );
        let none = dep("B", "None");
        assert_eq!(run(&[("A", &none), ("B", "")], &[]).unwrap(), ["A", "B"]);
    }

    #[test]
    fn order_values_parse_like_the_original() {
        let doc = Document::parse(
            r#"<contentpackage name="P"><Dependency names="A" order="above"/><Dependency names="B" order="1"/><Dependency names="C" order="sideways"/></contentpackage>"#,
        )
        .unwrap();
        let p = ContentPackage::from_element(
            &doc.root,
            Path::new("/m/filelist.xml"),
            PackageOrigin::Local,
        );
        let orders: Vec<_> = p.dependencies.iter().map(|d| d.order).collect();
        assert_eq!(
            orders,
            [
                DependencyOrder::Above,
                DependencyOrder::Below,
                DependencyOrder::None
            ]
        );
        assert_eq!(
            p.fatal_errors.len(),
            1,
            "unknown order text is a fatal error"
        );
    }
}
