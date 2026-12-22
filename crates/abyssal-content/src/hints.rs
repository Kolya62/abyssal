// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The list of in-game hints (`hintmanager.xml` in the game folder).
//! Rules: `docs/specs/hints.md` §1.

use abyssal_xml::Element;

use crate::prefabs::attrs::{f32_or, str_or};

/// One hint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HintDef {
    /// Element names from the root joined with dots, lower case.
    pub id: String,
    /// Tags of the items it is about, lower case.
    pub tags: Vec<String>,
    /// Order given along with it, with the order's option.
    pub order: Option<(String, String)>,
}

/// The hint file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HintFile {
    /// Hints in file order.
    pub hints: Vec<HintDef>,
    /// Seconds of a round before the first reminder.
    pub before_reminders: f32,
    /// Seconds between reminders.
    pub reminder_cooldown: f32,
}

impl HintFile {
    /// Reads the file's root element.
    pub fn parse(root: &Element) -> Self {
        let mut out = Self::default();
        for el in &root.children {
            out.read(el, String::new());
        }
        out
    }

    fn read(&mut self, el: &Element, prefix: String) {
        let id = prefix + &el.name.to_lowercase();
        if el.children.is_empty() {
            let order = str_or(el, "order").trim().to_owned();
            self.hints.push(HintDef {
                tags: str_or(el, "tags")
                    .split(',')
                    .map(|t| t.trim().to_lowercase())
                    .filter(|t| !t.is_empty())
                    .collect(),
                order: (!order.is_empty())
                    .then(|| (order, str_or(el, "orderoption").trim().to_owned())),
                id,
            });
            return;
        }
        if el.is("reminder") {
            self.before_reminders = f32_or(el, "timebeforereminders", 0.0);
            self.reminder_cooldown = f32_or(el, "remindercooldown", 0.0);
        }
        for c in &el.children {
            self.read(c, format!("{id}."));
        }
    }

    /// A hint by its identifier.
    pub fn get(&self, id: &str) -> Option<&HintDef> {
        self.hints.iter().find(|h| h.id.eq_ignore_ascii_case(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_nest_and_leaves_are_hints() {
        let doc = abyssal_xml::Document::parse(
            r#"<h><Plain/><a><b tags="Lamp, torch"/><c><d order="fix" orderoption="all"/></c></a>
            <x.y/><reminder timebeforereminders="30" remindercooldown="12"><one/></reminder></h>"#,
        )
        .unwrap();
        let f = HintFile::parse(&doc.root);
        let ids: Vec<&str> = f.hints.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(ids, ["plain", "a.b", "a.c.d", "x.y", "reminder.one"]);
        assert_eq!(f.get("A.B").unwrap().tags, ["lamp", "torch"]);
        let order = f.get("a.c.d").unwrap().order.clone();
        assert_eq!(order, Some(("fix".to_owned(), "all".to_owned())));
        assert_eq!((f.before_reminders, f.reminder_cooldown), (30.0, 12.0));
    }
}
