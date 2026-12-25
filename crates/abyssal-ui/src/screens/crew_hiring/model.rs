// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the hiring window shows and asks for.

use abyssal_content::characters::appearance::HeadChoice;

use crate::color::Color;
use crate::hud::inventory::Icon;
use crate::screens::service_window::Funds;

/// A skill as the hover preview lists it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillLine {
    /// Display name.
    pub name: String,
    /// Description (tooltip).
    pub description: String,
    /// Level.
    pub level: f32,
}

/// Somebody in one of the three lists.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Person {
    /// The client's name for them, unique in their list.
    pub id: usize,
    /// Current name.
    pub name: String,
    /// The name they came with (shown among the candidates).
    pub original_name: String,
    /// Job name.
    pub job: String,
    /// Colour of the job.
    pub job_color: Option<Color>,
    /// Title shown instead of the job.
    pub title: Option<String>,
    /// Colour of the faction they come from.
    pub faction_color: Option<Color>,
    /// The faction trusts the player enough (true without one).
    pub trusted: bool,
    /// They sit on the reserve bench, or will.
    pub bench: bool,
    /// Level of the shown skill.
    pub skill: Option<f32>,
    /// Icon of the shown skill with its colour.
    pub skill_icon: Option<(Icon, Color)>,
    /// Salary (sorting).
    pub salary: i32,
    /// Price.
    pub price: i32,
    /// The head.
    pub head: Option<HeadChoice>,
    /// Label and value of the species' menu category (gender).
    pub category: Option<(String, String)>,
    /// Personality.
    pub personality: Option<String>,
    /// Skills, highest first.
    pub skills: Vec<SkillLine>,
    /// The reputation asked for, as a sentence.
    pub requirement: Option<String>,
}

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HiringModel {
    /// Changes when anything below does: the window is built again.
    pub revision: u64,
    /// Rises with every reputation change of the round (§5.3).
    pub reputation_changes: u64,
    /// The campaign's money.
    pub balance: i32,
    /// Whose money that is.
    pub funds: Funds,
    /// Candidates that are not pending; `None`: the location offers nobody.
    pub candidates: Option<Vec<Person>>,
    /// Pending hires in order.
    pub pending: Vec<Person>,
    /// The crew without the controlled character.
    pub crew: Vec<Person>,
    /// Crew members in active service, the controlled one too.
    pub crew_size: usize,
    /// Most crew members.
    pub crew_max: usize,
    /// Price of the pending hires.
    pub total: i32,
    /// Name of the location.
    pub location: String,
    /// Label of the primary mouse button (tooltip).
    pub mouse_label: String,
    /// The crew has a reserve bench (`net-campaign.md` §7.3).
    pub benches: bool,
    /// The player only looks: nothing can be changed.
    pub looks_on: bool,
    /// The player's character is dead for good, and they look for another
    /// (`net-campaign.md` §7.4).
    pub replacing: Option<Replacing>,
}

/// How a player whose character is dead for good can go on as somebody from here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Replacing {
    /// The player may hire for this.
    pub allowed: bool,
}

impl HiringModel {
    /// No room for another pending hire in active service.
    pub fn full(&self) -> bool {
        let joining = self.pending.iter().filter(|p| !p.bench).count();
        joining + self.crew_size >= self.crew_max
    }

    /// The player may hire somebody.
    pub fn may_hire(&self, p: &Person) -> bool {
        !self.looks_on && p.trusted
    }

    /// The pending hires can be paid.
    pub fn affordable(&self) -> bool {
        self.balance >= self.total
    }
}

/// Which list somebody is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum List {
    /// For hire.
    Candidates,
    /// To be hired.
    Pending,
    /// The crew.
    Crew,
}

/// What the client must do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HiringAction {
    /// Mark a candidate for hiring into active service.
    Add(usize),
    /// Mark a candidate for hiring onto the reserve bench.
    AddToBench(usize),
    /// Move somebody between active service and the reserve bench.
    Bench(usize),
    /// Hire a candidate and go on as them.
    TakeOver(usize),
    /// Put a pending hire back.
    Remove(usize),
    /// Put all of them back.
    Clear,
    /// Hire them; answer with [`super::HiringScreen::hired`].
    Validate,
    /// Fire a crew member.
    Fire(usize),
    /// Give somebody another name.
    Rename(List, usize, String),
    /// The window closed itself.
    Closed,
}
