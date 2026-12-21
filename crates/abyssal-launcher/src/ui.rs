// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The launcher's egui layout.

use abyssal_config::default_worker_threads;
use abyssal_content::PackageOrigin;
use abyssal_platform::InstallSource;
use egui::{
    Align, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, RichText, Sense,
};
use egui_phosphor::regular as icon;

use crate::app::{LauncherState, Tab, logs_dir};
use crate::theme::{self, ACCENT, BOLD, CARD, DIM, ERROR, OK, SIDEBAR, WARN};

fn tab_icon(tab: Tab) -> &'static str {
    match tab {
        Tab::Play => icon::PLAY,
        Tab::Install => icon::HARD_DRIVES,
        Tab::Mods => icon::PUZZLE_PIECE,
        Tab::Graphics => icon::MONITOR,
        Tab::Performance => icon::GAUGE,
        Tab::Audio => icon::SPEAKER_HIGH,
        Tab::Language => icon::TRANSLATE,
        Tab::Diagnostics => icon::BUG,
        Tab::About => icon::INFO,
    }
}

fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name(BOLD.into())))
}

/// A rounded card with a title row.
fn card<R>(
    ui: &mut egui::Ui,
    title_icon: &str,
    title: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title_icon).color(ACCENT).size(18.0));
                ui.label(bold(title, 16.0));
            });
            ui.add_space(4.0);
            // Plain top-down layout: inside `columns` the parent is justified,
            // which would stretch wrapped lines letter by letter.
            ui.with_layout(Layout::top_down(Align::Min), add).inner
        })
        .inner
}

/// A small coloured badge.
fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(color.gamma_multiply(0.22))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(color).small());
        });
}

/// Draws one frame of the launcher.
pub fn draw(ui: &mut egui::Ui, state: &mut LauncherState) {
    state.poll();
    sidebar(ui, state);
    status_bar(ui, state);
    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(theme::BACKGROUND)
                .inner_margin(Margin::symmetric(28, 20)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tab_icon(state.tab)).size(26.0).color(ACCENT));
                ui.label(bold(state.l10n.tr(state.tab.message_id()), 26.0));
            });
            ui.add_space(10.0);
            if let Some(error) = &state.broken_settings {
                ui.colored_label(
                    ERROR,
                    format!(
                        "{} {}",
                        icon::WARNING,
                        state.l10n.tr_args("settings-broken", &[("error", error)])
                    ),
                );
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match state.tab {
                    Tab::Play => play(ui, state),
                    Tab::Install => install(ui, state),
                    Tab::Mods => mods(ui, state),
                    Tab::Graphics => graphics(ui, state),
                    Tab::Performance => performance(ui, state),
                    Tab::Audio => audio(ui, state),
                    Tab::Language => language(ui, state),
                    Tab::Diagnostics => diagnostics(ui, state),
                    Tab::About => about(ui, state),
                });
        });
    state.save();
}

fn sidebar(ui: &mut egui::Ui, state: &mut LauncherState) {
    egui::Panel::left("tabs")
        .resizable(false)
        .exact_size(246.0)
        .frame(
            Frame::new()
                .fill(SIDEBAR)
                .inner_margin(Margin::symmetric(12, 18)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::WAVES).size(30.0).color(ACCENT));
                ui.label(bold("Abyssal", 30.0).color(ACCENT));
            });
            ui.add(
                egui::Label::new(
                    RichText::new(state.l10n.tr("app-tagline"))
                        .small()
                        .color(DIM),
                )
                .wrap(),
            );
            ui.add_space(18.0);
            for tab in Tab::ALL {
                let selected = state.tab == tab;
                let text = format!("{}   {}", tab_icon(tab), state.l10n.tr(tab.message_id()));
                let (fill, color) = if selected {
                    (theme::TEAL, Color32::WHITE)
                } else {
                    (Color32::TRANSPARENT, Color32::from_gray(205))
                };
                let button = egui::Button::new(RichText::new(text).color(color).size(15.0))
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .fill(fill)
                    .stroke(egui::Stroke::NONE)
                    .min_size(egui::vec2(ui.available_width(), 36.0));
                let response = ui
                    .with_layout(Layout::top_down_justified(Align::LEFT), |ui| ui.add(button))
                    .inner;
                if response.clicked() {
                    state.tab = tab;
                }
            }
        });
}

fn status_bar(ui: &mut egui::Ui, state: &LauncherState) {
    egui::Panel::bottom("status")
        .exact_size(30.0)
        .frame(
            Frame::new()
                .fill(SIDEBAR)
                .inner_margin(Margin::symmetric(14, 6)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (symbol, color, text) = match (&state.install, &state.scan) {
                    (Err(_), _) => (icon::X_CIRCLE, ERROR, state.l10n.tr("install-not-found")),
                    (Ok(_), None) => (
                        icon::ARROWS_CLOCKWISE,
                        DIM,
                        state.l10n.tr("status-checking"),
                    ),
                    (Ok(_), Some(scan)) => (
                        icon::CHECK_CIRCLE,
                        OK,
                        format!(
                            "Barotrauma {}",
                            scan.game_version
                                .map_or_else(|| "?".to_owned(), |v| v.to_string())
                        ),
                    ),
                };
                ui.label(RichText::new(symbol).color(color));
                ui.label(RichText::new(text).small().color(DIM));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Abyssal {}", abyssal_core::ENGINE_VERSION))
                            .small()
                            .color(DIM),
                    );
                    if let Some(status) = &state.status {
                        ui.label(RichText::new(status).small().color(ACCENT));
                    }
                });
            });
        });
}

fn source_text(state: &LauncherState, source: InstallSource) -> String {
    state.l10n.tr(match source {
        InstallSource::Explicit => "install-source-explicit",
        InstallSource::Environment => "install-source-environment",
        InstallSource::Steam => "install-source-steam",
    })
}

fn install_status(ui: &mut egui::Ui, state: &LauncherState) {
    let t = &state.l10n;
    match &state.install {
        Ok(install) => {
            let version = state
                .scan
                .as_ref()
                .and_then(|s| s.game_version)
                .map_or_else(|| "…".to_owned(), |v| v.to_string());
            let source = source_text(state, install.source);
            ui.label(format!(
                "{} {}",
                RichText::new(icon::CHECK_CIRCLE).text(),
                t.tr_args(
                    "install-found",
                    &[("version", &version), ("source", &source)]
                )
            ));
            if let Some(v) = state.scan.as_ref().and_then(|s| s.game_version)
                && !v.is_supported()
            {
                let target = abyssal_core::SUPPORTED_GAME_VERSIONS
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                ui.colored_label(
                    WARN,
                    format!(
                        "{} {}",
                        icon::WARNING,
                        t.tr_args(
                            "install-version-unsupported",
                            &[("version", &v.to_string()), ("target", &target)]
                        )
                    ),
                );
            }
        }
        Err(reason) => {
            ui.colored_label(
                ERROR,
                format!("{} {}", icon::X_CIRCLE, t.tr("install-not-found")),
            );
            ui.label(RichText::new(t.tr_args("install-invalid", &[("reason", reason)])).color(DIM));
        }
    }
}

fn play(ui: &mut egui::Ui, state: &mut LauncherState) {
    // Title art from the game install, in the UI language's variant.
    if let Some(texture) = state.banner(ui.ctx()) {
        let size = texture.resolution_vec2();
        let width = ui.available_width().min(560.0);
        let height = width * size.y / size.x;
        ui.vertical_centered(|ui| {
            ui.add(egui::Image::new((texture.id(), egui::vec2(width, height))));
        });
        ui.add_space(6.0);
    }
    ui.vertical_centered(|ui| {
        let ready = state.install.is_ok();
        let play = egui::Button::new(
            bold(
                format!("{}  {}", icon::PLAY, state.l10n.tr("play-start")),
                26.0,
            )
            .color(Color32::from_rgb(20, 20, 20)),
        )
        .fill(ACCENT)
        .corner_radius(CornerRadius::same(10))
        .min_size(egui::vec2(280.0, 60.0));
        if ui.add_enabled(ready, play).clicked() {
            state.status = Some(state.l10n.tr("play-starting"));
            state.play();
        }
        if !ready {
            ui.colored_label(WARN, state.l10n.tr("play-needs-install"));
        }
        ui.add_enabled(
            false,
            egui::Button::new(format!(
                "{}  {}",
                icon::HARD_DRIVES,
                state.l10n.tr("play-server")
            )),
        )
        .on_disabled_hover_text(state.l10n.tr("play-not-ready"));
        // `enablesplashscreen` (`video-playback.md` decision D3).
        let intro = state.l10n.tr("play-intro-videos");
        ui.checkbox(&mut state.settings.diagnostics.enable_splash_screen, intro);
    });
    ui.add_space(14.0);

    let t = |id: &str| state.l10n.tr(id);
    let (game_title, content_title, gpu_title, lang_title) = (
        t("card-game"),
        t("card-content"),
        t("card-gpu"),
        t("card-language"),
    );
    ui.columns(2, |cols| {
        card(&mut cols[0], icon::GAME_CONTROLLER, &game_title, |ui| {
            install_status(ui, state)
        });
        card(
            &mut cols[1],
            icon::PACKAGE,
            &content_title,
            |ui| match &state.scan {
                Some(scan) => {
                    let refused = scan.refused();
                    ui.label(state.l10n.tr_args(
                        "content-summary",
                        &[
                            ("packages", &scan.packages.len().to_string()),
                            ("refused", &refused.to_string()),
                        ],
                    ));
                    let dlc = scan.dlc_names();
                    if !dlc.is_empty() {
                        ui.label(
                            RichText::new(
                                state
                                    .l10n
                                    .tr_args("install-dlc", &[("names", &dlc.join(", "))]),
                            )
                            .color(DIM),
                        );
                    }
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(state.l10n.tr("status-checking"));
                    });
                }
            },
        );
    });
    ui.add_space(6.0);
    ui.columns(2, |cols| {
        card(&mut cols[0], icon::GRAPHICS_CARD, &gpu_title, |ui| {
            let chosen = state.settings.graphics.gpu.clone();
            match (&state.gpus, chosen) {
                (_, Some(name)) => {
                    ui.label(name);
                }
                (Some(gpus), None) => match gpus.first() {
                    Some(best) => {
                        ui.label(format!("{} ({})", best.name, state.l10n.tr("gfx-gpu-auto")));
                    }
                    None => {
                        ui.colored_label(ERROR, state.l10n.tr("gfx-no-vulkan"));
                    }
                },
                (None, None) => {
                    ui.spinner();
                }
            }
        });
        card(&mut cols[1], icon::TRANSLATE, &lang_title, |ui| {
            ui.label(state.l10n.language().native);
        });
    });
}

fn install(ui: &mut egui::Ui, state: &mut LauncherState) {
    let title = state.l10n.tr("install-path");
    let shown = state
        .settings
        .game
        .install_dir
        .as_ref()
        .map(|p| p.display().to_string())
        .or_else(|| {
            state
                .install
                .as_ref()
                .ok()
                .map(|i| i.root.display().to_string())
        })
        .unwrap_or_default();
    let (browse, auto) = (
        state.l10n.tr("install-browse"),
        state.l10n.tr("install-auto"),
    );
    let mut action = None;
    card(ui, icon::FOLDER_OPEN, &title, |ui| {
        ui.add(egui::Label::new(RichText::new(shown).monospace()).wrap());
        ui.horizontal(|ui| {
            if ui
                .button(format!("{}  {browse}", icon::FOLDER_OPEN))
                .clicked()
            {
                action = Some(true);
            }
            if ui
                .button(format!("{}  {auto}", icon::MAGNIFYING_GLASS))
                .clicked()
            {
                action = Some(false);
            }
        });
    });
    match action {
        Some(true) => {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                state.settings.game.install_dir = Some(dir);
                state.redetect();
            }
        }
        Some(false) => {
            state.settings.game.install_dir = None;
            state.redetect();
        }
        None => {}
    }
    ui.add_space(8.0);
    let game_title = state.l10n.tr("card-game");
    card(ui, icon::GAME_CONTROLLER, &game_title, |ui| {
        install_status(ui, state);
        if let Some(scan) = &state.scan {
            let dlc = scan.dlc_names();
            if !dlc.is_empty() {
                ui.label(
                    state
                        .l10n
                        .tr_args("install-dlc", &[("names", &dlc.join(", "))]),
                );
            }
        }
    });
}

fn origin_badge(state: &LauncherState, origin: PackageOrigin) -> (String, Color32) {
    let (id, color) = match origin {
        PackageOrigin::Vanilla => ("origin-vanilla", ACCENT),
        PackageOrigin::Dlc => ("origin-dlc", Color32::from_rgb(170, 140, 230)),
        PackageOrigin::Local => ("origin-local", Color32::from_rgb(120, 180, 230)),
        PackageOrigin::Workshop => ("origin-workshop", Color32::from_rgb(110, 200, 200)),
    };
    (state.l10n.tr(id), color)
}

fn mods(ui: &mut egui::Ui, state: &mut LauncherState) {
    let Some(scan) = state.scan.clone() else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(state.l10n.tr("mods-loading"));
        });
        return;
    };
    ui.label(
        RichText::new(state.l10n.tr_args(
            "mods-summary",
            &[
                ("packages", &scan.packages.len().to_string()),
                ("files", &scan.files.to_string()),
                ("refused", &scan.refused().to_string()),
            ],
        ))
        .color(DIM),
    );
    ui.add_space(6.0);
    for package in &scan.packages {
        let (status_icon, status_color) = if !package.refused.is_empty() {
            (icon::X_CIRCLE, ERROR)
        } else if !package.warnings.is_empty() {
            (icon::WARNING, WARN)
        } else {
            (icon::CHECK_CIRCLE, OK)
        };
        Frame::new()
            .fill(CARD)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let id = ui.make_persistent_id(&package.name);
                egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    id,
                    false,
                )
                .show_header(ui, |ui| {
                    ui.label(RichText::new(status_icon).color(status_color).size(18.0));
                    if let Some(position) = package.position {
                        ui.label(RichText::new(format!("{position}.")).monospace().color(DIM));
                    }
                    ui.label(bold(&package.name, 15.0));
                    let (origin, color) = origin_badge(state, package.origin);
                    badge(ui, &origin, color);
                    if package.enabled {
                        badge(ui, &state.l10n.tr("mods-enabled"), OK);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&package.hash).monospace().color(DIM));
                    });
                })
                .body(|ui| {
                    if package.refused.is_empty() {
                        ui.colored_label(OK, state.l10n.tr("mods-accepted"));
                    } else {
                        ui.colored_label(ERROR, state.l10n.tr("mods-refused"));
                        for reason in &package.refused {
                            ui.label(format!("• {reason}"));
                        }
                    }
                    if !package.warnings.is_empty() {
                        ui.label(
                            RichText::new(state.l10n.tr("mods-warnings"))
                                .strong()
                                .color(WARN),
                        );
                        for warning in &package.warnings {
                            ui.label(RichText::new(format!("• {warning}")).color(DIM));
                        }
                    }
                });
            });
        ui.add_space(4.0);
    }
    for note in &scan.notes {
        ui.colored_label(WARN, format!("{} {note}", icon::WARNING));
    }
    for problem in &scan.unreadable {
        ui.colored_label(ERROR, format!("{} {problem}", icon::X_CIRCLE));
    }
    ui.add_space(8.0);
    let title = state.l10n.tr("mods-extra-dirs");
    let (remove_label, add_label) = (state.l10n.tr("mods-remove"), state.l10n.tr("mods-add-dir"));
    let mut remove = None;
    let mut add = false;
    card(ui, icon::STACK, &title, |ui| {
        for (i, dir) in state.settings.game.extra_mod_dirs.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.monospace(dir.display().to_string());
                if ui
                    .small_button(format!("{}  {remove_label}", icon::TRASH))
                    .clicked()
                {
                    remove = Some(i);
                }
            });
        }
        if ui
            .button(format!("{}  {add_label}", icon::FOLDER_PLUS))
            .clicked()
        {
            add = true;
        }
    });
    if let Some(i) = remove {
        state.settings.game.extra_mod_dirs.remove(i);
        state.rescan();
    }
    if add && let Some(dir) = rfd::FileDialog::new().pick_folder() {
        state.settings.game.extra_mod_dirs.push(dir);
        state.rescan();
    }
}

/// A two-column settings grid inside a card.
fn settings_grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([28.0, 12.0])
        .min_col_width(240.0)
        .show(ui, add);
}

/// Texts for the original's settings: the game's own label (and tooltip)
/// in the current language.
struct GameLabels<'a>(&'a LauncherState);

impl GameLabels<'_> {
    fn text(&self, key: &str) -> String {
        self.0.game_text(key).unwrap_or_else(|| key.to_owned())
    }

    fn tip(&self, key: &str) -> Option<String> {
        self.0.game_text(key).filter(|t| !t.trim().is_empty())
    }
}

/// A grid row label with the game's tooltip, if any.
fn row_label(ui: &mut egui::Ui, text: &str, tip: Option<String>) {
    let response = ui.label(text);
    if let Some(tip) = tip {
        response.on_hover_text(tip);
    }
}

fn percent(value: f64) -> String {
    format!("{:.0} %", value * 100.0)
}

/// A slider that snaps like the original's (fixed positions) and does not
/// clamp a stored out-of-range value until the user moves it.
fn snapping_slider<T: egui::emath::Numeric>(
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    step: f64,
    format: impl 'static + Fn(f64) -> String,
) -> egui::Slider<'_> {
    egui::Slider::new(value, range)
        .step_by(step)
        .clamping(egui::SliderClamping::Edits)
        .custom_formatter(move |v, _| format(v))
}

fn needs_install(ui: &mut egui::Ui, state: &LauncherState) -> bool {
    if state.game_text("Resolution").is_some() {
        return false;
    }
    ui.colored_label(
        WARN,
        format!("{} {}", icon::INFO, state.l10n.tr("settings-need-install")),
    );
    true
}

fn graphics(ui: &mut egui::Ui, state: &mut LauncherState) {
    let gpu_title = state.l10n.tr("gfx-gpu");
    let auto_gpu = state.l10n.tr("gfx-gpu-auto");
    let no_vulkan = state.l10n.tr("gfx-no-vulkan");
    let gpus = state.gpus.clone();
    let mut gpu = state.settings.graphics.gpu.clone();
    card(ui, icon::GRAPHICS_CARD, &gpu_title, |ui| match &gpus {
        None => {
            ui.spinner();
        }
        Some(list) if list.is_empty() => {
            ui.colored_label(ERROR, format!("{} {no_vulkan}", icon::X_CIRCLE));
        }
        Some(list) => {
            egui::ComboBox::from_id_salt("gpu")
                .width(420.0)
                .selected_text(gpu.clone().unwrap_or_else(|| auto_gpu.clone()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut gpu, None, &auto_gpu);
                    for g in list {
                        ui.selectable_value(
                            &mut gpu,
                            Some(g.name.clone()),
                            format!("{} ({})", g.name, g.kind),
                        );
                    }
                });
        }
    });
    state.settings.graphics.gpu = gpu;
    ui.add_space(8.0);
    if needs_install(ui, state) {
        return;
    }

    let l = GameLabels(state);
    let titles = (
        l.text("settingstab.graphics"),
        l.text("settingstab.gameplay"),
        state.l10n.tr("gfx-abyssal-extras"),
    );
    let labels = [
        "TargetDisplay",
        "Resolution",
        "DisplayMode",
        "EnableVSync",
        "EnableTextureCompression",
        "ParticleLimit",
        "ChromaticAberration",
        "RadialDistortion",
        "LOSEffect",
        "LightMapScale",
        "VisibleLightLimit",
        "HUDScale",
        "InventoryScale",
        "TextScale",
    ]
    .map(|k| l.text(k));
    let tips = [
        "TargetDisplay.Tooltip",
        "",
        "",
        "EnableVSyncTooltip",
        "EnableTextureCompressionTooltip",
        "",
        "ChromaticAberrationTooltip",
        "RadialDistortionTooltip",
        "",
        "LightMapScaleTooltip",
        "VisibleLightLimitTooltip",
        "",
        "",
        "",
    ]
    .map(|k| if k.is_empty() { None } else { l.tip(k) });
    let mode_labels =
        abyssal_config::DisplayMode::ALL.map(|m| (m, l.text(&m.name().to_ascii_lowercase())));
    let los_labels = abyssal_config::LosMode::ALL.map(|m| {
        let key = format!("LosMode{}", m.name());
        (m, l.text(&key), l.tip(&format!("{key}.tooltip")))
    });
    let unlimited = l.text("unlimited");
    let primary_format = l.text("primarydisplayformat");
    let monitors = state.monitors.clone();
    let extras = (
        state.l10n.tr("gfx-frames-in-flight"),
        state.l10n.tr("gfx-frame-limit"),
    );
    let g = &mut state.settings.graphics;
    let display_index = usize::try_from(g.display)
        .ok()
        .filter(|i| *i < monitors.len())
        .unwrap_or(0);
    let desktop = monitors
        .get(display_index)
        .map_or(state.monitor_size.unwrap_or((1920, 1080)), |m| m.size);
    let auto_label = state.l10n.tr_args(
        "gfx-resolution-auto",
        &[("size", &format!("{}×{}", desktop.0, desktop.1))],
    );

    card(ui, icon::MONITOR, &titles.0, |ui| {
        settings_grid(ui, "graphics", |ui| {
            row_label(ui, &labels[0], tips[0].clone());
            let monitor_name = |i: usize, m: &crate::app::MonitorInfo| {
                // The original labels index 0 as the primary display (settings.md §7.2).
                if i == 0 {
                    primary_format
                        .replace("[num]", &i.to_string())
                        .replace("[name]", &m.name)
                } else {
                    format!("{i}: {}", m.name)
                }
            };
            egui::ComboBox::from_id_salt("display")
                .width(320.0)
                .selected_text(
                    monitors
                        .get(display_index)
                        .map_or_else(String::new, |m| monitor_name(display_index, m)),
                )
                .show_ui(ui, |ui| {
                    for (i, m) in monitors.iter().enumerate() {
                        ui.selectable_value(&mut g.display, i as i32, monitor_name(i, m));
                    }
                });
            ui.end_row();

            row_label(ui, &labels[1], tips[1].clone());
            let current = if g.auto_size() {
                auto_label.clone()
            } else {
                format!("{}×{}", g.width, g.height)
            };
            egui::ComboBox::from_id_salt("resolution")
                .width(320.0)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(g.auto_size(), &auto_label).clicked() {
                        (g.width, g.height) = (0, 0);
                    }
                    let list = monitors
                        .get(display_index)
                        .map_or_else(Vec::new, |m| m.resolutions.clone());
                    for (w, h) in list {
                        let selected =
                            !g.auto_size() && (g.width, g.height) == (w as i32, h as i32);
                        if ui.selectable_label(selected, format!("{w}×{h}")).clicked() {
                            (g.width, g.height) = (w as i32, h as i32);
                        }
                    }
                });
            ui.end_row();

            row_label(ui, &labels[2], tips[2].clone());
            egui::ComboBox::from_id_salt("display-mode")
                .selected_text(
                    mode_labels
                        .iter()
                        .find(|(m, _)| *m == g.display_mode)
                        .map_or("", |(_, t)| t.as_str()),
                )
                .show_ui(ui, |ui| {
                    for (mode, text) in &mode_labels {
                        ui.selectable_value(&mut g.display_mode, *mode, text);
                    }
                });
            ui.end_row();

            for (i, value) in [(3, &mut g.vsync), (4, &mut g.compress_textures)] {
                row_label(ui, &labels[i], tips[i].clone());
                ui.checkbox(value, "");
                ui.end_row();
            }

            row_label(ui, &labels[5], tips[5].clone());
            ui.add(snapping_slider(
                &mut g.particle_limit,
                100..=1500,
                100.0,
                |v| format!("{v:.0}"),
            ));
            ui.end_row();

            for (i, value) in [
                (6, &mut g.chromatic_aberration),
                (7, &mut g.radial_distortion),
            ] {
                row_label(ui, &labels[i], tips[i].clone());
                ui.checkbox(value, "");
                ui.end_row();
            }

            row_label(ui, &labels[8], tips[8].clone());
            egui::ComboBox::from_id_salt("los")
                .selected_text(
                    los_labels
                        .iter()
                        .find(|(m, ..)| *m == g.los_mode)
                        .map_or("", |(_, t, _)| t.as_str()),
                )
                .show_ui(ui, |ui| {
                    for (mode, text, tip) in &los_labels {
                        let response = ui.selectable_value(&mut g.los_mode, *mode, text);
                        if let Some(tip) = tip {
                            response.on_hover_text(tip);
                        }
                    }
                });
            ui.end_row();

            row_label(ui, &labels[9], tips[9].clone());
            ui.add(snapping_slider(
                &mut g.lightmap_scale,
                0.5..=1.0,
                0.05,
                percent,
            ));
            ui.end_row();

            // 10…510 in steps of 25; above 500 means unlimited (stored as int max).
            row_label(ui, &labels[10], tips[10].clone());
            let mut shown = g.visible_light_limit.clamp(10, 510);
            let unlimited_text = unlimited.clone();
            let changed = ui
                .add(snapping_slider(&mut shown, 10..=510, 25.0, move |v| {
                    if v > 500.0 {
                        unlimited_text.clone()
                    } else {
                        format!("{v:.0}")
                    }
                }))
                .changed();
            if changed {
                g.visible_light_limit = if shown > 500 {
                    abyssal_config::UNLIMITED_LIGHTS
                } else {
                    shown
                };
            }
            ui.end_row();
        });
    });
    ui.add_space(8.0);
    card(ui, icon::TEXT_AA, &titles.1, |ui| {
        settings_grid(ui, "scales", |ui| {
            for (i, value) in [
                (11, &mut g.hud_scale),
                (12, &mut g.inventory_scale),
                (13, &mut g.text_scale),
            ] {
                row_label(ui, &labels[i], None);
                ui.add(snapping_slider(value, 0.75..=1.25, 0.01, percent));
                ui.end_row();
            }
        });
    });
    ui.add_space(8.0);
    card(ui, icon::LIGHTNING, &titles.2, |ui| {
        settings_grid(ui, "extras", |ui| {
            ui.label(&extras.0);
            ui.add(egui::Slider::new(&mut g.frames_in_flight, 1..=3));
            ui.end_row();
            ui.label(&extras.1);
            ui.add(egui::DragValue::new(&mut g.frame_limit).range(0..=1000));
            ui.end_row();
        });
    });
}

fn performance(ui: &mut egui::Ui, state: &mut LauncherState) {
    let auto_count = default_worker_threads();
    let cores = std::thread::available_parallelism().map_or(2, usize::from);
    let auto = state
        .l10n
        .tr_args("perf-threads-auto", &[("count", &auto_count.to_string())]);
    let (threads_label, async_label, title) = (
        state.l10n.tr("perf-threads"),
        state.l10n.tr("perf-async"),
        state.l10n.tr("tab-performance"),
    );
    let p = &mut state.settings.performance;
    card(ui, icon::CPU, &title, |ui| {
        settings_grid(ui, "performance", |ui| {
            ui.label(threads_label);
            ui.vertical(|ui| {
                let mut automatic = p.worker_threads.is_none();
                if ui.checkbox(&mut automatic, auto).changed() {
                    p.worker_threads = if automatic { None } else { Some(auto_count) };
                }
                if let Some(n) = &mut p.worker_threads {
                    ui.add(egui::Slider::new(n, 1..=cores.max(2)));
                }
            });
            ui.end_row();
            ui.label(async_label);
            ui.checkbox(&mut p.async_loading, "");
            ui.end_row();
        });
    });
}

fn audio(ui: &mut egui::Ui, state: &mut LauncherState) {
    if needs_install(ui, state) {
        return;
    }
    let l = GameLabels(state);
    let titles = (l.text("settingstab.audio"), l.text("settingstab.voicechat"));
    let text = |k: &str| l.text(k);
    let labels = [
        "MusicVolume",
        "SoundVolume",
        "UiSoundVolume",
        "MuteOnFocusLost",
        "DynamicRangeCompression",
        "AudioOutputDevice",
        "VCInputMode",
        "VoiceChatVolume",
        "CutoffPrevention",
        "MicrophoneVolume",
        "DirectionalVoiceChat",
        "VoipAttenuation",
        "NoiseGateThreshold",
        "AudioInputDevice",
    ]
    .map(text);
    let tips = [
        "",
        "",
        "",
        "MuteOnFocusLostTooltip",
        "DynamicRangeCompressionTooltip",
        "",
        "",
        "",
        "CutoffPreventionTooltip",
        "",
        "DirectionalVoiceChatTooltip",
        "VoipAttenuationTooltip",
        "",
        "",
    ]
    .map(|k| if k.is_empty() { None } else { l.tip(k) });
    let modes = abyssal_config::VoiceMode::ALL.map(|m| {
        let key = format!("VoiceMode.{}", m.name());
        (m, l.text(&key), l.tip(&format!("{key}Tooltip")))
    });
    let later = state.l10n.tr("audio-devices-later");
    let a = &mut state.settings.audio;
    card(ui, icon::SPEAKER_HIGH, &titles.0, |ui| {
        settings_grid(ui, "audio", |ui| {
            for (i, value) in [
                (0, &mut a.music_volume),
                (1, &mut a.sound_volume),
                (2, &mut a.ui_volume),
            ] {
                row_label(ui, &labels[i], None);
                ui.add(snapping_slider(value, 0.0..=1.0, 0.01, percent));
                ui.end_row();
            }
            for (i, value) in [
                (3, &mut a.mute_on_focus_lost),
                (4, &mut a.dynamic_range_compression),
            ] {
                row_label(ui, &labels[i], tips[i].clone());
                ui.checkbox(value, "");
                ui.end_row();
            }
            row_label(ui, &labels[5], None);
            ui.label(RichText::new(&later).color(DIM));
            ui.end_row();
        });
    });
    ui.add_space(8.0);
    card(ui, icon::MICROPHONE, &titles.1, |ui| {
        settings_grid(ui, "voice", |ui| {
            row_label(ui, &labels[6], None);
            egui::ComboBox::from_id_salt("voice-mode")
                .selected_text(
                    modes
                        .iter()
                        .find(|(m, ..)| *m == a.voice_setting)
                        .map_or("", |(_, t, _)| t.as_str()),
                )
                .show_ui(ui, |ui| {
                    for (mode, text, tip) in &modes {
                        let response = ui.selectable_value(&mut a.voice_setting, *mode, text);
                        if let Some(tip) = tip {
                            response.on_hover_text(tip);
                        }
                    }
                });
            ui.end_row();
            row_label(ui, &labels[7], None);
            ui.add(snapping_slider(
                &mut a.voice_chat_volume,
                0.0..=2.0,
                0.01,
                percent,
            ));
            ui.end_row();
            row_label(ui, &labels[8], tips[8].clone());
            ui.add(snapping_slider(
                &mut a.voice_chat_cutoff_prevention,
                0..=500,
                20.0,
                |v| format!("{v:.0} ms"),
            ));
            ui.end_row();
            row_label(ui, &labels[9], None);
            ui.add(snapping_slider(
                &mut a.microphone_volume,
                0.0..=10.0,
                0.1,
                percent,
            ));
            ui.end_row();
            for (i, value) in [
                (10, &mut a.directional_voice_chat),
                (11, &mut a.voip_attenuation),
            ] {
                row_label(ui, &labels[i], tips[i].clone());
                ui.checkbox(value, "");
                ui.end_row();
            }
            if a.voice_setting == abyssal_config::VoiceMode::Activity {
                row_label(ui, &labels[12], None);
                ui.add(snapping_slider(
                    &mut a.noise_gate_threshold,
                    -100.0..=0.0,
                    1.0,
                    |v| format!("{v:.0} dB"),
                ));
                ui.end_row();
            }
            row_label(ui, &labels[13], None);
            ui.label(RichText::new(&later).color(DIM));
            ui.end_row();
        });
    });
}

fn language(ui: &mut egui::Ui, state: &mut LauncherState) {
    ui.label(RichText::new(state.l10n.tr("lang-pick")).color(DIM));
    ui.add_space(6.0);
    let follows_system = state.settings.language.is_none();
    let system = abyssal_l10n::fluent::system_language();
    let current = state.l10n.language().original;
    let mut chosen: Option<Option<&'static str>> = None;
    // First row: follow the system language.
    let system_label = state.l10n.tr_args("lang-auto", &[("name", system.native)]);
    let response = Frame::new()
        .fill(if follows_system {
            theme::TEAL.gamma_multiply(0.45)
        } else {
            CARD
        })
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width().min(460.0));
            ui.horizontal(|ui| {
                let mark = if follows_system {
                    icon::CHECK_CIRCLE
                } else {
                    icon::DESKTOP
                };
                ui.label(RichText::new(mark).color(if follows_system { OK } else { DIM }));
                ui.label(RichText::new(system_label).size(16.0));
            });
        })
        .response
        .interact(Sense::click());
    if response.clicked() {
        chosen = Some(None);
    }
    ui.add_space(6.0);
    for lang in abyssal_l10n::fluent::languages() {
        let selected = !follows_system && lang.original == current;
        let response = Frame::new()
            .fill(if selected {
                theme::TEAL.gamma_multiply(0.45)
            } else {
                CARD
            })
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width().min(460.0));
                ui.horizontal(|ui| {
                    let mark = if selected {
                        icon::CHECK_CIRCLE
                    } else {
                        icon::GLOBE
                    };
                    ui.label(RichText::new(mark).color(if selected { OK } else { DIM }));
                    ui.label(RichText::new(lang.native).size(16.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(lang.original).small().color(DIM));
                    });
                });
            })
            .response
            .interact(Sense::click());
        if response.clicked() {
            chosen = Some(Some(lang.original));
        }
        ui.add_space(2.0);
    }
    if let Some(choice) = chosen {
        state.set_language(choice);
    }
}

fn diagnostics(ui: &mut egui::Ui, state: &mut LauncherState) {
    let t = |id: &str| state.l10n.tr(id);
    let (validation, level, open_logs, copy, copied, file, title) = (
        t("diag-validation"),
        t("diag-log-level"),
        t("diag-open-logs"),
        t("diag-copy-report"),
        t("diag-copied"),
        t("diag-settings-file"),
        t("tab-diagnostics"),
    );
    let mut status = None;
    let report = state.system_report();
    let settings_path = state.settings_path.display().to_string();
    let d = &mut state.settings.diagnostics;
    card(ui, icon::BUG, &title, |ui| {
        ui.checkbox(&mut d.vulkan_validation, validation);
        ui.horizontal(|ui| {
            ui.label(level);
            egui::ComboBox::from_id_salt("log-level")
                .selected_text(d.log_level.clone())
                .show_ui(ui, |ui| {
                    for l in ["error", "warn", "info", "debug", "trace"] {
                        ui.selectable_value(&mut d.log_level, l.to_owned(), l);
                    }
                });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .button(format!("{}  {open_logs}", icon::FOLDER_OPEN))
                .clicked()
                && let Some(dir) = logs_dir()
            {
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = open::that(&dir) {
                    status = Some(e.to_string());
                }
            }
            if ui.button(format!("{}  {copy}", icon::COPY)).clicked() {
                ui.ctx().copy_text(report.clone());
                status = Some(copied.clone());
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new(format!("{} {file}: {settings_path}", icon::GEAR)).color(DIM));
    });
    if status.is_some() {
        state.status = status;
    }
}

fn about(ui: &mut egui::Ui, state: &mut LauncherState) {
    let t = &state.l10n;
    let title = t.tr("about-title");
    card(ui, icon::WAVES, &title, |ui| {
        ui.label(bold("Abyssal", 22.0).color(ACCENT));
        ui.label(t.tr_args(
            "about-version",
            &[("version", abyssal_core::ENGINE_VERSION)],
        ));
        ui.add_space(6.0);
        ui.label(format!("{} {}", icon::SHIELD_CHECK, t.tr("about-licence")));
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(t.tr("about-disclaimer")).color(DIM)).wrap());
        ui.add_space(6.0);
        ui.hyperlink_to(
            format!("{}  {}", icon::ARROW_SQUARE_OUT, t.tr("about-source")),
            "https://github.com/Kolya62/abyssal",
        );
        ui.add_space(6.0);
        // Required credit of the FreeType License (see THIRD_PARTY_NOTICES.md).
        ui.label(
            RichText::new("Portions of this software are copyright © The FreeType Project (freetype.org). Icons: Phosphor Icons (MIT).")
                .small()
                .color(DIM),
        );
    });
}
