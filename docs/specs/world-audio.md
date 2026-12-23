# World audio (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the original
client's **in-world (positional) sound**: the listener, how a positional sound is started,
attenuated, panned, muffled and limited; the remaining kinds of the sounds file (damage,
flow, splash, fire, water ambience, generic tags) and how they are chosen; `<Sound>`
elements on item components, status effects and characters; the ambience, water-flow and
fire loops; footsteps, impacts and splashes; and the in-game part of music selection.
Extends `audio.md`, which owns the content loading of sounds files (§2), categories and
the gain chain (§3), the playback engine (§7: pools, buffered/streamed, decoding) and the
menu part of music (§5). Written in our own words; no code copied.

"Derived" = follows from reading the reference source; nothing here has been heard or
measured in the running game yet (§20 lists the checks).

Related specs: `audio.md` (§2 content, §3 gain chain and dynamic range compression, §5
music state machine, §7 engine), `fire.md` §14.3 (fire loop contributions; summarised in
§12 here), `hull-water.md` (§5.3 smoothed flow force, §4 gap links), `doors.md` (§14
hull-to-hull path rule, §5 door state changes and sounds), `status-effects.md` §12.1 (effect sounds),
`wall-damage.md` (§4.2 step 4 structure damage sounds, §12 wall impact sound),
`attacks-and-explosions.md` (attack structure sound type, `PlayDamageSounds`),
`animation.md` §18 (step events), `ragdoll.md` (§8.3 impacts, §7.3 splash, §9.5 joint break),
`power.md` (§5.2 power-on sound, §7.3 junction-box zap), `pumps-vents-oxygen.md` (pump and
vent volume properties), `engine-steering.md`, `reactor.md`, `sonar.md`, `turrets.md`,
`handheld-weapons.md`, `projectiles.md`, `afflictions.md` §7.3 (psychosis),
`character-params.md` (character `sound` elements), `random.md` (unsynced stream),
`game-loop.md` (frame and fixed-step order).

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

## Sources

- `C/Sounds/SoundPlayer.cs` (positional play entry points, range gate, muffle decision,
  water ambience, flow, fire, random ambience, hull creaks, splash and damage sound
  selection, in-game music type selection, noise loop and intensity layers)
- `C/Sounds/SoundManager.cs` (listener position and orientation, distance model, source
  pools, instance counting, category muffle, fade-out-and-dispose thread)
- `C/Sounds/SoundChannel.cs` (per-channel position, near/far, gain, pitch clamp, muffle
  swap, property order on start)
- `C/Sounds/Sound.cs` (play overloads, instance limit, base gain/near/far)
- `C/Sounds/SoundPrefab.cs` (damage sound attributes, ordered flow/splash lists, single
  prefab selectors, generic tag lookup)
- `C/Map/RoundSound.cs` (`<Sound>` element attributes, frequency range, volume property,
  loading and per-file sharing)
- `C/Items/Components/ItemComponent.cs` (`ItemSound`, selection modes, one-shot and
  looping item sounds), `S/Items/Components/ItemComponent.cs` (`IsActive` setter,
  `UpdateBroken`, `ManuallySelectedSound`), `S/Items/Item.cs` (per-frame sound driver,
  `OnBroken`, `OnUse`/`OnSecondaryUse`/treatment triggers, splash trigger),
  `C/Items/Item.cs` (item impact sound, splash, sound-update registration),
  `S/Enums.cs` (`ActionType` names and numbers)
- Item components with their own sound logic (client and shared partials): `Door`,
  `Turret`, `Powered`, `Reactor`, `Engine`, `Pump`, `Sonar`, `Fabricator`,
  `Deconstructor`, `ElectricalDischarger`, `Holdable`, `RangedWeapon`, `MeleeWeapon`,
  `RepairTool`, `Throwable`, `Projectile`, `Pickable`, `Controller`, `Wearable`, `Rope`,
  `SwappableProsthetic`, `Repairable`, `LightComponent`, `DockingPort` (§6.7)
- `C/StatusEffects/StatusEffect.cs` (effect sounds; with `status-effects.md` §12.1)
- `C/Characters/CharacterSound.cs`, `C/Characters/Character.cs` (character sound
  states, interval gate, idle/attack/damage/die triggers, implode),
  `S/Characters/Params/CharacterParams.cs` (`SoundParams`, `SoundInterval`, music
  parameters), `C/Characters/CharacterNetworking.cs` (attack sound on a received attack
  target), `S/Characters/AI/EnemyAIController.cs`, `S/Characters/AI/PetBehavior.cs`,
  `S/Characters/Health/Afflictions/AfflictionHusk.cs` (other triggers)
- `C/Characters/Animation/Ragdoll.cs` (limb hit sound, water footsteps, wearable step
  sounds, impact damage sound, splash), `S/Characters/Animation/Ragdoll.cs` (impact
  handling, splash trigger), `S/Characters/Animation/HumanoidAnimController.cs`,
  `S/Characters/Animation/FishAnimController.cs`, `S/Characters/Animation/AnimController.cs`
  (step and ladder sounds), `S/Characters/Params/Ragdoll/RagdollParams.cs` (limb
  `sound` sub-element), `C/Characters/Limb.cs` (damage sound type, sound interval),
  `S/Characters/Limb.cs` (attack hit sound throttle)
- `C/Characters/Attack.cs` (attack sound), `C/Map/Explosion.cs`, `S/Map/Explosion.cs`
  (explosion sounds, `PlayDamageSounds`)
- `C/Map/SubmarineBody.cs`, `S/Map/SubmarineBody.cs` (collision and depth damage sounds),
  `S/Map/Submarine.cs` (`AtDamageDepth`, `AtCosmeticDamageDepth`, `IsAboveLevel`,
  `AtEndExit`), `C/Map/Structure.cs`, `S/Map/Structure.cs` (wall damage sounds; with
  `wall-damage.md`)
- `S/Map/Hull.cs` (`GetApproximateDistance`, `FindHull`), `S/Map/Gap.cs` (smoothed flow
  force, room-to-room)
- `C/Characters/Health/AfflictionPsychosis.cs` (fake flood and fake impact sounds)
- `C/Map/Levels/LevelObjects/LevelObject.cs` (level object sounds)
- `C/Camera.cs` (listener position per frame), `C/Screens/GameScreen.cs`,
  `S/Screens/GameScreen.cs` (listener update, category muffle reset), `C/GameMain.cs`
  (update order)
- `S/Map/Levels/LevelGenerationParams.cs` (`WaterAmbienceVolume`,
  `PlayNoiseLoopInOutpostLevel`)
- `C/GUI/DeathPrompt.cs`, `C/GameSession/RoundSummary.cs`,
  `C/GameSession/GameModes/SinglePlayerCampaign.cs`,
  `C/GameSession/GameModes/MultiPlayerCampaign.cs`, `C/Screens/CampaignEndScreen.cs`,
  `C/Events/Missions/EndMission.cs` (music override types)
- `Barotrauma/BarotraumaServer/ServerSource/` (checked: no sound code at all)
- Install: `Content/Sounds/sounds.xml`, `DLC/Home & Harbor/Content/Sounds.xml`,
  `Content/Items/**/*.xml`, `Content/Characters/**/*.xml`, level generation parameters
  (survey in §2.6 and §6.9)

---

## 1. Scope, terms, client vs. server

- **Everything in this spec runs on the client only.** The dedicated server has no sound
  code; no network message carries a sound. A multiplayer client plays world sounds from
  its own simulation and from replicated state (item `IsActive`, door state, condition,
  character attacks received as entity events, fires, gap flow). Single player runs the
  client path for everything.
- **Positional sound**: a channel with a world position (z = 0) and a near/far distance
  pair (`audio.md` §1). **Non-positional**: listener-relative at the origin (UI, music,
  water ambience).
- **Range** R of a request: the far distance; near = 0.4 R unless stated.
- **Tag sound**: a sound-file element looked up by element name (§2.1).
- **Round sound**: a `<Sound>` element inside an item component, status effect, character,
  attack, affliction or level object file (§5).
- **Controlled character**: the character the local player controls, if any. Many rules
  below use it; with none (spectator, free camera, editor test without a character) they
  take the fallback stated.
- All randomness here uses the **unsynced** stream (`random.md`): nothing in audio is
  compatibility-critical.

## 2. Sound-file kinds used in the world

### 2.1 Generic tag lookup

A **tag** is an element name. Looking up a tag returns one random entry (uniform,
unsynced) among **all active** sound prefabs (after overrides, all packages) whose
element name equals the tag (case-insensitive); none → nothing plays. Entries of special
kinds are also found by their element name (e.g. tag `flow` would find flow entries),
but the code only asks for generic names.

Playing a tag at a position (§4.1 form B): gain = the entry's `volume` attribute and
range = its `range` attribute (default 1000), unless the caller passes its own, then the
range gate, muffle decision and start of §4.

### 2.2 Which attributes each kind honours

| Kind | Played by | `volume` | `range` | Positional |
|---|---|---|---|---|
| generic tags (§2.5) | §4.1 form B | yes, unless the caller passes a gain | yes, unless the caller passes a range | yes |
| `damagesound` | §2.3 | **ignored** (gain from the caller, default 1) | **ignored** (range from the caller) | yes |
| `flow` | §11 | ignored (gain driven) | ignored (1500) | yes (fake position) |
| `splash` | §13 | ignored (1.0) | ignored (800) | yes |
| `fire`, `firemedium`, `firelarge` | §12 (generic tags, but played with gain 1, range 1500, then driven) | ignored | ignored | yes (fake position) |
| `waterambiencein/out/moving` | §10.1 | **yes** (multiplies the driven gain) | no effect | no |
| `startupsound` | nothing (`audio.md` §5.10) | — | — | — |

`sourcepool` (`audio.md` §2.3) applies to every kind loaded from the sounds file; round
sounds (§5) always use the `Default` pool.

### 2.3 Damage sound selection

Inputs: damage type (a string compared case-insensitively with `damagesoundtype`), damage
amount D, world position, range (default **2000**), optional tag set of the hit entity,
gain (default **1**).

1. Candidates: active `damagesound` entries whose `damagesoundtype` equals the type and
   whose `requiredtag` is empty or contained in the given tag set (no tag set given →
   only entries with an empty `requiredtag`).
2. If **every** candidate has D below its `damagerange` minimum (also true when there
   are no candidates) → nothing plays. Entries without `damagerange` (0,0) have minimum 0.
3. D' = clamp(D + uniform(−10, 10), 0, 100).
4. Keep candidates whose `damagerange` is (0,0) or contains D' (both ends inclusive).
5. Pick one uniformly at random; none left → nothing.
6. Play it at the position with the gain and range: §4.1 form C (no range gate;
   muffled unless `ignoremuffling`, by §4.5).

Consequence: for D far above 100 (e.g. 1000) D' is 100, so only entries whose range
reaches 100 (or (0,0) ones) can play; for D between a range's minimum and the next
range's minimum the ±10 jitter makes neighbouring entries play too.

### 2.4 Ordered lists: flow and splash

`flow` and `splash` entries form two ordered lists: active prefabs sorted by their
package's load-order index, then by document order. The index is the strength level
(0 = weakest). Lists are rebuilt whenever sound prefabs are added or removed.

### 2.5 Generic tags the code asks for

| Tag | Asked by | Gain | Range |
|---|---|---|---|
| `fire`, `firemedium`, `firelarge` | fire loops §12 | driven | 1500 |
| `ambient` | random ambience §10.2 | uniform(0.5, 1) | 1000 |
| `hull` | hull creaks §10.3 | depth-based | 1500 |
| `implode` | character implosion §8.6 | `volume` | `range` |
| `footstep_water` | limb hit sound in water §8.4 | limb sound volume | `range` |
| `footstep_armor_heavy` | ladder climbing §8.4 | `volume` | `range` |
| limb sound tags (`sound` sub-element of a ragdoll limb, e.g. footsteps) | §8.4 | limb sound volume | `range` |
| wearable sprite `sound` | §8.4 | `volume` | `range` |
| item prefab `impactsoundtag` | item impact §6.8 | `volume` | `range` |
| junction box `zap` (`ZapSoundTag`) | `power.md` §7.3 | §6.7 | §6.7 |
| others named by components and effects | §6.7 | | |

(Vanilla values of every kind: §2.6.)

### 2.6 Vanilla data (1.15.40.0)

#### 2.6.1 Kinds in vanilla `sounds.xml`

Counts of live (not commented-out) elements: `damagesound` 78, `music` 51 (plus 2 in
comments; `audio.md` §2.5 counted 53), `guisound` 17, `footstep_metal` 16, `ambient` 15,
`zap_buzz` 13, `splash` 10, `drownmale` 5, `zap` 5, `impact_metal_light` 5,
`footstep_armor` 5, `footstep_crawler` 5, `footstep_husk` 5, `footstep_mudraptor` 5,
`footstep_water` 5, `hull` 5, `ricochet` 4, `impact_metal_heavy` 4,
`footstep_armor_heavy` 4, `footstep_clown` 4, `heartbeatdiastole` 3, `heartbeatsystole`
3, `drownfemale` 3, `flow` 3, `impact_soft` 3, `tinnitus` 2, `icebreak` 2, and one each of
`endcollapse`, `implode`, `rewire`, `repair`, `fire`, `firemedium`, `firelarge`,
`waterambiencein`, `waterambienceout`, `waterambiencemoving`, `radiostatic`. The Home &
Harbor file holds only `music` (10, one inside `<override>`).

Attributes that matter (all others default):

| Kind | Values |
|---|---|
| `flow` (order = strength 0, 1, 2) | small (`volume` 0.6, ignored by §11), medium, large |
| `splash` | 10 entries, strength 0–9 in document order |
| `fire`, `firemedium`, `firelarge` | one each, defaults |
| `waterambiencein` / `out` / `moving` | `volume` 0.4 / 0.6 / 0.4 |
| `ambient` | 15 entries, defaults (range 1000 is passed by §10.2 anyway) |
| `hull` | 5 creaks, defaults |
| `implode` | `range` 800 |
| `footstep_metal` | `volume` 0.5, `range` 500 |
| `footstep_armor`, `_clown`, `_crawler`, `_husk`, `_water` | `range` 500 |
| `footstep_armor_heavy`, `footstep_mudraptor` | `range` 800 |
| `impact_soft` | ranges 500 / 600 / 700 |
| `impact_metal_light` | ranges 500 ×3, 600 ×2 |
| `impact_metal_heavy` | ranges 700 ×2, 800 ×2 |
| `zap` | `range` 500; `zap_buzz` `range` 500, `volume` 0.2 (×11) / 0.3 (×2) |
| `ricochet` | `range` 500 |
| `rewire`, `repair` | `range` 1000 (loops used by the repair/rewire UI; later) |
| `icebreak` | `range` 10000 |
| `endcollapse` | `volume` 2 in the data, but the end mission plays it through a path that always uses gain 1.0 (`missions.md` §10), so the volume never applies there |
| `radiostatic` | `sourcepool="Voice"` (voice chat; later) |
| `drown*`, `heartbeat*`, `tinnitus` | defaults (affliction and health effects; later) |

#### 2.6.2 Damage sounds

`damagesound` by `damagesoundtype` (`damagerange` in document order):

| Type | Entries and ranges |
|---|---|
| `StructureBlunt` | 7 plain: 3–30, 10–50, 25–70, 25–70, 40–80, 40–100, 60–1000; 4 glass impacts (`requiredtag="glass"`): 0–10, 5–15, 10–50, 10–100; 4 glass breaks (`glass`): 20–50, 25–80, 50–100, 50–100 |
| `StructureAlien` | 0–20, 10–30, 25–50, 25–50, 40–100, 50–1000 |
| `StructureSlash` | 0–40, 5–70, 5–70, 25–100, 25–100 |
| `LimbBlunt` | 0–40, 0–40, 25–100, 25–100 (`volume` 0.5–0.8, ignored) |
| `LimbSlash` | 0–40, 0–80, 20–80, 40–100, 40–100, 40–100 |
| `LimbClown` | 0–75, 25–100 |
| `Pressure` | 6 × 0–80, 2 × 60–100, all `ignoremuffling`, `volume` 2 (ignored) |
| `GlassImpact` (4), `MetalImpact` (4), `Gore` (10), `LimbArmor` (4), `HitMetal` (6), `ArmorBreak` (4) | no `damagerange` (any damage) |

`requiredtag` appears only as `glass`; `ignoremuffling` only on `Pressure`.

Where the type strings come from: damage modifiers' `damagesound` (mostly `LimbArmor`,
`MetalImpact`, `GlassImpact`; §8.5), attacks' `structuresoundtype` (`StructureBlunt`,
`StructureSlash`), structure prefabs' `damagesound` (`StructureAlien` on ruin walls),
ragdoll joints' `breaksound` (`gore`, `armorbreak`), ballast flora `burstsound`
(`ArmorBreak`), and the fixed strings of §9.

#### 2.6.3 Music types (for §14)

`default` 15 (intensity 0–25 ×5, 10–30 ×5, 30–65 ×3, 30–70, 50–70); `intensity` 5 (layer 0
at 0–100 with `duckvolume`, then 50–65, 65–80, 80–90, 90–100); `monster` 50–100 and
`monsterambience` 25–75; `flooded` 50–100 and `floodedambience` 25–75 (all four
`startfromrandomtime`); `pvp` ×3 (`muteintensitytracks`); one each without a range:
`start`, `endround`, `crewdead`, `military`, `research`, `city`, `mine`, `ruins`,
`ruinsambience`, `deep`, `levelend`, `endlevel`, `wreck`, `abandoned`, `ending`;
`endbossfight` (`forceintensitytrack` 15, `volume` 1.5); `endzone` (`volume` 5); biome
noise loops `coldcaverns`, `europanridge`, `theaphoticplateau`, `thegreatsea`,
`hydrothermalwastes` (`volume` 0.25). DLC: `playeroutpost` ×4, `descendantoutpost` ×4,
`dlccombatmission`, `dlcending`.

#### 2.6.4 Round sounds in content (survey)

- Item components: 489 direct `<Sound>` elements. Types: `OnUse` 216, `OnActive` 61,
  `OnEquippedAsProsthetic` 44, `OnBroken` 34, `OnPicked` 26, `OnFailure` 26, `OnOpen`
  22, `OnClose` 22, `Always` 9, `OnImpact` 5, `OnWearing` 2, none 22 (20 empty
  `<sound />` in a DLC door file and 2 vents: §6.1 errors). `loop="true"` 89 (`OnActive`
  60, `OnUse` 18, `Always` 9, `OnWearing` 2). Attributes: `range` 465, `volume` 67,
  `selectionmode` 54 (Random 47, Manual 3, All 3, CharacterSpecific 1), `volumeproperty`
  45, `onlyinsamesub` 13, `frequencymultiplier` 8, `dontmuffle` 6,
  `mutebackgroundmusic` 2, `targetitemcomponent` 2, `stream` 1.
- `volumeproperty` values: `CurrFlow` (pump, oxygen generator), `CurrentVolume`
  (engine), `CurrentBrokenVolume` (engine, pump), `FissionRate` (reactor), `Charge`
  (power container), `RelativeVoltage` (fabricator, deconstructor), `PowerConsumption`
  (powered), `SmoothedTotalOxygenFlow` (vent), `Speed` (wearable),
  `SingularityStrength`, `NormalizedStrength` (light, trigger).
- Status effects: 1600 `<Sound>` elements (items 1037, ragdolls 244, characters 116,
  afflictions 113, level objects 34, events 33, other 23); `dontmuffle="true"` 251,
  `loop="true"` 145.
- Characters: 730 `<sound>` elements; states Idle 207, Damage 204, Attack 169, Die 131,
  Happy 11, Unhappy 8; `range` mostly 3000 (up to 30000 for Die); humans have only
  Damage sounds (range 500, tagged `Male` ×11 / `Female` ×10). `soundinterval` set on 34
  of 70 species (mostly 10, some 30). No `<Sound>` directly under `<Attack>`: monster
  attack sounds are status-effect sounds.
- Item prefabs: `impactsoundtag` on 666 items: `impact_metal_light` 320, `impact_soft`
  238, `impact_metal_heavy` 108.
- Ragdoll limbs: `<sound tag="footstep_…"/>` on 46 limbs (human feet: `footstep_metal`);
  wearable sprites on a foot add a second sound with `sound="footstep_armor_heavy"`
  (diving suits, exosuit, some prosthetics) or `footstep_clown` (§8.4: both play).
- Level generation parameters: `waterambiencevolume` set on 5 entries only (1 on four,
  0.05 on `endlocationoutpost`); default 1.

## 3. Listener

### 3.1 Position and orientation

- Set once per **rendered frame**, in the game screen's draw (and the editors' draws),
  when the camera transform is updated:
  - controlled character present → its **view target**'s world position if it has one
    (an item it looks through: periscope/turret camera, a remote camera), else the
    character's own world position;
  - no controlled character → the camera's view centre.
  - z = **−100 / zoom** (camera zoom, not interpolated; default camera limits 0.1–2,
    default zoom 1, or 1.3 with mouse-look on). Sources are at z = 0, so the listener always hears
    from at least 100 / zoom px away; zooming out makes everything a little farther.
- Orientation: forward (0, 0, +1), up (0, −1, 0). With the world's y axis pointing up,
  this makes world +x the listener's **right** and world +y "down" for the panner
  (vertical offset does not change left/right).
- Some screens update their camera without the listener (circuit box UI, submarine
  preview), so the listener stays where the game last put it.
- The listener position is read by the per-step code (§4.2, §10–§12) as last set: it
  lags the simulation by up to one frame.

### 3.2 Who reads the controlled character instead of the listener

The muffle decision (§4.5) uses the **controlled character** (its hull and position), not
the listener: looking through a periscope from another room does not change muffling.
Water ambience (§10.1) uses the controlled character's submarine and head-in-water state.

## 4. Positional playback

### 4.1 Entry points

| Form | Used by | Range gate (§4.2) | Muffle (§4.5) | Pitch |
|---|---|---|---|---|
| A. Round sound play (§5.3) | item one-shots and loops, status effects, attacks, character sounds | yes | unless `dontmuffle` | random from the round sound's range |
| B. Tag play (§2.1) | generic tags | yes | yes | 1 |
| C. Direct play with explicit range | damage sounds, splash | **no** | yes (damage: unless `ignoremuffling`) | 1 |
| D. Direct play, then driven | flow, fire loops | no | **never** | 1 |
| E. Item loop restart path (§6.4) | item loops after they stopped | no (gate done by caller) | yes, no `dontmuffle` check | random |

Each start then: instance limit (5 playing instances of the same file in the same pool →
refused, nothing returned), pool slot (`audio.md` §7.1; none free → a silent channel that
reports "not playing"), properties set in this order: position, gain, pitch, looping off,
near, far, category `default`, muffled copy chosen at start (§4.6), play.

### 4.2 Range gate

A request of forms A, B, E is refused when the **2-D** distance from the listener's (x, y)
to the position exceeds the range (strictly greater). Item loops use a separate gate that
includes the listener's z (§6.3). Forms C and D are not gated: a damage sound 3000 px away
with range 2000 still starts, takes a source and plays at zero gain (§4.3).

### 4.3 Distance attenuation

OpenAL linear clamped model, rolloff 1, per channel:

- d = 3-D distance between listener (x, y, −100/zoom) and source (x, y, 0);
- d is clamped to [near, far]; distance gain g_d = (far − d) / (far − near);
- so g_d = 1 within near (0.4 R by default), falls linearly to 0 at far = R, 0 beyond.

The distance gain multiplies the post-clamp gain of `audio.md` §3.2 step 3 (step 4
there). Gains above 1 are already cut to 1 before attenuation, so a source with channel
gain 3 at half way between near and far plays at 0.5, not 1.5.

Near and far can be changed while playing (item loops set them after the start, §6.3).

### 4.4 Panning

Positional mono sources are panned by OpenAL Soft from the direction listener → source
(§3.1 orientation). Because the listener sits 100/zoom px in front of the plane, a source
100 px to the right at zoom 1 is 45° right; 10 px right is ≈6°. Stereo files are not
spatialised (OpenAL plays them as is; vanilla world sounds are mono). The exact pan law of
OpenAL Soft 1.20.1 is UNVERIFIED (`audio.md` §8.2). There is no Doppler effect in use
(velocities are never set).

### 4.5 Muffle decision

`should muffle(position, range, hull guess)` with L = the controlled character:

1. No controlled character → **not muffled**.
2. HF = 1; if L's head is in water, HF = 0.2; HF ×= L's **low-pass multiplier** (below).
   HF < 0.5 → **muffled** (any sound, anywhere).
3. Target hull = the hull containing the position (inclusive edges; the hull guess is
   checked first; world coordinates).
4. If L has no current hull or there is no target hull → muffled **iff** exactly one of
   them is missing (both outside → not muffled; one inside, the other outside →
   muffled).
5. Otherwise: muffled iff the **approximate path distance** from L's position in L's hull
   to the position in the target hull is greater than the range.

Approximate path distance (Dijkstra over hulls, same rule set as `doors.md` §14):

- start: L's hull at L's world position, cost 0; done when the target hull is popped:
  cost + straight distance from the entry point to the sound position. Same hull → just
  the straight distance.
- From a hull, each connected gap is crossed unless blocked: a gap with a door that is
  not broken is blocked when the door is closed (or predicted closed on this client) and
  its open state < 0.1 (closed doors are never "cheaper", the per-closed-door multiplier
  is 0 here); an intact door that is open (or still closing with open state ≥ 0.1) lets
  the path through; a gap without a door, or with a broken door, is blocked when its
  `open` < 0.5.
- Crossing: the entry point is the closest point on the gap's segment (a horizontally
  connecting gap is a vertical segment through the gap's centre x spanning its height; a
  vertically connecting gap a horizontal segment) to the current point; cost += the
  straight distance to it.
- A popped node whose cost exceeds the range → "unreachable" (muffled).

**Low-pass multiplier** (character property `LowPassMultiplier`, clamped to [0, 1]):
starts at 1 when the character is created; every character update moves it towards 1 by
10 % of the difference (`m ← m + (1 − m) × 0.1`, per update, not per second); status
effects set it. Vanilla: every diving suit sets 0.2 while worn (`OnWearing`, set value),
some afflictions set 0.0–0.2. Consequence: **while wearing a diving suit every world
sound the player hears is muffled**, in or out of water; after taking the suit off the
value crosses 0.5 after 5 updates (0.2 → 0.28 → 0.35 → 0.42 → 0.47 → 0.53).

### 4.6 Muffled playback

- A muffled channel plays the low-passed copy of the sound (`audio.md` §7.6: 2nd-order
  low-pass at 600 Hz, prepared at load). Streams cannot be muffled.
- The choice is made at start (muffled if the request says so **or** the `default`
  category is flagged muffled). The category flag is only ever reset (to false) when
  leaving the game screen; vanilla never sets it, so it has no effect.
- Only item loops (§6.4) and status-effect loops (`status-effects.md` §12.1) re-check
  muffling while playing (every 0.2 s); switching swaps buffers at the same sample
  position. All other channels keep their start-time decision.
- Muffling does not change gain: it only removes high frequencies.

### 4.7 Limits and what happens when they run out

- 5 playing instances per **file path** per pool (`audio.md` §4.2): further requests
  return nothing. Two round sounds or tags pointing at the same file share the limit.
- 32 `Default` sources shared by UI, music (up to 6 streams) and all world sounds; 16
  `Voice` sources (voice chat, `radiostatic`). A request with no free source gets a
  silent channel; **nothing is stolen**, there are no priorities, and distance plays no
  role. Requests from §4.2-gated sources far away still use sources while they play.
- Retrying is per caller: continuously driven loops (item `Always`/`OnActive`, flow,
  fire, water ambience) retry on the next frame because their channel reports "not
  playing"; one-shots are lost.
- A sound still decoding after load plays nothing (a warning is logged unless a level is
  generating).

### 4.8 Moving sources

Positions of playing channels are updated only by their owners:

- item one-shots and loops follow the item's world position each time the item updates
  (§6.4); status-effect sounds follow the emitter (`status-effects.md` §12.1);
- flow and fire loops are re-placed every step (§11, §12); the hull creak follows its hull
  (§10.3);
- everything else (character sounds, damage, splash, tag sounds) stays where it started,
  even if the character or item moves.

### 4.9 Fade-out-and-dispose

Several owners stop a channel with "fade out and dispose": the stream thread lowers the
channel's gain by **0.1 per pass** (the thread waits ≤ 10 ms between passes, so ≈ 100 ms
from gain 1; derived) and stops it at ≤ 0. Other stops are immediate ("dispose").

## 5. Round sounds (`<Sound>` elements)

### 5.1 Attributes

A round sound is one `<Sound>` (or `<sound>`) element in an item component, status
effect, character file, attack, affliction effect or level object (item components also
accept `<itemsound>`, §6.1).

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `file` (fallback `sound`) | content path | none | The OGG file. Missing → console error, the element is dropped. |
| `stream` | bool | false | Stream from disk instead of decoding into memory. A buffered clip longer than 60 s logs a warning suggesting `stream`. |
| `range` | float | 1000 | Far distance; near = 0.4 × range. |
| `volume` | float | 1.0 | Gain (not capped here). |
| `dontmuffle` | bool | false | Never muffled (§4.5). |
| `mutebackgroundmusic` | bool | false | While the channel plays, the music target gain is 0 (`audio.md` §5.8). |
| `volumeproperty` | identifier | empty | Gain from a property of the owner (§5.4). |
| `targetitemcomponent` | string | empty | Which component of the item holds `volumeproperty` (§5.4). |
| `frequencymultiplier` (fallback `frequency`) | float or `min,max` | 1 | Pitch per play (§5.3). |

Item components additionally read `type`, `loop`, `onlyinsamesub`, `selectionmode`
(§6.1); status effects read `loop`, `selectionmode` (`status-effects.md` §12.1);
characters read `state`, `tags`, `gender` (§8.1).

### 5.2 Loading and sharing

- Loaded when the owner is created: item components when each item is created, status
  effects when they are loaded, character sounds when the character file is loaded (all
  `sound` children of the character element are preloaded at content load) and again
  when a character is created.
- With the sound system disabled nothing is loaded and the owner has no sounds.
- A missing file or invalid audio data → console error with the package named; the
  element is dropped; **the package does not fail** (unlike sounds files, `audio.md`
  §2.9). The owner works without that sound.
- Buffered round sounds are decoded once per full file path and shared; streamed ones
  get their own sound object each time.
- When the round's submarines are unloaded, every round sound is released and the cache
  cleared; owners created later load again (affliction sounds reload lazily when next
  played).
- Round sounds are created without the sounds-file attributes: their sound object has
  base gain 1, near 100, far 200 and the `Default` pool; the round sound's own `volume`
  and `range` are always passed explicitly when playing.

### 5.3 Pitch

- No comma: parsed as a float; unparseable → 1. The range is (v, v).
- With a comma: parsed as `min,max`; used only if max ≥ 0.25, else (1, 1).
- max > 4 → console error at load (the value is still used).
- Each play draws uniform(min, max) (unsynced). At play time the channel clamps the pitch
  to [0.25, 4] and logs an error for values outside.
- Exception: character sounds (§8.2) ignore the attribute and play at pitch 1, and
  ignore `mutebackgroundmusic`.

### 5.4 Volume property

Effective gain of a round sound for an owner entity E:

1. No `volumeproperty` or no E → `volume`.
2. `targetitemcomponent` empty: the property is looked up on E (an item component, item,
   character …); if E is an item component without that property, on its item.
3. `targetitemcomponent` set: E's item (E itself or the item of component E); the first
   of its components whose type name equals the value exactly (case-sensitive) and that
   has the property.
4. Property found: v = its value as a float (conversion failure → **0**); gain =
   min(v × `volume`, 1), clamped to [0, 1]; NaN/∞ → 0 (logged).
5. Property not found → **0** (silent).

So a `volume` above 1 only has an effect without a volume property. Vanilla properties:
§2.6.4 (e.g. a pump loop with `volumeproperty="CurrFlow"` and `volume="0.001"` reaches 1 at
1000 flow units).

### 5.5 Playing a round sound (form A)

gain = the given gain or `volume`; range gate (§4.2) with `range`; muffled unless
`dontmuffle` (§4.5, with the caller's hull guess); pitch per §5.3; start (§4.1); the
channel's "mute background music" flag := `mutebackgroundmusic`.

## 6. Item component sounds

### 6.1 Loading

Each child element of an item component named `sound` or `itemsound`:

1. File path from `file`, else `sound`; empty → console error ("sound with no file
   path"), skipped.
2. `type` parsed as an `ActionType` name ignoring case; missing or unknown → console
   error, skipped. (Vanilla: the 20 empty `<sound />` of a DLC door file and two vent
   sounds without `type` hit these errors and are skipped.)
3. Round sound loaded (§5.2); failure → skipped.
4. `loop` (bool, false), `onlyinsamesub` (bool, false).
5. Selection mode per type: the first element of a type sets it from `selectionmode`
   (`Random`, `CharacterSpecific`, `ItemSpecific`, `All`, `Manual`; default `Random`,
   case-insensitive enum); a later element of the same type replaces it only while the
   stored mode is `Random`.
6. Appended to the type's list (document order).

`ActionType` values used by item sounds and their triggers: §6.6. Numbers (data-format
order): Always 0, OnPicked 1, OnUse 2, OnSecondaryUse 3, OnWearing 4, OnContaining 5,
OnContained 6, OnNotContained 7, OnActive 8, OnFailure 9, OnBroken 10 (alias OnDeath),
OnFire 11, InWater 12, NotInWater 13, OnImpact 14, OnEating 15, OnDamaged 16, OnSevered
17, OnProduceSpawned 18, OnOpen 19, OnClose 20, OnSpawn 21, OnSuccess 22, OnAbility 23,
OnInserted 24, OnRemoved 25, OnDeconstructing 26, OnDeconstructed 27, Undefined 28,
OnEquippedAsProsthetic 29, OnTreatment 30.

`ManuallySelectedSound` (component property, saved in the submarine file, default 0,
attribute `manuallyselectedsound`): the index used by `Manual` selection.

### 6.2 Per-update driver

Inside each item update (fixed step, `game-loop.md`), for every component on the item's
update list, in component order:

1. If the component has sounds: play type `Always` (§6.3); update its sounds (§6.4);
   if it was not used this update → stop `OnUse` (§6.5); if it was not secondary-used →
   stop `OnSecondaryUse`.
2. Clear the used / secondary-used flags.
3. If the component runs this update: broken (condition ≤ 0 and not "update when
   broken") → its broken update, which stops `OnActive`; else its normal update, then,
   if it is active: if its **active timer > 0.02 s** play `OnActive`; active timer += dt.

The active timer is reset to 0 whenever the component is set inactive; setting it
inactive while it was active also stops `OnActive`. With dt = 1/60 the first `OnActive`
play happens on the third active update (≈ 33 ms after activation).

**Update list registration**: a component with sounds is put on its item's update list
(and the item marked active) whenever it needs sound updates: it has `Always` sounds, its
loop is playing, or it has one-shots in flight. This is checked after each start and on
every active-state change, so items keep updating while their sounds play.

While the game is paused nothing updates: loops keep playing at their last gain and
position until unpaused.

### 6.3 Play a type

`play(type, user)` for a component C of item I:

1. C has no sounds of that type → nothing.
2. A multiplayer client still syncing the round mid-way → nothing.
3. I's submarine is above the level's top (an inactive respawn shuttle) → nothing.
4. **C has a current loop** (from any type): loop maintenance, then return:
   - if the 3-D distance listener → I (listener z included) exceeds the loop's range, or
     the loop's effective gain (§5.4) ≤ 0.0001 → fade the loop out (§4.9), forget it,
     return;
   - if C's loop channel plays a different file than the current loop → fade it out and
     forget it;
   - if there is no loop channel or it stopped → restart the current loop (form E):
     gain 0.01, a new random pitch, muffle decision without the `dontmuffle` check;
     looping on; near/far = 0.4 R / R; register for updates;
   - if the channel plays and the mode of the **called** type is `Manual`: the index the
     loop has in the called type's list vs clamp(`ManuallySelectedSound`, 0, count)
     (note: count, not count − 1); different → fade out and forget the loop.
   So while a loop exists, C plays **no other sound of any type** through this path;
   another type's loop cannot start until the current one is stopped.
5. Otherwise, if C has no playing loop channel: choose by the type's mode:
   - `CharacterSpecific` with a user: index = user's entity id mod count;
   - `ItemSpecific`: I's entity id mod count;
   - `All`: play every sound of the list (6.3.1), then return;
   - `Manual`: clamp(`ManuallySelectedSound`, 0, count − 1);
   - else (`Random`, or `CharacterSpecific` without user): uniform random index
     (unsynced).
   Play that sound (6.3.1) and register for updates.

6.3.1 Playing one item sound at I's world position:

1. 2-D range gate with its range → nothing.
2. `onlyinsamesub`: if I is in a submarine and there is a controlled character, the
   character must be in a submarine on which I is found (connected/docked subs count);
   else nothing.
3. Looping sound: if a loop channel of another file exists → fade it out. If no loop
   channel plays: effective gain (§5.4) ≤ 0.0001 → nothing; else it becomes C's
   current loop and starts by form A at **gain 0.01** with I's current hull as hull
   guess; looping on; near/far = 0.4 R / R; streamed loops continue from their last
   stream position.
4. One-shot: effective gain ≤ 0.0001 → nothing; else form A at the effective gain with
   I's current hull as hull guess; kept in C's list of one-shots in flight.

### 6.4 Sound update (per item update)

- Loop channel playing: every 0.2 s of game time re-decide muffling (`dontmuffle` →
  never; position = I, the controlled character's hull as guess) and apply it (buffer
  swap at the same position, §4.6); gain moves towards the effective gain (§5.4) by at
  most **0.1 per update** (the rest of the difference when smaller); position := I's
  world position; remember the stream position.
- One-shots: finished ones are released; the others move to I's world position.

Consequence: a loop fades in from 0.01 to 1 in 10 updates (≈ 0.17 s) and follows
changes of its volume property at up to 6 per second.

### 6.5 Stopping

- **Stop loop**: fade the loop channel out (§4.9) and forget the loop.
- **Stop type T**: only if the current loop belongs to type T.
- Callers: `OnUse` / `OnSecondaryUse` each update the component was not used (§6.2), so
  a looping `OnUse` sound (welders, extinguishers, instruments) plays only while used;
  `OnActive` when deactivated, when the broken update runs, and when the item's
  condition reaches 0; `OnWearing` when a wearable is unequipped; the respawn manager
  stops every loop of the respawn shuttle's items when it resets the shuttle; leaving
  range or zero gain (§6.3 step 4).
- One-shots are never stopped; they finish.

### 6.6 Triggers by type

| Type | Played when (client) | User passed |
|---|---|---|
| `Always` | every update of a component on the update list (§6.2) | — |
| `OnActive` | after the component's update while active (§6.2) | — |
| `OnUse` | the component's use succeeded (item use, also aim-less uses); a medical treatment was applied (after its success/failure sound); a turret launched (§6.7); a controller was used; a holdable was attached to a wall; an electrical discharger discharged | user |
| `OnSecondaryUse` | secondary use succeeded | user |
| `OnPicked` | the item was picked up; a door forced open with a crowbar (`doors.md` §5) | picker |
| `OnFailure` | treatment failed the skill check; a door failed to open (`doors.md` §5) | user |
| `OnSuccess` | treatment passed the skill check | user |
| `OnBroken` | condition went from > 0 to 0 (all components; `OnActive` is stopped at the same time); not in the submarine editor's effect-less changes | — |
| `OnImpact` | a projectile hit something (`projectiles.md`) | projectile user |
| `OnOpen`, `OnClose` | a door changed state (`doors.md` §5: else `OnUse`) | — |
| `OnWearing` | a wearable was equipped | wearer |
| `OnEquippedAsProsthetic` | a prosthetic was attached | — |

Other types never play item component sounds (they exist for status effects).

### 6.7 Component-specific sound behaviour

Components that only use the generic types (§6.2–§6.6) are listed with the type that
carries their sound; the others add their own channels. Gains of dedicated channels go
through the same pipeline (form A unless stated).

| Component | Behaviour |
|---|---|
| Engine | `OnActive` loop with `volumeproperty="CurrentVolume"` (= |force| / 100 × min(voltage, 1), or × 1 without a minimum voltage; 0–1); `Always` loop `CurrentBrokenVolume` (0 above 10 % condition, else |target force| / 100 × (1 − condition % / 10)); power-on sound. |
| Pump | `OnActive` loop `CurrFlow` (`pumps-vents-oxygen.md` §4); `Always` loop `CurrentBrokenVolume` (0 above 10 % condition or when inactive, else (1 − condition % / 10) × **100**, so the volume attribute, e.g. 0.004, scales it to ≤ 0.4). Note §6.3 step 4: while the `OnActive` loop runs, the broken loop cannot start. |
| Oxygen generator, vent | `OnActive` loop `CurrFlow`; vent `SmoothedTotalOxygenFlow`. |
| Reactor | `OnActive` loop `FissionRate`. Dedicated `temperatureboostsoundup` / `temperatureboostsounddown`: when a boost is applied (HUD buttons, or a received network value) and the current |boost| ≤ 22.5 (90 % of the boost amount 25) and the applied |amount| > 22.5: up sound if positive, down if negative, one-shot at the reactor (form A, current hull guess). |
| Sonar | No ping sound code: each new active ping uses the item with no user (`sonar.md`), the use succeeds, so the generic `OnUse` sound plays **once per ping**. |
| Steering, status monitor | Power-on sound only. |
| Powered (all powered components) | Child `poweronsound`: in the active-effects update, when consumption or required power > 0: voltage > minimum voltage (strict) and not yet played → play once (form A at the item) and set "played"; voltage < 0.1 → clear "played"; in between nothing. "Played" is set even when the play was refused (out of range): that power-up is silent. Items with no consumption never play it. (`power.md` §5.2.) |
| Fabricator, deconstructor | `OnActive` loop (`RelativeVoltage` on some); active while fabricating / deconstructing (generic, also when unpowered unless the volume property is 0); power-on sound. |
| Power container | `OnActive` loop `Charge`. |
| Light component | `OnActive` loops on some lights (alarms). Zap: each update with probability 0.05, if voltage < uniform(0, min voltage) or the flicker timer runs, the light blanks and, if voltage > 0.1, the tag `ZapSoundTag` (default `zap`; only the two `powerdistributor` lights use `zap_buzz`; `light-component.md` §13) plays at the item (per update, so frame-rate dependent). |
| Junction box / power transfer | Overload zap: `power.md` §7.3 (tag from `zapsoundtag`). |
| Door | §6.6 and `doors.md` §5: interaction sound on a state change (not when broken): crowbar-forced → `OnPicked`; opening with `OnOpen` sounds → `OnOpen`; closing with `OnClose` sounds → `OnClose`; else `OnUse`. A multiplayer client plays it when it predicts the change and does not play it again when the server confirms that state. Failure: `OnFailure` when the door fails to open and it is not already shaking; shake 1 s (so at most once per second). Signal-driven toggles of stuck or jammed doors are silent (the signal is ignored before the failure branch). |
| Turret | Every launch plays `OnUse` (launch hook). When the launch comes through the item's use (a `trigger_in` signal without a character sender, e.g. from a circuit, or a `characterusable` turret) the generic `OnUse` of §6.6 plays as well: **two** `OnUse` one-shots per shot (derived; a periscope trigger from a character plays one; same as the status-effect count in `turrets.md` §8). Dedicated `startmovesound`, `movesound`, `endmovesound` (one channel, fixed at the start position, hull guess current hull): rotating speed |ω| > 0.1 rad/s → start sound if no channel and one exists, else (channel missing or finished) fade out and start the looping move sound; |ω| < 0.05 → if an end sound exists and is not the one playing, fade out and play it once, else release the finished channel; between 0.05 and 0.1 nothing changes. Gain while playing = clamp(|ω|, 0.5, 1) × the playing sound's `volume`. `chargesound` (attribute `loop`, default true) only while winding up: start if no channel; pitch = lerp(x, y, charge ratio) of `ChargeSoundWindupPitchSlide` (default `0.5,1.5`; x raised to ≥ 0.25, y lowered to ≤ 4); follows the item; stopped (fade) when charged, winding down or inactive. With `loop="false"` a finished charge clip restarts while still winding up. The move channel is released at once when the item is removed. |
| Ranged weapon | `OnUse` when a shot is fired (generic). `chargesound`: always looping, plays while winding up **and** winding down, pitch = lerp over the slide (both ends clamped to 0.25–4) by charge ratio, follows the item; fades when inactive. |
| Melee weapon | `OnUse` at swing start (generic); hit sounds are status-effect sounds (§7). |
| Repair tool, sprayer, propulsion, instruments | Looping `OnUse` (only while used, §6.5). |
| Throwable | `OnUse` each frame while held ready (generic, usually none); throw sounds are effect sounds. |
| Projectile | On each accepted hit (client): `OnSuccess` or `OnFailure` by a client-side skill roll (uniform(0, 0.5) > degree of success → failure; independent of the server's roll), then `OnImpact`. Flying `OnActive` loops (propelled projectiles). |
| Pickable | On a successful pick: `OnPicked` (for every item picked, also each item of a stack; not gated by the "play sound" flag that gates the UI pick sound). |
| Controller (buttons, levers, seats) | `OnUse` once per pick (explicit), and the generic `OnUse` every update while a character keeps using it (use returns true each update). |
| Holdable | Attaching to a wall: single player through the generic use; multiplayer client when the server confirms the attachment (explicit `OnUse`). |
| Electrical discharger | `OnUse` when a discharge happens (explicit; the generic use returns false). |
| Wearable | `OnWearing` every update while worn (a loop continues; one-shots would repeat); stopped on unequip; `OnEquippedAsProsthetic` once on attaching. Step sounds of worn sprites: §8.4. |
| Swappable prosthetic | First `swapsound` child: one-shot at the item on a mode switch, at most once per 0.1 s; also on a received mode change while in a character's inventory. |
| Rope | `snapsound`: when the rope snaps (source and target both present and different), played twice: at the source and at the target. `reelsound`: while reeling in (last update's state) and not snapped: start looping at the source if not playing; each update position = source, gain = inverse_lerp(min pull distance, max length, length^1.5) clamped to 0–1 (with defaults 200 and 1000 that is 1 for any length ≥ 100), pitch = lerp over `ReelSoundPitchSlide` (default `1,1`) by inverse_lerp(min pull, max length, length); otherwise fade out. |
| Connection panel | Each disconnected wire: probability 1/500 per update to play tag `zap` at the item. Rewiring: for 5 s after a wire change (local drag, sent or received rewiring) while the rewiring character has the panel selected, tag `rewire` restarted whenever it ends; otherwise faded out. |
| Repairable | While a character is fixing it (repair, sabotage, tinker) with it selected: tag `repair` restarted whenever it ends, fixed at the item; otherwise faded out. Hidden items never. |
| Docking port | Docking and undocking sounds are status-effect sounds (`OnUse` on dock when `ApplyEffectsOnDocking`, `OnSecondaryUse` on undock). |
| Item container, growable | Effect sounds only. |
| Singularity reactor (DLC) | `OnActive` loop with `volumeproperty` on another component (`targetitemcomponent`); extra feeding / containment rate sounds. |
| Level objects | §7.2. |

Item impact sound interval: **0.2 s** per item (§6.8).

### 6.8 Item impact and splash

- **Impact**: an item collision queues impact = dot(own body velocity, −contact normal)
  (the other body's velocity is ignored; only after the first second of a round); when
  processed: impact > 1, the item is not in a container, its prefab has an
  `impactsoundtag`, and more than **0.2 s** passed since its last impact sound → play the
  tag at the item's world position with its current hull as guess (tag `volume` and
  `range`; vanilla tags `impact_metal_light`, `impact_soft`, `impact_metal_heavy`, range
  500–800).
- **Splash**: when an item enters water inside a hull (it was not in water, now is, has
  a body and a hull, downward speed > 1 m/s): splash particles (`particles.md`) and the
  splash sound §13 with strength |v_y| + uniform(−10, −5) (m/s; index 0 unless the item
  falls faster than about 7 m/s).

## 7. Status effect sounds

`status-effects.md` §12.1 owns selection and life cycle; the playback rules of §5 apply.
Additions: §7.1; level objects: §7.2.

### 7.1 Additions to `status-effects.md` §12.1

- Loading: every `<Sound>` child becomes a round sound (§5); `loop` of the **last** child
  wins; `selectionmode` of the last child that has one wins (default `Random`); a `type`
  attribute on the sound that differs from the effect's type only logs a warning.
- One sound channel per status-effect **object**. Effects loaded once per prefab (e.g.
  affliction effects) share it between every character using them, so a second
  character's sound is suppressed while the first plays (derived; UNVERIFIED audibly).
- Position: the explicit world position of the application, else the entity's position;
  for a character with `targetlimbs`, the first matching limb; with target type
  `Contained`, the first contained item. Hull guess: the character's or item's hull.
- Play: form A with the effect's volume property evaluated on the entity, the round
  sound's range, a random pitch, `dontmuffle`; a replayed stream resumes where it stopped.
  A sound still decoding delays the play by up to 1 s; other plays of that effect are
  skipped meanwhile.
- `All` mode tracks only the last started channel: other looping channels of that effect
  cannot be stopped (derived quirk).
- Duration effects play on the first application and again only after a reset of a
  non-stacking duration.
- Looping keep-alive (per step): an effect not re-applied for 0.1 s and without a running
  duration entry → fade out; listener distance² > 1.1 × far² → fade out, and the rest of
  that step's looping updates are skipped (`status-effects.md` §15 item 15); else move to
  the emitter, gain towards the volume property by ≤ 0.1 per update, muffling re-checked
  every 0.2 s.
- Explosions have no sound of their own: the effect's `<Sound>` is the boom. With
  `playtinnitus` (default = the explosion shows effects), if the controlled character is
  hit and its head took damage: tag `tinnitus` non-positional, gain = the head's distance
  factor (`attacks-and-explosions.md` §9.3).
- **Attack sounds** (`<Sound>` child of an `<Attack>`; vanilla has none directly, they
  are effect sounds): played at the hit position (form A, no hull guess) whenever the
  attack deals damage to a character or limb, regardless of the "play sound" flag or the
  amount.

### 7.2 Level object sounds

A level object prefab's `<Sound>` children (optionally inside a `<Trigger>`, binding the
sound to that trigger) with `position` (local offset, default 0,0) play while the object
is updated, which happens only for objects in the camera-visible grid cells: if not bound
or the trigger is triggered and the listener is closer than the range (strict), a missing
or finished channel is (re)started with the sound's volume, range and a random pitch, **not
looping** (it restarts after each end), **never muffled**; its position follows the
object. A bound sound whose trigger is not triggered fades out. Leaving range or the
screen does not stop a playing clip. Removing the object stops it at once. Vanilla: sonar
flora 2000, black smokers 7000, water currents 7000/800, gas vents 800, thunder trigger
20000.

## 8. Character sounds

### 8.1 `sound` elements

Children `sound` of the character (or variant) element: `file`, `state` (`Idle`
default, `Attack`, `Die`, `Damage`, `Happy`, `Unhappy`; case-insensitive), `range` 1000,
`volume` 1, `tags` (identifier list), `gender` (legacy: a value other than empty or
`None` is added to the tags), `dontmuffle`. `frequencymultiplier` and
`mutebackgroundmusic` are read by the round-sound loader but **ignored** for characters
(19 vanilla elements set a frequency). The character's `soundinterval` (default 10 s) is
the minimum time between its sounds.

### 8.2 Play a state

Per character: one sound channel and a sound timer, initially uniform(0, interval).
`play(state, factor = 1, min gap = 0)`:

1. No sounds, sound system disabled, or the character's previous sound still playing →
   nothing.
2. timer > interval × factor → nothing.
3. interval − timer < min gap → nothing (less than `min gap` seconds since the last
   sound; at creation this uses the random initial timer).
4. Candidates: sounds of the state whose tag set is empty or a subset of the tags of the
   character's head preset (character info; e.g. `Male`/`Female`); characters without
   info only get tag-less sounds. None → nothing (timer unchanged).
5. One at random; play at the character's world position (animation controller) with
   its `volume` and `range`, hull guess = current hull, pitch 1, muffled per §4.5 unless
   `dontmuffle`. The channel does **not** follow the character.
6. timer := interval.

### 8.3 Triggers

- **Each character update** (client, character enabled, not incapacitated): if timer > 0,
  timer −= dt; else:
  - enemy AI: state Attack → 50 %: `Attack`, else `Idle`; states PlayDead, Freeze,
    Hiding → nothing; other states → pets that are unhappy (happiness below the unhappy
    threshold or hunger above the hungry threshold) `Unhappy`, else `Idle`;
  - human AI on a species with `usehumanai` and at least one sound (e.g. cyborgs):
    current objective is combat and 50 % → `Attack`, else `Idle`;
  - otherwise nothing. A refused play leaves the timer ≤ 0, so it is retried every
    update.
- **Damage** (min gap 2 s): the character was attacked and is not dead; damage > 0.01
  with an attacker, > 1 without; not playing dead.
- **Die**: when killed.
- **Attack** (min gap 3 s): single player: each enemy AI update while its attack has not
  started yet, and when its AI state changes to Attack; multiplayer client: when the
  server's "set attack target" event arrives for a character the player does not
  control.
- **Happy** (factor 0.5): a pet eats a food it likes.
- **Idle**: once on a husk 5 s after it spawned from a transformation.

### 8.4 Limb hit sounds and footsteps

Limb hit sound (`play impact sound(limb)`):

1. The limb's last impact sound time := now.
2. If the limb's ragdoll params have a `sound` sub-element with a non-empty `tag`: the
   limb counts as in water if it is in water, or if the character is in a hull whose
   water surface is more than 5 px above the hull's floor and the limb's bottom is
   within its max extent above the floor (y < floor + max extent). Tag =
   `footstep_water` in water, else the limb's tag. Play the tag (§2.1) at the limb's
   world position with gain = the limb sound's `volume` (default 1), the tag entry's
   range, hull guess = character's hull.
3. For every wearable sprite worn on this limb type with a `sound` attribute: play that
   tag as well (entry's own volume and range). Both sounds play.

Callers:

- humanoid walking: once per foot per step (`animation.md` §18);
- fish walking: when a foot's step phase flips (`animation.md` §16.4);
- ragdoll impact on a limb with impact > 3 while the character is not stunned (§8.5).

Ladders: per foot, when the foot moves to a new rung and at least **0.4 s** have passed
since that foot's last impact sound: tag `footstep_armor_heavy` at the foot (no water
check, no wearable sound), and the foot's time := now.

There is **no floor material**: footsteps depend only on the limb's tag, worn items and
water.

### 8.5 Impacts and damage on characters

- **Ragdoll impact** (`ragdoll.md` §8.3, client part): if the hit body is a limb and the
  character is not stunned: impact > 3 → limb hit sound (§8.4). Otherwise, if the body is
  a limb or the collider, the character is not remotely controlled and impact > the
  ragdoll's impact tolerance → damage sound `LimbBlunt` with D = the strongest impact so
  far (`ragdoll.md`), at the collider's draw position, range **800**.
- **Limb damage** (client part of adding damage to a limb, when the caller asks for a
  sound and at least one affliction was applied): damage = summed vitality decrease of
  applied damage-type afflictions that show damage particles; bleeding = the same for
  bleeding afflictions (only if the character bleeds). Type = `LimbSlash` if bleeding >
  damage else `LimbBlunt`; the first applied damage modifier with a non-empty
  `damagesound` replaces it (vanilla armour: `LimbArmor`, `MetalImpact`, …). Damage
  sound with D = max(damage, bleeding) at the limb, default range 2000. D may be 0: an armour
  that lets nothing through still rings (`LimbArmor` has no `damagerange`), and an affliction
  without damage particles plays the lowest `LimbBlunt`; only a hit whose afflictions were all
  refused (probability draw) is silent.
- **Monster limb attacks**: the attacking limb asks for a sound when 0.4 s passed since
  its last attack sound. Derived quirk: the stored "last time" is the constant 0.4, not
  the current time, so after the first 0.8 s of the session the throttle never blocks:
  every limb attack hit asks for a sound.
- **Door pushes**: `LimbBlunt`, D 1, at the pushed limb (range 800) with the door's
  0.5 s cooldown (`doors.md`).
- **Joint break** (`ragdoll.md` §9.5): the joint's `breaksound` as damage type (not empty,
  not `none`), D 1, at limb A's draw position, range = 2 × the range of the character's
  first `Damage` sound, or (no such sound) 10 × the collider's diagonal in px.
- **Splash**: a limb crossing the water surface downwards fast (`ragdoll.md` §7.3) plays
  the splash sound §13 with strength |v_y| + uniform(−5, 0), at most once per 0.5 s per
  character.

### 8.6 Other character sounds

- **Implosion**: tag `implode` at the character's world position (vanilla range 800).
- **Status-effect sounds** on characters, limbs and attacks (most monster attack and
  severing sounds): §7.

## 9. Damage sound callers (summary)

| Caller | Type | D | Position | Range | Tags / gain |
|---|---|---|---|---|---|
| Structure damage (`wall-damage.md` §4.2 step 4) | prefab `damagesound`, else the attack's `structuresoundtype` | amount applied | hit point | 2000 | structure tags |
| Wall impact (`wall-damage.md` §12) | `StructureBlunt` | impact | section | 2000 | structure tags |
| Submarine collision with a wall or level (`physics.md` §6.8.7) | `StructureBlunt` after every `ApplyImpact` ranged-damage call (level, sub and limb impacts; once per affected sub, docked subs included); `StructureSlash` once after the range-500 touch damage of a damaging level wall | impact × 10 | impact point | lerp(2000, 10000, (impact − 3) / 2), **unclamped** (impact 9 → 26 000, 12 → 38 000) | tags of the structure chosen from that call's ranged-damage result (first entry in wall-list order, replaced only by a strictly larger total; 0-damage entries count); impact < 3 or an empty result → nothing |
| Depth: approaching crush depth | `Pressure` (`ignoremuffling`) | lerp(0, 100, c) | sub centre + random vector of length uniform(0, min(width, height)) | 20000 | gain 1 + 2c; own timer: first after 10 s at cosmetic depth, then every uniform(5, 10) s; not gated by the 60 s rule of the wall damage (`physics.md` §6.8.5) |
| Depth: walls past crush depth | `StructureBlunt` | uniform(0, 100) (drawn after the wall's damage) | the wall | 2000 | no tags |
| Psychosis fake impacts (`afflictions.md` §7.3) | `StructureBlunt` | uniform(10, 1000) | character + random vector of length 500 | 2000 | interval lerp(240, 60, strength / 100) s |
| Explosion with `PlayDamageSounds` | §6.7 / `attacks-and-explosions.md` | | closest limb | | |
| Limbs, joints, doors, ragdoll | §8.5 | | | | |
| Ballast flora burst (`ballast-flora.md` §17.2) | `burstsound` (`ArmorBreak`) | 1 (flower grown before breakthrough) or `BreakthroughPoint` (32, on breakthrough) | flower / flora origin | 800 | — |

c (depth) = clamp((sub depth − (sub crush depth − 500)) / 500, 0, 1): 0 at 500 m above
crush depth, 1 at crush depth. The depth checks run only below the "cosmetic" depth (both
the level's and the sub's crush depth − 500 m), never in the editor test mode, never
without a level.

## 10. Ambience

Runs every fixed step from the sound player update (§15), only while a main submarine
exists **and** the game screen is selected; otherwise every water ambience, flow and fire
channel fades out (§4.9), the hull creak fades out and its hull is forgotten, and nothing
below runs (timers keep their values).

### 10.1 Water ambience

Three non-positional looping sounds in category `waterambience`: **in** (inside a sub,
still), **moving** (inside, sub moving), **out** (outside). Base volume a:

- a = 0.8; if there is a controlled character (not removed) with its head in water:
  a = 1 + speed of its first limb (m/s; ignored if not finite).

Per loaded submarine S (load order), with the camera's view centre V:

- m_S = 0 if S's velocity is zero, else clamp(|v_S| / 10, 0, 1) (m/s);
- if there is no controlled character or it is not in S: m_S /= max(dist(V, S) / 1000,
  1); inside := max(inside, 1 / max(dist(V, S) / 1000, 1)); else inside := 1;
- if the controlled character is alive and its pressure timer P > 0 (0–100, rising in
  deadly pressure): inside −= P / 100 (applied once per submarine);
- moving := max(moving, m_S); non-finite values → 0 (logged).

Start values: moving = 0, inside = 0. Targets (each × the level's
`waterambiencevolume` when a level is loaded, default 1):

- in: a × (1 − moving) × inside × prefab `volume`;
- moving: a × moving × inside × prefab `volume`;
- out: (1 − inside) × prefab `volume`.

Per sound, with its channel c:

1. No channel or not playing: target < 0.01 → nothing; else start it non-positional at
   gain = target, looping.
2. Playing: c.gain += dt × sign(target − c.gain) (linear, 1 per second; it dithers by
   ±dt around a constant target); gain < 0.01 → fade out and dispose. Pitch: if the
   controlled character is alive with P > 0: clamp(P / 200, 0.75, 1) (P ≤ 100, so always
   0.75: an instant drop); else pitch rises by dt per second up to 1.

Notes: the ambience starts at its full target (no fade-in); values can be negative (no
sound) or above 1 (clamped at output); vanilla defaults: in 0.4, out 0.6, moving 0.4.

### 10.2 Random ambience

Timer starting at 0 (first game-screen step plays at once). When ≤ 0: play tag `ambient`
at the listener's (x, y) + a random vector of length 100, gain uniform(0.5, 1), range
1000 (form B: gated, muffled per §4.5); timer := uniform(20, 40) s. Plays inside and
outside submarines alike.

### 10.3 Hull creaks

- While the creak channel plays and its hull is known: position := the hull's world
  position; gain := creak volume of the hull's submarine (below), every step.
- Timer (starts at 0) −= dt; when ≤ 0: if the loaded level is **not** a friendly outpost
  level and the controlled character's current hull belongs to a submarine that has
  submarine info and is not an outpost → hull := that hull; play tag `hull` at its
  world position with gain = creak volume, range 1500 (form B); timer := uniform(45,
  90) s. Otherwise timer := 5 s.
- Creak volume = clamp((depth − 800) / 1500, 0.4, 1) with depth = |sub y − level height|
  / 100 (metres below the level top; 0 without a level → 0.4).

## 11. Water flow sounds

Up to N = number of `flow` entries (vanilla 3) looping positional sounds, one per
strength level, with per-level left and right volumes (0 initially). Each step:

1. Targets left/right := 0 for every level.
2. For every gap (gap list order) within 1500 px of the listener on **both** axes:
   - skip if its open amount < 0.01 or its smoothed flow force (`hull-water.md` §5.3)
     has squared length < 100;
   - flow F = |f_x| + 2.5 |f_y|; × 2 if the gap leads outside; skip if F < 10;
   - skip room-to-room gaps between linked hulls (rooms made of several hulls): the two
     hulls are linked to each other, or some hull linked from either of them is linked
     to both;
   - level k = min(floor(clamp(F / 400, 0, N)), N − 1);
   - falloff = distance / 1500; skip if ≥ 0.99;
   - g = clamp(F / 100, 0, 1); add (g − falloff) to the **left** target of level k if
     the gap is left of the listener (dx < 0), else to the right target. (Contributions
     can be negative.)
3. Psychosis (controlled character's `psychosis` affliction, `afflictions.md` §7.3):
   fake minor flood → level 0 targets := max(target, 1) on both sides; major → the
   strongest level (unreachable in 1.15.40.0: the code always picks minor).
4. Per level: each side approaches its target, falling by at most dt per second and
   rising by at most 10 dt per second.
5. Both sides < 0.05 → stop the channel **immediately** (no fade). Otherwise: position =
   (listener x + (right − left) × 100, listener y); not playing → start the level's
   flow sound (form D: gain 1, range 1500, never muffled), looping; then gain :=
   max(left, right); position := as computed.

The flow entries' `volume` is not used. Flow sounds are never muffled, also through walls
or under water.

## 12. Fire loops

`fire.md` §14.3 defines the per-fire left/right contributions to three levels (`fire`,
`firemedium`, `firelarge`), recomputed from zero every step (no smoothing). Per level:
both sides < 0.05 → fade out (§4.9) and forget the channel; otherwise position =
(listener x + (right − left) × 100, listener y); not playing → start a random entry of
the level's tag (form D: gain 1, range **1500**, never muffled), looping; gain :=
max(left, right). Real and psychosis fake fires both count.

## 13. Splash sounds

`splash(position, strength)`: no `splash` entries → nothing. Index = clamp(trunc(strength
+ uniform(−2, 2)), 0, count − 1); play that entry at the position, gain 1, range 800,
muffled per §4.5 (form C, no range gate). Callers: items entering water (§6.8),
characters' limbs (§8.5).

## 14. In-game music (extends `audio.md` §5)

The state machine, fades and slots of `audio.md` §5 apply unchanged. This section adds
the game-screen rules. Inputs from other systems are named; their own specs define them.

### 14.1 Music type on the game screen

Evaluated at each re-evaluation (`audio.md` §5.3), after the override of `audio.md` §5.2
step 1, in this order; the first that applies wins:

1. The game screen was reached: the "first time in main menu" flag is cleared (menus
   now use `default`, `audio.md` §5.2).
2. A mission of the session (session order) reports an override music type (not empty).
3. With a controlled character:
   - inside a ruin's area → `ruins`;
   - in a wreck submarine → `wreck`;
   - in an outpost level: the start location type's background-music location type, if
     any clip has that type; else the location type's identifier, if any clip has it.
4. The loaded level is an end biome level → `endlevel`.
5. **Monster music**: threshold T = 5000 px, or (controlled character in a submarine)
   max(5000, 2 × the larger of the submarine's border width/height). Candidates: living,
   enabled characters with an enabled enemy AI that attacks humans or rooms, whose
   `musictype` (default `monster`) has a clip suitable at the current intensity, and that
   are within T × `musicrangemultiplier` (default 1) of the controlled character's
   submarine centre, or (no submarine) of the controlled character. Any candidate → the
   music type of one chosen at random weighted by `musiccommonness` (default 1).
6. The controlled character's submarine is at damage depth (below both the level's and
   its own crush depth) → `deep`; also `deep` when the camera's real-world depth is below
   the main submarine's crush depth (game screen, level loaded).
7. The controlled character's submarine: total water volume of its hulls / total hull
   volume > 0.25 → `flooded`.
8. With a session: the main submarine at the end exit → `levelend`; round duration <
   120 s on a location-connection level → `start`.
9. `default`.

Intensity = the event manager's music intensity × 100 (0 without one). Vanilla `monster`
and `flooded` clips need intensity ≥ 50, so below that the rule's type has no suitable
clip and slot 0 fades out (`audio.md` §5.4: no suitable clip → target cleared); the type
rules do not fall through to the next rule. (Rule 5 checks suitability itself, so monsters
only win when their clip is suitable.)

Override types set by game events (`audio.md` §5.2 step 1), each with a duration that
counts down every music update and clears the override at 0:

| Event | Type | Duration |
|---|---|---|
| death prompt shown (local character died, session running) | `crewdead` | 25 s |
| round summary (multiplayer) | `crewdead` if every crew member is dead, incapacitated or a bot, else `endround` | 18 s |
| single-player campaign round end | `endround` on success, else `crewdead` | 18 s |
| multiplayer campaign round end | `endround` if any crew member alive, else `crewdead` | 18 s |
| campaign end screen | `ending` (no duration; cleared by the screen) | — |
| **leaving** the character or submarine editor (their leave-time step; entering does not touch it) | cleared | — |

End missions force an immediate re-evaluation when their state changes.

### 14.2 Slot 1: biome noise loop

At each re-evaluation, if a level is loaded and it is a location-connection level or its
generation parameters set `playnoiseloopinoutpostlevel`: music type = the level's biome
identifier (in an end biome during a campaign whose map's end locations do not contain the
level's start location: the start location's biome instead); suitable clips are looked
for only on the game screen. None → slot 1 target cleared; else a random clip if there is
no target, no current clip, or the current one is not suitable. Otherwise (no level, other
level types) → cleared. Slot 1 plays in category `default` (sound volume), loops.

### 14.3 Slots 3–5: intensity layers

Only on the game screen and unless the main target has `muteintensitytracks`: suitable =
clips of type `intensity` at the current intensity (or at the main target's
`forceintensitytrack`). Targets in slots 3–5 that are no longer suitable are cleared; each
suitable clip not already a target of any slot goes into the first empty slot of 3–5
(clips beyond three are dropped). Layers loop and use the normal fades; layer 0 of vanilla
(0–100, `duckvolume`) always plays.

### 14.4 Muting by world sounds

While any playing `Default`-pool channel has the "mute background music" flag (§5.5),
every slot's target gain is 0 (`audio.md` §5.8): the music fades out at the 1/60 rate and
comes back the same way.

### 14.5 Main-track choice on the game screen

`default`: the first pick after leaving the menus is random among suitable clips and
remembered. Whenever slot 0 needs a new target while the type is `default`, the
remembered clip is used **without checking that it is still suitable** (derived). If the
intensity leaves its range, the next re-evaluation finds the current clip unsuitable and
sets the same clip again, so it keeps playing (only when **no** `default` clip is
suitable, e.g. vanilla intensity above 70, slot 0 is cleared and fades out until the
intensity drops): a round keeps its first `default` clip for
its whole duration, also after other types (monster, flooded) played in between. The
memory is cleared only on non-game screens (`audio.md` §5.4). Other types: a random
suitable clip other than the current one.

## 15. Order of evaluation

Per rendered frame:

1. Listener gain (focus mute / compression, `audio.md` §3.4).
2. Fixed steps (60 Hz, accumulator), each:
   a. sound player update: music (`audio.md` §5 with §14), then (game screen with a main
      sub) water ambience §10.1, flow §11, random ambience §10.2, hull creaks §10.3,
      fire loops §12;
   b. screen update (unless paused): the world simulation; item updates run the item
      sound driver (§6.2) and trigger one-shots; characters' sound timers and triggers
      (§8); impacts, splashes, damage sounds as they happen;
   c. sound manager update: compression estimate, device-loss check (`audio.md` §3.4,
      §6.5).
3. Draw: the game screen's camera update sets the **listener position** (§3.1), which
   the next frame's steps read.

Stream decoding and fade-out-and-dispose run on the audio thread (`audio.md` §7.2).

## 16. Client vs. server (summary)

| Part | Where |
|---|---|
| all playback, ambience, flow, fire, music, muffling | client only |
| inputs replicated by the server (item active state and condition, door state, fires, hull water, character positions, attack-target events, kills) | sent as part of their own specs' messages; sounds derive from them on the client |
| sounds tied to client-side prediction (door prediction, local use of items) | client |
| server-only checks that affect sounds | none |

A dedicated server needs none of this; a listen-server host plays like a client.

## 17. Constants

All "Matches original behaviour" values; Abyssal reproduces them exactly.

| Value | Meaning | § |
|---|---|---|
| −100 / zoom | listener z | 3.1 |
| 0.4 × range | near distance | 4.3, 5.1 |
| 1000 | default `range` (sounds files, round sounds, character sounds) | 2.3, 5.1 |
| linear clamped, rolloff 1 | distance model | 4.3 |
| 0.25 … 4 | pitch clamp | 5.3 |
| 5 | playing instances per file per pool | 4.7 |
| 32 / 16 | `Default` / `Voice` sources | 4.7 |
| 0.1 per audio-thread pass (≤ 10 ms) | fade-out-and-dispose step | 4.9 |
| 0.2 (head in water), × low-pass multiplier; < 0.5 | muffle HF threshold | 4.5 |
| 0.1 per update towards 1 | low-pass multiplier recovery | 4.5 |
| 0.1 / 0.5 | door open state / gap open minimum for the muffle path | 4.5 |
| 600 Hz | muffle low-pass corner (`audio.md` §7.6) | 4.6 |
| 0.2 s | muffle re-check of loops | 6.4, 7.1 |
| 0.02 s | active time before `OnActive` plays | 6.2 |
| 0.01 | initial gain of an item loop | 6.3 |
| 0.0001 | minimum effective gain to start/keep an item sound | 6.3 |
| 0.1 per update | item / effect loop gain step | 6.4, 7.1 |
| 0.1 s, 1.1 × far² | effect loop keep-alive, range stop | 7.1 |
| 2000, 1 | damage sound default range, gain | 2.3 |
| ±10, [0, 100] | damage jitter and clamp | 2.3 |
| 800 | splash range; body damage sound range; ballast flora burst | 13, 8.5, 9 |
| ±2 | splash index jitter | 13 |
| 0.5 s | character splash sound interval | 8.5 |
| 3 / tolerance | limb hit sound impact / damage sound impact | 8.5 |
| 5 px | hull water depth for water footsteps | 8.4 |
| 0.4 s | ladder step and limb attack sound interval | 8.4, 8.5 |
| 10 s | default character `soundinterval` | 8.1 |
| 2 s / 3 s | min gap for Damage / Attack character sounds | 8.3 |
| 0.5 | Happy factor | 8.3 |
| 0.2 s, impact > 1 | item impact sound interval and threshold | 6.8 |
| 0.8, 1 + limb speed | water ambience base volume dry / head in water | 10.1 |
| 10 m/s, 1000 px | full movement speed, distance falloff unit | 10.1 |
| 1 per second | water ambience gain slope | 10.1 |
| 0.75, P / 200 | pressure pitch | 10.1 |
| 20–40 s, 100 px, 0.5–1, 1000 | random ambience interval, offset, gain, range | 10.2 |
| 45–90 s / 5 s, 1500, (depth − 800) / 1500 in [0.4, 1] | hull creak interval / retry, range, volume | 10.3 |
| 1500 px | flow search box and range | 11 |
| 400 | flow strength per level | 11 |
| 2.5, × 2 | vertical flow weight, outside gap weight | 11 |
| 100, 10, 0.01 | min squared smoothed force, min flow, min gap open | 11 |
| 1 / s down, 10 / s up | flow volume slopes | 11 |
| 0.05 | flow and fire stop threshold | 11, 12 |
| 100 px per volume unit | fake pan offset of flow and fire loops | 11, 12 |
| 1000 / 1500 | fire contribution range / fire loop range | 12 |
| 3, × 10, lerp(2000, 10000, (impact − 3)/2) | sub collision sound threshold, damage factor, range | 9 |
| 500 m, 20000, 1 + 2c, 5–10 s | pressure sound zone, range, gain, interval | 9 |
| 5000 px, × 2 sub size | monster music distance | 14.1 |
| 0.25 | flooded music fraction | 14.1 |
| 120 s | `start` music window | 14.1 |
| 25 s / 18 s | death prompt / round end music override | 14.1 |

## 18. Worked examples

1. **Attenuation and pan.** Listener at (0, 0), zoom 1 (z = −100); a one-shot with range
   1000 at (600, 0): 2-D 600 ≤ 1000 → starts; d = √(600² + 100²) = 608.3; near 400 →
   g_d = (1000 − 608.3) / 600 = 0.653; direction 80.5° to the right. Zoomed out to 0.5
   (z = −200): d = 632.5, g_d = 0.613.
2. **Gain clamp before attenuation.** Same sound with `volume` 3 at `soundvolume` 0.5:
   3 × 0.5 = 1.5 → 1 → × 0.653 = 0.653 (not 0.98).
3. **Damage sound.** `StructureBlunt`, D = 45, no tags: candidates are the 7 plain
   entries (glass ones need the tag). Not all minimums exceed 45 → continue. D' =
   45 + jitter, say 52 → entries 25–70, 25–70, 40–80, 40–100 → one of four. D = 2 → every
   plain minimum (≥ 3) is above 2 → silence. A glass wall (tag `glass`) with D = 2 →
   glass impact 0–10 qualifies; D' = clamp(2 ± 10) ∈ [0, 12] → 0–10 or 5–15 (and, if D' ≥
   10, 10–50 / 10–100).
4. **Flow.** A hull breach (gap to outside) 600 px left of the listener, smoothed force
   (150, −40): F = 150 + 2.5 × 40 = 250, × 2 = 500 → level min(floor(1.25), 2) = 1
   (medium); falloff 0.4; g = 1 → left target 0.6. Volume rises 10/s: 0.6 after 0.06 s.
   The medium flow loop plays at listener x − 60, gain 0.6; d = √(60² + 100²) = 117 <
   near 600 → no attenuation, ≈31° left. Doors closing do not muffle it (form D).
5. **Water ambience.** Controlled character dry inside its sub moving at 5 m/s, no
   pressure: a = 0.8, moving = 0.5, inside = 1: in = 0.8 × 0.5 × 0.4 = 0.16, moving =
   0.16, out = 0 (× level `waterambiencevolume`, × `soundvolume` at output). Head under
   water while swimming at 2 m/s inside: a = 3 → in = moving = 0.6.
6. **Hull creak.** Sub 1550 m below the level top: (1550 − 800) / 1500 = 0.5; at 500 m:
   clamp(−0.2) = 0.4.
7. **Pump loop.** `volumeproperty="CurrFlow"`, `volume` 0.001, flow 600 → target 0.6.
   The loop starts at 0.01 and reaches 0.6 after 6 updates (0.11, 0.21, …, 0.51, 0.6).
   Pump breaks (condition 0): `OnActive` stops (fade); the next update the `Always` broken
   loop may start (§6.3).
8. **Muffle path.** Controlled character in hull A, a sound in hull B, range 500; A and B
   joined by an open door; path = 300 to the door's segment + 400 to the sound = 700 >
   500 → muffled; with range 1000 → not muffled; door closed (open state < 0.1) → no path
   → muffled. Wearing a diving suit → muffled regardless.
9. **Character idle.** `soundinterval` 10, initial timer 6.3: the first idle sound
   plays at 6.3 s (a 2 s clip, until 8.3 s) and the timer becomes 10. A hit at 7 s: the
   clip still plays → no damage sound. A hit at 9.5 s: clip finished; 10 − timer = 10 −
   6.8 = 3.2 ≥ 2 → the damage sound plays and the timer is 10 again, so the next idle
   attempt is at 19.5 s.
10. **Turret move.** ω = 0.3 rad/s → move loop gain clamp(0.3, 0.5, 1) × 0.3 (volume) =
    0.15; ω drops to 0.07: unchanged; to 0.04: end sound once.

## 19. Notes for Abyssal

### 19.1 Must emulate

1. Listener rules of §3 (view target, camera fallback, z = −100/zoom, per-frame update);
   muffle decisions from the controlled character (§4.5), including the diving-suit
   low-pass multiplier.
2. Entry points and their differences (§4.1): which ones are range-gated, which muffle,
   which re-check, which follow their emitter (§4.8).
3. Linear clamped attenuation on the 3-D distance with near 0.4 R, applied **after** the
   [0, 1] clamp (`audio.md` §3.2), and the compression estimate using the same distance
   (`audio.md` §3.4).
4. Limits: 5 per file, shared 32-source pool, no stealing; retry behaviour of driven
   loops (§4.7).
5. Sound-file kinds and their attribute use (§2.2), damage selection (§2.3), flow/splash
   ordering (§2.4).
6. Round sound attributes, volume property, pitch ranges (§5), item component machinery
   with the single-loop-per-component rule and its quirks (§6.3), the update driver and
   stop rules (§6.2, §6.5), component specifics (§6.7).
7. Character sound gate and triggers (§8.2–§8.3), limb hit sounds and footsteps (§8.4),
   damage sounds on characters (§8.5).
8. Ambience (§10), flow (§11), fire (§12), splash (§13) with their timers, slopes and
   fake pan positions.
9. In-game music type order and slots 1, 3–5 (§14), including the `default` memory
   quirk.
10. Client-only (§16): the simulation only exposes state and events; all channel state
    lives in the client audio layer.

### 19.2 Cannot be matched exactly

- OpenAL Soft's pan law, HRTF auto-selection, resampler and limiter (`audio.md` §8.2);
  Abyssal implements a documented equal-power pan from the listener-relative azimuth
  (including the z offset) and linear attenuation; measured parity is UNVERIFIED.
- The audio-thread timing of fade-out-and-dispose (≈ 100 ms); Abyssal uses a fixed 0.1
  gain step per 10 ms of audio time.
- Muffled copies: Abyssal may filter live instead of keeping a second decoded buffer, as
  long as the response is the 600 Hz 2nd-order low-pass and switching keeps the position.

### 19.3 Implementation hints (not behaviour)

- The simulation side (`abyssal-sim`) already produces the inputs: step events, item
  `IsActive`/condition/use flags, door state changes, fires, gap smoothed flow, impacts,
  damage results. The client audio layer should consume them from snapshots/events and
  keep all channel state (loops, timers, character sound timers) on the client.
- Volume properties (§5.4) need a by-name property read of components (CurrFlow,
  CurrentVolume, …); the set used by vanilla is small (§2.6.4); a generic lookup through
  the property registry keeps mods working.

## 20. UNVERIFIED (running-game checks)

1. Pan law and HRTF on headphones for positional mono sources (`audio.md` §9 item 10):
   record a mono test tone item in a test mod at ±100 px and ±600 px at zoom 1.
2. Fade-out-and-dispose length (§4.9): record an item loop being switched off (e.g. a
   fabricator finishing) and measure the tail.
3. Diving-suit muffling (§4.5): stand in a dry room next to a running pump with and
   without a suit; the suit should dull every sound.
4. Status-effect channel sharing between characters (§7.1): two characters with the same
   affliction sound effect at once; only one should be audible at a time.
5. Turret double `OnUse` per circuit-fired shot (§6.7; same check as `turrets.md` §8).
6. `default` music kept for the whole round regardless of intensity (§14.5): play a round
   until intensity rises above 30 and note whether the default track changes.
7. Water ambience pitch drop to 0.75 under pressure (§10.1): enter a hull at deadly
   pressure without a suit.

## 21. Decisions for the user

None. (Pan law and HRTF are covered by the `audio.md` §8.3 proposals already raised.)

## 22. Test plan

Fixtures: hand-written sounds XML and item/character XML snippets; generated PCM
(sine tones, impulses); a fake listener and fake world (hulls, gaps, doors) built in the
test. No install files.

Unit tests:

1. Attenuation: gain for distances below near, at near, mid, at far, beyond; z offset
   from zoom (examples 1–2); clamp before attenuation.
2. Range gate: forms A/B/E refused beyond range (2-D), item loop gate with z, forms C/D
   never gated.
3. Muffle: no controlled character → not muffled; head in water; low-pass multiplier
   0.2 and its recovery over 5 updates; inside/outside combinations; Dijkstra path through
   open/closed/broken doors and gaps with open < 0.5; path cost vs range (example 8).
4. Damage selection with a seeded RNG: tags, below-minimum silence, (0,0) entries,
   jitter and clamp (example 3).
5. Flow: gap filtering (open, force, F < 10, linked hulls), level choice, left/right
   sums, slopes 1/s and 10/s, immediate stop below 0.05, fake position (example 4),
   psychosis minimum.
6. Fire loops: zero reset each step, fade-out stop, position, gain = max side (with
   `fire.md` §14.3 contributions).
7. Water ambience: example 5; distance falloff for subs the character is not in;
   pressure subtraction per sub; gain slope and 0.01 stop; pitch.
8. Random ambience and hull creak timers with a seeded RNG; creak volume (example 6);
   friendly outpost and outpost-sub exclusions.
9. Round sounds: attribute defaults, `file`/`sound` fallback, pitch parsing
   (`1.5`, `0.8,1.2`, `0.1,0.2` → 1, `1,5` → error), volume property lookup (own, item,
   `targetitemcomponent`, missing → 0, ×volume capped at 1).
10. Item component sounds: loading errors (no file, bad type), selection modes including
    the `Manual` clamp mismatch, single loop per component (example 7), `OnActive` after
    3 updates, `OnUse` loop stopped when not used, `OnBroken` + stop, `onlyinsamesub`,
    one-shots following the item, loop gain steps.
11. Character sounds: interval gate, min gap, factor, tag subsets, refusal keeps the timer
    (example 9); limb hit sound water rule and wearable double sound; ladder 0.4 s.
12. Limits: sixth instance of a file refused; 33rd sound silent; driven loops retry.
13. Music: type order of §14.1 with a scripted world; monster weighting; noise loop and
    intensity layer slot filling; override durations; `default` memory quirk.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`): the counts and values of §2.6 (kinds,
damage ranges, music types, round sound types and attributes); every round sound file
in vanilla items and characters resolves; flow and splash lists have 3 and 10 entries in
the documented order.

Parity (recordings of the original, compared with Abyssal): §20 items; a pump starting
and stopping; a door opening in another room (muffled) and in the same room; a breach
flow at several distances; standing next to a fire growing past 100 and 200 px.

## 23. Ledger notes (to apply)

- `ledger/sounds.toml`, `C/Sounds/SoundPlayer.cs`: append "World audio: positional play
  forms, range gate, muffle decision, water ambience, flow, fire, random ambience, hull
  creaks, splash and damage selection, in-game music types and slots 1/3–5. (spec:
  docs/specs/world-audio.md §2–§4, §9–§14)". Status stays `studying`.
- `ledger/sounds.toml`, `C/Sounds/SoundManager.cs`, `C/Sounds/SoundChannel.cs`,
  `C/Sounds/Sound.cs`: add "listener, distance model, positional channel properties,
  fade-out-and-dispose (spec: docs/specs/world-audio.md §3, §4)".
- `ledger/sounds.toml`, `C/Sounds/SoundPrefab.cs`: add "damage sound attributes, flow and
  splash ordering (spec: docs/specs/world-audio.md §2)".
- `ledger/map.toml`, `C/Map/RoundSound.cs`: `todo` → `studying`, source `reference`,
  notes "Round sound attributes, sharing, pitch range, volume property (spec:
  docs/specs/world-audio.md §5)".
- `ledger/characters.toml`, `C/Characters/CharacterSound.cs`: `todo` → `studying`, notes
  "Character sound states, interval gate, triggers (spec: docs/specs/world-audio.md
  §8)". Add the same spec reference to the entries for `C/Characters/Character.cs`,
  `C/Characters/Animation/Ragdoll.cs`, `C/Characters/Limb.cs`.
- `ledger/items.toml`, `C/Items/Components/ItemComponent.cs`: notes add "item sounds,
  selection modes, looping and one-shot rules (spec: docs/specs/world-audio.md §6)"; the
  component files of §6.7 (`Door`, `Turret`, `Powered`, `Reactor`, `Rope`, `RangedWeapon`,
  `SwappableProsthetic`, `Repairable`, `ConnectionPanel`, `LightComponent`,
  `ElectricalDischarger`, `Holdable`) get "(sounds: docs/specs/world-audio.md §6.7)".
- `ledger/statuseffects.toml`, `C/StatusEffects/StatusEffect.cs`: notes add "(sound
  details: docs/specs/world-audio.md §7.1)".
- `ledger/map.toml`, `C/Map/SubmarineBody.cs`, `C/Map/Explosion.cs`,
  `C/Map/Levels/LevelObjects/LevelObject.cs`: add "(sounds: docs/specs/world-audio.md §7,
  §9)".
- `ledger/characters.toml`, `C/Characters/Health/AfflictionPsychosis.cs`: add "(fake flood
  and impact sounds: docs/specs/world-audio.md §9, §11)".

## 24. Implementation status (Abyssal)

2026-12-21: §9 level and depth sounds: submarine collisions with the level
(`StructureBlunt`, `StructureSlash` against damage-on-touch walls; damage impact × 10; range
lerp(2000, 10 000, (impact − 3) ÷ 2) with the factor clamped to [0, 1] — Abyssal reading,
**wrong**: the original does not clamp, and the Slash/Blunt split, empty-result rule and
structure choice differ too, `physics.md` §6.8.7, §6.8.9 item 6;
tags of the structure that took the most damage), the depth `Pressure` sound (gain 1 + 2c,
range 20 000, at the sub's position + a random offset of length U(0, min(w, h))) and the
wall strain `StructureBlunt` U(0, 100) at each wall hit by depth damage, and `icebreak` when
a destructible level wall breaks. Queued by `sim/sub_level.rs` (`LevelSound`), played in
`crates/abyssal/src/view/audio/mod.rs`.

Implemented (2026-12-20) for the submarine view (`play --sub`), which acts as the game
screen with a main submarine and no level:

- **Engine** (`crates/abyssal-audio`): `spatial.rs` — listener (z = −100/zoom), linear
  clamped attenuation with near 0.4 R applied after the [0, 1] clamp (§4.3), Abyssal's pan
  law (§19.2; documented on `pan_gains`), the muffle low-pass as a live 600 Hz 2nd-order
  Butterworth biquad that runs on every frame so switching keeps the position (§4.6,
  §19.2). Mixer: positional voices (position, near/far changeable while playing), pitch
  0.25…4 (§5.3), fade-out-and-dispose at 0.1 gain per 10 ms (§4.9), ended/refused voices
  reported to the client so driven loops retry on the next frame (§4.7), compression
  estimate including the distance factor (`audio.md` §3.4). Limits unchanged: 32 voices,
  5 per file (sounds are shared per file path), no stealing.
- **Content** (`crates/abyssal-content`): `sounds.rs` reads every world kind (§2.2:
  `volume`, `range`, `sourcepool`, damage attributes) with overrides; flow/splash order
  by package then document order (§2.4). `round_sound.rs`: round sound attributes and
  pitch parsing (§5.1, §5.3), item component sounds with `ActionType` / selection modes
  and their load errors (§6.1), `poweronsound`, `manuallyselectedsound`,
  `impactsoundtag`, character sounds and `soundinterval` (§8.1), limb sound tags (§8.4).
  Item prefabs carry them (`ItemPrefab::sounds`, files resolved through the owning
  package).
- **Simulation accessors** (`crates/abyssal-sim/src/sim/audio.rs`, read-only): item world
  position and condition, component `IsActive`, power state, door state with its gap,
  and component properties for `volumeproperty` (`CurrFlow`, `CurrentVolume`,
  `CurrentBrokenVolume` of engines and pumps, `FissionRate`, `Charge`,
  `PowerConsumption`, `SmoothedTotalOxygenFlow`, a few more).
- **Client** (`crates/abyssal/src/view/audio/`): forms A–E (§4.1) with the 2-D range
  gate and muffling; the muffle decision with hull lookup and the Dijkstra path rule
  through doors and gaps (§4.5); damage selection (§2.3) and splash index (§13); the
  item machinery (§6.2–§6.5: single loop per component, `Manual` count-clamp quirk,
  `OnActive` after 0.02 s, loop fade-in 0.1 per update, muffle re-check every 0.2 s,
  one-shots follow the item, `OnUse`/`OnSecondaryUse` stop when unused, `OnBroken` +
  `OnActive` stop on reaching condition 0, `onlyinsamesub`); door sounds on state changes
  (`OnOpen`/`OnClose`/else `OnUse`); sonar `OnUse` per ping (`MachineEvent::SonarPing`);
  power-on sounds (§6.7); water ambience, random ambience, hull creaks (§10), flow
  (§11), fire loops (§12, `fire.md` §14.3); footsteps and ladder steps from
  `CharacterEvent::Step` with the water rule (§8.4); `LimbBlunt` on impact damage and
  joint-break sounds on severing (§8.5); limb splashes (§8.5); `Die` on death and
  `implode` (§8.6); the character sound gate (§8.2). The view's debug explosion (key B)
  plays `StructureBlunt` damage sounds with the walls' tags.
- **Music** (`crates/abyssal/src/play/sound.rs`, `view/music.rs`, 2026-12-22): six slots, all type
  rules of §14.1 (`MusicWatch`), the biome's noise loop, the intensity of `events.md` §6
  (`sim/music.rs`) for the layers of slots 3–5, forced types at the end of a round, the `default`
  memory quirk (§14.5), muting (§14.4). The sound system lives on over screen changes, so music fades
  instead of stopping.
- **Bodies** (2026-12-22): item impacts and splashes (§6.8) from `ItemContact`, limb splashes from
  `CharacterEvent::Splash`, `OnFailure` of doors, the low-pass multiplier from
  `Simulation::hearing`.

- **Weapons and status-effect sounds** (2026-12-20, `crates/abyssal/src/view/audio/weapons.rs`,
  driven by `Simulation::take_weapon_events` and the tick's effect hooks): items created
  at runtime join the item sound list; ranged weapon and turret `OnUse` on every shot,
  melee `OnUse` at the swing start (§6.6–§6.7); projectile `OnSuccess` + `OnImpact` at the
  hit; limb damage sounds `LimbSlash`/`LimbBlunt` with D = max(damage, bleeding) (§8.5);
  structure damage sounds of hits (`StructureBlunt`, wall tags, §9); status-effect sounds
  (§7.1: one channel per effect object, `loop` and `selectionmode` of the last child,
  `dontmuffle`, looping keep-alive 0.1 s) — explosions' booms, pin pulls, casings, reloads;
  the turret move channel (`startmovesound`/`movesound`/`endmovesound` by |ω|).
  `chargesound` of ranged weapons and turrets and the tinnitus (`WeaponEvent::Tinnitus`) since 2026-12-22.
  Still hooks there: the second
  generic turret `OnUse` on sender-less triggers, status-effect volume properties, the 1 s
  decode delay (a sound still decoding is skipped), duration-entry restarts.

Not yet (documented hooks; each needs a system that does not exist yet):

- Status-effect sounds (§7, `status-effects.md` §12.1), attack sounds, explosion
  sounds; level object sounds (§7.2).
- Item use and its triggers: `OnUse` of weapons/tools/controllers, `OnSecondaryUse`,
  `OnPicked`, `OnFailure`/`OnSuccess`, `OnImpact`, `OnWearing`,
  `OnEquippedAsProsthetic`; door crowbar `OnPicked`; turret, ranged
  weapon, rope, connection panel, repairable, light zap, junction box zap, swappable
  prosthetic and reactor boost channels (§6.7).
- Character sounds that need AI, attacks or info: idle/attack/happy/unhappy triggers
  (§8.3; the timer runs, nothing is played), `Damage` from attacks, tagged sounds (no
  character info, so humans' `Male`/`Female` damage sounds never match), limb hit sounds
  of ragdoll impacts > 3 (no impact event per limb), door pushes. Wearable step
  sounds (§8.4 step 3) are played since 2026-12-20 from `CharacterSnapshot::worn`
  (`view/audio/mod.rs` `step_sound`).
- Level-dependent parts: hull creak depth (volume stays 0.4), `waterambiencevolume`,
  depth/pressure damage sounds, submarine collision sounds (§9), the pressure timer of
  the water ambience, psychosis fake flood/impact sounds.
- Streams are decoded whole (`stream="true"` round sounds play buffered; one vanilla
  element).

Assumptions (Abyssal choices, not spec facts):

- Stereo positional sources are attenuated by distance but not panned (§4.4 says they
  are not spatialised; whether OpenAL Soft attenuates them is UNVERIFIED).
- The listener follows the controlled character's collider, else the camera centre;
  positions are in simulation world space (the view draws shifted by the sub's drift).
- `LimbBlunt` damage on impact uses D = max(the character's strongest impact after the
  tick, impact damage ÷ 10); the per-limb hit sound is not available (no event).
- The footstep water rule uses the limb's body position as its bottom and
  max(width, height, 2 × radius) × scale × limb scale as its extent.
- Joint-break sounds play at the severing midpoint (not limb A's draw position).
- Sounds are decoded in the background on first request (everything the loaded items and
  sounds files use is requested at start); until then a request plays nothing (§4.7).
  They stay in memory as 16-bit samples, as the decoder gives them. Unlike the original
  (§5.2) a round takes over what the last one decoded; what it did not need itself is let
  go when it ends. Nothing is heard of either.
- Character and item sound files resolve through their owning package (`%ModDir%`;
  the Home & Harbor cyborgs need it).
- The output stream uses ≈ 20 ms periods (ADR 0009); the original's OpenAL latency is
  not reproduced beyond "starts promptly".
- The view is always the game screen with a main submarine, so the §10 fade-outs for
  "no main sub / other screen" never run there.

Observed in the view (follows from the spec, not a bug): an item loop whose 2-D distance
is within its range but whose 3-D distance (listener z = −100/zoom) is not starts by
§6.3.1 and is stopped by the next §6.3 step 4, every other update; zoomed out the ring
where this happens widens (zoom 0.3: 2-D distance between 0.55 R and R for R = 400).

Spec questions:

1. §6.1 says the 20 empty `<sound />` of the DLC door file hit the "no file path" error.
   Those doors are variants (`variantof="door"`), and the variant merge
   (`abyssal-xml` `merge_variant`) fills each empty child from the parent's element at the
   same position, so after merging they are the parent's sounds and Abyssal reports no
   error (the install test finds 0 item sound errors; the two vent sounds "without type"
   were not found either). Please confirm against the original's variant merge whether
   the errors (and dropped sounds) really happen, and correct the survey in §2.6.4 / §6.1.

Tests: unit tests in `crates/abyssal-audio/src/spatial.rs` and `mixer.rs` (examples 1–2,
distance edges, pan law, low-pass response, positional mixing, refusal reporting,
dispose fade, pitch, muffling), `crates/abyssal-content/src/sounds.rs` and
`round_sound.rs` (world kinds, ordering, pitch parsing, item and character sounds),
`crates/abyssal/src/view/audio/` (`muffle.rs`: example 8, gaps/broken doors,
inside/outside, low-pass recovery; `bank.rs`: example 3, splash index; `items.rs`:
example 7, single loop, range stop, selection modes, volume property, `onlyinsamesub`;
`ambience.rs`: examples 4–6, water slope/pitch, fire contributions, random ambience;
`characters.rs`: example 9, water footsteps, ladder and splash intervals). Ignored
install test `view::audio::install_tests::every_world_sound_loads_and_decodes`.
