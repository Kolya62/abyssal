// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Status effects on hand-written submarines (`docs/specs/status-effects.md`
//! §18 tests 5, 8–12, 15 and the worked examples of §16 in miniature).

use std::path::{Path, PathBuf};

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::effects::{HookKind, Target, Value};
use abyssal_sim::sim::{EntityIndex, ItemCondition};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="drainer" tags="machine"><Sprite texture="d.png" sourcerect="0,0,10,10"/>
    <ItemComponent isactive="true">
      <StatusEffect type="OnActive" target="This" Condition="-6.0"/>
    </ItemComponent>
  </Item>
  <Item identifier="ticker"><Sprite texture="t.png" sourcerect="0,0,10,10"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" interval="0.2" disabledeltatime="true" Condition="-1"/>
    </ItemComponent>
  </Item>
  <Item identifier="welder"><Sprite texture="w.png" sourcerect="0,0,10,10"/>
    <ItemContainer capacity="2" hideitems="true"><Containable items="tank,rock"/></ItemContainer>
    <ItemComponent>
      <StatusEffect type="Always" target="Contained" targets="tank" Condition="-60.0"/>
      <StatusEffect type="Always" target="This" targets="tank" Condition="-60.0"/>
    </ItemComponent>
  </Item>
  <Item identifier="tank" tags="tank"><Sprite texture="k.png" sourcerect="0,0,4,4"/></Item>
  <Item identifier="rock" tags="smallitem"><Sprite texture="r.png" sourcerect="0,0,4,4"/></Item>
  <Item identifier="burner"><Sprite texture="b.png" sourcerect="0,0,10,10"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" duration="1" stackable="false" statuseffecttags="onfire" Condition="-50"/>
      <StatusEffect type="OnBroken" target="This" delay="1" stackable="false">
        <Conditional HasStatusTag="onfire"/>
        <Explosion range="100"/>
      </StatusEffect>
    </ItemComponent>
  </Item>
  <Item identifier="breaker"><Sprite texture="b.png" sourcerect="0,0,10,10"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" Condition="-200"/>
      <StatusEffect type="OnBroken" target="This" delay="1" stackable="false">
        <Conditional HasStatusTag="onfire"/>
        <Explosion range="100"/>
      </StatusEffect>
      <StatusEffect type="OnBroken" target="This">
        <SpawnItem identifier="rock" spawnposition="This"/>
      </StatusEffect>
    </ItemComponent>
  </Item>
  <Item identifier="wet" ><Sprite texture="x.png" sourcerect="0,0,10,10"/>
    <ItemComponent>
      <StatusEffect type="InWater" target="This" Condition="-60"/>
      <StatusEffect type="NotInWater" target="This" Condition="-30"/>
    </ItemComponent>
  </Item>
  <Item identifier="badspawn"><Sprite texture="x.png" sourcerect="0,0,10,10"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" oneshot="true" Condition="-1" disabledeltatime="true">
        <SpawnItem identifier="rock" mincount="3" maxcount="1"/>
      </StatusEffect>
    </ItemComponent>
  </Item>
  <Item identifier="tagger"><Sprite texture="x.png" sourcerect="0,0,10,10"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" oneshot="true"><AddTag tag="marked"/></StatusEffect>
      <StatusEffect type="Always" target="This" indestructible="true"/>
    </ItemComponent>
  </Item>
  <Item identifier="spiller"><Sprite texture="x.png" sourcerect="0,0,10,10"/>
    <ItemContainer capacity="2" hideitems="true"><Containable items="rock,jumper"/></ItemContainer>
    <ItemComponent>
      <StatusEffect type="Always" target="This" delay="0.5" oneshot="true"><DropContainedItems/></StatusEffect>
    </ItemComponent>
  </Item>
  <Item identifier="jumper"><Sprite texture="x.png" sourcerect="0,0,4,4"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" oneshot="true"><DropItem/></StatusEffect>
    </ItemComponent>
  </Item>
  <Item identifier="hider"><Sprite texture="x.png" sourcerect="0,0,10,10"/>
    <aitarget maxsoundrange="9000" maxsightrange="9000" staticsight="true"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" indetectable="true"/>
    </ItemComponent>
  </Item>
  <Item identifier="decoy"><Sprite texture="x.png" sourcerect="0,0,10,10"/>
    <aitarget maxsoundrange="9000" maxsightrange="9000"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" SoundRange="6000" setvalue="true"/>
    </ItemComponent>
  </Item>
  <Item identifier="airer"><Sprite texture="x.png" sourcerect="0,0,10,10"/>
    <ItemComponent>
      <StatusEffect type="Always" target="Hull" oxygen="-1000"/>
    </ItemComponent>
  </Item>
  <Item identifier="gated"><Sprite texture="x.png" sourcerect="0,0,10,10"/>
    <ItemComponent>
      <StatusEffect type="Always" target="This" Condition="-60" comparison="And">
        <Conditional condition="gt 50"/>
        <Conditional hastag="neq machine"/>
      </StatusEffect>
    </ItemComponent>
  </Item>
</Items>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

fn sim(body: &str) -> Simulation {
    let prefabs = map_prefabs();
    let xml = format!(
        r#"<Submarine name="Fx" gameversion="1.15.40.0"><Hull ID="1" rect="-500,500,1000,1000" water="{}"/>{body}</Submarine>"#,
        if body.contains("WATER") { 900_000 } else { 0 }
    );
    let doc = Document::parse(&xml.replace("WATER", "")).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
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

fn entity(sim: &Simulation, id: u16) -> bevy_ecs::entity::Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(EntityId(id))
        .expect("entity")
}

/// OnActive of an active generic component: −6/s for one second.
#[test]
fn on_active_per_second() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="drainer" rect="0,0,10,10"/>"#);
    for _ in 0..60 {
        s.tick();
    }
    assert!(
        (condition(&s, 2) - 94.0).abs() < 1e-3,
        "{}",
        condition(&s, 2)
    );
}

/// §5.5: an interval of 0.2 s fires every 13 ticks (f32 countdown).
#[test]
fn interval_fires_every_thirteen_ticks() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="ticker" rect="0,0,10,10"/>"#);
    let mut fired = Vec::new();
    let mut last = condition(&s, 2);
    for t in 0..40 {
        s.tick();
        let now = condition(&s, 2);
        if now < last {
            fired.push(t);
        }
        last = now;
    }
    assert_eq!(fired, [0, 13, 26, 39]);
}

/// §4.1: Contained with an identifier filter reaches only the tank;
/// identifiers with This never run.
#[test]
fn contained_targets_and_identifier_rules() {
    let mut s = sim(
        r#"<Item ID="2" name="" identifier="welder" rect="0,0,10,10"><ItemContainer contained="3,4"/></Item>
           <Item ID="3" name="" identifier="tank" rect="0,0,4,4"/>
           <Item ID="4" name="" identifier="rock" rect="0,0,4,4"/>"#,
    );
    for _ in 0..60 {
        s.tick();
    }
    assert!(
        (condition(&s, 3) - 40.0).abs() < 1e-2,
        "{}",
        condition(&s, 3)
    );
    assert_eq!(condition(&s, 4), 100.0, "the rock is not listed");
    assert_eq!(condition(&s, 2), 100.0, "identifiers + This never runs");
}

/// §16.3: the non-stackable duration entry is refreshed (one entry), it
/// drains the item, the break queues a delayed effect whose HasStatusTag
/// condition sees the entry, and the explosion follows one second later.
#[test]
fn burning_tank_explodes_after_the_delay() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="burner" rect="0,0,10,10"/>"#);
    let mut broke = None;
    let mut exploded = None;
    for t in 0..400 {
        s.tick();
        let lists = s.effect_lists().expect("lists");
        assert!(lists.duration.len() <= 1, "non-stackable refresh");
        if broke.is_none() && condition(&s, 2) <= 0.0 {
            broke = Some(t);
        }
        if exploded.is_none()
            && s.effect_hooks()
                .iter()
                .any(|h| matches!(h.kind, HookKind::Explosion(0)))
        {
            exploded = Some(t);
        }
    }
    let (b, x) = (broke.expect("broke"), exploded.expect("exploded"));
    assert!((119..=124).contains(&b), "breaks after ~2 s: {b}");
    assert!((60..=62).contains(&(x - b)), "1 s delay: {b} → {x}");
}

/// Without the status tag the delayed OnBroken effect is not queued; the
/// other OnBroken effect spawns.
#[test]
fn breaking_without_fire_does_not_explode() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="breaker" rect="0,0,10,10"/>"#);
    let mut spawned = 0;
    for _ in 0..200 {
        s.tick();
        assert!(
            !s.effect_hooks()
                .iter()
                .any(|h| matches!(h.kind, HookKind::Explosion(_)))
        );
        spawned += s
            .effect_hooks()
            .iter()
            .filter(|h| matches!(h.kind, HookKind::SpawnItem { count: 1, .. }))
            .count();
    }
    assert_eq!(condition(&s, 2), 0.0);
    assert_eq!(
        spawned,
        1,
        "OnBroken runs once on the crossing: {spawned} {:?}",
        s.effect_hooks()
    );
    assert!(s.effect_lists().expect("lists").delayed.is_empty());
}

/// InWater / NotInWater by the hull's water level.
#[test]
fn water_effects() {
    let mut dry = sim(r#"<Item ID="2" name="" identifier="wet" rect="0,0,10,10"/>"#);
    let mut wet = sim(r#"<Item ID="2" name="" identifier="wet" rect="0,0,10,10"/>WATER"#);
    for _ in 0..60 {
        dry.tick();
        wet.tick();
    }
    assert!(
        (condition(&dry, 2) - 70.0).abs() < 1e-2,
        "{}",
        condition(&dry, 2)
    );
    assert!(
        (condition(&wet, 2) - 40.0).abs() < 1e-2,
        "{}",
        condition(&wet, 2)
    );
}

/// Decision D1: a broken count range aborts the application before the
/// one-shot flag is set, so the effect runs again every tick; no spawn.
#[test]
fn broken_spawn_counts_abort_the_application() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="badspawn" rect="0,0,10,10"/>"#);
    for _ in 0..5 {
        s.tick();
        assert!(
            !s.effect_hooks()
                .iter()
                .any(|h| matches!(h.kind, HookKind::SpawnItem { .. }))
        );
    }
    assert_eq!(condition(&s, 2), 95.0);
}

/// One-shot tags, bag properties, hull oxygen.
#[test]
fn tags_bags_and_hulls() {
    let mut s = sim(
        r#"<Item ID="2" name="" identifier="tagger" rect="0,0,10,10"/>
           <Item ID="3" name="" identifier="airer" rect="0,0,10,10"/>"#,
    );
    let hull = entity(&s, 1);
    let before = match s.effect_property(Target::Hull(hull), "oxygen") {
        Some(Value::Float(v)) => v,
        other => panic!("{other:?}"),
    };
    for _ in 0..60 {
        s.tick();
    }
    let e = entity(&s, 2);
    assert_eq!(
        s.effect_property(Target::Item(e), "indestructible"),
        Some(Value::Bool(true))
    );
    match s.effect_property(Target::Item(e), "tags") {
        Some(Value::Text(t)) => assert_eq!(t, "marked"),
        other => panic!("{other:?}"),
    }
    let after = match s.effect_property(Target::Hull(hull), "oxygen") {
        Some(Value::Float(v)) => v,
        other => panic!("{other:?}"),
    };
    assert!(after < before - 900.0, "{before} → {after}");
}

/// Conditionals combined with And: the condition gate and the tag test.
#[test]
fn conditionals_gate_effects() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="gated" rect="0,0,10,10"/>"#);
    for _ in 0..120 {
        s.tick();
    }
    // −60/s until the condition is no longer above 50.
    let c = condition(&s, 2);
    assert!((49.0..=50.0).contains(&c), "{c}");
}

// ---- characters ----

struct MemFs(Vec<(String, String)>);

impl CharacterFs for MemFs {
    fn resolve(&self, _package: usize, raw: &str) -> Option<PathBuf> {
        let wanted = format!("/{}", raw.replace('\\', "/").trim_end_matches('/')).to_lowercase();
        for (path, _) in &self.0 {
            let lower = path.to_lowercase();
            if lower == wanted {
                return Some(PathBuf::from(path));
            }
            if lower.starts_with(&format!("{wanted}/")) {
                return Some(PathBuf::from(&path[..wanted.len()]));
            }
        }
        None
    }
    fn list_files(&self, dir: &Path) -> Vec<PathBuf> {
        self.0
            .iter()
            .map(|(p, _)| PathBuf::from(p))
            .filter(|p| p.parent() == Some(dir))
            .collect()
    }
    fn load(&self, path: &Path) -> Result<Document, String> {
        let text = self
            .0
            .iter()
            .find(|(p, _)| Path::new(p) == path)
            .map(|(_, c)| c)
            .ok_or_else(|| format!("{} not found", path.display()))?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const SLOWPOKE: &str = r#"<Character SpeciesName="Slowpoke" humanoid="true">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
  <StatusEffect type="Always" target="This" speedmultiplier="0.5" setvalue="true"/>
  <StatusEffect type="Always" target="This" speedmultiplier="1.3" setvalue="true"/>
</Character>"#;

const RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="40" impacttolerance="8" mainlimb="Torso">
  <collider radius="20" height="60"/>
  <limb id="0" type="Torso" radius="15" height="40"/>
  <limb id="1" type="Head" radius="12"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-10" lowerlimit="-30" upperlimit="60"/>
</Ragdoll>"#;

const WALK: &str = r#"<SlowpokeWalk animationtype="Walk" movementspeed="1" headposition="1.0" torsoposition="0.8"/>"#;

fn characters() -> CharacterPrefabs {
    characters_of(SLOWPOKE)
}

/// The species `Slowpoke` with this main file.
fn characters_of(main: &str) -> CharacterPrefabs {
    let files = [
        ("/Content/Characters/Slowpoke/Slowpoke.xml", main),
        (
            "/Content/Characters/Slowpoke/Ragdolls/SlowpokeDefaultRagdoll.xml",
            RAGDOLL,
        ),
        (
            "/Content/Characters/Slowpoke/Animations/SlowpokeWalk.xml",
            WALK,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| ((*p).to_owned(), (*c).to_owned()))
            .collect(),
    );
    let doc: &'static Document = Box::leak(Box::new(Document::parse(main).expect("character")));
    let list = [CharacterFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        file: files[0].0.trim_start_matches('/').to_owned(),
        path: PathBuf::from(files[0].0),
        vanilla: true,
    }];
    let prefabs = CharacterPrefabs::build(&list, &fs);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// §6.5: SpeedMultiplier writes stack (0.5 and 1.3 → 0.8) and resolve at
/// the movement update.
#[test]
fn character_speed_multipliers_stack() {
    let mut s = sim("");
    let chars = characters();
    let id = s
        .spawn_character(&chars, "Slowpoke", [0.0, 0.0])
        .expect("spawns");
    for _ in 0..3 {
        s.tick();
    }
    let e = s
        .world()
        .resource::<EntityIndex>()
        .get(id)
        .expect("character");
    match s.effect_property(Target::Character(e), "speedmultiplier") {
        Some(Value::Float(v)) => assert!((v - 0.8).abs() < 1e-5, "{v}"),
        other => panic!("{other:?}"),
    }
}

/// `ai-core.md` §4.7.3 (audit N26): an effect that sets the sound range makes
/// the item heard by monsters.
#[test]
fn effects_set_the_sound_range() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="decoy" rect="0,0,10,10"/>"#);
    for _ in 0..3 {
        s.tick();
    }
    let t = s.ai_target(EntityId(2)).expect("AI target");
    assert!(t.sound > 5000.0 && t.sound <= 6000.0, "{}", t.sound);
}

/// §11.4: `<DropItem>` leaves its container at once, `<DropContainedItems>`
/// lets out the rest later.
#[test]
fn effects_drop_items() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="spiller" rect="0,0,10,10"/>"#);
    let holder = EntityId(2);
    let rock = s.spawn_item_in_container(holder, 0, "rock").expect("rock");
    let jumper = s
        .spawn_item_in_container(holder, 0, "jumper")
        .expect("jumper");
    let inside = |s: &Simulation, i| s.inventories().is_some_and(|v| v.parent(i).is_some());
    assert!(inside(&s, rock) && inside(&s, jumper));
    for _ in 0..5 {
        s.tick();
    }
    assert!(inside(&s, rock) && !inside(&s, jumper));
    for _ in 0..60 {
        s.tick();
    }
    assert!(!inside(&s, rock));
}

/// `ai-core.md` §4.5: an effect hides an item from every AI.
#[test]
fn effects_make_indetectable() {
    let mut s = sim(r#"<Item ID="2" name="" identifier="hider" rect="0,0,10,10"/>"#);
    for _ in 0..3 {
        s.tick();
    }
    let t = s.ai_target(EntityId(2)).expect("AI target");
    assert!(t.is_indetectable(), "{t:?}");
}

/// §11.5: a hidden limb comes back after its time; §11.4: a removed
/// character is gone.
#[test]
fn effects_hide_limbs_and_remove_characters() {
    let main = r#"<Character SpeciesName="Slowpoke" humanoid="true">
      <health vitality="100"/>
      <ragdolls folder="default"/>
      <animations folder="default"/>
      <StatusEffect type="Always" target="This,Limb" targetlimbs="Head" oneshot="true"><HideLimb duration="0.5"/></StatusEffect>
      <StatusEffect type="Always" target="This" delay="2" oneshot="true"><RemoveCharacter/></StatusEffect>
    </Character>"#;
    let mut s = sim("");
    let chars = characters_of(main);
    let id = s
        .spawn_character(&chars, "Slowpoke", [0.0, 0.0])
        .expect("spawns");
    let hidden = |s: &Simulation| {
        s.character(id).map(|(_, rd)| {
            let hidden = rd.limbs.iter().enumerate().filter(|(_, l)| l.hidden);
            hidden.map(|(i, _)| i).collect::<Vec<_>>()
        })
    };
    for _ in 0..5 {
        s.tick();
    }
    assert_eq!(hidden(&s), Some(vec![1]));
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!(hidden(&s), Some(Vec::new()));
    for _ in 0..90 {
        s.tick();
    }
    assert_eq!(hidden(&s), None, "removed");
}

/// §11.6: `<ForceSay>` makes a character speak the text, once.
#[test]
fn effects_make_characters_speak() {
    let main = r#"<Character SpeciesName="Slowpoke" humanoid="true" canspeak="true">
      <health vitality="100"/>
      <ragdolls folder="default"/>
      <animations folder="default"/>
      <StatusEffect type="Always" target="This" oneshot="true"><ForceSay message="Bonk!"/></StatusEffect>
    </Character>"#;
    let mut s = sim("");
    let crew = std::sync::Arc::new(abyssal_content::jobs::CrewContent::default());
    s.set_crew_content(crew, false, false);
    let chars = characters_of(main);
    let id = s
        .spawn_character(&chars, "Slowpoke", [0.0, 0.0])
        .expect("spawns");
    s.set_controlled(Some(id));
    let mut said = Vec::new();
    for _ in 0..60 {
        s.tick();
        said.extend(s.take_chat_events());
    }
    let lines: Vec<String> = said.iter().map(|e| format!("{e:?}")).collect();
    let count = lines.iter().filter(|l| l.contains("Bonk!")).count();
    assert!(count >= 1, "{lines:?}");
}
