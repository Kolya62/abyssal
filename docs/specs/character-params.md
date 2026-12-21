# Character, ragdoll and animation parameters (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the XML data that
defines a character's body: the `Character` content file (root attributes relevant to
the body and movement, names of the sub-elements other specs own), the ragdoll file
(limbs, joints, colliders), the animation files (one per animation type), how defaults
are applied, how variants inherit and scale bodies, how ragdoll and animation files are
found, what differs between humanoids and monsters, and the real values of a few vanilla
species for tests. How these values are used each tick is `ragdoll.md` and
`animation.md`. Written in our own words; no code copied. "Derived" = follows from
reading the reference source; nothing here has been traced in the running game yet
(§10 says how).

Related: `xml-reading.md` (attribute value parsing §4, case-insensitive names §2),
`content-packages.md` (§5.2 overrides, §5.3 variant merge, §6 error policy),
`physics.md` (§1.1 units, §3.1 body shapes and masses, §3.7 character bodies),
`ragdoll.md`, `animation.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Characters/Params/EditableParams.cs` (load base, deserialisation)
- `S/Characters/Params/CharacterParams.cs` (character root, sub-element params, variant
  `ai` merge)
- `S/Characters/Params/Ragdoll/RagdollParams.cs` (ragdoll root, collider, limb, joint,
  sprite params; file lookup and cache; variant scale)
- `S/Characters/Params/Animation/AnimationParams.cs` (animation types, grounded and swim
  bases, file lookup and cache, foot-angle strings, run defaults)
- `S/Characters/Params/Animation/HumanoidAnimations.cs`,
  `S/Characters/Params/Animation/FishAnimations.cs`
- `S/Characters/CharacterPrefab.cs` (species identifier, variant chain root)
- `S/ContentManagement/ContentFile/CharacterFile.cs` (the `Character` content type,
  cache clearing, client preload)
- `S/Prefabs/IImplementsVariants.cs` (generic variant merge)
- `S/Serialization/SerializableProperty/SerializableProperty.cs`,
  `S/Serialization/XMLExtensions.cs` (defaults, parsing, `override`, `variantof`)
- `L/Utils/Identifier.cs` (case-insensitive identifiers)
- Consumers that fix meaning and units: `S/Characters/Animation/Ragdoll.cs`,
  `S/Characters/Animation/AnimController.cs`, `HumanoidAnimController.cs`,
  `FishAnimController.cs`, `S/Characters/Limb.cs`, `S/Physics/PhysicsBody.cs`,
  `S/Physics/Physics.cs`, `S/Characters/Character.cs`, `S/Characters/CharacterInfo.cs`,
  `C/Characters/Limb.cs`, `S/Items/Components/Machines/Sonar.cs` (default sonar range)
- When things load: `S/Characters/Character.cs` (constructor: params, human-variant
  check, husk ragdoll step), `S/Characters/Health/Afflictions/AfflictionHusk.cs`
  (non-husked species name), `S/Events/EventManager.cs`, `S/Events/MonsterEvent.cs`,
  `C/Networking/GameClient.cs` (round-start preload), `S/Events/Missions/MonsterMission.cs`

---

## 1. Loading pipeline and attribute reading

### 1.1 The `Character` content file

1. One species per file. Loading or unloading **any** character file clears both global
   parameter caches (ragdolls and animations, §4.3).
2. Unreadable XML → error, nothing registered. The same file registered twice →
   "duplicate path" error.
3. A root named `override` (case-insensitive) means the real element is its first child
   element, registered as an override (`content-packages.md` §5.2).
4. The root's own element name is not checked (vanilla uses `Character` and, for
   variants, `Charactervariant`).
5. Species identifier = `speciesname`; a deprecated non-empty `name` attribute is used
   instead (with a warning). Empty → error, file skipped. Identifiers compare
   case-insensitively.
6. Variant link: `inherit`, else `variantof` (`content-packages.md` §5.3, plus §3.1).
7. Each spawned character builds fresh character params from its prefab: the file
   re-read, merged with the parent's already-merged element when it is a variant. The
   **unmerged** variant document is kept as well; several rules read it on purpose (§3).
   Character params are built only at spawn (and once when a monster mission is created,
   to read the first monster's params), never during content loading, so their errors
   (missing `health`, §9) are spawn-time errors. Content loading itself only registers
   the prefab (rules 2–6).
8. Ragdoll params and animation params are taken from global caches (§4), lazily.
   **Client preload** (textures): it is not part of content loading. It runs on the
   client at round start (single player: when the event manager starts the round;
   multiplayer: when the round-start message is finalised) and covers only the character
   files the round needs: the species of the selected monster events, wreck defensive
   agents and characters spawned by status effects of wreck items. For each such file it
   runs the default ragdoll lookup with the file's own species and root element (§3.2,
   §4.1). Any exception inside (including the vanilla "crash" of §4.1 step 5) is caught
   and turned into a console error, and the preload of that file stops. Errors here are
   round-time console errors: they never refuse a package (§9). Confirmed from the
   source.

### 1.2 How attribute values become parameters

All three families use the same mechanism:

1. Every serialisable field is first set to its declared default (on every load), through
   the same setter as XML values, so setter side effects (clamps, degree → radian
   conversion) apply to defaults too.
2. Then every XML attribute whose name matches a field name case-insensitively is parsed
   and assigned, in document order. Attributes without a matching field are ignored
   silently — vanilla files carry many (ragdoll root `type`, `group`; limb `mass`,
   `bodytype`; animation `footrotatestrength`, `crouchingfootmoveoffset`,
   `multiplybydir`, legacy husk attributes …). Abyssal ignores them for the parameters,
   but these files **are** written by the character editor, which updates the loaded XML
   element in place, so unknown attributes and elements survive a save
   (`character-editor/fields.md` §B, `05-files.md`). The loader must therefore keep a
   lossless document per file (or be able to re-open the file losslessly before writing);
   the parsed parameters alone are not enough (applied 2026-12-21 from the character
   editor findings).
3. Fields marked "not saved" are still read (ragdoll `texturescale`, `sourcerectscale`,
   joint `weldjoint`, character `canspeak`).
4. Editor ranges are **not** enforced on load; only explicit setter clamps are (ragdoll
   `limbscale`, `jointscale`: [0.1, 2]).
5. Invalid values (`xml-reading.md` §4): a bool is true only for `true`
   (case-insensitive), no error; an unparsable int/float keeps the default, no error; a
   vector with the wrong number of components is an error and becomes **(0, 0)**, not
   the default; an unparsable enum is an error and keeps the default.

### 1.3 Units and angle conventions

- Lengths in ragdoll files are **display px** (sim = px / 100, `physics.md` §1.1), scaled
  as stated per field (§6). Lengths in animation files are **sim metres** unless noted
  (`climbstepheight` is px; `stepliftamount` is centimetres, divided by 100 on use).
- Degrees in XML, stored as radians: animation `headangle`, `torsoangle`, `tailangle`
  (NaN = "not set"), humanoid `footangle`, fish `colliderstandangle`; joint `upperlimit`
  and `lowerlimit` (converted when the joint is built); limb `constantangle` (converted on
  use).
- **Not converted** (used as radians as written): fish `footangles` values (vanilla
  writes 1.5707964 for π/2) and humanoid crouch `extraheadanglewhenstationary`,
  `extratorsoanglewhenstationary` (editor range ±360, vanilla 0.2 / 0.4; see
  `animation.md` §6.6).

---

## 2. Character root

Attributes of the file root (or `override`'s first child; for a variant, the merged
element). "Sim" = affects the simulation; "AI", "Vis", "Meta" = other specs.

| Attribute | Type | Default | Meaning | Class |
|---|---|---|---|---|
| `speciesname` | identifier | "" | species id (§1.1) | Sim |
| `humanoid` | bool | false | humanoid ragdoll and controller (`animation.md` §5) vs fish (§16) | Sim |
| `group` | identifier | "" | same non-empty group = friendly | AI |
| `tags` | identifier list | "" | species tags | AI |
| `caninteract` | bool | false | can use items | Sim |
| `canclimb` | bool | true | can use ladders (only with `caninteract`) | Sim |
| `forceslowclimbing` | bool | false | always climb with walk params | Sim |
| `needsair` | bool | false | breathes; pressure vulnerability | Sim |
| `needswater` | bool | false | dies on dry land | Sim |
| `ismachine` | bool | false | not organic | Sim |
| `husk`, `huskedspecies`, `nonhuskedspecies`, `usehuskappendage` | | false / "" | husk relations (`afflictions.md` §7.2) | Sim |
| `caneat` | bool | true | can eat (`animation.md` §16.8) | Sim |
| `eatingspeed` | float | 10 | eating forces and time | Sim |
| `disabledistance` | float px | 25 000 | disable distance (`game-loop.md` §4.1) | Sim |
| `simplephysicsdistanceindoors` | float px | 2 000 | simple physics indoors (`ragdoll.md` §10) | Sim |
| `simplephysicsdistanceoutdoors` | float px | 10 000 (default sonar range) | simple physics outdoors | Sim |
| `simplephysicsdistanceoffscreen` | float px | −1 (off) | off-screen distance, takes precedence on clients | Sim |
| `deadbuoyancymultiplier` | float | 1 | buoyancy multiplier when dead (`ragdoll.md` §7.2) | Sim |
| `noise`, `visibility` | float | 100 | AI hearing / sight ranges | AI |
| `usehumanai`, `humanaiidlebehavior`, `forceoffensivecombatbehavior`, `usepathfinding`, `pathfinderpriority`, `aiturretpriority`, `aislowturretpriority` | | | AI spec | AI |
| `sonardisruption` | float | 0 | sonar | Sim |
| `hasinfo`, `canspeak`, `displayname`, `speciestranslationoverride` | | | meta | Meta |
| `showhealthbar`, `usebosshealthbar`, `blooddecal`, `bleedparticleair`, `bleedparticlewater`, `bleedparticlemultiplier`, `hideinsonar`, `hideinthermalgoggles`, `distantsonarrange`, `soundinterval`, `drawlast`, `musictype`, `musiccommonness`, `musicrangemultiplier` | | | visuals and audio | Vis |
| `deconstructtimemultiplier`, `despawncontainer`, `unlockkillachievementforwholecrew` | | | other specs | Meta |

Read outside the parameter class, from the merged prefab element:
- `iscontainable` — default **true iff the ragdoll's total limb mass ≤ 35**;
- `disablecreaturesaving` (false), `hascharacterinfo` (false; info also when a `Heads`
  child exists);
- variant-only root `texture` on the **unmerged** variant document (default limb texture);
- vanilla variants carry `sight`/`hearing` on the root: nothing reads them there.

Child elements (names only; other specs): `health` (several allowed, chosen by weighted
random on `commonness` with the character's seeded generator; missing → error and
defaults), `ai`, `inventory` (several, weighted random), `sound`, `bloodemitter`,
`gibemitter`, `damageemitter`, `statuseffect`, `huskappendage`, `Heads`, `Vars`,
`MenuCategory`, `Pronouns`, `HeadAttachments`, `names`; and for this spec `ragdolls`/
`ragdoll` and `animations` (§4).

---

## 3. Variants

### 3.1 Character XML merge

The generic merge (`content-packages.md` §5.3) with one extra rule for `ai`: when both
the parent and the variant have an `ai` element with children, the merged children are
all parent children in order, then each variant child in order replaces the (k+1)-th
merged child with the same `tag` (k = how many variant children with that tag came
before it) or is appended when there is no such child. The parent element used is the
parent's already-merged element, so chains accumulate. The merged root keeps the
parent's element name.

Human variants: when a character is **spawned** whose direct parent (`inherit` /
`variantof`) is `human`, or whose own species is `human` while it has a variant link, an
error is printed and the spawn continues normally. The check exists only at spawn, so it
never refuses a package; a variant of a variant of `human` is not reported. Confirmed
from the source.

Rules that read the **unmerged** variant document: root `texture`; `ragdoll`
`scalemultiplier`/`texturescale`/`sourcerectscale`/`impacttolerance` (§3.3); `attack`
multipliers (`damagemultiplier`, `rangemultiplier`, `impactmultiplier`, default 1, applied
to every limb attack — `attacks-and-explosions.md`); `inventory` (replaces the parent's list when
present); `animations` `folder` (§3.4); the ragdoll lookup (§3.2).

### 3.2 Ragdoll inheritance

Inputs: species S, the character element R (for a spawned character the unmerged variant
document if it is a variant, else its own element; for preload and character info the
merged prefab element).
1. `override` root → its first child.
2. Look for a child `ragdolls`, else `ragdoll` (first match).
   - It has `path`, else `file` (content path, `%ModDir%` allowed) → that exact file for
     S (cache key = the path).
   - No path and R is a variant: `folder` empty, missing or `default` → the ragdoll
     species becomes the **root of the variant chain** (follow parents while they are
     variants); a set `folder` keeps S and resolves the folder from S's merged element.
   - No such child and R is a variant whose parent exists → the parent's result: the
     variant **shares the parent's cached instance**.
3. Otherwise the default ragdoll for (S, ragdoll species) from the folder (§4.1).

Vanilla: variants with a `ragdoll` element (Crawler_large, Crawler_hatchling,
Hammerhead_mNamed, Moloch_m, Molochblack_m, Mudraptor_hatchling, Mudraptor_pet,
Mudraptor_veteran, Tigerthresher_hatchling, Doomworm) load the base species' file as a
**separate instance** cached under the variant; variants without one (Hammerhead_m,
Hammerheadgold_m, Crawlerbroodmother_m, Fractalguardian3, Mudraptor_passive) share the
parent's. All vanilla variants are one level deep.

### 3.3 Variant scale

Applied once per ragdoll-params instance, when the ragdoll is (re)built, only for
characters with a variant document:
- child `ragdoll`, else `ragdolls` (opposite order to §3.2) of the unmerged variant root;
- `scalemultiplier` (default 1): `jointscale` and `limbscale` each multiplied, through the
  clamping setters ([0.1, 2]);
- `texturescale`, `sourcerectscale` (default 0): replace the ragdoll's value when > 0
  (visual);
- `impacttolerance`: read from child `ragdoll` only (not `ragdolls`) of the unmerged
  variant root the first time the tolerance is needed; overrides the ragdoll's value.
- Edge case: an instance shared by a parent variant and a child variant can be scaled by
  whichever builds first, so the other's multiplier never applies (no vanilla case;
  reproduce).

Examples: Crawler_hatchling 0.65 × 0.5 = **0.325** (texture scale 1.0, source rect scale
0.5); Crawler_large 0.65 × 1.3 = 0.845; Mudraptor_veteran 0.4 × 1.375 = 0.55, impact
tolerance 30 → 60; Moloch_m 1.2; Hammerhead_mNamed 1.3.

### 3.4 Animation inheritance

- Species S. For a variant, read `folder` of the unmerged variant root's `animations`
  child: empty, missing or `default` → animation species A = root of the variant chain;
  otherwise A = S.
- Fallback species F = root of the chain (S for non-variants).
- The cache key is always S, so a variant gets its own instances even when reading the
  parent's files.
- Vanilla: hatchlings, Mudraptor_pet and Mudraptor_veteran have their own folders; the
  others use the base's animations.

---

## 4. File lookup

### 4.1 Ragdoll files

- **Default name**: `<Species>DefaultRagdoll`, the species identifier with its first
  character upper-cased, the rest as written (`Crawler_hatchling` →
  `Crawler_hatchlingDefaultRagdoll`).
- **Folder** of species X: X's prefab (error and empty folder if missing); in its merged
  element child `ragdolls`, else `ragdoll`, attribute `folder` (content path); empty,
  missing or `default` → the prefab file's directory + `Ragdolls/`. Lookups go through
  the case-insensitive resolver.
- **Selection** for (S, ragdoll species RS, optional file name or path):
  1. cache `[S][key]`, key = file name, else path, else RS's default name → return;
  2. explicit path → load; failure → error and continue;
  3. folder of RS exists: list all files (non-recursive, any extension) sorted by full
     path, ordinal, ignoring case; none → error, use `<folder>/<RS>DefaultRagdoll.xml`; no
     file name → the first file whose full path **contains** the default name
     (case-insensitive), else the first file; a file name → exact name match (without
     extension, case-insensitive), else error and the default path. Missing folder →
     error, default path;
  4. load for S, cache under the key;
  5. failure: vanilla content (and a vanilla parent, if any) → the original throws (crash);
     otherwise error and the vanilla human ragdoll (humanoid) or crawler ragdoll
     (others).
- There is no random ragdoll selection in this version.
- After reading, the `limb` list is **sorted by `id`**; colliders and joints keep
  document order.

### 4.2 Animation files

- **Types**: `Walk`, `Run`, `SwimSlow`, `SwimFast`, `Crouch` (and `NotDefined`), read
  case-insensitively from the file root's `animationtype` attribute.
- **Default name** `<Species><Type>` (first character upper-cased): `HumanWalk`,
  `CrawlerSwimFast`.
- **Folder**: merged element child `animations`, `folder`; empty, missing or `default` →
  prefab file directory + `Animations`.
- **Which types exist**: humanoid — Walk, Run, Crouch, SwimSlow, SwimFast; fish —
  SwimSlow, SwimFast, and Walk/Run only when the ragdoll's `canwalk` is true (asking
  otherwise is an error returning empty params; the controller never asks). Fish have no
  Crouch. Loaded lazily on first use.
- **Selection** for (S, A, F, type T, optional file name or path):
  1. cache `[S][key]`, key = file name, else path, else A's default name, and the cached
     type equals T → return;
  2. explicit path → load; a type mismatch or failure is a queued error, continue;
  3. folder of A: list files; parse each (failures: error, skipped); keep those whose root
     (after `override`) has `animationtype` = T; sort by full path ignoring case; none →
     error. No file name → the file named exactly `<A><T>` (case-insensitive), else the
     **first** matching file; a file name → exact match, else error and the first file.
     Missing folder → error;
  4. nothing selected → `<folder of F>/<F><T>.xml`;
  5. load for S, cache. On failure an error is reported and an **unloaded** params object
     is still returned: every field is zero (not the declared default) except the NaN
     angles.
- The animation file's root element **name is irrelevant**: vanilla
  `HammerheadSwimFast.xml` has root `HammerheadSwimSlow` but `animationtype="SwimFast"`;
  `MudraptorRun.xml` has root `MudraptorWalk`. Only the file name and `animationtype`
  count.
- Extra human files (`HumanWalkDivingSuit`, `DrunkenWalk`, `Spasm`, …) are loaded only on
  request by name (temporary animation swaps, `animation.md` §3.9).
- Example of the first-of-type fallback: Spineling_morbusine points `folder` at the
  spineling's folder; no `Spineling_morbusineSwimFast.xml` exists, so the first SwimFast
  file there is used.

### 4.3 Caches

Keyed by (species S, file key); global in the original, cleared whenever any character
file loads or unloads. Abyssal: a registry resource rebuilt on content changes; filling it
in parallel is allowed only with a deterministic result (AGENTS.md §4).

### 4.4 Husk ragdolls (spawn time)

At spawn, after the character params are built and before the animation controller is
created, a husk species may take another species' ragdoll. Confirmed from the source.

1. The step runs only when the character params have `husk` true **and** either
   `nonhuskedspecies` is non-empty or `usehuskappendage` is true.
2. Matching affliction: walk the husk-type affliction prefabs (`afflictions.md` §7.2) in
   registry order, skipping those with an empty husked-species name. The candidate
   non-husked species is `nonhuskedspecies`, else the husk's species id with that
   affliction's husked-species name removed (`Humanhusk` − `husk` → `Human`). The first
   affliction whose targets contain the candidate wins and fixes the non-husked species.
3. No match → spawn-time error; the non-husked species becomes `human` (humanoid) or
   `crawler` (others), and the species name used in step 4 is replaced by the same
   value, so the spawn does not crash.
4. Ragdoll: only when the caller passed no ragdoll params and the husk is **not** a
   variant. Lookup name N = the non-husked species when `usehuskappendage` is true, else
   the husk's species (or the replacement of step 3). The default ragdoll lookup (§3.2)
   then runs with species N, ragdoll species N and the **husk's** root element (the
   unmerged variant document, else the merged element): an explicit `path`/`file` in the
   husk's `ragdolls` element is loaded with ragdoll species N; otherwise the folder of N
   is used and the file is chosen by §4.1 step 3 with N's default name.
5. The result is cached under (N, key), so vanilla Humanhusk gets **the same instance**
   as ordinary humans (cache `[human][HumanDefaultRagdoll]`), not a copy. The husk's own
   ragdoll folder is never consulted on this path. Husk appendage limbs are added when
   the ragdoll is built (`ragdoll.md`), not to the params.
6. When the step does not set the ragdoll (not a husk, a husk variant, or params passed
   in), the controller later runs the default lookup with the character's own species
   (§3.2).
7. With `hasinfo` true and no character info given, the info is created for the
   non-husked species.

Vanilla: Humanhusk (`nonhuskedspecies` human, `usehuskappendage` true, no `Ragdolls`
folder) → human ragdoll through step 4. Crawlerhusk (`nonhuskedspecies` crawler,
`usehuskappendage` false) runs steps 2–3 but loads its own ragdoll. Husk, Husk_chimera,
Husk_exosuit and Husk_prowler skip the step and use their own folders.

The client preload (§1.1 rule 8) does **not** apply these rules: preloading Humanhusk
would look in `Humanhusk/Ragdolls/`, report "invalid directory", fail to load the
default path and (vanilla) throw, which the preload turns into a second error. No vanilla
event preloads Humanhusk, so vanilla never shows these errors; a mod event that spawns
Humanhusk does (round-time errors only).

---

## 5. Animation parameters

Attributes of the animation file root. "× js" = multiplied by the ragdoll's `jointscale`
where used.

### 5.1 All types

| Attribute | Default | Notes |
|---|---|---|
| `animationtype` | NotDefined | must match the requested type |
| `movementspeed` | 1.0 | target speed, m/s (not scaled) |
| `cyclespeed` | 1.0 | cycle rate (meaning per controller, `animation.md`) |
| `headangle`, `torsoangle` | NaN | degrees → radians; NaN = not set |
| `headtorque`, `torsotorque` | 50 | |
| `foottorque` | 25 | |
| `armikstrength`, `handikstrength` | 1 | |

### 5.2 Grounded (Walk, Run, Crouch), humanoid and fish

| Attribute | Default | Notes |
|---|---|---|
| `stepsize` | (1, 1) | m, × js |
| `headposition`, `torsoposition` | 0 | m above the floor, × js |
| `stepliftheadmultiplier` | 1 | |
| `stepliftamount` | 0 | ÷ 100 → m |
| `stepliftoffset` | 0.5 | × π (phase) |
| `stepliftfrequency` | 2 | |
| `backwardsmovementmultiplier` | 0.75 | |
| `climbspeed` | 1.0 (Run 2.0) | m/s |
| `slidespeed` | 2.0 (Run 4.0) | m/s |
| `climbbodymoveforce` | 10.5 | |
| `climbbodymovedistance` | 1.0 | |
| `climbhandmoveforce` | 5.2 | |
| `climbfootmoveforce` | 10.0 | |
| `climbstepheight` | 30 (Run 60) | px (÷ 100, not × js) |

Run defaults: before reading a grounded file whose `animationtype` is `Run`, missing
`climbspeed`, `climbstepheight`, `slidespeed` default to 2, 60, 4 instead.

### 5.3 Humanoid grounded (Walk, Run, Crouch)

| Attribute | Default | Notes |
|---|---|---|
| `getupforce` | 0.3 | ÷ js on use |
| `headleanamount`, `torsoleanamount` | 0.25 | |
| `footmovestrength` | 15 | |
| `footlifthorizontalfactor` | 0 | |
| `stepsizewhenstanding` | (0, 0) | m, not scaled; (0, 0) = use 0.2 × step |
| `footangle` | 0 | degrees → radians |
| `footmoveoffset` | (0, 0) | × js |
| `legbendtorque` | 10 | |
| `handmoveamount` | (0.4, 0.15) | not scaled |
| `handmoveoffset` | (−0.15, 0) | × js |
| `handclampy` | −1 | |
| `armmovestrength`, `handmovestrength` | 1 | |
| `fixedheadangle` | true | |

Crouch only: `movedownamountwhenstationary` (0, m), `extraheadanglewhenstationary`,
`extratorsoanglewhenstationary` (0, used as radians).

### 5.4 Swim (SwimSlow, SwimFast), all

`steertorque` (25), `legtorque` (25; unused by the fish controller).

### 5.5 Humanoid swim

| Attribute | Default | Notes |
|---|---|---|
| `legmoveamount` | 0.5 | not scaled |
| `legcyclelength` | 5 | |
| `footangle` | 0 | degrees → radians |
| `handmoveamount` | (0.5, 0.1) | x/y swapped on use |
| `handcyclespeed` | 5 | degrees per tick |
| `handmoveoffset` | (0, 0) | swapped on use |
| `armmovestrength`, `handmovestrength` | 1 | |
| `fixedheadangle` | true | |

### 5.6 Fish grounded (Walk, Run)

| Attribute | Default | Notes |
|---|---|---|
| `flip` | true | |
| `flipcooldown` | 1 | s |
| `flipdelay` | 0.5 | s |
| `headmoveforce`, `torsomoveforce` | 10 | |
| `footmoveforce` | 8 | |
| `tailtorque` | 50 | |
| `legtorque` | 0 | constant leg torque |
| `colliderstandangle` | 0 | degrees → radians |
| `footangles` | empty | `id: angle, id: angle` — limb id → **radians** |
| `tailangle` | NaN | degrees → radians |

`footangles` parsing: split on `,`, each pair on `:`; a bad pair is an error and is
skipped; empty → empty map. The ids may name any limb (vanilla mudraptor lists non-foot
limbs; only foot-type limbs use them).

### 5.7 Fish swim

| Attribute | Default | Notes |
|---|---|---|
| `usesinemovement` | false | |
| `flip` | true | |
| `flipcooldown`, `flipdelay` | 1, 0.5 | s |
| `mirror`, `mirrorlerp` | true, true | |
| `waveamplitude` | 5 | × speed multiplier on use |
| `wavelength` | 10 | × js on use |
| `rotatetowardsmovement` | true | |
| `tailtorque` | 50 | |
| `tailtorquemultiplier` | 1 | |
| `footangles` | empty | as §5.6 |
| `updateanimationwhennotmoving` | false | |
| `tailangle` | NaN | |

---

## 6. Ragdoll parameters

### 6.1 Root

| Attribute | Default | Notes | Class |
|---|---|---|---|
| `limbscale` | 1 | clamped to [0.1, 2]; limb and collider sizes, pull positions | Sim |
| `jointscale` | 1 | clamped to [0.1, 2]; joint anchors, step offsets, collider height from floor, animation lengths | Sim |
| `colliderheightfromfloor` | 45 | px; sim = × 0.01 × jointscale | Sim |
| `impacttolerance` | 50 | m/s of impact before damage (variant override §3.3) | Sim |
| `canentersubmarine` | True | `False` / `True` / `Partial` (limbs may enter, collider may not) | Sim |
| `canwalk` | true | grounded animations allowed | Sim |
| `draggable` | true | | Sim |
| `mainlimb` | Torso | limb type; fallback in `ragdoll.md` §2.6 | Sim |
| `movementlerp` | 0.4 | humanoid only, read directly from the element | Sim |
| `spritesheetorientation` | 0 | degrees; decides horizontal sheets for fish flipping (`animation.md` §16.6) | Sim/Vis |
| `texture`, `color`, `texturescale` (1), `sourcerectscale` (1) | | drawing | Vis |

### 6.2 `collider` (any number, document order)

`name` (default "Main Collider" for the first, "Secondary Collider" after), `radius`,
`height`, `width` (px, 0), `bodytype` (Dynamic). Index 0 is active; others are created
with physics disabled; humanoids switch to index 1 when crouching (`ragdoll.md` §2.3–2.4).

### 6.3 `limb` (sorted by `id`)

Limb types: None, LeftHand, RightHand, LeftArm, RightArm, LeftForearm, RightForearm,
LeftLeg, RightLeg, LeftFoot, RightFoot, Head, Torso, Tail, Legs, RightThigh, LeftThigh,
Waist, Jaw. "Leg parts" = LeftFoot, LeftLeg, LeftThigh, RightFoot, RightLeg, RightThigh.

| Attribute | Default | Notes | Class |
|---|---|---|---|
| `id` | −1 | index; ids must be exactly 0…N−1 (§9) | Sim |
| `type`, `secondarytype` | None | role; secondary used by ladders | Sim |
| `scale` | 1 | × ragdoll `limbscale` for size and pull position | Sim |
| `radius`, `width`, `height` | 0 | px; shape per `physics.md` §3.1 | Sim |
| `density` | 10 | floored at 0.01 | Sim |
| `friction` | 0.3 | | Sim |
| `restitution` | 0.05 | | Sim |
| `angulardamping` | 7 | | Sim |
| `ignorecollisions` | false | category and mask none | Sim |
| `pullpos` | (0, 0) | px, × limb scale; pull anchor | Sim |
| `stepoffset` | (0, 0) | px, × 0.01 × jointscale; fish foot offset | Sim |
| `refjoint` | −1 | joint index for the fish foot base x | Sim |
| `mouthpos` | (0, 0) | relative to half size; eating | Sim |
| `eattorque`, `eatimpulse` | 50, 2 | eating | Sim |
| `steerforce` | 0 | swim steering force | Sim |
| `flip` | true | limb flips with the character | Sim |
| `hide` | false | not drawn; invalid as main limb | Sim/Vis |
| `constanttorque` | 0 | `animation.md` §3.8 | Sim |
| `constantangle` | 0 | degrees, converted on use | Sim |
| `ignoreconstantangle`, `onlyapplyconstanttorquewhenmoving` | false | | Sim |
| `applytailangle`, `applysinemovement` | false | fish tail rules | Sim |
| `sinefrequencymultiplier`, `sineamplitudemultiplier` | 1 | | Sim |
| `canentersubmarine` | true | only with ragdoll `Partial` | Sim |
| `severedfadeouttime` | 10 | s | Sim/Vis |
| `healthindex` | 0 | `character-health.md` | Sim |
| `attackpriority`, `attackforcemultiplier` | 1, 1 | AI spec; force on attack (`attacks-and-explosions.md`) | Sim |
| `minseverancedamage` | 1 | damage after resistances a hit must reach to sever this limb (`prosthetics.md` §2.1) | Sim |
| `minseverancedamagebelowzerovitality` | −1 | replaces the above while vitality < 0, only when ≥ 0 | Sim |
| `canbeseveredalive` | true | may be cut off while alive (never the main limb; leg parts and waist of a walking character only with `allowseveringlegs`, `prosthetics.md` §1.2) | Sim |
| `isamputable` | false | deliberate removal allowed; also lifts the limb-level alive block (`prosthetics.md` §2.1 step 4) | Sim |
| `blinkfrequency` (0), `blinkdurationin`/`out`, `blinkholdtime`, `blinkrotationin`/`out`, `blinkforce`, `onlyblinkinwater`, blink texture fields | | blinking (UNVERIFIED physical effect, §11) | Vis |
| `name`, `notes`, `spriteorientation`, `mirrorvertically`, `mirrorhorizontally`, `inheritlimbdepth`, `inherithiding` | | | Vis/Meta |

Limb children (names only): `sprite`, `damagedsprite`, `deformablesprite`,
`decorativesprite`, `conditionalsprite`, `attack` (first only), `damagemodifier`,
`sound` (first only), `lightsource` (first only), `statuseffect`, plus client-only
`randomcolor`, `tintmask`, `huskmask`.

### 6.4 `joint` (document order)

| Attribute | Default | Notes |
|---|---|---|
| `limb1`, `limb2` | −1 | limb ids of body A and body B |
| `limb1anchor`, `limb2anchor` | (1, 1) | px, × joint `scale` × ragdoll `jointscale` |
| `limitenabled` | true | |
| `lowerlimit`, `upperlimit` | 0 | degrees; NaN → 0 |
| `stiffness` | 0.25 | revolute motor max torque |
| `scale` | 1 | anchor scale |
| `weldjoint` | false | weld instead of revolute |
| `canbesevered` | true | the joint can break at all |
| `canbeseveredalive` | true | the joint can break while the character lives (any source) |
| `severanceprobabilitymodifier` | 0 | multiplies the sever probability of **damage** while alive (0 → damage never breaks it alive); `prosthetics.md` §2.1 |
| `breaksound` | `gore` | damage sound type on breaking (`world-audio.md` §8.5); `none`/empty = silent |
| `name`, `clockwiserotation` | | editor |

---

## 7. Real values (vanilla 1.15.40.0, for tests)

Masses are computed from the shape rules (`physics.md` §3.1: capsule = rectangle 2r×h plus
two full circles) and are UNVERIFIED until the physics parity harness confirms them. Tests
read the values from the install; these tables are for reasoning and worked examples.

### 7.1 Human

Character: `humanoid` true, `caninteract` true, `needsair` true, `noise` and
`visibility` 150, `simplephysicsdistanceoffscreen` 500, ragdoll and animation folders
default.

Ragdoll root: `limbscale` 0.5, `jointscale` 0.5, `colliderheightfromfloor` 140 (→ 0.70
m), `impacttolerance` 7.5, `canentersubmarine` True, `canwalk` true, `mainlimb` Torso,
`spritesheetorientation` 180. Colliders: (r 30, h 110) → capsule r 0.15 h 0.55 m;
crouch (r 30, h 80) → r 0.15 h 0.40 m.

| id | type | r | w | h | ρ | scale | shape | mass kg |
|---|---|---|---|---|---|---|---|---|
| 0 | Torso | 30 | | 70 | 10 | 1 | capsule | 2.464 |
| 1 | Head | 45 | | | 10 | 0.5 | circle | 0.398 |
| 2, 4 | Right/LeftArm | | 30 | 77 | 12 | 1 | rect | 0.693 |
| 3, 5 | Right/LeftHand | | 26 | 40 | 12 | 1 | rect | 0.312 |
| 6, 9 | Left/RightThigh | | 40 | 96 | 12 | 1 | rect | 1.152 |
| 7, 10 | Left/RightLeg | | 30 | 73 | 12 | 1 | rect | 0.657 |
| 8 | LeftFoot | 12 | 32 | | 10 | 1 | h-capsule | 0.418 |
| 11 | RightFoot | 12 | 32 | | **12** | 1 | h-capsule | 0.502 |
| 12 | Waist | 25 | | | 10 | 1 | circle | 0.491 |
| 13, 14 | Left/RightForearm | | 26 | 55 | 12 | 1 | rect | 0.429 |

Arms, hands and forearms have `angulardamping` 50, the waist 1000. Total ≈ 10.76 kg.
Joints (limits in degrees, stiffness): torso–head −20…45 (0.5); torso–waist weld;
waist–thighs −12…45; thigh–shin −145…−5; shin–foot −70…30; torso–upper arms limit
**disabled** (0.5); upper arm–forearm 5…170 (0.2); forearm–hand −30…10 (0.5); others
0.25.

Animations: see `animation.md` §19.3.

### 7.2 Crawler

Ragdoll root: `limbscale`/`jointscale` 0.65, `colliderheightfromfloor` 40,
`impacttolerance` 10, `canwalk` true, `mainlimb` Torso, `spritesheetorientation` 90.
Collider (r 50, h 120) → r 0.325 h 0.78. 18 limbs: head circle (steerforce 10), torso
horizontal capsule (r 55, w 1.7 — horizontal because width > height = 0; steerforce 0.1),
six tail rectangles, jaw (ignorecollisions), two RightThigh, two RightLeg, two RightFoot
(the claws; `flip` false; `refjoint` 0), three hidden attack limbs. Several types repeat:
type lookups return the lowest id. Total ≈ 23.10 kg.

| | Walk | Run | SwimSlow | SwimFast |
|---|---|---|---|---|
| movementspeed | 1.5456 | 5.0244 | 4 | 8 |
| cyclespeed | 3.7959 | 2 | 5 | 5 |
| stepsize | 0.4575, 0.5592 | 0.5483, 0.3785 | | |
| head / torso position | 1.1997 / 0.7075 | 0.7994 / 0.9479 | | |
| head / torso angle | 0 / 12 | 7 / 4 | 141 / 67 | 151 / 59 |
| colliderstandangle | 90 | 90 | | |
| steplift amount / offset / freq | 20 / 0.6 / 1 | 20 / 0.5 / 1 | | |
| flip cooldown / delay | 3 / 1 | 1 / 0.5 | 2 / 0.3 | 1 / 0.2 |
| steertorque | | | 10 | 10 |
| waveamplitude / wavelength | | | 5.6943 / 40.9427 | 17.9574 / 36.3912 |
| mirror / rotatetowardsmovement | | | false / true | false / true |

Severance data (`prosthetics.md` §2.1; worked example `attacks-and-explosions.md` §11
item 8): no `<health>` `allowseveringlegs` (false) → leg parts cannot be severed alive
however the limbs are set. `minseverancedamage`: head and torso 8, tail limb 2 (id 2) 4,
others 3; no below-zero values; `canbeseveredalive` true on every limb; `severedfadeouttime`
10. Joints (limb1 → limb2, `canbeseveredalive`, modifier): head 0 → torso 1 (false, 0.25);
torso → tail 2 (false, 0); tail 2 → 3 (false, 0.1); 3 → 4, 4 → 5, 5 → 6, 6 → 7 (true; 0.2,
0.3, 0.4, 0.5); head → jaw 8 (true, 1); both legs torso → thigh (9, 13), thigh → shin
(10, 12), shin → claw (15, 11) (all false, 1 except 9 → 10 with 0); the three attack limbs
→ head have `canbesevered` false. The head has id 0, so hits on it sever the joints whose
**limb1** is the head (head–torso, head–jaw).

### 7.3 Mudraptor

Root: scales 0.4, `colliderheightfromfloor` 170, `impacttolerance` 30, `canwalk` true.
Collider (r 80, h 300) → r 0.32 h 1.2. 31 limbs (armour limbs with ρ 0.1, a hidden
attack limb), feet with `stepoffset` and `refjoint` 4, tails with `applytailangle`.
Total ≈ 24.49 kg. Walk speed 1.8, Run 7.0, SwimSlow 2.5, SwimFast 6.5; cyclespeed
0.42 / 0.27; `colliderstandangle` 90; swim `mirror` true. `MudraptorRun.xml` has root
element `MudraptorWalk`.

### 7.4 Hammerhead

Root: scales 1, `impacttolerance` 75, `canentersubmarine` False, `canwalk` false,
`spritesheetorientation` 90. Collider (r 80, h 300) → r 0.8 h 3.0 → 88.21 kg. Limbs:
head rect 170×140 ρ **50** (119 kg), torso 150×150 (22.5), tails 100×120 (12), 200×80
(16), 290×40 (11.6), arm and claw limbs ρ 1 (two with `constanttorque` 100), fins
(ignorecollisions). Total ≈ 197.8 kg. Only SwimSlow (speed 8, steertorque 40, wave 18 /
145) and SwimFast (12, wave 86.0986 / 124.1194); head/torso/tail angle 90; `flip` and
`mirror` false.

### 7.5 Husk

Humanoid; ragdoll like the human (scales 0.5, colliders as human, tolerance 7.5) with
capsule arms/legs, head scale 0.65 and eight ovipositor limbs (ignorecollisions).
`forceslowclimbing` true. Walk speed 0.4647, Run 2.3546 (`backwardsmovementmultiplier`
**0**), Crouch 0.7041, SwimSlow 0.6258, SwimFast 2.5. `HuskSwimSlow.xml` root element is
misspelt (irrelevant).

### 7.6 Moloch

Root: scales 1, `impacttolerance` 100, cannot enter subs, cannot walk. Collider circle r
3.6 m. Core circle r 3.0 (282.7 kg), welded shell pieces, three four-segment tentacles and
a seven-segment skirt (ρ 1). Total ≈ 1119 kg. SwimSlow speed 2 with
`rotatetowardsmovement` **false** and `usesinemovement` true; SwimFast 6.5.

### 7.7 Variants (all `inherit`, one level)

| Variant | Parent | Unmerged `ragdoll` | Own animations |
|---|---|---|---|
| Crawler_hatchling | Crawler | × 0.5, texture scale 1.0, source rect 0.5 | yes |
| Crawler_large | Crawler | × 1.3 | no |
| Crawlerbroodmother_m | Crawlerbroodmother | — (shares) | no |
| Doomworm | Endworm | × 1.5 | no |
| Fractalguardian3 | Fractalguardian2 | — | no |
| Hammerhead_m | Hammerhead | — | no |
| Hammerhead_mNamed | Hammerhead | × 1.3, root `texture` | no |
| Hammerheadgold_m | Hammerheadgold | — | no |
| Moloch_m, Molochblack_m | Moloch, Molochblack | × 1.2 | no |
| Mudraptor_hatchling, Mudraptor_pet | Mudraptor_unarmored | × 0.5, × 0.7 | yes |
| Mudraptor_passive | Mudraptor | — (root `texture`) | no |
| Mudraptor_veteran | Mudraptor | × 1.375, impact tolerance 60 | yes |
| Tigerthresher_hatchling | Tigerthresher | × 0.5 | yes |

Crawlerhusk, Hammerheadgold, Mudraptor_unarmored and Humanhusk are separate species, not
variants. Humanhusk has no `Ragdolls` folder; it gets the human ragdoll (shared instance)
at spawn through the husk rules of §4.4 (confirmed from the source).

---

## 8. Humans and monsters: what differs

| | Humanoid (`humanoid` true) | Fish (`humanoid` false) |
|---|---|---|
| Controller | humanoid (`animation.md` §5–§15) | fish (§16) |
| Animation types | Walk, Run, Crouch, SwimSlow, SwimFast | SwimSlow, SwimFast; Walk, Run if `canwalk` |
| Colliders | usually two (stand, crouch) | usually one |
| Grounded params | humanoid set (§5.3) | fish set (§5.6) |
| Swim params | legs and hands (§5.5) | sine wave, tail, mirroring (§5.7) |
| Facing | cursor or AI; flip immediately | flip state machine with delay/cooldown |
| Pressure | per health params | pressure protection set to the maximum (character spec) |
| Eating | no | `caneat` |
| Cursor dead zone, crouch, CPR, dragging | yes | no (fish drag by eating) |
| Temporary speed limit max | 0.8 land / 0.5 water | 0.5 land / 0.9 water |

---

## 9. Errors and Abyssal's policy

The original's behaviour per case; Abyssal reports every case with the error channel
(`content-packages.md` §6). During **content loading**, any console error fails the whole
package in the original (`content-packages.md` §6.3). For characters the only
content-load errors are the §1.1 rules 2–5 failures (and generic prefab-registry errors
such as duplicate base definitions, `content-packages.md`). Everything else in this
spec happens later and never refuses a package: character params, the husk step (§4.4)
and the ragdoll and animation lookups run at spawn; the client ragdoll preload runs at
round start (§1.1 rule 8). Confirmed from the source. Abyssal resolves and validates
every species' default ragdoll and animation set at content load (so the user sees
errors early) but reports those findings as **non-refusing** (deferred) errors, refuses
the package only for the content-load cases, and otherwise applies the original's
fallback while reporting.

| Case | When (original) | Original |
|---|---|---|
| unreadable character file, no species name, duplicate file | content load | error, not registered (package fails) |
| deprecated `name` | content load | warning, accepted |
| no `health` child | spawn | error, defaults |
| human variant (§3.1) | spawn | error, continues |
| husk without a matching husk affliction (§4.4) | spawn | error, human/crawler ragdoll |
| any ragdoll or animation case below | spawn, or round start for the client preload | as listed |


| Case (spawn / preload time) | Original |
|---|---|
| bad attribute value | §1.2 |
| ragdoll folder missing, empty, named file missing | error, default path |
| ragdoll fails to load: vanilla | crash at spawn (in the preload: caught, two errors); Abyssal: error for that species, never a crash |
| ragdoll fails to load: mod | error, human/crawler fallback ragdoll |
| invalid limb or collider size (no radius and not both width and height) | error, radius set to 10 px (`ragdoll.md` §2.1) |
| limb id < 0, > 255 or ≥ limb count | exception: the character cannot be created |
| joint limb index out of range | error, joint skipped |
| no valid main limb | error, limb 0 |
| animation folder/type/file missing | error, fallbacks (§4.2) |
| animation load failure | error, zero-valued params |
| bad `footangles` pair | error, pair skipped |
| fish Walk/Run with `canwalk` false | error, empty params |

---

## 10. Test plan

Hand-written fixtures: a minimal character file (with `SpeciesName` in mixed case, an
`override`-wrapped copy), a ragdoll with three limbs (capsule torso, circle head,
rectangle arm), two colliders and two joints (revolute −30…60°, weld), an animation set
(Walk; Run without climb attributes; SwimSlow; SwimFast in a file whose root name differs
from its type), a variant with `ragdoll scalemultiplier` and `animations folder`, a
variant with no children.

Unit tests:
1. Defaults for missing attributes; ignored unknown attributes; case-insensitive names.
2. Clamps: `limbscale` 0.05 → 0.1, 3 → 2; variant multiply then clamp.
3. Degree → radian conversion and NaN handling; `footangles` kept as radians; crouch
   extras not converted; `constantangle` converted on use.
4. Run climb defaults (2 / 60 / 4).
5. Invalid vector → (0, 0) with an error; invalid enum → default with an error.
6. Ragdoll lookup: capitalised default name; substring match vs first file; explicit
   `path`; missing folder → default path; limb list sorted by id.
7. Animation lookup: filter by `animationtype`, exact-name preference, first-of-type
   fallback, root element name ignored.
8. Caches: a scaled variant gets its own instance; a root-only variant shares the
   parent's; the shared-instance scale edge case.
9. Variant `ai` merge by `tag`.
10. Husk step (§4.4): fixtures `Base` (own ragdoll), `Basehusk` (`husk`,
    `nonhuskedspecies` base, `usehuskappendage` true, no ragdoll folder) and a husk
    affliction targeting `base`: the husk resolves to the very same instance as `Base`;
    with `usehuskappendage` false it uses its own folder; without a matching affliction
    → error and the human/crawler ragdoll; a husk variant skips the step.
11. Error timing (§9): a mod with a missing `health` child, a human variant and a broken
    ragdoll file is **not** refused at content load; the errors appear at spawn.

Parity (`#[ignore]`, needs `ABYSSAL_GAME_DIR`): load every vanilla character and compare
the resolved ragdoll and animation files per species and the post-scale `limbscale` /
`jointscale` against a table produced from the original's log lines; dump body masses
of a spawned human, crawler and hammerhead to confirm §7.

## 11. Open questions / UNVERIFIED

1. Computed limb masses (§7) — confirm with a body dump in the original.
2. Shared-instance variant-scale edge case (§3.3) — test with a two-level variant mod.
3. ~~Humanhusk ragdoll route~~ — resolved from the source (§4.4). Parity check: spawn a
   Humanhusk and read the ragdoll log line (expected: `Human/Ragdolls/HumanDefaultRagdoll.xml`).
4. Whether blink rotation is applied physically (torque) or only to sprites — needed only
   for mods with blinking limbs; check `Limb` blink code.
5. ~~Whether the client preload's errors fail a mod package~~ — resolved: the preload runs
   at round start, outside content loading, so its errors never refuse a package
   (§1.1 rule 8, §9).
6. Joint `clockwiserotation` consumer (believed editor-only).

## Ledger notes (to apply)

- `S/Characters/Params/EditableParams.cs` — studying, reference: "Defaults then case-insensitive attributes; unknown attributes ignored. (spec: docs/specs/character-params.md §1.2)"
- `S/Characters/Params/CharacterParams.cs` — studying, reference: "Root attributes, sub-element names, variant ai merge by tag, unmerged variant document. (spec: docs/specs/character-params.md §2–§3)"
- `S/Characters/Params/Ragdoll/RagdollParams.cs` — studying, reference: "Ragdoll root/collider/limb/joint fields, file lookup and cache, variant scale and impact tolerance. (spec: docs/specs/character-params.md §3.2–§3.3, §4.1, §6)"
- `S/Characters/Params/Animation/AnimationParams.cs` — studying, reference: "Animation types, grounded/swim fields, lookup by animationtype, run defaults, footangles format. (spec: docs/specs/character-params.md §4.2, §5)"
- `S/Characters/Params/Animation/HumanoidAnimations.cs` — studying, reference: "Humanoid walk/run/crouch/swim fields; crouch extra angles unconverted. (spec: docs/specs/character-params.md §5.3, §5.5)"
- `S/Characters/Params/Animation/FishAnimations.cs` — studying, reference: "Fish walk/run/swim fields; walk only with canwalk. (spec: docs/specs/character-params.md §5.6–§5.7)"
- `S/Characters/CharacterPrefab.cs` — add to notes: "species id from speciesname/name, variant chain root (spec: docs/specs/character-params.md §1.1, §3)"
- `S/ContentManagement/ContentFile/CharacterFile.cs` — add to notes: "cache clearing on load/unload, override root, client ragdoll preload at round start (spec: docs/specs/character-params.md §1.1)"
- `S/Characters/Character.cs` — add to notes: "spawn-time params build, human-variant error, husk ragdoll step (spec: docs/specs/character-params.md §1.1, §3.1, §4.4)"

## Implementation status (Abyssal)

Implemented in `crates/abyssal-content/src/characters/` (from this spec only):
`read.rs` (§1.2 field reading), `params.rs` (§2, §3.1 variant-only reads), `ragdoll.rs`
(§6, §3.3 scale, §9 build checks, shape and mass rules), `animation.rs` (§5, §4.2 step 5),
`lookup.rs` (§3.2, §3.4, §4.1–§4.3, §4.4 step 4), `husk.rs` (§4.4 steps 1–3 and the husk
affliction input), `mod.rs` (registry, §1.1, overrides, variant merge with the `ai` rule,
spawn ragdoll per species, `build_from_reports`). Entry points:
`abyssal_content::characters::build_from_reports` → `CharacterPrefabs`;
`CharacterPrefabs::build_with_husks` (fixtures; `build` = no husk afflictions).

- **Done**: species identifiers, `override` roots, duplicate files and base definitions,
  overrides by package index, variants (generic merge + `ai` by `tag`, parent's root
  name, missing parent / cycle hide the variant), every field and default of §2 (body
  and movement fields; AI/visual/meta attributes stay in `CharacterPrefab::element`),
  §5, §6 (Sim fields plus `texture`, `color`, `texturescale`, `sourcerectscale`,
  `blinkfrequency`; the other visual limb attributes stay in `LimbParams::element`),
  degree conversion on defaults and values, the unconverted quirks (fish `footangles`,
  crouch extra angles), `constantangle` and joint limits converted on use (NaN → 0),
  scale clamps through the setters, Run climbing defaults, the ragdoll and animation
  lookups with their caches keyed by (species, key), shared vs separate variant ragdoll
  instances, unloaded animation params, the human/crawler fallback for mod ragdolls.
  `RagdollBuilds` applies the variant scale once per instance, by whichever variant
  builds first (§3.3 edge case). `iscontainable` default from the computed total limb
  mass. Requests by file name (`request_animation`, `request_ragdoll`) use the same caches.
- **Husk step (§4.4)**: `CharacterPrefab::ragdoll` is the instance a spawned character
  gets: for a non-variant husk the step applies to (trigger of step 1), the lookup with
  species and ragdoll species N and the husk's own element (explicit `path`/`file` loaded
  for N, else N's folder), cached under N — vanilla Humanhusk gets Human's instance;
  otherwise the §3.2 default lookup (Crawlerhusk, Husk, Husk_chimera, Husk_exosuit,
  Husk_prowler, husk variants). `CharacterPrefab::non_husked` holds the species of steps
  2–3 (also for husk variants). The affliction check needs husk afflictions, which have no
  registry in this crate yet: it is an **input** (`HuskAffliction`: identifier,
  `huskedspeciesname`, `targets`, registry order). `build_from_reports` reads it from
  the reports' `Afflictions` files (`HuskAffliction::from_reports`, a minimal reader
  following `afflictions.md` §1–§2.3: `Husk`/`AfflictionHusk` elements, `Afflictions`
  and `Override` containers, first definition fixes the position, an override replaces it
  in place, other duplicates ignored); replace it with the affliction registry when that
  exists. `CharacterPrefabs::build` passes no afflictions, so every husk the step applies
  to gets the step 3 error and replacement.
- **Error classes** (§9): `errors` = only what the original prints while loading content
  (refuses the package): §1.1 failures, duplicate base definitions, missing variant
  parents / cycles. `deferred_errors` = spawn-time and round-start errors with a fallback,
  never refusing: character value errors, missing `health`, human variants (direct parent
  `human`, or own species `human` with a variant link), the husk step's missing
  affliction, every ragdoll lookup/load/value error (including the vanilla "crash", for
  which the species gets no ragdoll), ragdoll build checks (§9 limb ids, sizes, joint
  indices, no valid main limb), all animation errors. `warnings`: deprecated `name`.
- **Tests**: 19 unit tests with hand-written fixtures covering §10 items 1–11 (items 10
  and 11: `husk_step_*`, `spawn_time_errors_do_not_refuse_the_package`), plus 2 in
  `husk.rs`; `#[ignore]` install test `characters_load_without_errors`
  (`crates/abyssal-content/tests/real_install.rs`): 86 species (73 vanilla + 13 Home &
  Harbor), 79 ragdoll instances, 250 animation instances, zero errors of any class; checks
  the §7 values (incl. computed total masses 10.76 / 23.10 / 24.49 / 197.8 / 1119 kg),
  variant scales, shared/separate instances, Humanhusk sharing Human's instance
  (`[human][humandefaultragdoll]`), Crawlerhusk's own instance with non-husked `crawler`,
  the other husks skipping the step, and the Spineling_morbusine fallback.

Assumptions (verify with the parity harness):
1. Husk step details not fixed by §4.4: the husked-species name is removed from the
   species id case-insensitively, every occurrence; "targets contain" compares ignoring
   case and an empty `targets` list contains nothing; a lookup name N without a prefab
   reports an error, tries `<N>DefaultRagdoll.xml` (empty folder) and then follows §4.1
   step 5 for the husk (vanilla: no ragdoll; mod: human/crawler copy cached under N).
   Errors of the husk lookup are attributed to the husk's package.
2. `[Serialize]` enums also accept a number when it is the index of a declared name;
   other numbers are errors.
3. `footangles`: whitespace around ids and angles is allowed; a repeated id replaces the
   earlier angle; an empty segment (e.g. a trailing comma) is a bad pair.
4. Ragdoll and animation files whose root is `override` are read from its first child
   (spec says so only for animation filtering).
5. The mod-ragdoll fallback (§4.1 step 5) is a copy of the human/crawler default
   instance, cached under the failing species' key.
6. "Vanilla content" (§4.1 step 5) = the vanilla core package; DLC packages fall back
   like mods.
7. The deprecated `name` attribute, when non-empty, replaces `speciesname` (literal
   reading of §1.1 rule 5).
8. The ragdoll resolved at content load stands for both the spawn lookup and the client
   preload (§1.1 rule 8); the preload's own route (no husk step, merged element) is not
   modelled separately. Its errors are round-time ones, so this only affects which
   messages a mod husk would also print at round start.
9. Fish Crouch and `NotDefined` requests are errors returning unloaded params, like fish
   Walk/Run with `canwalk` false.

Changed after the spec update (Answers below): the provisional Humanhusk rule ("husk +
`nonhuskedspecies` + own ragdoll folder missing → separate instance under the husk") is
gone, replaced by §4.4 (Humanhusk now shares Human's instance: 79 instead of 80
instances); ragdoll lookup errors moved from `errors` to `deferred_errors`; the
human-variant check also covers a `human` species with a variant link.

Answers (from the reference, spec updated):
- Humanhusk / old assumption 1: the real route is §4.4 (spawn-time husk step, triggered by
  `husk` + `usehuskappendage`, needs a matching husk affliction, and **shares** the
  non-husked species' cached instance). Implemented.
- Human variant: spawn only (§3.1, §9) — deferred, as implemented.
- Missing `health`: spawn only (§1.1 rule 7, §9) — deferred, as implemented.
- Preload: runs at round start, not at content load; its errors never refuse a package
  (§1.1 rule 8, §9). Ragdoll-file errors now go to `deferred_errors`.
