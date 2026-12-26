// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The launcher's egui layout.

use abyssal_config::default_worker_threads;
use abyssal_content::PackageOrigin;
use abyssal_platform::InstallSource;
use egui::{
    Align, Align2, Color32, FontFamily, FontId, Frame, Layout, Margin, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, TextWrapMode, WidgetText, pos2, vec2,
};
use egui_phosphor::regular as icon;

use crate::app::{LauncherState, Tab, logs_dir};
use crate::scan::PackageRow;
use crate::theme::{self, BOLD, DIM, ENGRAVED, ERROR, INK, KEY, KEY_EDGE, LINE, OK, PLATE, WARN};

/// Width of the column with the tabs and the start key.
const NAV_WIDTH: f32 = 232.0;
/// Space between the wall's edge and what hangs on it.
const MARGIN: i8 = 32;

fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name(BOLD.into())))
}

/// Text on one line, shortened with "…" to `width`.
fn line(ui: &egui::Ui, text: RichText, width: f32) -> std::sync::Arc<egui::Galley> {
    WidgetText::from(text).into_galley(
        ui,
        Some(TextWrapMode::Truncate),
        width.max(0.0),
        egui::TextStyle::Body,
    )
}

/// Text on one line, in smaller letters if it is too long for `width`, and shortened only if
/// that does not help.
fn fitted_line(ui: &egui::Ui, text: RichText, width: f32) -> std::sync::Arc<egui::Galley> {
    const SMALLEST: f32 = 0.75;
    let full = line(ui, text.clone(), f32::INFINITY);
    let size = full.job.sections.first().map(|s| s.format.font_id.size);
    match size {
        Some(size) if full.size().x > width => {
            let scale = (width / full.size().x).max(SMALLEST);
            line(ui, text.size((size * scale * 2.0).floor() / 2.0), width)
        }
        _ => full,
    }
}

/// A titled part of a page: the title over a rule, then the contents. No
/// box: everything hangs on the same wall. An empty title leaves the header
/// out, for a page whose own title already says it.
fn section<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        if !title.is_empty() {
            ui.add(egui::Label::new(RichText::new(title).font(theme::plate(19.0))).wrap());
            rule(ui, Stroke::new(1.5, INK));
            ui.add_space(6.0);
        }
        let result = add(ui);
        ui.add_space(22.0);
        result
    })
    .inner
}

/// A horizontal line across the page.
fn rule(ui: &mut egui::Ui, stroke: Stroke) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, stroke);
}

/// A line to choose: the chosen one is an engraved plate screwed to the
/// wall, the others are only lettered on it.
fn plate_line(
    ui: &mut egui::Ui,
    text: RichText,
    trailing: Option<&str>,
    height: f32,
    selected: bool,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let name = text.text().to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name));
    let color = if selected { ENGRAVED } else { INK };
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 2, PLATE);
        for x in [rect.left() + 9.0, rect.right() - 9.0] {
            painter.circle_filled(pos2(x, rect.center().y), 2.0, LINE);
        }
    } else if response.hovered() {
        painter.rect_filled(rect, 2, theme::HOVER);
    }
    if response.has_focus() {
        painter.rect_stroke(rect, 2, Stroke::new(2.0, KEY), StrokeKind::Inside);
    }
    let inner = rect.shrink2(vec2(20.0, 0.0));
    let mut width = inner.width();
    if let Some(trailing) = trailing {
        let small = line(ui, RichText::new(trailing).small(), width * 0.5);
        width -= small.size().x + 12.0;
        let at = Align2::RIGHT_CENTER.anchor_size(inner.right_center(), small.size());
        ui.painter()
            .galley(at.min, small, if selected { ENGRAVED } else { DIM });
    }
    let galley = fitted_line(ui, text, width);
    let at = Align2::LEFT_CENTER.anchor_size(inner.left_center(), galley.size());
    ui.painter().galley(at.min, galley, color);
    response
}

/// The red key that starts the boat.
fn start_key(ui: &mut egui::Ui, text: &str, ready: bool) -> Response {
    /// How far the key stands out of the wall.
    const TRAVEL: f32 = 5.0;
    let sense = if ready {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ready, text.to_owned()));
    let mut cap = rect;
    cap.max.y -= TRAVEL;
    let color = if ready {
        if response.is_pointer_button_down_on() {
            cap = cap.translate(vec2(0.0, TRAVEL - 1.0));
        }
        ui.painter().rect_filled(rect, 3, KEY_EDGE);
        let face = if response.hovered() {
            KEY.lerp_to_gamma(KEY_EDGE, 0.2)
        } else {
            KEY
        };
        ui.painter().rect_filled(cap, 3, face);
        ENGRAVED
    } else {
        ui.painter()
            .rect_stroke(cap, 3, Stroke::new(1.5, DIM), StrokeKind::Inside);
        DIM
    };
    if response.has_focus() {
        ui.painter().rect_stroke(
            cap.shrink(4.0),
            2,
            Stroke::new(2.0, ENGRAVED),
            StrokeKind::Inside,
        );
    }
    let galley = line(
        ui,
        RichText::new(text).font(theme::plate(27.0)),
        cap.width() - 24.0,
    );
    let at = Align2::CENTER_CENTER.anchor_size(cap.center(), galley.size());
    ui.painter().galley(at.min, galley, color);
    response
}

/// Draws one frame of the launcher.
pub fn draw(ui: &mut egui::Ui, state: &mut LauncherState) {
    state.poll();
    status_bar(ui, state);
    navigation(ui, state);
    egui::CentralPanel::default()
        .frame(Frame::new().fill(theme::ENAMEL))
        .show(ui, |ui| {
            if state.tab == Tab::Play {
                sea(ui, state);
            }
            Frame::new()
                .inner_margin(Margin {
                    left: MARGIN,
                    right: MARGIN,
                    top: 20,
                    bottom: 0,
                })
                .show(ui, |ui| page(ui, state));
        });
    state.save();
}

fn page(ui: &mut egui::Ui, state: &mut LauncherState) {
    if state.tab != Tab::Play {
        ui.add(egui::Label::new(
            RichText::new(state.l10n.tr(state.tab.message_id())).heading(),
        ));
        ui.add_space(12.0);
    }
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
        .id_salt(state.tab.message_id())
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
}

/// The window to the water, with the boat and the name, across the page.
fn sea(ui: &mut egui::Ui, state: &mut LauncherState) {
    let height = (ui.available_height() * 0.48).clamp(150.0, 380.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 0, theme::SEA);
    let side = f32::from(MARGIN);
    let mut text_width = rect.width() - 2.0 * side;
    if let Some(texture) = state.picture(ui.ctx()) {
        let picture = Rect::from_min_size(
            pos2(rect.right() - height - side * 0.5, rect.top()),
            vec2(height, height),
        );
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter()
            .image(texture.id(), picture, whole, Color32::WHITE);
        text_width = picture.left() - rect.left() - side - 8.0;
    }
    let tagline = WidgetText::from(state.l10n.tr("app-tagline")).into_galley(
        ui,
        Some(TextWrapMode::Wrap),
        text_width,
        egui::TextStyle::Body,
    );
    let name = line(
        ui,
        RichText::new("Abyssal").font(theme::plate((height * 0.27).min(text_width * 0.27))),
        text_width,
    );
    let left = rect.left() + side;
    let tagline_top = rect.bottom() - 24.0 - tagline.size().y;
    ui.painter()
        .galley(pos2(left, tagline_top - name.size().y), name, ENGRAVED);
    ui.painter()
        .galley(pos2(left, tagline_top), tagline, ENGRAVED);
}

/// The tabs and, on every page, the start key.
fn navigation(ui: &mut egui::Ui, state: &mut LauncherState) {
    egui::Panel::left("tabs")
        .resizable(false)
        .exact_size(NAV_WIDTH)
        .frame(
            Frame::new()
                .fill(theme::ENAMEL)
                .inner_margin(Margin::symmetric(14, 18)),
        )
        .show(ui, |ui| {
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                let ready = state.install.is_ok();
                let text = state.l10n.tr("play-start");
                if start_key(ui, &text, ready).clicked() {
                    state.status = Some(state.l10n.tr("play-starting"));
                    state.play();
                }
                if !ready {
                    ui.add(
                        egui::Label::new(
                            RichText::new(state.l10n.tr("play-needs-install"))
                                .small()
                                .color(WARN),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for tab in Tab::ALL {
                            let text = RichText::new(state.l10n.tr(tab.message_id()))
                                .font(theme::plate(17.0));
                            if plate_line(ui, text, None, 34.0, state.tab == tab).clicked() {
                                state.tab = tab;
                            }
                        }
                    });
                });
            });
        });
}

fn status_bar(ui: &mut egui::Ui, state: &LauncherState) {
    egui::Panel::bottom("status")
        .exact_size(30.0)
        .frame(
            Frame::new()
                .fill(theme::ENAMEL)
                .inner_margin(Margin::symmetric(14, 4)),
        )
        .show(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("Abyssal {}", abyssal_core::release_name()))
                        .small()
                        .color(DIM),
                );
                let (color, text) = match (&state.status, &state.install, &state.scan) {
                    (Some(status), ..) => (INK, status.clone()),
                    (None, Err(_), _) => (ERROR, state.l10n.tr("install-not-found")),
                    (None, Ok(_), None) => (DIM, state.l10n.tr("status-checking")),
                    (None, Ok(_), Some(scan)) => (
                        DIM,
                        format!(
                            "Barotrauma {}",
                            scan.game_version
                                .map_or_else(|| "?".to_owned(), |v| v.to_string())
                        ),
                    ),
                };
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).small().color(color)).truncate());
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
            ui.label(t.tr_args(
                "install-found",
                &[("version", &version), ("source", &source)],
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

/// One line of a ledger: what it is on the left, the value on the right.
fn entry(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        let width = (ui.available_width() * 0.28).min(200.0);
        ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(width);
            ui.add(egui::Label::new(RichText::new(name).color(DIM)).wrap());
        });
        ui.vertical(add);
    });
    rule(ui, Stroke::new(1.0, LINE));
}

fn play(ui: &mut egui::Ui, state: &mut LauncherState) {
    let t = |id: &str| state.l10n.tr(id);
    entry(ui, &t("card-game"), |ui| install_status(ui, state));
    entry(ui, &t("card-content"), |ui| match &state.scan {
        Some(scan) => {
            ui.label(state.l10n.tr_args(
                "content-summary",
                &[
                    ("packages", &scan.packages.len().to_string()),
                    ("refused", &scan.refused().to_string()),
                ],
            ));
            dlc(ui, state);
        }
        None if state.install.is_err() => {
            ui.label("—");
        }
        None => {
            ui.label(state.l10n.tr("status-checking"));
        }
    });
    entry(ui, &t("card-gpu"), |ui| {
        match (&state.gpus, &state.settings.graphics.gpu) {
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
                ui.label(state.l10n.tr("status-checking"));
            }
        }
    });
    entry(ui, &t("card-language"), |ui| {
        ui.label(state.l10n.language().native);
    });
    ui.add_space(10.0);
    // `enablesplashscreen` (`video-playback.md` decision D3).
    let intro = state.l10n.tr("play-intro-videos");
    ui.checkbox(&mut state.settings.diagnostics.enable_splash_screen, intro);
    ui.add_space(4.0);
    let running = state.server.running();
    let text = if running {
        "play-server-stop"
    } else {
        "play-server"
    };
    let button = egui::Button::new(state.l10n.tr(text));
    if ui
        .add_enabled(running || state.install.is_ok(), button)
        .clicked()
    {
        state.toggle_server();
    }
    if state.server.failed {
        ui.colored_label(ERROR, state.l10n.tr("play-server-failed"));
    }
    if running {
        // It may end by itself.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
    ui.add_space(12.0);
}

/// The names of the DLC found, if any.
fn dlc(ui: &mut egui::Ui, state: &LauncherState) {
    let names = state.scan.as_ref().map(|s| s.dlc_names());
    if let Some(names) = names.filter(|n| !n.is_empty()) {
        let text = state
            .l10n
            .tr_args("install-dlc", &[("names", &names.join(", "))]);
        ui.label(RichText::new(text).color(DIM));
    }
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
    section(ui, &title, |ui| {
        ui.add(egui::Label::new(RichText::new(shown).monospace()).wrap());
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(browse).clicked() {
                action = Some(true);
            }
            if ui.button(auto).clicked() {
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
    let game_title = state.l10n.tr("card-game");
    section(ui, &game_title, |ui| {
        install_status(ui, state);
        dlc(ui, state);
    });
}

fn origin_text(state: &LauncherState, origin: PackageOrigin) -> String {
    state.l10n.tr(match origin {
        PackageOrigin::Vanilla => "origin-vanilla",
        PackageOrigin::Dlc => "origin-dlc",
        PackageOrigin::Local => "origin-local",
        PackageOrigin::Workshop | PackageOrigin::Downloaded => "origin-workshop",
    })
}

fn mods(ui: &mut egui::Ui, state: &mut LauncherState) {
    let Some(scan) = state.scan.clone() else {
        ui.label(state.l10n.tr("mods-loading"));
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
    // Expansions belong to the game; only what others have made is a mod.
    let games = |p: &&PackageRow| matches!(p.origin, PackageOrigin::Vanilla | PackageOrigin::Dlc);
    let (own, mods): (Vec<&PackageRow>, Vec<&PackageRow>) = scan.packages.iter().partition(games);
    for (title, packages) in [("mods-game", own), ("tab-mods", mods)] {
        if packages.is_empty() {
            continue;
        }
        let title = state.l10n.tr(title);
        section(ui, &title, |ui| {
            for package in packages {
                package_row(ui, state, package);
            }
        });
    }
    for note in &scan.notes {
        ui.colored_label(WARN, format!("{} {note}", icon::WARNING));
    }
    for problem in &scan.unreadable {
        ui.colored_label(ERROR, format!("{} {problem}", icon::X_CIRCLE));
    }
    ui.add_space(18.0);
    let title = state.l10n.tr("mods-extra-dirs");
    let (remove_label, add_label) = (state.l10n.tr("mods-remove"), state.l10n.tr("mods-add-dir"));
    let mut remove = None;
    let mut add = false;
    section(ui, &title, |ui| {
        for (i, dir) in state.settings.game.extra_mod_dirs.iter().enumerate() {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if ui.small_button(&remove_label).clicked() {
                    remove = Some(i);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    let path = RichText::new(dir.display().to_string()).monospace();
                    ui.add(egui::Label::new(path).wrap());
                });
            });
        }
        if ui.button(add_label).clicked() {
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

/// A package of the list, with what there is to say of it.
fn package_row(ui: &mut egui::Ui, state: &mut LauncherState, package: &PackageRow) {
    let (status_icon, status_color) = if !package.refused.is_empty() {
        (icon::X_CIRCLE, ERROR)
    } else if !package.warnings.is_empty() {
        (icon::WARNING, WARN)
    } else {
        (icon::CHECK_CIRCLE, OK)
    };
    ui.scope(|ui| {
        let id = ui.make_persistent_id(&package.name);
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false)
            .show_header(ui, |ui| {
                ui.label(RichText::new(status_icon).color(status_color).size(18.0));
                let position = package.position.map(|p| p.to_string());
                let position = RichText::new(position.unwrap_or_default()).monospace();
                ui.add_sized(vec2(24.0, 20.0), egui::Label::new(position));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(&package.hash).monospace().color(DIM));
                    if package.enabled {
                        ui.label(RichText::new(state.l10n.tr("mods-enabled")).small());
                    }
                    if package.code.any() {
                        let on = state.settings.game.mod_code.contains(&package.code_key);
                        let color = if on && package.code.lua { OK } else { WARN };
                        let badge = RichText::new(state.l10n.tr("mods-code")).small();
                        ui.label(badge.color(color));
                    }
                    let origin = origin_text(state, package.origin);
                    ui.label(RichText::new(origin).small().color(DIM));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(bold(&package.name, 15.0)).truncate());
                    });
                });
            })
            .body(|ui| {
                code_switch(ui, state, package);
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
    rule(ui, Stroke::new(1.0, LINE));
}

/// Lets the player switch the code of a mod on (`docs/ARCHITECTURE.md` §7.5).
fn code_switch(ui: &mut egui::Ui, state: &mut LauncherState, package: &PackageRow) {
    if package.code.runs() {
        let allowed = &mut state.settings.game.mod_code;
        let mut on = allowed.contains(&package.code_key);
        if ui
            .checkbox(&mut on, state.l10n.tr("mods-code-run"))
            .changed()
        {
            allowed.retain(|key| *key != package.code_key);
            if on {
                allowed.push(package.code_key.clone());
            }
        }
        ui.label(RichText::new(state.l10n.tr("mods-code-note")).color(DIM));
        if package.code.libraries {
            ui.colored_label(WARN, state.l10n.tr("mods-code-rights"));
        }
    }
    if package.code.csharp {
        ui.colored_label(WARN, state.l10n.tr("mods-code-csharp"));
    }
}

/// A two-column settings grid: what is set on the left, its control right.
fn settings_grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width();
    // Room for the value next to a slider.
    ui.spacing_mut().slider_width = (width * 0.5 - 130.0).clamp(80.0, 220.0);
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([20.0, 12.0])
        .min_col_width((width * 0.45).min(340.0))
        .max_col_width((width - 20.0) * 0.5)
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

/// Width of a list of long names in the control column of a page this wide.
fn list_width(ui: &egui::Ui) -> f32 {
    ((ui.available_width() - 20.0) * 0.5 - 16.0).clamp(120.0, 320.0)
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
    let checking = state.l10n.tr("status-checking");
    let gpus = state.gpus.clone();
    let mut gpu = state.settings.graphics.gpu.clone();
    section(ui, &gpu_title, |ui| match &gpus {
        None => {
            ui.label(&checking);
        }
        Some(list) if list.is_empty() => {
            ui.colored_label(ERROR, format!("{} {no_vulkan}", icon::X_CIRCLE));
        }
        Some(list) => {
            egui::ComboBox::from_id_salt("gpu")
                .width(ui.available_width().min(420.0))
                .truncate()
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
    if needs_install(ui, state) {
        return;
    }

    let l = GameLabels(state);
    let titles = (
        l.text("settingstab.graphics"),
        l.text("settingstab.gameplay"),
        state.l10n.tr("gfx-abyssal-extras"),
    );
    let mut labels = [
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
    let mut tips = [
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
    // As in the game's own settings: our format loses nothing to be seen.
    labels[4] = state
        .l10n
        .tr_args("settings-recommended", &[("name", &labels[4])]);
    tips[4] = Some(state.l10n.tr("settings-texture-compression-tooltip"));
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
    let quality = QualityTexts::new(&state.l10n);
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

    section(ui, &titles.0, |ui| {
        let list = list_width(ui);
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
                .width(list)
                .truncate()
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
                .width(list)
                .truncate()
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(g.auto_size(), &auto_label).clicked() {
                        (g.width, g.height) = (0, 0);
                    }
                    let sizes = monitors
                        .get(display_index)
                        .map_or_else(Vec::new, |m| m.resolutions.clone());
                    for (w, h) in sizes {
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
    section(ui, &titles.1, |ui| {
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
    section(ui, &titles.2, |ui| {
        settings_grid(ui, "extras", |ui| {
            ui.label(&extras.0);
            ui.add(egui::Slider::new(&mut g.frames_in_flight, 1..=3));
            ui.end_row();
            ui.label(&extras.1);
            ui.add(egui::DragValue::new(&mut g.frame_limit).range(0..=1000));
            ui.end_row();
            quality.rows(ui, g);
        });
    });
}

/// The texts of the image quality settings (ADR 0026).
struct QualityTexts {
    /// Label and tooltip of anti-aliasing, world resolution and mipmaps.
    names: [(String, String); 3],
    kinds: [(abyssal_config::AntiAliasing, String); 3],
    sizes: [(abyssal_config::WorldResolution, String); 3],
}

impl QualityTexts {
    fn new(l10n: &abyssal_l10n::fluent::Localizer) -> Self {
        let names = ["gfx-anti-aliasing", "gfx-world-resolution", "gfx-mipmaps"]
            .map(|k| (l10n.tr(k), l10n.tr(&format!("{k}-tooltip"))));
        let window = l10n.tr("gfx-world-resolution-window");
        Self {
            names,
            kinds: abyssal_config::AntiAliasing::ALL.map(|k| (k, l10n.tr(k.text()))),
            sizes: abyssal_config::WorldResolution::ALL.map(|r| (r, r.label(&window))),
        }
    }

    fn rows(&self, ui: &mut egui::Ui, g: &mut abyssal_config::GraphicsSettings) {
        fn choice<T: PartialEq + Copy>(
            ui: &mut egui::Ui,
            id: &str,
            (label, tip): &(String, String),
            value: &mut T,
            all: &[(T, String)],
        ) {
            row_label(ui, label, Some(tip.clone()));
            let now = all.iter().find(|(v, _)| v == value);
            egui::ComboBox::from_id_salt(id)
                .selected_text(now.map_or("", |(_, t)| t.as_str()))
                .show_ui(ui, |ui| {
                    for (v, text) in all {
                        ui.selectable_value(value, *v, text);
                    }
                });
            ui.end_row();
        }
        let [smoothing, size, mipmaps] = &self.names;
        choice(ui, "aa", smoothing, &mut g.anti_aliasing, &self.kinds);
        choice(ui, "world", size, &mut g.world_resolution, &self.sizes);
        row_label(ui, &mipmaps.0, Some(mipmaps.1.clone()));
        ui.checkbox(&mut g.mipmaps, "");
        ui.end_row();
    }
}

fn performance(ui: &mut egui::Ui, state: &mut LauncherState) {
    let auto_count = default_worker_threads();
    let cores = std::thread::available_parallelism().map_or(2, usize::from);
    let auto = state
        .l10n
        .tr_args("perf-threads-auto", &[("count", &auto_count.to_string())]);
    let (threads_label, async_label) = (state.l10n.tr("perf-threads"), state.l10n.tr("perf-async"));
    let p = &mut state.settings.performance;
    section(ui, "", |ui| {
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
    state.want_devices();
    let l = GameLabels(state);
    let own = l.text("settingstab.audio");
    let same = own == state.l10n.tr(Tab::Audio.message_id());
    let titles = (
        if same { String::new() } else { own },
        l.text("settingstab.voicechat"),
    );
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
    let refresh = (
        l.text("RefreshAudioDevices"),
        l.tip("RefreshAudioDevicesToolTip"),
    );
    let checking = state.l10n.tr("status-checking");
    let devices = state.sound_devices.clone();
    let mut again = false;
    let a = &mut state.settings.audio;
    section(ui, &titles.0, |ui| {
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
            let list = devices.as_ref().map(|d| d.outputs.as_slice());
            again |= device(
                ui,
                "output",
                list,
                &mut a.output_device,
                &checking,
                &refresh,
            );
            ui.end_row();
        });
    });
    section(ui, &titles.1, |ui| {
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
            let list = devices.as_ref().map(|d| d.inputs.as_slice());
            again |= device(
                ui,
                "input",
                list,
                &mut a.capture_device,
                &checking,
                &refresh,
            );
            ui.end_row();
        });
    });
    if again {
        state.look_for_devices();
    }
}

/// Which of the devices the game takes: the chosen one, or the system's own, the first, when it is
/// not there or none was chosen (`settings.md` §4).
fn device_in_use<'a>(list: &'a [String], chosen: &str) -> Option<&'a String> {
    let is = |d: &&String| abyssal_audio::device_matches(chosen, d);
    list.iter().find(is).or_else(|| list.first())
}

/// A sound device to choose, and under it a button that looks for them again. True when it was pressed.
fn device(
    ui: &mut egui::Ui,
    id: &str,
    list: Option<&[String]>,
    chosen: &mut String,
    checking: &str,
    (refresh, tip): &(String, Option<String>),
) -> bool {
    ui.vertical(|ui| {
        let Some(list) = list else {
            ui.label(RichText::new(checking).color(DIM));
            return false;
        };
        let now = device_in_use(list, chosen).cloned();
        let shown = now.clone().unwrap_or_else(|| "—".to_owned());
        let width = ui.available_width().min(420.0);
        ui.add_enabled_ui(!list.is_empty(), |ui| {
            // A long name is cut short here, not at the end of the line.
            ui.set_max_width(width);
            egui::ComboBox::from_id_salt(id)
                .width(width)
                .truncate()
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for name in list {
                        if ui
                            .selectable_label(now.as_ref() == Some(name), name)
                            .clicked()
                        {
                            chosen.clone_from(name);
                        }
                    }
                });
        });
        let pressed = ui.button(refresh);
        let pressed = match tip {
            Some(tip) => pressed.on_hover_text(tip),
            None => pressed,
        };
        pressed.clicked()
    })
    .inner
}

fn language(ui: &mut egui::Ui, state: &mut LauncherState) {
    ui.label(RichText::new(state.l10n.tr("lang-pick")).color(DIM));
    ui.add_space(6.0);
    let follows_system = state.settings.language.is_none();
    let system = abyssal_l10n::fluent::system_language();
    let current = state.l10n.language().original;
    let mut chosen: Option<Option<&'static str>> = None;
    ui.scope(|ui| {
        ui.set_max_width(460.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        // First row: follow the system language.
        let system_label = state.l10n.tr_args("lang-auto", &[("name", system.native)]);
        let row = |ui: &mut egui::Ui, text: &str, trailing, selected| {
            plate_line(ui, RichText::new(text).size(16.0), trailing, 32.0, selected).clicked()
        };
        if row(ui, &system_label, None, follows_system) {
            chosen = Some(None);
        }
        rule(ui, Stroke::new(1.0, LINE));
        for lang in abyssal_l10n::fluent::languages() {
            let selected = !follows_system && lang.original == current;
            if row(ui, lang.native, Some(lang.original), selected) {
                chosen = Some(Some(lang.original));
            }
        }
    });
    ui.add_space(12.0);
    if let Some(choice) = chosen {
        state.set_language(choice);
    }
}

fn diagnostics(ui: &mut egui::Ui, state: &mut LauncherState) {
    let t = |id: &str| state.l10n.tr(id);
    let (validation, level, open_logs, copy, copied, file) = (
        t("diag-validation"),
        t("diag-log-level"),
        t("diag-open-logs"),
        t("diag-copy-report"),
        t("diag-copied"),
        t("diag-settings-file"),
    );
    let mut status = None;
    let report = state.system_report();
    let settings_path = state.settings_path.display().to_string();
    let d = &mut state.settings.diagnostics;
    section(ui, "", |ui| {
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
        ui.horizontal_wrapped(|ui| {
            if ui.button(open_logs).clicked()
                && let Some(dir) = logs_dir()
            {
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = open::that(&dir) {
                    status = Some(e.to_string());
                }
            }
            if ui.button(copy).clicked() {
                ui.ctx().copy_text(report.clone());
                status = Some(copied.clone());
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new(format!("{file}: {settings_path}")).color(DIM));
    });
    if status.is_some() {
        state.status = status;
    }
}

fn about(ui: &mut egui::Ui, state: &mut LauncherState) {
    use crate::updates::Updates;
    if state.updates.poll() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let t = &state.l10n;
    let updates = &mut state.updates;
    section(ui, "", |ui| {
        ui.label(t.tr_args(
            "about-version",
            &[("version", &abyssal_core::release_name())],
        ));
        ui.horizontal_wrapped(|ui| {
            let (words, asks) = match &*updates {
                Updates::Unasked => (None, true),
                Updates::Asking(_) => (Some(t.tr("update-asking")), false),
                Updates::None => (Some(t.tr("update-none")), true),
                Updates::Newer(version) => (
                    Some(t.tr_args("update-newer", &[("version", version)])),
                    false,
                ),
                Updates::Failed => (Some(t.tr("update-failed")), true),
            };
            if let Some(words) = words {
                ui.label(words);
            }
            if matches!(updates, Updates::Newer(_)) && ui.button(t.tr("update-open")).clicked() {
                Updates::open_page();
            }
            if asks && ui.button(t.tr("update-look")).clicked() {
                updates.ask();
            }
        });
        ui.add_space(6.0);
        ui.label(t.tr("about-licence"));
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(t.tr("about-disclaimer")).color(DIM)).wrap());
        ui.add_space(6.0);
        ui.hyperlink_to(t.tr("about-source"), "https://github.com/Kolya62/abyssal");
        ui.add_space(6.0);
        // Required credit of the FreeType License (see THIRD_PARTY_NOTICES.md).
        ui.label(
            RichText::new("Portions of this software are copyright © The FreeType Project (freetype.org). Icons: Phosphor Icons (MIT).")
                .small()
                .color(DIM),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::ScanResult;

    fn package(name: &str, origin: PackageOrigin, refused: &[&str]) -> PackageRow {
        PackageRow {
            name: name.to_owned(),
            origin,
            enabled: true,
            position: Some(12),
            hash: "0123ABCD".to_owned(),
            files: 40,
            code: abyssal_content::ModCode {
                lua: true,
                csharp: true,
                rust: false,
                libraries: true,
            },
            code_key: name.to_owned(),
            refused: refused.iter().map(|r| (*r).to_owned()).collect(),
            warnings: Vec::new(),
        }
    }

    /// The settings' labels: from the install, or made up.
    fn game_scan(install: Option<&abyssal_platform::GameInstall>) -> ScanResult {
        let mut scan = match install {
            Some(install) => crate::scan::scan(install, &[], None),
            None => ScanResult {
                texts: vec![made_up_texts()],
                ..ScanResult::default()
            },
        };
        scan.packages.push(package(
            "A mod whose author could not stop adding words to the name of the mod",
            PackageOrigin::Workshop,
            &["a reason"],
        ));
        scan
    }

    fn made_up_texts() -> abyssal_l10n::TextFile {
        let entry = |(key, text): (&str, &str)| abyssal_l10n::TextEntry {
            key: key.to_owned(),
            text: text.to_owned(),
            is_override: false,
        };
        abyssal_l10n::TextFile {
            language: "English".to_owned(),
            translated_name: "English".to_owned(),
            no_whitespace: false,
            entries: [
                ("Resolution", "Number of points on the screen"),
                ("unlimited", "Without limit"),
                (
                    "DynamicRangeCompression",
                    "Narrower range of all the sounds together",
                ),
                (
                    "VoiceMode.PushToTalk",
                    "Speak only while the key is held down",
                ),
            ]
            .map(entry)
            .to_vec(),
        }
    }

    /// Lays a tab out without a window and checks that every text lies inside
    /// the window and inside the area it is clipped to, from side to side.
    fn check(
        language: &str,
        size: egui::Vec2,
        scan: Option<&ScanResult>,
        root: Option<&std::path::Path>,
        tab: Tab,
    ) {
        let mut state = LauncherState::for_tests(language);
        state.tab = tab;
        if let Some(scan) = scan {
            state.show_scan(scan.clone());
            state.monitors = vec![crate::app::MonitorInfo {
                name: "A display with a very long name from its maker".to_owned(),
                size: (3840, 2160),
                resolutions: vec![(3840, 2160)],
            }];
            state.settings.graphics.visible_light_limit = abyssal_config::UNLIMITED_LIGHTS;
            let long =
                "A sound card with a very long name from its maker, second output".to_owned();
            state.settings.audio.output_device.clone_from(&long);
            state.sound_devices = Some(crate::app::SoundDevices {
                outputs: vec!["The first one".to_owned(), long],
                // Not every computer has a microphone.
                inputs: Vec::new(),
            });
            state.settings.game.extra_mod_dirs =
                vec!["/home/somebody/a long folder/with another long folder/mods".into()];
        }
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        theme::install_fonts(&ctx, root);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut shapes = Vec::new();
        // The first frames measure the grids.
        for _ in 0..3 {
            let mut output = ctx.run_ui(input.clone(), |ui| draw(ui, &mut state));
            output.textures_delta.clear();
            shapes = output.shapes;
        }
        let mut texts = 0;
        for shape in &shapes {
            if let egui::Shape::Text(text) = &shape.shape
                && !text.galley.text().trim().is_empty()
            {
                texts += 1;
                let (rect, clip) = (text.visual_bounding_rect(), shape.clip_rect);
                assert!(
                    rect.left() >= clip.left() - 1.0
                        && rect.right() <= clip.right() + 1.0
                        && rect.left() >= 0.0
                        && rect.right() <= size.x + 1.0,
                    "{language} {size:?} {tab:?}: {:?} at {rect:?}, clipped to {clip:?}",
                    text.galley.text()
                );
                assert!(
                    rect.left() > NAV_WIDTH || !text.galley.elided,
                    "{language} {tab:?}: {:?} is cut in the list of pages",
                    text.galley.text()
                );
            }
        }
        assert!(texts > Tab::ALL.len(), "{tab:?} shows only {texts} texts");
    }

    fn check_all(scan: &ScanResult, root: Option<&std::path::Path>) {
        // The window's usual size on a 1920×1080 and a 1280×720 screen, and
        // the smallest one it can be dragged to.
        for size in [vec2(1152.0, 702.0), vec2(900.0, 620.0), vec2(760.0, 520.0)] {
            for language in ["English", "Russian", "German"] {
                for tab in Tab::ALL {
                    for scan in [None, Some(scan)] {
                        check(language, size, scan, root, tab);
                    }
                }
            }
        }
    }

    #[test]
    fn a_device_that_is_not_there_gives_way_to_the_systems_own() {
        let list = ["Speakers".to_owned(), "Headphones".to_owned()];
        let used = |chosen: &str| device_in_use(&list, chosen).map(String::as_str);
        assert_eq!(used("headphones"), Some("Headphones"));
        // As the original writes it.
        assert_eq!(used("OpenAL Soft on Headphones"), Some("Headphones"));
        assert_eq!(used(""), Some("Speakers"));
        assert_eq!(used("Unplugged"), Some("Speakers"));
        assert_eq!(device_in_use(&[], "Speakers"), None);
    }

    #[test]
    fn texts_stay_inside_the_window() {
        check_all(&game_scan(None), None);
    }

    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn texts_stay_inside_the_window_with_the_games_fonts() {
        let install = abyssal_platform::GameInstall::discover(None).expect("install");
        check_all(&game_scan(Some(&install)), Some(&install.root));
    }
}
