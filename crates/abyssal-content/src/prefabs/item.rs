// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item prefab visuals, the components that draw at rest and the physics
//! body data.
//! Rules: `docs/specs/map-entity-prefabs.md` §4, `docs/specs/physics.md` §3.2.

use std::sync::Arc;

use abyssal_xml::Element;

use super::attrs::{bool_or, color_or, f32_or, i32_or, str_or, vec2_or};
use super::decorative::{Condition, DecorativeSprite, parse_conditions, parse_decorative};
use super::gardening::{GrowableDef, PlanterDef};
use super::sprite::{SpriteDef, TextureContext, parse_sprite};

/// A broken sprite (§4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct BrokenSprite {
    /// The sprite.
    pub sprite: SpriteDef,
    /// Shown at or below this condition percentage (0–100).
    pub max_condition: f32,
    /// Fades in instead of replacing the sprite.
    pub fade_in: bool,
    /// Draw offset.
    pub offset: [f32; 2],
}

/// A sprite used while contained or attached (§4.2, §4.5).
#[derive(Debug, Clone, PartialEq)]
pub struct ContainedSprite {
    /// The sprite.
    pub sprite: SpriteDef,
    /// Used when the item is attached to a wall.
    pub use_when_attached: bool,
    /// Container identifiers it applies to.
    pub allowed_containers: Vec<String>,
    /// Container tags it applies to.
    pub allowed_tags: Vec<String>,
    /// `decorativespritebehavior`.
    pub decorative_behavior: String,
}

/// A light component (§4.8, `world-rendering.md` §4.1).
#[derive(Debug, Clone, PartialEq)]
pub struct LightDef {
    /// Index among the item's components.
    pub component: usize,
    /// The component this light is nested in (its index), e.g. a turret's
    /// searchlight (`submarine-format.md` §3.3.2).
    pub parent: Option<usize>,
    /// Range in world units.
    pub range: f32,
    /// Colour; alpha scales intensity.
    pub color: [u8; 4],
    /// Casts shadows.
    pub cast_shadows: bool,
    /// Background light.
    pub draw_behind_subs: bool,
    /// On by default.
    pub is_on: bool,
    /// Flicker amount.
    pub flicker: f32,
    /// Flicker speed.
    pub flicker_speed: f32,
    /// Pulse frequency (Hz).
    pub pulse_frequency: f32,
    /// Pulse amount.
    pub pulse_amount: f32,
    /// Blink frequency (Hz).
    pub blink_frequency: f32,
    /// Offset in pixels × scale.
    pub offset: [f32; 2],
    /// Light sprite scale.
    pub sprite_scale: f32,
    /// Light sprite drawn in the sprite pass with alpha blending.
    pub alpha_blend: bool,
    /// Power consumption (a powered light stays dark at rest).
    pub power_consumption: f32,
    /// Has conditionals (stays dark at rest).
    pub has_conditionals: bool,
    /// Light sprite.
    pub sprite: Option<SpriteDef>,
    /// Light sprite alpha override.
    pub sprite_alpha: Option<f32>,
    /// Light texture override (default `Content/Lights/pointlight_bright.png`).
    pub texture: Option<SpriteDef>,
    /// The light source's fixed extra rotation (`rotation`, degrees in the
    /// file, radians here; `light-component.md` §2.2, §7.3).
    pub source_rotation: f32,
}

/// A door (§4.8).
#[derive(Debug, Clone, PartialEq)]
pub struct DoorDef {
    /// Index among the item's components.
    pub component: usize,
    /// Door leaf.
    pub sprite: Option<SpriteDef>,
    /// Welded overlay.
    pub welded: Option<SpriteDef>,
    /// What a damaged door shows (`<BrokenSprite>`).
    pub wreck: Option<DoorWreck>,
    /// Opens horizontally.
    pub horizontal: bool,
    /// Window rectangle (x, y, w, h relative to the item), if any.
    pub window: Option<[f32; 4]>,
    /// `impassable`: the body stays solid when open (ducts, doors.md §2.1).
    pub impassable: bool,
    /// `shadowscale`: size of the shadow-casting area relative to the leaf
    /// (`world-rendering.md` §4.7).
    pub shadow_scale: [f32; 2],
}

/// The broken sprite of a door (`doors.md` §11).
#[derive(Debug, Clone, PartialEq)]
pub struct DoorWreck {
    /// The sprite.
    pub sprite: SpriteDef,
    /// `scale`: it grows across the door with the damage.
    pub grows: bool,
    /// `fade`: it fades in with the damage.
    pub fades: bool,
}

/// One `<Containable>` rule of a container.
#[derive(Debug, Clone, PartialEq)]
pub struct Containable {
    /// Identifiers or tags it matches.
    pub items: Vec<String>,
    /// Hide matching items.
    pub hide: bool,
    /// Position override.
    pub item_pos: Option<[f32; 2]>,
}

/// An item container (§4.8).
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerDef {
    /// Index among the item's components.
    pub component: usize,
    /// Contained items are not drawn.
    pub hide_items: bool,
    /// Position of the first item from the sprite's top-left (Y up).
    pub item_pos: [f32; 2],
    /// Spacing between items.
    pub item_interval: [f32; 2],
    /// Items per row.
    pub items_per_row: i32,
    /// Slot = inventory index.
    pub use_inventory_placement: bool,
    /// Depth for contained sprites (−1 = their own).
    pub contained_sprite_depth: f32,
    /// Per-slot depths.
    pub contained_sprite_depths: Vec<f32>,
    /// Rotation of contained items with bodies (degrees).
    pub item_rotation: f32,
    /// Number of slots.
    pub capacity: i32,
    /// Per-item rules.
    pub containables: Vec<Containable>,
}

/// A turret (§4.8; drawing: `turrets.md` §13).
#[derive(Debug, Clone, PartialEq)]
pub struct TurretDef {
    /// Index among the item's components.
    pub component: usize,
    /// Barrel sprite.
    pub barrel: Option<SpriteDef>,
    /// Rail sprite.
    pub rail: Option<SpriteDef>,
    /// `BarrelSpriteBroken`.
    pub barrel_broken: Option<SpriteDef>,
    /// `RailSpriteBroken`.
    pub rail_broken: Option<SpriteDef>,
    /// Charge movement of the barrel sprite (`turrets.md` §2.1).
    pub barrel_charge: Option<ChargeMotion>,
    /// Charge movement of the rail sprite.
    pub rail_charge: Option<ChargeMotion>,
    /// `ChargeSprite` children with their movement.
    pub charge_sprites: Vec<(SpriteDef, ChargeMotion)>,
    /// `SpinningBarrelSprite` children, each repeated `spriteamount` times.
    pub spinning_barrels: Vec<SpriteDef>,
    /// `SpinningBarrelDistance` (px).
    pub spinning_barrel_distance: f32,
    /// `Crosshair`.
    pub crosshair: Option<SpriteDef>,
    /// `CrosshairPointer`.
    pub crosshair_pointer: Option<SpriteDef>,
    /// Barrel position from the item's top-left, × scale.
    pub barrel_pos: [f32; 2],
    /// Rotation limits in degrees.
    pub rotation_limits: [f32; 2],
    /// `HideBarrelWhenBroken`.
    pub hide_barrel_when_broken: bool,
    /// `FixedFiringPos` is present (shots fly along the base rotation).
    pub fixed_firing: bool,
    /// `Reload` (s).
    pub reload: f32,
    /// `RecoilDistance` (px).
    pub recoil_distance: f32,
    /// `RecoilTime` (s).
    pub recoil_time: f32,
    /// `RetractionDelay` (s).
    pub retraction_delay: f32,
    /// `RetractionDurationMultiplier`.
    pub retraction_duration_multiplier: f32,
    /// `MaxChargeTime` (s).
    pub max_charge_time: f32,
}

/// How a turret charge sprite moves with the charge (`ChargeOffset` or
/// the legacy `chargetarget`, px; `ChargeRotation`, degrees).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ChargeMotion {
    /// Offset at full charge (px, sprite axes).
    pub offset: [f32; 2],
    /// Extra rotation at full charge (degrees).
    pub rotation: f32,
}

impl ChargeMotion {
    /// The charge movement of a sprite element, if it has one.
    pub fn of(el: &Element) -> Option<Self> {
        let offset = ["chargeoffset", "chargetarget"]
            .into_iter()
            .find(|n| el.attr(n).is_some())
            .map(|n| vec2_or(el, n, [0.0; 2]));
        let rotation = el
            .attr("chargerotation")
            .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok());
        (offset.is_some() || rotation.is_some()).then(|| Self {
            offset: offset.unwrap_or([0.0; 2]),
            rotation: rotation.unwrap_or(0.0),
        })
    }
}

/// A wire (§4.8).
#[derive(Debug, Clone, PartialEq)]
pub struct WireDef {
    /// Custom wire sprite.
    pub sprite: Option<SpriteDef>,
    /// Width factor.
    pub width: f32,
    /// Use the item's sprite depth instead of the wire sprite depth.
    pub use_sprite_depth: bool,
}

/// Body type of an item `<Body>` (`physics.md` §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ItemBodyType {
    /// Never moves.
    Static,
    /// Moved by velocity only.
    Kinematic,
    /// Moved by forces and contacts (the default).
    #[default]
    Dynamic,
}

impl ItemBodyType {
    /// Parses the enum name case-insensitively; anything else is `Dynamic`
    /// (`physics.md` §3.2).
    pub fn parse(value: &str) -> Self {
        let v = value.trim();
        if v.eq_ignore_ascii_case("static") {
            Self::Static
        } else if v.eq_ignore_ascii_case("kinematic") {
            Self::Kinematic
        } else {
            Self::Dynamic
        }
    }
}

/// The `<Body>` element of an item (`physics.md` §3.2). Sizes are display
/// units before the instance scale; values are kept as written (defaults
/// applied, no clamping), the simulation applies the rules.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyDef {
    /// `width` (0 = absent).
    pub width: f32,
    /// `height` (0 = absent).
    pub height: f32,
    /// `radius` (0 = absent).
    pub radius: f32,
    /// `density` (default the neutral density 10).
    pub density: f32,
    /// `mindensity`, if given.
    pub min_density: Option<f32>,
    /// `maxdensity`, if given.
    pub max_density: Option<f32>,
    /// `bodytype`.
    pub body_type: ItemBodyType,
    /// `friction` (default 0.5).
    pub friction: f32,
    /// `restitution` (default 0.05).
    pub restitution: f32,
    /// `gravityscale` (default 1).
    pub gravity_scale: f32,
    /// `angulardamping` (default 0.2).
    pub angular_damping: f32,
    /// `lineardamping` (default 0.1).
    pub linear_damping: f32,
    /// `ignorecollision`: no categories, no mask.
    pub ignore_collision: bool,
    /// `collisioncategory` as written.
    pub collision_category: Option<String>,
    /// `collideswith` as a list of names.
    pub collides_with: Option<Vec<String>>,
    /// `waterdragcoefficient` (default 5; `physics.md` §6.6).
    pub water_drag: f32,
}

/// Parses an item `<Body>` element.
pub fn parse_body(el: &Element) -> BodyDef {
    let opt = |name: &str| {
        el.attr(name)
            .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
    };
    BodyDef {
        width: f32_or(el, "width", 0.0),
        height: f32_or(el, "height", 0.0),
        radius: f32_or(el, "radius", 0.0),
        density: f32_or(el, "density", 10.0),
        min_density: opt("mindensity"),
        max_density: opt("maxdensity"),
        body_type: el
            .attr("bodytype")
            .map_or(ItemBodyType::Dynamic, ItemBodyType::parse),
        friction: f32_or(el, "friction", 0.5),
        restitution: f32_or(el, "restitution", 0.05),
        gravity_scale: f32_or(el, "gravityscale", 1.0),
        angular_damping: f32_or(el, "angulardamping", 0.2),
        linear_damping: f32_or(el, "lineardamping", 0.1),
        water_drag: f32_or(el, "waterdragcoefficient", 5.0),
        ignore_collision: bool_or(el, "ignorecollision", false),
        collision_category: el.attr("collisioncategory").map(|v| v.trim().to_owned()),
        collides_with: el.attr("collideswith").map(|v| {
            abyssal_xml::values::string_list(v)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        }),
    }
}

/// The `<StaticBody>` element of an item: fixtures added to the submarine
/// body (`physics.md` §3.2, §3.3). Display units before the instance scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaticBodyDef {
    /// `width` (0 = absent).
    pub width: f32,
    /// `height` (0 = absent).
    pub height: f32,
    /// `radius` (0 = absent).
    pub radius: f32,
}

/// A component element of the prefab (matched to `.sub` component
/// elements by exact name and order, `submarine-format.md` §3.3.2).
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentDef {
    /// Element name as spelled in the prefab.
    pub name: String,
    /// The element.
    pub element: Element,
}

/// An item prefab.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemPrefab {
    /// The name of the package it is from.
    pub package: String,
    /// The file it is written in, as a content path.
    pub file: String,
    /// Identifier (original spelling).
    pub identifier: String,
    /// The `name` attribute.
    pub name: String,
    /// Lowercased aliases including the lowercased name.
    pub aliases: Vec<String>,
    /// Tags.
    pub tags: Vec<String>,
    /// Main sprite.
    pub sprite: Option<SpriteDef>,
    /// Broken sprites, in the original's list order.
    pub broken: Vec<BrokenSprite>,
    /// Decorative sprites.
    pub decoratives: Vec<DecorativeSprite>,
    /// Contained/attached sprites.
    pub contained_sprites: Vec<ContainedSprite>,
    /// Default scale.
    pub scale: f32,
    /// Default sprite colour.
    pub sprite_color: [u8; 4],
    /// Default size.
    pub size: [f32; 2],
    /// Maximum condition (`health`, default 100).
    pub max_condition: f32,
    /// How much bots prefer it when they look for an item (`botpriority`).
    pub bot_priority: f32,
    /// May the item be flipped at all.
    pub can_flip: [bool; 2],
    /// Rotation allowed.
    pub allow_rotating: bool,
    /// May be resized per axis (tiled drawing).
    pub resize: [bool; 2],
    /// The sprite colour comes from the first contained item.
    pub use_contained_sprite_color: bool,
    /// Has a `<Body>` (a dynamic physics body).
    pub has_body: bool,
    /// The `<Body>` element (the first one).
    pub body: Option<BodyDef>,
    /// The `<StaticBody>` element (the first one).
    pub static_body: Option<StaticBodyDef>,
    /// `damagedbyprojectiles`.
    pub damaged_by_projectiles: bool,
    /// `damagedbymeleeweapons`.
    pub damaged_by_melee_weapons: bool,
    /// `damagedbyrepairtools`.
    pub damaged_by_repair_tools: bool,
    /// Has a `<Holdable>` that can attach to walls.
    pub attachable: bool,
    /// `attachedbydefault` of the holdable.
    pub attached_by_default: bool,
    /// `spritedepthwhendropped` of the holdable: the draw depth of an
    /// attachable item that is not attached (`holdable.md` §8.5).
    pub dropped_depth: f32,
    /// Every component element in order, last those that other packages add
    /// ([`super::extensions`]).
    pub components: Vec<ComponentDef>,
    /// Lights.
    pub lights: Vec<LightDef>,
    /// Door.
    pub door: Option<DoorDef>,
    /// Container (the first one).
    pub container: Option<ContainerDef>,
    /// Ladder background sprite.
    pub ladder: Option<SpriteDef>,
    /// Turret.
    pub turret: Option<TurretDef>,
    /// Wire.
    pub wire: Option<WireDef>,
    /// `<Upgrade gameversion=…>` children, for legacy subs.
    pub upgrades: Vec<Element>,
    /// Item-level conditions are not needed; kept for completeness.
    pub conditions: Vec<Condition>,
    /// Inventory data: stack sizes, pickable slots, item containers
    /// (`inventory.md`, `item-containers.md`).
    pub inventory: super::inventory::InventoryDef,
    /// Interaction data (`interaction.md` §1.2, §1.3).
    pub interaction: super::interaction::InteractionDef,
    /// Component sounds and the impact sound tag (`world-audio.md` §6).
    pub sounds: crate::round_sound::ItemSoundDefs,
    /// `fireproof`: fires do not reach it (`fire.md` §9.2).
    pub fireproof: bool,
    /// `sonarsize` (sonar point blips, `machine-interfaces.md` §7.6; 0 = not
    /// sonar-visible).
    pub sonar_size: f32,
    /// Root element attributes as written (initial values of item
    /// properties status effects read, `status-effects.md` §6.2).
    pub attributes: Vec<(String, String)>,
    /// What the submarine editor wants to know.
    pub editing: super::editing::EditingDef,
    /// What the inventory interface reads (`inventory-hud.md`).
    pub inventory_ui: super::inventory_ui::ItemInventoryUi,
    /// `<Fabricate>` recipes (`fabricators.md` §1).
    pub recipes: Vec<super::recipes::Recipe>,
    /// `<Deconstruct>` (`fabricators.md` §2).
    pub deconstruct: Option<super::recipes::Deconstruct>,
    /// Category flags (`fabricators.md` §8.2).
    pub categories: u32,
    /// Default price (`<Price baseprice>`).
    pub default_price: Option<i32>,
    /// Store price data (`store.md` §2.1).
    pub prices: super::price::ItemPrices,
    /// Has a `<Quality>` component.
    pub has_quality: bool,
    /// The `<Quality>` component's `Condition` stat value per quality level
    /// (`repair.md` §1.1 `q(Condition)`; 0 without one).
    pub quality_condition: f32,
    /// `<UpgradePreviewSprite>` (status monitor electrical view).
    pub upgrade_preview: Option<SpriteDef>,
    /// `scale` of the upgrade preview sprite in the upgrade window (1).
    pub upgrade_preview_scale: f32,
    /// `<SwappableItem>`: an outpost exchanges it for another item.
    pub swappable: Option<super::swap::SwappableItem>,
    /// `<InfectedSprite>`: drawn while a broken-through ballast flora
    /// claims the item (`ballast-flora.md` §9.2, `item-sprites.md` §1).
    pub infected_sprite: Option<SpriteDef>,
    /// `<DamagedInfectedSprite>` (same rule, tinted by the claiming
    /// branch's health colour).
    pub damaged_infected_sprite: Option<SpriteDef>,
    /// `<UpgradeOverride identifier>` decorative sprites per upgrade
    /// module (`upgrades.md` §10): replace the module's own sprites.
    pub upgrade_overrides: Vec<(String, Vec<DecorativeSprite>)>,
    /// Errors of the recipe data (the original refuses the package).
    pub recipe_errors: Vec<String>,
    /// Warnings of the recipe data.
    pub recipe_warnings: Vec<String>,
    /// `<Wearable>` components with their sprites (`character-rendering.md`
    /// §5.6), in component order.
    pub wearables: Vec<super::wearable::WearableDef>,
    /// `<Growable>`: it is a seed (`growables.md` §2.1).
    pub growable: Option<Arc<GrowableDef>>,
    /// `<Planter>` (`growables.md` §2.3).
    pub planter: Option<Arc<PlanterDef>>,
    /// `<GeneticMaterial>` (`genetics.md` §2).
    pub gene: Option<Arc<super::genetics::GeneDef>>,
    /// The prefab comes from an `<Override>` (an item's saved `isoverride`
    /// differing from this means "use prefab values",
    /// `submarine-format.md` §3.3 step 9).
    pub from_override: bool,
    /// Numeric id (`xml-reading.md` §4.8), assigned by the registry.
    pub uint_id: u32,
    /// What the automatic item placer reads (`initial-supplies.md` §6).
    pub supplies: super::preferred::SupplyData,
    /// `<aitarget>` (`ai-core.md` §4.2).
    pub ai_target: Option<super::ai_target::AiTargetDef>,
    /// `CatalogItem` elements: the item brings its own entries for catalogs
    /// (`home-harbor/11-catalogs.md` §1).
    pub catalog_entries: Vec<Element>,
}

impl ItemPrefab {
    /// The wearables that are on while the item is in slots of the types
    /// `held` (`prosthetics.md` §5.3 step 1): those in a slot of every type
    /// they name. A prosthesis has one wearable for each side.
    pub fn worn_parts(
        &self,
        held: u32,
    ) -> impl Iterator<Item = &crate::prefabs::wearable::WearableDef> {
        use crate::prefabs::inventory::slot;
        self.wearables.iter().filter(move |w| {
            let parts = &self.inventory.pickables;
            parts.iter().any(|p| {
                let mut slots = p
                    .combinations
                    .iter()
                    .filter(|&&c| c != slot::ANY)
                    .peekable();
                p.component == w.component
                    && slots.peek().is_some()
                    && slots.all(|&c| held & c == c)
            })
        })
    }

    /// Is `light` a child of the item's turret? Those turn with the barrel
    /// and are drawn by the turret alone (`docs/specs/light-component.md`
    /// §7.2), never with the item's other lights.
    pub fn is_turret_light(&self, light: &LightDef) -> bool {
        light.parent.is_some() && light.parent == self.turret.as_ref().map(|t| t.component)
    }

    /// The limb that light `index` shines from while the item is worn; none
    /// for lights outside a wearable's sprites (`light-component.md` §6.5).
    pub fn worn_light_limb(&self, index: usize) -> Option<crate::characters::LimbType> {
        self.wearables
            .iter()
            .flat_map(|w| &w.sprites)
            .find(|s| s.lights.contains(&index))?
            .limb
    }
}

/// Item component class names (lowercase): child elements of a component
/// with one of these names are nested components (`submarine-format.md`
/// §3.3.2 step 2); other nested names are the component's own data.
const COMPONENT_CLASSES: &[&str] = &[
    "addercomponent",
    "andcomponent",
    "buttonterminal",
    "circuitbox",
    "colorcomponent",
    "concatcomponent",
    "conditionalresourcegeneratorcomponent",
    "connectionpanel",
    "controller",
    "creatureresourcegeneratorcomponent",
    "custominterface",
    "deconstructor",
    "delaycomponent",
    "demultiplexercomponent",
    "dividecomponent",
    "dockingport",
    "door",
    "electricaldischarger",
    "engine",
    "entityspawnercomponent",
    "equalscomponent",
    "exponentiationcomponent",
    "fabricator",
    "functioncomponent",
    "geneticmaterial",
    "greatercomponent",
    "growable",
    "growableresourcegeneratorcomponent",
    "holdable",
    "idcard",
    "infestableventcomponent",
    "inheritconditionfromlinkedwall",
    "itemcomponent",
    "itemcontainer",
    "itemlabel",
    "ladder",
    "launchbutton",
    "lightcomponent",
    "linedrawer",
    "linkedcontrollercharactercomponent",
    "linktoolcomponent",
    "meleeweapon",
    "memorycomponent",
    "minimap",
    "modulocomponent",
    "motionsensor",
    "multiplexercomponent",
    "multiplycomponent",
    "nametag",
    "notcomponent",
    "orcomponent",
    "oscillatorcomponent",
    "outpostmanagementcomponent",
    "outpostterminal",
    "oxygendetector",
    "oxygengenerator",
    "pickable",
    "planter",
    "positionaldistortioncomponent",
    "powercontainer",
    "powerdistributor",
    "powered",
    "powertransfer",
    "projectile",
    "propelledprojectile",
    "propulsion",
    "pump",
    "quality",
    "rangedweapon",
    "reactor",
    "regexfindcomponent",
    "relaycomponent",
    "remotecontroller",
    "repairable",
    "repairtool",
    "rope",
    "scanner",
    "signalcheckcomponent",
    "singularitycomponent",
    "singularityreactor",
    "smokedetector",
    "sonar",
    "sonartransducer",
    "sprayer",
    "statushud",
    "steering",
    "subtractcomponent",
    "swappableprosthetic",
    "terminal",
    "throwable",
    "triggercomponent",
    "trigonometricfunctioncomponent",
    "turret",
    "turretammo",
    "turretcontrolpanel",
    "vent",
    "waterdetector",
    "wearable",
    "wificomponent",
    "wire",
    "workstationcomponent",
    "xorcomponent",
];

/// Child elements of an item that are not components.
const NOT_COMPONENTS: &[&str] = &[
    "sprite",
    "brokensprite",
    "decorativesprite",
    "containedsprite",
    "inventoryicon",
    "minimapicon",
    "upgradepreviewsprite",
    "infectedsprite",
    "damagedinfectedsprite",
    "upgradeoverride",
    "body",
    "price",
    "deconstruct",
    "fabricate",
    "preferredcontainer",
    "trigger",
    "suitabletreatment",
    "skillrequirementhint",
    "swappableitem",
    "upgrade",
    "staticbody",
    "aitarget",
    "hidelinkedentity",
    "treatmentsuitability",
    "catalogitem",
];

fn sprite_child(
    el: &Element,
    names: &[&str],
    ctx: TextureContext<'_>,
    with_folder: bool,
) -> Option<SpriteDef> {
    el.children
        .iter()
        .find(|c| names.iter().any(|n| c.is(n)))
        .and_then(|c| parse_sprite(c, ctx, with_folder).ok())
}

fn parse_turret(el: &Element, component: usize, ctx: TextureContext<'_>) -> TurretDef {
    let named = |name: &str| el.children.iter().find(|c| c.is(name));
    TurretDef {
        component,
        barrel: sprite_child(el, &["barrelsprite"], ctx, false),
        rail: sprite_child(el, &["railsprite"], ctx, false),
        barrel_broken: sprite_child(el, &["barrelspritebroken"], ctx, false),
        rail_broken: sprite_child(el, &["railspritebroken"], ctx, false),
        barrel_charge: named("barrelsprite").and_then(ChargeMotion::of),
        rail_charge: named("railsprite").and_then(ChargeMotion::of),
        charge_sprites: el
            .children
            .iter()
            .filter(|c| c.is("chargesprite"))
            .filter_map(|c| {
                let sprite = parse_sprite(c, ctx, false).ok()?;
                Some((sprite, ChargeMotion::of(c).unwrap_or_default()))
            })
            .collect(),
        spinning_barrels: el
            .children
            .iter()
            .filter(|c| c.is("spinningbarrelsprite"))
            .filter_map(|c| {
                Some((
                    parse_sprite(c, ctx, false).ok()?,
                    i32_or(c, "spriteamount", 1),
                ))
            })
            .flat_map(|(s, n)| std::iter::repeat_n(s, n.clamp(0, 64) as usize))
            .collect(),
        spinning_barrel_distance: f32_or(el, "spinningbarreldistance", 0.0),
        crosshair: sprite_child(el, &["crosshair"], ctx, false),
        crosshair_pointer: sprite_child(el, &["crosshairpointer"], ctx, false),
        barrel_pos: vec2_or(el, "barrelpos", [0.0; 2]),
        rotation_limits: vec2_or(el, "rotationlimits", [0.0, 0.0]),
        hide_barrel_when_broken: bool_or(el, "hidebarrelwhenbroken", false),
        fixed_firing: el.attr("fixedfiringpos").is_some(),
        reload: f32_or(el, "reload", 5.0),
        recoil_distance: f32_or(el, "recoildistance", 0.0),
        recoil_time: f32_or(el, "recoiltime", 0.1),
        retraction_delay: f32_or(el, "retractiondelay", 0.0),
        retraction_duration_multiplier: f32_or(el, "retractiondurationmultiplier", 1.0),
        max_charge_time: f32_or(el, "maxchargetime", 0.0),
    }
}

pub(crate) fn parse_light(el: &Element, component: usize, ctx: TextureContext<'_>) -> LightDef {
    let sprite_el = el
        .children
        .iter()
        .find(|c| c.is("sprite") || c.is("lightsprite"));
    let texture = el
        .children
        .iter()
        .find(|c| c.is("lighttexture"))
        .and_then(|c| {
            if str_or(c, "texture").trim().is_empty() {
                None
            } else {
                parse_sprite(c, ctx, false).ok()
            }
        });
    LightDef {
        component,
        parent: None,
        range: f32_or(el, "range", 100.0).clamp(0.0, 4096.0),
        color: color_or(el, "lightcolor", color_or(el, "color", [255; 4])),
        cast_shadows: bool_or(el, "castshadows", true),
        draw_behind_subs: bool_or(el, "drawbehindsubs", false),
        is_on: bool_or(el, "ison", false),
        flicker: f32_or(el, "flicker", 0.0).clamp(0.0, 1.0),
        flicker_speed: f32_or(el, "flickerspeed", 1.0),
        pulse_frequency: f32_or(el, "pulsefrequency", 0.0).clamp(0.0, 60.0),
        pulse_amount: f32_or(el, "pulseamount", 0.0).clamp(0.0, 1.0),
        blink_frequency: f32_or(el, "blinkfrequency", 0.0).clamp(0.0, 60.0),
        offset: vec2_or(el, "lightoffset", [0.0; 2]),
        sprite_scale: f32_or(el, "lightspritescale", 1.0),
        alpha_blend: bool_or(el, "alphablend", true),
        power_consumption: f32_or(el, "powerconsumption", 0.0),
        has_conditionals: el
            .children
            .iter()
            .any(|c| c.is("isactiveconditional") || c.is("conditional")),
        sprite_alpha: sprite_el
            .and_then(|s| s.attr("alpha"))
            .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok()),
        sprite: sprite_el.and_then(|s| parse_sprite(s, ctx, false).ok()),
        texture,
        source_rotation: f32_or(el, "rotation", 0.0).to_radians(),
    }
}

fn parse_container(el: &Element, component: usize) -> ContainerDef {
    ContainerDef {
        component,
        hide_items: bool_or(el, "hideitems", true),
        item_pos: vec2_or(el, "itempos", [0.0; 2]),
        item_interval: vec2_or(el, "iteminterval", [0.0; 2]),
        items_per_row: i32_or(el, "itemsperrow", 100).max(1),
        use_inventory_placement: bool_or(el, "itemsuseinventoryplacement", false),
        contained_sprite_depth: f32_or(el, "containedspritedepth", -1.0),
        contained_sprite_depths: el
            .attr("containedspritedepths")
            .map(|v| {
                v.split(',')
                    .filter_map(|d| abyssal_xml::values::parse_f32(d.trim()).ok())
                    .collect()
            })
            .unwrap_or_default(),
        item_rotation: f32_or(el, "itemrotation", 0.0),
        capacity: i32_or(el, "capacity", 5),
        containables: el
            .children_named("containable")
            .map(|c| Containable {
                items: abyssal_xml::values::identifier_list(str_or(c, "items"))
                    .map(str::to_ascii_lowercase)
                    .collect(),
                hide: bool_or(c, "hide", false),
                item_pos: c.attr("itempos").map(|_| vec2_or(c, "itempos", [0.0; 2])),
            })
            .collect(),
    }
}

/// Inserts a broken sprite with the original's quirk: at the last index
/// whose `maxcondition` is lower than the new one's, else at 0 (§4.2).
fn insert_broken(list: &mut Vec<BrokenSprite>, sprite: BrokenSprite) {
    let index = list
        .iter()
        .rposition(|b| b.max_condition < sprite.max_condition)
        .unwrap_or(0);
    list.insert(index, sprite);
}

/// Parses an item prefab element (identifier already decided, variants
/// already merged).
pub fn parse_item(el: &Element, identifier: String, ctx: TextureContext<'_>) -> ItemPrefab {
    let supplies = super::preferred::SupplyData::parse(
        el,
        &identifier,
        abyssal_xml::variant::parent_identifier(el).is_some(),
    );
    let prices = super::price::ItemPrices::parse(el, &identifier);
    let mut prefab = ItemPrefab {
        package: String::new(),
        file: String::new(),
        catalog_entries: { el.children.iter() }
            .filter(|c| c.is("catalogitem"))
            .cloned()
            .collect(),
        ai_target: super::ai_target::AiTargetDef::parse(el),
        fireproof: bool_or(el, "fireproof", false),
        sonar_size: el
            .attr("sonarsize")
            .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
            .unwrap_or(0.0),
        attributes: el.attributes.clone(),
        editing: super::editing::EditingDef::parse(el),
        name: str_or(el, "name").to_owned(),
        aliases: Vec::new(),
        tags: abyssal_xml::values::identifier_list(str_or(el, "tags"))
            .map(str::to_owned)
            .collect(),
        identifier,
        sprite: None,
        broken: Vec::new(),
        decoratives: Vec::new(),
        contained_sprites: Vec::new(),
        scale: f32_or(el, "scale", 1.0),
        sprite_color: color_or(el, "spritecolor", [255; 4]),
        size: [0.0; 2],
        max_condition: f32_or(el, "health", 100.0),
        bot_priority: f32_or(el, "botpriority", 1.0),
        can_flip: [
            bool_or(el, "canflipx", true),
            bool_or(el, "canflipy", el.child("holdable").is_none()),
        ],
        allow_rotating: bool_or(el, "allowrotatingineditor", true),
        resize: [
            bool_or(el, "resizehorizontal", false),
            bool_or(el, "resizevertical", false),
        ],
        use_contained_sprite_color: bool_or(el, "usecontainedspritecolor", false),
        has_body: el.child("body").is_some(),
        body: el.child("body").map(parse_body),
        static_body: el.child("staticbody").map(|b| StaticBodyDef {
            width: f32_or(b, "width", 0.0),
            height: f32_or(b, "height", 0.0),
            radius: f32_or(b, "radius", 0.0),
        }),
        damaged_by_projectiles: bool_or(el, "damagedbyprojectiles", false),
        damaged_by_melee_weapons: bool_or(el, "damagedbymeleeweapons", false),
        damaged_by_repair_tools: bool_or(el, "damagedbyrepairtools", false),
        attachable: false,
        attached_by_default: false,
        dropped_depth: 0.55,
        components: Vec::new(),
        lights: Vec::new(),
        door: None,
        container: None,
        ladder: None,
        turret: None,
        wire: None,
        upgrades: Vec::new(),
        conditions: Vec::new(),
        inventory: super::inventory::InventoryDef::default(),
        interaction: super::interaction::InteractionDef::default(),
        sounds: crate::round_sound::ItemSoundDefs::default(),
        inventory_ui: super::inventory_ui::ItemInventoryUi::default(),
        recipes: Vec::new(),
        deconstruct: None,
        categories: super::recipes::parse_categories(el),
        default_price: super::recipes::parse_default_price(el),
        prices,
        has_quality: el.children.iter().any(|c| c.is("quality")),
        quality_condition: el
            .children
            .iter()
            .filter(|c| c.is("quality"))
            .flat_map(|q| q.children.iter().filter(|s| s.is("qualitystat")))
            .filter(|s| {
                s.attr("stattype")
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("condition"))
            })
            .filter_map(|s| s.attr("value"))
            .filter_map(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
            .sum(),
        upgrade_preview: None,
        upgrade_preview_scale: 1.0,
        swappable: None,
        infected_sprite: None,
        damaged_infected_sprite: None,
        upgrade_overrides: Vec::new(),
        recipe_errors: Vec::new(),
        recipe_warnings: Vec::new(),
        wearables: Vec::new(),
        growable: None,
        planter: None,
        gene: None,
        from_override: false,
        uint_id: 0,
        supplies,
    };
    prefab.aliases = abyssal_xml::values::string_list(str_or(el, "aliases"))
        .filter(|a| !a.is_empty())
        .map(str::to_ascii_lowercase)
        .chain(std::iter::once(prefab.name.to_ascii_lowercase()))
        .collect();
    if has_descendant(el, "lightcomponent") && !prefab.tags.iter().any(|t| t == "light") {
        prefab.tags.push("light".to_owned());
    }
    for child in &el.children {
        let lower = child.name.to_ascii_lowercase();
        match lower.as_str() {
            "sprite" => prefab.sprite = parse_sprite(child, ctx, true).ok(),
            "brokensprite" => {
                if let Ok(sprite) = parse_sprite(child, ctx, true) {
                    insert_broken(
                        &mut prefab.broken,
                        BrokenSprite {
                            sprite,
                            max_condition: f32_or(child, "maxcondition", 0.0).clamp(0.0, 100.0),
                            fade_in: bool_or(child, "fadein", false),
                            offset: vec2_or(child, "offset", [0.0; 2]),
                        },
                    );
                }
            }
            "decorativesprite" => prefab.decoratives.push(parse_decorative(child, ctx)),
            "containedsprite" => {
                if let Ok(sprite) = parse_sprite(child, ctx, true) {
                    prefab.contained_sprites.push(ContainedSprite {
                        sprite,
                        use_when_attached: bool_or(child, "usewhenattached", false),
                        allowed_containers: abyssal_xml::values::identifier_list(str_or(
                            child,
                            "allowedcontaineridentifiers",
                        ))
                        .map(str::to_ascii_lowercase)
                        .collect(),
                        allowed_tags: abyssal_xml::values::identifier_list(str_or(
                            child,
                            "allowedcontainertags",
                        ))
                        .map(str::to_ascii_lowercase)
                        .collect(),
                        decorative_behavior: str_or(child, "decorativespritebehavior")
                            .to_ascii_lowercase(),
                    });
                }
            }
            "upgrade" => prefab.upgrades.push(child.clone()),
            "upgradeoverride" => prefab.upgrade_overrides.push((
                str_or(child, "identifier").trim().to_owned(),
                child
                    .children
                    .iter()
                    .filter(|c| c.is("decorativesprite"))
                    .map(|c| parse_decorative(c, ctx))
                    .collect(),
            )),
            "upgradepreviewsprite" => {
                prefab.upgrade_preview = parse_sprite(child, ctx, true).ok();
                prefab.upgrade_preview_scale = child
                    .attr("scale")
                    .and_then(|v| abyssal_xml::values::parse_f32(v).ok())
                    .unwrap_or(1.0);
            }
            "infectedsprite" => {
                prefab.infected_sprite = parse_sprite(child, ctx, true).ok();
            }
            "damagedinfectedsprite" => {
                prefab.damaged_infected_sprite = parse_sprite(child, ctx, true).ok();
            }
            _ if NOT_COMPONENTS.contains(&lower.as_str()) => {}
            _ => {
                add_component(&mut prefab, child, None, ctx);
            }
        }
    }
    prefab.size = if el.attr("size").is_some() {
        vec2_or(el, "size", [0.0; 2])
    } else {
        prefab.sprite.as_ref().map_or([0.0; 2], |s| {
            [s.source[2] * s.size[0], s.source[3] * s.size[1]]
        })
    };
    prefab.conditions = el
        .children
        .iter()
        .filter(|c| c.is("isactiveconditional"))
        .flat_map(parse_conditions)
        .collect();
    prefab.inventory =
        super::inventory::parse_inventory(el, &prefab.identifier, &prefab.tags, &prefab.components);
    let containers: Vec<usize> = prefab
        .inventory
        .containers
        .iter()
        .map(|c| c.component)
        .collect();
    prefab.interaction = super::interaction::parse_interaction(el, &prefab.components, &containers);
    prefab.sounds = crate::round_sound::ItemSoundDefs::parse(el, &prefab.components, ctx.resolve);
    let container_elements: Vec<&Element> = prefab
        .components
        .iter()
        .filter(|c| c.name.eq_ignore_ascii_case("itemcontainer"))
        .map(|c| &c.element)
        .collect();
    prefab.inventory_ui = super::inventory_ui::parse_inventory_ui(el, &container_elements, ctx);
    let (mut errors, mut warnings) = (Vec::new(), Vec::new());
    let target = prefab.identifier.clone();
    prefab.swappable = el
        .children
        .iter()
        .rfind(|c| c.is("swappableitem"))
        .map(|c| super::swap::SwappableItem::parse(c, &target, ctx, &mut errors));
    prefab.recipes = super::recipes::parse_recipes(el, &target, &mut errors, &mut warnings);
    prefab.deconstruct = super::recipes::parse_deconstruct(el, &target, &mut errors);
    // A recipe inside the fabricator component is the old format.
    if prefab.components.iter().any(|c| {
        c.name.eq_ignore_ascii_case("fabricator")
            && c.element.children.iter().any(|x| x.is("fabricableitem"))
    }) {
        errors.push(format!(
            "item \"{target}\": recipes belong to the craftable item, not to the fabricator"
        ));
    }
    prefab.recipe_errors = errors;
    prefab.recipe_warnings = warnings;
    prefab
}

/// The element as it is kept for later readers, who no longer know which
/// package it came from: paths in the package's own folder (`%ModDir%`) are
/// whole.
fn with_paths(el: &Element, ctx: TextureContext<'_>) -> Element {
    fn expand(el: &mut Element, ctx: TextureContext<'_>) {
        for (_, value) in &mut el.attributes {
            let start = value.trim_start().get(..7);
            if start.is_some_and(|s| s.eq_ignore_ascii_case("%moddir"))
                && let Some(path) = (ctx.resolve)(value)
            {
                *value = path.to_string_lossy().into_owned();
            }
        }
        for c in &mut el.children {
            expand(c, ctx);
        }
    }
    let mut out = el.clone();
    expand(&mut out, ctx);
    out
}

/// Adds a component and, before it, the components nested in it,
/// depth-first (`submarine-format.md` §3.3.2 steps 2–3). Returns the
/// component's index.
fn add_component(
    prefab: &mut ItemPrefab,
    child: &Element,
    parent_lights: Option<&mut Vec<usize>>,
    ctx: TextureContext<'_>,
) -> usize {
    let lower = child.name.to_ascii_lowercase();
    let mut nested_lights = Vec::new();
    for c in &child.children {
        if COMPONENT_CLASSES.contains(&c.name.to_ascii_lowercase().as_str()) {
            add_component(prefab, c, Some(&mut nested_lights), ctx);
        }
    }
    // Lights nested in the sprites of a wearable are components too
    // (`light-component.md` §6.5); each sprite keeps its own.
    let sprite_lights: Vec<Vec<usize>> = child
        .children
        .iter()
        .filter(|c| lower == "wearable" && c.is("sprite"))
        .map(|sprite| {
            let mut own = Vec::new();
            for c in sprite.children.iter().filter(|c| c.is("lightcomponent")) {
                add_component(prefab, c, Some(&mut own), ctx);
            }
            nested_lights.extend(&own);
            own
        })
        .collect();
    let index = prefab.components.len();
    prefab.components.push(ComponentDef {
        name: child.name.clone(),
        element: with_paths(child, ctx),
    });
    // Lights nested directly in this component get it as their parent.
    for l in nested_lights {
        if let Some(light) = prefab.lights.get_mut(l) {
            light.parent = Some(index);
        }
    }
    if lower == "lightcomponent"
        && let Some(list) = parent_lights
    {
        list.push(prefab.lights.len());
    }
    match lower.as_str() {
        "lightcomponent" => prefab.lights.push(parse_light(child, index, ctx)),
        "wearable" => {
            let mut w = super::wearable::parse_wearable(child, index, ctx);
            for (sprite, lights) in w.sprites.iter_mut().zip(sprite_lights) {
                sprite.lights = lights;
            }
            prefab.wearables.push(w);
        }
        "growable" if prefab.growable.is_none() => {
            let def = GrowableDef::parse(child, index, &prefab.identifier, ctx);
            prefab.growable = Some(Arc::new(def));
        }
        "planter" if prefab.planter.is_none() => {
            let def = PlanterDef::parse(child, index, &prefab.identifier);
            prefab.planter = Some(Arc::new(def));
        }
        "geneticmaterial" if prefab.gene.is_none() => {
            prefab.gene = Some(Arc::new(super::genetics::GeneDef::parse(child, index)));
        }
        "door" => {
            prefab.door = Some(DoorDef {
                component: index,
                sprite: sprite_child(child, &["sprite"], ctx, true),
                welded: sprite_child(child, &["weldedsprite"], ctx, true),
                wreck: child
                    .children
                    .iter()
                    .rfind(|c| c.is("brokensprite"))
                    .and_then(|c| {
                        Some(DoorWreck {
                            sprite: sprite_child(child, &["brokensprite"], ctx, true)?,
                            grows: bool_or(c, "scale", false),
                            fades: bool_or(c, "fade", false),
                        })
                    }),
                horizontal: bool_or(child, "horizontal", false),
                window: child.attr("window").map(super::attrs::vec4),
                impassable: bool_or(child, "impassable", false),
                shadow_scale: vec2_or(child, "shadowscale", [1.0; 2]),
            });
        }
        "itemcontainer" if prefab.container.is_none() => {
            prefab.container = Some(parse_container(child, index));
        }
        "ladder" => {
            prefab.ladder = sprite_child(child, &["backgroundsprite"], ctx, false);
        }
        "turret" => prefab.turret = Some(parse_turret(child, index, ctx)),
        "wire" => {
            prefab.wire = Some(WireDef {
                sprite: sprite_child(child, &["wiresprite"], ctx, false),
                width: f32_or(child, "width", 0.3),
                use_sprite_depth: bool_or(child, "usespritedepth", false),
            });
        }
        "holdable" => {
            prefab.attachable = bool_or(child, "attachable", false);
            prefab.attached_by_default = bool_or(child, "attachedbydefault", false);
            prefab.dropped_depth = f32_or(child, "spritedepthwhendropped", 0.55);
        }
        _ => {}
    }
    index
}

fn has_descendant(el: &Element, name: &str) -> bool {
    el.children
        .iter()
        .any(|c| c.is(name) || has_descendant(c, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite(m: f32) -> BrokenSprite {
        BrokenSprite {
            sprite: SpriteDef {
                texture_raw: String::new(),
                texture: None,
                source: [0.0; 4],
                origin: [0.5; 2],
                size: [1.0; 2],
                depth: 0.5,
                can_flip: [true; 2],
                flip: [false; 2],
                color: [255; 4],
            },
            max_condition: m,
            fade_in: false,
            offset: [0.0; 2],
        }
    }

    fn item(xml: &str) -> ItemPrefab {
        let doc = abyssal_xml::Document::parse(xml).expect("xml");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let ctx = TextureContext {
            folder: "",
            resolve: &none,
        };
        parse_item(&doc.root, "x".into(), ctx)
    }

    /// Helmet lights are components of the item, before their wearable
    /// (`light-component.md` §6.5).
    #[test]
    fn lights_in_worn_sprites_are_components() {
        let p = item(
            r#"<Item identifier="suit"><Wearable slots="OuterClothes">
                 <sprite texture="a.png" limb="Torso"/>
                 <sprite texture="a.png" limb="Head">
                   <LightComponent range="200" powerconsumption="10" ison="true"/>
                   <LightComponent range="100"/>
                 </sprite></Wearable></Item>"#,
        );
        let names: Vec<&str> = p.components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["LightComponent", "LightComponent", "Wearable"]);
        assert_eq!(p.wearables[0].sprites[1].lights, [0, 1]);
        assert!(p.lights.iter().all(|l| l.parent == Some(2)));
        assert_eq!(
            p.worn_light_limb(1),
            Some(crate::characters::LimbType::Head)
        );
    }

    #[test]
    fn nested_components_come_before_their_parent() {
        // submarine-format.md §3.3.2: coilgun → [LightComponent, Turret,
        // ConnectionPanel]; turret sprites are the turret's own data.
        let p = item(
            r#"<Item identifier="coilgun"><Sprite texture="t.png" sourcerect="0,0,8,8"/>
                 <Turret barrelpos="126,82">
                   <BarrelSprite texture="t.png" sourcerect="0,0,8,8"/>
                   <LightComponent range="2500" ison="true" drawbehindsubs="true"/>
                 </Turret>
                 <ConnectionPanel><input name="toggle_light"/></ConnectionPanel>
               </Item>"#,
        );
        let names: Vec<&str> = p.components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["LightComponent", "Turret", "ConnectionPanel"]);
        assert_eq!(p.turret.as_ref().map(|t| t.component), Some(1));
        assert_eq!(p.lights.len(), 1);
        assert_eq!((p.lights[0].component, p.lights[0].parent), (0, Some(1)));
        assert!(p.is_turret_light(&p.lights[0]));
        // A reactor with two nested lights and two top-level lights, and a
        // trigger nested in a trigger.
        let p = item(
            r#"<Item identifier="r"><Sprite texture="t.png" sourcerect="0,0,8,8"/>
                 <SingularityReactor><LightComponent/><LightComponent/></SingularityReactor>
                 <LightComponent/><LightComponent/><ConnectionPanel/>
                 <TriggerComponent><TriggerComponent/></TriggerComponent>
               </Item>"#,
        );
        let names: Vec<&str> = p.components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "LightComponent",
                "LightComponent",
                "SingularityReactor",
                "LightComponent",
                "LightComponent",
                "ConnectionPanel",
                "TriggerComponent",
                "TriggerComponent",
            ]
        );
        let parents: Vec<Option<usize>> = p.lights.iter().map(|l| l.parent).collect();
        assert_eq!(parents, [Some(2), Some(2), None, None]);
        assert!(p.lights.iter().all(|l| !p.is_turret_light(l)));
    }

    #[test]
    fn body_elements() {
        let doc = abyssal_xml::Document::parse(
            r#"<Item identifier="x" damagedbyprojectiles="true">
                <Body radius="14" width="60" mindensity="9" maxdensity="11" bodytype="kinematic"
                      friction="0.8" collisioncategory="Item" collideswith="wall, level,,character"/>
                <StaticBody width="80" radius="80"/>
            </Item>"#,
        )
        .unwrap();
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let ctx = TextureContext {
            folder: "",
            resolve: &none,
        };
        let p = parse_item(&doc.root, "x".into(), ctx);
        let b = p.body.unwrap();
        assert!(p.has_body && p.damaged_by_projectiles && !p.damaged_by_melee_weapons);
        assert_eq!((b.width, b.height, b.radius), (60.0, 0.0, 14.0));
        assert_eq!((b.min_density, b.max_density), (Some(9.0), Some(11.0)));
        assert_eq!(b.density, 10.0);
        assert_eq!(b.body_type, ItemBodyType::Kinematic);
        assert_eq!((b.friction, b.restitution), (0.8, 0.05));
        assert_eq!(
            (b.gravity_scale, b.angular_damping, b.linear_damping),
            (1.0, 0.2, 0.1)
        );
        assert!(!b.ignore_collision);
        assert_eq!(b.collision_category.as_deref(), Some("Item"));
        assert_eq!(
            b.collides_with.unwrap(),
            vec![
                "wall".to_owned(),
                "level".to_owned(),
                "character".to_owned()
            ]
        );
        assert_eq!(
            p.static_body,
            Some(StaticBodyDef {
                width: 80.0,
                height: 0.0,
                radius: 80.0
            })
        );
        // Defaults and a bad number.
        let doc = abyssal_xml::Document::parse(
            r#"<Item identifier="y"><Body width="10" height="x" ignorecollision="true"/></Item>"#,
        )
        .unwrap();
        let b = parse_item(&doc.root, "y".into(), ctx).body.unwrap();
        assert_eq!((b.width, b.height, b.density), (10.0, 0.0, 10.0));
        assert_eq!(b.body_type, ItemBodyType::Dynamic);
        assert!(b.ignore_collision && b.collides_with.is_none());
        assert_eq!(ItemBodyType::parse("Static"), ItemBodyType::Static);
        assert_eq!(ItemBodyType::parse("bogus"), ItemBodyType::Dynamic);
    }

    #[test]
    fn broken_sprite_insertion_quirk() {
        let mut list = Vec::new();
        for m in [10.0, 50.0, 30.0] {
            insert_broken(&mut list, sprite(m));
        }
        let order: Vec<f32> = list.iter().map(|b| b.max_condition).collect();
        // 10 → [10]; 50: last lower is index 0 → [50, 10];
        // 30: last lower is index 1 (10) → [50, 30, 10].
        assert_eq!(order, vec![50.0, 30.0, 10.0]);
    }

    #[test]
    fn level_resource_is_a_component() {
        // level-resources.md §2.4: the `<LevelResource>` element is also a
        // component, so it takes a component index (audit 2026-12-21 §5).
        let p = item(
            r#"<Item identifier="ore"><Sprite texture="t.png" sourcerect="0,0,8,8"/>
                 <LevelResource deattachduration="2"/>
                 <Holdable slots="Any,RightHand,LeftHand"/>
                 <LightComponent range="100"/>
               </Item>"#,
        );
        let names: Vec<&str> = p.components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["LevelResource", "Holdable", "LightComponent"]);
        assert_eq!(p.lights[0].component, 2);
    }
}
