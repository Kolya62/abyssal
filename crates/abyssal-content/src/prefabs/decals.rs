// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hull decal prefabs and grime sprites (content type `Decals`).
//!
//! Rules: `docs/specs/decals.md` §3 (file layout, attributes, edge cases,
//! grime sprites, overrides).

use abyssal_core::collections::HashMap;

use abyssal_xml::Element;

use super::attrs::{color_or, f32_or};
use super::sprite::{Resolve, SpriteDef, TextureContext, parse_sprite};

/// One decal file of an enabled package.
pub struct DecalFile<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Package index: core 0, then regular packages from the top (lower
    /// wins for overrides).
    pub priority: usize,
    /// Resolver of the owning package.
    pub resolve: &'a Resolve<'a>,
}

/// One decal prefab (§3.2).
#[derive(Debug, Clone, PartialEq)]
pub struct DecalPrefab {
    /// Identifier: the element name as written.
    pub identifier: String,
    /// Initial decal colour (RGBA).
    pub color: [u8; 4],
    /// Lower bound of the random scale factor.
    pub min_scale: f32,
    /// Upper bound of the random scale factor.
    pub max_scale: f32,
    /// Seconds until the decal is removed.
    pub lifetime: f32,
    /// Fade-out time, `min(lifetime, value)`.
    pub fade_out: f32,
    /// Fade-in time, `min(lifetime − fade-out, value)`.
    pub fade_in: f32,
    /// The sprite variants in document order.
    pub sprites: Vec<SpriteDef>,
    /// Network identifier (`afflictions.md` §1.3 hash, collision
    /// increment in registry order; an override keeps the key of the
    /// prefab it replaces).
    pub uint_id: u32,
}

impl DecalPrefab {
    /// Parses a prefab element (§3.2). Sprites without a texture are
    /// reported and skipped.
    pub fn parse(el: &Element, ctx: TextureContext<'_>, errors: &mut Vec<String>) -> Self {
        let scale = f32_or(el, "scale", 1.0);
        let lifetime = f32_or(el, "lifetime", 10.0);
        // Matches original behaviour: fade-out is clamped first, then the
        // fade-in to what is left of the lifetime.
        let fade_out = f32_or(el, "fadeouttime", 1.0).min(lifetime);
        let fade_in = f32_or(el, "fadeintime", 0.0).min(lifetime - fade_out);
        let mut sprites = Vec::new();
        for child in el.children.iter().filter(|c| c.is("sprite")) {
            match parse_sprite(child, ctx, false) {
                Ok(s) => sprites.push(s),
                Err(e) => errors.push(format!("decal \"{}\": {e}", el.name)),
            }
        }
        Self {
            identifier: el.name.clone(),
            color: color_or(el, "color", [255; 4]),
            min_scale: f32_or(el, "minscale", scale),
            max_scale: f32_or(el, "maxscale", scale),
            lifetime,
            fade_out,
            fade_in,
            sprites,
            uint_id: 0,
        }
    }
}

/// The active decal prefabs and grime sprites.
#[derive(Debug, Default, Clone)]
pub struct DecalPrefabs {
    /// Prefabs in registry order (the first definition fixes the position).
    pub prefabs: Vec<DecalPrefab>,
    ids: HashMap<String, usize>,
    by_uint: HashMap<u32, usize>,
    /// Grime sprites by index (`GrimeSprite<i>`); `None` for a gap.
    pub grime: Vec<Option<SpriteDef>>,
    /// Errors that refuse the package, with the package index.
    pub errors: Vec<(usize, String)>,
    /// Warnings (prefabs without sprites, §3.3), with the package index.
    pub warnings: Vec<(usize, String)>,
}

/// A prefab or grime entry before override resolution.
struct Entry<'a> {
    element: &'a Element,
    file: usize,
    is_override: bool,
    /// Lower-cased key (`grimesprite<i>` for grime entries).
    key: String,
    grime: Option<usize>,
}

/// Collects the entries of one file (§3.1 steps 1–4).
fn collect<'a>(root: &'a Element, file: usize, out: &mut Vec<Entry<'a>>) {
    let (container, all_override) = if root.is("override") {
        match root.children.first() {
            Some(first) => (first, true),
            None => return,
        }
    } else {
        (root, false)
    };
    let mut grime = 0usize;
    for child in &container.children {
        let (entry, is_override) = if child.is("override") {
            match child.children.first() {
                Some(first) => (first, true),
                None => continue,
            }
        } else {
            (child, all_override)
        };
        if entry.is("grime") {
            out.push(Entry {
                element: entry,
                file,
                is_override,
                key: format!("grimesprite{grime}"),
                grime: Some(grime),
            });
            grime += 1;
        } else {
            out.push(Entry {
                element: entry,
                file,
                is_override,
                key: entry.name.to_ascii_lowercase(),
                grime: None,
            });
        }
    }
}

impl DecalPrefabs {
    /// Builds the registry from the decal files of the enabled packages
    /// (§3.1 step 5, `content-packages.md` §5.2: the override from the
    /// lowest package index wins; a second non-override is an error).
    pub fn build(files: &[DecalFile<'_>]) -> Self {
        let mut out = Self::default();
        let mut entries = Vec::new();
        for (i, f) in files.iter().enumerate() {
            collect(f.root, i, &mut entries);
        }
        let mut order: Vec<String> = Vec::new();
        let mut chosen: HashMap<String, Entry<'_>> = HashMap::default();
        for e in entries {
            let priority = files[e.file].priority;
            match chosen.get(&e.key) {
                None => {
                    order.push(e.key.clone());
                    chosen.insert(e.key.clone(), e);
                }
                Some(existing) => {
                    let existing_priority = files[existing.file].priority;
                    if e.is_override {
                        if !existing.is_override || priority < existing_priority {
                            chosen.insert(e.key.clone(), e);
                        }
                    } else if !existing.is_override {
                        out.errors.push((
                            priority,
                            format!(
                                "a decal prefab with the identifier \"{}\" already exists; try overriding",
                                e.element.name
                            ),
                        ));
                    }
                }
            }
        }
        let mut taken = abyssal_core::collections::HashSet::default();
        for key in order {
            let Some(e) = chosen.remove(&key) else {
                continue;
            };
            let file = &files[e.file];
            let ctx = TextureContext {
                folder: "",
                resolve: file.resolve,
            };
            if let Some(index) = e.grime {
                match parse_sprite(e.element, ctx, false) {
                    Ok(s) => {
                        if out.grime.len() <= index {
                            out.grime.resize(index + 1, None);
                        }
                        out.grime[index] = Some(s);
                    }
                    Err(err) => out
                        .errors
                        .push((file.priority, format!("grime sprite: {err}"))),
                }
                continue;
            }
            let mut errors = Vec::new();
            let mut prefab = DecalPrefab::parse(e.element, ctx, &mut errors);
            out.errors
                .extend(errors.into_iter().map(|m| (file.priority, m)));
            if prefab.sprites.is_empty() {
                // §3.3: the original throws when such a decal is created.
                out.warnings.push((
                    file.priority,
                    format!("decal prefab \"{}\" has no sprites", prefab.identifier),
                ));
            }
            let mut id = crate::afflictions::uint_identifier(&prefab.identifier);
            while !taken.insert(id) {
                id = id.wrapping_add(1);
            }
            prefab.uint_id = id;
            out.ids.insert(key, out.prefabs.len());
            out.by_uint.insert(id, out.prefabs.len());
            out.prefabs.push(prefab);
        }
        if out.grime.iter().all(Option::is_none) && !files.is_empty() {
            // §3.4: G = 0 makes the original divide by zero; drawing falls
            // back to plain rectangles.
            out.errors.push((
                files[0].priority,
                "no grime sprites are loaded; painted hull sections are drawn without them"
                    .to_owned(),
            ));
        }
        out
    }

    /// Prefab index by identifier (case-insensitive).
    pub fn index(&self, identifier: &str) -> Option<usize> {
        self.ids.get(&identifier.to_ascii_lowercase()).copied()
    }

    /// Prefab by identifier (case-insensitive).
    pub fn get(&self, identifier: &str) -> Option<&DecalPrefab> {
        self.index(identifier).map(|i| &self.prefabs[i])
    }

    /// Prefab index by network identifier (§10.4).
    pub fn index_by_uint(&self, id: u32) -> Option<usize> {
        self.by_uint.get(&id).copied()
    }

    /// Grime sprite count `G` (§3.4): largest loaded index + 1.
    pub fn grime_count(&self) -> usize {
        self.grime
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |i| i + 1)
    }

    /// Fills in the source size of whole-texture sprites from the texture
    /// dimensions (`dims` reads an image's size), as particles do.
    pub fn resolve_whole_textures(&mut self, dims: &dyn Fn(&std::path::Path) -> Option<[f32; 2]>) {
        let sprites = self
            .prefabs
            .iter_mut()
            .flat_map(|p| p.sprites.iter_mut())
            .chain(self.grime.iter_mut().flatten());
        for s in sprites {
            if s.uses_whole_texture()
                && let Some(d) = s.texture.as_deref().and_then(dims)
            {
                s.source[2] = d[0];
                s.source[3] = d[1];
            }
        }
    }
}

/// Builds the registry from loaded package files (content type `Decals`).
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &std::path::Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> DecalPrefabs {
    type Resolver<'a> = Box<dyn Fn(&str) -> Option<std::path::PathBuf> + 'a>;
    let resolvers: Vec<Resolver<'_>> = selected
        .iter()
        .map(|owner| {
            let f: Resolver<'_> = Box::new(move |raw: &str| {
                let wanted = crate::ContentPath::new(raw)
                    .resolve(owner, install_root, installed)
                    .ok()?;
                resolver.resolve(&wanted).map(|r| r.path)
            });
            f
        })
        .collect();
    let mut files = Vec::new();
    for report in reports {
        for (entry, result) in &report.files {
            if !entry.kind.eq_ignore_ascii_case("decals") {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            files.push(DecalFile {
                root: &doc.root,
                priority: report.package,
                resolve: resolvers[report.package].as_ref(),
            });
        }
    }
    DecalPrefabs::build(&files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    fn build(docs: &[(&Document, usize)]) -> DecalPrefabs {
        let files: Vec<DecalFile<'_>> = docs
            .iter()
            .map(|(d, p)| DecalFile {
                root: &d.root,
                priority: *p,
                resolve: &none,
            })
            .collect();
        DecalPrefabs::build(&files)
    }

    const FILE: &str = r#"<prefabs>
      <grime texture="g.png" sourcerect="0,0,32,32"/>
      <grime texture="g.png" sourcerect="32,0,32,32"/>
      <plain><sprite texture="a.png" sourcerect="0,0,16,8"/></plain>
      <ranged color="102,0,0,255" scale="2" minscale="1.0" maxscale="1.5" lifetime="6000"
        fadeouttime="20">
        <sprite texture="a.png" sourcerect="256,128,128,128" size="2,1"/>
        <Sprite texture="a.png" sourcerect="256,254,128,128"/>
        <other/>
      </ranged>
      <scaleonly scale="3"><sprite texture="a.png" sourcerect="0,0,1,1"/></scaleonly>
      <clamped lifetime="5" fadeouttime="8" fadeintime="2"><sprite texture="a.png" sourcerect="0,0,1,1"/></clamped>
      <clampedin lifetime="10" fadeouttime="4" fadeintime="9"><sprite texture="a.png" sourcerect="0,0,1,1"/></clampedin>
      <empty/>
    </prefabs>"#;

    #[test]
    fn attributes_defaults_and_clamps() {
        let doc = Document::parse(FILE).expect("xml");
        let r = build(&[(&doc, 0)]);
        let plain = r.get("PLAIN").expect("plain");
        assert_eq!(plain.color, [255; 4]);
        assert_eq!((plain.min_scale, plain.max_scale), (1.0, 1.0));
        assert_eq!(
            (plain.lifetime, plain.fade_out, plain.fade_in),
            (10.0, 1.0, 0.0)
        );
        let ranged = r.get("ranged").expect("ranged");
        assert_eq!(ranged.color, [102, 0, 0, 255]);
        assert_eq!((ranged.min_scale, ranged.max_scale), (1.0, 1.5));
        assert_eq!(ranged.sprites.len(), 2, "non-sprite children ignored");
        assert_eq!(ranged.sprites[0].size, [2.0, 1.0]);
        assert_eq!(r.get("scaleonly").map(|p| p.max_scale), Some(3.0));
        let c = r.get("clamped").expect("clamped");
        assert_eq!((c.fade_out, c.fade_in), (5.0, 0.0));
        let ci = r.get("clampedin").expect("clampedin");
        assert_eq!((ci.fade_out, ci.fade_in), (4.0, 6.0));
        assert!(r.get("empty").is_some_and(|p| p.sprites.is_empty()));
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert_eq!(r.grime_count(), 2);
        assert_eq!(r.grime[1].as_ref().map(|s| s.source[0]), Some(32.0));
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let id = r.prefabs[r.index("ranged").expect("index")].uint_id;
        assert_eq!(r.index_by_uint(id), r.index("ranged"));
    }

    #[test]
    fn overrides_and_duplicates() {
        let core = Document::parse(FILE).expect("xml");
        let dup =
            Document::parse(r#"<prefabs><plain/><grime texture="x.png"/></prefabs>"#).expect("xml");
        let r = build(&[(&core, 0), (&dup, 1)]);
        assert_eq!(r.errors.len(), 2, "{:?}", r.errors);
        assert!(r.errors.iter().all(|(p, _)| *p == 1));

        // Root override: everything inside the container overrides.
        let root = Document::parse(
            r#"<Override><prefabs><plain lifetime="99"><sprite texture="b.png" sourcerect="0,0,2,2"/></plain><grime texture="y.png" sourcerect="0,0,4,4"/></prefabs></Override>"#,
        )
        .expect("xml");
        let r = build(&[(&core, 0), (&root, 1)]);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let plain = r.get("plain").expect("plain");
        assert_eq!(plain.lifetime, 99.0);
        assert_eq!(
            r.grime[0].as_ref().map(|s| s.texture_raw.as_str()),
            Some("y.png")
        );
        assert_eq!(r.index("plain"), Some(0), "position kept");

        // Per-entry override: only the first child.
        let entry = Document::parse(
            r#"<prefabs><Override><ranged lifetime="7"/><plain lifetime="1"/></Override></prefabs>"#,
        )
        .expect("xml");
        let r = build(&[(&core, 0), (&entry, 1)]);
        assert_eq!(r.get("ranged").map(|p| p.lifetime), Some(7.0));
        assert_eq!(r.get("plain").map(|p| p.lifetime), Some(10.0));

        // A root override with several children takes the first as the
        // container (its <sprite> children become prefabs named "sprite").
        let odd = Document::parse(
            r#"<Override><blood><sprite texture="z.png"/></blood><burnt/></Override>"#,
        )
        .expect("xml");
        let r = build(&[(&odd, 0)]);
        assert!(r.get("sprite").is_some());
        assert!(r.get("burnt").is_none());
    }
}
