// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `Particles` content type: particle prefabs and particle emitter
//! prefabs (data only; the client runs them).
//!
//! Rules: `docs/specs/particles.md` §2 (prefabs) and §3.1 (emitters).

use abyssal_core::collections::HashMap;

use abyssal_xml::{Element, values};

use super::attrs::{bool_or, color_or, f32_or, i32_or, str_or, vec2_or};
use super::sprite::{Resolve, SpriteDef, TextureContext, parse_sprite};

// Matches original behaviour: `VelocityChange*` are in sim units/s² and
// become display units/s² at load (particles.md §1.1).
const SIM_TO_DISPLAY: f32 = 100.0;

/// Which draw passes may show a particle (`drawtarget`, a flags enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DrawTarget(u8);

impl DrawTarget {
    /// Air passes only.
    pub const AIR: Self = Self(1);
    /// Water passes only.
    pub const WATER: Self = Self(2);
    /// Both.
    pub const BOTH: Self = Self(3);

    /// True when the target includes all flags of `other`.
    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Parses names (`Air`, `Water`, `Both`, comma-separated flags, any
    /// case) or a number; `None` when nothing matches.
    fn parse(value: &str) -> Option<Self> {
        let mut bits = 0u8;
        for part in value.split(',') {
            let part = part.trim();
            bits |= match part.to_ascii_lowercase().as_str() {
                "air" => 1,
                "water" => 2,
                "both" => 3,
                _ => u8::try_from(part.parse::<i32>().ok()?).ok()?,
            };
        }
        Some(Self(bits))
    }
}

/// Draw order of particles (`particles.md` §3.3, §8.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DrawOrder {
    /// Default order.
    #[default]
    Default,
    /// Drawn in both the outside and the in-hull passes.
    Foreground,
    /// Drawn only by the level background.
    Background,
}

impl DrawOrder {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "default" | "0" => Some(Self::Default),
            "foreground" | "1" => Some(Self::Foreground),
            "background" | "2" => Some(Self::Background),
            _ => None,
        }
    }
}

/// Blend state of a particle prefab (`particles.md` §8.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParticleBlend {
    /// Straight-alpha blending (the batch's NonPremultiplied state).
    #[default]
    AlphaBlend,
    /// Additive.
    Additive,
}

impl ParticleBlend {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "alphablend" | "0" => Some(Self::AlphaBlend),
            "additive" | "1" => Some(Self::Additive),
            _ => None,
        }
    }
}

/// Sprite-sheet layout of an animated particle sprite (`particles.md` §2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetLayout {
    /// Columns (≥ 1).
    pub columns: i32,
    /// Rows (≥ 1).
    pub rows: i32,
    /// Unused cells at the end.
    pub empty_frames: i32,
}

impl SheetLayout {
    /// Cell size: source size ÷ columns/rows with integer division.
    pub fn cell(&self, source: [f32; 4]) -> [f32; 2] {
        [
            ((source[2] as i32) / self.columns) as f32,
            ((source[3] as i32) / self.rows) as f32,
        ]
    }

    /// Number of frames (rows × columns − empty frames).
    pub fn frame_count(&self) -> i32 {
        self.rows * self.columns - self.empty_frames
    }

    /// Frame rectangles in row-major order for a resolved source rect.
    pub fn frames(&self, source: [f32; 4]) -> Vec<[f32; 4]> {
        let [cw, ch] = self.cell(source);
        let n = self.frame_count().max(0);
        (0..n)
            .map(|k| {
                let (column, row) = (k % self.columns, k / self.columns);
                [
                    (source[0] + column as f32 * cw).trunc(),
                    (source[1] + row as f32 * ch).trunc(),
                    cw.trunc(),
                    ch.trunc(),
                ]
            })
            .collect()
    }
}

/// One sprite of a particle prefab.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticleSprite {
    /// The sprite (texture, source rect, relative origin).
    pub sprite: SpriteDef,
    /// Sheet layout for `spritesheet`/`animatedsprite` children.
    pub sheet: Option<SheetLayout>,
}

/// A particle emitter prefab (`particles.md` §3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct EmitterPrefab {
    /// Identifier of the emitted particle prefab.
    pub particle: String,
    /// Emitter id (status-effect hook).
    pub id: String,
    /// Emission angle range in degrees, as stored.
    pub angle_deg: [f32; 2],
    /// Emission angle range in radians (each end clamped to ±360° first).
    pub angle: [f32; 2],
    /// Spawn offset range along the emission direction.
    pub distance: [f32; 2],
    /// Emission speed range (px/s).
    pub velocity: [f32; 2],
    /// Random size multiplier range.
    pub scale: [f32; 2],
    /// Per-axis size multiplier.
    pub scale_multiplier: [f32; 2],
    /// Burst interval (s).
    pub emit_interval: f32,
    /// Particles per burst.
    pub particle_amount: i32,
    /// Continuous rate (particles/s).
    pub particles_per_second: f32,
    /// Ray mode spacing (px).
    pub emit_across_ray_interval: f32,
    /// Initial delay (s of emit-call time).
    pub initial_delay: f32,
    /// Emitted particles collide every update.
    pub high_quality_collision: bool,
    /// Status-effect caller flags.
    pub copy_entity_angle: bool,
    /// Status-effect caller flags.
    pub copy_entity_dir: bool,
    /// Status-effect caller flags.
    pub copy_target_angle: bool,
    /// Sub-emitters: size multiplier = max(parent size).
    pub copy_parent_particle_scale: bool,
    /// Colour multiplier (bytes).
    pub color_multiplier: [u8; 4],
    /// Lifetime multiplier passed to the particle.
    pub lifetime_multiplier: f32,
    /// Hitscan tracer mode.
    pub use_tracer_points: bool,
    /// Emitter draw order (after `drawontop`).
    pub draw_order: DrawOrder,
}

impl EmitterPrefab {
    /// Reads an emitter element (`particles.md` §3.1). The shorthands
    /// (`angle`, `distance`, `velocity`) and their min/max attributes are
    /// applied in document order: the later attribute wins.
    pub fn parse(el: &Element) -> Self {
        let pair = |min: &str, max: &str, short: &str| {
            let mut v = [0.0f32; 2];
            for (name, value) in &el.attributes {
                let Ok(x) = values::parse_f32(value.trim()) else {
                    continue;
                };
                if name.eq_ignore_ascii_case(min) {
                    v[0] = x;
                } else if name.eq_ignore_ascii_case(max) {
                    v[1] = x;
                } else if name.eq_ignore_ascii_case(short) {
                    v = [x, x];
                }
            }
            v
        };
        let angle_deg = pair("anglemin", "anglemax", "angle");
        let draw_order = if bool_or(el, "drawontop", false) {
            DrawOrder::Foreground
        } else {
            el.attr("draworder")
                .and_then(DrawOrder::parse)
                .unwrap_or_default()
        };
        Self {
            particle: str_or(el, "particle").trim().to_owned(),
            id: str_or(el, "id").trim().to_owned(),
            angle_deg,
            angle: angle_deg.map(|a| a.clamp(-360.0, 360.0).to_radians()),
            distance: pair("distancemin", "distancemax", "distance"),
            velocity: pair("velocitymin", "velocitymax", "velocity"),
            scale: [f32_or(el, "scalemin", 1.0), f32_or(el, "scalemax", 1.0)],
            scale_multiplier: vec2_or(el, "scalemultiplier", [1.0, 1.0]),
            emit_interval: f32_or(el, "emitinterval", 0.0),
            particle_amount: i32_or(el, "particleamount", 0),
            particles_per_second: f32_or(el, "particlespersecond", 0.0),
            emit_across_ray_interval: f32_or(el, "emitacrossrayinterval", 0.0),
            initial_delay: f32_or(el, "initialdelay", 0.0),
            high_quality_collision: bool_or(el, "highqualitycollisiondetection", false),
            copy_entity_angle: bool_or(el, "copyentityangle", false),
            copy_entity_dir: bool_or(el, "copyentitydir", true),
            copy_target_angle: bool_or(el, "copytargetangle", false),
            copy_parent_particle_scale: bool_or(el, "copyparentparticlescale", false),
            color_multiplier: color_or(el, "colormultiplier", [255; 4]),
            lifetime_multiplier: f32_or(el, "lifetimemultiplier", 1.0),
            use_tracer_points: bool_or(el, "usetracerpoints", false),
            draw_order,
        }
    }
}

/// A particle prefab (`particles.md` §2.2–§2.5), with the derived values of
/// §2.3 already applied.
#[derive(Debug, Clone, PartialEq)]
pub struct ParticlePrefab {
    /// Identifier (the element name, as written).
    pub identifier: String,
    /// Lifetime (s); the upper bound when `lifetime_min` > 0.
    pub lifetime: f32,
    /// Lower lifetime bound (0 = fixed lifetime).
    pub lifetime_min: f32,
    /// Start delay range (s).
    pub start_delay: [f32; 2],
    /// Angular velocity range (rad/s).
    pub angular_velocity: [f32; 2],
    /// Start rotation range (rad).
    pub start_rotation: [f32; 2],
    /// Rotation follows the velocity.
    pub rotate_to_direction: bool,
    /// Quadratic drag in air.
    pub drag: f32,
    /// Quadratic drag in water.
    pub water_drag: f32,
    /// Acceleration in air (display units/s²).
    pub velocity_change: [f32; 2],
    /// Acceleration in water (display units/s²).
    pub velocity_change_water: [f32; 2],
    /// May get a current hull.
    pub can_enter_subs: bool,
    /// Collider radius (after the default of §2.3).
    pub collision_radius: f32,
    /// Collider not scaled by the size.
    pub invariant_collision_size: bool,
    /// Collides with hull walls.
    pub use_collision: bool,
    /// Deleted instead of bouncing.
    pub delete_on_collision: bool,
    /// Tangential velocity lost at a bounce.
    pub friction: f32,
    /// Normal velocity kept at a bounce.
    pub restitution: f32,
    /// Start size range (one random factor for both axes).
    pub start_size: [[f32; 2]; 2],
    /// Size change range per second.
    pub size_change: [[f32; 2]; 2],
    /// Time the draw size eases in over.
    pub grow_time: f32,
    /// Colour at birth.
    pub start_color: [u8; 4],
    /// Colour at half life (with `use_middle_color`).
    pub middle_color: [u8; 4],
    /// Colour at death.
    pub end_color: [u8; 4],
    /// Start → middle → end.
    pub use_middle_color: bool,
    /// Draw passes that may show it.
    pub draw_target: DrawTarget,
    /// Prefab draw order (used only by emitters).
    pub draw_order: DrawOrder,
    /// Skips creation culling; may replace non-"always" particles.
    pub draw_always: bool,
    /// Blend of its passes.
    pub blend: ParticleBlend,
    /// Replacement priority at the limit.
    pub priority: i32,
    /// One animation cycle (s).
    pub anim_duration: f32,
    /// Loop the animation.
    pub loop_anim: bool,
    /// Sprites in document order.
    pub sprites: Vec<ParticleSprite>,
    /// Sub-emitters in document order.
    pub sub_emitters: Vec<EmitterPrefab>,
}

impl ParticlePrefab {
    /// Reads a prefab element; errors (sprites without textures, no
    /// sprites at all) are pushed to `errors`, the prefab is kept.
    pub fn parse(el: &Element, ctx: TextureContext<'_>, errors: &mut Vec<String>) -> Self {
        let deg = |min: &str, max: &str, short: &str| {
            let mut v = [f32_or(el, min, 0.0), f32_or(el, max, 0.0)];
            if let Some(s) = el
                .attr(short)
                .and_then(|s| values::parse_f32(s.trim()).ok())
            {
                v = [s, s];
            }
            v.map(f32::to_radians)
        };
        let vec_range = |min: &str, max: &str, short: &str, default: [f32; 2]| {
            let mut v = [vec2_or(el, min, default), vec2_or(el, max, default)];
            if el.attr(short).is_some() {
                let s = vec2_or(el, short, default);
                v = [s, s];
            }
            v
        };
        let velocity_change = vec2_or(el, "velocitychange", [0.0; 2]);
        let velocity_change_water = if el.attr("velocitychangewater").is_some() {
            vec2_or(el, "velocitychangewater", [0.0; 2])
        } else {
            velocity_change
        };
        let draw_order = if bool_or(el, "drawontop", false) {
            DrawOrder::Foreground
        } else {
            el.attr("draworder")
                .and_then(DrawOrder::parse)
                .unwrap_or_default()
        };
        let mut sprites = Vec::new();
        let mut sub_emitters = Vec::new();
        for child in &el.children {
            let name = child.name.to_ascii_lowercase();
            match name.as_str() {
                "sprite" | "spritesheet" | "animatedsprite" => {
                    match parse_sprite(child, ctx, false) {
                        Ok(sprite) => {
                            let sheet = (name != "sprite").then(|| SheetLayout {
                                columns: i32_or(child, "columns", 1).max(1),
                                rows: i32_or(child, "rows", 1).max(1),
                                empty_frames: i32_or(child, "emptyframes", 0),
                            });
                            sprites.push(ParticleSprite { sprite, sheet });
                        }
                        Err(e) => errors.push(format!("particle prefab \"{}\": {e}", el.name)),
                    }
                }
                "particleemitter" | "emitter" | "subemitter" => {
                    sub_emitters.push(EmitterPrefab::parse(child));
                }
                _ => {}
            }
        }
        if sprites.is_empty() {
            errors.push(format!("particle prefab \"{}\" has no sprites", el.name));
        }
        let use_collision = bool_or(el, "usecollision", false);
        let blend = el
            .attr("blendstate")
            .and_then(ParticleBlend::parse)
            .unwrap_or_default();
        if blend == ParticleBlend::Additive && draw_order == DrawOrder::Background {
            // Not an error in the original: such particles are never drawn.
            tracing::warn!(
                "particle prefab \"{}\" is additive with background draw order; it is never drawn",
                el.name
            );
        }
        let mut collision_radius = f32_or(el, "collisionradius", 0.0);
        if use_collision && collision_radius <= 0.0 {
            // Half the source width of the first sprite (a sheet's whole
            // rect); a whole-texture sprite is fixed up by the client once
            // the texture size is known (`resolve_whole_texture`).
            collision_radius = sprites.first().map_or(1.0, |s| s.sprite.source[2] / 2.0);
        }
        Self {
            identifier: el.name.clone(),
            lifetime: f32_or(el, "lifetime", 5.0),
            lifetime_min: f32_or(el, "lifetimemin", 0.0),
            start_delay: [
                f32_or(el, "startdelaymin", 0.0),
                f32_or(el, "startdelaymax", 0.0),
            ],
            angular_velocity: deg(
                "angularvelocitymin",
                "angularvelocitymax",
                "angularvelocity",
            ),
            start_rotation: deg("startrotationmin", "startrotationmax", "startrotation"),
            rotate_to_direction: bool_or(el, "rotatetodirection", false),
            drag: f32_or(el, "drag", 0.0),
            water_drag: f32_or(el, "waterdrag", 0.0),
            velocity_change: velocity_change.map(|v| v * SIM_TO_DISPLAY),
            velocity_change_water: velocity_change_water.map(|v| v * SIM_TO_DISPLAY),
            can_enter_subs: bool_or(el, "canentersubs", true),
            collision_radius,
            invariant_collision_size: bool_or(el, "invariantcollisionsize", false),
            use_collision,
            delete_on_collision: bool_or(el, "deleteoncollision", false),
            friction: f32_or(el, "friction", 0.5),
            restitution: f32_or(el, "restitution", 0.5),
            start_size: vec_range("startsizemin", "startsizemax", "startsize", [1.0, 1.0]),
            size_change: vec_range("sizechangemin", "sizechangemax", "sizechange", [0.0, 0.0]),
            grow_time: f32_or(el, "growtime", 0.0),
            start_color: color_or(el, "startcolor", [255; 4]),
            middle_color: color_or(el, "middlecolor", [255; 4]),
            end_color: color_or(el, "endcolor", [255; 4]),
            use_middle_color: bool_or(el, "usemiddlecolor", false),
            draw_target: el
                .attr("drawtarget")
                .and_then(DrawTarget::parse)
                .unwrap_or(DrawTarget::AIR),
            draw_order,
            draw_always: bool_or(el, "drawalways", false),
            blend,
            priority: i32_or(el, "priority", 0),
            anim_duration: f32_or(el, "animduration", 1.0),
            loop_anim: bool_or(el, "loopanim", true),
            sprites,
            sub_emitters,
        }
    }

    /// Fills in the source size of whole-texture sprites (zero source size)
    /// from `texture_size`, and the default collision radius when it came
    /// from such a sprite (`particles.md` §2.3).
    pub fn resolve_whole_texture(&mut self, texture_size: &dyn Fn(&SpriteDef) -> Option<[f32; 2]>) {
        let mut first_width = None;
        for (i, s) in self.sprites.iter_mut().enumerate() {
            if s.sprite.uses_whole_texture()
                && let Some([w, h]) = texture_size(&s.sprite)
            {
                s.sprite.source[2] = w;
                s.sprite.source[3] = h;
                if i == 0 {
                    first_width = Some(w);
                }
            }
        }
        if let Some(w) = first_width
            && self.use_collision
            && self.collision_radius <= 0.0
        {
            self.collision_radius = w / 2.0;
        }
    }

    /// End-position estimate used by creation culling (`particles.md` §2.3):
    /// air acceleration, nominal lifetime, no drag.
    pub fn end_position(&self, start: [f32; 2], velocity: [f32; 2]) -> [f32; 2] {
        let t = self.lifetime;
        [
            start[0] + velocity[0] * t + 0.5 * self.velocity_change[0] * t * t,
            start[1] + velocity[1] * t + 0.5 * self.velocity_change[1] * t * t,
        ]
    }
}

/// One `Particles` file of an enabled package.
pub struct ParticleFile<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Package index: core 0, then regular packages from the top (lower
    /// wins for overrides).
    pub priority: usize,
    /// Resolver of the owning package.
    pub resolve: &'a Resolve<'a>,
}

/// The active particle prefabs.
#[derive(Debug, Default, Clone)]
pub struct ParticlePrefabs {
    /// Prefabs in load order.
    pub prefabs: Vec<ParticlePrefab>,
    ids: HashMap<String, usize>,
    /// Errors, with the package index they belong to.
    pub errors: Vec<(usize, String)>,
}

struct Candidate<'a> {
    element: &'a Element,
    file: usize,
    is_override: bool,
}

fn collect<'a>(
    el: &'a Element,
    file: usize,
    is_override: bool,
    root: bool,
    out: &mut Vec<Candidate<'a>>,
    clears: &mut bool,
) {
    if el.is("override") {
        for child in &el.children {
            collect(child, file, true, false, out, clears);
        }
    } else if el.is("clear") {
        *clears = true;
    } else if root && (el.is("prefabs") || el.is("particles")) {
        for child in &el.children {
            collect(child, file, is_override, false, out, clears);
        }
    } else {
        out.push(Candidate {
            element: el,
            file,
            is_override,
        });
    }
}

impl ParticlePrefabs {
    /// Builds the registry from the `Particles` files of the enabled
    /// packages (generic prefab-file rules: `<Override>`, `<Clear>`,
    /// duplicates; `content-packages.md` §5.2).
    pub fn build(files: &[ParticleFile<'_>]) -> Self {
        let mut out = Self::default();
        let mut candidates = Vec::new();
        let mut clear_floor: Option<usize> = None;
        for (i, file) in files.iter().enumerate() {
            let mut clears = false;
            collect(file.root, i, false, true, &mut candidates, &mut clears);
            if clears {
                clear_floor = Some(clear_floor.map_or(file.priority, |f| f.max(file.priority)));
            }
        }
        let mut order: Vec<String> = Vec::new();
        let mut chosen: HashMap<String, Candidate<'_>> = HashMap::default();
        for c in candidates {
            let priority = files[c.file].priority;
            if clear_floor.is_some_and(|floor| priority < floor) {
                continue;
            }
            let key = c.element.name.to_ascii_lowercase();
            match chosen.get(&key) {
                None => {
                    order.push(key.clone());
                    chosen.insert(key, c);
                }
                Some(existing) => {
                    let existing_priority = files[existing.file].priority;
                    if c.is_override {
                        if !existing.is_override || priority < existing_priority {
                            chosen.insert(key, c);
                        }
                    } else if !existing.is_override {
                        out.errors.push((
                            priority,
                            format!(
                                "a particle prefab with the identifier \"{}\" already exists; try overriding",
                                c.element.name
                            ),
                        ));
                    }
                }
            }
        }
        for key in order {
            let Some(c) = chosen.remove(&key) else {
                continue;
            };
            let file = &files[c.file];
            let ctx = TextureContext {
                folder: "",
                resolve: file.resolve,
            };
            let mut errors = Vec::new();
            let prefab = ParticlePrefab::parse(c.element, ctx, &mut errors);
            out.errors
                .extend(errors.into_iter().map(|e| (file.priority, e)));
            out.ids.insert(key, out.prefabs.len());
            out.prefabs.push(prefab);
        }
        out
    }

    /// Prefab index by identifier (case-insensitive).
    pub fn index(&self, identifier: &str) -> Option<usize> {
        self.ids.get(&identifier.to_ascii_lowercase()).copied()
    }

    /// Prefab by identifier (case-insensitive).
    pub fn get(&self, identifier: &str) -> Option<&ParticlePrefab> {
        self.index(identifier).map(|i| &self.prefabs[i])
    }
}

/// Builds the registry from loaded package files (as
/// [`super::build_from_reports`] does for map entity prefabs).
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &std::path::Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> ParticlePrefabs {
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
            if !entry.kind.eq_ignore_ascii_case("particles") {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            files.push(ParticleFile {
                root: &doc.root,
                priority: report.package,
                resolve: resolvers[report.package].as_ref(),
            });
        }
    }
    ParticlePrefabs::build(&files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    fn build(docs: &[(&Document, usize)]) -> ParticlePrefabs {
        let files: Vec<ParticleFile<'_>> = docs
            .iter()
            .map(|(d, p)| ParticleFile {
                root: &d.root,
                priority: *p,
                resolve: &none,
            })
            .collect();
        ParticlePrefabs::build(&files)
    }

    const FULL: &str = r#"<particles>
  <Everything lifetime="2" lifetimemin="1" startdelaymin="0.1" startdelaymax="0.2"
    angularvelocitymin="-90" angularvelocitymax="90" startrotationmin="0" startrotationmax="180"
    rotatetodirection="true" drag="1.5" waterdrag="2.5" velocitychange="0,-9.8"
    velocitychangewater="1,2" canentersubs="false" collisionradius="7" invariantcollisionsize="true"
    usecollision="true" deleteoncollision="true" friction="0.1" restitution="0.3"
    startsizemin="0.5,0.25" startsizemax="1,2" sizechangemin="0.1,0.2" sizechangemax="0.3,0.4"
    growtime="0.05" startcolor="255,0,0,255" middlecolor="0,255,0,128" endcolor="0,0,255,0"
    usemiddlecolor="true" drawtarget="Both" draworder="Background" drawalways="true"
    blendstate="additive" priority="5" animduration="2" loopanim="false" startalpha="1">
    <Sprite texture="Content/a.png" sourcerect="0,0,64,32" origin="0.25,0.75"/>
    <AnimatedSprite texture="Content/b.png" sourcerect="0,0,1024,1024" columns="4" rows="8" emptyframes="2"/>
    <ParticleEmitter particle="Spark" particlespersecond="3" anglemin="0" anglemax="400" velocity="10"
      copyparentparticlescale="true" drawontop="true" position="0,0"/>
  </Everything>
  <defaults><Sprite texture="Content/c.png" sourcerect="0,0,10,10"/></defaults>
  <shorthand startsizemin="9,9" startsize="2,3" sizechange="0.5,0.5" angularvelocity="180"
    startrotation="90" drawontop="true" draworder="Background" velocitychange="0,1" usecollision="true">
    <SpriteSheet texture="Content/d.png" sourcerect="10,20,100,50" columns="3" rows="2"/>
  </shorthand>
  <nosprites lifetime="1"/>
</particles>"#;

    #[test]
    fn every_attribute_and_derived_value() {
        let doc = Document::parse(FULL).unwrap();
        let p = build(&[(&doc, 0)]);
        assert_eq!(p.errors.len(), 1, "{:?}", p.errors);
        assert!(p.errors[0].1.contains("nosprites"));
        let e = p.get("EVERYTHING").unwrap();
        assert_eq!((e.lifetime, e.lifetime_min), (2.0, 1.0));
        assert_eq!(e.start_delay, [0.1, 0.2]);
        assert_eq!(
            e.angular_velocity,
            [(-90f32).to_radians(), 90f32.to_radians()]
        );
        assert_eq!(e.start_rotation, [0.0, 180f32.to_radians()]);
        assert!(e.rotate_to_direction);
        assert_eq!((e.drag, e.water_drag), (1.5, 2.5));
        assert_eq!(e.velocity_change, [0.0, -980.0]);
        assert_eq!(e.velocity_change_water, [100.0, 200.0]);
        assert!(!e.can_enter_subs);
        assert_eq!(e.collision_radius, 7.0);
        assert!(e.invariant_collision_size && e.use_collision && e.delete_on_collision);
        assert_eq!((e.friction, e.restitution), (0.1, 0.3));
        assert_eq!(e.start_size, [[0.5, 0.25], [1.0, 2.0]]);
        assert_eq!(e.size_change, [[0.1, 0.2], [0.3, 0.4]]);
        assert_eq!(e.grow_time, 0.05);
        assert_eq!(e.start_color, [255, 0, 0, 255]);
        assert_eq!(e.middle_color, [0, 255, 0, 128]);
        assert_eq!(e.end_color, [0, 0, 255, 0]);
        assert!(e.use_middle_color);
        assert_eq!(e.draw_target, DrawTarget::BOTH);
        assert_eq!(e.draw_order, DrawOrder::Background);
        assert!(e.draw_always);
        assert_eq!(e.blend, ParticleBlend::Additive);
        assert_eq!(e.priority, 5);
        assert_eq!((e.anim_duration, e.loop_anim), (2.0, false));
        assert_eq!(e.sprites.len(), 2);
        assert_eq!(e.sprites[0].sprite.origin, [0.25, 0.75]);
        assert!(e.sprites[0].sheet.is_none());
        let sheet = e.sprites[1].sheet.unwrap();
        assert_eq!(sheet.frame_count(), 30);
        let frames = sheet.frames(e.sprites[1].sprite.source);
        assert_eq!(frames.len(), 30);
        assert_eq!(frames[5], [256.0, 128.0, 256.0, 128.0]);
        let em = &e.sub_emitters[0];
        assert_eq!(em.particle, "Spark");
        assert_eq!(em.particles_per_second, 3.0);
        assert_eq!(em.angle_deg, [0.0, 400.0]);
        assert_eq!(em.angle, [0.0, 360f32.to_radians()], "clamped to ±360°");
        assert_eq!(em.velocity, [10.0, 10.0]);
        assert!(em.copy_parent_particle_scale);
        assert_eq!(em.draw_order, DrawOrder::Foreground);
        assert_eq!(em.scale, [1.0, 1.0]);
        assert!(em.copy_entity_dir);
    }

    #[test]
    fn defaults_and_shorthands() {
        let doc = Document::parse(FULL).unwrap();
        let p = build(&[(&doc, 0)]);
        let d = p.get("defaults").unwrap();
        assert_eq!(d.lifetime, 5.0);
        assert_eq!(d.start_size, [[1.0, 1.0], [1.0, 1.0]]);
        assert_eq!(d.size_change, [[0.0, 0.0], [0.0, 0.0]]);
        assert_eq!((d.friction, d.restitution), (0.5, 0.5));
        assert_eq!(d.start_color, [255; 4]);
        assert_eq!(d.draw_target, DrawTarget::AIR);
        assert_eq!(d.draw_order, DrawOrder::Default);
        assert_eq!(d.blend, ParticleBlend::AlphaBlend);
        assert!(d.can_enter_subs && d.loop_anim && !d.use_collision);
        assert_eq!(d.anim_duration, 1.0);
        assert_eq!(d.collision_radius, 0.0, "no default without collision");
        let s = p.get("shorthand").unwrap();
        assert_eq!(s.start_size, [[2.0, 3.0], [2.0, 3.0]], "the shorthand wins");
        assert_eq!(s.size_change, [[0.5, 0.5], [0.5, 0.5]]);
        assert_eq!(s.angular_velocity, [180f32.to_radians(); 2]);
        assert_eq!(s.start_rotation, [90f32.to_radians(); 2]);
        assert_eq!(s.draw_order, DrawOrder::Foreground, "drawontop wins");
        assert_eq!(
            s.velocity_change_water, s.velocity_change,
            "copied when absent"
        );
        assert_eq!(s.velocity_change, [0.0, 100.0]);
        // Default radius: half the source width of the first sprite (the
        // whole sheet rect).
        assert_eq!(s.collision_radius, 50.0);
        let sheet = s.sprites[0].sheet.unwrap();
        assert_eq!(sheet.cell(s.sprites[0].sprite.source), [33.0, 25.0]);
        assert_eq!(
            sheet.frames(s.sprites[0].sprite.source)[4],
            [43.0, 45.0, 33.0, 25.0]
        );
        let none = p.get("nosprites").unwrap();
        assert!(none.sprites.is_empty(), "kept, never spawns");
    }

    #[test]
    fn emitter_shorthands_follow_document_order() {
        // particles.md §3.1: the later attribute wins.
        let parse = |xml: &str| EmitterPrefab::parse(&Document::parse(xml).unwrap().root);
        assert_eq!(
            parse(r#"<e angle="30" anglemax="50"/>"#).angle_deg,
            [30.0, 50.0]
        );
        assert_eq!(
            parse(r#"<e anglemax="50" angle="30"/>"#).angle_deg,
            [30.0, 30.0]
        );
        assert_eq!(
            parse(r#"<e velocitymin="1" velocity="5" velocitymax="9"/>"#).velocity,
            [5.0, 9.0]
        );
        assert_eq!(parse(r#"<e distance="7"/>"#).distance, [7.0, 7.0]);
    }

    #[test]
    fn overrides_clear_and_duplicates() {
        let core = Document::parse(
            r#"<prefabs><a lifetime="1"><sprite texture="x.png" sourcerect="0,0,1,1"/></a><b/></prefabs>"#,
        )
        .unwrap();
        let modded = Document::parse(
            r#"<Override><A lifetime="2"><sprite texture="y.png" sourcerect="0,0,1,1"/></A></Override>"#,
        )
        .unwrap();
        let p = build(&[(&core, 0), (&modded, 1)]);
        assert_eq!(p.get("a").unwrap().lifetime, 2.0);
        assert_eq!(p.prefabs.len(), 2);
        let dup = Document::parse(r#"<particles><b/></particles>"#).unwrap();
        let p = build(&[(&core, 0), (&dup, 1)]);
        assert!(p.errors.iter().any(|(_, e)| e.contains("already exists")));
        let clear = Document::parse(r#"<particles><Clear/><c/></particles>"#).unwrap();
        let p = build(&[(&core, 0), (&clear, 1)]);
        assert!(p.get("a").is_none());
        assert!(p.get("c").is_some());
    }

    #[test]
    fn end_position_and_whole_texture() {
        let doc = Document::parse(
            r#"<particles><w lifetime="1.25" velocitychange="0,-9.8" usecollision="true"><sprite texture="t.png"/></w></particles>"#,
        )
        .unwrap();
        let mut p = build(&[(&doc, 0)]);
        let w = &mut p.prefabs[0];
        // particles.md §13.2: Δy = ½ × (−980) × 1.5625.
        let end = w.end_position([3000.0, 500.0], [-300.0, 0.0]);
        assert_eq!(end, [2625.0, 500.0 - 765.625]);
        assert_eq!(w.collision_radius, 0.0);
        w.resolve_whole_texture(&|_| Some([64.0, 32.0]));
        assert_eq!(w.sprites[0].sprite.source, [0.0, 0.0, 64.0, 32.0]);
        assert_eq!(w.collision_radius, 32.0);
    }
}
