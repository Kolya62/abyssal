// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the info tab menu: the model from the
//! simulation (crew, skills, traits, heads), the main sub's header, the
//! talent trees from the content, the `InfoTab` key and drawing.
//! Rules: docs/specs/tab-menu.md.

use abyssal_core::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::jobs::CharacterInfo;
use abyssal_content::talents::{SubTreeKind, TalentContent};
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::hud::portrait::Portrait;
use abyssal_ui::hud::tab_menu::model::DuelTeam;
use abyssal_ui::hud::tab_menu::{
    GameMode, JobView, MemberTalents, MemberView, MoneyAction, SkillView, SubTreeView, SubView,
    TabMenu, TabMenuInput, TabMenuModel, TalentAction, TalentTreeView, TalentView, WalletView,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::sub_preview::PreviewKeys;
use abyssal_ui::{Color, InputEvent, Key, Rect, UiDrawList, UiResources, UiSound};
use abyssal_world::missions::{RoundMissions, combat};
use abyssal_xml::Element;

use super::sub_preview::{PreviewSource, SubPreview};

/// How often the closed menu reads the crew (s).
const CLOSED_INTERVAL: f32 = 0.25;

/// Game texts of the active language.
pub(super) struct Texts(TextStore);

#[cfg(test)]
impl Texts {
    /// The texts of a language (tests).
    pub(super) fn of(content: &crate::play::Content, language: &str) -> Self {
        Self(content.texts.store(language))
    }
}

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        // Pinned: the menu rebuilds its texts every frame (texts.md §3.2).
        self.0
            .get_pinned(key)
            .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
    }

    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }

    fn game_opt(&self, key: &str) -> Option<String> {
        self.0.get(key).map(abyssal_l10n::unescape)
    }
}

/// What a frame of the tab menu tells the viewer.
#[derive(Debug, Clone, Default)]
pub struct TabFrame {
    /// UI sounds.
    pub sounds: Vec<UiSound>,
    /// The menu is open: no gameplay input, the mouse is the menu's.
    pub open: bool,
    /// What the player wants done with money.
    pub money: Vec<MoneyAction>,
    /// Another name for somebody.
    pub rename: Option<(EntityId, String)>,
}

/// The tab menu of the submarine view.
pub struct TabMenuView {
    menu: TabMenu,
    texts: Texts,
    language: String,
    binding: String,
    hits: Vec<String>,
    escape: bool,
    /// Seconds since the model was built.
    age: f32,
    /// The characters that have money of their own.
    wallets: Vec<EntityId>,
    /// On a server with permanent death: whether the player's own character may
    /// get another name.
    renaming: Option<bool>,
    model: TabMenuModel,
    trees: Vec<TalentTreeView>,
    talents: Arc<TalentContent>,
    /// Talents outside the tree of a crew member's job.
    extra: HashMap<String, TalentView>,
    resolve: Box<super::screen_effects::ContentResolve>,
    sizes: HashMap<PathBuf, Option<[f32; 2]>>,
    job_icons: HashMap<String, Option<Icon>>,
    factions: Arc<abyssal_content::factions::FactionPrefabs>,
    /// The pictures of location types.
    looks: Arc<abyssal_content::campaign_map::CampaignMapContent>,
    /// The full-screen preview of the submarine (§5.1a) and what it needs.
    preview: Option<SubPreview>,
    source: PreviewSource,
    resources: UiResources,
    size: (u32, u32),
    /// Codes of the keys held down, and the names of the movement keys:
    /// left, right, up, down.
    held: HashSet<String>,
    movement: [String; 4],
}

impl TabMenuView {
    /// Builds the menu for the test mode with `sub` as the main sub.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
        sub: &Path,
    ) -> anyhow::Result<Self> {
        let own = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        let texts = Texts(content.texts.store(&language));
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let menu = TabMenu::new(resources.clone(), size)?;
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let resolve: Box<super::screen_effects::ContentResolve> =
            Box::new(move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path));
        let mut view = Self {
            menu,
            texts,
            language,
            binding: settings.controls.binding("InfoTab"),
            hits: Vec::new(),
            escape: false,
            age: CLOSED_INTERVAL,
            wallets: Vec::new(),
            renaming: None,
            model: TabMenuModel::default(),
            trees: Vec::new(),
            talents: Arc::clone(&content.talents),
            extra: HashMap::default(),
            resolve,
            sizes: HashMap::default(),
            job_icons: HashMap::default(),
            factions: Arc::clone(&content.factions),
            looks: Arc::clone(&content.campaign_map),
            preview: None,
            source: PreviewSource {
                prefabs: Arc::clone(&content.prefabs),
                root: Arc::from(content.install_root.as_path()),
            },
            resources,
            size,
            held: HashSet::default(),
            movement: ["Left", "Right", "Up", "Down"].map(|k| settings.controls.binding(k)),
        };
        view.trees = view.talent_trees(&content.talents);
        view.model.sub = main_sub(content, sub);
        Ok(view)
    }

    /// Talent trees with resolved names, descriptions and icons.
    fn talent_trees(&mut self, talents: &TalentContent) -> Vec<TalentTreeView> {
        let mut out = Vec::new();
        for tree in &talents.trees {
            let has = |id: &str| talents.talent(id).is_some();
            let subtrees = tree
                .subtrees
                .iter()
                .map(|s| SubTreeView {
                    identifier: s.identifier.clone(),
                    name: s.display_name(&|k| self.texts.game_opt(k)),
                    primary: s.kind == SubTreeKind::Primary,
                    // Slots (§8.3): sorted talents, then showcases; no
                    // prefab, no slot.
                    stages: s
                        .stages
                        .iter()
                        .map(|o| {
                            o.slots(&has)
                                .iter()
                                .map(|id| {
                                    let mut v = self.talent_view(talents, id);
                                    v.showcase = o.showcase(id).map(|c| {
                                        c.talents
                                            .iter()
                                            .filter(|t| has(t))
                                            .map(|t| self.talent_view(talents, t))
                                            .collect()
                                    });
                                    v
                                })
                                .collect()
                        })
                        .collect(),
                })
                .collect();
            out.push(TalentTreeView {
                job: tree.job.clone(),
                subtrees,
                rules: Arc::clone(tree),
            });
        }
        out
    }

    fn talent_view(&mut self, talents: &TalentContent, id: &str) -> TalentView {
        let Some(p) = talents.talent(id) else {
            return TalentView {
                identifier: id.to_owned(),
                name: id.to_owned(),
                description: String::new(),
                icon: None,
                color_override: None,
                tracked: None,
                showcase: None,
            };
        };
        let text = |k: &str| self.texts.game_opt(k);
        let description = p.description_text(&text);
        let name = p.display_name(&text);
        TalentView {
            identifier: p.identifier.clone(),
            name,
            description,
            icon: p.icon.as_ref().and_then(|el| self.icon(el)),
            color_override: p
                .color_override
                .map(|c| Color::rgba(c[0], c[1], c[2], c[3])),
            tracked: p.tracked_stat.clone(),
            showcase: None,
        }
    }

    /// What the talent area reads of a crew member.
    fn member_talents(&mut self, info: &CharacterInfo) -> MemberTalents {
        let talents = Arc::clone(&self.talents);
        let job = info.job.as_ref().map(|j| j.identifier());
        let tree = job.and_then(|j| talents.tree(j));
        let mut extra = Vec::new();
        for id in info.talents.extra(tree.map(|t| &**t)) {
            if talents.talent(id).is_none_or(|p| p.hidden_extra) {
                continue;
            }
            let view = match self.extra.get(id) {
                Some(v) => v.clone(),
                None => {
                    let v = self.talent_view(&talents, id);
                    self.extra.insert(id.to_owned(), v.clone());
                    v
                }
            };
            extra.push(view);
        }
        MemberTalents {
            info: Arc::new(info.clone()),
            extra,
        }
    }

    fn icon(&mut self, el: &Element) -> Option<Icon> {
        super::crew::sprite_icon(el, &*self.resolve, &mut self.sizes)
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::Resized(w, h) = ev {
            self.size = (*w, *h);
        }
        if let InputEvent::Key {
            code: Some(c),
            pressed,
            ..
        } = ev
        {
            let c = c.to_lowercase();
            if *pressed {
                self.held.insert(c);
            } else {
                self.held.remove(&c);
            }
        }
        if let Some(p) = &mut self.preview {
            p.event(ev);
            let escape = matches!(
                ev,
                InputEvent::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                }
            );
            self.escape |= escape;
            if !matches!(ev, InputEvent::Resized(..)) {
                return;
            }
        }
        self.menu.event(ev);
        if let InputEvent::Key {
            key,
            pressed: true,
            code,
            repeat: false,
        } = ev
        {
            if *key == Key::Escape {
                self.escape = true;
            }
            if let Some(c) = code {
                self.hits.push(c.clone());
            }
        }
    }

    /// Closes the menu (the round ended).
    pub fn close(&mut self) {
        self.preview = None;
        self.menu.close();
    }

    /// The menu is open.
    pub fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// Reads the campaign part of the model while the menu is open or about
    /// to open (`button`: its button was clicked). Call before
    /// [`Self::update`].
    pub fn update_campaign(&mut self, round: &abyssal_world::round::RoundView<'_>, button: bool) {
        if !self.is_open() && !button && !self.hit(&self.binding) {
            return;
        }
        self.wallets.clone_from(&round.campaign.player_characters);
        let Self {
            texts,
            language,
            resolve,
            sizes,
            factions,
            looks,
            model,
            ..
        } = self;
        // Content paths, or files that are already resolved.
        let find = |raw: &str| {
            let p = Path::new(raw);
            if p.is_absolute() {
                Some(p.to_path_buf())
            } else {
                resolve(raw)
            }
        };
        let views = super::tab_campaign::views(
            round,
            looks,
            &mut super::tab_campaign::Sources {
                text: &|k| texts.game_opt(k),
                icon: &mut |el| super::crew::sprite_icon(el, &find, sizes),
                factions,
                colon: &|label, value| {
                    abyssal_ui::hud::machines::frame::label_value(label, value, language)
                },
            },
        );
        model.level_loaded = views.is_some();
        model.mode = match &views {
            Some((Some(_), _)) => GameMode::Campaign,
            Some((None, _)) => GameMode::Mission,
            None => GameMode::Test,
        };
        let (campaign, mission) = views.unzip();
        (model.campaign, model.mission) = (campaign.flatten(), mission);
    }

    /// The campaign tabs' data (tests).
    #[cfg(test)]
    pub(super) fn campaign_model(&self) -> &TabMenuModel {
        &self.model
    }

    /// The menu itself (tests).
    #[cfg(test)]
    pub(super) fn menu(&self) -> &TabMenu {
        &self.menu
    }

    /// Opens a tab (tests).
    #[cfg(test)]
    pub(super) fn select(&mut self, tab: abyssal_ui::hud::tab_menu::Tab) {
        self.menu.select(tab, &self.model, &self.texts);
    }

    fn hit(&self, name: &str) -> bool {
        self.hits.iter().any(|h| h.eq_ignore_ascii_case(name))
    }

    /// One frame (§2.2): after the crew HUD (the global Escape chain has
    /// released a focused chat input by then).
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        heads: &dyn Fn(EntityId) -> Option<Portrait>,
        text_focus: bool,
        paused: bool,
        hud_disabled: bool,
        button: bool,
        dt: f32,
    ) -> TabFrame {
        let mut sounds = self.update_preview(dt);
        let shown = self.is_open() || button || self.hit(&self.binding);
        // Closed, it is only read for the talent dot on its button.
        self.age += dt;
        let c = sim.controlled().map(|c| c.0);
        if shown || self.age >= CLOSED_INTERVAL || self.model.controlled != c {
            self.age = 0.0;
            self.build_model(sim, heads, shown);
        }
        let input = TabMenuInput {
            info_tab: self.hit(&self.binding),
            escape: self.escape,
            text_focus,
            paused,
            hud_disabled,
            button,
            up: self.hit("Up"),
            down: self.hit("Down"),
            dt,
        };
        self.hits.clear();
        self.escape = false;
        let out = self.menu.update(&self.model, &input, &self.texts);
        let mut rename = None;
        for action in &out.talents {
            match action {
                TalentAction::Rename { character, name } => {
                    rename = Some((EntityId(*character), name.clone()));
                }
                TalentAction::Unlock { character, talents } => {
                    sim.choose_talents(EntityId(*character), talents);
                }
                TalentAction::Reset { character } => {
                    sim.reset_talents(EntityId(*character));
                }
            }
        }
        if self.menu.take_preview() {
            self.open_preview();
        }
        sounds.extend(out.sounds);
        TabFrame {
            sounds,
            open: out.open,
            money: out.money,
            rename,
        }
    }

    /// Somebody types into the menu.
    pub fn has_text_focus(&self) -> bool {
        self.menu.has_text_focus()
    }

    /// Learns whether the player's own character may get another name
    /// (`net-campaign.md` §14.5).
    pub fn set_renaming(&mut self, link: &crate::play::online::link::Link) {
        let [forever, ironman] = link.session.permadeath();
        let own = link.session.campaign().and_then(|c| c.own_character());
        let may = own.is_some_and(|c| c.renaming && !c.permanently_dead);
        self.renaming = (forever && !ironman && own.is_some()).then_some(may);
    }

    /// Opens the full-screen preview of the submarine (§5.1a).
    pub(super) fn open_preview(&mut self) {
        let Some(sub) = &self.model.sub else { return };
        let res = self.resources.clone();
        match SubPreview::open(
            &self.source,
            res,
            self.size,
            &self.texts,
            &sub.info,
            sub.vanilla,
        ) {
            Ok(p) => self.preview = Some(p),
            Err(e) => tracing::error!("submarine preview: {e}"),
        }
    }

    /// The open preview (tests).
    #[cfg(test)]
    pub(super) fn preview(&mut self) -> Option<&mut SubPreview> {
        self.preview.as_mut()
    }

    /// One frame of the preview; its sounds.
    fn update_preview(&mut self, dt: f32) -> Vec<UiSound> {
        let Some(p) = &mut self.preview else {
            return Vec::new();
        };
        let held = |name: &str| self.held.contains(&name.to_lowercase());
        let axis = |minus: usize, plus: usize| {
            let on = |k: usize| f32::from(u8::from(held(&self.movement[k])));
            on(plus) - on(minus)
        };
        let keys = PreviewKeys {
            direction: [axis(0, 1), axis(2, 3)],
            fast: held("LeftShift"),
            slow: held("LeftControl"),
        };
        let closed = p.update(&self.texts, dt, keys, std::mem::take(&mut self.escape));
        let sounds = p.take_sounds();
        if closed {
            self.preview = None;
        }
        sounds
    }

    /// Draws the preview above everything but the cursor.
    pub fn draw_preview(&mut self, list: &mut UiDrawList) {
        if let Some(p) = &mut self.preview {
            p.draw(list, false);
        }
    }

    fn job_icon(&mut self, crew: &abyssal_content::jobs::CrewContent, job: &str) -> Option<Icon> {
        if !self.job_icons.contains_key(job) {
            let icon = crew
                .jobs
                .get(job)
                .and_then(|p| p.icon.clone())
                .and_then(|el| self.icon(&el));
            self.job_icons.insert(job.to_owned(), icon);
        }
        self.job_icons.get(job).cloned().flatten()
    }

    fn build_model(
        &mut self,
        sim: &Simulation,
        heads: &dyn Fn(EntityId) -> Option<Portrait>,
        shown: bool,
    ) {
        let crew = sim.crew_content();
        let mut members = Vec::new();
        for id in sim.crew_members() {
            let Some(state) = sim.member_state(id) else {
                continue;
            };
            let Some(info) = sim.character_info(id) else {
                continue;
            };
            let job = info.job.as_ref().map(|j| {
                let c = j.prefab.ui_color;
                JobView {
                    identifier: j.identifier().to_owned(),
                    name: self.texts.game(&format!("JobName.{}", j.identifier())),
                    color: Color::rgba(c[0], c[1], c[2], c[3]),
                    icon: None,
                }
            });
            let job = job.map(|mut j| {
                j.icon = self.job_icon(&crew, &j.identifier);
                j
            });
            let skills = info
                .job
                .as_ref()
                .map(|j| {
                    j.skills
                        .iter()
                        .map(|s| SkillView {
                            identifier: s.identifier.clone(),
                            name: self
                                .texts
                                .game_opt(&format!("SkillName.{}", s.identifier))
                                .unwrap_or_else(|| s.identifier.clone()),
                            description: self
                                .texts
                                .game_opt(&format!("SkillDescription.{}", s.identifier))
                                .unwrap_or_default(),
                            level: s.level,
                            effective: sim.skill_level(id, &s.identifier),
                            outpost: crew.skill_settings.is_outpost_skill(&s.identifier),
                        })
                        .collect()
                })
                .unwrap_or_default();
            members.push(MemberView {
                id: id.0,
                name: info.display_name().to_owned(),
                job,
                head: heads(id),
                // CI §5.5: the legacy name, else the text, else the id.
                trait_name: info.personality.as_ref().map(|p| {
                    crew.traits.get(p).map_or_else(
                        || {
                            self.texts
                                .game_opt(&format!("personalitytrait.{p}"))
                                .unwrap_or_else(|| p.clone())
                        },
                        |t| t.display_name(&|k| self.texts.game_opt(k)),
                    )
                }),
                skills,
                alive: state.alive && !state.removed,
                // Closed, the menu needs them only for the dot.
                talents: (shown || sim.controlled() == Some(id)).then(|| self.member_talents(info)),
                wallet: self.wallets.contains(&id).then(|| {
                    let purse = sim.purse(id);
                    WalletView {
                        money: purse.money,
                        salary: purse.salary,
                    }
                }),
                renaming: self.renaming.filter(|_| sim.controlled() == Some(id)),
            });
        }
        self.model.controlled = sim.controlled().map(|c| c.0);
        self.model.crew = members;
        self.model.trees.clone_from(&self.trees);
        self.model.language.clone_from(&self.language);
    }

    /// The teams of a round between two: the player's own first, with everybody's kills and deaths.
    pub fn set_fight(&mut self, sim: &Simulation, missions: &RoundMissions) {
        self.model.teams.clear();
        let Some((prefab, _)) = missions.combat() else {
            return;
        };
        let me = sim.controlled().and_then(|c| sim.character_info(c));
        let own = me.map(|i| i.team);
        let mut teams = combat::TEAMS;
        teams.sort_by_key(|t| Some(*t) != own);
        for team in teams {
            let second = team == combat::TEAMS[1];
            let sign = abyssal_ui::hud::crew::score::SIGNS[usize::from(second)];
            let color = self
                .resources
                .styles
                .style(sign)
                .map_or(Color::WHITE, |s| s.color);
            let of_team = |id: &EntityId| sim.character_info(*id).is_some_and(|i| i.team == team);
            let members = { sim.crew_members().into_iter().filter(of_team) }
                .map(|id| {
                    let tally = missions.tally_of(sim, id);
                    (id.0, tally.map_or([0; 2], |t| [t.kills, t.deaths]))
                })
                .collect();
            let name = combat::team_name(&|k| self.texts.game_opt(k), prefab, team);
            self.model.teams.push(DuelTeam {
                name,
                second,
                color,
                members,
            });
        }
    }

    /// Draws the menu (after the crew HUD, before C's own HUD frames).
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.menu.draw(list, &self.model);
    }

    /// Draws the top-left buttons above the menu's blocker (§2.5).
    pub fn draw_top_buttons(
        &mut self,
        list: &mut UiDrawList,
        rects: [Rect; 3],
        selected: [bool; 3],
        command_disabled: bool,
    ) {
        let dot = self.model.talent_dot();
        self.menu
            .draw_top_buttons(list, rects, selected, command_disabled, dot);
    }
}

/// The main sub's header and preview (§5): the saved sub entry with the
/// same file, else the header read from the file.
fn main_sub(content: &crate::play::Content, sub: &Path) -> Option<SubView> {
    // `play --sub` takes a name or a path.
    let found = super::viewer::find_sub(&content.install_root, sub);
    let sub = found.as_deref().unwrap_or(sub);
    let same = |p: &Path| {
        p == sub
            || p.canonicalize()
                .ok()
                .zip(sub.canonicalize().ok())
                .is_some_and(|(a, b)| a == b)
    };
    if let Some(e) = content.new_game.subs.iter().find(|e| same(&e.info.path)) {
        return Some(SubView {
            info: e.info.clone(),
            preview: e.preview.clone(),
            vanilla: e.vanilla,
        });
    }
    let info = abyssal_formats::sub_info::SubInfo::read(sub)?;
    let preview = content
        .new_game
        .subs
        .iter()
        .find(|e| e.info.name.eq_ignore_ascii_case(&info.name) && e.preview.is_some())
        .and_then(|e| e.preview.clone());
    Some(SubView {
        info,
        preview,
        vanilla: false,
    })
}
