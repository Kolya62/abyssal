// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The management window of an outpost of the player's (Home & Harbor).

use abyssal_config::{ContentPackageList, StoredPackage};
use abyssal_content::prefabs::upgrades::ResourceCost;
use abyssal_ui::screens::harbor::{Block, Place, Planner as _, Tab};
use abyssal_world::campaign::round_state;

use super::*;

/// Content with the DLC switched on.
fn load_with_dlc(language: &str) -> crate::play::Content {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let settings = Settings {
        language: Some(language.to_owned()),
        content_packages: Some(ContentPackageList {
            regular: vec![StoredPackage {
                path: Some("DLC/Home & Harbor/filelist.xml".to_owned()),
                name: None,
            }],
            ..ContentPackageList::default()
        }),
        ..Settings::default()
    };
    crate::play::load_content(&install, &settings).expect("content")
}

impl Game {
    /// The outpost becomes the player's.
    fn own_it(&mut self) {
        self.round
            .sim
            .start_event("testoutpostownership")
            .expect("the DLC's event");
        let content = Arc::clone(&self.content);
        for _ in 0..40 {
            self.round.sim.tick();
            round_state::update(&mut self.round.view(), &content, DT);
        }
        self.services.harbor.screen.close();
    }

    /// The resources: what stands behind each, a recipe, the goods.
    fn resources(&mut self, what: &str, picture: &str) {
        let at = self.services.harbor.screen.tab_button(Tab::Resources);
        self.click(at.expect("a tab"));
        let all = self.services.harbor.model.stores.clone();
        assert!(all.list.len() > 5, "{what}: {:?}", all.list);
        assert_eq!(all.list.len(), all.behind.len());
        let goods: usize = all.shelves.iter().map(|s| s.goods.len()).sum();
        assert!(goods > 10, "{what}: {goods} kinds of goods");
        self.orderly(&format!("{what} resources"));
        let (mut makers, mut pictured) = (0, false);
        for b in all
            .behind
            .iter()
            .filter(|b| !b.stations.is_empty() || !b.others.is_empty())
        {
            makers += b.stations.len() + b.others.len();
            let at = self.services.harbor.screen.resource(&b.id).expect("a row");
            self.click(at);
            for at in self.services.harbor.screen.sections() {
                self.click(at);
            }
            self.orderly(&format!("{what} {}", b.id));
            if !pictured && !b.stations.is_empty() {
                pictured = true;
                self.picture(&format!("harbor-Resources-{picture}"));
            }
            let at = self.services.harbor.screen.resource(&b.id).expect("a row");
            self.click(at);
        }
        assert!(makers > 0, "{what}: nothing is made");
        for at in self.services.harbor.screen.shelves() {
            self.click(at);
        }
        self.orderly(&format!("{what} goods"));
        self.picture(&format!("harbor-Goods-{picture}"));
    }

    /// The plan: looked at, a module bought and given up, one moved, a
    /// device looked at.
    fn building(&mut self, what: &str, picture: &str) {
        let at = self.services.harbor.screen.tab_button(Tab::Building);
        self.click(at.expect("a tab"));
        let began = std::time::Instant::now();
        while self.services.harbor.gallery.busy() {
            assert!(began.elapsed().as_secs() < 120, "{what}: pictures");
            std::thread::sleep(std::time::Duration::from_millis(50));
            self.services.frame(&mut self.round.view(), DT);
        }
        self.look();
        let yard = self.services.harbor.model.yard.clone();
        let missing = yard.drawn.iter().filter(|d| d.portrait.is_none()).count();
        assert_eq!((yard.drawn.is_empty(), missing), (false, 0), "{what}");
        assert!(yard.drawn.iter().any(|d| d.gates.iter().any(|g| g.free)));
        let sales = || yard.kinds.iter().flat_map(|k| &k.sales);
        assert!(sales().count() > 10, "{what}");
        assert!(sales().all(|s| s.portrait.is_some()), "{what}");
        self.orderly(&format!("{what} plan"));
        self.picture(&format!("harbor-Plan-{picture}"));
        // Everything is known and paid for.
        let content = Arc::clone(&self.content);
        let data = &content.map.home_harbor;
        let mut view = self.round.view();
        let session = view.session.as_deref_mut().expect("a session");
        let mut p = session.home_harbor.take().expect("progress");
        let c = session.archive.session.campaign.as_mut().expect("campaign");
        for t in &data.technologies {
            p.unlock(data, c, t);
        }
        session.home_harbor = Some(p);
        self.materials();
        self.look();
        let new = self
            .fitting()
            .unwrap_or_else(|| panic!("{what}: nothing fits"));
        let (sale, place) = new;
        let (harbor, sh) = (&mut self.services.harbor, &self.services.shared);
        let at = harbor.screen.sale(&harbor.model, &sale, &sh.texts);
        self.click(at.expect("a module for sale"));
        self.orderly(&format!("{what} {sale}"));
        // Further away, so that all of it is in sight.
        let at = |g: &Self, place| {
            let h = &g.services.harbor;
            h.screen.in_plan(&h.model, place).expect("the plan")
        };
        let to = at(self, yard.drawn[0].place);
        self.point(to);
        self.services.event(&InputEvent::Wheel(-6.0));
        self.frames(40);
        let to = at(self, place);
        self.point(to);
        self.picture(&format!("harbor-Joining-{picture}"));
        let before = self.balance();
        self.click(to);
        self.look();
        let ordered = |g: &Self| {
            let yard = &g.services.harbor.model.yard;
            let d = yard
                .drawn
                .iter()
                .find(|d| matches!(d.what, Block::Ordered(_)));
            d.cloned()
        };
        let order = ordered(self).unwrap_or_else(|| panic!("{what}: {sale} is not ordered"));
        assert!(self.balance() <= before);
        assert!(order.portrait.is_some() && !order.about.progress.is_empty());
        let to = at(self, order.place);
        self.click(to);
        self.orderly(&format!("{what} an order"));
        self.picture(&format!("harbor-Ordered-{picture}"));
        let cancel = self.services.harbor.screen.take_back(order.what);
        self.click(cancel.expect("a button"));
        self.look();
        assert_eq!(ordered(self), None);
        assert_eq!(self.balance(), before);
        // Every module of the outpost is told about.
        for d in &yard.drawn {
            let to = at(self, d.place);
            self.click(to);
            self.orderly(&format!("{what} {}", d.about.name));
        }
        // A device.
        let mut all = yard.drawn.iter().flat_map(|d| &d.devices);
        if let Some(d) = all.find(|d| d.choices.len() > 1) {
            let to = at(self, d.place);
            self.click(to);
            self.orderly(&format!("{what} {}", d.name));
            self.picture(&format!("harbor-Device-{picture}"));
            for _ in 0..d.choices.len() {
                let (_, turn) = self.services.harbor.screen.exchange();
                self.click(*turn.first().expect("another one"));
                self.orderly(&format!("{what} {}", d.name));
            }
            let (exit, _) = self.services.harbor.screen.exchange();
            self.click(exit.expect("a way out"));
        }
        let at = self.services.harbor.screen.filter().expect("a filter");
        self.click(at);
        self.write("zz");
        self.write("z");
        self.frames(2);
        self.orderly(&format!("{what} filter"));
    }

    /// A catalog is taken into the hands and something is bought from it.
    #[allow(clippy::print_stderr)]
    fn furniture(&mut self, all: &crate::play::Content, language: &str) {
        let what = &format!("{language} {:?}", self.size);
        let picture = &format!("{language}-{}", self.size.0);
        let at = self.services.harbor.screen.tab_button(Tab::Building);
        self.click(at.expect("a tab"));
        self.look();
        let books = self.services.harbor.model.yard.catalogs.clone();
        assert_eq!(books.len(), 2, "{what}: {books:?}");
        assert!(books[0].open && !books[1].open, "{what}: {books:?}");
        assert!(books.iter().all(|b| !b.tooltip.contains('[')), "{books:?}");
        self.orderly(&format!("{what} catalogs"));
        self.picture(&format!("harbor-Books-{picture}"));
        let shut = self.services.harbor.screen.catalog(1);
        self.click(shut.expect("a button"));
        assert!(self.services.is_open(), "{what}: this one cannot be had");
        let at = self.services.harbor.screen.catalog(0);
        self.click(at.expect("a button"));
        self.frames(2);
        assert!(!self.services.is_open(), "{what}: the hands are needed");
        let sim = &self.round.sim;
        let me = sim.controlled().expect("somebody");
        let held = sim.inventories().expect("inventories").held_items(me);
        let c = held
            .iter()
            .find_map(|i| sim.catalog(*i))
            .expect("a catalog");
        let costs: Vec<ResourceCost> = c.offers.iter().flat_map(|o| o.costs.clone()).collect();
        self.give(&costs);

        let content = Arc::clone(&self.content);
        let mut machines =
            crate::view::machines::MachineView::new(all, &settings(language), self.size)
                .expect("machines");
        let size = self.size;
        let (w, h) = (size.0 as i32, size.1 as i32);
        let area = Rect::new(0, 61, w, h - 172);
        let frames = |g: &mut Self, m: &mut crate::view::machines::MachineView| {
            for _ in 0..3 {
                m.follow_catalog(&mut g.round.view(), 0.5);
                m.update(&mut g.round.sim, Some(me), &content.prefabs, area, 0.5);
            }
        };
        let press = |g: &mut Self, m: &mut crate::view::machines::MachineView| {
            let r = m.equipped_window().and_then(|w| w.next_purchase());
            let r = r.unwrap_or_else(|| panic!("{what}: nothing to press"));
            let at = [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32];
            m.event(&InputEvent::PointerMoved(at));
            m.update(&mut g.round.sim, Some(me), &content.prefabs, area, 0.02);
            m.click(at);
            m.update(&mut g.round.sim, Some(me), &content.prefabs, area, 0.02);
            m.release();
            frames(g, m);
        };
        let show = |m: &mut crate::view::machines::MachineView, name: &str| {
            let window = m.equipped_window().expect("a window");
            let problems = window.ui().text_problems();
            assert!(problems.is_empty(), "{what} {name}: {problems:?}");
            let mut list = UiDrawList::new(size);
            m.draw(&mut list);
            if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
                p.save(&list, &format!("catalog-{name}-{picture}"));
            }
        };
        let mut began = std::time::Instant::now();
        let mut took = || std::mem::replace(&mut began, std::time::Instant::now()).elapsed();
        machines.follow_catalog(&mut self.round.view(), 0.5);
        let looked = took();
        machines.update(&mut self.round.sim, Some(me), &content.prefabs, area, 0.5);
        let opened = took();
        frames(self, &mut machines);
        eprintln!(
            "{what}: looked in {looked:?}, opened in {opened:?}, then {:?}",
            took()
        );
        show(&mut machines, "Open");
        // The first one costs materials only.
        let left = |g: &mut Self| (g.balance(), g.round.sim.trade_items().len());
        let before = left(self);
        press(self, &mut machines);
        show(&mut machines, "Question");
        assert_eq!(left(self), before, "{what}: not yet");
        press(self, &mut machines);
        let after = left(self);
        assert!(after < before, "{what}: {before:?} -> {after:?}");
        let carried = self.round.sim.trade_items();
        let plan = carried
            .iter()
            .filter(|t| t.character == Some(me))
            .find(|t| self.round.sim.blueprint_of(t.id).is_some());
        assert!(plan.is_some(), "{what}: no blueprint");
        show(&mut machines, "Bought");
    }

    /// The people: a workstation is chosen and left, somebody joins the
    /// crew.
    fn people(&mut self, what: &str, picture: &str) {
        let at = self.services.harbor.screen.tab_button(Tab::Dwellers);
        self.click(at.expect("a tab"));
        self.look();
        let h = self.services.harbor.model.household.clone();
        assert!(h.residents.len() > 4 && !h.posts.is_empty(), "{what}");
        assert!(!h.rooms.is_empty() && h.posts.iter().all(|p| p.place[2] > 0.0));
        assert_eq!(h.crew.len(), h.crew_size.0, "{what}");
        self.orderly(&format!("{what} people"));
        let named = |p: &abyssal_ui::screens::crew_hiring::Person| !p.job.contains('.');
        assert!(h.residents.iter().all(|r| named(&r.person)), "{what}");
        // Somebody without a job may have no skill at all.
        let pictured = |r: &abyssal_ui::screens::harbor::Resident| {
            r.person.skill_icon.is_some() || r.person.skills.is_empty()
        };
        let bare = h.residents.iter().find(|r| !pictured(r));
        assert!(bare.is_none(), "{what}: no picture of a skill: {bare:?}");
        self.picture(&format!("harbor-People-{picture}"));
        let who = h.residents[0].id;
        let [row, post, _] = self.services.harbor.screen.resident(who);
        let row = row.expect("a row");
        self.point(Rect::new(row.x + 4, row.y, 60, row.h));
        self.orderly(&format!("{what} preview"));
        self.picture(&format!("harbor-Person-{picture}"));
        self.click(post.expect("a button"));
        self.orderly(&format!("{what} workstations"));
        let station = h.posts[0].id;
        let at = self
            .services
            .harbor
            .screen
            .assign_button(who, Some(station));
        let at = at.expect("a button");
        self.click(at);
        self.look();
        self.orderly(&format!("{what} a workstation"));
        self.picture(&format!("harbor-Posting-{picture}"));
        let now = |g: &Self| {
            let all = &g.services.harbor.model.household.residents;
            let r = all.iter().find(|r| r.id == who);
            r.map(|r| r.station.as_ref().map(|s| s.0))
        };
        assert_eq!(now(self), Some(Some(station)));
        // The overview does not miss anybody there any more.
        let missing = |g: &Self, name: &str| {
            let all = &g.services.harbor.model.overview.alerts;
            let of_post = format!("‖{name}‖");
            all.iter().any(|(_, text)| text.contains(&of_post))
        };
        assert!(!missing(self, &h.posts[0].name), "{what}");
        assert!(
            h.posts.len() < 2 || missing(self, &h.posts[1].name),
            "{what}"
        );
        // Another for the same place: asked first when it is full.
        let at = self.services.harbor.screen.leave_posting();
        self.click(at.expect("a way out"));
        self.picture(&format!("harbor-Worker-{picture}"));
        if h.posts[0].places == 1 {
            let other = h.residents[1].id;
            let [_, post, _] = self.services.harbor.screen.resident(other);
            self.click(post.expect("a button"));
            let at = self
                .services
                .harbor
                .screen
                .assign_button(other, Some(station));
            self.click(at.expect("a button"));
            self.orderly(&format!("{what} full"));
            self.picture(&format!("harbor-Full-{picture}"));
            assert_eq!(now(self), Some(Some(station)));
            let yes = self.services.harbor.screen.first_answer();
            self.click(yes.expect("a question"));
            self.look();
            assert_eq!(now(self), Some(None));
            let at = self.services.harbor.screen.leave_posting();
            self.click(at.expect("a way out"));
        }
        let [_, _, joins] = self.services.harbor.screen.resident(who);
        self.click(joins.expect("a button"));
        self.orderly(&format!("{what} joins"));
        let yes = self.services.harbor.screen.first_answer();
        self.click(yes.expect("a question"));
        self.look();
        assert_eq!(now(self), None, "{what}: still lives there");
        let crew = &self.services.harbor.model.household.crew;
        assert_eq!(crew.len(), h.crew.len() + 1);
        self.orderly(&format!("{what} a new member"));
        self.picture(&format!("harbor-Joined-{picture}"));
    }

    /// The window is made anew.
    fn look(&mut self) {
        self.services.frame(&mut self.round.view(), 10.0);
        self.frames(2);
    }

    /// Enough of every material in the submarine.
    fn materials(&mut self) {
        let content = Arc::clone(&self.content);
        let sold = content.map.home_harbor.modules.iter().filter(|m| m.sold);
        let costs: Vec<ResourceCost> = sold.flat_map(|m| m.costs.clone()).collect();
        self.give(&costs);
    }

    /// Enough for each of these costs in the submarine.
    fn give(&mut self, costs: &[ResourceCost]) {
        let content = Arc::clone(&self.content);
        let sub = self.round.info.main_sub;
        let inside = { self.round.records.submarines[sub].entities.iter() }
            .find(|e| matches!(e.kind, abyssal_sim::EntityKind::Hull(_)))
            .map(|e| e.rect.center())
            .expect("a hull");
        let origin = self.round.sim.physics().submarine_world_position(sub);
        let origin = origin.expect("a submarine");
        let at = [inside[0] + origin[0], inside[1] + origin[1]];
        let mut wanted: Vec<(String, i32)> = Vec::new();
        for c in costs {
            let of = |i: &&Arc<abyssal_content::prefabs::ItemPrefab>| {
                let prefabs = &content.prefabs;
                abyssal_world::services::refit::is_material(prefabs, c, &i.identifier)
            };
            let item = content.prefabs.items.iter().find(of).expect("a material");
            match wanted.iter_mut().find(|(i, _)| *i == item.identifier) {
                Some((_, n)) => *n = (*n).max(c.amount),
                None => wanted.push((item.identifier.clone(), c.amount)),
            }
        }
        for (item, n) in wanted {
            for _ in 0..n {
                let made = self.round.sim.spawn_item_at(&item, at, Some(sub));
                made.expect("an item");
            }
        }
    }

    /// A module that can be bought and where it fits.
    fn fitting(&self) -> Option<(String, Place)> {
        let harbor = &self.services.harbor;
        let site = harbor_yard::Site {
            plan: harbor.plan.as_ref(),
            content: Some(&self.content),
            gallery: &harbor.gallery,
            texts: &self.services.shared.texts,
        };
        let yard = &harbor.model.yard;
        let gates = yard.drawn.iter().flat_map(|d| &d.gates).filter(|g| g.free);
        let sales = || yard.kinds.iter().flat_map(|k| &k.sales).filter(|s| s.open);
        for g in gates {
            for s in sales() {
                for (k, o) in s.openings.iter().enumerate() {
                    if o.2 != g.edge.opposite() {
                        continue;
                    }
                    if let Some((place, Ok(()))) = site.place(&s.id, g.gap, k, 0.0) {
                        return Some((s.id.clone(), place));
                    }
                }
            }
        }
        None
    }

    fn orderly(&self, what: &str) {
        let problems = self.services.harbor.screen.layout_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_managed() {
    managed("English");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_managed_in_russian() {
    managed("Russian");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_managed_in_german() {
    managed("German");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_built() {
    built("English");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_built_in_russian() {
    built("Russian");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_built_in_german() {
    built("German");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_peopled() {
    alone("English", Game::people);
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_peopled_in_russian() {
    alone("Russian", Game::people);
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_outpost_is_peopled_in_german() {
    alone("German", Game::people);
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_map_tells_about_the_outpost() {
    mapped("English");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_map_tells_about_the_outpost_in_russian() {
    mapped("Russian");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_map_tells_about_the_outpost_in_german() {
    mapped("German");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn furniture_is_bought() {
    furnished("English");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn furniture_is_bought_in_russian() {
    furnished("Russian");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn furniture_is_bought_in_german() {
    furnished("German");
}

/// The box of an outpost on the campaign map, and its log.
fn mapped(language: &str) {
    use crate::view::campaign::CampaignHud;
    let content = &load_with_dlc(language);
    let one = |size: (u32, u32)| {
        let what = format!("{language} {size:?}");
        let dir = Folder::new(&format!("mapped-{language}-{}", size.0));
        let mut g = Game::new(content, &dir, language, size, 1000);
        g.own_it();
        // Somebody moves out: a line for the log.
        let rc = Arc::clone(&g.content);
        let who = g.round.campaign.dwellers[0].character;
        abyssal_world::home_harbor::people::to_crew(&mut g.round.view(), &rc, who).expect("moved");
        let mut hud = CampaignHud::new(content, &settings(language), size).expect("hud");
        hud.open_map();
        let frames = |g: &mut Game, hud: &mut CampaignHud, n: usize| {
            for _ in 0..n {
                if let Some(at) = hud.looked_at() {
                    let told = g.services.on_map(&g.round.view(), at);
                    hud.tell_outpost(at, told);
                }
                hud.frame(&mut g.round.view(), DT, true, false, true);
                hud.draw(&mut UiDrawList::new(size));
            }
        };
        let picture = |hud: &mut CampaignHud, name: &str| {
            if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
                let mut list = UiDrawList::new(size);
                hud.draw(&mut list);
                p.save(&list, &format!("harbor-{name}-{language}-{}", size.0));
            }
        };
        frames(&mut g, &mut hud, 120);
        let here = { g.round.session.as_ref() }.and_then(|s| s.map.current_location);
        let here = here.expect("a location");
        let told = g
            .services
            .on_map(&g.round.view(), here)
            .expect("an outpost");
        assert!(told.owned && told.gauges.len() > 4, "{what}: {told:#?}");
        assert!(!told.log.is_empty(), "{what}");
        let (map, model) = hud.map_parts();
        let at = map.location_on_screen(model, here).expect("on the map");
        frames(&mut g, &mut hud, 30);
        hud.event(&InputEvent::PointerMoved(at));
        frames(&mut g, &mut hud, 45);
        let (map, _) = hud.map_parts();
        assert_eq!(map.information(), Some(here), "{what}");
        let (button, log, problems) = map.information_parts();
        assert!(
            problems.is_empty() && log.is_none(),
            "{what}: {problems:#?}"
        );
        picture(&mut hud, "Map");
        let [x, y] = button.expect("a button").center();
        hud.event(&InputEvent::PointerMoved([x as f32, y as f32]));
        frames(&mut g, &mut hud, 3);
        for pressed in [true, false] {
            let button = MouseButton::Left;
            hud.event(&InputEvent::Button { button, pressed });
            frames(&mut g, &mut hud, 2);
        }
        let (_, log, problems) = hud.map_parts().0.information_parts();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
        let log = log.expect("the log");
        assert!(
            log.x >= 0 && log.right() <= size.0 as i32,
            "{what}: {log:?}"
        );
        assert!(
            log.y >= 0 && log.bottom() <= size.1 as i32,
            "{what}: {log:?}"
        );
        picture(&mut hud, "MapLog");
    };
    std::thread::scope(|s| SIZES.map(|size| s.spawn(move || one(size))).map(drop));
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn a_shortcut_is_taken_on_the_map() {
    crossed("English");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn a_shortcut_is_taken_on_the_map_in_russian() {
    crossed("Russian");
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn a_shortcut_is_taken_on_the_map_in_german() {
    crossed("German");
}

/// The marks of the shortcuts on the map, their list, and the way through.
fn crossed(language: &str) {
    use crate::view::campaign::CampaignHud;
    let content = &load_with_dlc(language);
    let one = |size: (u32, u32)| {
        let what = format!("{language} {size:?}");
        let dir = Folder::new(&format!("crossed-{language}-{}", size.0));
        let mut g = Game::new(content, &dir, language, size, 1000);
        g.own_it();
        let mut hud = CampaignHud::new(content, &settings(language), size).expect("hud");
        let frames = |g: &mut Game, hud: &mut CampaignHud, n: usize| {
            let mut out = None;
            for _ in 0..n {
                let done = hud.frame(&mut g.round.view(), DT, true, false, true);
                out = out.or(done.1);
                hud.draw(&mut UiDrawList::new(size));
            }
            out
        };
        let click = |g: &mut Game, hud: &mut CampaignHud, at: [f32; 2]| {
            hud.event(&InputEvent::PointerMoved(at));
            let mut out = frames(g, hud, 3);
            for pressed in [true, false] {
                let button = MouseButton::Left;
                hud.event(&InputEvent::Button { button, pressed });
                out = out.or(frames(g, hud, 2));
            }
            out
        };
        let picture = |hud: &mut CampaignHud, name: &str| {
            let problems = hud.map_parts().0.layout_problems();
            assert!(problems.is_empty(), "{what} {name}: {problems:#?}");
            if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
                let mut list = UiDrawList::new(size);
                hud.draw(&mut list);
                p.save(&list, &format!("harbor-{name}-{language}-{}", size.0));
            }
        };
        // Shut as long as the story has not opened them.
        hud.open_map();
        frames(&mut g, &mut hud, 90);
        assert!(hud.map_parts().1.shortcuts.is_none(), "{what}");
        let rc = Arc::clone(&g.content);
        let session = g.round.session.as_mut().expect("a session");
        let p = session.home_harbor.as_mut().expect("progress");
        p.shortcuts_open = true;
        let map = &mut session.map;
        let here = map.current_location.expect("a location");
        let outposts: Vec<usize> = (0..map.locations.len())
            .filter(|i| {
                let l = &map.locations[*i];
                let ty = rc.map.location_type(&l.location_type);
                l.outpost.is_some() && ty.is_some_and(|t| t.has_outpost)
            })
            .collect();
        let from = map.locations[here].position;
        let far = |i: &usize| {
            let p = map.locations[*i].position;
            ((p[0] - from[0]).hypot(p[1] - from[1]) * 10.0) as i64
        };
        let mut others: Vec<usize> = outposts.into_iter().filter(|i| *i != here).collect();
        others.sort_by_key(far);
        others.truncate(9);
        for i in others.iter().chain([&here]) {
            let o = map.locations[*i].outpost.as_mut().expect("an outpost");
            o.has_shortcut = true;
            map.discover(*i);
            if !map.visited.contains(i) {
                map.visited.push(*i);
            }
        }
        let mut hud = CampaignHud::new(content, &settings(language), size).expect("hud");
        hud.open_map();
        frames(&mut g, &mut hud, 90);
        let (map, model) = hud.map_parts();
        let ways = model.shortcuts.clone().expect("a shortcut here");
        assert_eq!(ways.len(), others.len(), "{what}: {ways:?}");
        let at = map.shortcut_on_screen(model, here).expect("a mark");
        click(&mut g, &mut hud, at);
        frames(&mut g, &mut hud, 60);
        let to = ways[2].to;
        let [row, go, _] = { hud.map_parts().0.shortcut_list(to) }.expect("the list");
        picture(&mut hud, "Shortcuts");
        let middle = |r: Option<Rect>| {
            let [x, y] = r.expect("a part").center();
            [x as f32, y as f32]
        };
        assert!(
            click(&mut g, &mut hud, middle(go)).is_none(),
            "{what}: where to?"
        );
        click(&mut g, &mut hud, middle(row));
        frames(&mut g, &mut hud, 60);
        picture(&mut hud, "Shortcut");
        let action = click(&mut g, &mut hud, middle(go));
        assert!(action.is_some(), "{what}: the round ends");
        assert_eq!(g.round.campaign.teleport_to, Some(to), "{what}");
    };
    std::thread::scope(|s| SIZES.map(|size| s.spawn(move || one(size))).map(drop));
}

fn built(language: &str) {
    alone(language, Game::building);
}

/// One tab in both sizes at once.
fn alone(language: &str, look: fn(&mut Game, &str, &str)) {
    opened(language, &|g, _, what, picture| look(g, what, picture));
}

/// A catalog is had from the window.
fn furnished(language: &str) {
    opened(language, &|g, content, _, _| g.furniture(content, language));
}

type Look<'a> = &'a (dyn Fn(&mut Game, &crate::play::Content, &str, &str) + Sync);

/// The open window in both sizes at once.
fn opened(language: &str, look: Look<'_>) {
    let content = &load_with_dlc(language);
    let one = |size: (u32, u32)| {
        let what = format!("{language} {size:?}");
        let dir = Folder::new(&format!("yard-{language}-{}-{look:p}", size.0));
        let mut g = Game::new(content, &dir, language, size, 1_999_999_999);
        g.own_it();
        let last = Rect::new(120, 12, 40, 40);
        g.services.frame(&mut g.round.view(), 10.0);
        let door = g.services.place_door(&[last]).expect("a place");
        g.click(door);
        assert!(g.services.is_open());
        look(&mut g, content, &what, &format!("{language}-{}", size.0));
    };
    std::thread::scope(|s| SIZES.map(|size| s.spawn(move || one(size))).map(drop));
}

#[allow(clippy::print_stderr)]
fn managed(language: &str) {
    let content = load_with_dlc(language);
    {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let dir = Folder::new(&format!("harbor-{language}-{}", size.0));
            let mut g = Game::new(&content, &dir, language, size, 1_999_999_999);
            g.own_it();
            // The button beside the others opens the window.
            let last = Rect::new(120, 12, 40, 40);
            g.services.frame(&mut g.round.view(), 10.0);
            let door = g.services.place_door(&[last]).expect("a place");
            assert!(door.x >= last.right() && door.w > 0, "{door:?}");
            assert!(!g.services.is_open());
            let [x, y] = door.center();
            g.services
                .event(&InputEvent::PointerMoved([x as f32, y as f32]));
            let press = InputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
            };
            assert!(g.services.event(&press));
            g.services.frame(&mut g.round.view(), DT);
            assert!(g.services.is_open());
            g.frames(3);
            g.orderly(&what);
            g.picture(&format!("harbor-{language}-{}", size.0));
            let m = &g.services.harbor.model;
            eprintln!("{what}: {:?}\n{:#?}", m.meters, m.overview.alerts);
            assert!(m.at_home && m.money.is_some());
            assert_eq!(m.overview.resources.len(), 4);
            assert!(!m.overview.alerts.is_empty());
            for tab in [Tab::Building, Tab::Research, Tab::Overview] {
                let at = g.services.harbor.screen.tab_button(tab).expect("a tab");
                g.click(at);
                assert_eq!(g.services.harbor.screen.tab(), tab);
                g.orderly(&format!("{what} {tab:?}"));
                g.picture(&format!("harbor-{tab:?}-{language}-{}", size.0));
            }
            g.resources(&what, &format!("{language}-{}", size.0));
            // The terminal of the administration opens it too.
            g.services.close();
            let sub = g.round.level.start_outpost.expect("an outpost");
            let terminal = { g.round.sim.trade_items().into_iter() }
                .filter(|i| i.sub == Some(sub))
                .find(|i| {
                    has_part(
                        &g.round.view(),
                        &g.content,
                        i.id,
                        "OutpostManagementComponent",
                    )
                })
                .expect("a terminal");
            let at = g
                .round
                .sim
                .item_world_position(terminal.id)
                .expect("a place");
            let me = g.me();
            g.round.sim.teleport_character(me, at);
            assert!(g.round.sim.select_item(me, Some(terminal.id)), "{what}");
            g.frames(2);
            assert!(g.services.harbor.screen.is_open(), "{what}: the terminal");
            assert_eq!(g.services.harbor.screen.tab(), Tab::Building);
            g.services.close();
            g.frames(3);
            let used = g.round.sim.interaction(me).and_then(|i| i.selected);
            assert_eq!(used, None, "{what}");
            let mut view = g.round.view();
            g.services.manage(Tab::Overview, &mut view);
            g.frames(2);
            // A technology is looked at and researched.
            let at = g.services.harbor.screen.tab_button(Tab::Research);
            g.click(at.expect("a tab"));
            let open = { g.services.harbor.model.tree.cards.iter() }
                .find(|c| c.stage == abyssal_ui::screens::harbor::Stage::Blocked)
                .map(|c| c.id.clone())
                .expect("a technology");
            let at = g.services.harbor.screen.card(&open).expect("a card");
            g.click(at);
            g.orderly(&format!("{what} {open}"));
            g.picture(&format!("harbor-card-{language}-{}", size.0));
            // A new name.
            let [pen, end] = g.services.harbor.screen.buttons();
            assert!(end.is_some());
            g.click(pen.expect("a pen"));
            for _ in 0..40 {
                g.services.event(&InputEvent::Key {
                    key: abyssal_ui::Key::Backspace,
                    pressed: true,
                    code: None,
                    repeat: false,
                });
            }
            g.write("Port Abyssal");
            g.orderly(&format!("{what} name"));
            g.picture(&format!("harbor-name-{language}-{}", size.0));
            g.services.event(&InputEvent::Key {
                key: abyssal_ui::Key::Enter,
                pressed: true,
                code: None,
                repeat: false,
            });
            g.frames(3);
            assert_eq!(g.services.harbor.model.title, "Port Abyssal");
        }
    }
}
