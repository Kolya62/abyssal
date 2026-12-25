// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The main menu's New Game panel: the single-player campaign setup with a
//! save/seed/submarine page and a crew page. Rules:
//! `docs/specs/campaign-setup.md`. Starting the campaign belongs to the game
//! session; the panel ends in [`NewGameAction::Start`]. The crew page
//! (portraits, appearance menu) is in `new_game/crew.rs` (§6).

mod appearance;
mod crew;
mod portrait;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::campaign::{CampaignPresets, CampaignSettings};
use abyssal_content::crew::{JobInfo, NamesFile, StartItemSet};
use abyssal_formats::save::name::{DEFAULT_NAME, filter_save_name, numbered_save_name};
use abyssal_formats::sub_info::SubInfo;

pub use appearance::AppearanceMenu;
use crew::CrewPage;
pub(crate) use crew::sanitize_name;
pub use crew::{CrewArt, CrewChoice};
pub use portrait::{Face, HeadPainter};

use crate::color::Color;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::campaign_settings::SettingsWindow;
use crate::screens::load_game::PackageInfo;
use crate::screens::main_menu::MenuTexts;
use crate::style::SpriteDef;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

/// Where a listed submarine comes from (text colour, tool tip; §4.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubOrigin {
    /// The vanilla core package.
    Vanilla,
    /// A DLC, with its `accentcolor`.
    Dlc(String, Option<String>),
    /// A local mod.
    Local(String),
    /// A Workshop mod.
    Workshop(String),
    /// No package lists the file.
    Unknown,
}

/// A saved submarine as the setup needs it.
#[derive(Debug, Clone)]
pub struct SubEntry {
    /// The header.
    pub info: SubInfo,
    /// The owning package.
    pub origin: SubOrigin,
    /// A sub-file entry of the vanilla core package.
    pub vanilla: bool,
    /// Directly in `Submarines/Downloaded`.
    pub downloaded: bool,
    /// The preview image as a PNG file (cached by the client).
    pub preview: Option<PathBuf>,
}

/// Data the panel is built from.
#[derive(Debug, Clone, Default)]
pub struct NewGameData {
    /// Saved submarines of the enabled packages.
    pub subs: Vec<SubEntry>,
    /// Enabled packages (required-package checks).
    pub packages: Vec<PackageInfo>,
    /// Current campaign settings.
    pub settings: CampaignSettings,
    /// Presets and definitions (`Data/campaignsettings.xml`).
    pub presets: Arc<CampaignPresets>,
    /// Start item sets.
    pub item_sets: Vec<StartItemSet>,
    /// Job prefabs in collection order.
    pub jobs: Vec<JobInfo>,
    /// The human names file.
    pub names: Option<Arc<NamesFile>>,
    /// Human heads, attachments, colours and their textures (§6.3–§6.6).
    pub art: Option<Arc<CrewArt>>,
    /// The single-player save folder.
    pub save_folder: PathBuf,
}

/// What the start hands to the game session (§7.2).
#[derive(Debug, Clone, PartialEq)]
pub struct StartRequest {
    /// The submarine file.
    pub sub: PathBuf,
    /// The numbered save path.
    pub save_path: PathBuf,
    /// The seed box text.
    pub seed: String,
    /// The campaign settings.
    pub settings: CampaignSettings,
    /// Crew members in column order: job, name, variant and head.
    pub crew: Vec<CrewChoice>,
}

/// A question before starting (§7.1 step 7).
#[derive(Debug, Clone, PartialEq)]
pub enum StartConfirm {
    /// Required packages are not enabled.
    MissingPackages(Vec<String>),
    /// A shuttle was selected.
    Shuttle,
}

/// What the panel asks the client to do.
#[derive(Debug, Clone, PartialEq)]
pub enum NewGameAction {
    /// Store these campaign settings (OK in the settings window).
    SettingsChanged(Box<CampaignSettings>),
    /// A simple message box (header key, text key).
    Message(String, String),
    /// Ask; answer with [`NewGamePanel::answer`].
    Confirm(StartConfirm),
    /// Start the campaign.
    Start(Box<StartRequest>),
    /// Show the full-screen preview of this submarine
    /// ([`NewGameData::subs`]).
    Preview(usize),
}

/// A random map seed: 8 characters of A–Z, a–z, 0–9 (§2.5).
pub fn random_seed() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    (0..8)
        .map(|_| char::from(ALPHABET[fastrand::usize(..ALPHABET.len())]))
        .collect()
}

/// Thousands separators in invariant culture (`8,500`).
pub fn group_thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// The sub's display name (`Submarine.Name.<name>`, else the name).
pub fn sub_display_name(t: &dyn MenuTexts, sub: &SubInfo) -> String {
    t.game_opt(&format!("Submarine.Name.{}", sub.name))
        .unwrap_or_else(|| sub.name.clone())
}

/// The sub's description (`Submarine.Description.<name>`, else its own).
pub fn sub_description(t: &dyn MenuTexts, sub: &SubInfo) -> String {
    t.game_opt(&format!("Submarine.Description.{}", sub.name))
        .unwrap_or_else(|| sub.description.clone())
}

/// The class line (§4.6 item 2): `submarine.classandtier`, or `shuttle`.
pub fn class_text(t: &dyn MenuTexts, sub: &SubInfo) -> String {
    if sub.shuttle {
        t.game("shuttle")
    } else {
        t.game("submarine.classandtier")
            .replace(
                "[class]",
                &t.game(&format!("submarineclass.{}", sub.class.key())),
            )
            .replace("[tier]", &t.game(&format!("submarinetier.{}", sub.tier)))
    }
}

/// The preview image of a sub preview button (§4.6): a black frame, the
/// image fitted at 0.98 and an `InnerGlow` tinted black; without an image
/// the `not_found` text.
pub fn preview_image(ui: &mut Ui, button: NodeId, preview: Option<&Path>, not_found: &str) {
    match preview {
        Some(path) => {
            let black = ui.frame(Some(button), Layout::rel(1.0, 1.0), StyleRef::None);
            ui.set_color(black, Color::BLACK);
            ui.set_focusable(black, false);
            let image = ui.image_sprite(
                Some(black),
                Layout::rel(0.98, 0.98).anchor(Anchor::Center),
                SpriteDef {
                    texture: Some(Arc::from(path)),
                    source: None,
                    size: [1.0, 1.0],
                    overrides: Vec::new(),
                },
                ScaleMode::SmallestExtent,
            );
            ui.set_focusable(image, false);
            let glow = ui.frame(
                Some(black),
                Layout::rel(1.0, 1.0),
                StyleRef::Named("InnerGlow"),
            );
            ui.set_color(glow, Color::BLACK);
            ui.set_focusable(glow, false);
        }
        None => {
            let note = ui.text(
                Some(button),
                Layout::rel(1.0, 1.0),
                not_found,
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_focusable(note, false);
        }
    }
}

/// A specs-window text block: relative width, height from the text.
fn spec_text(ui: &mut Ui, parent: NodeId, w: f32, s: &str, f: &'static str, wrap: bool) -> NodeId {
    let id = ui.text(
        Some(parent),
        Layout::rel(w, 0.0),
        s,
        Alignment::TOP_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(id, Some(f), wrap, None);
    ui.fit_text_height(id);
    ui.set_focusable(id, false);
    id
}

/// The rows, spacer and description of the specs window (§4.6 items 3–5)
/// into a list content, in font `font`.
pub fn fill_specs(
    ui: &mut Ui,
    content: NodeId,
    t: &dyn MenuTexts,
    sub: &SubInfo,
    vanilla: bool,
    font: &'static str,
) {
    fill_spec_rows(ui, content, t, sub, vanilla, font, None);
    let spacer = ui.frame(Some(content), Layout::rel(1.0, 0.05), StyleRef::None);
    ui.set_focusable(spacer, false);
    let description = sub_description(t, sub);
    if !description.is_empty() {
        let header = t
            .game_opt("SaveSubDialogDescription")
            .unwrap_or_else(|| t.game("WorkshopItemDescription"));
        let h = spec_text(ui, content, 1.0, &header, "Font", true);
        ui.set_text_options(h, Some("Font"), true, Some(true));
        ui.fit_text_height(h);
        spec_text(ui, content, 1.0, &description, font, true);
    }
}

/// The rows alone; `crush`: the crush depth after the cargo capacity
/// (`campaign-ui/03-upgrades-shipyard.md` §8.6).
pub(crate) fn fill_spec_rows(
    ui: &mut Ui,
    content: NodeId,
    t: &dyn MenuTexts,
    sub: &SubInfo,
    vanilla: bool,
    font: &'static str,
    crush: Option<f32>,
) {
    let mut rows: Vec<(String, String)> = Vec::new();
    if sub.price > 0 {
        rows.push((
            t.game("subeditor.price"),
            t.game("currencyformat")
                .replace("[credits]", &group_thousands(i64::from(sub.price))),
        ));
    }
    if sub.dimensions != [0.0, 0.0] {
        rows.push((
            t.game("Dimensions"),
            t.game("DimensionsFormat")
                .replace("[width]", &((sub.dimensions[0] / 100.0) as i32).to_string())
                .replace(
                    "[height]",
                    &((sub.dimensions[1] / 100.0) as i32).to_string(),
                ),
        ));
    }
    rows.push((
        t.game("cargocapacity"),
        if sub.cargo_capacity < 0 {
            t.game("unknown")
        } else {
            t.game("cargocapacityformat")
                .replace("[cratecount]", &sub.cargo_capacity.to_string())
        },
    ));
    if let Some(k) = crush {
        let depth = group_thousands(k.round() as i64);
        rows.push((
            t.game("CrushDepth"),
            t.game("meterformat").replace("[meters]", &depth),
        ));
    }
    if sub.crew_size[1] > 0 {
        rows.push((
            t.game("RecommendedCrewSize"),
            format!("{} - {}", sub.crew_size[0], sub.crew_size[1]),
        ));
    }
    if let Some(e) = sub.experience {
        rows.push((t.game("RecommendedCrewExperience"), t.game(e.key())));
    }
    if !sub.required_packages.is_empty() {
        rows.push((
            t.game("RequiredContentPackages"),
            sub.required_packages.join(", "),
        ));
    }
    if !vanilla {
        rows.push((t.game("serverlistversion"), sub.game_version.clone()));
    }
    for (label, value) in rows {
        let l = spec_text(ui, content, 0.6, &label, font, true);
        let v = ui.text(
            Some(l),
            Layout::rel(0.4 / 0.6, 0.0)
                .anchor(Anchor::TopRight)
                .pivot(Anchor::TopLeft),
            &value,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(v, Some(font), true, None);
        let vh = ui.fit_text_height(v);
        ui.set_focusable(v, false);
        let r = ui.rect(l);
        ui.set_abs_size(l, [r.w, r.h.max(vh)]);
    }
}

/// The preview window of a submarine (§4.6): the picture (a button that
/// opens the large preview, returned) over the list of its name, class,
/// specifications and description.
pub fn sub_window(
    ui: &mut Ui,
    parent: NodeId,
    t: &dyn MenuTexts,
    sub: &SubInfo,
    vanilla: bool,
    preview: Option<&Path>,
) -> NodeId {
    let window = ui.frame(Some(parent), Layout::rel(1.0, 1.0), StyleRef::None);
    ui.set_focusable(window, false);
    let image_button = ui.button(
        Some(window),
        Layout::rel(1.0, 0.5),
        "",
        Alignment::CENTER,
        StyleRef::None,
    );
    ui.set_tooltip(image_button, Some(t.game("previewsubmarine")));
    preview_image(
        ui,
        image_button,
        preview,
        &t.game("SubPreviewImageNotFound"),
    );
    ui.recompute();
    let edge = (0.03 * ui.rect(image_button).h as f32) as i32;
    let expand = ui.image(
        Some(image_button),
        Layout::rel(0.12, 0.12)
            .basis(ScaleBasis::BothHeight)
            .anchor(Anchor::BottomRight)
            .offset(edge, edge),
        StyleRef::Named("ExpandButton"),
    );
    ui.set_focusable(expand, false);

    let specs = ui.list_box(
        Some(window),
        Layout::rel(1.0, 0.5).anchor(Anchor::BottomCenter),
        StyleRef::Default,
    );
    ui.set_list_spacing(specs, 5);
    ui.set_list_selectable(specs, false);
    ui.recompute();
    let small = ui.rect(parent).w < 350;
    let width = fill_sub_text(ui, specs, t, sub, vanilla, small);
    // A long text brings the scroll bar, which takes some of the width the
    // lines were wrapped for.
    ui.recompute();
    ui.recompute();
    let content = ui.list_content(specs);
    if ui.rect(content).w != width {
        for old in ui.children(content) {
            ui.remove(old);
        }
        ui.set_list_scroll_always(specs, true);
        ui.recompute();
        fill_sub_text(ui, specs, t, sub, vanilla, small);
    }
    image_button
}

/// Name, class, specifications and description of a submarine as the rows
/// of a list; returns the width they were made for.
fn fill_sub_text(
    ui: &mut Ui,
    specs: NodeId,
    t: &dyn MenuTexts,
    sub: &SubInfo,
    vanilla: bool,
    small: bool,
) -> i32 {
    let content = ui.list_content(specs);
    let width = ui.rect(content).w;
    let font = if small { "SmallFont" } else { "Font" };
    let name = ui.text(
        Some(content),
        Layout::abs(width, 0),
        &sub_display_name(t, sub),
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(name, Some("LargeFont"), false, None);
    ui.set_auto_scale(name, true, false);
    let h = ui.fit_text_height(name);
    let scale = ui.scale().scale;
    ui.set_abs_size(name, [width, h + (11.0 * scale) as i32 / 2]);
    ui.set_focusable(name, false);
    let class = spec_text(
        ui,
        content,
        0.6,
        &class_text(t, sub),
        "SubHeadingFont",
        false,
    );
    ui.set_auto_scale(class, true, false);
    ui.set_tooltip(
        class,
        Some(format!(
            "{}\n\n{}",
            t.game("submarinetierandclass.description"),
            t.game(&format!("submarineclass.{}.description", sub.class.key()))
        )),
    );
    fill_specs(ui, content, t, sub, vanilla, font);
    width
}

/// Internal-name tie order (§4.4, §10.2): ordinal, i.e. UTF-16 code unit
/// order, as the original's culture comparison is under invariant
/// globalization (uppercase before lowercase).
pub(crate) fn compare_names(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Category filter (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    All,
    Vanilla,
    Custom,
}

/// The New Game panel.
#[derive(Debug)]
pub struct NewGamePanel {
    data: NewGameData,
    pager: NodeId,
    pages: [NodeId; 2],
    page: usize,
    scroll: f32,
    step_time: f32,
    save_name: NodeId,
    seed: NodeId,
    category_drop: NodeId,
    category: Category,
    search: NodeId,
    placeholder: NodeId,
    clear: NodeId,
    list: NodeId,
    /// List entries (in list order) → index into `data.subs`.
    entries: Vec<(NodeId, usize)>,
    selected: Option<usize>,
    preview: NodeId,
    /// The image of the shown submarine: a click opens its preview.
    preview_button: Option<NodeId>,
    balance: NodeId,
    settings_button: NodeId,
    next: NodeId,
    crew: CrewPage,
    back: NodeId,
    start: NodeId,
    window: Option<SettingsWindow>,
    pending_start: Option<StartRequest>,
}

impl NewGamePanel {
    /// Builds the setup into the New Game frame (§1.1).
    pub fn build(ui: &mut Ui, frame: NodeId, t: &dyn MenuTexts, data: NewGameData) -> Self {
        // `main-menu.md` §5.9: a stretching group with the InnerFrame.
        let host = ui.group(
            Some(frame),
            Layout::rel(0.9, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(host, 0, 0.02, true);
        let inner = ui.frame(
            Some(host),
            Layout::rel(1.0, 0.95),
            StyleRef::Named("InnerFrame"),
        );
        ui.recompute();
        let pager = ui.frame(Some(inner), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(pager, false);
        ui.set_clip_children(pager, true);
        let page = |ui: &mut Ui, x: f32| {
            let p = ui.frame(
                Some(pager),
                Layout::rel(1.0, 1.0).rel_offset(x, 0.0),
                StyleRef::None,
            );
            ui.set_focusable(p, false);
            let layout = ui.group(
                Some(p),
                Layout::rel(0.95, 0.95).anchor(Anchor::Center),
                false,
                Anchor::TopLeft,
            );
            (p, layout)
        };
        let (page0, layout0) = page(ui, 0.0);
        let (page1, layout1) = page(ui, 1.0);

        // §4.1 Page 0.
        ui.set_group(layout0, 0, 0.02, false);
        let columns = ui.group(Some(layout0), Layout::rel(1.0, 0.9), true, Anchor::TopLeft);
        ui.set_group(columns, 0, 0.02, true);
        let left = ui.group(Some(columns), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(left, 0, 0.015, true);
        let right = ui.group(Some(columns), Layout::rel(1.5, 1.0), false, Anchor::TopLeft);
        ui.set_group(right, 0, 0.015, true);
        let min20 = |h: f32| Layout::rel(1.0, h).limits([0, 20], [i32::MAX, i32::MAX]);
        let label = |ui: &mut Ui, key: &str| {
            let l = ui.text(
                Some(left),
                min20(0.02),
                &t.game(key),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(l, Some("SubHeadingFont"), false, None);
        };
        label(ui, "SaveName");
        let save_name = ui.text_box(
            Some(left),
            min20(0.05),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        label(ui, "MapSeed");
        let seed = ui.text_box(
            Some(left),
            min20(0.05),
            &random_seed(),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        label(ui, "SelectedSub");
        let categories = [
            t.game("clientpermission.all"),
            t.game("servertag.modded.false"),
            t.game("customrank"),
        ];
        let category_drop = ui.drop_down(
            Some(left),
            Layout::rel(1.0, 0.02),
            &categories,
            Some(0),
            StyleRef::Default,
        );
        let filter_row = ui.group(Some(left), Layout::rel(1.0, 0.05), true, Anchor::CenterLeft);
        ui.set_group(filter_row, 0, 0.0, true);
        // The placeholder is an earlier sibling, so it lies under the box
        // (§4.2, quirk §11.9).
        let placeholder = ui.text(
            Some(filter_row),
            Layout::rel(0.001, 1.0),
            &t.game("serverlog.filter"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_focusable(placeholder, false);
        let search = ui.text_box(
            Some(filter_row),
            Layout::rel(1.0, 1.0).anchor(Anchor::CenterRight),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        let (search_frame, icon) = ui.text_box_parts(search).unwrap_or((search, None));
        if let Some(icon) = icon {
            ui.set_visible(icon, false);
        }
        let clear = ui.button(
            Some(search_frame),
            Layout::rel(0.6, 0.6)
                .anchor(Anchor::CenterRight)
                .offset(5, 0)
                .basis(ScaleBasis::BothHeight),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUICancelButton"),
        );
        let list = ui.list_box(Some(left), Layout::rel(1.0, 0.65), StyleRef::Default);
        let preview = ui.group(Some(right), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(preview, 0, 0.0, true);

        // §4.7 Button row.
        let row = ui.group(
            Some(layout0),
            Layout::rel(1.0, 0.08),
            true,
            Anchor::BottomLeft,
        );
        ui.set_group(row, 0, 0.025, false);
        let balance = ui.text(
            Some(row),
            Layout::rel(0.3, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        if let Some(green) = ui.resources().styles.color("Green") {
            ui.set_text_color(balance, green);
        }
        let settings_button = ui.button(
            Some(row),
            Layout::rel(0.25, 1.0).anchor(Anchor::CenterLeft),
            &t.game("SettingsButton"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        let next = ui.button(
            Some(row),
            Layout::rel(0.4, 1.0).anchor(Anchor::BottomRight),
            &t.game("Next"),
            Alignment::CENTER,
            StyleRef::Default,
        );

        // §6.2 Page 1.
        ui.set_group(layout1, 0, 0.01, false);
        let header = ui.text(
            Some(layout1),
            Layout::rel(1.0, 0.04),
            &t.game("Crew"),
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(header, Some("SubHeadingFont"), false, None);
        let crew_list = ui.list_box(Some(layout1), Layout::rel(1.0, 0.86), StyleRef::Default);
        ui.set_list_selectable(crew_list, false);
        ui.recompute();
        // One full-size item holding the columns side by side.
        let crew_row = ui.group(
            Some(ui.list_content(crew_list)),
            Layout::rel(1.0, 1.0),
            true,
            Anchor::TopLeft,
        );
        ui.set_focusable(crew_row, false);
        let row1 = ui.group(
            Some(layout1),
            Layout::rel(1.0, 0.08),
            true,
            Anchor::BottomLeft,
        );
        ui.set_group(row1, 0, 0.2, false);
        let back = ui.button(
            Some(row1),
            Layout::rel(0.4, 1.0).anchor(Anchor::BottomRight),
            &t.game("Back"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        let start = ui.button(
            Some(row1),
            Layout::rel(0.4, 1.0).anchor(Anchor::BottomRight),
            &t.game("StartCampaignButton"),
            Alignment::CENTER,
            StyleRef::Default,
        );

        let crew = CrewPage::new(crew_row, data.art.clone(), data.names.clone());
        Self {
            data,
            pager,
            pages: [page0, page1],
            page: 0,
            scroll: 0.0,
            step_time: 0.0,
            save_name,
            seed,
            category_drop,
            category: Category::All,
            search,
            placeholder,
            clear,
            list,
            entries: Vec::new(),
            selected: None,
            preview,
            preview_button: None,
            balance,
            settings_button,
            next,
            crew,
            back,
            start,
            window: None,
            pending_start: None,
        }
    }

    fn initial_money(&self) -> i32 {
        self.data.presets.initial_money(&self.data.settings)
    }

    /// Opening the panel (§1.2).
    pub fn open(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        self.randomize_crew(ui, t);
        self.set_page(ui, 0);
        let base = t
            .game_opt("SaveFile.DefaultName")
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Save".to_owned());
        let name = numbered_save_name(&self.data.save_folder, &base);
        ui.set_text_box_text(self.save_name, &filter_save_name(&name));
        ui.set_text_box_text(self.seed, &random_seed());
        self.rebuild_list(ui, t);
    }

    fn set_page(&mut self, ui: &mut Ui, page: usize) {
        self.page = page;
        for (i, p) in self.pages.into_iter().enumerate() {
            // Only the current page takes the mouse; the clipping container
            // keeps the other one out of view (Abyssal: the original's
            // focus flags are not reproduced, quirk §11.3).
            ui.set_visible(p, i == page || (self.scroll - i as f32).abs() < 1.0);
        }
    }

    // ---- page 0: submarine list (§4.3–4.6) ---------------------------------

    fn listed(&self, entry: &SubEntry) -> bool {
        let sub = &entry.info;
        sub.campaign_listable()
            && match self.category {
                Category::All => !entry.downloaded,
                Category::Vanilla => entry.vanilla,
                Category::Custom => !entry.vanilla,
            }
    }

    fn rebuild_list(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        let money = self.initial_money();
        let mut order: Vec<usize> = (0..self.data.subs.len())
            .filter(|&i| self.listed(&self.data.subs[i]))
            .collect();
        let key = |i: usize| {
            let s = &self.data.subs[i].info;
            i64::from(s.price) + if s.campaign_compatible() { 0 } else { 100_000 }
        };
        order.sort_by(|&a, &b| {
            key(a).cmp(&key(b)).then_with(|| {
                compare_names(&self.data.subs[a].info.name, &self.data.subs[b].info.name)
            })
        });
        let content = ui.list_content(self.list);
        for child in ui.children(content) {
            ui.remove(child);
        }
        ui.select_list_item(self.list, usize::MAX);
        self.entries.clear();
        ui.recompute();
        for &i in &order {
            if !self.data.subs[i].info.campaign_compatible() {
                continue;
            }
            let entry = self.build_entry(ui, t, content, i, money);
            self.entries.push((entry, i));
        }
        let affordable: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&i| {
                let s = &self.data.subs[i].info;
                s.campaign_compatible() && s.price <= money
            })
            .collect();
        if !affordable.is_empty() {
            let pick = affordable[fastrand::usize(..affordable.len())];
            self.select_sub(ui, t, pick);
        }
    }

    fn required_installed(&self, sub: &SubInfo) -> bool {
        sub.required_packages.iter().all(|name| {
            self.data.packages.iter().any(|p| {
                p.name.eq_ignore_ascii_case(name)
                    || p.alt_names.iter().any(|a| a.eq_ignore_ascii_case(name))
            })
        })
    }

    /// One list entry (§4.4).
    fn build_entry(
        &self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: NodeId,
        index: usize,
        money: i32,
    ) -> NodeId {
        let entry = &self.data.subs[index];
        let sub = &entry.info;
        let styles = Arc::clone(&ui.resources().styles);
        let named = |n: &str| styles.color(n).unwrap_or(Color::WHITE);
        let mut color = match &entry.origin {
            SubOrigin::Vanilla => named("TextColorNormal"),
            SubOrigin::Dlc(_, accent) => accent
                .as_deref()
                .and_then(|a| styles.parse_color(a).ok())
                .unwrap_or(Color::WHITE),
            SubOrigin::Local(_) | SubOrigin::Unknown => named("TextColorBright"),
            SubOrigin::Workshop(_) => {
                crate::color::xna_color("MediumPurple").unwrap_or(Color::WHITE)
            }
        };
        let mut tip = vec![sub_description(t, sub)];
        match &entry.origin {
            SubOrigin::Vanilla => {}
            SubOrigin::Dlc(name, _) | SubOrigin::Local(name) | SubOrigin::Workshop(name) => {
                tip.push(name.clone());
            }
            SubOrigin::Unknown => tip.push(format!(
                "\u{2016}color:gui.Red\u{2016}{}\u{2016}end\u{2016}",
                t.game("UnknownPackage")
            )),
        }
        let required = self.required_installed(sub);
        if !required {
            tip.push(format!(
                "\n\u{2016}color:gui.Red\u{2016}{}\u{2016}end\u{2016}",
                t.game("ContentPackageMismatch")
            ));
            color = color.scale(0.8);
        }
        let item = ui.text(
            Some(content),
            Layout::rel(1.0, 0.15).limits([0, 30], [i32::MAX, i32::MAX]),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Named("ListBoxElement"),
        );
        let tip: Vec<String> = tip.into_iter().filter(|s| !s.is_empty()).collect();
        if !tip.is_empty() {
            ui.set_rich_tooltip(item, Some(tip.join("\n")));
        }
        // Truncated once, to the width minus the info column allowance.
        let rect = ui.rect(item);
        ui.set_abs_size(item, [rect.w - 65, rect.h]);
        ui.set_text_truncated(item, &sub_display_name(t, sub));
        ui.set_abs_size(item, [rect.w, rect.h]);
        ui.set_text_color(item, color);
        let unaffordable = sub.price > money;
        if unaffordable {
            ui.set_strikethrough(item, Some((2.0, 5.0)));
            ui.set_focusable(item, false);
        }
        let info = ui.group(
            Some(item),
            Layout::rel(0.5, 1.0).anchor(Anchor::CenterRight),
            false,
            Anchor::TopLeft,
        );
        ui.set_focusable(info, false);
        let price = ui.text(
            Some(info),
            Layout::rel(1.0, 0.5),
            &t.game("currencyformat")
                .replace("[credits]", &group_thousands(i64::from(sub.price))),
            Alignment::BOTTOM_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(price, Some("SmallFont"), false, None);
        ui.set_text_color(
            price,
            named(if unaffordable {
                "Red"
            } else {
                "TextColorNormal"
            })
            .scale(0.8),
        );
        ui.set_focusable(price, false);
        let class = ui.text(
            Some(info),
            Layout::rel(1.0, 0.5),
            &t.game(&format!("submarineclass.{}", sub.class.key())),
            Alignment::TOP_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(class, Some("SmallFont"), false, None);
        ui.set_text_color(
            class,
            named(if sub.campaign_compatible() {
                "TextColorNormal"
            } else {
                "Red"
            })
            .scale(0.8),
        );
        ui.set_focusable(class, false);
        item
    }

    fn apply_search(&self, ui: &mut Ui, t: &dyn MenuTexts) {
        let filter = ui.text_box_text(self.search).to_lowercase();
        for (item, i) in &self.entries {
            let name = sub_display_name(t, &self.data.subs[*i].info).to_lowercase();
            ui.set_visible(*item, filter.is_empty() || name.contains(&filter));
        }
    }

    /// Selecting a submarine (§4.6).
    fn select_sub(&mut self, ui: &mut Ui, t: &dyn MenuTexts, index: usize) {
        for child in ui.children(self.preview) {
            ui.remove(child);
        }
        self.preview_button = None;
        let money = self.initial_money();
        if self.data.subs[index].info.price > money {
            self.set_page(ui, 0);
            ui.set_enabled(self.next, false);
            if let Some(pos) = self
                .selected
                .and_then(|s| self.entries.iter().position(|e| e.1 == s))
            {
                ui.select_list_item(self.list, pos);
            }
            return;
        }
        self.selected = Some(index);
        if let Some(pos) = self.entries.iter().position(|e| e.1 == index) {
            ui.select_list_item(self.list, pos);
        }
        ui.set_enabled(self.next, true);
        self.build_preview(ui, t, index);
    }

    /// The preview window (§4.6).
    fn build_preview(&mut self, ui: &mut Ui, t: &dyn MenuTexts, index: usize) {
        let entry = &self.data.subs[index];
        let sub = &entry.info;
        let preview = entry.preview.clone().or_else(|| {
            self.data
                .subs
                .iter()
                .find(|s| s.info.name.eq_ignore_ascii_case(&sub.name) && s.preview.is_some())
                .and_then(|s| s.preview.clone())
        });
        let button = sub_window(ui, self.preview, t, sub, entry.vanilla, preview.as_deref());
        self.preview_button = Some(button);
    }

    /// The button that opens the preview of the shown submarine.
    pub fn preview_button(&self) -> Option<NodeId> {
        self.preview_button
    }

    // ---- page 1: crew (§6) -------------------------------------------------

    /// §6.1: a new crew and its columns.
    fn randomize_crew(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        self.crew.randomize(ui, t, &self.data.jobs);
    }

    /// Draws the panel's custom components (portraits, colour swatches,
    /// head button outlines); pass to [`Ui::draw_with`].
    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut crate::draw::UiDrawList) {
        self.crew.draw_custom(ui, id, list);
    }

    // ---- start (§7) --------------------------------------------------------

    fn start_checks(&mut self, ui: &mut Ui, t: &dyn MenuTexts) -> Vec<NewGameAction> {
        let typed = ui.text_box_text(self.save_name);
        if typed.trim().is_empty() {
            ui.flash(self.save_name, None);
            return Vec::new();
        }
        let Some(index) = self.selected else {
            return Vec::new();
        };
        let sub = self.data.subs[index].info.clone();
        if !sub.campaign_compatible() {
            return vec![NewGameAction::Message(
                "error".to_owned(),
                "undefinedsubmarineselected".to_owned(),
            )];
        }
        if abyssal_formats::parse_sub(&std::fs::read(&sub.path).unwrap_or_default()).is_err() {
            // §7.1 step 4: an unreadable sub cannot be hashed.
            if let Some((item, _)) = self.entries.iter().find(|e| e.1 == index) {
                let dark = crate::color::xna_color("DarkRed").unwrap_or(Color::BLACK);
                ui.set_text_color(*item, dark.scale(0.8));
                ui.set_focusable(*item, false);
            }
            ui.select_list_item(self.list, usize::MAX);
            self.selected = None;
            return Vec::new();
        }
        let base = if typed == DEFAULT_NAME {
            t.game_opt("SaveFile.DefaultName")
                .unwrap_or_else(|| "Save".to_owned())
        } else {
            typed
        };
        let name = numbered_save_name(&self.data.save_folder, &base);
        let request = StartRequest {
            sub: sub.path.clone(),
            save_path: self.data.save_folder.join(format!("{name}.save")),
            seed: ui.text_box_text(self.seed),
            settings: self.data.settings.clone(),
            crew: self.crew.choices(&self.data.jobs),
        };
        let missing: Vec<String> = sub
            .required_packages
            .iter()
            .filter(|n| {
                !self.data.packages.iter().any(|p| {
                    p.name.eq_ignore_ascii_case(n)
                        || p.alt_names.iter().any(|a| a.eq_ignore_ascii_case(n))
                })
            })
            .cloned()
            .collect();
        if !missing.is_empty() {
            self.pending_start = Some(request);
            return vec![NewGameAction::Confirm(StartConfirm::MissingPackages(
                missing,
            ))];
        }
        if sub.shuttle {
            self.pending_start = Some(request);
            return vec![NewGameAction::Confirm(StartConfirm::Shuttle)];
        }
        vec![NewGameAction::Start(Box::new(request))]
    }

    /// The answer to a [`StartConfirm`] (`yes` = the first button).
    pub fn answer(&mut self, yes: bool) -> Vec<NewGameAction> {
        match self.pending_start.take() {
            Some(request) if yes => vec![NewGameAction::Start(Box::new(request))],
            _ => Vec::new(),
        }
    }

    // ---- update (§8) -------------------------------------------------------

    /// Handles this update's events and animates the page switch.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        dt: f32,
        t: &dyn MenuTexts,
    ) -> Vec<NewGameAction> {
        let mut actions = Vec::new();
        if let Some(window) = &mut self.window {
            if let Some(settings) = window.update(ui, events, t, dt) {
                let window = self.window.take();
                if let Some(w) = window {
                    w.close(ui);
                }
                let old_money = self.initial_money();
                let previous = self.selected;
                self.data.settings = settings.clone();
                if self.initial_money() != old_money {
                    self.rebuild_list(ui, t);
                    if let Some(p) = previous
                        && self.data.subs[p].info.price <= self.initial_money()
                        && self.entries.iter().any(|e| e.1 == p)
                    {
                        self.select_sub(ui, t, p);
                    }
                }
                actions.push(NewGameAction::SettingsChanged(Box::new(settings)));
            }
            return actions;
        }
        for event in events {
            if self.crew.handle(ui, t, event) {
                continue;
            }
            match *event {
                UiEvent::Clicked(id) if id == self.next => self.set_page(ui, 1),
                UiEvent::Clicked(id) if id == self.back => self.set_page(ui, 0),
                UiEvent::Clicked(id) if Some(id) == self.preview_button => {
                    actions.extend(self.selected.map(NewGameAction::Preview));
                }
                UiEvent::Clicked(id) if id == self.settings_button => {
                    self.window = Some(SettingsWindow::open(
                        ui,
                        t,
                        &self.data.settings,
                        Arc::clone(&self.data.presets),
                        &self.data.item_sets,
                    ));
                }
                UiEvent::Clicked(id) if id == self.start => {
                    actions.extend(self.start_checks(ui, t));
                }
                UiEvent::Clicked(id) if id == self.clear => {
                    ui.set_text_box_text(self.search, "");
                    ui.flash(self.search, Some(Color::WHITE));
                    self.apply_search(ui, t);
                }
                UiEvent::TextChanged(id) if id == self.search => self.apply_search(ui, t),
                UiEvent::TextChanged(id) if id == self.save_name => {
                    let text = ui.text_box_text(id);
                    let clean = filter_save_name(&text);
                    if clean != text {
                        ui.set_text_box_text(id, &clean);
                    }
                }
                UiEvent::Chosen(id, index) if id == self.category_drop => {
                    ui.set_text_box_text(self.search, "");
                    self.apply_search(ui, t);
                    self.category =
                        [Category::All, Category::Vanilla, Category::Custom][index.min(2)];
                    self.rebuild_list(ui, t);
                }
                UiEvent::Chosen(id, position) if id == self.list => {
                    if let Some(&(_, index)) = self.entries.get(position) {
                        self.select_sub(ui, t, index);
                    }
                }
                _ => {}
            }
        }
        // §8.1 step 2: head lists, previews, portraits.
        self.crew.update(ui);
        // §4.2: the placeholder shows while the search box is unfocused.
        let show = ui.keyboard_focus() != Some(self.search);
        if ui.is_visible(self.placeholder) != show {
            ui.set_visible(self.placeholder, show);
        }
        // §4.7: the live starting balance.
        let price = self.selected.map_or(0, |i| self.data.subs[i].info.price);
        let left = (self.initial_money() - price).max(0);
        let balance = t
            .game("campaignstartingmoney")
            .replace("[money]", &group_thousands(i64::from(left)));
        ui.set_text(self.balance, &balance);
        // §8.1: the page scroll moves 20 % per 60 Hz step and snaps.
        self.step_time += dt;
        let target = self.page as f32;
        while self.step_time >= 1.0 / 60.0 {
            self.step_time -= 1.0 / 60.0;
            self.scroll += (target - self.scroll) * 0.2;
            if (target - self.scroll).abs() < 0.001 {
                self.scroll = target;
            }
        }
        for (i, p) in self.pages.into_iter().enumerate() {
            ui.set_rel_offset(p, [i as f32 - self.scroll, 0.0]);
            ui.set_visible(p, i == self.page || (self.scroll - i as f32).abs() < 1.0);
        }
        let _ = self.pager;
        actions
    }
}
