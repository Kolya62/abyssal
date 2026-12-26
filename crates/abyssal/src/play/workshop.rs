// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Workshop in the Mods tab: what Steam says goes to the window, and what
//! the player wants goes to Steam.
//! Rules: `docs/specs/workshop-menu.md` §16. Nothing is published, and nobody is subscribed to anything unless the
//! player presses the button.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use abyssal_steam::{Answer, ItemPage, ItemState, WorkshopItem};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::workshop::{Action, Facts, Item, Status, WorkshopPage};
use abyssal_ui::{NodeId, Ui, UiEvent};

use super::steam::Seat;

/// The items of a page of Steam.
const PAGE: u32 = 50;
/// How often Steam is asked how the items are here, in seconds.
const LOOK_EVERY: f32 = 0.5;
/// The most bytes of a picture, and its side once it is made small.
const PICTURE: (usize, u32) = (12 << 20, 320);

/// A picture that has been fetched: its item, and the file with its size, unless there is none.
type Fetched = (u64, Option<(Arc<Path>, [i32; 2])>);

/// Fetches pictures one after the other on a thread of its own.
#[derive(Debug)]
struct Pictures {
    wanted: Sender<(u64, String, u32)>,
    fetched: Receiver<Fetched>,
    asked: HashSet<u64>,
    there: HashMap<u64, (Arc<Path>, [i32; 2])>,
}

/// Fetches one picture, or takes it from the folder of earlier ones.
fn picture(
    folder: &Path,
    (id, address, updated): &(u64, String, u32),
) -> Option<(Arc<Path>, [i32; 2])> {
    let file = folder.join(format!("{id}-{updated}.png"));
    let size = |(w, h): (u32, u32)| [w as i32, h as i32];
    if let Ok(known) = image::image_dimensions(&file) {
        return Some((Arc::from(file), size(known)));
    }
    let bytes = abyssal_web::get(address, PICTURE.0)
        .map_err(|e| tracing::info!("the picture of the item {id}: {e}"))
        .ok()?;
    let read = image::load_from_memory(&bytes)
        .map_err(|e| tracing::info!("the picture of the item {id}: {e}"))
        .ok()?;
    let small = read.thumbnail(PICTURE.1, PICTURE.1).to_rgba8();
    std::fs::create_dir_all(folder).ok()?;
    // Whole or not at all: another program of ours may read it.
    let part = folder.join(format!("{id}-{}.part", std::process::id()));
    small
        .save_with_format(&part, image::ImageFormat::Png)
        .and_then(|()| Ok(std::fs::rename(&part, &file)?))
        .map_err(|e| tracing::warn!("{}: {e}", file.display()))
        .ok()?;
    Some((Arc::from(file), size(small.dimensions())))
}

impl Pictures {
    fn start(folder: Option<PathBuf>) -> Self {
        let (wanted, orders) = channel::<(u64, String, u32)>();
        let (done, fetched) = channel();
        if let Some(folder) = folder {
            let work = move || {
                while let Ok(order) = orders.recv() {
                    if done.send((order.0, picture(&folder, &order))).is_err() {
                        break;
                    }
                }
            };
            let thread = std::thread::Builder::new().name("pictures".to_owned());
            if let Err(e) = thread.spawn(work) {
                tracing::warn!("no pictures: {e}");
            }
        }
        Self {
            wanted,
            fetched,
            asked: HashSet::new(),
            there: HashMap::new(),
        }
    }

    fn want(&mut self, item: &WorkshopItem) {
        if !item.preview.is_empty() && self.asked.insert(item.id) {
            let order = (item.id, item.preview.clone(), item.updated);
            let _ = self.wanted.send(order);
        }
    }

    /// Whether another picture is there.
    fn poll(&mut self) -> bool {
        let new = self.there.len();
        for (id, picture) in self.fetched.try_iter() {
            self.there.extend(picture.map(|p| (id, p)));
        }
        self.there.len() != new
    }
}

/// The marks of Steam's texts are left out: `[b]`, `[url=…]`, `[list]`; what a picture stood for, too.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find(']') else {
            rest = &rest[start..];
            break;
        };
        let mark = rest[start + 1..start + end].to_lowercase();
        rest = &rest[start + end + 1..];
        let name = mark.trim_start_matches('/');
        let name = name.split(['=', ' ']).next().unwrap_or_default();
        match name {
            "*" => out.push_str("• "),
            "img" | "previewyoutube" if !mark.starts_with('/') => {
                let close = format!("[/{name}]");
                let to = rest.to_lowercase().find(&close);
                rest = to.map_or("", |i| rest.get(i + close.len()..).unwrap_or(""));
            }
            "h1" | "h2" | "h3" | "list" | "olist" | "quote" if mark.starts_with('/') => {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            "hr" => out.push('\n'),
            "b" | "i" | "u" | "url" | "h1" | "h2" | "h3" | "list" | "olist" | "quote" | "code"
            | "strike" | "spoiler" | "noparse" | "table" | "tr" | "td" | "th" | "img"
            | "previewyoutube" => {}
            // No mark at all: brackets of the text.
            _ => {
                out.push('[');
                out.push_str(&text[text.len() - rest.len() - 1 - mark.len()..][..mark.len()]);
                out.push(']');
            }
        }
    }
    out.push_str(rest);
    let lines: Vec<&str> = out.lines().map(str::trim_end).collect();
    let mut out: Vec<&str> = Vec::new();
    for line in lines {
        // Never two empty lines in a row.
        if !(line.is_empty() && out.last().is_none_or(|l| l.is_empty())) {
            out.push(line);
        }
    }
    out.join("\n").trim_end().to_owned()
}

fn status(state: Option<&ItemState>) -> Status {
    let Some(state) = state.filter(|s| s.subscribed) else {
        return Status::Not;
    };
    match (state.progress, &state.folder) {
        (Some((done, whole)), _) if whole > 0 => Status::Loading(done as f32 / whole as f32),
        (Some(_), _) | (None, None) => Status::Loading(0.0),
        (None, Some(_)) if state.outdated => Status::Old,
        (None, Some(_)) => Status::Here,
    }
}

/// The Workshop while the settings are open.
#[derive(Debug)]
pub struct Workshop {
    page: WorkshopPage,
    words: String,
    number: u32,
    /// The search is to be made once Steam is there.
    wanted: bool,
    asked: Option<Answer<Option<ItemPage>>>,
    items: Vec<WorkshopItem>,
    total: u32,
    /// The last search had no answer.
    failed: bool,
    states: HashMap<u64, ItemState>,
    looked: Option<Answer<Vec<ItemState>>>,
    until_look: f32,
    pictures: Pictures,
    stale: bool,
}

impl Workshop {
    /// Builds the bar of the Workshop into the page of the Mods tab.
    pub fn new(ui: &mut Ui, page: NodeId, t: &dyn MenuTexts) -> Self {
        let folder = dirs::cache_dir().map(|d| d.join("abyssal").join("workshop"));
        Self::with_pictures(ui, page, t, folder)
    }

    fn with_pictures(
        ui: &mut Ui,
        page: NodeId,
        t: &dyn MenuTexts,
        folder: Option<PathBuf>,
    ) -> Self {
        Self {
            page: WorkshopPage::build(ui, page, t),
            words: String::new(),
            number: 1,
            wanted: false,
            asked: None,
            items: Vec::new(),
            total: 0,
            failed: false,
            states: HashMap::new(),
            looked: None,
            until_look: 0.0,
            pictures: Pictures::start(folder),
            stale: false,
        }
    }

    /// The window.
    #[cfg(test)]
    pub fn page(&self) -> &WorkshopPage {
        &self.page
    }

    fn search(&mut self) {
        self.wanted = true;
        self.items.clear();
        self.total = 0;
        self.failed = false;
        self.stale = true;
    }

    /// What the player has done. `start`: brings Steam up.
    fn act(&mut self, action: Action, seat: &mut Seat, start: &dyn Fn(&mut Seat)) {
        let browse = |address: &str| {
            if let Err(e) = open::that_detached(address) {
                tracing::error!("{address}: {e}");
            }
        };
        match action {
            Action::Shown(true) => {
                start(seat);
                if self.items.is_empty() {
                    self.search();
                }
            }
            Action::Shown(false) | Action::Look(_) => {}
            Action::Search(words) => {
                self.words = words;
                self.number = 1;
                self.search();
            }
            Action::Page(number) => {
                self.number = number.max(1);
                self.search();
            }
            Action::Subscribe(id, on) => {
                if let Some(steam) = seat.ready() {
                    steam.subscribe(id, on);
                    self.until_look = 0.0;
                }
            }
            Action::Update(id) => {
                if let Some(steam) = seat.ready() {
                    steam.download_item(id);
                }
            }
            Action::Open(id) => {
                browse(&format!(
                    "https://steamcommunity.com/sharedfiles/filedetails/?id={id}"
                ));
            }
            Action::Browse => browse(&format!(
                "https://steamcommunity.com/app/{}/workshop/",
                abyssal_steam::APP_ID
            )),
        }
    }

    /// One frame. `installed`: the part of the page with the installed mods. Whether a mod has come or gone.
    pub fn update(
        &mut self,
        (ui, events, t): (&mut Ui, &[UiEvent], &dyn MenuTexts),
        installed: NodeId,
        seat: &mut Seat,
        start: &dyn Fn(&mut Seat),
        dt: f32,
    ) -> bool {
        for action in self.page.update(ui, events, t, installed) {
            self.act(action, seat, start);
        }
        if !self.page.is_shown() {
            return false;
        }
        if let Some(steam) = seat.ready().filter(|_| self.wanted) {
            self.asked = Some(steam.find_items(self.words.clone(), self.number));
            self.wanted = false;
        }
        if let Some(answer) = self.asked.as_ref().and_then(Answer::poll) {
            self.asked = None;
            match answer {
                Ok(Some(page)) => {
                    for item in &page.items {
                        self.pictures.want(item);
                    }
                    (self.items, self.total) = (page.items, page.total);
                }
                Ok(None) | Err(_) => self.failed = true,
            }
            self.until_look = 0.0;
            self.stale = true;
        }
        self.stale |= self.pictures.poll();
        let changed = self.look(seat, dt);
        // Steam may come up, or fail, at any time while the list is awaited.
        if std::mem::take(&mut self.stale) || self.items.is_empty() {
            let facts = self.facts(seat, t);
            self.page.set_facts(ui, t, facts);
        }
        changed
    }

    /// Asks again and again how the items are here. Whether one is complete now, or gone.
    fn look(&mut self, seat: &Seat, dt: f32) -> bool {
        self.until_look -= dt;
        if self.until_look <= 0.0 && self.looked.is_none() && !self.items.is_empty() {
            self.until_look = LOOK_EVERY;
            let ids = self.items.iter().map(|i| i.id).collect();
            self.looked = seat.ready().map(|s| s.item_states(ids));
        }
        let Some(answer) = self.looked.as_ref().and_then(Answer::poll) else {
            return false;
        };
        self.looked = None;
        let mut changed = false;
        for state in answer.unwrap_or_default() {
            let is_here = |s: &ItemState| s.folder.is_some() && s.progress.is_none();
            let old = self.states.get(&state.item);
            // What was here before the first look is no news.
            changed |= old.is_some_and(|o| is_here(o) != is_here(&state));
            self.stale |= old != Some(&state);
            self.states.insert(state.item, state);
        }
        changed
    }

    fn facts(&self, seat: &Seat, t: &dyn MenuTexts) -> Facts {
        let item = |i: &WorkshopItem| {
            let words = t.game("WorkshopItemSubscriptions");
            let mut facts = vec![words.replace("[subscriptioncount]", &i.subscribers.to_string())];
            let size = i.size as f64 / f64::from(1 << 20);
            facts.push(format!("{}: {size:.1} MB", t.game("WorkshopItemFileSize")));
            if !i.tags.is_empty() {
                let named = |tag: &String| {
                    let key = format!("workshop.contenttag.{}", tag.replace(' ', ""));
                    t.game_opt(&key).unwrap_or_else(|| tag.clone())
                };
                let tags: Vec<String> = i.tags.iter().map(named).collect();
                facts.push(format!(
                    "{}: {}",
                    t.game("WorkshopItemTags"),
                    tags.join(", ")
                ));
            }
            Item {
                id: i.id,
                title: i.title.clone(),
                about: plain(&i.description),
                facts,
                picture: self.pictures.there.get(&i.id).cloned(),
                status: status(self.states.get(&i.id)),
            }
        };
        let notice = if !self.items.is_empty() {
            None
        } else if seat.notice().is_some() || self.failed {
            Some(t.own("workshop-needs-steam", &[]))
        } else if self.wanted || self.asked.is_some() {
            Some(t.game("Loading"))
        } else {
            Some(t.own("workshop-nothing-found", &[]))
        };
        Facts {
            items: self.items.iter().map(item).collect(),
            page: (self.number, self.total.div_ceil(PAGE)),
            notice,
        }
    }
}

#[cfg(test)]
mod tests;
