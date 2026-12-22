// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The character info record: identity, head, name, job and skills.
//! Rules: docs/specs/character-info.md §1 (record), §4.2–§4.3 (skill roll
//! and limits), §4.6 (skill gain arithmetic), §5 (creation, names,
//! personality, salary, info id, identity hash).

use std::sync::Arc;

use abyssal_core::random::{GameRng, range_f32, string_to_int};
use abyssal_xml::{Element, values};

use super::names::SpeciesNames;
use super::traits::PersonalityTraits;
use super::{JobPrefab, JobPrefabs, SkillSettings};
use crate::characters::appearance::{AttachmentKind, HeadChoice, HeadLooks};

/// Default maximum skill level (§4.3).
// Matches original behaviour: skills are capped at 100 without talents.
pub const DEFAULT_MAX_SKILL: f32 = 100.0;
/// Floor of the skill gain divider (§4.6).
// Matches original behaviour: levels below 15 divide like 15.
pub const GAIN_DIVIDER_FLOOR: f32 = 15.0;
/// Default maximum gain of one "apply skill gain" (§4.6).
pub const DEFAULT_MAX_GAIN: f32 = 2.0;

/// A character's team (§1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Team {
    /// `None` (0).
    #[default]
    None,
    /// `Team1` (1).
    Team1,
    /// `Team2` (2).
    Team2,
    /// `FriendlyNPC` (3).
    FriendlyNpc,
}

impl Team {
    /// Parses the data-format name (ignoring case) or the number.
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "none" | "0" => Self::None,
            "team1" | "1" => Self::Team1,
            "team2" | "2" => Self::Team2,
            "friendlynpc" | "3" => Self::FriendlyNpc,
            _ => return None,
        })
    }

    /// The data-format name.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Team1 => "Team1",
            Self::Team2 => "Team2",
            Self::FriendlyNpc => "FriendlyNPC",
        }
    }
}

/// One skill of a job (§4.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    /// Identifier as written in the prefab.
    pub identifier: String,
    /// Level.
    pub level: f32,
    /// Highest level ever assigned (death penalty hook).
    pub highest_level: f32,
    /// The prefab's price multiplier (salary).
    pub price_multiplier: f32,
}

impl Skill {
    /// The increase rule (§4.3): above the maximum a positive increase does
    /// nothing; otherwise the level is clamped to 0…max.
    pub fn increase(&mut self, v: f32, max: f32) {
        if self.level > max && v > 0.0 {
            return;
        }
        self.level = (self.level + v).clamp(0.0, max);
        self.highest_level = self.highest_level.max(self.level);
    }
}

/// A character's job: the prefab, the variant and the skills in map order
/// (insertion order; the save order, §4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    /// The prefab.
    pub prefab: Arc<JobPrefab>,
    /// Variant (item set index; not validated, §5.2).
    pub variant: i32,
    /// Skills in map order.
    pub skills: Vec<Skill>,
}

impl Job {
    /// A new job with skills rolled on `rng` in the prefab's sorted order
    /// (§4.2): one `Range(min, max)` draw per skill, also when min = max.
    pub fn roll(prefab: Arc<JobPrefab>, variant: i32, pvp: bool, rng: &mut impl GameRng) -> Self {
        let skills = prefab
            .skills
            .iter()
            .map(|s| {
                let [a, b] = if pvp { s.pvp_level } else { s.level };
                let level = range_f32(rng, a, b);
                Skill {
                    identifier: s.identifier.clone(),
                    level,
                    highest_level: level,
                    price_multiplier: s.price_multiplier,
                }
            })
            .collect();
        Self {
            prefab,
            variant,
            skills,
        }
    }

    /// A job without skills (tests, debug tools).
    pub fn bare(prefab: Arc<JobPrefab>) -> Self {
        Self {
            prefab,
            variant: 0,
            skills: Vec::new(),
        }
    }

    /// The job's identifier as written.
    pub fn identifier(&self) -> &str {
        &self.prefab.identifier
    }

    /// The job's level of a skill (0 without it or for an empty id).
    pub fn level(&self, identifier: &str) -> f32 {
        if identifier.is_empty() {
            return 0.0;
        }
        self.skill(identifier).map_or(0.0, |s| s.level)
    }

    /// The skill with this identifier (ignoring case).
    pub fn skill(&self, identifier: &str) -> Option<&Skill> {
        self.skills
            .iter()
            .find(|s| s.identifier.eq_ignore_ascii_case(identifier))
    }

    /// Increases a skill by `v` (§4.6 step 4): with `may_exceed` the
    /// maximum is the settings' talent maximum, else 100; a missing skill
    /// is added with level `v` (unclamped). Returns (old, new) level.
    pub fn increase_skill(
        &mut self,
        identifier: &str,
        v: f32,
        may_exceed: bool,
        settings: &SkillSettings,
    ) -> (f32, f32) {
        let max = if may_exceed {
            settings.maximum_with_talents
        } else {
            DEFAULT_MAX_SKILL
        };
        match self
            .skills
            .iter_mut()
            .find(|s| s.identifier.eq_ignore_ascii_case(identifier))
        {
            Some(s) => {
                let old = s.level;
                s.increase(v, max);
                (old, s.level)
            }
            None => {
                let price = self
                    .prefab
                    .skill(identifier)
                    .map_or(super::DEFAULT_SKILL_PRICE_MULTIPLIER, |p| {
                        p.price_multiplier
                    });
                self.skills.push(Skill {
                    identifier: identifier.to_owned(),
                    level: v,
                    highest_level: v,
                    price_multiplier: price,
                });
                (0.0, v)
            }
        }
    }

    /// Sets a skill level directly (console, tutorials; §4.6 "set skill
    /// level"): a missing skill is added through the increase rule.
    pub fn set_skill(&mut self, identifier: &str, level: f32, settings: &SkillSettings) -> f32 {
        match self
            .skills
            .iter_mut()
            .find(|s| s.identifier.eq_ignore_ascii_case(identifier))
        {
            Some(s) => {
                let old = s.level;
                s.level = level;
                s.highest_level = s.highest_level.max(level);
                old
            }
            None => self.increase_skill(identifier, level, false, settings).0,
        }
    }

    /// The increase that "apply skill gain" (§4.6) gives: base gain `g`
    /// divided by max(job level, 15) ^ exponent (single precision), at most
    /// `max_gain`.
    pub fn gain_increase(
        &self,
        identifier: &str,
        g: f32,
        max_gain: f32,
        settings: &SkillSettings,
    ) -> f32 {
        let current = self.level(identifier);
        let divider = current.max(GAIN_DIVIDER_FLOOR).powf(settings.exponent);
        (g / divider).min(max_gain)
    }
}

/// The process-wide info id counter (§5.7), owned by whoever creates infos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoIdCounter(pub u16);

impl Default for InfoIdCounter {
    fn default() -> Self {
        Self(1)
    }
}

impl InfoIdCounter {
    /// The id of a new info: the current value; the counter increments and
    /// skips 0 when it wraps.
    pub fn new_info(&mut self) -> u16 {
        let id = self.0;
        self.0 = self.0.wrapping_add(1);
        if self.0 == 0 {
            self.0 = 1;
        }
        id
    }

    /// The id of a loaded info: like [`Self::new_info`] without the zero
    /// skip (quirk).
    pub fn loaded_info(&mut self) -> u16 {
        let id = self.0;
        self.0 = self.0.wrapping_add(1);
        id
    }
}

/// The head of an info: the rolled choice plus what saves, ID cards and
/// the identity hash read.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoHead {
    /// The choice (indices into the species' [`HeadLooks`]).
    pub choice: HeadChoice,
    /// The preset's tags (lower case).
    pub tags: Vec<String>,
    /// The preset's head sheet cell.
    pub sheet_index: [f32; 2],
    /// Hair, beard, moustache and face attachment indices into their
    /// per-kind lists (0 = none, `character-rendering.md` §13.3).
    pub list_indices: [i32; 4],
}

impl InfoHead {
    /// Builds the head record of a choice.
    pub fn new(looks: &HeadLooks, choice: HeadChoice) -> Self {
        let preset = &looks.presets[choice.preset.min(looks.presets.len().saturating_sub(1))];
        let index = |kind: AttachmentKind, a: Option<usize>| -> i32 {
            looks
                .attachment_list(&kind, preset)
                .iter()
                .position(|(x, _)| *x == a)
                .map_or(0, |i| i as i32)
        };
        Self {
            list_indices: [
                index(AttachmentKind::Hair, choice.hair),
                index(AttachmentKind::Beard, choice.beard),
                index(AttachmentKind::Moustache, choice.moustache),
                index(AttachmentKind::FaceAttachment, choice.face_attachment),
            ],
            tags: preset.tags.clone(),
            sheet_index: preset.sheet_index,
            choice,
        }
    }

    /// The preset's tag set contains `male`.
    pub fn is_male(&self) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case("male"))
    }

    /// The preset's tag set contains `female`.
    pub fn is_female(&self) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case("female"))
    }
}

/// A character info (§1). Campaign, talent and network fields are hooks
/// and not stored yet.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterInfo {
    /// Info id (16-bit, not saved, §5.7).
    pub id: u16,
    /// Species identifier.
    pub species: String,
    /// The species has specifier tags (head, name, job, salary filled).
    pub has_specifier_tags: bool,
    /// Head, colours and attachments.
    pub head: Option<InfoHead>,
    /// Display name.
    pub name: String,
    /// Name at creation.
    pub original_name: String,
    /// The job.
    pub job: Option<Job>,
    /// Salary.
    pub salary: i32,
    /// Personality trait identifier.
    pub personality: Option<String>,
    /// Team.
    pub team: Team,
    /// Job items were given (true after the first spawn).
    pub start_items_given: bool,
    /// Experience points (`talents/01-experience.md` §1).
    pub experience: i32,
    /// Additional talent points (0…100).
    pub additional_talent_points: i32,
    /// Unlocked talents, resets and permanent stats.
    pub talents: crate::talents::record::TalentRecord,
}

/// How the job of a new info is chosen (§5.1 step 6).
#[derive(Debug, Clone)]
pub enum JobChoice<'a> {
    /// A ready-made job (no draws).
    Ready(Job),
    /// A new job of this prefab and variant, skills rolled on the stream.
    Prefab(Arc<JobPrefab>, i32),
    /// A random job (§3.6) from the collection.
    Random(&'a JobPrefabs),
}

/// What a new info is made from.
#[derive(Debug, Clone)]
pub struct NewInfo<'a> {
    /// Species identifier.
    pub species: &'a str,
    /// The species' `specifiertags` (legacy `genders`, `races`).
    pub has_specifier_tags: bool,
    /// The species' head data (`None`: no heads configured).
    pub looks: Option<&'a HeadLooks>,
    /// A ready head (preset, attachments, colours; no head draws, §5.1
    /// steps 4–5): the New Game panel's appearance. Ignored when its preset
    /// is not one of `looks`.
    pub head: Option<HeadChoice>,
    /// The species' names.
    pub names: Option<&'a SpeciesNames>,
    /// Personality traits.
    pub traits: &'a PersonalityTraits,
    /// A given name (empty = generate).
    pub name: &'a str,
    /// A given original name (empty = the name).
    pub original_name: &'a str,
    /// The job.
    pub job: JobChoice<'a>,
    /// PvP mode (skill ranges).
    pub pvp: bool,
}

/// `specifiertags` / `genders` / `races` of a species element: the first
/// present wins, default false (§2).
pub fn has_specifier_tags(character: &Element) -> bool {
    ["specifiertags", "genders", "races"]
        .iter()
        .find_map(|n| character.attr(n))
        .is_some_and(|v| values::parse_bool(v).unwrap_or(false))
}

impl CharacterInfo {
    /// An info with a name and a job and nothing else (no head, team
    /// `None`; tests and debug tools). The info id is 0.
    pub fn with_job(species: &str, name: &str, job: Option<Job>) -> Self {
        Self {
            id: 0,
            species: species.to_owned(),
            has_specifier_tags: job.is_some(),
            head: None,
            name: name.to_owned(),
            original_name: name.to_owned(),
            job,
            salary: 0,
            personality: None,
            team: Team::None,
            start_items_given: false,
            experience: 0,
            additional_talent_points: 0,
            talents: Default::default(),
        }
    }

    /// Creates a new info (§5.1) with every draw on `rng`. Abyssal's
    /// callers all pass the unsynced stream, which is also the stream of a
    /// random job, so one stream serves both (NPC prefab infos with a
    /// synced stream are a hook).
    pub fn create(new: NewInfo<'_>, ids: &mut InfoIdCounter, rng: &mut impl GameRng) -> Self {
        let mut info = Self {
            id: ids.new_info(),
            species: new.species.to_owned(),
            has_specifier_tags: new.has_specifier_tags,
            head: None,
            name: String::new(),
            original_name: String::new(),
            job: None,
            salary: 0,
            personality: None,
            team: Team::None,
            start_items_given: false,
            experience: 0,
            additional_talent_points: 0,
            talents: Default::default(),
        };
        if !new.has_specifier_tags {
            info.name = new.name.to_owned();
            info.original_name = if new.original_name.is_empty() {
                info.name.clone()
            } else {
                new.original_name.to_owned()
            };
            return info;
        }
        // Steps 4–5: head preset, attachments, colours.
        if let Some(looks) = new.looks.filter(|l| !l.presets.is_empty()) {
            let choice = match new.head.filter(|h| h.preset < looks.presets.len()) {
                Some(ready) => ready,
                None => looks.roll(rng),
            };
            info.head = Some(InfoHead::new(looks, choice));
        }
        // Step 6: job.
        info.job = match new.job {
            JobChoice::Ready(job) => Some(job),
            JobChoice::Prefab(prefab, variant) => Some(Job::roll(prefab, variant, new.pvp, rng)),
            JobChoice::Random(jobs) => jobs
                .random_job(rng)
                .map(|(prefab, variant)| Job::roll(prefab, variant, new.pvp, rng)),
        };
        // Step 7: name.
        let tags = info
            .head
            .as_ref()
            .map(|h| h.tags.clone())
            .unwrap_or_default();
        info.name = if new.name.is_empty() {
            let preset = info.head.as_ref().map_or(0, |h| h.choice.preset);
            new.names
                .and_then(|n| n.table(preset))
                .map(|t| t.generate(&tags, rng))
                .unwrap_or_default()
        } else {
            new.name.to_owned()
        };
        // Step 9: personality (deterministic).
        info.personality = new
            .traits
            .pick(&info.name, &tags)
            .map(|t| t.identifier.clone());
        // Step 10: salary.
        info.salary = info.compute_salary(0.0, 1.0);
        info.original_name = if new.original_name.is_empty() {
            info.name.clone()
        } else {
            new.original_name.to_owned()
        };
        info
    }

    /// The salary (§5.6): (int)(base + Σ (int)(level × skill price) × job
    /// price × multiplier); 0 without a name or a job.
    pub fn compute_salary(&self, base: f32, multiplier: f32) -> i32 {
        let Some(job) = &self.job else { return 0 };
        if self.name.is_empty() {
            return 0;
        }
        let sum: i32 = job
            .skills
            .iter()
            .map(|s| (s.level * s.price_multiplier) as i32)
            .fold(0i32, i32::wrapping_add);
        (base + sum as f32 * job.prefab.price_multiplier * multiplier) as i32
    }

    /// The head preset's tags (empty without a head).
    pub fn head_tags(&self) -> &[String] {
        self.head.as_ref().map_or(&[], |h| h.tags.as_slice())
    }

    /// Display name: the name if not blank, else the species.
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.species
        } else {
            &self.name
        }
    }

    /// Has a nickname (name ≠ original name).
    pub fn has_nickname(&self) -> bool {
        self.name != self.original_name
    }

    /// The identity hash with the current name (§5.9).
    pub fn identity_hash(&self) -> i32 {
        self.hash_with(&self.name)
    }

    /// The identity hash with the original name (§5.9).
    pub fn original_identity_hash(&self) -> i32 {
        self.hash_with(&self.original_name)
    }

    fn hash_with(&self, name: &str) -> i32 {
        let tags = self.head_tags();
        let mut h = string_to_int(&PersonalityTraits::seed_text(name, tags));
        if let Some(head) = &self.head {
            let [hair, beard, moustache, face] = head.list_indices;
            h ^= hair.wrapping_shl(12)
                ^ beard.wrapping_shl(18)
                ^ moustache.wrapping_shl(24)
                ^ face.wrapping_shl(30);
        }
        if let Some(job) = &self.job {
            h ^= string_to_int(job.identifier());
        }
        h
    }
}

// Matches original behaviour: base 450, +500 per level
// (`talents/01-experience.md` §2.1).
/// Experience needed to reach `level` from 0: 450·n + 250·n·(n − 1).
pub fn experience_for_level(level: i32) -> i64 {
    let n = i64::from(level.max(0));
    450 * n + 250 * n * (n - 1)
}

/// The level for an amount of experience (§2.1): the largest n whose
/// requirement is reached; 0 below 450.
pub fn level_for_experience(experience: i32) -> i32 {
    let e = i64::from(experience);
    let mut level = 0;
    while level < i32::MAX && experience_for_level(level + 1) <= e {
        level += 1;
    }
    level
}

impl CharacterInfo {
    /// The experience level (§2.1).
    pub fn level(&self) -> i32 {
        level_for_experience(self.experience)
    }

    /// Talent points from levels and additional points (§2.2, without the
    /// unlocked talents).
    pub fn total_talent_points(&self) -> i32 {
        self.level().saturating_add(self.additional_talent_points)
    }

    /// The gain rule (§3.1): `amount` × (1 + `multiplier_stat`), truncated;
    /// negative results change nothing. Returns (old, new) when applied.
    pub fn give_experience(&mut self, amount: i32, multiplier_stat: f32) -> Option<(i32, i32)> {
        let m = 1.0 + multiplier_stat;
        let amount = (amount as f32 * m) as i32;
        if amount < 0 {
            return None;
        }
        let old = self.experience;
        self.experience = old.saturating_add(amount);
        Some((old, self.experience))
    }
}
