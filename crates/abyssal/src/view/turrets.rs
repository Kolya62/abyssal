// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Turrets in the submarine view: recoil timers, the barrel poses the item
//! drawing turns the barrels to, the searchlights turned with the barrels
//! and the aim of the turret the controlled character operates.
//!
//! Rules: `docs/specs/turrets.md` §13 (rendering hooks: recoil, lights,
//! crosshair), §3 (geometry), `world-rendering.md` §4.4 (lights without
//! shadows at their texture origin, rotated).

use crate::view::scene::{light_anim, light_brightness};
use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::{MapPrefabs, SpriteDef};
use abyssal_render::world::{LightAnim, WorldLight};
use abyssal_sim::entities::LightState;
use abyssal_sim::sim::item_view::TurretView;
use abyssal_sim::sim::weapons::{LaunchRefusal, WeaponEvent};
use abyssal_sim::{EntityId, EntityKind, Simulation, World};
use abyssal_ui::hud::inventory::turret::{TurretBattery, TurretFlags};
use abyssal_xml::Element;

use super::hud::TurretAim;
use super::items::draw::rotate_ccw;
use super::items::turret::{Recoil, TurretPose, spin_step};

/// One searchlight of a turret: a light component nested in the turret.
#[derive(Debug, Clone, PartialEq)]
struct Searchlight {
    /// Index among the prefab's lights (also the simulation's light index).
    def: usize,
    /// Its component index.
    component: usize,
    /// Scene texture of the light.
    texture: u32,
    /// Texture origin (0–1).
    origin: [f32; 2],
    /// The loaded state: saved values over the prefab's
    /// (`submarine-format.md` §3.3.2).
    saved: LightState,
}

/// A searchlight's state this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LightNow {
    /// `IsOn`.
    on: bool,
    /// Colour (signals may change it).
    color: [u8; 4],
    /// Brightness 0–1 from the voltage (1 without power consumption).
    brightness: f32,
}

/// A turret item as loaded.
#[derive(Debug, Clone, PartialEq)]
struct TurretItem {
    id: EntityId,
    prefab: usize,
    recoil: Recoil,
    max_projectiles: i32,
    /// Barrel position where its submarine was loaded: its lights sit
    /// there (`light-component.md` §7.2).
    barrel: [f32; 2],
    /// The item's submarine (load index).
    sub: usize,
    scale: f32,
    /// Item rotation (rad, clockwise).
    rotation: f32,
    flipped: [bool; 2],
    lights: Vec<Searchlight>,
    /// Linked items in link order (ammunition sources, `turret-hud.md`
    /// §4.1).
    links: Vec<EntityId>,
    /// `HudTint`.
    tint: [u8; 4],
    /// `ShowChargeIndicator`, `ShowProjectileIndicator`.
    indicators: [bool; 2],
}

/// The flash state of one turret (`turret-hud.md` §8), rebuilt on the
/// client from the simulation's refused-launch events.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Flashes {
    /// Running flashes.
    pub flags: TurretFlags,
    /// Shared timer (s).
    pub timer: f32,
    /// Failed ammunition attempts since the last success or flash.
    pub counter: u32,
}

impl Flashes {
    /// A refused launch (§8.1); `by_operator`: the attempt's character is
    /// the controlled one. Returns true when a flash starts (its sound).
    pub fn refused(&mut self, kind: LaunchRefusal, by_operator: bool) -> bool {
        match kind {
            LaunchRefusal::LowPower => {
                if !self.flags.low_power && by_operator {
                    self.flags.low_power = true;
                    return true;
                }
            }
            LaunchRefusal::NoAmmo { loader_broken } => {
                // Matches original behaviour: more than 20 failures in a row.
                self.counter += 1;
                if !self.flags.no_ammo
                    && !self.flags.loader_broken
                    && by_operator
                    && self.counter > 20
                {
                    self.counter = 0;
                    if loader_broken {
                        self.flags.loader_broken = true;
                    } else {
                        self.flags.no_ammo = true;
                    }
                    return true;
                }
            }
        }
        false
    }

    /// A launch iteration passed the ammunition check.
    pub fn fired(&mut self) {
        self.counter = 0;
    }

    /// One turret update (§8.2): the shared 1 s timer ends every flash.
    pub fn tick(&mut self, dt: f32) {
        let f = self.flags;
        if f.low_power || f.no_ammo || f.loader_broken {
            self.timer += dt;
            if self.timer >= 1.0 {
                self.timer = 0.0;
                self.flags = TurretFlags::default();
            }
        }
    }
}

/// The operated turret's HUD data of this tick (`turret-hud.md` §4).
#[derive(Debug, Clone, PartialEq)]
pub struct TurretHudData {
    /// `HudTint`.
    pub tint: [u8; 4],
    /// `ShowChargeIndicator`.
    pub show_charge: bool,
    /// `ShowProjectileIndicator`.
    pub show_projectile: bool,
    /// Battery status.
    pub battery: TurretBattery,
    /// The ammunition list.
    pub entries: Vec<Option<EntityId>>,
    /// Flashes.
    pub flashes: Flashes,
    /// The bar's local scale.
    pub bar_scale: f32,
    /// Draw "no signal" (§1): T's user is not C or T is not actively used.
    pub no_signal: bool,
}

/// The ammunition list (§4.1): per container, its items in slot order
/// (stacks expanded), then max(capacity − items, 0) empty entries.
pub fn ammo_entries(containers: &[&[Vec<EntityId>]]) -> Vec<Option<EntityId>> {
    let mut out = Vec::new();
    for slots in containers {
        let items: Vec<EntityId> = slots.iter().flatten().copied().collect();
        let empty = slots.len().saturating_sub(items.len());
        out.extend(items.into_iter().map(Some));
        out.extend(std::iter::repeat_n(None, empty));
    }
    out
}

/// Turret state of the view.
#[derive(Debug, Default)]
pub struct TurretViews {
    items: Vec<TurretItem>,
    /// Recoil timers (s left) by turret.
    timers: HashMap<EntityId, f32>,
    /// Turn of the spinning barrels (degrees) by turret.
    spins: HashMap<EntityId, f32>,
    /// Simulation state after the last tick.
    views: HashMap<EntityId, TurretView>,
    poses: HashMap<EntityId, TurretPose>,
    /// Searchlight states by (turret, light index).
    lights_now: HashMap<(EntityId, usize), LightNow>,
    /// Flash states by turret.
    flashes: HashMap<EntityId, Flashes>,
    /// The bar's local scale by turret (kept after a flash, §6.4).
    bar_scales: HashMap<EntityId, f32>,
    /// The operated turret's HUD data and crosshair readiness.
    operated: Option<(EntityId, TurretHudData, bool)>,
}

fn instance_f32(el: Option<&Element>, name: &str, default: f32) -> f32 {
    el.and_then(|e| e.attr(name))
        .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

impl TurretViews {
    /// The turrets of the loaded world; `texture` registers a light
    /// texture with the scene, `default_light` is the scene's default light
    /// texture.
    pub fn new(
        world: &World,
        prefabs: &MapPrefabs,
        texture: &mut dyn FnMut(&SpriteDef) -> Option<u32>,
        default_light: Option<u32>,
    ) -> Self {
        let mut items = Vec::new();
        for (k, sub) in world.submarines.iter().enumerate() {
            for e in &sub.entities {
                let EntityKind::Item(item) = &e.kind else {
                    continue;
                };
                // An event may show its layer later; until then the
                // simulation has no view of it.
                if e.hidden_in_game {
                    continue;
                }
                let Some(prefab) = prefabs.items.get(item.prefab) else {
                    continue;
                };
                let Some(def) = &prefab.turret else { continue };
                // Saved component values win (the `.sub` keeps them).
                let el = item.components.get(def.component).and_then(Option::as_ref);
                let base = Recoil::of(def);
                let recoil = Recoil {
                    reload: instance_f32(el, "reload", base.reload),
                    distance: instance_f32(el, "recoildistance", base.distance),
                    time: instance_f32(el, "recoiltime", base.time),
                    delay: instance_f32(el, "retractiondelay", base.delay),
                    duration_multiplier: instance_f32(
                        el,
                        "retractiondurationmultiplier",
                        base.duration_multiplier,
                    ),
                };
                let turret_el = prefab.components.get(def.component).map(|c| &c.element);
                let lights = prefab
                    .lights
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.parent == Some(def.component))
                    .filter_map(|(k, l)| {
                        let (tex, origin) = match &l.texture {
                            Some(t) => (texture(t)?, t.origin),
                            None => (default_light?, WorldLight::CENTRED),
                        };
                        let saved = item.lights.iter().find(|s| s.light == k).cloned()?;
                        Some(Searchlight {
                            def: k,
                            component: l.component,
                            texture: tex,
                            origin,
                            saved,
                        })
                    })
                    .collect();
                let attr = |name: &str| {
                    el.and_then(|e| e.attr(name))
                        .or_else(|| turret_el.and_then(|e| e.attr(name)))
                };
                let flag = |name: &str| {
                    turret_el
                        .and_then(|e| e.attr(name))
                        .is_some_and(abyssal_xml::values::parse_serialized_bool)
                };
                items.push(TurretItem {
                    links: e.links.clone(),
                    tint: attr("hudtint").map_or([0; 4], abyssal_xml::color::parse_color_or_white),
                    indicators: [flag("showchargeindicator"), flag("showprojectileindicator")],
                    id: e.id,
                    prefab: item.prefab,
                    recoil,
                    max_projectiles: instance_f32(turret_el, "maxactiveprojectiles", -1.0) as i32,
                    barrel: super::items::turret::pivot(
                        e.rect,
                        sub.position,
                        e.scale,
                        item.rotation.to_radians(),
                        if item.flipped[0] {
                            abyssal_content::prefabs::weapons::mirrored_barrel(
                                def.barrel_pos,
                                item.rotation_limits.unwrap_or(def.rotation_limits),
                                e.rect.w as f32 / e.scale,
                            )
                        } else {
                            def.barrel_pos
                        },
                    ),
                    sub: k,
                    scale: e.scale,
                    rotation: item.rotation.to_radians(),
                    flipped: item.flipped,
                    lights,
                });
            }
        }
        Self {
            items,
            ..Self::default()
        }
    }

    /// One tick: recoil timers count down (also for broken turrets) and
    /// restart on each launch; flashes follow the refused launches
    /// (`turret-hud.md` §8); barrel states are read from the simulation.
    /// Returns true when a flash starts (`PickItemFail`, §11).
    pub fn tick(
        &mut self,
        sim: &mut Simulation,
        events: &[WeaponEvent],
        dt: f32,
        controlled: Option<EntityId>,
    ) -> bool {
        for t in self.timers.values_mut() {
            *t = (*t - dt).max(0.0);
        }
        for f in self.flashes.values_mut() {
            f.tick(dt);
        }
        let mut sound = false;
        for ev in events {
            match ev {
                WeaponEvent::Fired { item, .. } => {
                    if let Some(t) = self.items.iter().find(|t| t.id == *item) {
                        self.timers.insert(t.id, t.recoil.retraction_time());
                        self.flashes.entry(t.id).or_default().fired();
                    }
                }
                WeaponEvent::LaunchRefused { item, user, kind }
                    if self.items.iter().any(|t| t.id == *item) =>
                {
                    let by_operator = user.is_some() && *user == controlled;
                    sound |= self
                        .flashes
                        .entry(*item)
                        .or_default()
                        .refused(*kind, by_operator);
                }
                _ => {}
            }
        }
        self.views.clear();
        self.poses.clear();
        for t in &self.items {
            let Some(v) = sim.turret_view(t.id) else {
                continue;
            };
            let timer = self.timers.get(&t.id).copied().unwrap_or(0.0);
            let charge = sim.turret_charge_ratio(t.id);
            let spin = self.spins.entry(t.id).or_insert(0.0);
            *spin = spin_step(*spin, charge, dt);
            self.poses.insert(
                t.id,
                TurretPose {
                    rotation: v.rotation,
                    recoil: t.recoil.offset(timer),
                    charge,
                    spin: *spin,
                    limits: v.limits,
                },
            );
            self.views.insert(t.id, v);
        }
        // Searchlights: on/off and colour from the simulated light, the
        // brightness from its voltage (`power.md` §5.2: towards
        // min(voltage, 1); lights without consumption need no power).
        self.lights_now.clear();
        for t in &self.items {
            for s in &t.lights {
                let (on, color) = sim
                    .light(t.id, s.def)
                    .unwrap_or((s.saved.is_on, s.saved.color));
                let brightness = match sim.power().device_of(t.id, s.component) {
                    Some(d) if d.power_consumption > 0.0 => sim.power().voltage(d).clamp(0.0, 1.0),
                    _ => 1.0,
                };
                self.lights_now.insert(
                    (t.id, s.def),
                    LightNow {
                        on,
                        color,
                        brightness,
                    },
                );
            }
        }
        self.operated = self.operated_hud(sim, controlled);
        sound
    }

    /// The HUD data of the turret whose periscope `controlled` uses and its
    /// crosshair readiness (`turret-hud.md` §1, §4, §9): the HUD belongs to
    /// the controller's focus target T (or a turret C selected directly)
    /// and is gone while C uses the periscope's connection panel; "no
    /// signal" when T's user is not C or T is not actively used.
    fn operated_hud(
        &mut self,
        sim: &mut Simulation,
        controlled: Option<EntityId>,
    ) -> Option<(EntityId, TurretHudData, bool)> {
        let c = controlled?;
        let conditions = sim.hud_conditions(c);
        // The panel's HUD priority makes it the only active HUD (§1 item 2).
        if conditions.hide_hud && !conditions.locked {
            return None;
        }
        let target = conditions.focus_target.or(conditions.selected)?;
        let t = self.items.iter().find(|t| t.id == target)?;
        let v = self.views.get(&t.id)?;
        let no_signal = no_signal(v.user, v.actively_used, c);
        let p = sim.turret_hud_power(t.id)?;
        let battery = TurretBattery {
            charge: p.charge,
            capacity: p.capacity,
            consumption: p.consumption,
            own_consumption: p.own_consumption,
            has_power: p.has_power,
        };
        // §4.1: the turret's own first container, then each linked item's.
        let entries = match sim.inventories() {
            Some(store) => {
                let first = |id: EntityId| {
                    store
                        .owned_by(id)
                        .first()
                        .and_then(|&inv| store.get(inv))
                        .map(|i| i.slots.as_slice())
                };
                let containers: Vec<&[Vec<EntityId>]> = std::iter::once(t.id)
                    .chain(t.links.iter().copied())
                    .filter_map(first)
                    .collect();
                ammo_entries(&containers)
            }
            None => Vec::new(),
        };
        let flashes = self.flashes.get(&t.id).copied().unwrap_or_default();
        let scale = self.bar_scales.entry(t.id).or_insert(1.0);
        if flashes.flags.low_power {
            *scale = abyssal_ui::hud::inventory::turret::flash_scale(flashes.timer);
        }
        let ready = ready(
            v,
            &battery,
            t.max_projectiles,
            entries.iter().any(Option::is_some),
        );
        Some((
            t.id,
            TurretHudData {
                tint: t.tint,
                show_charge: t.indicators[0],
                show_projectile: t.indicators[1],
                battery,
                entries,
                flashes,
                bar_scale: *scale,
                no_signal,
            },
            ready,
        ))
    }

    /// The operated turret's HUD data (after the last tick).
    pub fn hud(&self) -> Option<&TurretHudData> {
        self.operated.as_ref().map(|(_, d, _)| d)
    }

    /// Barrel poses for the item drawing.
    pub fn poses(&self) -> &HashMap<EntityId, TurretPose> {
        &self.poses
    }

    /// The searchlights of every turret this frame (`turrets.md` §13: the
    /// light turns with the barrel; drawn without shadows at its texture
    /// origin). `sub_offsets[k]` is how far sub `k` is drawn from where it
    /// was loaded this frame (`WorldFrame::sub_offsets`).
    ///
    /// `time` is the light animation timer (s).
    pub fn lights(
        &self,
        prefabs: &MapPrefabs,
        sub_offsets: &[[f32; 2]],
        time: f32,
    ) -> Vec<WorldLight> {
        let mut out = Vec::new();
        for t in &self.items {
            let (Some(v), Some(def)) = (
                self.views.get(&t.id),
                prefabs.items.get(t.prefab).map(|p| &p.lights),
            ) else {
                continue;
            };
            for s in &t.lights {
                let Some(l) = def.get(s.def) else {
                    continue;
                };
                let now = self
                    .lights_now
                    .get(&(t.id, s.def))
                    .copied()
                    .unwrap_or(LightNow {
                        on: s.saved.is_on,
                        color: s.saved.color,
                        brightness: 1.0,
                    });
                let o = sub_offsets.get(t.sub).copied().unwrap_or([0.0; 2]);
                out.extend(searchlight(t, l, s, now, v.rotation, time).map(|mut w| {
                    w.position = [w.position[0] + o[0], w.position[1] + o[1]];
                    w
                }));
            }
        }
        out
    }

    /// The barrel of the turret whose HUD is shown, for its crosshair (`turret-hud.md` §9). Who the
    /// turret's user is says nothing: circuits send it signals in the name of those who used it.
    pub fn aim(&self) -> Option<TurretAim> {
        let (id, _, ready) = self.operated.as_ref()?;
        let t = self.items.iter().find(|t| t.id == *id)?;
        let v = self.views.get(id)?;
        Some(TurretAim {
            prefab: t.prefab,
            pivot: v.pivot,
            rotation: v.rotation,
            dimmed: !ready,
        })
    }
}

/// "No signal" (`turret-hud.md` §1): the turret's user is not `c` or the
/// turret is not actively used.
pub fn no_signal(user: Option<EntityId>, actively_used: bool, c: EntityId) -> bool {
    !(user == Some(c) && actively_used)
}

/// Crosshair readiness (`turret-hud.md` §9): reloaded, the batteries
/// charged (charge × 3600 > E), the projectile limit not reached and some
/// ammunition item listed; the wind-up charge is not part of it.
fn ready(v: &TurretView, battery: &TurretBattery, max_projectiles: i32, has_ammo: bool) -> bool {
    v.reload <= 0.0
        && battery.charged()
        && !(max_projectiles >= 0 && v.active_projectiles >= max_projectiles as usize)
        && has_ammo
}

/// One searchlight: at the barrel position plus its offset (flipped and
/// turned with the item), its texture turned by −barrel rotation so it
/// points along the barrel.
fn searchlight(
    t: &TurretItem,
    l: &abyssal_content::prefabs::LightDef,
    s: &Searchlight,
    now: LightNow,
    barrel: f32,
    time: f32,
) -> Option<WorldLight> {
    if !now.on || now.brightness <= 0.0 || s.saved.range < 1.0 || now.color[3] == 0 {
        return None;
    }
    let mut off = [l.offset[0] * t.scale, l.offset[1] * t.scale];
    if t.flipped[0] {
        off[0] = -off[0];
    }
    if t.flipped[1] {
        off[1] = -off[1];
    }
    let off = rotate_ccw(off, -t.rotation);
    // Colour bytes × brightness, then the animation: once for a volume, on
    // every channel for a plain light (`light-component.md` §8).
    let a = light_brightness(&light_anim(l), time);
    let shadows = s.saved.cast_shadows && !s.saved.draw_behind_subs;
    let mut color = now
        .color
        .map(|c| (f32::from(c) * now.brightness).clamp(0.0, 255.0).trunc() / 255.0);
    let animated = if shadows { 3 } else { 4 };
    for c in &mut color[..animated] {
        *c *= a;
    }
    Some(WorldLight {
        position: [t.barrel[0] + off[0], t.barrel[1] + off[1]],
        range: s.saved.range,
        color,
        texture: s.texture,
        cast_shadows: shadows,
        behind_subs: s.saved.draw_behind_subs,
        anim: LightAnim::default(),
        origin: s.origin,
        rotation: -barrel,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_signal_unless_operated_by_c() {
        let (c, other) = (EntityId(7), EntityId(8));
        assert!(!no_signal(Some(c), true, c), "C actively uses it");
        assert!(no_signal(Some(c), false, c), "active use expired");
        assert!(no_signal(Some(other), true, c), "another user");
        assert!(no_signal(None, false, c), "no user (no power, no signal)");
    }

    fn view() -> TurretView {
        TurretView {
            rotation: 0.0,
            limits: [0.0, 1.0],
            charge: 0.0,
            reload: 0.0,
            user: None,
            actively_used: false,
            pivot: [0.0; 2],
            active_projectiles: 0,
        }
    }

    /// Reported from play: the crosshair stayed after leaving a periscope. Circuits went on sending the
    /// turret signals in the player's name.
    #[test]
    fn the_crosshair_belongs_to_the_periscope_not_to_the_turrets_user() {
        let (me, turret) = (EntityId(7), EntityId(8));
        let mut views = TurretViews::default();
        views.items.push(TurretItem {
            id: turret,
            prefab: 3,
            recoil: Recoil {
                reload: 1.0,
                distance: 0.0,
                time: 0.0,
                delay: 0.0,
                duration_multiplier: 1.0,
            },
            max_projectiles: -1,
            barrel: [0.0; 2],
            sub: 0,
            scale: 0.5,
            rotation: 0.0,
            flipped: [false; 2],
            lights: Vec::new(),
            links: Vec::new(),
            tint: [0; 4],
            indicators: [true; 2],
        });
        let used = TurretView {
            user: Some(me),
            actively_used: true,
            ..view()
        };
        views.views.insert(turret, used);
        assert_eq!(views.aim(), None, "nobody looks through the periscope");
        let hud = TurretHudData {
            tint: [0; 4],
            show_charge: true,
            show_projectile: true,
            battery: TurretBattery {
                charge: 0.0,
                capacity: 0.0,
                consumption: 0.0,
                own_consumption: 0.0,
                has_power: true,
            },
            entries: Vec::new(),
            flashes: Flashes::default(),
            bar_scale: 1.0,
            no_signal: false,
        };
        views.operated = Some((turret, hud, false));
        let aim = views.aim().expect("a crosshair");
        assert_eq!((aim.prefab, aim.dimmed), (3, true));
    }

    #[test]
    fn crosshair_readiness_needs_reload_charge_limit_and_ammo() {
        let charged = TurretBattery {
            charge: 40.0,
            capacity: 40.0,
            consumption: 1000.0,
            own_consumption: 1000.0,
            has_power: true,
        };
        assert!(ready(&view(), &charged, -1, true));
        // The wind-up charge is not part of it (turret-hud.md §9).
        assert!(ready(
            &TurretView {
                charge: 0.0,
                ..view()
            },
            &charged,
            -1,
            true
        ));
        let reloading = TurretView {
            reload: 0.1,
            ..view()
        };
        assert!(!ready(&reloading, &charged, -1, true));
        let at_limit = TurretView {
            active_projectiles: 1,
            ..view()
        };
        assert!(!ready(&at_limit, &charged, 1, true));
        assert!(!ready(&view(), &charged, -1, false), "no ammunition listed");
        // Battery-less: dimmed even without consumption (0 × 3600 > 0 fails).
        let none = TurretBattery {
            charge: 0.0,
            capacity: 0.0,
            consumption: 0.0,
            ..charged
        };
        assert!(!ready(&view(), &none, -1, true));
    }

    #[test]
    fn flashes_follow_refusals() {
        let no_ammo = LaunchRefusal::NoAmmo {
            loader_broken: false,
        };
        let mut f = Flashes::default();
        // 20 refusals: no flash; the 21st starts one (and its sound).
        for _ in 0..20 {
            assert!(!f.refused(no_ammo, true));
        }
        assert!(f.refused(no_ammo, true));
        assert!(f.flags.no_ammo && f.counter == 0);
        // While it runs the counter keeps growing; the shared timer ends it.
        for _ in 0..30 {
            assert!(!f.refused(no_ammo, true));
            f.tick(1.0 / 60.0);
        }
        for _ in 0..31 {
            f.tick(1.0 / 60.0);
        }
        assert_eq!(f.flags, TurretFlags::default());
        // The next failure starts a new flash at once (counter > 20).
        assert!(f.refused(no_ammo, true));
        // Another character's refusals count but start nothing; a launch
        // resets the counter.
        let mut g = Flashes::default();
        for _ in 0..25 {
            assert!(!g.refused(no_ammo, false));
        }
        g.fired();
        assert_eq!(g.counter, 0);
        for _ in 0..20 {
            g.refused(no_ammo, true);
        }
        assert!(g.refused(
            LaunchRefusal::NoAmmo {
                loader_broken: true
            },
            true
        ));
        assert!(g.flags.loader_broken && !g.flags.no_ammo);
        // Low power: only the operator's attempt, independent of the counter.
        let mut h = Flashes::default();
        assert!(!h.refused(LaunchRefusal::LowPower, false));
        assert!(h.refused(LaunchRefusal::LowPower, true));
        assert!(!h.refused(LaunchRefusal::LowPower, true));
    }

    #[test]
    fn ammo_list_puts_empty_entries_after_the_items() {
        let a = EntityId(1);
        let b = EntityId(2);
        let c = EntityId(3);
        // A 6-slot loader with shells in slots 2 and 5, a 1-slot loader
        // with a stack of two.
        let loader: Vec<Vec<EntityId>> = vec![vec![], vec![a], vec![], vec![], vec![b], vec![]];
        let small: Vec<Vec<EntityId>> = vec![vec![c, EntityId(4)]];
        let list = ammo_entries(&[&loader, &small]);
        assert_eq!(
            list,
            [
                Some(a),
                Some(b),
                None,
                None,
                None,
                None,
                Some(c),
                Some(EntityId(4))
            ]
        );
    }

    #[test]
    fn searchlight_points_along_the_barrel() {
        let t = TurretItem {
            id: EntityId(1),
            prefab: 0,
            recoil: Recoil {
                reload: 1.0,
                distance: 0.0,
                time: 0.1,
                delay: 0.0,
                duration_multiplier: 1.0,
            },
            max_projectiles: -1,
            barrel: [100.0, 50.0],
            sub: 0,
            scale: 0.5,
            rotation: 0.0,
            flipped: [false; 2],
            lights: Vec::new(),
            links: Vec::new(),
            tint: [0; 4],
            indicators: [true; 2],
        };
        let mut l = abyssal_content::prefabs::LightDef {
            component: 0,
            parent: Some(1),
            range: 2500.0,
            color: [255, 204, 204, 255],
            cast_shadows: true,
            draw_behind_subs: true,
            is_on: true,
            flicker: 0.0,
            flicker_speed: 1.0,
            pulse_frequency: 0.0,
            pulse_amount: 0.0,
            blink_frequency: 0.0,
            offset: [0.0; 2],
            sprite_scale: 1.0,
            alpha_blend: true,
            power_consumption: 0.0,
            has_conditionals: false,
            sprite: None,
            sprite_alpha: None,
            texture: None,
            source_rotation: 0.0,
        };
        // The saved light (Humpback's coilgun: range 2048), not the
        // prefab's 2500.
        let s = Searchlight {
            def: 0,
            component: 0,
            texture: 3,
            origin: [0.0, 0.5],
            saved: LightState {
                light: 0,
                range: 2048.0,
                color: [255, 204, 204, 255],
                is_on: true,
                cast_shadows: true,
                draw_behind_subs: true,
            },
        };
        let on = LightNow {
            on: true,
            color: [255, 204, 204, 255],
            brightness: 1.0,
        };
        // Barrel up (270° clockwise): the light texture turns by −270°,
        // i.e. its +U axis points up.
        let w = searchlight(&t, &l, &s, on, 1.5 * std::f32::consts::PI, 0.0).expect("lit");
        assert_eq!(w.range, 2048.0);
        let dir = [w.rotation.cos(), w.rotation.sin()];
        assert!(
            dir[0].abs() < 1e-5 && (dir[1] - 1.0).abs() < 1e-5,
            "{dir:?}"
        );
        assert!(w.behind_subs && !w.cast_shadows);
        assert_eq!(w.position, [100.0, 50.0]);
        // An offset follows the flips and the item scale.
        l.offset = [10.0, 0.0];
        let flipped = TurretItem {
            flipped: [true, false],
            ..t.clone()
        };
        let w = searchlight(&flipped, &l, &s, on, 0.0, 0.0).expect("lit");
        assert_eq!(w.position, [95.0, 50.0]);
        // Switched off (saved or by a signal): no beam; half voltage: half
        // the intensity.
        let off = LightNow { on: false, ..on };
        assert!(searchlight(&t, &l, &s, off, 0.0, 0.0).is_none());
        let dim = LightNow {
            brightness: 0.5,
            ..on
        };
        let w = searchlight(&t, &l, &s, dim, 0.0, 0.0).expect("lit");
        // Colour bytes × 0.5, truncated, on every channel.
        assert_eq!(w.color[3], 127.0 / 255.0);
        assert_eq!(w.color[1], 102.0 / 255.0);
    }
}
