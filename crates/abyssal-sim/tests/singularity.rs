// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The singularity reactor on hand-written fixtures
//! (`docs/specs/home-harbor/10-singularity.md`).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="core" tags="reactor" scale="0.5"><Sprite texture="r.png" sourcerect="0,0,200,100"/>
    <SingularityReactor EscapeContainmentDelay="2" SingularityStrengthDamageThreshold="95" maxpoweroutput="10000"
      fuelconsumptionrate="0.15" SingularityOffset="4,20"/>
    <ConnectionPanel><output name="power_out"/><input name="set_feedingrate"/></ConnectionPanel>
    <ItemContainer capacity="4">
      <Containable items="fuelrod">
        <StatusEffect type="OnContaining" target="This" AvailableFuel="80.0" disabledeltatime="true"/>
      </Containable>
    </ItemContainer></Item>
  <Item identifier="fuelrod" tags="smallitem,reactorfuel"><Sprite texture="f.png" sourcerect="0,0,4,4"/></Item>
  <Item identifier="holder" tags="singularityreactorstabilizer"><Sprite texture="p.png" sourcerect="0,0,40,40"/>
    <Pump maxflow="0" IsOn="false"/></Item>
  <Item identifier="load"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Powered isactive="true" powerconsumption="3000"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="singularity" noninteractable="true" scale="0.1"><Sprite texture="s.png" sourcerect="0,0,64,64"/>
    <Body radius="30" density="1" bodytype="Kinematic" ignorecollision="true"/>
    <SingularityComponent MinWanderSpeed="50" MaxWanderSpeed="200" MinScale="0.1" MaxScale="0.3">
      <StatusEffect type="OnActive" target="This" strength="-10"/>
      <StatusEffect type="OnActive" target="This" stackable="false" interval="1">
        <Conditional strength="lte 0" targetitemcomponent="SingularityComponent"/>
        <RemoveItem/>
      </StatusEffect>
    </SingularityComponent></Item>
</Items>"#;

const CORE: EntityId = EntityId(2);
const HOLDERS: [EntityId; 2] = [EntityId(6), EntityId(7)];

fn build(reactor: &str, water: u32) -> Simulation {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items = Document::parse(ITEMS).expect("items");
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    let end = |k: u8| format!(r#"<input name="x"><link w="5" i="{k}"/></input>"#);
    let xml = format!(
        r#"<Submarine name="Test" gameversion="1.15.40.0">
          <Hull ID="1" rect="-500,500,1000,1000" water="{water}"/>
          <Item ID="2" name="" identifier="core" rect="0,50,100,50" linked="6,7">
            <SingularityReactor {reactor}/>
            <ConnectionPanel>{}</ConnectionPanel><ItemContainer contained="3,,,"/></Item>
          <Item ID="3" name="" identifier="fuelrod" rect="0,0,4,4"/>
          <Item ID="4" name="" identifier="load" rect="0,0,8,8"><ConnectionPanel>{}</ConnectionPanel></Item>
          <Item ID="5" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
          <Item ID="6" name="" identifier="holder" rect="-200,-400,40,40"/>
          <Item ID="7" name="" identifier="holder" rect="200,-400,40,40"/>
        </Submarine>"#,
        end(0),
        end(1)
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let issues = &world.submarines[0].issues;
    assert!(issues.is_empty(), "{issues:?}");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

fn run(sim: &mut Simulation, seconds: f32) {
    for _ in 0..(seconds * 60.0) as u32 {
        sim.tick();
    }
}

fn output(sim: &Simulation) -> f32 {
    let all = sim.snapshot().reactors;
    all.iter().find(|r| r.id == CORE).expect("a reactor").output
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    let all = sim.item_draw_states();
    all.iter()
        .find(|i| i.id == id)
        .expect("an item")
        .condition
        .0
}

#[test]
fn on_automatic_it_feeds_the_grid() {
    let mut sim = build(r#"PowerOn="true" AutoTemp="true""#, 500_000);
    assert!(sim.singularities().is_empty());
    run(&mut sim, 60.0);
    let all = sim.singularities();
    assert_eq!(all.len(), 1);
    let s = &all[0];
    assert!(s.held && s.strength > 0.3, "{s:?}");
    let out = output(&sim);
    assert!((2700.0..3300.0).contains(&out), "{out} kW");
    // In its place: the centre and the offset at the reactor's scale.
    let d = [s.position[0] - 52.0, s.position[1] - 35.0];
    assert!(d[0].abs() < 1.5 && d[1].abs() < 1.5, "{:?}", s.position);
    assert!((s.scale - (0.1 + 0.2 * s.strength)).abs() < 1e-3);
    let r = sim.reactor(CORE).expect("a reactor");
    let own = r.singular.as_deref().expect("it is one");
    assert!(own.instability < 0.8 && !own.is_escaping(), "{own:?}");
    assert_eq!(own.most, 100.0);
    assert!(HOLDERS.iter().all(|h| condition(&sim, *h) == 100.0));
    let (links, _) = sim.changed_links(CORE).expect("a new link");
    assert_eq!(links, [HOLDERS[0], HOLDERS[1], s.item]);
    // The fuel is used.
    assert!(condition(&sim, EntityId(3)) < 100.0);
}

#[test]
fn dry_stabilizers_break_and_it_gets_away() {
    let mut sim = build(r#"PowerOn="true""#, 0);
    sim.reactor_mut(CORE)
        .expect("a reactor")
        .set_target_containment(80.0);
    run(&mut sim, 5.0);
    let left = condition(&sim, HOLDERS[0]);
    assert!((50.0..70.0).contains(&left), "{left}");
    // The worse they are, the less they are asked to hold.
    run(&mut sim, 40.0);
    assert_eq!(condition(&sim, HOLDERS[0]), 0.0);
    let mut r = sim.reactor_mut(CORE).expect("one");
    assert_eq!(r.target_containment(), 0.0);
    r.target_fission_rate = 60.0;
    let mut waited = 0;
    while condition(&sim, CORE) > 0.0 {
        run(&mut sim, 0.5);
        waited += 1;
        assert!(waited < 60, "it holds: {:?}", sim.reactor(CORE));
    }
    let r = sim.reactor(CORE).expect("one");
    assert!(!r.power_on && r.singular.as_deref().expect("one").held.is_none());
    assert_eq!(condition(&sim, EntityId(3)), 0.0, "the fuel is gone, too");
    let s = sim.singularities().remove(0);
    assert!(!s.held && s.strength > 0.3, "{s:?}");
    run(&mut sim, 1.0);
    let now = sim.singularities().remove(0);
    assert!(now.position != s.position && now.strength < s.strength);
    // It fades away.
    run(&mut sim, 12.0);
    assert!(sim.singularities().is_empty());
}

#[test]
fn before_the_round_it_works_without_one() {
    let mut sim = build(r#"PowerOn="true" AutoTemp="true""#, 500_000);
    sim.tick();
    assert_eq!(sim.power_up_reactors(), 1);
    assert!(sim.singularities().is_empty());
    let r = sim.reactor(CORE).expect("one");
    assert!(r.generated().expect("it is one") > 2000.0, "{r:?}");
    run(&mut sim, 5.0);
    assert_eq!(sim.singularities().len(), 1);
}
