// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's mods on the screens around the rounds: the question, the download, and the change
//! to the content of the session.
//!
//! Rules: `docs/specs/net-mods.md` §4 to §6.

use abyssal_ui::screens::net_mods::{ModAnswer, ModProgress, ModQuestion};

use super::super::mods::{Failure, ModNews, ModView, replace_content};
use super::*;

/// The most mods named in a box.
const MOST_NAMES: usize = 12;

/// What is shown of the server's mods.
#[derive(Default)]
pub(super) enum ModFace {
    #[default]
    Nothing,
    Question(ModQuestion),
    Progress(ModProgress),
    Code(MessageBox),
}

impl ModFace {
    pub(super) fn close(self, ui: &mut Ui) {
        match self {
            Self::Nothing => {}
            Self::Question(q) => q.close(ui),
            Self::Progress(p) => p.close(ui),
            Self::Code(b) => b.close(ui),
        }
    }
}

impl Desk {
    /// Sees to it that the server's mods are enabled before the lobby is shown.
    pub(super) fn follow_mods(
        &mut self,
        screens: &mut Screens,
        stage: &mut Stage,
        new_content: NewContent<'_>,
    ) -> anyhow::Result<()> {
        let Some(link) = { self.link.as_mut() }.filter(|l| l.session.waits_for_mods()) else {
            return Ok(());
        };
        let news = self.mods.update(link, &screens.content);
        match news {
            None => {}
            Some(ModNews::Same) => {
                link.scripts = crate::view::scripts::any(&screens.content, &screens.settings);
                link.session.mods_settled(self.subs.clone());
            }
            Some(ModNews::Ready(content, subs)) => {
                let round = replace_content(screens, *content, new_content);
                self.texts = Arc::new(screens.content.texts.store(&self.language));
                self.content = Arc::new(lobby_content(&screens.content, &self.texts));
                self.model.set_subs(&screens.content.new_game.subs);
                self.subs = subs;
                let words = self.lookup();
                if let Some(link) = &mut self.link {
                    link.mods_settled(round, self.subs.clone(), words);
                    link.scripts = crate::view::scripts::any(&screens.content, &screens.settings);
                }
                *stage = Stage::new(self, screens)?;
            }
            Some(ModNews::Failed(why)) => {
                let t = self.texts();
                let why = match why {
                    Failure::OtherGame => t.own("net-mods-other-game", &[]),
                    Failure::Mod(name, e) => {
                        let reason = t.own(e.text_key(), &[]);
                        t.own("net-mods-failed", &[("mod", &name), ("reason", &reason)])
                    }
                    Failure::Content(e) => t.own("net-mods-content-failed", &[("reason", &e)]),
                };
                if let Some(mut link) = self.link.take() {
                    link.voice_off(screens.sound.as_mut());
                    link.leave();
                }
                stage.lost(self, false, &why);
            }
        }
        stage.show_mods(self);
        Ok(())
    }
}

impl Stage {
    /// Shows how far it is with the server's mods.
    fn show_mods(&mut self, desk: &Desk) {
        match (desk.mods.view(), &self.mods) {
            (ModView::Nothing, ModFace::Nothing)
            | (ModView::Question(_), ModFace::Question(_))
            | (ModView::Code(_), ModFace::Code(_)) => return,
            (ModView::Progress(_, states), ModFace::Progress(p)) => {
                p.show(&mut self.ui, states);
                return;
            }
            (ModView::Nothing, _) => {
                std::mem::take(&mut self.mods).close(&mut self.ui);
                return;
            }
            _ => self.clear(),
        }
        let (t, ui) = (desk.texts(), &mut self.ui);
        self.mods = match desk.mods.view() {
            ModView::Nothing => ModFace::Nothing,
            ModView::Question(data) => ModFace::Question(ModQuestion::build(ui, &t, data)),
            ModView::Progress(names, _) => {
                ModFace::Progress(ModProgress::build(ui, &t, &desk.server_name, &names))
            }
            ModView::Code(mods) => {
                let mut names = mods.iter().take(MOST_NAMES).cloned().collect::<Vec<_>>();
                if mods.len() > MOST_NAMES {
                    names.push("…".to_owned());
                }
                let body = t.own("net-mods-code-found", &[("mods", &names.join(", "))]);
                let buttons = [t.game("Ok"), t.game("Disconnect")];
                ModFace::Code(MessageBox::build(ui, "", &body, &buttons, None))
            }
        };
    }

    /// What the player does with the server's mods. Returns true to leave.
    pub(super) fn act_mods(
        &mut self,
        desk: &mut Desk,
        screens: &Screens,
        events: &[UiEvent],
    ) -> bool {
        let agrees = match &self.mods {
            ModFace::Nothing => return false,
            ModFace::Progress(p) => return p.wants_to_leave(events),
            ModFace::Question(q) => match q.update(events) {
                None => return false,
                Some(ModAnswer::Leave) => return true,
                Some(ModAnswer::OpenLink(url)) => {
                    if let Err(e) = open::that_detached(&url) {
                        tracing::error!("{url}: {e}");
                    }
                    return false;
                }
                Some(ModAnswer::Download) => true,
            },
            ModFace::Code(b) => match b.clicked(events) {
                None => return false,
                Some(answer) => answer == 0,
            },
        };
        if agrees {
            desk.mods.go_on(&screens.content);
        }
        !agrees
    }
}
