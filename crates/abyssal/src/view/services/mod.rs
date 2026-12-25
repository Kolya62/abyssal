// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The windows of the outpost services besides the store, as the game
//! screen sees them: at most one is open; it has the mouse and the
//! keyboard and draws the cursor, while the round goes on behind it.
//!
//! Rules: `docs/specs/campaign-ui/README.md` S1; `docs/specs/npc-interactions.md`
//! §4.2, §5.2, §5.3.

mod clinic;
mod harbor;
mod harbor_people;
mod harbor_research;
mod harbor_stores;
mod harbor_yard;
mod hiring;
mod shipyard;
#[cfg(test)]
mod tests;
mod upgrades;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::prefabs::sprite::SpriteDef;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::EntityId;
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_ui::MouseButton;
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::screens::crew_hiring::HiringScreen;
use abyssal_ui::screens::harbor::{HarborScreen, Tab as HarborTab};
use abyssal_ui::screens::medical_clinic::ClinicScreen;
use abyssal_ui::screens::new_game::CrewArt;
use abyssal_ui::screens::service_window::Funds;
use abyssal_ui::screens::shipyard::ShipyardScreen;
use abyssal_ui::screens::upgrade_store::RefitScreen;
use abyssal_ui::{Color, InputEvent, State, StyleRegistry, UiDrawList, UiResources, UiSound};
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_xml::Element;

use super::store::Texts;

/// What every window needs of the content.
struct Shared {
    texts: Texts,
    art: Option<Arc<CrewArt>>,
    resolve: Box<super::screen_effects::ContentResolve>,
    sizes: HashMap<std::path::PathBuf, Option<[f32; 2]>>,
    icons: HashMap<String, Option<Icon>>,
    /// The game's folder.
    root: Arc<std::path::Path>,
    styles: Arc<StyleRegistry>,
    language: String,
}

impl Shared {
    /// The sprite of an element, remembered under `key`.
    fn icon(&mut self, key: &str, el: &Element) -> Option<Icon> {
        if let Some(known) = self.icons.get(key) {
            return known.clone();
        }
        let icon = super::crew::sprite_icon(el, &*self.resolve, &mut self.sizes);
        self.icons.insert(key.to_owned(), icon.clone());
        icon
    }

    /// The picture of a skill with its colour: that of the job the skill
    /// belongs to, else a style of its own (mods). A style without a colour
    /// leaves it to `color`.
    fn skill_icon(
        &mut self,
        content: &RoundContent,
        skill: &str,
        color: Option<Color>,
    ) -> Option<(Icon, Color)> {
        let styles = Arc::clone(&self.styles);
        let style = styles.style(&format!("SkillIcon.{skill}"));
        let own = style.map(|s| s.color).filter(|c| c.a > 0);
        let jobs = &content.crew.jobs;
        if let Some(job) = hiring::icon_job(skill).and_then(|j| jobs.get(j)) {
            let icon = self.icon(&format!("job {}", job.identifier), &job.icon.clone()?)?;
            let [r, g, b, a] = job.ui_color;
            let color = own.or(color).unwrap_or(Color::rgba(r, g, b, a));
            return Some((icon, color));
        }
        let sprite = &style?.sprites_for(State::None).next()?.sprite;
        let (texture, source) = sprite.for_language(&self.language);
        let [x, y, w, h] = source?.map(|v| v as f32);
        let icon = Icon {
            texture: Arc::clone(texture?),
            source: [x, y, w, h],
            origin: [0.5, 0.5],
        };
        Some((icon, own.or(color).unwrap_or(Color::WHITE)))
    }

    /// A sprite of a prefab.
    fn sprite(&mut self, sprite: &SpriteDef) -> Option<Icon> {
        let texture = match &sprite.texture {
            Some(t) => Arc::clone(t),
            None => Arc::from((self.resolve)(&sprite.texture_raw)?.as_path()),
        };
        let [x, y, mut w, mut h] = sprite.source;
        if w <= 0.0 || h <= 0.0 {
            let size = *self.sizes.entry(texture.to_path_buf()).or_insert_with(|| {
                let (w, h) = image::image_dimensions(&*texture).ok()?;
                Some([w as f32, h as f32])
            });
            let [tw, th] = size?;
            w = if w <= 0.0 { tw } else { w };
            h = if h <= 0.0 { th } else { h };
        }
        Some(Icon {
            texture,
            source: [x, y, w, h],
            origin: sprite.origin,
        })
    }
}

/// An item has a component of this name.
fn has_part(view: &RoundView<'_>, content: &RoundContent, item: EntityId, name: &str) -> bool {
    let drawn = view.sim.item_draw_state(item);
    let prefab = drawn.and_then(|d| content.prefabs.items.get(d.prefab));
    prefab.is_some_and(|p| {
        let mut all = p.components.iter();
        all.any(|c| c.name.eq_ignore_ascii_case(name))
    })
}

/// The first NPC of a service says a line, at most once per `interval`
/// seconds (`README.md` S1).
fn npc_says(view: &mut RoundView<'_>, kind: InteractionType, line: &str, interval: f32) {
    let npc = view.sim.npc_views().into_iter().find(|v| v.kind == kind);
    if let Some(npc) = npc {
        abyssal_sim::sim::ai::say(view.sim.world_mut(), npc.id, line, &[], 0.0, interval);
    }
}

/// The current location's name.
fn location_name(view: &RoundView<'_>) -> String {
    view.session
        .as_deref()
        .and_then(|s| s.map.locations.get(s.map.current_location?))
        .map_or_else(String::new, |l| l.display_name.clone())
}

/// Whose money the player can spend.
pub(super) fn funds(view: &RoundView<'_>) -> Funds {
    use abyssal_world::campaign::money;
    let bank = view.campaign.actor.filter(|a| a.bank);
    Funds {
        wallet: money::own(view),
        bank: bank.map(|_| money::bank(view)),
    }
}

/// The service windows.
pub struct Services {
    shared: Shared,
    hiring: hiring::HiringView,
    clinic: clinic::ClinicView,
    upgrades: upgrades::UpgradesView,
    shipyard: shipyard::ShipyardView,
    harbor: harbor::HarborView,
    /// Sounds of the next frame.
    sounds: Vec<UiSound>,
    /// The button of the management window was clicked.
    manage: bool,
}

impl Services {
    /// The closed windows of a round.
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
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language: language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let root = content.install_root.clone();
        let folder: Arc<std::path::Path> = Arc::from(root.as_path());
        let styles = Arc::clone(&res.styles);
        let resolver = CaseInsensitiveResolver::new();
        let art = content.new_game.art.clone();
        Ok(Self {
            hiring: hiring::HiringView::new(HiringScreen::new(res.clone(), size, art.clone())?),
            clinic: clinic::ClinicView::new(ClinicScreen::new(res.clone(), size, art.clone())?),
            upgrades: upgrades::UpgradesView::new(RefitScreen::new(res.clone(), size)?),
            shipyard: shipyard::ShipyardView::new(
                ShipyardScreen::new(res.clone(), size)?,
                content.new_game.subs.clone(),
                Arc::clone(&content.campaign_map),
            ),
            harbor: harbor::HarborView::new(HarborScreen::new(res, size, art.clone())?),
            sounds: Vec::new(),
            manage: false,
            shared: Shared {
                texts: Texts(content.texts.store(&language)),
                art,
                resolve: Box::new(move |raw: &str| {
                    resolver.resolve(&root.join(raw)).map(|r| r.path)
                }),
                sizes: HashMap::default(),
                icons: HashMap::default(),
                root: folder,
                styles,
                language,
            },
        })
    }

    /// Opens the window of a service; false when there is none for it.
    pub fn open(&mut self, kind: InteractionType, view: &mut RoundView<'_>) -> bool {
        self.close();
        match kind {
            InteractionType::Crew => self.hiring.open(view, &mut self.shared),
            InteractionType::MedicalClinic => self.clinic.open(view, &mut self.shared),
            // The submarine that is about to go is not worked on.
            InteractionType::Upgrade if !abyssal_world::services::refit::can_refit(view) => {
                npc_says(view, kind, "Dialog.CantUpgrade", 10.0);
                self.sounds.push(UiSound::PickItemFail);
            }
            InteractionType::Upgrade => self.upgrades.open(view, &mut self.shared),
            InteractionType::PurchaseSub => self.shipyard.open(view, None, &self.shared),
            _ => return false,
        }
        true
    }

    /// Opens the hiring window for a player who has to find somebody to go on
    /// as, wherever they look (`net-campaign.md` §14.5).
    pub fn find_character(&mut self, view: &mut RoundView<'_>) {
        if self.open(InteractionType::Crew, view) {
            self.hiring.from_afar = true;
        }
    }

    /// The members of the crew one can go on as after permanent death, as the
    /// hiring window would show them.
    pub fn bots_to_be(
        &mut self,
        view: &RoundView<'_>,
    ) -> Vec<abyssal_ui::screens::crew_hiring::Person> {
        view.campaign
            .content
            .clone()
            .map_or_else(Vec::new, |c| hiring::bots_to_be(view, &c, &mut self.shared))
    }

    /// What the campaign map tells about the economy of a location.
    pub fn on_map(
        &mut self,
        view: &RoundView<'_>,
        location: usize,
    ) -> Option<abyssal_ui::screens::campaign_map::OutpostModel> {
        harbor::on_map(view, location, &mut self.shared)
    }

    /// Opens the management window of the player's outposts.
    pub fn manage(&mut self, tab: HarborTab, view: &mut RoundView<'_>) {
        self.close();
        self.harbor.open(tab, view, &mut self.shared);
    }

    /// Places the button of the management window right of the others in
    /// the top left corner; returns the last of them all.
    pub fn place_door(&mut self, buttons: &[abyssal_ui::Rect]) -> Option<abyssal_ui::Rect> {
        let shown = || buttons.iter().filter(|b| b.w > 0);
        let last = shown().next_back().copied()?;
        let before = shown().nth_back(1);
        let gap = before.map_or(last.h / 10, |b| (last.x - b.right()).max(0));
        let offered = self.harbor.offered;
        let door = self.harbor.screen.place_door(last, gap, offered);
        door.or(Some(last))
    }

    /// Draws that button.
    pub fn draw_door(&mut self, list: &mut UiDrawList) {
        self.harbor.draw_door(list, &self.shared);
    }

    /// See [`harbor::HarborView::take_reload`].
    pub fn take_reload(&mut self) -> bool {
        self.harbor.take_reload()
    }

    /// Closes whatever is open.
    pub fn close(&mut self) {
        self.hiring.screen.close();
        self.clinic.screen.close();
        self.upgrades.screen.close();
        self.shipyard.screen.close();
        self.harbor.screen.close();
    }

    /// The open window whose desk a server wants the player to stand at
    /// (`net-campaign.md` §4.2).
    pub fn desk(&self) -> Option<InteractionType> {
        if self.hiring.screen.is_open() {
            (!self.hiring.from_afar).then_some(InteractionType::Crew)
        } else if self.upgrades.screen.is_open() {
            Some(InteractionType::Upgrade)
        } else {
            None
        }
    }

    /// A window is open: it has the mouse and draws the cursor.
    pub fn is_open(&self) -> bool {
        self.hiring.screen.is_open()
            || self.clinic.screen.is_open()
            || self.upgrades.screen.is_open()
            || self.shipyard.screen.is_open()
            || self.harbor.screen.is_open()
    }

    /// Follows the pointer and the window size, and feeds the open window.
    /// Returns whether the event stops here: releases go on to the world,
    /// so that nothing stays held there.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        self.hiring.screen.event(ev);
        self.clinic.screen.event(ev);
        self.upgrades.screen.event(ev);
        self.shipyard.screen.event(ev);
        self.harbor.screen.event(ev);
        let press = InputEvent::Button {
            button: MouseButton::Left,
            pressed: true,
        };
        if *ev == press && self.harbor.screen.at_door() {
            self.manage = true;
            return true;
        }
        self.is_open()
            && matches!(
                ev,
                InputEvent::PointerMoved(_)
                    | InputEvent::Wheel(_)
                    | InputEvent::Text(_)
                    | InputEvent::Button { pressed: true, .. }
                    | InputEvent::Key { pressed: true, .. }
            )
    }

    /// One frame; returns the sounds to play.
    pub fn frame(&mut self, view: &mut RoundView<'_>, dt: f32) -> Vec<UiSound> {
        if std::mem::take(&mut self.manage) {
            let tab = harbor::HarborView::first_tab(view);
            self.sounds.push(UiSound::Select);
            self.manage(tab, view);
        }
        if self.harbor.follow_terminal(view) {
            self.manage(HarborTab::Building, view);
        }
        self.harbor.look(view, dt, &mut self.shared);
        let mut sounds = std::mem::take(&mut self.sounds);
        sounds.extend(self.hiring.frame(view, dt, &mut self.shared));
        sounds.extend(self.clinic.frame(view, dt, &mut self.shared));
        sounds.extend(self.upgrades.frame(view, dt, &mut self.shared));
        sounds.extend(self.shipyard.frame(view, dt, &mut self.shared));
        sounds.extend(self.harbor.frame(view, dt, &mut self.shared));
        sounds
    }

    /// Draws the open window and its cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.hiring.screen.draw(list);
        self.clinic.screen.draw(list);
        self.upgrades.screen.draw(list, &self.upgrades.model);
        self.shipyard.screen.draw(list);
        self.harbor.screen.draw(list);
    }
}
