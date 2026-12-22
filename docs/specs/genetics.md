# Genetics (behaviour spec)

Target: game version 1.15.40.0. Alien genes: researching unidentified material, combining and
refining it in the research station, tainted genes, the gene splicer, what an active gene does
to its wearer, taking it out again, names and tooltips, the station's button and info texts,
saving. Written in our own words; no code copied.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `V/` =
`Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/Items/Components/GeneticMaterial.cs`, `C/Items/Components/GeneticMaterial.cs`,
  `V/Items/Components/GeneticMaterial.cs`
- `S/Items/Components/Machines/Deconstructor.cs`, `C/Items/Components/Machines/Deconstructor.cs`
- `S/Items/Components/ItemContainer.cs` (auto-injection, combining refused),
  `S/Items/Components/ItemComponent.cs` (degree of success), `S/Items/ItemPrefab.cs` (names)
- `S/Characters/Character.cs` (despawn, equipped test), `S/Items/CharacterInventory.cs` (limb
  slot test), `S/Characters/Health/Afflictions/Affliction.cs`, `…/AfflictionHusk.cs` (forced
  strength), `S/Enums.cs` (triggers, stats)
- `C/GameSession/HintManager.cs`, `C/DebugConsole.cs` (`settainted`), `S/DebugConsole.cs`
  (`fixitems` skips genes)
- Install: `Content/Items/Genetic/genetic.xml`, `Content/AfflictionsGeneticMaterial.xml`,
  `Content/Items/Jobgear/Medic/medic_talent_items.xml` (advanced gene splicer),
  `Content/Talents/Doctor/TalentsDoctor.xml`, `Content/Texts/English/EnglishVanilla.xml`

Related specs: `fabricators.md` §4, §9 (the station is a `Deconstructor` in simultaneous
mode), `item-containers.md` §5.3, §7.2, `afflictions.md`, `character-health.md`,
`status-effects.md` §3.2, `inventory-hud.md` (tooltips), `talents/`, `hints.md`.

---

## 1. Content

- **Research station** `op_researchterminal` (tag `geneticresearchstation`): a deconstructor
  with `deconstructitemssimultaneously`, two input slots, three output slots, no output
  preview, an info area of half the width, a loop sound while active
  (`MACHINERY_researchStationLoop.ogg`) and a power-on sound.
- **Unidentified material** `geneticmaterial_unresearched`: no gene component; its
  `<Deconstruct>` (station only) picks **one** random output of 36: each of the twelve genes
  at condition 10–20 % (weight 3), 20–40 % (weight 2) or 40–60 % (weight 1), each asking for
  `stabilozine` as the other item.
- **Twelve genes** `geneticmaterial<species>` (tag `geneticmaterial`), all variants of the
  crawler's: a `GeneticMaterial` component, a hidden container of capacity 1 for another gene
  (not accessible by hand), required skill medical 30. Their `<Deconstruct>` output (station
  only) names the gene itself and asks for `geneticmaterial` as the other item; it is never
  spawned (§3).
- **Gene splicers** `genesplicer` (one gene) and `advancedgenesplicer` (two): wearable in the
  `HealthInterface` slot, container with `autoinject`, an infinite threshold and no swapping.

| Gene | Affliction | Tooltip value at 0 % / 100 % |
|---|---|---|
| crawler | `increasedswimmingspeed` | 10 / 50 |
| mudraptor | `naturalmeleeweapon` (a husk affliction: beak) | 20 / 60 |
| moloch | `damageresistance` | 10 / 25 |
| thresher | `decreasedoxygenconsumption` | 20 / 100 |
| mantis | `increasedwalkingspeed` | 10 / 25 |
| hammerhead | `increasedmeleedamage` | 20 / 100 |
| hammerheadmatriarch | `healdamage` | 6 / 45 |
| spineling | `naturalrangedweapon` (a husk affliction: spikes) | 0 / 100 |
| husk | `husktransformimmunity` | 60 / 100 |
| mollusc | `vigorondamage` | 10 / 60 |
| skitter | `hyperactivityondamage` | 10 / 60 |
| hunter | `increasedmeleedamageondamage` | 75 / 150 |

The drawbacks are the nine afflictions of type `geneticmaterialdebuff`: `tunnelvision`,
`rigidjoints`, `hypersensitivity`, `xenobiology`, `outsideinfluence`, `glassjaw`, `decrepify`,
`musculardystrophy`, `inflamedlung`. What they do is affliction data.

## 2. The component

| Attribute | Default | Saved | Meaning |
|---|---|---|---|
| `nameidentifier` | – | no (prefab) | full text key of the species name (§6) |
| `effect` | – | yes | identifier or type of the gene's affliction |
| `taintedeffect` | `geneticmaterialdebuff` | yes | identifier or type of the drawback |
| `tainted` | false | yes | |
| `settaintedondeath` | false (vanilla true) | yes | §5.3 |
| `canbeuntainted` | false (vanilla true) | yes | §3.4 |
| `selectedtaintedeffect` | – | yes | identifier of the drawback that was drawn |
| `conditionincreaseoncombinemin`, `…max` | 0 | no | random bonus of either process |
| `conditionincreaseonlowqualitycombine` | 3 | no | refining bonus when the worse gene is at 0 |
| `conditionincreaseonhighqualitycombine` | 25 | no | the same at 80 or more |
| `tooltipvaluemin`, `tooltipvaluemax` | 0 | no | §6 |

- The condition of a gene is its **quality**.
- When the component is created, the affliction is drawn uniformly (unsynced) among the
  prefabs whose identifier or type is `effect`; no match → the gene has no effect.
- Setting `tainted` to true draws a drawback the same way from `taintedeffect` (also when it
  was already true; unsynced). Setting it to false forgets the drawback and, while the gene is
  active on somebody, sets the strength of the gene's **own** affliction to 0 (not the
  drawback's; kept as the original does it).
- Loading applies the saved attributes in the order of the element. The original writes
  `tainted` before `selectedtaintedeffect`, so the saved drawback replaces the drawn one.

**Combined gene**: a gene whose own container holds another gene, and also that inner gene
itself. The *types* of a gene are its prefab and, when combined, the inner gene's prefab. Two
genes *share a type* when any of their types is the same.

## 3. Combining and refining

### 3.1 Which of the two

| First | Second | Share a type | Result |
|---|---|---|---|
| combined | combined | any | none |
| single | single | yes / no | **refined** / **combined** |
| one of them combined | | yes / no | **refined** / none |

### 3.2 In the station

`fabricators.md` §4.6 step 3.4: when an input item's output asks for another item and both are
genes, the first processed gene (*this*) takes the other one (*other*) in, with the station's
user:

- **refined**: the other gene leaves the input and the item §3.3 names is removed from the
  world;
- refined or combined: the talent triggers `OnGeneticMaterialCombinedOrRefined` (user) and
  `OnCrewGeneticMaterialCombinedOrRefined` (friendly crew of the user, without object);
- always: nothing is spawned, and *this* goes to the output slots with its new condition.

Without a match in the table both genes go to the output unchanged. A gene is never put into
another one by hand or by combining items in an inventory (`item-containers.md` §5.3 step 4),
and output placement does not put items into a gene (`fabricators.md` §4.7).

**Research** is the ordinary path: the random gene is spawned in the output, the stabilozine is
removed, and the two triggers fire as well (they fire for every other item used up by such an
output). The stabilozine may lie in either slot: processed first, it has no output for the
station and moves to the output slots, from where it is still taken.

### 3.3 Refining

With `q1`, `q2` the conditions, `p` = either gene is at full condition (tested before), `r` = a
random number in [min, max) of the two combine attributes (always drawn first, unsynced), `t` =
the user's stat `GeneticMaterialRefineBonus` (0 without a user):

    bonus = lerp(low, high, clamp(min(q1, q2) / 80, 0, 1)) + r + t
    bonus = bonus / 2   when one of them is combined
    quality = max(q1, q2) + bonus

When *this* is single and *other* is combined, the types change places first, so that the gene
keeps both:
- *this* has the prefab of *other*'s outer gene: the inner gene moves into *this*; *other* is
  removed;
- else (it matches the inner gene): *other* moves into *this* without its inner gene, and the
  inner gene is the one that is removed.

Then the condition of *this*, and of its inner gene when it is combined now, becomes the quality
(bounded by the maximum condition).

### 3.4 Combining

    quality = (q1 + q2) / 2 + r + t

for both genes; then *other* is put into *this*.

### 3.5 Taint

After either process: with `canbeuntainted` and `p`, the taint is removed from *this* and from
the inner gene. Otherwise a number in [0, 1) is drawn (unsynced); *this* becomes tainted when the
probability is at least that number. A miss leaves an old taint in place.

- Refining: `0.99 × max(q1, q2) / 100` (with the conditions **after** the change of §3.3, the
  other gene's too when it was moved in and changed) `× lerp(1, 0.25, dos)`, clamped to [0, 1];
  `dos` = (mean of skill − required + 100) / 200, not clamped. Medical 30 → dos 0.5.
- Combining: 1 − the user's stat `GeneticMaterialTaintedProbabilityReductionOnCombine`,
  clamped. So it always taints without the talent.
- Without a user both are 1.

Talents: `genesplicer` gives `GeneticMaterialRefineBonus` 10, `geneticgenious` gives the
reduction of 0.99.

## 4. The splicer: gene in, gene active

A splicer in the health interface slot equips its genes through auto-injection
(`item-containers.md` §7.2: at most once per second, living owner, item equipped). Equip
does the following to a gene; a gene that already has a wearer stays as it is:

1. The gene becomes active.
2. With an affliction: the wearer is remembered; the component's `OnWearing` effects run once
   (dt 1.0; vanilla: gore sounds and blood); the affliction is applied without a limb with the
   strength of §4.1, and then its strength is **forced** to that value, past resistances, past the
   maximum added at once, and past the limit of husk afflictions (`character-health.md`).
3. Tainted, with a drawback: the same for the drawback (no `OnWearing` effects).
4. The genes inside it are equipped too (their own `OnWearing` effects run as well).

### 4.1 Strength

The sum over all **active** genes the wearer carries (inventory with everything inside, order
irrelevant) that have the same affliction: condition ÷ maximum condition × the affliction's
maximum strength. The same for drawbacks. Two crawler genes at 50 % in an advanced splicer
make 100.

A change of the condition of a gene that is in place changes nothing until some gene is equipped
or removed.

## 5. Gene out

### 5.1 Every tick while the gene is active and has a wearer

1. §5.3.
2. It stays in place while the gene itself is equipped, or its outermost container is equipped
   by the wearer **and** in a `HealthInterface` slot. Otherwise it is removed:
   1. The gene is deactivated (§5.2), and so is every other active gene lying directly in the
      same outermost container — else the damage below would set off their effects.
   2. The **item's** `OnSevered` effects run on the former wearer (dt 1.0; vanilla: gore
      sounds, blood, 10 organ damage, 0.5 s stun). Inner genes and the other genes of the
      container run none.

Taking the splicer off therefore hurts once, not once per gene; the genes stay usable. (A gene
removed by hand from an advanced splicer has no container any more: the others stay.)

### 5.2 Deactivation

The gene becomes inactive; the strengths of its affliction and of its drawback on the wearer are
set to §4.1 again (without this gene: usually 0, which removes the affliction and, for the
beak and the spikes, the appendage); its inner gene is deactivated the same way; the wearer is
forgotten.

### 5.3 Death

A gene with `settaintedondeath` that is not tainted yet becomes tainted (§2) when its wearer is
dead, for any cause but "disconnected". Nothing is applied to the body. So genes taken from a
corpse are always tainted. A dead owner is not injected (§4).

### 5.4 Despawn

When a corpse is replaced by its item container (`creatures.rs`, `character-health.md`), the
`OnSevered` effects of **every** gene in the inventory, inner ones included, run on it before
the items are moved.

## 6. Names and tooltips

- **Name of the prefab**: `entityname.<nameidentifier of the item>` with `[type]` replaced by
  the text of the component's `nameidentifier` (the raw key when there is no such text). "Genetic
  Material (Crawler)".
- **Tooltip of an instance** (`inventory-hud.md`):
  - with something in its container, every occurrence of the species name in the name becomes
    "species, inner species";
  - itself or an inner gene tainted: the whole becomes `entityname.taintedgeneticmaterial` with
    `[geneticmaterialname]`;
  - with a text `entitydescription.<identifier>`: that text with `[value]` = the integer part of
    lerp(`tooltipvaluemin`, `tooltipvaluemax`, condition fraction) is the description;
  - then one line per inner gene with its description, made the same way.
  - The drawback is shown in developer mode only.
- The condition is shown in the tooltip, not as a bar on the slot (`hideconditionbar`).

## 7. Texts of the station

`fabricators.md` §9.4 decides which pair of item and output counts. A gene changes the texts
only when there are exactly two items in the input and the other one is a gene:

| §3.1 | Button | Info |
|---|---|---|
| refined | `researchstation.refine` | `researchstation.refine.infotext`, `[taintedprobability]` = integer part of §3.5's refining probability × 100, with the present conditions and the controlled character |
| combined | `researchstation.combine` | `researchstation.combine.infotext` |
| none | (as it is) | `researchstation.novalidcombination` |

A pair of genes that cannot be put together is no available output (§9.4 step 3), so the
"none" row is reached in step 5, where the button keeps `researchstation.invalidinput`. The
button stays usable and moves the items to the output.

## 8. Saving

- The component's saved attributes (§2) in this order: `effect`, `taintedeffect`, `tainted`,
  `settaintedondeath`, `canbeuntainted`, `selectedtaintedeffect` (the generic component
  attributes around them: `sub-editor/06-saving.md`). The inner gene is an ordinary contained
  item.
- That a gene is active is not saved. After loading, the splicer equips it again within a
  second, sounds included. The character's own save has the affliction as well; its strength is
  forced to the same value.

## 9. Sounds

Station: loop (range 1000, volume by relative voltage) and power-on sound of the item. Gene in:
one of `Gore1–3.ogg` (range 500) by `OnWearing`. Gene out: the same by `OnSevered`. Genes and
splicers have impact sounds. No sound of its own for combining or refining.

## 10. Hints and console

- `geneticmaterial.useinstructions` (`hints.md`); `geneticmaterial.onrefiningorcombining` when
  the controlled character starts a deconstructor whose input holds nothing but genes.
- `settainted [false]`: sets the taint of the item under the cursor.
- `fixitems` leaves genes alone (their condition is their quality).

## 11. Network

Server event of the component: bool tainted, then u32: the hashed identifier of the drawback
when tainted, else of the affliction. Sent when a gene is equipped (once for the affliction, once
for the drawback), when the taint is set, and when a character's inventory is loaded. Clients never
set a taint themselves.

## 12. Random numbers

All draws are from the unsynced stream (`random.md` §3.1), in this order: component created:
integer (affliction); taint set or loaded: integer (drawback); combining or refining: float (`r`),
then a float for the taint unless the taint is removed, then an integer when it hits.

## Decisions

- A gene whose affliction is not in the content does nothing; Abyssal says so once in the log.

## Test plan

Unit tests (own fixtures: two gene prefabs, a splicer, a station): the table of §3.1; the
qualities of §3.3 and §3.4 with each arrangement of outer and inner gene; probabilities of
§3.5 for skills 0, 30 and 100, with and without a user; equip and removal: strengths, sums,
inner genes, organ damage once; death taints; saved attributes read back, a saved drawback kept.
Install tests: every vanilla gene researched, spliced in and seen in the character's
afflictions, stats and appendages; a tainted one; the two talents; the texts of the station.

## UNVERIFIED

- Whether the beak and the spikes appear at once at any strength (running game: splice in a
  mudraptor gene of 10 %).

## Implementation status (Abyssal)

Implemented 2026-12-22 for single player: `crates/abyssal-content/src/prefabs/genetics.rs` (§1),
`crates/abyssal-sim/src/sim/genetics.rs` (§2–§5), `sim/fabricators/run.rs` (the station, §3),
`sim/inventory/ecs.rs` (`autoinject`, §4), `sim/live_save.rs` (§8), `crates/abyssal/src/view/inventory.rs`
(§6), `view/machines.rs` (§7), `view/hints.rs` and `view/console.rs` (§10). Not done: the network (§11).
