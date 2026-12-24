// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The economy log of an outpost: what changed in the last world steps.
//! Rules: `docs/specs/home-harbor/02-resources.md` §6.

use abyssal_xml::Element;

/// Changes smaller than this are not worth a line.
const NOTHING: f32 = 0.05;
/// World steps the log goes back.
const KEPT_STEPS: i32 = 3;

/// Why a resource changed. The names are those of the save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    /// One of the general reasons (`NaturalGeneration`, `CargoSent`, …); its
    /// text is `EconomyLog.<reason>.Increasing` or `.Decreasing`.
    General(String),
    /// A text of its own.
    Text(String),
}

/// A line of the log.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Why.
    pub reason: Reason,
    /// The resource.
    pub resource: String,
    /// By how much.
    pub change: f32,
    /// Another location it has to do with (its index on the map).
    pub location: Option<usize>,
    /// The resource that caused it, and how much there was of that.
    pub related: Option<(String, f32)>,
}

impl Entry {
    /// True when there is nothing to tell.
    pub fn is_nothing(&self) -> bool {
        let unexplained = matches!(&self.reason, Reason::General(r) if r == "None");
        unexplained || self.change.abs() < NOTHING
    }

    /// The key of the line's text.
    pub fn text_key(&self) -> String {
        match &self.reason {
            Reason::Text(key) => key.clone(),
            Reason::General(reason) => format!("EconomyLog.{reason}.{}", self.direction()),
        }
    }

    /// `Increasing` or `Decreasing`, the end of some keys.
    pub fn direction(&self) -> &'static str {
        if self.change > 0.0 {
            "Increasing"
        } else {
            "Decreasing"
        }
    }

    /// Both tell the same but for the numbers.
    fn is_like(&self, other: &Self) -> bool {
        self.reason == other.reason
            && self.resource.eq_ignore_ascii_case(&other.resource)
            && self.location == other.location
            && self.related.as_ref().map(|r| &r.0) == other.related.as_ref().map(|r| &r.0)
    }

    fn read(el: &Element) -> Option<Self> {
        let text = |name: &str| el.attr(name).unwrap_or("").trim().to_owned();
        let number = |name: &str| text(name).parse().unwrap_or(0.0);
        let (reason, resource) = if el.is("EconomyLogEntryGeneric") {
            let reason = text("type");
            if reason.is_empty() || reason.eq_ignore_ascii_case("none") {
                return None;
            }
            (Reason::General(reason), text("resourceidentifier"))
        } else if el.is("EconomyLogEntrySpecial") {
            (Reason::Text(text("tag")), text("resource"))
        } else {
            return None;
        };
        let related = text("relatedresource");
        Some(Self {
            reason,
            resource,
            change: number("change"),
            location: text("otherlocationindex").parse().ok(),
            related: (!related.is_empty()).then(|| (related, number("relatedresourceamount"))),
        })
    }

    fn save(&self) -> Element {
        let (name, why, what) = match &self.reason {
            Reason::General(r) => ("EconomyLogEntryGeneric", ("type", r), "resourceidentifier"),
            Reason::Text(t) => ("EconomyLogEntrySpecial", ("tag", t), "resource"),
        };
        let mut attributes = vec![
            (why.0, why.1.clone()),
            (what, self.resource.clone()),
            ("change", self.change.to_string()),
        ];
        if let Some(l) = self.location {
            attributes.push(("otherlocationindex", l.to_string()));
        }
        if let Some((resource, amount)) = &self.related {
            attributes.push(("relatedresource", resource.clone()));
            attributes.push(("relatedresourceamount", amount.to_string()));
        }
        element(name, attributes)
    }
}

/// An element with attributes.
pub(super) fn element(name: &str, attributes: Vec<(&str, String)>) -> Element {
    Element {
        name: name.to_owned(),
        attributes: attributes
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
        ..Element::default()
    }
}

/// The lines of an outpost by world step, the newest step first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Log {
    steps: Vec<(i32, Vec<Entry>)>,
}

impl Log {
    /// Adds a line to a world step. One that tells the same as another only
    /// changes its numbers, or takes it away when nothing is left of it.
    pub fn add(&mut self, step: i32, entry: Entry) {
        if entry.is_nothing() {
            return;
        }
        let at = self.steps.partition_point(|(s, _)| *s > step);
        if self.steps.get(at).is_none_or(|(s, _)| *s != step) {
            self.steps.insert(at, (step, Vec::new()));
        }
        let lines = &mut self.steps[at].1;
        match lines.iter().position(|e| e.is_like(&entry)) {
            Some(k) => {
                let old = &mut lines[k];
                old.change += entry.change;
                if let (Some(a), Some(b)) = (&mut old.related, &entry.related) {
                    a.1 += b.1;
                }
                if old.is_nothing() {
                    lines.remove(k);
                }
            }
            None => lines.push(entry),
        }
        if self.steps.len() > KEPT_STEPS as usize {
            self.steps.retain(|(s, _)| step - s < KEPT_STEPS);
        }
    }

    /// The steps with their lines, the newest first.
    pub fn steps(&self) -> &[(i32, Vec<Entry>)] {
        &self.steps
    }

    /// Reads the saved `Logs` element.
    pub fn load(el: &Element) -> Self {
        let mut out = Self::default();
        for e in &el.children {
            let step = e.attr("step").and_then(|s| s.trim().parse().ok());
            let lines = e.children.iter().filter_map(Entry::read).collect();
            out.steps.push((step.unwrap_or(0), lines));
        }
        out.steps.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
        out
    }

    /// The `Logs` element.
    pub fn save(&self) -> Element {
        let mut out = element("Logs", Vec::new());
        for (step, lines) in &self.steps {
            let mut e = element("Step", vec![("step", step.to_string())]);
            e.children = lines.iter().map(Entry::save).collect();
            out.children.push(e);
        }
        out
    }
}
