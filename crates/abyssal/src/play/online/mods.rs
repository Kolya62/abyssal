// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Playing with the server's mods: comparing them, the question, the download, and the content that
//! is built for the session and for the player's own selection afterwards.
//!
//! Rules: `docs/specs/net-mods.md`.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread::JoinHandle;
use std::time::Instant;

use abyssal_content::{EnabledSet, ModCode, has_code};
use abyssal_net::mods::ModError;
use abyssal_net::mods::compare::{Comparison, Missing, Remark};
use abyssal_net::mods::fetch::{Fetch, Row};
use abyssal_net::mods::shelf::Shelf;
use abyssal_net::sub_list::SubList;
use abyssal_ui::screens::loading::LoadingScreen;
use abyssal_ui::screens::net_mods::{MissingMod, ModQuestionData, ModRemark, ModState};
use abyssal_world::round::RoundContent;

use super::link::Link;
use super::{NewContent, data_folder, sub_list};
use crate::play::flow::{Screens, round_content};
use crate::play::{Content, ModsState, load_content, load_content_of};

/// The content of a session, and this machine's submarines with it.
type Loaded = anyhow::Result<(Content, SubList)>;

/// How far it is.
#[derive(Default)]
enum Step {
    /// Nothing has been looked at.
    #[default]
    Idle,
    Comparing(JoinHandle<Comparison>),
    /// The player is asked whether to download them.
    Asking(Box<Comparison>, ModQuestionData),
    Fetching(Box<(Comparison, Fetch)>, Vec<ModState>),
    /// The player is told that there is code in these.
    Warning(Box<Comparison>, EnabledSet, Vec<String>),
    Loading(JoinHandle<Loaded>, Instant),
    /// Everything is as the server has it already.
    Same,
    Failed(Failure),
}

/// What the player sees of it.
pub enum ModView<'a> {
    /// Nothing.
    Nothing,
    /// The question.
    Question(&'a ModQuestionData),
    /// The download: the mods' names, and how far they are.
    Progress(Vec<String>, &'a [ModState]),
    /// These mods have code in them.
    Code(&'a [String]),
}

/// How it has ended.
pub enum ModNews {
    /// This is the content now.
    Ready(Box<Content>, SubList),
    /// Nothing had to be changed.
    Same,
    /// The player cannot play here.
    Failed(Failure),
}

/// Why the player cannot play here.
pub enum Failure {
    /// The game's own files are others.
    OtherGame,
    /// A mod could not be downloaded.
    Mod(String, ModError),
    /// The content could not be built.
    Content(String),
}

impl Step {
    fn no_content(e: &dyn std::fmt::Display) -> Self {
        tracing::error!("the content for this server: {e}");
        Self::Failed(Failure::Content(e.to_string()))
    }
}

/// The player's way to the server's mods.
pub struct ServerMods {
    step: Step,
    shelf: Shelf,
}

impl Default for ServerMods {
    fn default() -> Self {
        Self::new(Shelf::new(data_folder("downloads/mods")))
    }
}

impl ServerMods {
    /// Downloads go to `shelf`.
    #[must_use]
    pub fn new(shelf: Shelf) -> Self {
        Self {
            step: Step::Idle,
            shelf,
        }
    }

    /// Whether the content is being built.
    #[must_use]
    pub fn loading(&self) -> bool {
        matches!(self.step, Step::Loading(..))
    }

    /// What to show.
    #[must_use]
    pub fn view(&self) -> ModView<'_> {
        match &self.step {
            Step::Asking(_, question) => ModView::Question(question),
            Step::Fetching(both, states) => {
                let names = both.1.rows(None).into_iter().map(|(name, _)| name);
                ModView::Progress(names.collect(), states)
            }
            Step::Warning(_, _, mods) => ModView::Code(mods),
            _ => ModView::Nothing,
        }
    }

    /// Forgets everything: the connection is gone.
    pub fn stop(&mut self) {
        self.step = Step::Idle;
    }

    /// Goes on; `link` waits for the mods, `content` is what is enabled now.
    pub fn update(&mut self, link: &mut Link, content: &Content) -> Option<ModNews> {
        self.step = match std::mem::take(&mut self.step) {
            Step::Idle => compare(link, content, self.shelf.clone()),
            Step::Comparing(job) if job.is_finished() => match job.join() {
                Ok(comparison) => ask(link, comparison, content),
                Err(_) => Step::no_content(&"comparing the mods has crashed"),
            },
            Step::Fetching(both, _) => fetch(link, both, content),
            Step::Loading(job, since) if job.is_finished() => {
                let done = job.join();
                match done.unwrap_or_else(|_| Err(anyhow::anyhow!("it has crashed"))) {
                    Ok((content, subs)) => {
                        let s = since.elapsed().as_secs_f32();
                        tracing::info!("the content for this server took {s:.1} s");
                        return Some(ModNews::Ready(Box::new(content), subs));
                    }
                    Err(e) => Step::no_content(&format!("{e:#}")),
                }
            }
            Step::Same => return Some(ModNews::Same),
            Step::Failed(why) => return Some(ModNews::Failed(why)),
            other => other,
        };
        None
    }

    /// The player agrees: to the download, or to playing although there is code.
    pub fn go_on(&mut self, content: &Content) {
        self.step = match std::mem::take(&mut self.step) {
            Step::Asking(comparison, _) => {
                let root = content.install_root.clone();
                let fetch = Fetch::new(&comparison, self.shelf.clone(), root);
                Step::Fetching(Box::new((*comparison, fetch)), Vec::new())
            }
            Step::Warning(comparison, set, _) => load(*comparison, set, content),
            other => other,
        };
    }
}

fn compare(link: &Link, content: &Content, shelf: Shelf) -> Step {
    let told = link.session.server_packages();
    let packages = content.mods.packages.clone();
    let quick = Comparison::known(told, packages, &content.hashes);
    let own = &content.mods.enabled;
    if quick
        .enabled(own)
        .is_some_and(|set| !quick.changes(own, &set))
    {
        return Step::Same;
    }
    let (told, known) = (told.to_vec(), content.hashes.clone());
    let (packages, root) = (quick.packages, content.install_root.clone());
    let job = move || {
        shelf.tidy(&[]);
        Comparison::new(&told, packages, &known, &shelf, &root)
    };
    match std::thread::Builder::new().name("mods".into()).spawn(job) {
        Ok(job) => Step::Comparing(job),
        Err(e) => Step::no_content(&e),
    }
}

fn ask(link: &Link, comparison: Comparison, content: &Content) -> Step {
    if comparison.other_game() {
        return Step::Failed(Failure::OtherGame);
    }
    let missing = comparison.missing();
    if missing.is_empty() {
        return enable(comparison, Vec::new(), content);
    }
    let question = ModQuestionData {
        server_sends: link.session.server_sends_mods(),
        mods: missing.iter().map(view).collect(),
    };
    Step::Asking(Box::new(comparison), question)
}

fn fetch(link: &mut Link, mut both: Box<(Comparison, Fetch)>, content: &Content) -> Step {
    let (comparison, fetch) = &mut *both;
    let now = link.now();
    for news in std::mem::take(&mut link.mod_files) {
        fetch.take(news, now);
    }
    match fetch.update(&mut link.session, comparison, now) {
        None => {
            let download = link.session.download().map(|(_, have, all)| (have, all));
            let rows = fetch.rows(download).into_iter();
            let states = rows.map(|(_, r)| state(r)).collect();
            Step::Fetching(both, states)
        }
        Some(Ok(())) => {
            let (comparison, fetch) = *both;
            enable(comparison, fetch.code, content)
        }
        Some(Err((name, e))) => {
            tracing::error!("the mod {name:?}: {e}");
            Step::Failed(Failure::Mod(name, e))
        }
    }
}

/// Everything is here: builds the content, unless there is something to say first.
fn enable(comparison: Comparison, mut code: Vec<String>, content: &Content) -> Step {
    let own = &content.mods.enabled;
    let Some(set) = comparison.enabled(own) else {
        return Step::no_content(&"the server has no core package");
    };
    if !comparison.changes(own, &set) {
        return Step::Same;
    }
    for i in set.in_priority_order() {
        let p = &comparison.packages[i];
        let new = i != own.core && !own.regular.contains(&i);
        if new && has_code(p) && !code.contains(&p.name) {
            code.push(p.name.clone());
        }
    }
    if code.is_empty() {
        load(comparison, set, content)
    } else {
        Step::Warning(Box::new(comparison), set, code)
    }
}

fn load(comparison: Comparison, set: EnabledSet, content: &Content) -> Step {
    for i in set.in_priority_order() {
        let p = &comparison.packages[i];
        tracing::info!("enabling \"{}\" ({})", p.name, p.dir.display());
    }
    let old = &content.mods;
    let packages = comparison.packages;
    let mods = ModsState {
        fatal: (0..packages.len())
            .map(|i| old.fatal.get(i).cloned().unwrap_or_default())
            .collect(),
        code: { packages.iter().enumerate() }
            .map(|(i, p)| old.code.get(i).copied().unwrap_or_else(|| ModCode::of(p)))
            .collect(),
        packages,
        enabled: set,
    };
    let install = content.install.clone();
    let job = move || {
        let mut content = load_content_of(&install, mods, None)?;
        content.for_session = true;
        let subs = sub_list(&content);
        Ok((content, subs))
    };
    match std::thread::Builder::new().name("loader".into()).spawn(job) {
        Ok(job) => Step::Loading(job, Instant::now()),
        Err(e) => Step::no_content(&e),
    }
}

fn view(m: &Missing) -> MissingMod {
    let workshop = |id| format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}");
    let store = |id| format!("https://store.steampowered.com/app/{id}");
    MissingMod {
        name: m.package.name.clone(),
        version: m.package.version.clone(),
        own_version: m.own_version.clone(),
        can_be_downloaded: m.package.can_be_downloaded,
        remark: match m.remark {
            Remark::Dlc => ModRemark::Dlc,
            Remark::NotOnWorkshop => ModRemark::NotOnWorkshop,
            Remark::OnWorkshop => ModRemark::OnWorkshop,
            Remark::UpdateAvailable => ModRemark::UpdateAvailable,
            Remark::HashMismatch => ModRemark::HashMismatch,
            Remark::ServerOutdated => ModRemark::ServerOutdated,
            Remark::Other => ModRemark::Other,
        },
        // Made of numbers only, whatever the server says.
        link: m.dlc().map(store).or(m.workshop_id().map(workshop)),
    }
}

fn state(row: Row) -> ModState {
    match row {
        Row::Waiting => ModState::Waiting,
        Row::Here => ModState::Here,
        Row::Coming(have, all) => ModState::Coming {
            part: have as f32 / all.max(1) as f32,
            text: super::lobby::transfer_text(have, all),
        },
    }
}

/// Puts new content in the place of the old one, which may take its time to go.
pub fn replace_content(
    screens: &mut Screens,
    content: Content,
    new_content: NewContent<'_>,
) -> Arc<RoundContent> {
    let old = std::mem::replace(&mut screens.content, content);
    if let Some(sound) = &mut screens.sound {
        sound.set_content(screens.content.sounds.clone());
    }
    let round = round_content(&screens.content, &screens.settings);
    new_content(Arc::clone(&round));
    rayon::spawn(move || {
        drop(old);
        crate::memory::hand_back();
    });
    round
}

/// Builds the content of the player's own selection again. False if the window closed meanwhile.
pub fn back_to_own(
    screens: &mut Screens,
    loading: &mut LoadingScreen,
    closing: &AtomicBool,
    new_content: NewContent<'_>,
) -> anyhow::Result<bool> {
    let since = Instant::now();
    let (install, settings) = (screens.content.install.clone(), screens.settings.clone());
    let job = std::thread::Builder::new()
        .name("loader".into())
        .spawn(move || load_content(&install, &settings))?;
    let Some(done) = crate::play::loading::wait_for(screens, loading, closing, job) else {
        return Ok(false);
    };
    let content = done.unwrap_or_else(|_| Err(anyhow::anyhow!("loading has crashed")))?;
    replace_content(screens, content, new_content);
    let s = since.elapsed().as_secs_f32();
    tracing::info!("the player's own content took {s:.1} s");
    Ok(true)
}

#[cfg(test)]
mod tests;
