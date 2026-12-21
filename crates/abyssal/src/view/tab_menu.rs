// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of the info tab menu: the model from the
//! simulation (crew, skills, traits, heads), the main sub's header, the
//! talent trees from the content, the `InfoTab` key and drawing.
//! Rules: docs/specs/tab-menu.md.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::talents::{SubTreeKind, TalentContent};
use abyssal_l10n::TextStore;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::hud::tab_menu::{
    GameMode, JobView, MemberView, SkillView, SubTreeView, SubView, TabMenu, TabMenuInput,
    TabMenuModel, TalentTreeView, TalentView,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::{Color, InputEvent, Key, Rect, UiDrawList, UiResources, UiSound};
use abyssal_xml::Element;

/// Game texts of the active language.
struct Texts(TextStore);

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
}

/// The tab menu of the submarine view.
pub struct TabMenuView {
    menu: TabMenu,
    texts: Texts,
    language: String,
    binding: String,
    hits: Vec<String>,
    escape: bool,
    model: TabMenuModel,
    trees: Vec<TalentTreeView>,
    resolve: Box<super::screen_effects::ContentResolve>,
    sizes: HashMap<PathBuf, Option<[f32; 2]>>,
    job_icons: HashMap<String, Option<Icon>>,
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
        let texts = Texts(TextStore::build(&content.text_files, &language));
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::new(content.styles.clone()),
            fonts: Arc::new(content.fonts.clone()),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let menu = TabMenu::new(resources, size)?;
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
            model: TabMenuModel::default(),
            trees: Vec::new(),
            resolve,
            sizes: HashMap::new(),
            job_icons: HashMap::new(),
        };
        view.trees = view.talent_trees(&content.talents);
        view.model.sub = main_sub(content, sub);
        Ok(view)
    }

    /// Talent trees with resolved names, descriptions and icons (D3: all
    /// locked).
    fn talent_trees(&mut self, talents: &TalentContent) -> Vec<TalentTreeView> {
        let mut out = Vec::new();
        for tree in &talents.trees {
            let has = |id: &str| talents.talent(id).is_some();
            let subtrees = tree
                .subtrees
                .iter()
                .map(|s| SubTreeView {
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
                                .map(|id| self.talent_view(talents, id))
                                .collect()
                        })
                        .collect(),
                })
                .collect();
            out.push(TalentTreeView {
                job: tree.job.clone(),
                subtrees,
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
        }
    }

    fn icon(&mut self, el: &Element) -> Option<Icon> {
        super::crew::sprite_icon(el, &*self.resolve, &mut self.sizes)
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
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

    /// The menu is open.
    pub fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    fn hit(&self, name: &str) -> bool {
        self.hits.iter().any(|h| h.eq_ignore_ascii_case(name))
    }

    /// One frame (§2.2): after the crew HUD (the global Escape chain has
    /// released a focused chat input by then).
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        sim: &Simulation,
        heads: &dyn Fn(EntityId) -> Option<(Arc<Path>, [f32; 4])>,
        text_focus: bool,
        paused: bool,
        hud_disabled: bool,
        button: bool,
        dt: f32,
    ) -> TabFrame {
        self.build_model(sim, heads);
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
        TabFrame {
            sounds: out.sounds,
            open: out.open,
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
        heads: &dyn Fn(EntityId) -> Option<(Arc<Path>, [f32; 4])>,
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
                head: heads(id).map(|(texture, source)| Icon {
                    texture,
                    source,
                    origin: [0.5, 0.5],
                }),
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
                // Experience and talents are phase 5 (character-info.md §14).
                experience: 0,
                talent_points: 0,
            });
        }
        self.model.mode = GameMode::Test;
        self.model.level_loaded = false;
        self.model.controlled = sim.controlled().map(|c| c.0);
        self.model.crew = members;
        self.model.trees.clone_from(&self.trees);
        self.model.language.clone_from(&self.language);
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
        let points = self
            .model
            .controlled
            .and_then(|c| self.model.member(c))
            .map_or(0, |m| m.talent_points);
        self.menu
            .draw_top_buttons(list, rects, selected, command_disabled, points);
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
