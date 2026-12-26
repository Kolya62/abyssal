// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Mods tab's data: package entries with markers, presets and
//! dependency rows, built from the content crate's rules.
//! Rules: `docs/specs/workshop-menu.md` §4.5, §5.1, §5.2, §8, §9.5, §12.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};

use abyssal_content::mod_list::{FileTypeFilter, core_order, disabled_order};
use abyssal_content::presets::{self, Preset};
use abyssal_content::{
    CodeNote, DependencyOrder, EnablingAttempt, MarkerColor, MarkerLine, PackageOrigin,
    code_allowed, markers, satisfies,
};
use abyssal_ui::Color;
use abyssal_ui::StyleRegistry;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::mods_menu::{DependencyRow, ModInfo, ModSource, ModsData, PresetInfo};

use super::ModsState;

/// MediumPurple, the default accent colour (§4.5).
const MEDIUM_PURPLE: Color = Color::rgba(147, 112, 219, 255);

/// The tab's data for the applied state.
pub fn mods_data(
    state: &ModsState,
    attempts: &HashMap<PathBuf, EnablingAttempt>,
    allowed_code: &[String],
    styles: &StyleRegistry,
    t: &dyn MenuTexts,
) -> ModsData {
    let packages = &state.packages;
    let named = |name: &str| styles.color(name).unwrap_or(Color::WHITE);
    let filter = |only_subs, only_item_assemblies| FileTypeFilter {
        only_subs,
        only_item_assemblies,
    };
    let mods = packages
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let source = match p.origin {
                PackageOrigin::Vanilla => ModSource::Vanilla,
                PackageOrigin::Dlc => ModSource::Dlc,
                PackageOrigin::Local => ModSource::Local,
                PackageOrigin::Workshop | PackageOrigin::Downloaded => ModSource::Workshop,
            };
            let accent = match source {
                ModSource::Local => named("TextColorBright"),
                ModSource::Workshop => MEDIUM_PURPLE,
                ModSource::Vanilla | ModSource::Dlc => p
                    .accent_color
                    .as_deref()
                    .and_then(|c| styles.parse_color(c).ok())
                    .unwrap_or(MEDIUM_PURPLE),
            };
            let marker = markers(
                i,
                packages,
                &state.enabled.regular,
                &state.fatal[i],
                attempts.get(&p.manifest),
                { state.code.get(i) }.and_then(|c| c.note(code_allowed(p, allowed_code))),
            );
            let color = match marker.color {
                MarkerColor::None => accent,
                MarkerColor::Yellow => named("Yellow"),
                MarkerColor::Red => named("Red"),
            };
            let tooltip = marker
                .lines
                .iter()
                .map(|line| match line {
                    MarkerLine::Text { key, args } => {
                        args.iter().fold(t.game(key), |text, (placeholder, value)| {
                            text.replace(placeholder, value)
                        })
                    }
                    MarkerLine::Literal(text) => text.clone(),
                    MarkerLine::Code(note) => {
                        let key = match note {
                            CodeNote::Off => "mods-code-off",
                            CodeNote::On => "mods-code-on",
                            CodeNote::NotSupported => "mods-code-not-supported",
                        };
                        t.own(key, &[])
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            ModInfo {
                key: p.manifest.clone(),
                name: p.name.clone(),
                source,
                is_core: p.is_core,
                color,
                tooltip,
                has_error: marker.color == MarkerColor::Red,
                dir: p.dir.clone(),
                has_dependencies: !p.dependencies.is_empty(),
                only_subs: filter(true, false).passes(p),
                only_item_assemblies: filter(false, true).passes(p),
                only_subs_or_assemblies: filter(true, true).passes(p),
            }
        })
        .collect();
    ModsData {
        mods,
        core_order: core_order(packages),
        applied_core: state.enabled.core,
        applied_regular: state.enabled.regular.clone(),
        disabled: disabled_order(packages, &state.enabled.regular),
        auto_order: state.enabled.auto_order,
    }
}

/// Presets for the load dialog: Abyssal's own, then the original's
/// read-only (§8.3, §12 decision).
pub fn preset_infos(state: &ModsState, install_root: &Path, t: &dyn MenuTexts) -> Vec<PresetInfo> {
    let own = presets::abyssal_presets_dir()
        .map(|d| presets::list_presets(&d))
        .unwrap_or_default();
    let original = presets::original_presets_dir(install_root)
        .map(|d| presets::list_presets(&d))
        .unwrap_or_default();
    let packages = &state.packages;
    own.into_iter()
        .map(|f| (f, false))
        .chain(original.into_iter().map(|f| (f, true)))
        .map(|(file, read_only)| {
            let resolved = file.preset.resolve(packages);
            let core = resolved.as_ref().map(|r| r.core);
            let regular = resolved.map(|r| r.regular).unwrap_or_default();
            let name_of = |i: usize| packages.get(i).map_or("", |p| p.name.as_str());
            let mut tooltip = format!("‖color:gui.orange‖{}‖end‖", file.preset.name);
            tooltip.push_str(&format!("\n  {}:", t.game("CorePackage")));
            if let Some(c) = core {
                tooltip.push_str(&format!("\n   - {}", name_of(c)));
            }
            if !regular.is_empty() {
                tooltip.push_str(&format!("\n  {}:", t.game("RegularPackages")));
                for r in &regular {
                    tooltip.push_str(&format!("\n   - {}", name_of(*r)));
                }
            }
            PresetInfo {
                name: file.preset.name.clone(),
                path: file.path,
                read_only,
                core,
                regular,
                tooltip,
            }
        })
        .collect()
}

/// Saves a preset into Abyssal's folder (§8.2); never into the install.
pub fn save_preset(
    state: &ModsState,
    install_root: &Path,
    name: &str,
    core: usize,
    regular: &[usize],
) {
    let Some(dir) = presets::abyssal_presets_dir() else {
        tracing::error!("no data folder for mod list presets");
        return;
    };
    let preset = Preset::from_packages(name, core, regular, &state.packages);
    match presets::save_preset(&dir, &preset, Some(install_root)) {
        Ok(path) => tracing::info!("saved mod list preset {}", path.display()),
        Err(e) => tracing::error!("saving mod list preset {name:?}: {e}"),
    }
}

/// Deletes one of Abyssal's presets.
pub fn delete_preset(path: &Path, install_root: &Path) {
    if let Err(e) = presets::delete_preset(path, Some(install_root)) {
        tracing::error!("deleting mod list preset {}: {e}", path.display());
    }
}

/// The dependency rows of a package (§9.5).
pub fn dependency_rows(state: &ModsState, index: usize) -> Vec<DependencyRow> {
    let packages = &state.packages;
    let Some(package) = packages.get(index) else {
        return Vec::new();
    };
    package
        .dependencies
        .iter()
        .map(|dep| {
            let target = packages
                .iter()
                .enumerate()
                .find(|(i, p)| *i != index && satisfies(dep, p))
                .map(|(i, _)| i);
            let name = target.map_or_else(
                || abyssal_content::dependency_display_name(dep),
                |i| packages[i].name.clone(),
            );
            DependencyRow {
                name,
                required: !dep.optional,
                above: match dep.order {
                    DependencyOrder::Above => Some(true),
                    DependencyOrder::Below => Some(false),
                    DependencyOrder::None => None,
                },
                target,
            }
        })
        .collect()
}

/// Initial enabling records: every enabled package was checked against the
/// applied list when it was enabled.
pub fn initial_attempts(state: &ModsState) -> HashMap<PathBuf, EnablingAttempt> {
    state
        .enabled
        .regular
        .iter()
        .filter_map(|&i| {
            let p = state.packages.get(i)?;
            Some((
                p.manifest.clone(),
                EnablingAttempt::check(i, &state.enabled.regular, &state.packages),
            ))
        })
        .collect()
}
