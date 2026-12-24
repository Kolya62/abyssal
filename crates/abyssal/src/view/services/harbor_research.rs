// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The technologies the management window shows.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §3.

use abyssal_content::home_harbor::research::{Prerequisite, ResearchFacts, Technology, is_secret};
use abyssal_content::status_effects::conditional::LogicOp;
use abyssal_ui::Color;
use abyssal_ui::screens::harbor::{Band, Card, Stage, Tree};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_world::home_harbor::progress::Facts;
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::session::GameSession;

use super::Shared;
use super::harbor::technology_name;

/// Points go to a technology from now on, or to none.
pub(super) fn choose(view: &mut RoundView<'_>, id: Option<&str>) {
    let Some(content) = view.campaign.content.clone() else {
        return;
    };
    let data = &content.map.home_harbor;
    let Some(session) = view.session.as_deref_mut() else {
        return;
    };
    let Some(campaign) = session.archive.session.campaign.as_mut() else {
        return;
    };
    let Some(progress) = &mut session.home_harbor else {
        return;
    };
    match id {
        None => progress.cancel(),
        Some(id) => {
            let facts = Facts {
                map: &session.map,
                metadata: &campaign.metadata,
            };
            let t = data.technology(id);
            let open = t.filter(|t| {
                !progress.has_finished(data, id)
                    && facts.tier_unlocked(&t.tier)
                    && (t.metadata.is_empty() || facts.metadata(&t.metadata))
                    && { t.prerequisites.iter() }
                        .all(|p| p.holds(|x| progress.has_finished(data, x)))
            });
            match open {
                Some(t) => progress.select(data, campaign, t),
                None => tracing::error!("the technology \"{id}\" cannot be researched"),
            }
        }
    }
}

fn shown(t: &dyn MenuTexts, key: &str) -> String {
    t.game_opt(key).unwrap_or_else(|| key.to_owned())
}

fn rgba([r, g, b, a]: [u8; 4]) -> Color {
    Color::rgba(r, g, b, a)
}

/// What a technology builds on, in words.
fn builds_on(t: &dyn MenuTexts, p: &Prerequisite) -> String {
    let name = |id: &String| shown(t, &format!("technologyname.{id}"));
    let word = match p.op {
        LogicOp::And => "And",
        LogicOp::Or => "Or",
    };
    let format = t.game(&format!("technologyprefab.prerequirement.{word}"));
    let mut all = p.technologies.iter().map(name);
    let first = all.next().unwrap_or_default();
    all.fold(first, |a, b| {
        format.replace("[value1]", &a).replace("[value2]", &b)
    })
}

/// What a technology brings, line by line.
fn brings(t: &dyn MenuTexts, a: &Technology) -> Vec<String> {
    let line = |el: &abyssal_xml::Element| {
        let mut out = shown(t, el.attr("tag").unwrap_or(""));
        for r in el.children_named("replace") {
            let values = r.attr("value").unwrap_or("").split(',').map(str::trim);
            let words: Vec<String> = values.map(|v| shown(t, v)).collect();
            let words = words.join(", ");
            let words = match r.attr("color") {
                Some(c) => format!("‖color:{c}‖{words}‖color:end‖"),
                None => words,
            };
            out = out.replace(r.attr("tag").unwrap_or("\0"), &words);
        }
        t.game("listformat").replace("[item]", &out)
    };
    a.unlock_texts.iter().map(line).collect()
}

/// The tree with how far everything is.
pub(super) fn tree(session: &GameSession, content: &RoundContent, sh: &mut Shared) -> Tree {
    let data = &content.map.home_harbor;
    let mut out = Tree::default();
    let (Some(tree), Some(progress), Some(campaign)) = (
        data.trees.first(),
        session.home_harbor.as_ref(),
        session.archive.session.campaign.as_ref(),
    ) else {
        return out;
    };
    let facts = Facts {
        map: &session.map,
        metadata: &campaign.metadata,
    };
    for c in &tree.categories {
        let picture = c.portrait.as_ref();
        let picture = picture.and_then(|el| sh.icon(&format!("technologies {}", c.identifier), el));
        out.columns.push(Band {
            name: {
                sh.texts
                    .game_opt(&format!("technologycategory.{}", c.identifier))
            }
            .unwrap_or_else(|| c.identifier.clone()),
            color: rgba(c.color),
            picture,
            needs: String::new(),
            rows: 0,
        });
    }
    let t = &sh.texts;
    let active = progress.active();
    let is = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    for tier in &tree.tiers {
        let open = facts.tier_unlocked(&tier.identifier);
        let color = if open { "gui.green" } else { "gui.red" };
        let what = format!("‖color:{color}‖{}‖color:end‖", shown(t, &tier.unlock_text));
        let mut needs = t
            .game("technologytier.requirement")
            .replace("[requirement]", &what);
        let waits = active.and_then(|a| data.technology(a));
        if !open && waits.is_some_and(|a| is(&a.tier, &tier.identifier)) {
            let lost = t.game("technologytier.activeresearchtierlocked");
            needs += &format!("\n‖color:gui.red‖{lost}‖color:end‖");
        }
        out.tiers.push(Band {
            name: { t.game_opt(&format!("TechnologyTier.{}", tier.identifier)) }
                .unwrap_or_else(|| tier.identifier.clone()),
            color: rgba(tier.color),
            picture: None,
            needs,
            rows: tier.rows.len(),
        });
    }
    for a in data.technologies.iter().filter(|a| tree.shows(a)) {
        let column = { tree.categories.iter() }.position(|c| is(&c.identifier, &a.category));
        let at = tree.tiers.iter().enumerate().find_map(|(k, tier)| {
            let named = |row: &Vec<String>| row.iter().any(|x| is(x, &a.identifier));
            Some((k, tier.rows.iter().position(named)?))
        });
        let (Some(column), Some(at)) = (column, at) else {
            continue;
        };
        let secret = is_secret(data, a, &facts);
        let hidden = t
            .game_opt("technology.hidden")
            .unwrap_or_else(|| "???".to_owned());
        let tier = &tree.tiers[at.0];
        let tier_open = facts.tier_unlocked(&tier.identifier);
        let told = a.metadata.is_empty() || facts.metadata(&a.metadata);
        let holds = |p: &Prerequisite| p.holds(|x| progress.has_finished(data, x));
        let mut needs = Vec::new();
        if !a.from_start {
            if !a.metadata.is_empty() && (!secret || a.hidden_until_metadata && !told) {
                needs.push((shown(t, &a.metadata_texts[0]), told));
            }
            if secret {
                needs.push((hidden.clone(), false));
            } else {
                needs.push((shown(t, &tier.unlock_text), tier_open));
                needs.extend(a.prerequisites.iter().map(|p| (builds_on(t, p), holds(p))));
            }
        }
        let stage = if progress.has_finished(data, &a.identifier) {
            Stage::Finished
        } else if tier_open && told && a.prerequisites.iter().all(holds) {
            Stage::Open
        } else {
            Stage::Blocked
        };
        let meaning = t.game_opt(&format!("TechnologyDescription.{}", a.identifier));
        out.cards.push(Card {
            id: a.identifier.clone(),
            column,
            at,
            name: if secret {
                hidden.clone()
            } else {
                technology_name(t, a)
            },
            text: if secret {
                hidden.clone()
            } else {
                meaning.unwrap_or_else(|| a.description.clone())
            },
            brings: if secret { vec![hidden] } else { brings(t, a) },
            stage,
            active: active.is_some_and(|x| is(x, &a.identifier)),
            points: (progress.points(&a.identifier), a.cost),
            needs,
            after: { a.prerequisites.iter().flat_map(|p| &p.technologies) }
                .cloned()
                .collect(),
        });
    }
    out.groups.clone_from(&tree.groups);
    let tuned = tree.lines.iter();
    out.lines = tuned
        .map(|l| (l.line.clone(), l.offset, l.prefer_right))
        .collect();
    out
}
