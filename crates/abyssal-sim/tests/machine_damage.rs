// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Machine and electrics damage on hand-written fixtures: engine wear on
//! the smoothed force (`repair.md` §4.1–§4.3), the condition setter for
//! power-net writes (`power.md` §7.3), EMP (`attacks-and-explosions.md`
//! §9.6), junction-box warning lights (`power.md` §7.6,
//! `conditionals.md` §8.1) and "item in water" (`status-effects.md` §3.2).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::water::HullState;
use abyssal_sim::sim::{EntityIndex, EntityOrder, ItemCondition};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <PowerTransfer powerconsumption="-100" canbeoverloaded="false"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel></Item>
  <Item identifier="cons"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Powered isactive="true" powerconsumption="33.333333"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="jb" tags="junctionbox"><Sprite texture="j.png" sourcerect="0,0,8,8"/>
    <PowerTransfer fireprobability="0"/>
    <LightComponent powerconsumption="1" IsOn="true">
      <IsActive targetitemcomponent="PowerTransfer" overload="eq False"/>
    </LightComponent>
    <LightComponent powerconsumption="1" IsOn="false">
      <IsActive targetitemcomponent="PowerTransfer" overload="eq True"/>
    </LightComponent>
    <ConnectionPanel><output name="power"/></ConnectionPanel>
    <Repairable/></Item>
  <Item identifier="armoredjb" tags="junctionbox" indestructible="true"><Sprite texture="j.png" sourcerect="0,0,8,8"/>
    <PowerTransfer fireprobability="0"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel>
    <Repairable/></Item>
  <Item identifier="relay"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <RelayComponent canbeoverloaded="false" vulnerabletoemp="false"/>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/></ConnectionPanel>
    <Repairable/></Item>
  <Item identifier="reactor"><Sprite texture="x.png" sourcerect="0,0,8,8"/>
    <Reactor vulnerabletoemp="false"/>
    <LightComponent powerconsumption="5" IsOn="true"/>
    <ConnectionPanel><output name="power_out" maxwires="1"/></ConnectionPanel>
    <Repairable/></Item>
  <Item identifier="bat"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <PowerContainer capacity="500" maxrechargespeed="100" rechargespeed="0" charge="500"/>
    <PowerContainer capacity="500" maxrechargespeed="100" rechargespeed="0" charge="500"/>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/></ConnectionPanel>
    <Repairable/></Item>
  <Item identifier="engine"><Sprite texture="e.png" sourcerect="0,0,8,8"/>
    <Engine minvoltage="0.5" powerconsumption="100" maxforce="100"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel>
    <Repairable deteriorationspeed="1" mindeteriorationdelay="120" maxdeteriorationdelay="120" MinDeteriorationCondition="0"
      MaxStressDeteriorationMultiplier="6" StressDeteriorationThreshold="0.9"
      StressDeteriorationIncreaseSpeed="0.05" StressDeteriorationDecreaseSpeed="0.1"/></Item>
  <Item identifier="sodium" tags="smallitem"><Sprite texture="n.png" sourcerect="0,0,8,8"/>
    <Pickable slots="Any"/>
    <ItemComponent><StatusEffect type="InWater" target="This" Condition="-1"/></ItemComponent></Item>
  <Item identifier="cabinet" waterproof="true"><Sprite texture="c.png" sourcerect="0,0,32,32"/>
    <ItemContainer capacity="4"/></Item>
</Items>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// A sub with hull 1 (x −500…500, y 500…−500) and `body`. Runtime ids
/// are 1.. in file order.
fn build(body: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Damage" gameversion="1.15.40.0"><Hull ID="1" rect="-500,500,1000,1000"/>{body}</Submarine>"#
    );
    let prefabs = prefabs();
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    assert!(
        world.submarines[0].issues.is_empty(),
        "{:?}",
        world.submarines[0].issues
    );
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// A connection panel whose connections carry the given `(wire, end)`
/// links in order.
fn panel(links: &[&[(u16, u8)]]) -> String {
    let mut s = String::from("<ConnectionPanel>");
    for l in links {
        s.push_str("<input name=\"x\">");
        for &(w, end) in *l {
            s.push_str(&format!(r#"<link w="{w}" i="{end}"/>"#));
        }
        s.push_str("</input>");
    }
    s.push_str("</ConnectionPanel>");
    s
}

fn wire(id: u16) -> String {
    format!(r#"<Item ID="{id}" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#)
}

fn condition(sim: &Simulation, id: u16) -> f32 {
    let e = sim
        .world()
        .resource::<EntityIndex>()
        .get(EntityId(id))
        .expect("item");
    sim.world()
        .get::<ItemCondition>(e)
        .expect("condition")
        .value
}

/// A junction box (or the armoured one) on a grid at voltage 3: SRC −100,
/// consumer 33.3.
fn overloaded(jb: &str) -> Simulation {
    build(&format!(
        r#"<Item ID="2" name="" identifier="src" rect="0,0,8,8">{}</Item>
           <Item ID="3" name="" identifier="{jb}" rect="0,0,8,8">{}</Item>
           <Item ID="4" name="" identifier="cons" rect="0,0,8,8">{}</Item>
           {}{}"#,
        panel(&[&[(5, 0)]]),
        panel(&[&[(5, 1), (6, 0)]]),
        panel(&[&[(6, 1)]]),
        wire(5),
        wire(6),
    ))
}

/// `power.md` §7.3 / `repair.md` §1.2: the overvoltage damage goes through
/// the condition setter, so an indestructible box keeps its condition.
#[test]
fn indestructible_junction_box_ignores_overvoltage() {
    let mut sim = overloaded("armoredjb");
    for _ in 0..1200 {
        sim.tick();
    }
    assert_eq!(condition(&sim, 3), 100.0);
    // The ordinary box on the same grid takes damage.
    let mut sim = overloaded("jb");
    for _ in 0..1200 {
        sim.tick();
    }
    assert!(condition(&sim, 3) < 100.0);
}

/// `power.md` §7.6: the warning lights follow the `overload` flag through
/// their `<IsActive>` conditionals.
#[test]
fn junction_box_warning_light_follows_overload() {
    let mut sim = overloaded("jb");
    sim.tick();
    let lights = |sim: &Simulation| {
        (
            sim.light(EntityId(3), 0).expect("light 0").0,
            sim.light(EntityId(3), 1).expect("light 1").0,
        )
    };
    // Within the first 5 s of the round the box is not overloaded.
    assert_eq!(lights(&sim), (true, false));
    for _ in 0..330 {
        sim.tick();
    }
    assert_eq!(lights(&sim), (false, true));
}

/// §9.6: strength 0.5, range 500. A junction box 250 px away loses 25; a
/// relay and a reactor (first powered component not vulnerable) are
/// untouched; only the first battery of an item is drained.
#[test]
fn emp_respects_vulnerability_and_drains_the_first_battery() {
    let mut sim = build(
        r#"<Item ID="2" name="" identifier="jb" rect="246,4,8,8"/>
           <Item ID="3" name="" identifier="relay" rect="96,4,8,8"/>
           <Item ID="4" name="" identifier="reactor" rect="-104,4,8,8"/>
           <Item ID="5" name="" identifier="bat" rect="-254,4,8,8"/>"#,
    );
    sim.tick();
    let charges = |sim: &Simulation| -> Vec<f32> {
        (0..2)
            .filter_map(|k| sim.power().device_of(EntityId(5), k))
            .filter_map(|d| match &d.role {
                abyssal_sim::sim::power::Role::Battery(b) => Some(b.charge()),
                _ => None,
            })
            .collect()
    };
    let before = charges(&sim);
    assert!(sim.explode_at(
        r#"<Explosion range="500" empstrength="0.5" force="0" flames="false" shockwave="false" sparks="false" smoke="false" flash="false"/>"#,
        [0.0, 0.0],
        None,
    ));
    assert_eq!(condition(&sim, 2), 75.0);
    assert_eq!(condition(&sim, 3), 100.0);
    assert_eq!(condition(&sim, 4), 100.0);
    // The battery is 250 px away: factor 0.5, −125 charge on the first
    // container only; −25 condition.
    let after = charges(&sim);
    assert_eq!(after.len(), 2);
    assert_eq!(after[0], before[0] - 125.0);
    assert_eq!(after[1], before[1]);
    assert_eq!(condition(&sim, 5), 75.0);
}

/// `repair.md` §4.1–§4.3: engine wear, delay and stress use the smoothed
/// force. A target of 100 without power leaves f at 0: no wear, no delay
/// progress, stress 1.
#[test]
fn unpowered_engine_with_a_target_does_not_wear() {
    let mut sim = build(r#"<Item ID="2" name="" identifier="engine" rect="0,0,8,8"/>"#);
    let engine = EntityId(2);
    sim.engine_mut(engine).expect("engine").target_force = 100.0;
    let delay = sim.item_repair(engine).expect("r").units[0].deterioration_timer;
    for _ in 0..600 {
        sim.tick();
    }
    let r = sim.item_repair(engine).expect("r");
    assert_eq!(r.units[0].deterioration_timer, delay);
    assert_eq!(r.units[0].stress_multiplier, 1.0);
    assert_eq!(condition(&sim, 2), 100.0);
}

/// A powered engine: the delay runs at |f| ÷ 100 while f eases up, so it
/// lags behind a run at the target force.
#[test]
fn powered_engine_delay_runs_at_the_smoothed_force() {
    let mut sim = build(&format!(
        r#"<Item ID="2" name="" identifier="src" rect="0,0,8,8">{}</Item>
           <Item ID="3" name="" identifier="engine" rect="0,0,8,8">{}</Item>{}"#,
        panel(&[&[(4, 0)]]),
        panel(&[&[(4, 1)]]),
        wire(4),
    ));
    let engine = EntityId(3);
    sim.engine_mut(engine).expect("engine").target_force = 100.0;
    let start = sim.item_repair(engine).expect("r").units[0].deterioration_timer;
    for _ in 0..60 {
        sim.tick();
    }
    let f = sim.engine(engine).expect("engine").force();
    assert!(f > 1.0 && f < 100.0, "force eases up: {f}");
    let used = start - sim.item_repair(engine).expect("r").units[0].deterioration_timer;
    assert!(used > 0.0, "the delay runs");
    assert!(used < 1.0, "slower than at the target force: {used}");
}

fn set_water(sim: &mut Simulation, water: f32) {
    let order = sim.world().resource::<EntityOrder>().hulls.clone();
    let mut h = sim
        .world_mut()
        .get_mut::<HullState>(order[0])
        .expect("hull");
    h.water = water;
    h.update = true;
}

/// `status-effects.md` §3.2: an item in a waterproof container stays dry;
/// after an instant flood, InWater starts only once the eased surface
/// passes the item's centre.
#[test]
fn item_in_water_uses_the_eased_surface_and_waterproof_containers() {
    let mut sim = build(
        r#"<Item ID="2" name="" identifier="sodium" rect="-104,4,8,8"/>
           <Item ID="3" name="" identifier="cabinet" rect="100,16,32,32"><ItemContainer contained="4"/></Item>
           <Item ID="4" name="" identifier="sodium" rect="112,4,8,8"/>"#,
    );
    sim.tick();
    assert_eq!(condition(&sim, 2), 100.0);
    set_water(&mut sim, 1_000_000.0);
    sim.tick();
    assert_eq!(
        condition(&sim, 2),
        100.0,
        "the eased surface is still below the centre"
    );
    for _ in 0..30 {
        set_water(&mut sim, 1_000_000.0);
        sim.tick();
    }
    let order = sim.world().resource::<EntityOrder>().hulls.clone();
    let h = sim.world().get::<HullState>(order[0]).expect("hull");
    assert!(
        condition(&sim, 2) < 100.0,
        "in water: surface {} water {}",
        h.surface,
        h.water
    );
    assert_eq!(condition(&sim, 4), 100.0, "dry in the waterproof cabinet");
}
