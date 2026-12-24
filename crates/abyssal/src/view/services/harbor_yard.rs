// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The plan of the outpost for the management window: its modules, what is
//! for sale, where there is room, and pictures of the modules.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §5.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::home_harbor::Catalog;
use abyssal_content::home_harbor::economy::Kind as Counts;
use abyssal_content::home_harbor::modules::{Module, ModulePlan};
use abyssal_content::home_harbor::research::is_secret;
use abyssal_content::outposts::modules::{Sides, SubFile};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::upgrades::ResourceCost;
use abyssal_core::collections::HashMap;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_sim::outpost::geometry::BRect;
use abyssal_sim::{EntityId, EntityKind, World};
use abyssal_ui::screens::harbor::{
    About, Block, Book, Device, Drawn, Edge, Gate, Kind, Material, Place, Planner, Portrait, Sale,
    Swap, Yard,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::store::currency;
use abyssal_ui::{Color, UiImage};
use abyssal_world::home_harbor::catalogs::{self, Locked};
use abyssal_world::home_harbor::orders::{self, MOST_MODULES};
use abyssal_world::home_harbor::plan::{self, NoRoom, Plan, What};
use abyssal_world::home_harbor::progress::Facts;
use abyssal_world::home_harbor::shop::{self, Kept};
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::refit;

use super::Shared;
use super::harbor::{At, module_name, name_of, technology_name};
use super::harbor_stores::{item_name, picture};

/// The longest side of a module's picture in pixels.
const PICTURE: f32 = 512.0;
/// Pictures of modules have ids of their own (`UiImage::id`).
const FIRST_IMAGE: u64 = 1 << 62;

/// A rectangle of the outpost, y up, for the window.
pub(super) fn flat(r: &BRect) -> Place {
    [r.x as f32, -(r.y + r.h) as f32, r.w as f32, r.h as f32]
}

fn middle(p: Place) -> [f32; 2] {
    [p[0] + p[2] / 2.0, p[1] + p[3] / 2.0]
}

fn edge(s: Sides) -> Edge {
    match s {
        Sides::LEFT => Edge::Left,
        Sides::RIGHT => Edge::Right,
        Sides::TOP => Edge::Top,
        _ => Edge::Bottom,
    }
}

fn block(w: What) -> Option<Block> {
    match w {
        What::Placed(i) => Some(Block::Placed(i)),
        What::Ordered(k) => Some(Block::Ordered(k)),
        What::New => None,
    }
}

pub(super) fn what(b: Block) -> What {
    match b {
        Block::Placed(i) => What::Placed(i),
        Block::Ordered(k) => What::Ordered(k),
    }
}

// ---- pictures --------------------------------------------------------------------------------

type Made = (String, Option<Portrait>);

/// Pictures of modules, made in the background when they are first needed.
#[derive(Default)]
pub(super) struct Gallery {
    /// Plans of modules by their files: reading one takes a while.
    plans: HashMap<String, Option<Arc<ModulePlan>>>,
    /// What files say about themselves.
    descriptions: HashMap<String, Option<String>>,
    prices: HashMap<String, i32>,
    /// What is in them, for the panel.
    features: HashMap<String, Vec<(String, String)>>,
    /// The devices of the outpost that can be exchanged, and their modules.
    devices: Vec<(EntityId, usize)>,
    /// The items that count for a material, by what the material asks for.
    counting: HashMap<Vec<String>, Arc<[usize]>>,
    known: HashMap<String, Option<Portrait>>,
    coming: Option<crossbeam_channel::Receiver<Made>>,
    /// Asked for in this look, in the order they are seen.
    wanted: Vec<Arc<Source>>,
    next: u64,
}

/// What a picture is made from.
struct Source {
    name: String,
    root: Arc<abyssal_xml::Element>,
}

impl Gallery {
    fn get(&mut self, f: &SubFile) -> Option<Portrait> {
        if let Some(p) = self.known.get(&f.name) {
            return p.clone();
        }
        if self.coming.is_none() && !self.wanted.iter().any(|w| w.name == f.name) {
            self.wanted.push(Arc::new(Source {
                name: f.name.clone(),
                root: f.root(),
            }));
        }
        None
    }

    fn plan(&mut self, f: &SubFile) -> Option<Arc<ModulePlan>> {
        if let Some(p) = self.plans.get(&f.name) {
            return p.clone();
        }
        let p = ModulePlan::read(&f.root()).map(Arc::new);
        self.plans.insert(f.name.clone(), p.clone());
        p
    }

    fn description(&mut self, f: &SubFile) -> Option<String> {
        if let Some(d) = self.descriptions.get(&f.name) {
            return d.clone();
        }
        let d = f.root().attr("description").map(str::to_owned);
        self.descriptions.insert(f.name.clone(), d.clone());
        d
    }

    fn price(&mut self, content: &RoundContent, m: &Module) -> i32 {
        if let Some(p) = self.prices.get(&m.identifier) {
            return *p;
        }
        let p = shop::price(content, m);
        self.prices.insert(m.identifier.clone(), p);
        p
    }

    /// The tab is opened: looks what stands in the outpost.
    pub(super) fn opened(&mut self, view: &RoundView<'_>, content: &RoundContent) {
        self.devices = shop::devices(view, content);
        // Resources may have become known.
        self.features.clear();
    }

    fn counting(&mut self, prefabs: &MapPrefabs, c: &ResourceCost) -> Arc<[usize]> {
        if let Some(all) = self.counting.get(&c.items) {
            return Arc::clone(all);
        }
        let all = prefabs.items.iter().enumerate();
        let all = all.filter(|(_, p)| refit::is_material(prefabs, c, &p.identifier));
        let all: Arc<[usize]> = all.map(|(i, _)| i).collect();
        self.counting.insert(c.items.clone(), Arc::clone(&all));
        all
    }

    /// Takes what is ready; true when there is something new.
    pub(super) fn take(&mut self) -> bool {
        let Some(coming) = &self.coming else {
            return false;
        };
        let mut new = false;
        loop {
            match coming.try_recv() {
                Ok((name, p)) => {
                    self.known.insert(name, p);
                    new = true;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => return new,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    self.coming = None;
                    return true;
                }
            }
        }
    }

    /// Pictures are being made or waited for (tests).
    #[cfg(test)]
    pub(super) fn busy(&self) -> bool {
        self.coming.is_some() || !self.wanted.is_empty()
    }

    /// Begins to make what was asked for.
    pub(super) fn start(&mut self, prefabs: &Arc<MapPrefabs>, root: &Arc<Path>) {
        let wanted = std::mem::take(&mut self.wanted);
        if wanted.is_empty() || self.coming.is_some() {
            return;
        }
        let (send, coming) = crossbeam_channel::unbounded();
        self.coming = Some(coming);
        let first = FIRST_IMAGE + self.next;
        self.next += 2 * wanted.len() as u64;
        let (prefabs, root) = (Arc::clone(prefabs), Arc::clone(root));
        rayon::spawn(move || {
            for (k, w) in wanted.into_iter().enumerate() {
                let p = portrait(&prefabs, &root, &w.root, first + 2 * k as u64);
                if p.is_none() {
                    tracing::warn!("no picture of the module \"{}\"", w.name);
                }
                // Nobody looks any more when the round is over.
                if send.send((w.name.clone(), p)).is_err() {
                    break;
                }
            }
            crate::memory::workers_hand_back();
        });
    }
}

/// The picture of a module: its walls and devices without what can be
/// exchanged.
fn portrait(
    prefabs: &MapPrefabs,
    root: &Path,
    file: &abyssal_xml::Element,
    id: u64,
) -> Option<Portrait> {
    let mut world = World::new();
    world.load_submarine(file, prefabs, [0.0; 2]).ok()?;
    world.submarines.truncate(1);
    let sub = world.submarines.first_mut()?;
    let (mut hulls, mut all): (Vec<BRect>, Vec<BRect>) = (Vec::new(), Vec::new());
    for e in &mut sub.entities {
        let r = BRect::from_rect(&e.rect);
        match &e.kind {
            EntityKind::Hull(_) => hulls.push(r),
            EntityKind::Structure(_) => all.push(r),
            EntityKind::Item(i) => {
                let p = prefabs.items.get(i.prefab);
                e.disabled |= p.is_some_and(|p| p.swappable.is_some());
            }
            _ => {}
        }
    }
    let hulls = BRect::bounds(hulls);
    let all = BRect::bounds(all.into_iter().chain([hulls]));
    let origin = sub.position;
    let resolver = CaseInsensitiveResolver::new();
    let resolve = |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
    let mut builder = crate::view::scene::SceneBuilder::new(prefabs, &resolve);
    builder.add_world(&world);
    let scene = builder.finish(1);
    let (w, h) = (all.w as f32, all.h as f32);
    let k = (PICTURE / w.max(h)).min(0.4);
    let (size, [plain, lines]) =
        crate::view::blueprint::bake_both(&crate::view::blueprint::BakeInput {
            scene: &scene,
            sub: 0,
            origin,
            borders: [all.x as f32, all.top() as f32, w, h],
            container: [w * k, h * k],
        })?;
    let image = |id, rgba| Arc::new(UiImage { id, size, rgba });
    let c = middle(flat(&hulls));
    let [x, y, w, h] = flat(&all);
    Some(Portrait {
        plain: image(id, plain),
        lines: image(id + 1, lines),
        place: [x - c[0], y - c[1], w, h],
    })
}

// ---- the plan --------------------------------------------------------------------------------

/// The plan as it was at the last look, to be asked where there is room.
pub(super) struct Site<'a> {
    pub plan: Option<&'a Plan>,
    pub content: Option<&'a RoundContent>,
    pub gallery: &'a Gallery,
    pub texts: &'a dyn MenuTexts,
}

fn refused(t: &dyn MenuTexts, why: NoRoom) -> String {
    match why {
        // Seen by its colour.
        NoRoom::Overlaps => String::new(),
        NoRoom::Dock => t.game("outpostbuilderui.cantplacebelowdocking"),
        NoRoom::Above => t.game("outpostbuilderui.cantplaceaboveanother"),
        NoRoom::Below => t.game("outpostbuilderui.cantplacebelowanother"),
    }
}

fn sold<'a>(content: &'a RoundContent, id: &str) -> Option<&'a Module> {
    let mut all = content.map.home_harbor.modules.iter();
    all.find(|m| m.identifier.eq_ignore_ascii_case(id))
}

impl Planner for Site<'_> {
    fn place(
        &self,
        sale: &str,
        gap: u16,
        opening: usize,
        hallway: f32,
    ) -> Option<(Place, Result<(), String>)> {
        let (plan, content) = (self.plan?, self.content?);
        let m = sold(content, sale)?;
        let file = &orders::file_of(content, m)?.1.name;
        let own = self.gallery.plans.get(file)?.as_ref()?;
        let at = own.openings.get(opening)?;
        let new = plan.block(own, at, EntityId(gap), hallway, m.nothing_above)?;
        let room = plan.check(&new).map_err(|why| refused(self.texts, why));
        Some((flat(&new.hulls), room))
    }

    fn drag(&self, b: Block, by: [f32; 2]) -> (Vec<(Block, Place)>, [f32; 2], bool) {
        let Some(plan) = self.plan else {
            return (Vec::new(), [0.0; 2], false);
        };
        let what = what(b);
        let by = plan.along(what, [by[0], -by[1]]);
        let along = plan.with_others(what);
        let (new, room) = plan.moved(what, by);
        let places = { new.blocks.iter() }
            .filter(|b| along.contains(&b.what))
            .filter_map(|b| Some((block(b.what)?, flat(&b.hulls))));
        (places.collect(), [by[0], -by[1]], room.is_ok())
    }
}

/// The texts the panel and the list have for a module.
struct Teller<'a, 'b> {
    at: &'a At<'a>,
    view: &'a RoundView<'b>,
    /// How many of each item there are to pay with.
    have: HashMap<usize, i32>,
    money: i32,
}

impl Teller<'_, '_> {
    fn about(
        &self,
        sh: &mut Shared,
        gallery: &mut Gallery,
        m: Option<&Module>,
        file: &SubFile,
        plan: &ModulePlan,
    ) -> About {
        let content = self.at.content;
        let data = &content.map.home_harbor;
        let known = gallery.features.get(&file.name).cloned();
        let mut out = About {
            features: known.unwrap_or_else(|| {
                let f = self.features(sh, plan);
                gallery.features.insert(file.name.clone(), f.clone());
                f
            }),
            ..About::default()
        };
        let t = &sh.texts;
        let described = m.map(|m| m.description.as_str()).filter(|d| !d.is_empty());
        out.text = { described.and_then(|d| t.game_opt(d)) }
            .or_else(|| t.game_opt(&format!("submarine.description.{}", file.name)))
            .or_else(|| gallery.description(file))
            .unwrap_or_default();
        out.name = m.map_or_else(
            || {
                let own = t.game_opt(&format!("Submarine.Name.{}", file.name));
                own.unwrap_or_else(|| t.game("submarinetype.outpostmodule"))
            },
            |m| module_name(t, content, m),
        );
        let Some(m) = m else {
            return out;
        };
        out.category = kind_name(t, &m.category);
        if !m.sold {
            return out;
        }
        out.needs.push((
            t.game("OutpostBuilderUI.TimeToBuild"),
            self.steps(t, m),
            true,
        ));
        let price = gallery.price(content, m);
        if price != 0 {
            let words = currency(t, price);
            out.needs
                .push((t.game("SubEditor.Price"), words, self.money >= price));
        }
        if let Some(a) = data.technology(&m.technology) {
            let known = shop::knows(self.view, content, &m.technology);
            out.needs
                .push((t.game("Research"), technology_name(t, a), known));
        }
        out.materials = m
            .costs
            .iter()
            .map(|c| self.material(sh, gallery, c))
            .collect();
        out
    }

    /// What is in a module: names and numbers.
    fn features(&self, sh: &Shared, plan: &ModulePlan) -> Vec<(String, String)> {
        let content = self.at.content;
        let data = &content.map.home_harbor;
        let mut out = Vec::new();
        // Devices that count for resources, then the rest worth a line.
        let mut told: Vec<&str> = Vec::new();
        for r in &data.resources {
            let Counts::Facility(tags) = &r.behavior.kind else {
                continue;
            };
            if self.at.o.is_hidden(&content.map, &r.identifier) {
                continue;
            }
            let mut n = 0.0;
            for id in &plan.items {
                let Some(item) = data.items.exact(id) else {
                    continue;
                };
                for (_, each) in
                    { tags.iter() }.filter(|(t, _)| data.items.named(t).contains(&item))
                {
                    n += each;
                    told.push(id);
                }
            }
            if n as i32 != 0 {
                out.push((name_of(&sh.texts, r), (n as i32).to_string()));
            }
        }
        out.sort();
        let mut more: Vec<(String, i32)> = Vec::new();
        for id in plan.items.iter().filter(|i| !told.contains(&i.as_str())) {
            let p = content
                .prefabs
                .item(id)
                .and_then(|i| content.prefabs.items.get(i));
            let station = |t: &String| t.eq_ignore_ascii_case("workstation");
            let worth = p.is_some_and(|p| p.swappable.is_some() || p.tags.iter().any(station));
            if !worth {
                continue;
            }
            let name = item_name(self.at, &sh.texts, "", id);
            match more.iter_mut().find(|(n, _)| *n == name) {
                Some((_, n)) => *n += 1,
                None => more.push((name, 1)),
            }
        }
        more.sort();
        out.extend(more.into_iter().map(|(n, k)| (n, k.to_string())));
        out
    }

    fn steps(&self, t: &dyn MenuTexts, m: &Module) -> String {
        let text = t.game("OutpostBuilderUI.WorldStepFormat");
        text.replace("[steps]", &m.steps_to_build.to_string())
    }

    fn material(&self, sh: &mut Shared, gallery: &mut Gallery, c: &ResourceCost) -> Material {
        let prefabs = &self.at.content.prefabs;
        let all = gallery.counting(prefabs, c);
        let first = all.first().copied();
        let owned: i32 = all.iter().filter_map(|i| self.have.get(i)).sum();
        let name = first.map(|i| item_name(self.at, &sh.texts, "", &prefabs.items[i].identifier));
        Material {
            icon: first.and_then(|i| picture(self.at, sh, i)),
            count: format!("{}/{}", owned.min(9999), c.amount),
            enough: owned >= c.amount,
            name: name.unwrap_or_else(|| c.items.join(", ")),
        }
    }
}

fn kind_name(t: &dyn MenuTexts, id: &str) -> String {
    if id.is_empty() {
        return t.game("modulecategory.misc");
    }
    let known = t.game_opt(&format!("modulecategory.{id}"));
    known.unwrap_or_else(|| id.to_owned())
}

/// The plan of the outpost the player is at and what is for sale.
pub(super) fn yard(
    at: &At<'_>,
    view: &RoundView<'_>,
    plan: &Plan,
    gallery: &mut Gallery,
    sh: &mut Shared,
) -> Yard {
    let mut have: HashMap<usize, i32> = HashMap::default();
    for t in refit::materials(view) {
        if let Some(i) = at.content.prefabs.item(&t.prefab) {
            *have.entry(i).or_default() += 1;
        }
    }
    let teller = Teller {
        at,
        view,
        have,
        money: abyssal_world::services::balance(view),
    };
    Yard {
        drawn: drawn(&teller, plan, gallery, sh),
        kinds: kinds(&teller, gallery, sh),
        catalogs: books(&teller, sh),
    }
}

/// The catalogs of furniture and devices, and whether they can be had.
fn books(teller: &Teller<'_, '_>, sh: &Shared) -> Vec<Book> {
    let (content, view) = (teller.at.content, teller.view);
    let data = &content.map.home_harbor;
    let t = &sh.texts;
    let words = |k: &str| t.game_opt(k).unwrap_or_else(|| k.to_owned());
    let of = |c: &Catalog| {
        let why = catalogs::locked(view, content, c);
        let tooltip = match why {
            None => words(&c.tooltip),
            Some(Locked::Research) => {
                let mut all = data.technologies.iter();
                let needed = all.find(|a| a.identifier.eq_ignore_ascii_case(&c.technology));
                let name = needed.map_or_else(|| c.technology.clone(), |a| technology_name(t, a));
                let text = t.game("outpostbuilderui.requirestechnology");
                text.replace("[technology]", &name)
            }
            Some(Locked::NoTerminal) => t.game("outpostbuilderui.requiremoduleadmin"),
            Some(Locked::HandsFull) => t.game("outpostbuilderui.handsfull"),
            Some(Locked::NoOne) => t.game("outpostbuilderui.nocharacter"),
        };
        // A style of its own for the button that does nothing.
        let [on, off] = &c.styles;
        let both = !on.is_empty() && !off.is_empty();
        let style = if why.is_some() && both { off } else { on };
        Book {
            name: words(&c.name),
            tooltip,
            style: style.clone(),
            open: why.is_none(),
        }
    };
    data.catalogs.iter().map(of).collect()
}

fn drawn(
    teller: &Teller<'_, '_>,
    plan: &Plan,
    gallery: &mut Gallery,
    sh: &mut Shared,
) -> Vec<Drawn> {
    let (at, view) = (teller.at, teller.view);
    let content = at.content;
    let placed = shop::placed(view);
    let open = orders::openings(view);
    let asked = |g: EntityId| at.o.orders.modules.iter().any(|m| m.gap == i64::from(g.0));
    // Devices of one kind have the same choices.
    let mut kinds: HashMap<usize, Option<Device>> = HashMap::default();
    let record = view.level.start_outpost_record();
    let record = record.and_then(|r| view.records.submarines.get(r.submarine));
    let mut out = Vec::new();
    for b in &plan.blocks {
        let place = flat(&b.hulls);
        let hallway = b.join.zip(b.hallway()).and_then(|(j, (from, to))| {
            let half = [j.at.w as f32, j.at.h as f32].map(|n| n / 2.0);
            let k = usize::from(j.horizontal);
            let mut low = [from[0].min(to[0]), from[1].min(to[1])];
            let mut high = [from[0].max(to[0]), from[1].max(to[1])];
            low[k] -= half[k];
            high[k] += half[k];
            let size = [high[0] - low[0], high[1] - low[1]];
            (size[1 - k] > 1.0).then_some([low[0], -high[1], size[0], size[1]])
        });
        let mut gates = Vec::new();
        match b.what {
            What::Placed(index) => {
                let Some(m) = placed.iter().find(|m| m.index == index) else {
                    continue;
                };
                let leaves = at.o.orders.goes(index);
                let used = |g: EntityId| {
                    let joins = |m: &abyssal_sim::outpost::PlacedModuleInfo| {
                        m.this_gap == Some(g) || m.previous_gap == Some(g)
                    };
                    placed.iter().any(joins)
                };
                for (gap, r) in plan.gaps_of(index) {
                    let free = open.iter().find(|o| o.gap == gap);
                    if free.is_none() && !used(gap) {
                        continue;
                    }
                    gates.push(Gate {
                        gap: gap.0,
                        place: flat(&r),
                        edge: free.map_or(Edge::Left, |o| edge(o.side)),
                        free: free.is_some() && !asked(gap) && !leaves,
                    });
                }
                let file = { content.outposts.modules.iter() }
                    .find(|f| f.name.eq_ignore_ascii_case(&m.file));
                let known = orders::definition(content, &m.file);
                let own = file.and_then(|f| gallery.plan(f));
                let mut about = match (file, &own) {
                    (Some(f), Some(p)) => teller.about(sh, gallery, known, f, p),
                    _ => About::default(),
                };
                let t = &sh.texts;
                if about.category.is_empty() {
                    about.category = kind_name(t, shop::category(content, m));
                }
                let key = if leaves {
                    "CancelModuleDeletion"
                } else {
                    "DeleteModule"
                };
                let why = shop::can_remove(view, index).err().map(|k| match k {
                    Kept::First => t.game("OutpostBuilderUI.CantRemoveInitialModule"),
                    Kept::NoDoor => t.game("OutpostBuilderUI.NoDoorBetweenModules"),
                    Kept::Others => t.game("OutpostBuilderUI.CantRemoveWhenOtherModulesAttached"),
                });
                about.button = Some((t.game(&format!("OutpostBuilderUI.{key}")), why));
                // Entities and the plan count from different points.
                let by = m.gaps.iter().find_map(|(g, _)| {
                    let (_, r) = plan.gap(*g)?;
                    let now = BRect::from_rect(&record?.entity(*g)?.rect);
                    Some([r.x - now.x, r.y - now.y])
                });
                let mut own_devices = Vec::new();
                for (id, _) in gallery.devices.iter().filter(|d| d.1 == index) {
                    if let (Some(by), Some(e)) = (by, record.and_then(|r| r.entity(*id))) {
                        let r = BRect::from_rect(&e.rect);
                        let r = BRect {
                            x: r.x + by[0],
                            y: r.y + by[1],
                            ..r
                        };
                        let now = shop::device(view, content, *id);
                        let kind = now.and_then(|now| {
                            let kind = kinds.entry(now).or_insert_with(|| device(teller, sh, now));
                            kind.clone()
                        });
                        own_devices.extend(kind.map(|d| Device {
                            id: id.0,
                            place: flat(&r),
                            ..d
                        }));
                    }
                }
                out.push(Drawn {
                    what: Block::Placed(index),
                    place,
                    gates,
                    hallway,
                    leaves,
                    moves: plan::can_move(view, index),
                    portrait: file.and_then(|f| gallery.get(f)),
                    devices: own_devices,
                    about,
                });
            }
            What::Ordered(k) => {
                let Some(order) = at.o.orders.modules.get(k) else {
                    continue;
                };
                let m = sold(content, &order.module);
                let file = m.and_then(|m| Some(orders::file_of(content, m)?.1));
                let own = file.and_then(|f| gallery.plan(f));
                let (Some(m), Some(file), Some(own)) = (m, file, own) else {
                    continue;
                };
                let c = middle(place);
                for o in &own.openings {
                    let [x, y, w, h] = o.rect.map(|v| v as f32);
                    gates.push(Gate {
                        gap: 0,
                        place: [c[0] + x, c[1] - y, w, h],
                        edge: edge(orders::sides(o.side)),
                        free: false,
                    });
                }
                let mut about = teller.about(sh, gallery, Some(m), file, &own);
                let t = &sh.texts;
                about.button = Some((t.game("OutpostBuilderUI.CancelPendingModule"), None));
                let (left, all) = (order.steps, m.steps_to_build);
                about.progress = t
                    .game("OutpostBuilderUI.ConstructionInProgress")
                    .replace("[current]", &(all - left).max(0).to_string())
                    .replace("[max]", &all.to_string());
                let gap = u16::try_from(order.gap).ok().map(EntityId);
                out.push(Drawn {
                    what: Block::Ordered(k),
                    place,
                    gates,
                    hallway,
                    leaves: false,
                    moves: gap.is_some_and(|g| orders::has_door(view, g)),
                    portrait: gallery.get(file),
                    devices: Vec::new(),
                    about,
                });
            }
            What::New => {}
        }
    }
    out
}

/// A kind of device that can be exchanged; where it stands is not told yet.
fn device(teller: &Teller<'_, '_>, sh: &mut Shared, now: usize) -> Option<Device> {
    let (at, view) = (teller.at, teller.view);
    let content = at.content;
    let items = &content.prefabs.items;
    let own = items.get(now)?;
    let mut all = shop::choices(view, content, own);
    // What is there, what can be had, the rest.
    all.sort_by_key(|&i| {
        let p = &items[i];
        (i != now, shop::swap_needs(view, content, p).is_some())
    });
    let empty = |id: &str| {
        let s = own.swappable.as_ref();
        s.is_some_and(|s| s.replacement_on_uninstall.eq_ignore_ascii_case(id))
    };
    let is_mount = |p: &abyssal_content::prefabs::ItemPrefab| {
        let same = |s: &abyssal_content::prefabs::swap::SwappableItem| {
            s.replacement_on_uninstall
                .eq_ignore_ascii_case(&own.identifier)
        };
        p.swappable.as_ref().is_some_and(same)
    };
    let mut choices = Vec::new();
    for i in all {
        let p = &items[i];
        let schematic = p.swappable.as_ref().and_then(|s| s.schematic.as_ref());
        let drawing = schematic.and_then(|s| sh.sprite(s));
        let t = &sh.texts;
        let price = shop::swap_price(view, p);
        let stored = shop::stored(view, p);
        let needs = shop::swap_needs(view, content, p);
        let needs = needs.and_then(|a| content.map.home_harbor.technology(a));
        let (words, open) = if i == now {
            (t.game("outpostswap.sameitem"), false)
        } else if stored > 0 {
            let text = t.game("outpostswap.alreadyownedwithcount");
            (text.replace("[count]", &stored.to_string()), true)
        } else if let Some(a) = needs {
            let text = t.game("outpostswap.researchrequired");
            (text.replace("[technology]", &technology_name(t, a)), false)
        } else if price == 0 {
            (t.game("outpostswap.alreadyowned"), true)
        } else {
            (currency(t, price), teller.money >= price)
        };
        let key = if is_mount(p) && !empty(&p.identifier) {
            "installbutton"
        } else if price > 0 && i != now {
            "buyandswap"
        } else {
            "swapbutton"
        };
        choices.push(Swap {
            item: i,
            name: item_name(at, t, "", &p.identifier),
            drawing,
            price: words,
            open,
            button: t.game(&format!("outpostswap.{key}")),
            owned: price == 0,
        });
    }
    let icon = own.upgrade_preview.as_ref().and_then(|s| sh.sprite(s));
    Some(Device {
        id: 0,
        place: Place::default(),
        icon: icon.map(|i| (i, Color::WHITE)),
        name: item_name(at, &sh.texts, "", &own.identifier),
        choices,
    })
}

fn kinds(teller: &Teller<'_, '_>, gallery: &mut Gallery, sh: &mut Shared) -> Vec<Kind> {
    let (at, view) = (teller.at, teller.view);
    let content = at.content;
    let data = &content.map.home_harbor;
    let session = view.session.as_deref();
    let metadata = session.and_then(|s| Some(&s.archive.session.campaign.as_ref()?.metadata));
    let secret = |m: &Module| {
        let facts = metadata.map(|metadata| Facts {
            map: at.map,
            metadata,
        });
        let t = data.technology(&m.technology);
        t.zip(facts).is_some_and(|(t, f)| is_secret(data, t, &f))
    };
    let total = shop::count(view, content, None);
    let mut ids: Vec<(&str, i32)> = Vec::new();
    for m in data.modules.iter().filter(|m| m.sold) {
        if !ids.iter().any(|(k, _)| k.eq_ignore_ascii_case(&m.category)) {
            ids.push((&m.category, m.max_per_category));
        }
    }
    ids.sort_by_key(|(id, _)| id.to_lowercase());
    let mut out = Vec::new();
    for (id, most) in ids {
        let n = shop::count(view, content, Some(id));
        let hidden = { sh.texts.game_opt("technology.hidden") }.unwrap_or_else(|| "???".to_owned());
        let of = |m: &&Module| m.sold && m.category.eq_ignore_ascii_case(id);
        let of_kind = data.modules.iter().filter(of);
        let mut modules: Vec<(bool, &Module)> = of_kind
            .map(|m| (shop::knows(view, content, &m.technology), m))
            .collect();
        modules.sort_by_key(|(known, _)| !known);
        let mut sales = Vec::new();
        for &(known, m) in &modules {
            let Some((_, file)) = orders::file_of(content, m) else {
                continue;
            };
            let Some(own) = gallery.plan(file) else {
                continue;
            };
            let secret = secret(m);
            let mut about = teller.about(sh, gallery, Some(m), file, &own);
            let t = &sh.texts;
            if secret {
                about = About {
                    name: hidden.clone(),
                    ..About::default()
                };
            }
            let price = gallery.price(content, m);
            let paid = teller.money >= price;
            let full = n as i32 >= most;
            let enough = about.materials.iter().all(|x| x.enough);
            let research = data.technology(&m.technology).filter(|_| !known);
            let tooltip = if total >= MOST_MODULES {
                t.game("outpostbuilderui.maxmodulesreached")
            } else if full {
                t.game("outpostbuilderui.maxmodulesincategoryreached")
            } else {
                about.name.clone()
            };
            sales.push(Sale {
                id: m.identifier.clone(),
                secret,
                steps: teller.steps(t, m),
                price: (currency(t, price), paid),
                research: research.map(|a| {
                    if secret {
                        hidden.clone()
                    } else {
                        technology_name(t, a)
                    }
                }),
                open: known && paid && enough && !full && total < MOST_MODULES,
                full,
                tooltip,
                size: [own.hull_bounds[2] as f32, own.hull_bounds[3] as f32],
                openings: { own.openings.iter() }
                    .map(|o| {
                        let [x, y, w, h] = o.rect.map(|v| v as f32);
                        (
                            [x + w / 2.0, -(y - h / 2.0)],
                            [w, h],
                            edge(orders::sides(o.side)),
                        )
                    })
                    .collect(),
                portrait: gallery.get(file),
                about,
            });
        }
        let all_secret = !modules.is_empty() && modules.iter().all(|(_, m)| secret(m));
        out.push(Kind {
            id: id.to_owned(),
            name: if all_secret {
                hidden
            } else {
                kind_name(&sh.texts, id)
            },
            count: (most < MOST_MODULES as i32).then_some((n, most)),
            known: modules.iter().any(|(known, _)| *known),
            sales,
        });
    }
    out
}
