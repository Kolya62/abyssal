// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The expansions of the game for the settings' Extra Content tab: the game's own list of them, what
//! is on the disk, and what the player has as Steam says.
//!
//! Rules: `docs/specs/settings-menu.md` §10. Without Steam nobody can say what the player has; what
//! is installed can be switched on and off then, as in the original's mod list.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::{ContentPackage, PackageOrigin};
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_steam::Answer;
use abyssal_ui::screens::dlc_page::{Cover, DlcAction, DlcInfo, DlcPage, DlcState};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::mods_menu::ModsPage;
use abyssal_ui::{NodeId, Ui, UiEvent};

use super::steam::Seat;

/// The game's list of its expansions.
const CATALOG: &str = "Data/dlc_catalog.xml";
/// What of each colour makes the grey of an expansion that is off.
// Matches original behaviour: the weights of its effect without colours.
const GREY: [f32; 3] = [0.299, 0.587, 0.114];

/// An entry of the list that has a content package.
#[derive(Debug, Clone)]
struct Listed {
    app: u32,
    name: String,
    /// The key of the description, and a text if there is none for it.
    description: [String; 2],
    covers: [Option<Cover>; 2],
}

/// The tab and what it knows.
#[derive(Debug)]
pub struct Dlcs {
    listed: Vec<Listed>,
    /// Whether the player has them; nothing while nobody knows.
    owned: Vec<Option<bool>>,
    asked: Option<Answer<Vec<Option<bool>>>>,
    page: DlcPage,
}

/// The cover without colours, in a folder for such things.
fn grey(cover: &Path, app: u32, folder: Option<&Path>) -> Option<Cover> {
    let folder = folder?;
    let size = |(w, h): (u32, u32)| [w as i32, h as i32];
    let length = std::fs::metadata(cover).ok()?.len();
    let file = folder.join(format!("{app}-{length}-grey.png"));
    if let Ok(known) = image::image_dimensions(&file) {
        return Some((Arc::from(file), size(known)));
    }
    let mut picture = image::open(cover).ok()?.to_rgba8();
    for p in picture.pixels_mut() {
        let sum: f32 = p.0.iter().zip(GREY).map(|(c, k)| f32::from(*c) * k).sum();
        let shade = sum.round() as u8;
        p.0 = [shade, shade, shade, p.0[3]];
    }
    std::fs::create_dir_all(folder).ok()?;
    let part = folder.join(format!("{app}-{}.part", std::process::id()));
    picture
        .save_with_format(&part, image::ImageFormat::Png)
        .and_then(|()| Ok(std::fs::rename(&part, &file)?))
        .map_err(|e| tracing::warn!("{}: {e}", file.display()))
        .ok()?;
    Some((Arc::from(file), size(picture.dimensions())))
}

/// Reads the game's list.
fn catalog(install: &Path, folder: Option<&Path>) -> Vec<Listed> {
    let resolver = CaseInsensitiveResolver::new();
    let found = |file: &str| resolver.resolve(&install.join(file)).map(|f| f.path);
    let read = || {
        let path = found(CATALOG)?;
        let bytes = std::fs::read(&path).ok()?;
        abyssal_xml::Document::parse_bytes(&bytes).ok()
    };
    let Some(document) = read() else {
        tracing::warn!("{CATALOG} cannot be read: no expansions are shown");
        return Vec::new();
    };
    let of =
        |e: &abyssal_xml::Element, key: &str| e.attr(key).unwrap_or_default().trim().to_owned();
    { document.root.children.iter() }
        .filter(|e| of(e, "hascontentpackage").eq_ignore_ascii_case("true"))
        .filter_map(|e| {
            let app = of(e, "appid").parse().ok().filter(|a| *a != 0)?;
            let picture = found(&of(e, "iconpath"));
            let size = picture
                .as_ref()
                .and_then(|p| image::image_dimensions(p).ok());
            let cover = picture.zip(size);
            let bright = cover
                .as_ref()
                .map(|(p, (w, h))| -> Cover { (Arc::from(p.as_path()), [*w as i32, *h as i32]) });
            let grey = cover.and_then(|(p, _)| grey(&p, app, folder));
            Some(Listed {
                app,
                name: of(e, "name"),
                description: [of(e, "descriptiontag"), of(e, "description")],
                covers: [bright, grey],
            })
        })
        .collect()
}

/// Where grey covers are kept.
fn covers_folder() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("abyssal").join("covers"))
}

/// How an expansion stands: nothing if there is nothing to say of it.
fn state(app: u32, owned: Option<bool>, packages: &[ContentPackage]) -> Option<DlcState> {
    let here = { packages.iter() }
        .position(|p| p.origin == PackageOrigin::Dlc && p.steam_app_id == Some(app));
    match (owned, here) {
        // What Steam says goes, whatever lies on the disk.
        (Some(false), here) => Some(DlcState::NotOwned(here)),
        (_, Some(package)) => Some(DlcState::Here(package)),
        (Some(true), None) => Some(DlcState::Missing),
        (None, None) => None,
    }
}

fn infos(
    listed: &[Listed],
    owned: &[Option<bool>],
    packages: &[ContentPackage],
    t: &dyn MenuTexts,
) -> Vec<DlcInfo> {
    { listed.iter().zip(owned) }
        .filter_map(|(l, owned)| {
            let [key, plain] = &l.description;
            let text = t.game(key);
            Some(DlcInfo {
                app: l.app,
                name: l.name.clone(),
                description: if text == *key { plain.clone() } else { text },
                covers: l.covers.clone(),
                state: state(l.app, *owned, packages)?,
            })
        })
        .collect()
}

impl Dlcs {
    /// Fills the tab.
    pub fn build(
        (ui, t): (&mut Ui, &dyn MenuTexts),
        page: NodeId,
        install: &Path,
        packages: &[ContentPackage],
        mods: &ModsPage,
    ) -> Self {
        let listed = catalog(install, covers_folder().as_deref());
        let owned = vec![None; listed.len()];
        let shown = infos(&listed, &owned, packages, t);
        let on: Vec<bool> = (0..packages.len())
            .map(|p| mods.is_enabled(ui, p))
            .collect();
        let enabled = |p: usize| on.get(p).copied().unwrap_or(false);
        Self {
            page: DlcPage::build(ui, page, t, shown, &enabled),
            listed,
            owned,
            asked: None,
        }
    }

    /// One frame. True if the packages are to be looked for again.
    pub fn update(
        &mut self,
        (ui, events, t): (&mut Ui, &[UiEvent], &dyn MenuTexts),
        seat: &Seat,
        packages: &[ContentPackage],
        mods: &mut ModsPage,
        dt: f32,
    ) -> bool {
        // Steam may come up at any time.
        if self.asked.is_none()
            && self.owned.contains(&None)
            && let Some(steam) = seat.ready()
        {
            self.asked = Some(steam.owns(self.listed.iter().map(|l| l.app).collect()));
        }
        if let Some(Ok(owned)) = self.asked.as_ref().and_then(Answer::poll) {
            self.owned = owned;
        }
        let mut again = false;
        for action in self.page.update(ui, events, dt) {
            let address = match action {
                DlcAction::Refresh => {
                    again = true;
                    self.asked = None;
                    self.owned.fill(None);
                    continue;
                }
                DlcAction::Switch(package, on) => {
                    mods.set_enabled(ui, package, on);
                    continue;
                }
                DlcAction::Store(app) => format!("https://store.steampowered.com/app/{app}/"),
                DlcAction::Install(app) => format!("steam://install/{app}"),
            };
            if let Err(e) = open::that_detached(&address) {
                tracing::error!("{address}: {e}");
            }
        }
        let now = infos(&self.listed, &self.owned, packages, t);
        let on: Vec<bool> = (0..packages.len())
            .map(|p| mods.is_enabled(ui, p))
            .collect();
        let enabled = |p: usize| on.get(p).copied().unwrap_or(false);
        if !again && !self.page.shows(&now, &enabled) {
            self.page = DlcPage::build(ui, self.page.page(), t, now, &enabled);
        }
        again
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(origin: PackageOrigin, app: &str) -> ContentPackage {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("abyssal-dlc-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("filelist.xml");
        let text = format!(r#"<contentpackage name="P{n}" steamappid="{app}"/>"#);
        std::fs::write(&file, text).unwrap();
        let read = ContentPackage::read(&file, origin).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        read
    }

    #[test]
    fn what_steam_says_counts_and_without_it_the_disk() {
        let packages = [
            package(PackageOrigin::Local, "7"),
            package(PackageOrigin::Dlc, "7"),
        ];
        let of = |owned, app| state(app, owned, &packages);
        assert_eq!(of(None, 7), Some(DlcState::Here(1)));
        assert_eq!(of(Some(true), 7), Some(DlcState::Here(1)));
        assert_eq!(of(Some(false), 7), Some(DlcState::NotOwned(Some(1))));
        assert_eq!(of(Some(false), 8), Some(DlcState::NotOwned(None)));
        assert_eq!(of(Some(true), 8), Some(DlcState::Missing));
        assert_eq!(of(None, 8), None);
    }

    #[test]
    fn the_list_of_the_game_is_read() {
        let dir = std::env::temp_dir().join(format!("abyssal-catalog-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Data")).unwrap();
        let picture = image::RgbaImage::from_pixel(4, 6, image::Rgba([200, 100, 0, 255]));
        picture.save(dir.join("Data/cover.png")).unwrap();
        let text = r#"<DLCs>
          <DLC name="A" descriptiontag="a.tag" iconpath="Data/Cover.png" appid="7" hascontentpackage="true"/>
          <DLC name="B" description="Only a text" iconpath="none.png" appid="8" hascontentpackage="True"/>
          <DLC name="C" appid="9" hascontentpackage="false"/>
          <DLC name="D" appid="x" hascontentpackage="true"/>
        </DLCs>"#;
        std::fs::write(dir.join(CATALOG), text).unwrap();
        let listed = catalog(&dir, Some(&dir.join("covers")));
        let names: Vec<&str> = listed.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        let [bright, grey] = &listed[0].covers;
        assert_eq!(bright.as_ref().unwrap().1, [4, 6]);
        let grey = image::open(&grey.as_ref().unwrap().0).unwrap().to_rgba8();
        // 200 × 0.299 + 100 × 0.587.
        assert_eq!(grey.get_pixel(0, 0).0, [119, 119, 119, 255]);
        assert!(listed[1].covers.iter().all(Option::is_none));
        assert!(catalog(&dir.join("nothing"), None).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
