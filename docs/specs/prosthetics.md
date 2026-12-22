# Amputation and prostheses (behaviour spec)

Status: spec for implementation. Game version 1.15.40.0, reference commit 0ff1b79.

Scope: how a character loses limbs (which limbs, by which routes, with which data-driven
rules), what a lost limb changes, surgical amputation with the bone saw, what a prosthesis is
mechanically, how it is fitted and removed, swappable tool prostheses (vanilla bike-horn arm,
Home & Harbor DLC tool and weapon arms), how all this is drawn, sounded, saved and synced, and
the content/campaign hooks. This spec is the **owner of the prosthesis rules** and of the
**severance attempt** rule set (§2.1); the joint-severing mechanics themselves stay in
`ragdoll.md` §9.5.

Not here (linked): joint severing mechanics, impulses and the severed limb state
(`ragdoll.md` §3.4, §9.5); attack/explosion damage maths (`attacks-and-explosions.md`);
affliction maths, limb health, vitality (`afflictions.md`, `character-health.md`); the
treatment pipeline (`medical-treatment.md`); the health window and its prosthesis panel
layout (`character-hud.md` §7), inventory slots, put/equip/unequip (`inventory.md`), slot
drawing and quick actions (`inventory-hud.md`); wearable sprite drawing (`character-rendering.md`
§5); stat values (`character-info.md` §4.5, §4.7); status-effect targeting (`status-effects.md`);
movement penalties (`animation.md` §4.2, §6); AI (`ai-core.md`, `ai-objectives.md`,
`ai-enemy.md`); sound playback (`world-audio.md`).

Prefixes: `S/` = `Barotrauma/BarotraumaShared/SharedSource`, `C/` =
`Barotrauma/BarotraumaClient/ClientSource`, `V/` = `Barotrauma/BarotraumaServer/ServerSource`,
`D/` = `DLC/Home & Harbor/SharedSource` (public DLC source in the reference repository; nothing
was decompiled for this spec).

## Sources

- `S/Characters/Character.cs` (`TrySeverLimbJointsByDamage`, `TrySeverLimbJoints`, the attack
  route call, `Revive` joint restoration, load order health → inventory, prosthetic-first item
  loading, `OnWearablesChanged`)
- `S/Characters/Limb.cs` (`LimbJoint.IsSevered` setter, `Limb.IsSevered` setter, `Hidden`,
  `ReplacedByProsthesis`, `HideSprite`, `CanBeSeveredAlive`, `IsAmputable`,
  `SkipSeveredFadeOutTimer`, severed wearable changes)
- `S/Characters/Animation/Ragdoll.cs` (`SeverLimbJoint` incl. prosthesis drop,
  `GetConnectedLimbsFurtherFromMainLimb`, `GetConnectedLimbs`, `HasFunctionalLimb`,
  `HasIntactLimb`, `FunctionalHandCount`)
- `C/Characters/Animation/Ragdoll.cs` (`SeverLimbJointProjSpecific`: effects suppressed while a
  prosthesis serves the limb)
- `S/Characters/Params/Ragdoll/RagdollParams.cs` (limb and joint severance attributes),
  `S/Characters/Params/CharacterParams.cs` (`DieFromBeheading`, `AllowSeveringLegs`,
  `ApplyMovementPenalties`)
- `S/Characters/Health/CharacterHealth.cs` (save/load of `severedjoints`, limb damage of a
  severed limb, target limb of limb afflictions)
- `C/Characters/Health/CharacterHealth.cs` (prosthesis tick box, access rule, panel dimming,
  slot positions, amputation target in the health window)
- `S/Items/Components/Wearable.cs` (`prostheticslimbtypes`, equip as prosthesis, unequip,
  drop), `C/Items/Components/Wearable.cs` (only: per-side wearable note)
- `S/Items/Components/SwappableProsthetic.cs`, `C/Items/Components/SwappableProsthetic.cs`,
  `V/Items/Components/SwappableProsthetic.cs`
- `S/Items/CharacterInventory.cs` (prosthetic slot flags, intact-limb refusal, attempt to free
  hands, severed-hand slot rule), `C/Items/CharacterInventory.cs` (quick action "open
  prosthetic interface", install-sound suppression), `C/Items/Inventory.cs` (intact-limb slot
  test, tooltips, forcibly held items), `V/Items/Inventory.cs` (forcibly held items)
- `S/Items/Item.cs` (`ApplyTreatment` amputable check, `ProstheticSwappableIndex`,
  `IsInsideUnequippedProsthesis`, `CanBeUnheld`, `IsStuckInHandSlot`, drop refusal),
  `S/Items/ItemPrefab.cs` (`RequireAmputableLimb`), `S/Items/Components/Holdable/Pickable.cs`
  (`SetAllowedSlots`), `S/Items/Components/ItemComponent.cs` (`AttemptToFreeHands`, hidden
  prosthetic tools usable)
- `S/Map/Explosion.cs` (severance loop), `S/StatusEffects/StatusEffect.cs` (`<SeverLimb>`,
  severing by damage, equip spawn without limb replacement)
- `S/Networking/EntitySpawner.cs`, `S/Characters/HumanPrefab.cs`, `S/Characters/Jobs/Job.cs`
  (content spawns that may replace intact limbs)
- `S/Characters/Health/Afflictions/AfflictionHusk.cs` (husk keeps severed limbs and prostheses)
- `S/Characters/AI/AIController.cs`, `S/Characters/AI/Objectives/AIObjectiveGetItem.cs`,
  `S/Characters/AI/Objectives/AIObjectiveCombat.cs` (only: prosthesis-related branches)
- `C/Characters/CharacterNetworking.cs`, `V/Characters/CharacterNetworking.cs` (severing data)
- `C/GameSession/HintManager.cs` (`onlimbsevered`, `prostheticinterfaceopened`),
  `C/GameSession/CargoManager.cs` (equipment slots excluded from selling)
- `S/DebugConsole.cs` (`makenugget`), `S/Enums.cs` (`OnSevered`, `OnEquippedAsProsthetic`)
- `D/Outposts/OutpostDwellerManager.cs` (only: friendly access to dwellers' prostheses)
- Install data (1.15.40.0): `Content/Items/Jobgear/prosthetics.xml`,
  `Content/Afflictions.xml` (`amputation`, `amputationtrauma`),
  `Content/Characters/Human/Human.xml`, `Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml`,
  `Content/Characters/Humanhusk/Humanhusk.xml`, `Content/Items/Weapons/explosives.xml`,
  `Content/UI/style.xml` (prosthetic slot sprites), `Content/Texts/English/EnglishVanilla.xml`
  (text ids only); DLC `DLC/Home & Harbor/Content/Items/Prosthetics/Prosthetics.xml`,
  `.../Content/OutpostNpcs.xml`, `.../Content/Characters/Cyborg_*`, `.../Content/Missions.xml`,
  `.../Content/Events/OutpostEvents.xml`, `.../Content/Research/TechnologyRecipeUnlocks.xml`

---

## 1. Terms and data

### 1.1 Data attributes

Limb (`<limb>` in the ragdoll file; `character-params.md` §6):

| Attribute | Default | Meaning |
|---|---|---|
| `isamputable` | false | the limb may be removed **deliberately** (bone saw, `<SeverLimb>`); also lifts the limb-level "not while alive" block (§2.1 step 4) |
| `canbeseveredalive` | true | the limb may be cut off while the character lives (violence); see the derived predicate below |
| `minseverancedamage` | 1 | damage (after resistances) a damaging hit must reach to sever |
| `minseverancedamagebelowzerovitality` | −1 | replaces the above while vitality < 0, when ≥ 0 |
| `severedfadeouttime` | 10 s | fade time of a cut-off limb (`ragdoll.md` §3.4) |

Joint (`<joint>`):

| Attribute | Default | Meaning |
|---|---|---|
| `canbesevered` | true | the joint can break at all (dead or alive) |
| `canbeseveredalive` | true | the joint can break while the character lives, from any source |
| `severanceprobabilitymodifier` | 0 | multiplies the sever probability of **damage** while alive (0 → damage never severs it alive) |
| `breaksound` | — | damage-sound tag played on breaking (`world-audio.md` §8.5) |

Health params (`<health>`): `allowseveringlegs` (false), `diefrombeheading` (true),
`applymovementpenalties` (true).

Item prefab: `requireamputablelimb` (false; only with `useinhealthinterface`),
`useinhealthinterfaceminhandsrequired` (1).

`<Wearable>`: `prostheticslimbtypes` = comma list of limb types this wearable **replaces**
when it sits in a prosthetic slot (default empty: not a prosthesis); `slots` as for any
pickable. Child `<Sound type="OnEquippedAsProsthetic">` and status effects of types
`OnEquippedAsProsthetic` and `OnSevered` (§5.3, §5.5).

`<SwappableProsthetic>`: `forcemode` (−1 = unused), `drawactiveitem` (true); first
`<SwapSound>` child (§5.7).

Slot types (`inventory.md` §6.1): `RightHandProsthetic` 1024, `LeftHandProsthetic` 2048,
`RightLegProsthetic` 4096, `LeftLegProsthetic` 8192 = the **prosthetic slots**; with
`HealthInterface` 512 they are the **health-interface slots**. Each prosthetic slot is
tied to one limb type for UI purposes: `RightHandProsthetic` → `RightHand`, `LeftHandProsthetic`
→ `LeftHand`, `RightLegProsthetic` → `RightLeg`, `LeftLegProsthetic` → `LeftLeg`.

### 1.2 Limb state and predicates

Each limb has two flags relevant here:
- **severed**: the limb is not connected to the main limb through unsevered joints (set by
  `ragdoll.md` §9.5); a severed limb is "missing and not replaced";
- **replaced by prosthesis**: set while a fitted prosthesis serves the limb (§5.3). A replaced
  limb is **not severed**: its body and joints are back in place (§5.4).

Derived:
- **hidden** = runtime hide flag, or `hide` in the data, or replaced by prosthesis. Everything
  that skips hidden limbs therefore skips limbs under a prosthesis (status-effect `LastLimb`,
  target limb of limb afflictions `character-health.md` §7.2, fire `fire.md`, convulsions,
  enemy AI and turret target limb choice, repair-tool hits). **Sprite hiding** ignores the
  prosthesis flag: the natural limb sprite is hidden only by the prosthesis' own `hidelimb`
  sprites (`character-rendering.md` §5.7).
- **can be severed alive** (limb): false for the main limb; false for `LeftFoot`, `RightFoot`,
  `LeftLeg`, `RightLeg`, `LeftThigh`, `RightThigh`, `Legs`, `Waist` when the ragdoll can walk
  and `allowseveringlegs` is false; otherwise the `canbeseveredalive` attribute.
- **functional limb of type T**: the first non-severed limb of type T exists (a prosthetic limb
  counts). **Intact limb of type T**: a functional limb of type T that is not replaced by a
  prosthesis.
- **functional hand count**: number of non-removed, non-severed `LeftHand`/`RightHand` limbs
  (prosthetic hands count).
- **further limbs of L** (`GetConnectedLimbsFurtherFromMainLimb`): the limbs on L's side of the
  ragdoll tree, **ignoring severance**, including L: everything reachable from L without
  crossing the joint that leads from L towards the main limb. E.g. for a human forearm:
  {forearm, hand}; for a shin: {shin, foot}. Order: L first, then depth-first in joint order.

### 1.3 The human (vanilla data)

`Human.xml`: `allowseveringlegs="true"`, `diefrombeheading` default true, vitality 100, min
vitality −100. Every limb has `minseverancedamage` 30, `minseverancedamagebelowzerovitality`
10, `severedfadeouttime` 60; every joint has `canbesevered` true and `breaksound="gore"`.

| Limb (id) | health index | `canbeseveredalive` | `isamputable` |
|---|---|---|---|
| Torso (0) — main limb | 1 | false | — |
| Head (1) | 0 | false | **true** |
| RightArm (2), LeftArm (4) | 3, 2 | false | — |
| RightHand (3), LeftHand (5) | 3, 2 | true | — |
| LeftThigh (6), RightThigh (9) | 4, 5 | false | — |
| LeftLeg (7), RightLeg (10) | 4, 5 | true | **true** |
| LeftFoot (8), RightFoot (11) | 4, 5 | true | — |
| Waist (12) | 1 | false | — |
| LeftForearm (13), RightForearm (14) | 2, 3 | true | **true** |

| Joint (index) | limbs (A → B) | `canbeseveredalive` | modifier |
|---|---|---|---|
| Neck (0) | Torso → Head | true | 0 |
| Waist (1) | Torso → Waist | false | 0 |
| LeftHip (2), RightHip (4) | Waist → Thigh | false | 0 |
| RightAnkle (3), LeftAnkle (5) | Leg → Foot | false | 0 |
| LeftShoulder (6), RightShoulder (9) | Torso → Arm | true | 0 |
| LeftElbow (7), RightElbow (10) | Arm → Forearm | true | **0.1** |
| LeftWrist (8), RightWrist (11) | Forearm → Hand | false | 0 |
| RightKnee (12), LeftKnee (13) | Thigh → Leg | true | **0.1** |

Consequences (derived from §2.1 with this data):
- **Alive, by damage** (attacks, explosions, damaging status effects): only the **elbows**
  (losing forearm + hand) and **knees** (losing shin + foot), with probability × 0.1. Hands
  and feet alone cannot be cut off (wrist/ankle blocked alive); upper arms, thighs, waist,
  torso are blocked at the limb level; the neck modifier is 0.
- **Alive, deliberately** (bone saw, `<SeverLimb>` with a limb target): forearms, shins and
  the **head** (amputable). Beheading kills the human (`diefrombeheading`).
- **Dead**: every joint, by any route, with no modifier and no "alive" rules.
- **Prosthetic slots** exactly match what can be lost alive: forearm + hand (hand slots),
  shin + foot (leg slots). The head has no prosthesis.

`Humanhusk.xml` also sets `allowseveringlegs="true"` and has the same inventory slots.

---

## 2. Losing a limb

### 2.1 The severance attempt (authority only)

Input: target limb L of character C, probability p, damage d (−1 = not from damage),
allow beheading, caused by damage (bool), attacker (optional). Returns whether at least one
joint broke.

1. Multiplayer client → false (clients only apply the server's severing data, §10).
2. C in god mode → false.
3. Threshold = `minseverancedamagebelowzerovitality` of L if C's vitality < 0 and that value
   ≥ 0, else `minseverancedamage`. If d > 0 and d < threshold → false. (d ≤ 0 skips the test:
   deliberate severing has no damage threshold.)
4. If C is alive: L is the head and beheading is not allowed → false; L can neither be
   severed alive (§1.2) nor is amputable → false.
5. Draw **one** value r from the unsynced stream (`random.md`); it is compared with every
   joint below.
6. For each joint J touching L (L's joint list in order, severed ones included):
   1. skip if J cannot be severed or is already severed; if C is alive, skip if J's
      `canbeseveredalive` is false;
   2. the joint's **reference limb** is its limb A when L is a head whose limb id is 0
      (head-first ragdolls), else its limb B; skip unless the reference limb is L (so a hit
      severs the joint between L and its parent, not L's children);
   3. probability q = p; if C is alive: (a) compute the further limbs of L once; if any of
      them other than L cannot be severed alive, or is a head while beheading is not allowed,
      **return false at once** (no further joints are tried); (b) if caused by damage, q ×=
      J's `severanceprobabilitymodifier`;
   4. skip if q ≤ 0 or r > q;
   5. if an attacker is given, it becomes the user of C's `OnSevered` effects and of L's
      `OnSevered` effects;
   6. sever J (`ragdoll.md` §9.5, with the "show hint" flag); if it broke, the other limb of
      J gets an impulse = L's linear velocity × L's mass, capped at half the maximum
      physics body velocity (64 m/s → 32 m/s).
7. If something broke and C has enemy AI: re-evaluate its attacks (`ai-enemy.md` §2.6).

Note: the limb-level `isamputable` override of step 4 also opens **damage** routes (step 4
does not look at "caused by damage"); for the human this matters only for the head, whose
neck modifier 0 blocks damage anyway. The explosion route (§2.2) checks "can be severed alive"
itself before calling, without the amputable override.

### 2.2 Routes

| Route | Target limb | p | d | Beheading | Caused by damage |
|---|---|---|---|---|---|
| Attack hit (melee, projectile, creature limb attack; `attacks-and-explosions.md` §6.1) | the hit limb | attack `severlimbsprobability` (not clamped; editor range 0–10) | damage after resistances (below) | unless the attacker is a non-human non-player | yes |
| Explosion (`attacks-and-explosions.md` §9.3 step 6) | each limb in limb order with a factor and a result, skipping severed limbs and, while alive, limbs that cannot be severed alive | attack probability × that limb's distance factor | that limb's damage after resistances | yes | yes |
| Status effect afflictions on a limb with `severlimbsprobability` > 0 (`status-effects.md` §7.2) | that limb | the effect's probability (clamped 0–1) | damage after resistances × (1 if `disabledeltatime`, else 1/dt) | `allowbeheading` | yes |
| `<SeverLimb>`/`<BreakLimb>` (`status-effects.md` §11.5), incl. the `amputation` affliction (§3.3) | per §11.5 (a limb target; or every limb in unsynced random order skipping severed/hidden ones) | effect probability (1 with the element) | −1 | `allowbeheading` (default true) | no |
| Fish eating (`animation.md` §16.8) | random severable joint | — | — | — | calls §9.5 directly (no checks) |
| Load, network, husk copy, prosthesis removal, console | — | — | — | — | call §9.5 directly without effects (§5.5, §9, §10, §11) |

**Damage after resistances** (damage routes): only when the result's damage > 0; recompute it
as Σ over the result's afflictions of the vitality decrease at strength × (1 − the
character's resistance to that affliction on L's type), with M = 100 (`character-health.md`
§5.5 step 6). If that is 0 (all resisted) → no attempt.

### 2.3 What breaking does (summary; mechanics in `ragdoll.md` §9.5)

When a joint breaks: the joint is disabled; separation impulses; every limb no longer
connected to the main limb becomes severed. For **each** such limb (newly or already
severed): a `RightHand`/`LeftHand` limb drops the item in that hand slot (refused for an item
stuck in the hand, e.g. a swappable prosthesis' tool, §5.7) and releases the dragged
character; when prostheses may be dropped (normal severing), every worn item whose wearable
currently serves this limb as a prosthesis is **dropped** from the inventory (§5.6); newly
severed limbs run their `OnSevered` effects unless effects are disabled. Then: blood decal,
**[client]** gibs and the joint's break sound — **suppressed when any item in C's inventory
serves either limb of the joint as a prosthesis** (the client is only being told a limb under
a prosthesis is gone); **[client]** hint `onlimbsevered` when "show hint" and C is the
controlled, living character; **[server]** status event with affliction and severing data;
character `OnSevered` effects unless disabled.

A severed head of a character with `diefrombeheading` kills it (cause Unknown,
`ragdoll.md` §3.4).

---

## 3. Surgical amputation (bone saw)

### 3.1 Item

`bonesaw` (vanilla, `prosthetics.xml`): `useinhealthinterface`, `requireamputablelimb`,
`requireaimtouse`; a `MeleeWeapon` (slots hands or Any, lacerations 8, `Smack1`/`Smack2`
sounds on hitting a character, no sever probability: swinging it never severs) and an
`ItemComponent` with required skill `medical` 40 holding the treatment effects. Fabricated in
the medical fabricator (medical 35, 20 s: steel × 2, plastic); stores; outpost medical
cabinets.

### 3.2 Applying it

Through the health window only (drop on the window, quick use while the window is open;
`medical-treatment.md` §2.2). The target limb is the first limb (limb order) of the
**selected** limb health that is amputable, not severed and not replaced by a prosthesis; none
→ message `Warning.NothingToAmputate` (that limb health has an amputable limb, i.e. it was
already removed or replaced) or `Warning.RequiresLimbSelection`; nothing happens. The treatment
routine also refuses without a limb. Each application is one `ApplyTreatment` with the 0.5 s
client / 0.4 s server cooldowns (`medical-treatment.md` §2.1, §2.3); the saw is not consumed.
No AI uses it (no affliction lists it as a treatment).

### 3.3 Effects of one application, in order

Skill roll (medical 40) → T. Then T effects, then `OnTreatment` effects in document order
(`medical-treatment.md` §2.1, §4.1: `Limb` = the target limb, `UseTarget` = the patient). All
afflictions below use `ignorefriendlyfirerestrictions` (they hit team-mates with friendly fire
off) and are dealt with the healer as attacker (AI "attacked" reactions, karma).

| Type | Target | Effect |
|---|---|---|
| OnSuccess | limb | bleeding +1 |
| OnFailure | limb | bleeding +8, lacerations +4 |
| OnFailure | patient, if not incapacitated, stun < 10, incremental stun < 10 | amputationtrauma +8 |
| OnTreatment | limb | **amputation +8** |
| OnTreatment | patient, same three conditions | amputationtrauma +8 |
| OnTreatment | limb, head only | bleeding +20 |
| OnTreatment | patient, head only, same conditions | amputationtrauma +24 (in addition to the +8 above) |
| OnTreatment | limb | **[client]** particles `bloodsplash` × 6, 0–360°, speed 50–200, scale 0.2–0.5 |
| OnTreatment | limb, if amputation < 30 | lacerations +6 |
| OnTreatment | limb, if amputation ≥ 30 | lacerations +1 |
| OnTreatment | limb, if amputation ≥ 90 | lacerations +11, bleeding +11 |
| OnTreatment | patient | sound `Smack1` or `Smack2` (random), range 400, volume 1 |

"Head only" effects are filtered by `targetlimbs="Head"` (a limb target of another type
receives nothing from them, `status-effects.md` §7.2). The `amputation` conditionals read the
strength on the target limb's limb health **after** this application's +8 (it comes first).

### 3.4 The `amputation` affliction

Limb-specific debuff, max 100. Effects (`afflictions.md` §3.2, first effect with min < s ≤
max): (0, 99] → strength change −1.5/s; (99, 100] → every health update, on the affliction's
target limb (`character-health.md` §7.2: the **last** limb of that limb health that is neither
severed nor hidden and is amputable, else the last severable-alive one, else the last one, else
the main limb): `<BreakLimb/>` (§2.1 deliberate route: p 1, no damage threshold, beheading
allowed), then, if that limb is now severed, reduce `amputation` by 100 (removes it). If the
break fails (god mode, a further limb not severable alive), the affliction stays at > 99 and
retries every update.

So a limb is cut off once the strength exceeds 99: from 0 with applications every 0.5 s, the
strength after the n-th application is 8 + 7.25 (n − 1) (clamped at 100), i.e. **14
applications ≈ 6.5 s** (13 reach only 95). Slower sawing loses 1.5/s.

### 3.5 `amputationtrauma`

Whole-body debuff (indicator limb Torso), max 100. 0–10: −0.5/s. 10–100: −0.5/s, speed
multiplier 0.85 → 0.5, vitality decrease 0 → 55, screen distort 0.4, radial distort 0.3,
chromatic aberration 0.7, fluctuation 0.4 Hz (`afflictions.md` §3). Periodic effects:
- every 0.3–0.7 s at 10–100, while `amputation` > 0 on the patient and the patient is
  conscious and not stunned (stun < 10, incremental stun < 10): a pain sound (human male
  `male_damage1…11` or female `female_damage1…10`, random, range 400, volume 0.8, by the
  `male`/`female` specifier tag) and a 0.1 s `Spasm`/`SpasmRun` trigger animation (priority 10,
  humans);
- every 2–5 s at 20–100 with `amputation` ≤ 0 (after the procedure): the same sounds and
  animation;
- every 1 s at 20–100: −3 when stun > 10, or incremental stun > 10 (stun ≤ 10), or
  incapacitated (both stuns ≤ 10).
Anaesthetised (unconscious or stunned) patients therefore get no trauma from the saw and lose
it fast. Morphine and fentanyl reduce it (`medical-treatment.md` §6).

### 3.6 Other deliberate routes

Any status effect with `<SeverLimb>`/`<BreakLimb>` (§2.2). A `<SpawnItem equip="true">` of
a prosthesis does **not** replace an intact limb (comment in the source: that would be an
implicit amputation); content must sever first.

---

## 4. What a lost limb does

### 4.1 Body

Severed limbs fade out (`ragdoll.md` §3.3–§3.4; human 60 s, disabled afterwards; when the character
is outside every hull, a severed limb that ends up inside a hull vanishes at once); they keep counting in the ragdoll mass. There is **no
"lost limb" affliction**: the limb health keeps its afflictions (afflictions on a limb health
whose every limb is severed still count for vitality and keep bleeding); the bleeding comes from
the hit that caused the loss (and from the saw). The limb health is drawn 0.9 toward black in
the health window and is skipped by auto-selection (`character-hud.md` §7.4–§7.5).

### 4.2 Movement

- **Limb damage** of a severed limb = 1 (maximum, `character-health.md`). With
  `applymovementpenalties`, each severed foot adds lerp(0, 0.8, 1) = 0.8 to the temporary speed
  reduction r (clamped 0–1); humanoids in water also add each severed hand; the speed limit is
  speed × (1 − lerp(0, maxReduction, r)) (`animation.md` §4.2). One lost foot on land: r = 0.8,
  limit 1 − 0.8 × 0.8 = **0.36 ×**; in water (one lost hand or foot): 1 − 0.5 × 0.8 = **0.6 ×**.
- **Walking with a severed leg or foot** (`animation.md` §6): the collider is pulled down by
  the lower-leg length (severed shin) or 0.2 × that (severed foot only); a severed shin
  multiplies the walk cycle speed by 1.5; leg torque and bend rules for severed parts; the leg
  penalty (limp) uses the same limb damage.
- Swimming uses both feet's and hands' damage likewise.

### 4.3 Hands

- The held item of a severed hand drops (§2.3); the dragged character is released.
- A hand slot whose hand limb is severed cannot receive items unless the slot combination also
  names the matching prosthetic slot (`inventory.md` §6.4 a); two-handed items need both hands.
- Functional hand count gates health-interface items (`useinhealthinterfaceminhandsrequired`,
  default 1; messages `Warning.RequiresUserIntactHand(s)`), treating, dragging and CPR ("has a
  hand left", `cpr-and-dragging.md` §2.2), ladder hand placement (`animation.md` §10).
- AI: a bot that cannot equip a found item because it needs a missing hand abandons the get-item
  objective and says `dialogcannotequipmissinglimbs` (`ai-objectives.md`); an arresting bot
  without a hand gives up; handcuffs need both of the target's hands.

### 4.4 Death and revival

- Beheading kills a character with `diefrombeheading` (§2.3).
- **Revive** (`character-health.md` §11.4): with "remove all injuries" every joint is restored
  and every limb connected to the main limb is un-severed. Without it (server: a player who
  died by disconnecting and rejoins) a severed joint **stays** severed when the joint can be
  severed alive and its severed limb (the side cut off from the main limb) is neither the main
  limb nor a head and can be severed alive or is amputable — for the human: elbows and knees.
- The campaign keeps lost limbs: they are saved with the health (§9). The medical clinic does
  not restore limbs.

### 4.5 Enemy AI

Severing re-evaluates the attack limbs of enemy AI (`ai-enemy.md` §2.6); severed limbs are
dropped as attack or eat limbs.

---

## 5. Prostheses

### 5.1 What a prosthesis is

An ordinary item with one `Wearable` per side whose `prostheticslimbtypes` names the limbs it
replaces and whose `slots` are `Any,<Side>HandProsthetic` or `Any,<Side>LegProsthetic`. It
can be carried in any general slot; it acts as a prosthesis only while it occupies a
**prosthetic slot** of a character. There is no tool, skill, progress bar, success roll or
time: placing it in the slot fits it instantly (§6), and taking it out removes it (§5.5).

Vanilla (`prosthetics.xml`):

| Item | Replaces | Extra | Price / fabricate |
|---|---|---|---|
| `woodenleg` | Leg+Foot (either side) | `WalkingSpeed` −0.2 | 100; fabricator, medical 30, 15 s: steel, plastic |
| `hook` | Forearm+Hand | `AimWobble` +0.5; hand sprite empty | 90; fabricator, medical 30, 15 s: steel × 2 |
| `prostheticbasicleg` | Leg+Foot | foot sprite step sound `footstep_armor_heavy` | 1000; medical/city stores |
| `prostheticbasicarm` | Forearm+Hand | — | 1000 |
| `prostheticbikehornarm` | Forearm+Hand | swappable, `forcemode` 1, `drawactiveitem` false, contains `bikehorn` | 80, clown merchant only |

Every one plays `OTHER_prostheticsInstall.ogg` (range 500) on fitting.

Home & Harbor DLC (`Prosthetics.xml`; available only with the DLC package, whose ownership the
original checks; Abyssal loads it only from an install that has it, AGENTS.md §2.3):

| Item | Replaces | Mechanism |
|---|---|---|
| `underwaterscooterlegs` | Leg+Foot | `SwimmingSpeed` +0.5 while it holds a `mobilebattery`; while swimming fast drains the battery (condition −0.2/s), bubbles + `ScooterLoop.ogg` at the foot, may run while encumbered |
| `prostheticbasicleg_descendant` (+`_fast`) | Leg+Foot | `MovementSpeed` +0.1 (+0.5), bite wounds × 0.9 on its limbs |
| `prostheticbasicarm_descendant` | Forearm+Hand | `MeleeAttackSpeed`, `RangedAttackSpeed` +0.15, bite wounds × 0.9 |
| `armbladeprosthetic` (`_crude`) | Forearm+Hand | swappable, 1 tool: blade (melee, sever 0.4), swap sound blade switch (crude: `Ricochet1`) |
| `utilityarmprosthetic` | Forearm+Hand | swappable, 3 tools: screwdriver, wrench, welding tool; swap sound tool switch |
| `utilityarmprosthetic_damaged` | same | + radiation sickness 0.088/s (0.22/s once ≥ 25) while worn |
| `flamerarmprosthetic` (`_crude`), `prosthetichmgarm` (`_crude`), `prostheticharpoongun` (`_crude`, `_crude_mincer`), `kinetichammerprosthetic` | Forearm+Hand | swappable with `forcemode` 1: the weapon is always in the hand |
| `prosthetic_propulsionarm` | Forearm+Hand | swappable, 1 tool: propulsion/cutting item (`repair-tool.md`) |
| `flashlighteyes`, `thermaleyes` | — | **not limb prostheses**: `HealthInterface` slot items (§5.8) |

Every linked tool of a swappable prosthesis removes itself 1 s after it is found outside any
inventory (`OnNotContained` delay 1 `<Remove/>`), so it cannot be taken away on the floor.

### 5.2 Can it go into the slot

`inventory.md` §6.3: besides the generic rules, for a prosthetic slot no `Wearable` of the item
that may use that slot may list (in `prostheticslimbtypes`) a limb type the character still has
**intact** — unless the put allows replacing intact limbs. Replacing is allowed for content
spawns (character prefab inventory `<Item slot=… equip=…>`, human prefab NPC gear, job items,
entity-spawner puts, husk inventory transfer, client application of received inventory
state); **not** for player/AI puts, loading saves or `<SpawnItem equip>` status effects. So
DLC outpost NPCs and cyborg monsters spawn with prostheses over their natural limbs.

### 5.3 Fitting (equip as a prosthesis)

Whenever the item is equipped (`inventory.md` §6.9) each of its `Wearable`s runs its equip:

1. If some non-`Any` slot type of this wearable's slot combinations is not occupied by the
   item → this wearable does nothing (the other side's wearable is the one that fits).
2. Is the item in one of the four prosthetic slots? Remember as P. Set the picker.
3. If P: **fit** (below); failure → stop (the item has been dropped).
4. Attach the wearable sprites to their limbs (`character-rendering.md` §5.5); for a severed
   limb, when **not** P, queue the change for when the limb is un-severed instead.
5. The character's wearables changed (stats, skill modifiers; `character-info.md` §4.5).

**Fit**:
1. Unequip every `Wearable` of the item from the character (it cannot be fitted twice).
2. Clear the "serves as prosthesis for" list. For each type T in `prostheticslimbtypes`, in
   order: L = the first limb of type T (severed included); none → next. For each limb F in the
   further limbs of L (order of §1.2): every joint touching F is **un-severed** (joint enabled,
   revolute motor on, flipped to the ragdoll's facing if needed); F is marked replaced by
   prosthesis and **un-severed** (`ragdoll.md` §3.4: replay queued wearable changes, move it
   back to the joint leading towards the main limb, reset its dynamics, enable its body, set its
   submarine, flip if needed, fade timer 0); F's dynamics reset. Add L to the list.
3. For each type T again: if its limb is not connected to the main limb through unsevered
   joints (e.g. an arm prosthesis on a corpse whose shoulder is torn) → warning, **drop the
   item** (which unequips it, §5.5, undoing step 2) and fail.
4. Unless equip effects are disabled: the wearable's `OnEquippedAsProsthetic` status effects
   (dt 1, the character) and **[client]** its `OnEquippedAsProsthetic` sounds at the item.
   Equip effects are disabled when the put has no user (loading, syncing, content spawns).
5. **[server]** character status event with severing data (effects disabled).

For the vanilla forearm prosthesis: L = forearm → further {forearm, hand}: elbow and wrist
un-severed, forearm and hand replaced and placed back; then L = hand → {hand} (repeated,
harmless). The list is {forearm, hand}.

### 5.4 What a fitted prosthesis is, mechanically

- The replaced limbs are **real limbs again**: bodies, joints, motors, collisions, animation,
  holding items, swimming, ladders — everything uses them as natural limbs. They are not
  severed, so the movement penalties of §4.2 vanish, the hand counts as functional (it can hold
  items, two-handed items work), and the item slots of that hand are normal hand slots.
- They are **hidden** (§1.2 consumers). Their **own sprites** are hidden only by the
  prosthesis' sprites with `hidelimb` (all vanilla prostheses hide both limbs; the hook and bike
  horn draw an empty 1×1 hand sprite, i.e. no visible hand).
- They still belong to their limb health: damage, burns, bleeding on them are ordinary
  afflictions of that limb health (blood included); a hit that cuts the joint again knocks the
  prosthesis off (§5.6). Worn damage modifiers of the prosthesis apply to hits on the limbs its
  sprites are attached to (DLC bite-wound modifiers).
- Stats: the character's wearable stats walk the non-`Any`, non-hand slots and take the
  **first** `Wearable` component of each item (once per item), only if its required contained
  items are present (`character-info.md` §4.5). Prostheses in prosthetic slots therefore add
  their (first wearable's) `<StatValue>`s: wooden leg `WalkingSpeed` −0.2 (two wooden legs:
  −0.4 → walking speed × 0.6, `character-health.md` §7.2 step 5); hook `AimWobble` +0.5
  (`animation.md` §12.2: added to the wobble strength); DLC values per §5.1.
- Skills: none of the vanilla prostheses has skill modifiers.
- `OnWearing` effects of the prosthesis run while worn (DLC scooter legs, damaged utility arm).
- Step sounds: a worn foot sprite with `sound` replaces the foot's step sound (`world-audio.md`
  §8.4).

### 5.5 Removing (unequip)

Any route that takes the item out of the prosthetic slot unequips it: moving it to a general
slot of the same inventory, moving it into another inventory or container (the previous
inventory drops it first), dropping it, its removal, the fit failure of §5.3 step 3, severing
(§5.6). Unequip of each `Wearable` (only when the character exists, is not removed and the
wearable has a picker — **dead characters included**):

1. For each limb L the wearable serves (a copy of the list):
   1. if no **other** wearable worn on L serves L too: every limb F in the further limbs of L
      loses the replaced flag, becomes **severed** (fade time set as for severing) and skips its
      fade-out (vanishes at once: the natural limb was "already gone"); then every not yet
      severed joint touching L is severed through `ragdoll.md` §9.5 **without effects, without
      hint and without dropping prostheses** — the separation impulses still apply, and an item
      held in a hand that is now disconnected drops;
   2. the wearable's `OnSevered` status effects (dt 1, the character, target limb L).
2. Clear the list. **[server]** status event with severing data (effects disabled).
3. Detach the sprites (severed limbs: queued), inactive, **[client]** stop `OnWearing` loops.

No sound is tied to removal (the inventory UI's own move sound plays, `inventory-hud.md` §8.7).
No vanilla or DLC prosthesis has `OnSevered` effects.

### 5.6 Losing a fitted prosthesis by severing

A joint touching a replaced limb can break again (the replaced forearm keeps its elbow
`canbeseveredalive` and modifier 0.1). §2.3: for each disconnected limb, every worn item serving
it as a prosthesis is dropped (normal unequip, §5.5: the limbs become severed and vanish at once)
and falls to the floor as an item; **[client]** no gibs or break sound when a prosthesis served
the joint's limbs at that moment — in single player the prosthesis is already dropped when the
effects are decided, so they play; on remote clients the drop arrives separately and they do not.

### 5.7 Swappable prostheses (tool arms)

Component `SwappableProsthetic` on an item with a locked, hidden `ItemContainer` whose
`spawnwithid` items (spawned once, `spawnwithidonce`) are the **linked items** (tools/weapons).
Mode 0 = no tool out; mode k = linked item k−1 is in the hand.

**Linked items.** Found once the container has contents (retried every update until then;
clients receive them from the server): the container's items in order; if the character's hand
slot that corresponds to the prosthesis already holds an item with a non-negative **swappable
index**, it is inserted at that index (it was out when saved). Each linked item gets its index,
its `Holdable`s become **not un-holdable** (an item that cannot be unheld is "stuck in the
hand": drop, swap and put are refused unless forced), selling is disallowed, and with
`drawactiveitem` false it becomes hidden in game (hidden linked items stay usable and
interactable; AI may reload them). A pending saved mode is restored now (§9).

**Corresponding hand** = `RightHand` if the item is in `RightHandProsthetic`, `LeftHand` for
`LeftHandProsthetic`, none otherwise. When it changes, the linked items' allowed slots are
re-derived from their original lists, keeping only entries that do not name hands, or name the
corresponding hand (an entry naming both hands is kept); none → the original lists.

**Update** (every update, also while inactive; "active" = corresponding hand known):
1. No linked items yet → find them (above) or wait.
2. Not in a character inventory → corresponding hand none; reset (authority).
3. Corresponding hand none or changed → store it; reset (authority); stop this update.
4. Authority: target mode = `forcemode` (validated) if ≥ 0, else 1 + the index of the first
   linked item found in the corresponding hand slot, else 0. If it differs from the mode: set
   the mode (below); **[server]** component event.
5. **[client]** local controls (below). 6. `OnActive` effects (dt).

**Set mode (new)**: `forcemode` ≥ 0 overrides new; before linking → remember as pending, stop.
Validate (out of range → 0, one warning per item). Equal → nothing. Let cur/next be the items of
the current/new mode. Next present → **clear the hand** for it (below) or fail. Cur present →
put it back into the prosthesis' container (ignoring "stuck") or fail. Next present → put it
into the hand slots (both hands if any of its slot entries needs both, else the corresponding
hand) or fail. **[client]** swap sound. Mode = new. **[server]** sync the container and the
character inventory as wholes.

**Clear the hand**: next must allow one of the corresponding hand slots, else fail. A blocking
item is **movable** if it is interactable by the wearer and can be unheld; moving it = putting
it into its allowed slot combinations with the freed hand flag(s) removed, else dropping it.
If next needs both hands: the items in both hand slots that are not linked items are checked
first; any unmovable one → **[client]** its slot flashes red, fail; else move each → ok.
Otherwise, for the corresponding hand: empty, or holding a linked item → ok; holding a movable
item → move it → ok; else fail.

**Reset** (unless `forcemode` ≥ 0 and not told to ignore it): every linked item not in the
container is put back (warning if impossible); mode 0; **[server]** container sync + event.
Dropping the prosthesis resets ignoring `forcemode` (the tool goes back inside before the
item leaves).

**Freeing the hand for other items**: when something wants a hand slot held by the current
tool, the tool is stowed (reset) only if the incoming item is tagged `handlocker` (handcuffs) or
the caller forces it (AI after a failed equip, `ai-core.md`; the server when a client empties a
stuck slot for an item it may use — handcuffs only with access to the wearer's inventory).

**Local controls** (controlled character, not incapacitated, hands not locked, `forcemode`
unused, linked): unless another item takes the fire-mode keys (a held `Sprayer` other than this
item, or the selected item's custom interface binds them): in `LeftHandProsthetic` the
`PreviousFireMode` key (default N), in `RightHandProsthetic` the `NextFireMode` key (default M)
advances the mode by 1 modulo (linked count + 1). Multiplayer client → request (§10); else set
the mode. Inventory hotkey tooltip: `prosthetic.swaphotkeyrighthand.tooltip` (`[nextfiremode]`)
or `prosthetic.swaphotkeylefthand.tooltip` (`[previousfiremode]`), empty when forced or the keys
are taken; also shown on the linked items.

**Items inside a prosthesis the character has not equipped are not interactable** (cannot be
taken out or used); AI combat skips them as weapons and never confiscates linked tools.

Vanilla bike-horn arm: `forcemode` 1 → the hidden bike horn always sits in the hand; using the
hand honks.

### 5.8 Eye augments (DLC, boundary)

`flashlighteyes` and `thermaleyes` go into the `HealthInterface` slot (head wearable without
`hidelimb`, Holdable/StatusHUD behaviour in their own specs). `HealthInterface` is not a
prosthetic slot, so their `OnEquippedAsProsthetic` sound (`Gore8.ogg`) **never plays** — a
quirk to reproduce.

---

## 6. UI: fitting through the health window (hooks)

All drawing and input belong to `character-hud.md` §7.1, §7.3 and `inventory-hud.md` §2.8, §5,
§8.6, §8.7, §12;
the rules relevant here:
- The **"augments and prostheses" tick box** (`augmentsandprostheses`) of a health window is
  visible only if the controlled character may access the patient's inventory
  (`inventory.md` §6.13: the owner; anyone while the patient is knocked down, ragdolled or has
  both hands disabled; same-team bots; DLC dwellers grant friendly access); hidden → unticked.
  Ticking it shows the panel with the patient's health-interface slots; each prosthetic slot is
  placed under the highlight area of the limb health of its limb type; a slot whose limb is
  still **intact** is covered with black × 0.65. Ticking the box shows no hint.
- **Fitting** = dragging the item onto the patient's prosthetic slot (or any put that lands it
  there). Slot tooltips: `slottype.prosthetic.limbintact` while the natural limb is intact, else
  `slottype.prosthetic.tooltip`.
- **Quick action** on an item whose slots touch the health-interface slots: "open prosthetic
  interface" — opens the health window of the controlled character's selected character (else
  its own) with the panel on, flashing the tick box green after 0.5 s. Only this way shows hint
  `prostheticinterfaceopened` (closed with the window). Prosthetic and
  health-interface items are never auto-installed by quick actions.
- A put that installs an item with an `OnEquippedAsProsthetic` sound into a prosthetic slot
  plays no inventory move sound (the install sound plays instead).
- Selling: an item in an equipment slot (prosthetic slots included) is not offered unless all
  its allowed slots are equipment slots; items inside such an item are never offered.

---

## 7. Drawing (hooks)

`character-rendering.md` §5.5–§5.7: prosthesis sprites are wearable sprites on the replaced
limbs (`hidelimb`, `hideotherwearables`, `hidewearablesoftype="Item"`, `inheritlimbdepth`,
`depthlimb`, `ignorelimbscale`). A severed limb draws until its fade time with alpha fading in
the last second; a limb un-severed by a prosthesis is visible again only through the
prosthesis' sprites. Swappable tools are drawn as held items unless `drawactiveitem` is false.

## 8. Sounds

| Event | Sound | Where |
|---|---|---|
| Joint breaks (with effects) | joint `breaksound` (human `gore`) via the damage-sound tags, range 2 × the character's damage sound range (human 1000) | `ragdoll.md` §9.5, `world-audio.md` §8.5 |
| Bone saw application | `Smack1`/`Smack2`, range 400 | §3.3 |
| Amputation trauma | human damage sounds, range 400, vol 0.8 | §3.5 |
| Prosthesis fitted | `OTHER_prostheticsInstall.ogg`, range 500 (`OnEquippedAsProsthetic`) | §5.3 |
| Swappable mode switch | first `<SwapSound>`, ≥ 0.1 s apart | §5.7 |
| Prosthetic foot steps | sprite `sound` (e.g. `footstep_armor_heavy`) | `world-audio.md` §8.4 |
| Scooter legs (DLC) | `ScooterLoop.ogg` loop at the foot while swimming fast | §5.1 |

Install sound audibility: it plays where the fit runs with effects — single player and the
installing client (its own put has a user); remote clients apply the received inventory without
a user and play nothing; the server plays no sounds.

## 9. Save and load

- Health element attribute `severedjoints` = indices of joints that are severed **or touch a
  limb replaced by prosthesis** (`character-health.md` §17). A fitted forearm prosthesis saves
  both the elbow and the wrist (human right side: `"10,11"`; without the prosthesis only
  `"10"`).
- Load order (`Character` load): health first (joints severed without effects, severed limbs
  skip their fade-out), then the inventory with prosthesis-capable items first
  (`inventory.md` §14.2), put without a user → fitted without effects or sound, un-severing
  the limbs again.
- Item attribute `ProstheticSwappableIndex` (default −1, saved per item; `submarine-format.md`)
  and the swappable component's attribute `pendingModeSwitch` = the current mode. On load the
  mode becomes pending and is restored when the linked items are found: reset (ignoring the
  forced mode), set the saved mode without sound, mode = validated value.
- Unknown attributes are kept (AGENTS.md §5.1).

## 10. Network

- **Severing** (`character-health.md` §16.2): the status block's severing part lists the
  severed joint indices and the severed limb indices (bytes) and "disable sever effects". The
  server sends it on every sever (with affliction data), on every fit and unfit (effects
  disabled), on revive. Client read: every listed joint not yet severed is severed (hint only
  when effects are on; **never dropping prostheses** — the server says so through the inventory);
  every unlisted joint is set unsevered; then every limb's severed flag = listed. Replaced-by-
  prosthesis is not sent: each client derives it from fitting the item when the inventory state
  arrives (put without a user, replacing intact limbs allowed). Out-of-range indices → error,
  skipped.
- **Bone saw**: the treatment item event (`medical-treatment.md` §2.3); severing is server-only.
- **SwappableProsthetic**: server → client: linked count (byte), each linked item id (u16), mode
  (ranged int 0…count), corresponding hand (u32 slot flags). Client read: rebuild the linked
  list (unknown id → error, skipped), store the corresponding hand, then mode 0 → reset ignoring
  `forcemode`; else set the mode without sound if in a character inventory; then the mode =
  the received value even if setting it was interrupted; play the swap sound if the mode
  changed while in a character inventory. Client → server: requested mode (ranged int 0…count); the server applies it only if the sender controls the wearer and can access the
  item, and always answers with a component event. Before linking, write/read → error, nothing.
- Byte parity tests are owned by the network spec; these layouts are its input.

## 11. Content, campaign and talent hooks

- Stores, fabrication and outpost loot per §5.1 (`fabricators.md`, campaign store spec).
- DLC: outpost NPC gear with `equip="true"` arm blades, utility arms and descendant limbs
  (replacing intact limbs, §5.2); cyborg monsters with fixed prosthetic slots; research unlocks
  of recipes; a mission reward of descendant limbs; outpost events checking equipped prostheses
  and spawning a damaged utility arm.
- **Husk transformation** (`afflictions.md` §7): the husk severs the same joints (by limb
  types, without effects, not dropping prostheses) before the inventory is moved slot by slot
  with intact-limb replacement allowed, so fitted prostheses are fitted on the husk again (joints
  under a fitted prosthesis are not severed, so the husk's natural limb is replaced).
- No vanilla talent refers to prostheses or amputation.
- Console `makenugget [name]`: severs both elbows (arm–forearm) and both knees (thigh–leg)
  through the `severlimb` command (debug only).

## 12. Order and threading

All severing, fitting and unfitting happen on the simulation thread inside the stage that
triggers them (character update for afflictions, item/attack stages for hits and explosions,
inventory operations for fitting); they mutate ragdoll state immediately, so later systems in
the same tick see the new state. Randomness: severance draws use the **unsynced** stream and
run only on the authority (no client divergence). No state is shared with the renderer except
through the snapshot (severed/hidden flags, wearable sprites).

## 13. Constants

| Value | Meaning |
|---|---|
| 30 / 10 | human min severance damage (alive ≥ 0 vitality / below 0) |
| 0.1 | human elbow/knee severance probability modifier |
| 60 s | human severed-limb fade time |
| +8 / −1.5 per s / > 99 | amputation per saw use / decay / break threshold |
| 0.5 s / 0.4 s | treatment cooldowns (client / server) |
| 0.65 | black overlay on intact-limb prosthetic slots |
| 0.5 s | delay of the tick-box flash |
| 0.1 s | swap sound cooldown |
| 1 s | linked tool removal delay outside an inventory |
| 500 | install sound range |

## 14. Worked examples

### 14.1 Forearm lost to an explosion, prosthetic arm fitted

Human H (vitality 100, no armour, no resistances) is hit by a `c4block` explosion (range 750,
`severlimbsprobability` 2, explosiondamage 250, burn 15, bleeding 40, stun 10, all divided by
the limb count). For simplicity every one of the 15 limbs is in range with factor 0.6.

1. Per limb: explosiondamage 250 × 0.6 / 15 = 10, burn 0.6, bleeding 1.6, stun 0.4.
2. Vitality after all limbs (`character-health.md` §6): explosiondamage per limb health — head
   10 × 2 = 20, torso+waist 20, each arm (3 limbs) 30 × 0.5 = 15, each leg 15 → 100; burn 15 ×
   0.6 = 9; bleeding: head 0.16, torso 3.2 → 0.32 × 2 = 0.64, four limb groups 4.8 → 0.48 each =
   1.92 → 2.72. Vitality = −11.72: alive, unconscious.
3. Severance loop (limb order), skipping limbs that cannot be severed alive (torso, head, upper
   arms, thighs, waist): hands (3, 5), shins (7, 10), feet (8, 11), forearms (13, 14). Each:
   damage after resistances = 10 + 0.6 + 0.16 = 10.76 ≥ 10 (vitality < 0 → threshold 10) → one
   draw r each. Hands and feet: their parent joints (wrist, ankle) are blocked alive → nothing.
   Shins and forearms: knee/elbow, q = 2 × 0.6 × 0.1 = **0.12**.
4. Say the right forearm's draw is r = 0.07 ≤ 0.12: the right elbow (joint 10) breaks.
   Forearm and hand become severed; the item in H's right hand drops; separation impulses; blood
   decal; **[client]** gibs, `gore` sound; server status event (severed joints {10}, limbs {3,
   14}). H's right arm health keeps 15 vitality of explosion damage.
5. Later, medic M opens H's health window (H unconscious → inventory accessible → tick box
   visible), ticks "augments and prostheses" and drags a `prostheticbasicarm` from M's inventory
   onto H's `RightHandProsthetic` slot (not dimmed: H's right hand is not intact).
6. §5.2: the right wearable lists RightForearm, RightHand — neither intact → accepted. Fit
   (§5.3): elbow and wrist un-severed, forearm moved back to the elbow, hand to the wrist, both
   replaced and hidden; connected to the torso ✓; **[client M / single player]**
   `OTHER_prostheticsInstall.ogg` at the item; server status event (severed joints {}, limbs
   {}). The left wearable does nothing (not in its slot). Sprites: prosthetic forearm and hand.
7. H's right hand is functional again (count 2), can hold items; no stats change. Saved
   `severedjoints="10,11"`.

### 14.2 Bone-saw amputation of a shin

Medic (medical 60) selects patient P's left leg limb health and quick-uses the bone saw every
0.5 s while P is sedated (unconscious): target limb = LeftLeg (7) (first amputable). Rolls
succeed. Amputation after uses 1…14: 8, 15.25, 22.5, 29.75, 37, … 87.75, 95, 100 (clamped).
Lacerations: +6 × 4 (uses 1–4, < 30), +1 × 10 (uses 5–14), +11 × 2 (uses 13–14, ≥ 90) = 56;
bleeding +1 × 14 + 11 × 2 = 36 (before natural decay); no trauma (unconscious). At the next
health update after use 14 the affliction (> 99) breaks the left knee (deliberate: p 1, no
threshold), shin and foot are severed, amputation is removed. Fitting a `woodenleg` then gives
`WalkingSpeed` −0.2 (speed × 0.8 on land), instead of the severed-foot limit 0.36 × and the
lowered, faster walk cycle.

### 14.3 Removing the prosthetic arm

H drags the fitted arm from `RightHandProsthetic` into a general slot. Unequip (§5.5): forearm
and hand lose the replaced flag, become severed and vanish at once; elbow and wrist break again
without effects (impulses apply; the right hand's item drops); server status event (joints
{10, 11}, limbs {3, 14}). Saved `severedjoints="10,11"` (both severed now).

### 14.4 Utility arm (DLC) switching

`utilityarmprosthetic` in `LeftHandProsthetic`, linked [screwdriver, wrench, welding tool],
mode 0. The player presses N: mode 1 → the left hand's current item (a flashlight) is moved to a
free general slot, the screwdriver goes to the left hand, swap sound. Pressing N three more
times: 2 (wrench), 3 (welding tool), 0 (all inside). Trying to put a crowbar into the left hand
while the wrench is out is refused (stuck); handcuffs stow the wrench first.

## 15. Edge cases and quirks (reproduce)

1. A hand or foot alone can never be cut off a living human; an explosion still draws a random
   value for them (§14.1 step 3).
2. The amputable override lets damage routes try the head of a living human; the neck modifier
   0 makes it harmless in vanilla; a mod with a non-zero neck modifier could behead by damage.
3. A severed-hand rule runs for **every** disconnected hand on every joint break, so breaking
   any joint while a hand is already missing drops whatever sits in that hand slot.
4. Fit failure (§5.3 step 3) leaves step 2's un-severing to be undone by the drop's unequip;
   the limbs end severed with their fade-out skipped.
5. Wearable stats count only the item's first `Wearable` (left/right copies are identical in
   all vanilla and DLC items).
6. The DLC eyes' prosthesis sound never plays (§5.8).
7. On remote clients, between the severing status event and the inventory event of a fit, the
   natural limb is briefly un-severed and not hidden (UNVERIFIED U1).
8. `severedjoints` lists a joint touching a replaced limb even though it is not severed; loading
   severs it and the prosthesis un-severs it again.
9. `forcemode` items cannot be switched; their tool is stowed only on drop or for handcuffs.
10. While the character is outside every hull, a severed limb that lands inside a hull vanishes
    at once (`ragdoll.md` §3.3).
11. Severing and severing-by-damage are authority-only; a multiplayer client never severs by
    itself.

## 16. Test plan

Fixtures (hand-written): a minimal humanoid ragdoll (torso main, head, arm, forearm, hand,
thigh, leg, foot, waist) with the attributes of §1.3; a health file with limb healths; a
two-sided prosthesis item (`prostheticslimbtypes`, sprites, `OnEquippedAsProsthetic` sound and
effect); a swappable prosthesis with a container and two linked tools; a bone-saw-like item;
`amputation`/`amputationtrauma`-like afflictions.

1. §2.1: threshold above/below zero vitality, d = −1 skips it, alive limb/joint blocks, the
   amputable override, the reference limb rule (head id 0 vs not), early return on a
   non-severable further limb, modifier only when caused by damage, single draw, god mode,
   client refusal.
2. §2.2 explosion: limbs skipped alive, per-limb probability × factor, threshold with the
   divided damage (§14.1 numbers).
3. §3: one application's effect order and conditionals (§3.3 table), 14 applications at 0.5 s
   sever, 13 do not; decay; retry when breaking fails; head amputation kills.
4. §5.2 put refusal with intact limbs; allowed with replacing intact limbs.
5. §5.3 fit: joints/limbs un-severed, replaced, hidden, positions at the joints, list
   contents, failure path drops the item, effects/sound only with a user.
6. §5.4: functional hand count, hand slot usable, movement penalties gone, first-wearable stats
   (two wooden legs → 0.6).
7. §5.5 unfit: severed + fade skipped, joints severed without effects, impulses, held item drop,
   `OnSevered` wearable effects, another prosthesis on the same limb keeps it.
8. §5.6: a fitted prosthesis drops when its joint breaks.
9. §5.7: linked discovery incl. a saved out-of-container tool, slot restriction, update target
   mode, set mode (hand clearing both variants, failures), reset/forced mode, handcuff stow,
   key cycling, tooltip, interactability of items inside unequipped prostheses.
10. §9: `severedjoints` with and without prosthesis; load order fits the prosthesis without
    effects; `pendingModeSwitch` round trip; unknown attributes kept.
11. §10: severing block read (sever/unsever, no prosthesis drop), swappable event layouts.
12. §4.4: revive with and without injury removal keeps elbows/knees, restores neck and wrists.
13. Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`): load `prosthetics.xml`, human ragdoll and
    afflictions; check §1.3 tables and §5.1 attributes; DLC file when present.
14. Parity (later, running game): §14.1/§14.2 outcomes; U1–U2.

## 17. UNVERIFIED (running game only)

- **U1**: remote-client flicker of §15.7 — fit a prosthesis in a multiplayer session and record
  a remote client frame by frame.
- **U2**: the bone saw's 14 applications / ≈ 6.5 s with quick use as fast as allowed — time it
  in single player (frame quantisation of the 0.5 s wall-clock cooldown may add a tick).

## 18. Decisions for the user

None.

## 19. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Wearable.cs` — status `studying`,
  source `reference`: "Prosthesis fit/unfit (prostheticslimbtypes, un-sever further limbs,
  connectivity check, OnEquippedAsProsthetic, OnSevered), first-wearable stats. (spec:
  docs/specs/prosthetics.md §5.3–§5.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/SwappableProsthetic.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Items/Components/SwappableProsthetic.cs`,
  `Barotrauma/BarotraumaServer/ServerSource/Items/Components/SwappableProsthetic.cs` — status
  `studying`, source `reference`: "Linked tools, modes, forced mode, hand clearing, controls,
  save attribute, events. (spec: docs/specs/prosthetics.md §5.7, §9, §10)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs` — append: "Severance
  attempt rules and routes, revive joint retention, prosthesis-first loading. (spec:
  docs/specs/prosthetics.md §2.1–§2.2, §4.4, §9)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Limb.cs` — append: "Replaced by
  prosthesis, hidden vs sprite hiding, can-be-severed-alive, amputable. (spec:
  docs/specs/prosthetics.md §1.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Animation/Ragdoll.cs` — append:
  "Prosthesis drop on sever, further-limb set, functional/intact limb predicates. (spec:
  docs/specs/prosthetics.md §1.2, §2.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/Animation/Ragdoll.cs` — append: "Sever
  effects suppressed under a prosthesis. (spec: docs/specs/prosthetics.md §2.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/CharacterInventory.cs` — append: "Intact-limb
  refusal for prosthetic slots, attempt to free hands. (spec: docs/specs/prosthetics.md §5.2,
  §5.7)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/CharacterInventory.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Characters/Health/CharacterHealth.cs` — append:
  "Prosthesis interface quick action, tick box access, dimming, install-sound suppression.
  (spec: docs/specs/prosthetics.md §6)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs` — append: "Swappable index, items
  inside unequipped prostheses, stuck-in-hand. (spec: docs/specs/prosthetics.md §5.7)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Explosion.cs` — append: "Severance loop.
  (spec: docs/specs/prosthetics.md §2.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Params/Ragdoll/RagdollParams.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/Characters/Params/CharacterParams.cs` — append:
  "Severance and amputation attributes. (spec: docs/specs/prosthetics.md §1.1)"
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/HintManager.cs` — append: "Hints
  onlimbsevered, prostheticinterfaceopened. (spec: docs/specs/prosthetics.md §2.3, §6)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Health/Afflictions/AfflictionHusk.cs` —
  append: "Husk keeps severed joints and refits prostheses. (spec: docs/specs/prosthetics.md §11)"
- DLC entries (no ledger file covers `DLC/` yet; add when the DLC ledger exists): "Prosthetics
  content uses vanilla components only; OutpostDwellerManager grants friendly access. (spec:
  docs/specs/prosthetics.md §5.1, §6, §11)"

---

## Implementation status (Abyssal)

Implemented (2026-12-20) from this spec only, in `crates/abyssal-sim/src/sim/characters/`
(`sever.rs`, `prosthetics.rs`):

- §1.1–§1.2: limb attributes read from the ragdoll limb element (`minseverancedamage`,
  `minseverancedamagebelowzerovitality`, `canbeseveredalive`, `isamputable`), joint attributes
  from the joint params, "can be severed alive", further limbs, intact limbs (the inventory's
  intact-limb rule ignores replaced limbs).
- §2.1: the attempt (god mode, threshold above/below zero vitality, alive rules with the
  amputable override, one unsynced draw after the gate, reference limb incl. head id 0,
  early return on a further limb that cannot be severed alive, joint modifier only when
  caused by damage, the other limb's momentum impulse capped at 32 m/s).
- §2.2 routes: attack hits and explosions (`attacks-and-explosions.md` §6.1, §9.3 step 6),
  afflictions of status effects on limbs (2026-12-22; not when the user's talents change the damage),
  `<SeverLimb>`/`<BreakLimb>` status effects (limb target, first limb of `targetlimbs`, or
  every limb in unsynced random order; `count`), hence the `amputation` affliction's
  `<BreakLimb/>` (§3.4) as its data says.
- §2.3: hands drop their items, prostheses serving severed limbs drop (§5.6), the character's
  `OnSevered` effects, beheading kills (`diefrombeheading`, cause Unknown), the `Severed`
  event (client: the joint's `breaksound`, already played by the world audio).
- §5.2–§5.5: fitting is reconciled once per tick (`TickSet::Level`): an item whose wearable
  lists `prostheticslimbtypes` in a prosthetic slot is fitted (joints and limbs of the further
  limbs un-severed and put back at their parent joint, dynamics reset, bodies enabled;
  connectivity check with a drop on failure; `OnEquippedAsProsthetic` effects and the
  install sound event `ProstheticEvent::Fitted`, played by `view/audio/mod.rs`); an item that
  left the slot is removed (limbs severed again with the fade skipped, joints broken without
  effects, a disconnected hand's item drops; limbs another prosthesis serves are kept).
- §9: `severedjoints` (`prosthetics::severed_joints_attribute`,
  `Simulation::severed_joints`) with joints touching replaced limbs; `load_severed_joints`
  severs without effects (no character loading exists yet).

The panel (§6) and drawing (§7), 2026-12-22: tick box and panel in the health window
(`abyssal-ui/src/hud/character/window.rs`, `hud/inventory/`), slots under their limbs, fitting and
removing by dragging, the quick action with its flash and hint, both tooltips, the install sound in
place of the inventory's. An item with a wearable per side acts, is drawn and sounds only on the
side it is fitted to (`ItemPrefab::worn_parts`); medicine cannot be put on a replaced limb;
prostheses of a loaded crew are fitted before their other items, without effects. The style has no
picture for these slots (it is commented out in the install), so none is drawn. Tests:
`view/prosthesis_tests.rs` (install), `hud/inventory/tests.rs`, `hud/character/tests.rs`.

Hooks / not yet: the target limb rule of limb afflictions (§3.4: amputable limb
first), swappable prostheses (§5.7; vanilla: only `prostheticbikehornarm`), eye augments (§5.8), network
(§10), revive with and without injury removal (§4.4), the wearable's `OnSevered` effects on
removal, movement penalties of lost limbs (§4.2), the attacker as the user of `OnSevered`
effects, "fitted without effects" for puts without a user (every fit in Abyssal runs the
effects), enemy AI re-evaluation, the client's gib emitters and blood decals.

Tests: fixture tests in `crates/abyssal-sim/tests/weapons.rs` on a human-like walker with the
§1.3 data: `severance_attempt_rules` (thresholds, alive blocks, hands, dead rules, head with
and without beheading, upper arm), `severed_forearm_drops_the_held_item`, `beheading_kills`,
`prosthesis_fit_and_removal` (refused over an intact limb, fit after the loss, saved
`"12,13"`, the prosthetic hand holds, removal severs again and drops the hand's item),
`explosion_severs_elbows_and_knees`; install test
`real_subs.rs::vanilla_human_limbs_have_their_damage_modifiers` (elbow/knee modifiers).
