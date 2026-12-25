// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The votes of a multiplayer crew on the game screen: the question with
//! its texts, the player's answer, and the result as a line of the chat.
//!
//! Rules: `docs/specs/net-campaign.md` §12.

use abyssal_config::Settings;
use abyssal_net::campaign::votes::{Ballot, SubChange, VoteSubject, VoteTopic};
use abyssal_net::client_session::{OngoingVote, VoteResult};
use abyssal_sim::EntityId;
use abyssal_sim::sim::crew::chat::ChatKind;
use abyssal_ui::hud::vote::{VotePrompt, VoteView};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::new_game::{SubEntry, group_thousands, sub_display_name};
use abyssal_ui::{InputEvent, UiDrawList, UiResources, UiSound};
use abyssal_world::round::RoundView;
use abyssal_world::services::shipyard;

use super::store::Texts;
use crate::play::online::link::Link;

/// The colour of the submarine in the question: the style's orange.
const ORANGE: &str = "gui.orange";

/// The votes on the screen.
pub struct VotesHud {
    prompt: VotePrompt,
    texts: Texts,
    subs: Vec<SubEntry>,
    clock: f64,
}

/// A player in a vote's texts.
struct Voter {
    name: String,
    /// The colour of their job.
    color: [u8; 4],
}

impl VotesHud {
    /// Without a vote.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref())
            .original
            .to_owned();
        let g = &settings.graphics;
        let res = UiResources {
            styles: std::sync::Arc::clone(&content.styles),
            fonts: std::sync::Arc::clone(&content.fonts),
            install_root: std::sync::Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        Ok(Self {
            prompt: VotePrompt::new(res, size)?,
            texts: Texts(content.texts.store(&language)),
            subs: content.new_game.subs.clone(),
            clock: 0.0,
        })
    }

    /// A window event; true if it belongs to the vote alone.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        self.prompt.event(ev)
    }

    /// The pointer is over the question.
    pub fn mouse_on(&self) -> bool {
        self.prompt.mouse_on()
    }

    /// One frame: asks the player, sends the answer, tells the results.
    pub fn frame(&mut self, link: &mut Link, view: &mut RoundView<'_>, dt: f32) -> Vec<UiSound> {
        for result in std::mem::take(&mut link.vote_results) {
            if let Some(line) = self.result(link, view, &result) {
                view.sim.net_say(None, "", &line, ChatKind::Server);
            }
        }
        self.clock = link.now();
        let vote = link.session.crew_vote().cloned();
        let shown = vote.map(|v| self.view(link, view, &v));
        if let Some(yes) = self.prompt.frame(dt, shown.as_ref(), &self.texts) {
            link.session
                .answer_vote(if yes { Ballot::Yes } else { Ballot::No });
        }
        self.prompt.take_sounds()
    }

    /// Draws the question.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.prompt.draw(list);
    }

    fn view(&self, link: &Link, view: &RoundView<'_>, vote: &OngoingVote) -> VoteView {
        let [yes, no, voters] = vote.counts;
        let passed = self.clock - vote.since;
        VoteView {
            question: self.question(view, vote, &voter(link, view, vote.starter)),
            answered: yes.saturating_add(no),
            voters,
            time: (passed / f64::from(vote.seconds.max(1))) as f32,
            mine: match vote.mine {
                Ballot::None => None,
                Ballot::Yes => Some(true),
                Ballot::No => Some(false),
            },
        }
    }

    /// The submarine's name and price.
    fn sub(&self, view: &RoundView<'_>, sub: &SubChange) -> (String, i32) {
        let known = self.subs.iter().find(|s| s.info.name == sub.name);
        let content = view.campaign.content.as_deref();
        known.map_or_else(
            || (sub.name.clone(), 0),
            |s| {
                let price = content.map_or(s.info.price, |c| shipyard::price(view, c, &s.info));
                let name = sub_display_name(&self.texts, &s.info);
                (name, price)
            },
        )
    }

    fn question(&self, view: &RoundView<'_>, vote: &OngoingVote, starter: &Voter) -> String {
        let t = &self.texts;
        let [r, g, b, _] = starter.color;
        let who = format!("‖color:{r},{g},{b}‖{}‖color:end‖", starter.name);
        match &vote.about {
            VoteSubject::Money { amount, .. } => t
                .game("crewwallet.requestbanktoselfvote")
                .replace("[requester]", &who)
                .replace("[amount]", &group_thousands(i64::from(*amount))),
            VoteSubject::Sub(sub) => {
                let key = match (vote.topic, sub.move_items) {
                    (VoteTopic::BuyAndSwitch, true) => "submarinepurchaseandswitchwithitemsvote",
                    (VoteTopic::BuyAndSwitch, false) => "submarinepurchaseandswitchvote",
                    (VoteTopic::Switch, true) => "submarineswitchwithitemsnofeevote",
                    (VoteTopic::Switch, false) => "submarineswitchnofeevote",
                    _ => "submarinepurchasevote",
                };
                let (name, price) = self.sub(view, sub);
                t.game(key)
                    .replace("[playername]", &who)
                    .replace(
                        "[submarinename]",
                        &format!("‖color:{ORANGE}‖{name}‖color:end‖"),
                    )
                    .replace("[amount]", &price.to_string())
                    .replace("[currencyname]", &t.game("credit").to_lowercase())
            }
        }
    }

    /// What the chat says at the end.
    fn result(&self, link: &Link, view: &RoundView<'_>, result: &VoteResult) -> Option<String> {
        let t = &self.texts;
        let VoteResult { vote, passed } = result;
        let end = if *passed { "passed" } else { "failed" };
        let [yes, no, _] = vote.counts;
        let line = match &vote.about {
            VoteSubject::Money { to, amount, .. } => t
                .game(&format!("crewwallet.banktoplayer.vote{end}"))
                .replace("[playername]", &voter(link, view, *to).name)
                .replace("[amount]", &group_thousands(i64::from(*amount))),
            VoteSubject::Sub(sub) => {
                let key = match vote.topic {
                    VoteTopic::BuyAndSwitch => "submarinepurchaseandswitchvote",
                    VoteTopic::Buy => "submarinepurchasevote",
                    VoteTopic::Switch => "submarineswitchnofeevote",
                    VoteTopic::Money => return None,
                };
                let (name, price) = self.sub(view, sub);
                t.game(&format!("{key}{end}"))
                    .replace("[submarinename]", &name)
                    .replace("[amount]", &group_thousands(i64::from(price)))
                    .replace("[currencyname]", &t.game("credit").to_lowercase())
            }
        };
        Some(
            line.replace("[yesvotecount]", &yes.to_string())
                .replace("[novotecount]", &no.to_string()),
        )
    }
}

/// A player by their session number.
fn voter(link: &Link, view: &RoundView<'_>, id: u8) -> Voter {
    let client = { link.session.lobby().clients.iter() }.find(|c| c.session_id == id);
    let color = client
        .and_then(|c| view.sim.character_info(EntityId(c.character_id)))
        .and_then(|i| i.job.as_ref())
        .map_or([255; 4], |j| j.prefab.ui_color);
    Voter {
        name: client.map(|c| c.name.clone()).unwrap_or_default(),
        color,
    }
}
