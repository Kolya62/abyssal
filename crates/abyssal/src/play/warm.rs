// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the GUI gets ready in the background (`docs/adr/0027-interface-hitches.md`):
//! the texture files its interfaces can draw and the font faces it uses,
//! so opening an interface does not stop a frame to decode a texture or
//! rasterise a face. Attached to every GUI draw list
//! ([`abyssal_ui::UiDrawList::warm`]); the render thread loads them a few per
//! frame. `ABYSSAL_WARM=0` turns it off (measurements, image checks).

use std::path::Path;
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_font::{FONT_SLOTS, FontWarmup};
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_ui::{GuiWarm, Ui, UiResources};
use abyssal_xml::Element;

use super::Content;

/// False when `ABYSSAL_WARM=0`.
pub fn enabled() -> bool {
    std::env::var("ABYSSAL_WARM").map_or(true, |v| v != "0")
}

/// Every `texture` attribute of `el` and its descendants, resolved like the
/// views resolve them (against the install root, ignoring case).
fn element_textures(
    el: &Element,
    root: &Path,
    resolver: &CaseInsensitiveResolver,
    out: &mut Vec<Arc<Path>>,
) {
    if let Some(raw) = el.attr("texture") {
        let raw = raw.trim();
        if !raw.is_empty()
            && let Some(r) = resolver.resolve(&root.join(raw))
        {
            out.push(Arc::from(r.path.as_path()));
        }
    }
    for child in &el.children {
        element_textures(child, root, resolver, out);
    }
}

/// A content sprite's texture file (resolved, else resolved from its raw
/// value as the views do).
fn sprite_texture(
    sprite: &abyssal_content::prefabs::SpriteDef,
    root: &Path,
    resolver: &CaseInsensitiveResolver,
) -> Option<Arc<Path>> {
    sprite.texture.clone().or_else(|| {
        resolver
            .resolve(&root.join(&sprite.texture_raw))
            .map(|r| Arc::from(r.path.as_path()))
    })
}

/// Files larger than this (RGBA8 bytes) are not preloaded.
const MAX_PRELOAD_BYTES: u64 = 4 << 20;

/// Item components whose interfaces draw sprites of their own element
/// (machine panels and container slots): their `texture` attributes are GUI
/// textures. Other components' textures (wearables, holdables, lights) are
/// world textures and are not listed.
const GUI_COMPONENTS: &[&str] = &[
    "reactor",
    "singularityreactor",
    "sonar",
    "steering",
    "minimap",
    "fabricator",
    "deconstructor",
    "pump",
    "engine",
    "powertransfer",
    "relaycomponent",
    "powercontainer",
    "terminal",
    "custominterface",
    "circuitbox",
    "connectionpanel",
    "itemcontainer",
];

/// Styles only the main menu draws; a round does not preload their pictures.
const MENU_STYLES: &[&str] = &["TitleText", "MainMenuVignette", "MainMenuBackground"];

/// The texture files the GUI can draw, in load order: every style texture,
/// then for a round (`items`: the prefab indices of the items present) the
/// inventory icons (else the sprite) and GUI component sprites of those
/// items, the health window sprites of crew species, affliction and job
/// icons. Each group sorted; a file listed by an
/// earlier group is not repeated.
pub fn gui_textures(content: &Content, language: &str, items: Option<&[usize]>) -> Vec<Arc<Path>> {
    let root = content.install_root.as_path();
    let resolver = CaseInsensitiveResolver::new();
    let mut groups: Vec<Vec<Arc<Path>>> = vec![
        content
            .styles
            .texture_files(language, if items.is_some() { MENU_STYLES } else { &[] }),
    ];
    if let Some(items) = items {
        let mut icons = Vec::new();
        for &p in items {
            let Some(prefab) = content.prefabs.items.get(p) else {
                continue;
            };
            let icon = prefab
                .inventory_ui
                .icon
                .as_ref()
                .or(prefab.sprite.as_ref())
                .and_then(|s| sprite_texture(s, root, &resolver));
            icons.extend(icon);
            for c in prefab.components.iter().filter(|c| {
                GUI_COMPONENTS
                    .iter()
                    .any(|n| c.name.eq_ignore_ascii_case(n))
            }) {
                element_textures(&c.element, root, &resolver, &mut icons);
            }
        }
        let mut people = Vec::new();
        // The health window of crew species (`<health>`: silhouette, limb
        // sprites).
        for c in content
            .characters
            .species
            .iter()
            .filter(|c| c.has_character_info)
        {
            for health in c.element.children_named("health") {
                element_textures(health, root, &resolver, &mut people);
            }
        }
        for a in &content.characters.afflictions.prefabs {
            if let Some(icon) = &a.icon {
                element_textures(icon, root, &resolver, &mut people);
            }
        }
        for job in &content.crew.jobs.jobs {
            for icon in [&job.icon, &job.icon_small].into_iter().flatten() {
                element_textures(icon, root, &resolver, &mut people);
            }
        }
        groups.push(icons);
        groups.push(people);
    }
    let mut out = load_order(groups);
    // Large single images (menu and death-screen art, world sprite sheets
    // used as icons) are left to their first use: preloading them would
    // keep hundreds of MiB of GPU memory for pictures interfaces rarely show.
    out.retain(|p| {
        image::image_dimensions(p.as_ref())
            .is_ok_and(|(w, h)| u64::from(w) * u64::from(h) * 4 <= MAX_PRELOAD_BYTES)
    });
    for p in &out {
        tracing::debug!("gui preload file: {}", p.display());
    }
    out
}

/// The groups in order, each sorted; a file of an earlier group is not
/// repeated. Independent of the order files were found in.
fn load_order(groups: Vec<Vec<Arc<Path>>>) -> Vec<Arc<Path>> {
    let mut out: Vec<Arc<Path>> = Vec::new();
    let mut seen = abyssal_core::collections::HashSet::default();
    for mut group in groups {
        group.sort();
        group.dedup();
        out.extend(group.into_iter().filter(|p| seen.insert(Arc::clone(p))));
    }
    out
}

/// Starts the font warm-up for the GUI's font slots as `ui` resolves them
/// (language, screen size, text scale); dynamic faces get the most frequent
/// characters of the language's texts.
pub fn fonts(content: &Content, language: &str, ui: &mut Ui) -> Arc<FontWarmup> {
    let resolved: Vec<_> = FONT_SLOTS.iter().filter_map(|s| ui.font(s)).collect();
    let faces = FontWarmup::faces_of(resolved.iter().map(AsRef::as_ref));
    let texts = content.texts.store(language);
    FontWarmup::start(faces, FontWarmup::charset([texts.selected_texts()]))
}

/// The warm-up for a GUI: textures (see [`gui_textures`]) and fonts (the
/// GUI's own text renderers only measure and need none). `None` when
/// turned off.
pub fn start(
    content: &Content,
    language: &str,
    ui: &mut Ui,
    items: Option<&[usize]>,
) -> Option<GuiWarm> {
    if !enabled() {
        tracing::info!("gui warm-up off (ABYSSAL_WARM=0)");
        return None;
    }
    let started = std::time::Instant::now();
    let textures: Arc<[Arc<Path>]> = gui_textures(content, language, items).into();
    let fonts = fonts(content, language, ui);
    tracing::info!(
        "gui warm-up: {} texture files, {} font faces (listed in {:.1} ms)",
        textures.len(),
        fonts.faces().len(),
        started.elapsed().as_secs_f64() * 1000.0
    );
    Some(GuiWarm {
        textures,
        fonts: Some(fonts),
        round: items.is_some(),
    })
}

/// [`start`] for a GUI of `size` pixels with `settings`' language and
/// scales (a GUI of its own resolves the font slots).
pub fn start_for(
    content: &Content,
    settings: &Settings,
    size: (u32, u32),
    items: Option<&[usize]>,
) -> Option<GuiWarm> {
    if !enabled() {
        tracing::info!("gui warm-up off (ABYSSAL_WARM=0)");
        return None;
    }
    let language = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref())
        .language()
        .original
        .to_owned();
    let mut ui = Ui::new(resources(content, settings, &language), size).ok()?;
    start(content, &language, &mut ui, items)
}

fn resources(content: &Content, settings: &Settings, language: &str) -> UiResources {
    let g = &settings.graphics;
    UiResources {
        styles: Arc::clone(&content.styles),
        fonts: Arc::clone(&content.fonts),
        install_root: Arc::from(content.install_root.as_path()),
        language: language.to_owned(),
        hud_scale: g.hud_scale,
        inventory_scale: g.inventory_scale,
        text_scale: g.text_scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<Arc<Path>> {
        names.iter().map(|n| Arc::from(Path::new(n))).collect()
    }

    #[test]
    fn the_load_order_is_by_group_then_path_without_repeats() {
        let a = load_order(vec![
            paths(&["ui/b.png", "ui/a.png", "ui/b.png"]),
            paths(&["items/z.png", "ui/a.png", "items/c.png"]),
            paths(&["jobs/j.png"]),
        ]);
        assert_eq!(
            a,
            paths(&[
                "ui/a.png",
                "ui/b.png",
                "items/c.png",
                "items/z.png",
                "jobs/j.png"
            ])
        );
        // The order files were found in does not matter.
        let b = load_order(vec![
            paths(&["ui/a.png", "ui/b.png"]),
            paths(&["items/c.png", "items/z.png", "ui/a.png"]),
            paths(&["jobs/j.png"]),
        ]);
        assert_eq!(a, b);
    }
}
