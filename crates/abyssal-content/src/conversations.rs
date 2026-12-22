// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Conversations between crew members and outpost people, from
//! `NPCConversations` content files (one collection per language).
//! Rules: docs/specs/ai-human.md §17.2.

use abyssal_xml::{Element, values};

/// The language used when the selected one has no conversations.
pub const FALLBACK_LANGUAGE: &str = "English";

/// One line with its possible answers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Talk {
    /// `line`: the text. An empty one ends the conversation.
    pub line: String,
    /// `speaker`: index of the speaker within the conversation.
    pub speaker: i32,
    /// `allowedjobs` (empty = any).
    pub jobs: Vec<String>,
    /// `flags`: what must be true of the speaker and its surroundings.
    pub flags: Vec<String>,
    /// `speakertags`: personalities that say this (empty = the ordinary
    /// ones).
    pub tags: Vec<String>,
    /// `minintensity`, `maxintensity` of the event manager.
    pub intensity: [Option<f32>; 2],
    /// `requiremetadatatrue`, `requiremetadatafalse`: campaign facts.
    pub facts: [Vec<String>; 2],
    /// `requirenextline`: only when somebody can answer.
    pub needs_answer: bool,
    /// The answers.
    pub answers: Vec<Talk>,
}

impl Talk {
    fn parse(el: &Element) -> Self {
        let list = |name: &str| -> Vec<String> {
            values::string_list(el.attr(name).unwrap_or(""))
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        };
        let number = |name: &str| el.attr(name).and_then(|v| values::parse_f32(v).ok());
        Self {
            line: el.attr("line").unwrap_or("").to_owned(),
            speaker: el
                .attr("speaker")
                .and_then(|v| values::parse_i32(v).ok())
                .unwrap_or(0),
            jobs: list("allowedjobs"),
            flags: list("flags"),
            tags: list("speakertags"),
            intensity: [number("minintensity"), number("maxintensity")],
            facts: [list("requiremetadatatrue"), list("requiremetadatafalse")],
            needs_answer: el
                .attr("requirenextline")
                .is_some_and(|v| values::parse_bool(v).unwrap_or(false)),
            answers: el.children.iter().map(Self::parse).collect(),
        }
    }
}

/// Every collection of the enabled packages.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Conversations {
    collections: Vec<(String, String, Vec<Talk>)>,
}

impl Conversations {
    /// Adds a file (packages in load order); a collection with the same
    /// identifier and language replaces the earlier one.
    pub fn add_file(&mut self, root: &Element) {
        if root.is("override") {
            for c in &root.children {
                self.add_file(c);
            }
            return;
        }
        let name = |a: &str, or: &str| el_attr(root, a).unwrap_or(or).to_lowercase();
        let (id, language) = (name("identifier", ""), name("language", FALLBACK_LANGUAGE));
        let talks: Vec<Talk> = root
            .children_named("conversation")
            .map(Talk::parse)
            .collect();
        match self
            .collections
            .iter_mut()
            .find(|(i, l, _)| *i == id && *l == language)
        {
            Some(c) => c.2 = talks,
            None => self.collections.push((id, language, talks)),
        }
    }

    /// The conversations of a language, else those in English.
    pub fn of(&self, language: &str) -> Vec<Talk> {
        let pick = |wanted: &str| -> Vec<Talk> {
            self.collections
                .iter()
                .filter(|(_, l, _)| l.eq_ignore_ascii_case(wanted))
                .flat_map(|(_, _, t)| t.iter().cloned())
                .collect()
        };
        let own = pick(language);
        if own.is_empty() {
            pick(FALLBACK_LANGUAGE)
        } else {
            own
        }
    }
}

fn el_attr<'a>(el: &'a Element, name: &str) -> Option<&'a str> {
    el.attr(name).map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn files_languages_and_answers() {
        let mut c = Conversations::default();
        for xml in [
            r#"<Conversations identifier="a" Language="English">
                 <PersonalityTrait name="x"/>
                 <Conversation line="Hi." speaker="0" flags="Inside, Casual" allowedjobs="Captain" minintensity="0.5">
                   <Conversation line="Hello." speaker="1" speakertags="rude"/><Conversation line=""/>
                 </Conversation></Conversations>"#,
            r#"<Conversations identifier="a" Language="German"><Conversation line="Na?"/></Conversations>"#,
            r#"<Conversations identifier="b" Language="German"><Conversation line="Moin." requirenextline="true"/></Conversations>"#,
        ] {
            c.add_file(&Document::parse(xml).expect("xml").root);
        }
        let english = c.of("Klingon");
        assert_eq!(english.len(), 1, "falls back to English");
        assert_eq!(english[0].flags, ["inside", "casual"]);
        assert_eq!(english[0].jobs, ["captain"]);
        assert_eq!(english[0].intensity, [Some(0.5), None]);
        assert_eq!(english[0].answers.len(), 2);
        assert_eq!(english[0].answers[0].tags, ["rude"]);
        let german: Vec<String> = c.of("german").into_iter().map(|t| t.line).collect();
        assert_eq!(german, ["Na?", "Moin."]);
        c.add_file(
            &Document::parse(
                r#"<Override><Conversations identifier="A" language="German"/></Override>"#,
            )
            .expect("xml")
            .root,
        );
        assert_eq!(c.of("German").len(), 1, "a mod replaces a collection");
    }
}
