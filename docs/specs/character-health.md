# Character health: vitality, damage, oxygen, pressure, stun, death (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the **health
container** every character owns: its configuration from the character file, the set of
afflictions it holds (whole-body and per limb health), max and min vitality, how
afflictions are admitted, scaled, stacked and resisted, how attacks become afflictions on
a limb, how vitality is computed, the per-tick health update inside the character update,
bleeding and bloodloss, breathing and suffocation, pressure and implosion, stun,
unconsciousness, death, CPR and revive, plus the fields that go to the network and to
saves. The affliction prefab format and per-affliction behaviour are in `afflictions.md`.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§21 says how).

Related: `afflictions.md` (prefab format, effects, instance update, special classes),
`game-loop.md` (§4.2 per-character update order, §8 random streams, §12),
`hull-water.md` (§2.8 oxygen, §2.4 lethal pressure, §9–§10 readers/writers),
`physics.md` (unit ratio, limb bodies), `random.md` (§3.1 streams, §3.3 helpers),
`docs/adr/0013-ecs-world-and-tick-schedule.md` (`TickSet::Characters`). Specs being
written in parallel and referenced only as hooks: fire (`fire.md`), characters and
ragdolls (severing, animation, husk appendage), status effects, AI, UI.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Characters/Health/CharacterHealth.cs` (limb health config, container state,
  thresholds, application, resistances, reductions, removal, update, oxygen, vitality,
  max vitality, kill, cause of death, treatments, prediction, network write, save, load)
- `C/Characters/Health/CharacterHealth.cs` (network read, oxygen sounds, blood
  particles, tints and overlays, visual refresh interval — not the health window UI)
- `S/Characters/Health/DamageModifier.cs` (damage modifiers on limbs and wearables)
- `V/Characters/Health/HealingCooldownServer.cs`,
  `C/Characters/Health/HealingCooldownClient.cs` (healing request cooldown, only as a
  hook)
- `S/Characters/Character.cs` (update order, pressure, oxygen available, stun, damage
  entry points, implode, kill, revive, vitality properties, pressure protection, health
  multipliers, ability resistances, attack skill gain)
- `S/Characters/Attack.cs` (attack result, affliction templates, damage multiplier, damage
  application paths — only as far as health receives them)
- `S/Characters/Limb.cs` (limb damage: probabilities, damage modifiers, armour sectors,
  multipliers, attack result)
- `S/Characters/CauseOfDeath.cs`
- `S/Characters/Params/CharacterParams.cs` (health parameters, needs air / water)
- `S/Characters/Animation/HumanoidAnimController.cs` (CPR)
- `S/Characters/CharacterNetworking.cs`, `V/Characters/CharacterNetworking.cs`,
  `C/Characters/CharacterNetworking.cs`, `V/Networking/GameServer.cs`,
  `S/Networking/NetworkMember.cs` and `S/Networking/ServerSettings.cs` (update period,
  tick rate), `S/Networking/NetConfig.cs` (health update interval and status message)
- `S/Map/FireSource.cs` (only: burn damage to characters, as a hook)
- `S/StatusEffects/StatusEffect.cs` (only: how a status effect delivers afflictions)
- `S/Timing.cs` (fixed step)
- Install data (read, not copied): `Content/Characters/Human/Human.xml`,
  `Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml`, monster character files
  (Crawler, Mudraptor, Moloch, Husk, Hammerhead, Watcher), `Content/Jobs.xml`,
  `Content/Afflictions.xml`, `Content/Items/Diving/divinggear.xml`

## 1. Units, time, overview

- Time step dt = 1/60 s (`game-loop.md` §1.1). All rates below are per second × dt.
- **Strength**: an affliction's magnitude (0..its max strength, `afflictions.md` §5.1).
- **Vitality**: health points. `vitality = max vitality − Σ vitality decreases`.
  "Health %" = vitality / max vitality × 100.
- **Oxygen amount**: −100..100 per character, stored as the `oxygenlow` affliction
  (strength = 100 − oxygen amount, §9.2).
- **Oxygen available**: 0..100, what the character can currently breathe (§9.1).
- Positions in display units, Y up (`physics.md`).

### 1.1 Constants

| Name | Value | Where | Meaning |
|---|---|---|---|
| Insufficient oxygen threshold | 30 | CharacterHealth | oxygen available below this → losing oxygen |
| Low oxygen threshold | 50 | CharacterHealth | **[client]** heartbeat sounds below this oxygen amount |
| Oxygen loss rate (conscious) | 5 /s | CharacterHealth | × (1 − R), ÷ (1 + hold-breath stat) |
| Oxygen gain rate | 10 /s | CharacterHealth | × (1 + R) |
| Oxygen loss rate (unconscious) | 1 /s × max(0.1, 1 − R) | CharacterHealth | regardless of oxygen available |
| Oxygen amount range | −100..100 | CharacterHealth | `oxygenlow` strength 0..200 |
| Oxygen available easing | 50 /s | Character | max change per second toward the source |
| Hull oxygen use | 700 /s | Hull | per breathing character (`hull-water.md` §10) |
| Hull breathing rule | available × 0.98 < hull % | Character | only then hull oxygen is consumed |
| Pressure kill delay | 5 s | CharacterHealth | constant (never changed) |
| Lethal pressure for characters | ≥ 80 | Character | or outside any hull |
| Pressure organ damage start | timer > 0.5 | Character | 0.1 × kill delay |
| Pressure organ damage rate | timer / 10 per s | Character | `organdamage` strength |
| Implosion timer | ≥ 100 | Character | |
| Pressure protection lifetime | 0.1 s | Character | must be re-set by equipment every tick |
| Unconscious stun floor | 5 s | Character | stun kept ≥ 5 while incapacitated |
| Knocked-down stun time | > 1 s | Character | stun timer before "knocked down" |
| Minimum stun | one step (1/60 s) | Character / CharacterHealth | smaller stuns ignored when not already stunned |
| Default min vitality | −100 humans, 0 others | CharacterHealth | attribute `minvitality`; characters with a job: −max vitality |
| Default max vitality | 100 | CharacterParams | `vitality` |
| Limb damage normaliser | max vitality / 2 | CharacterHealth | movement penalty per limb (§15.1) |
| Health network interval | +server update interval per update, max 2 s (10 s dead) | NetConfig | §16.1 |
| Visual refresh | 0.5 s | **[client]** | tints and overlays |
| Max physics body velocity | 64 sim units/s | NetConfig | impulse clamps |

All "Matches original behaviour" constants; Abyssal reproduces them exactly.

## 2. Configuration (character file)

### 2.1 `<Health>` element

A character file may contain several `<Health>` elements (also inside a variant's
override): one is chosen per character, weighted by `commonness` (default 1), with the
character's construction generator: a game MT seeded with `StringToInt(character seed)`
(`random.md` §4.1, §6.2). That generator makes exactly two possible draws, in this order,
and nothing else in the constructor uses it:
1. the `<Inventory>` element, if there are two or more (weighted pick, `random.md` §3.5);
2. the `<Health>` element, if there are two or more (same pick, 1 draw).

A single candidate is taken without a draw, so a character with one inventory element and
three health elements uses draw #1 for health. The candidate lists are the direct
children of the character prefab's config element in document order (for a variant, the
prefab's merged element, `character-params.md`); if the variant override contains at
least one `<Inventory>` (resp. `<Health>`), the override's elements replace the list.
The enemy AI element choice uses a separate generator with the same seed (`random.md`
§6.2), so it does not shift these draws. No `<Health>` → defaults (§2.4). In a variant
file whose chosen `<Health>` has no `<Limb>` children, the limb healths come from the
original file's first `<Health>`.

Attributes (health parameters; case-insensitive):

| Attribute | Default | Meaning |
|---|---|---|
| `vitality` | 100 | unmodified max vitality (§4) |
| `minvitality` | −100 for humans, 0 otherwise | death threshold for characters without a job (§4.2) |
| `doesbleed` | true | can bleed (also false for machines) |
| `crushdepth` | +∞ | real-world depth in metres; negative legacy values are converted: `−value × display-to-real ratio + 1000` (warning) |
| `usehealthwindow` | false | UI |
| `bleedingreduction` | 0 | bleeding healed per second (§7.3) |
| `burnreduction` | 0 | burns healed per second |
| `constanthealthregeneration` | 0 | "damage"-type afflictions healed per second |
| `healthregenerationwheneating` | 0 | "damage" healed per second while eating |
| `stunimmunity` | false | ignores stun unless EMP-vulnerable and EMP'd (§10) |
| `poisonimmunity` | false | ignores `poison`/`paralysis` types |
| `poisonvulnerability` | 1 | multiplier of `poison`/`paralysis` strength (0 = immune) |
| `empvulnerability` | 0 | ≤ 0: immune to `emp` type; > 0: multiplier |
| `applymovementpenalties` | true | limb damage slows (animation) |
| `diefrombeheading` | true | losing the head kills (`ragdoll.md` §3.4, `prosthetics.md` §2.3) |
| `allowseveringlegs` | false | walking characters may lose leg parts and the waist while alive (`prosthetics.md` §1.2) |
| `applyafflictioncolors` | false | face/body tints (`afflictions.md` §6.1) |
| `immunities` | "" | comma-separated affliction identifiers the character is immune to |

Character-level attributes used here: `needsair` (false), `needswater` (false),
`ismachine`, `husk`, `huskedspecies`, `nonhuskedspecies`, `usehuskappendage`,
`bleedparticleair`, `bleedparticlewater`, `bleedparticlemultiplier`, blood decal.

### 2.2 `<Limb>` children (limb healths)

Each `<Limb>` child of the health element (name compared case-insensitively) is one
**limb health**, numbered from 0 in document order. Ragdoll limbs point at one with their
`healthindex`. Attributes and children:
- `name` (default `generic`): UI text `HealthLimbName.<name>`;
- `<Sprite>` (with `highlightarea`), `<HighlightSprite>`: health window UI;
- `<VitalityMultiplier identifier(s)="…" type(s)="…" multiplier="x">` (multiplier default
  1): vitality decreases of afflictions **on this limb health** with a listed identifier,
  and/or a listed type, are multiplied by `x` (§6.2). `name` instead → error, skipped.
  Ids/types not matching any prefab → warning. A duplicate id/type within one limb health
  is a hard error in the original (dictionary insert); Abyssal reports a content error.

No `<Limb>` children → one generic limb health. Limb healths that no ragdoll limb uses →
warning ("does nothing").

### 2.3 Vanilla values (1.15.40.0)

Human: vitality 100, bleeds, crush depth 6000, burn reduction 0.075/s, other reductions 0,
not stun- or poison-immune, affliction colors on, needs air. Six limb healths:

| Index | Name | Multiplier | Ragdoll limbs (healthindex) |
|---|---|---|---|
| 0 | Head | type `damage` ×2.0 | Head |
| 1 | Torso | type `bleeding` ×2.0 | Torso, Waist |
| 2 | LeftArm | type `damage` ×0.5 | LeftArm, LeftForearm, LeftHand |
| 3 | RightArm | type `damage` ×0.5 | RightArm, RightForearm, RightHand |
| 4 | LeftLeg | type `damage` ×0.5 | LeftThigh, LeftLeg, LeftFoot |
| 5 | RightLeg | type `damage` ×0.5 | RightThigh, RightLeg, RightFoot |

Monsters (examples): Crawler 80 (bleeding reduction 0.2, eating regen 10, poison
vulnerability 2), Mudraptor 150, Hammerhead 350 (stun immune), Watcher 500 (needs water,
stun immune), Moloch 1250 (constant regen 0.1, stun immune), Husk 200 (min vitality −100,
bleeding reduction 10, burn reduction 0.1, regen 0.5). None of them needs air.
Jobs: `vitalitymodifier` 0 for all vanilla jobs except one (10). Diving gear pressure
protection 4000–6650 m.

### 2.4 Default container (no `<Health>`)

Vitality 100 (max vitality is left unset until the first update computes it, §4.1),
bleeds, no health window, one generic limb health, min vitality 0. The character params'
health values are overwritten (does bleed = true, use health window = false).

## 3. Container state

| Field | Meaning |
|---|---|
| afflictions | ordered map **affliction instance → limb health or none** (none = whole body). Order = .NET dictionary enumeration: insertion order, but a removed entry's slot is reused by the next insertion (most recently freed first). Abyssal must reproduce this order (§19) |
| irremovable | four whole-body instances created first, in this order: **bloodloss, stun, pressure, oxygenlow** (strength 0). They are never removed from the map, only set to 0 |
| limb healths | §2.2 |
| vitality | cached result of §6.1; reads as min vitality while dead |
| max vitality | §4.1 |
| min vitality (raw) | attribute value (§2.1) |
| paralysed | some `paralysis`-type affliction at max strength (§6.1) |
| stun timer | seconds the stun has been > 0 (§10.3) |
| was in full health | vitality ≥ max at the start of the last update |
| unkillable | flag (cheats, scripted characters): no afflictions except buffs, no damage, no kill |
| show damage overlay | **[client]** |
| pressure kill delay | 5 s |

Character fields used: god mode (no health changes at all), needs air, needs water,
oxygen available, pressure timer, pressure protection, health multiplier, human prefab
health multiplier, ability resistances, stats, last damage (attack result), last damage
source, attackers.

## 4. Max and min vitality

### 4.1 Max vitality

Recomputed at the start of every health update (§7.2) and on `SetVitality`:

`M = (vitality + job vitality modifier) × human prefab health multiplier
     × campaign multiplier × (1 + stat MaximumHealthMultiplier) × health multiplier`

- job modifier only if the character has a job;
- human prefab multiplier: from the NPC prefab (`healthmultiplier`, times
  `healthmultiplierinmultiplayer` in multiplayer), else 1;
- campaign multiplier (only in a campaign): crew vitality multiplier for characters on
  the player team, non-crew vitality multiplier otherwise (campaign settings, ranges
  0.5–2 and 0.5–3);
- **health multiplier**: status effects may push values during the tick
  (`StackHealthMultiplier`); the character keeps the largest value ≥ 1 and the smallest
  ≤ 1 and, right before the health update, sets
  `health multiplier = largest − (1 − smallest)` and resets both to 1. Without pushes it
  is 1.

At construction from a `<Health>` element, vitality = max vitality = `vitality`.

### 4.2 Min vitality (death threshold)

- Characters with a job: **−M**.
- Others: the `minvitality` attribute (−100 for humans, 0 for other species by default).

Examples: crew human with M = 94.38 (§21 test 1) dies at vitality ≤ −94.38; a jobless
human NPC at ≤ −100 whatever its M; a crawler (M 80, no attribute) at ≤ 0, i.e. it dies as
soon as it would fall unconscious; a husk (`minvitality` −100) at ≤ −100. While dead,
vitality reads as the raw attribute value (−100 for every human, also with a job).

## 5. Admitting afflictions

### 5.1 Entry points

| Entry | Used by | Path |
|---|---|---|
| `ApplyAffliction(limb?, affliction, allowStacking, …)` | pressure, oxygen effects, CPR results, scripts, husk transfer, space herpes | limb-specific prefab: on the given limb's health, or on **every** limb health when no limb is given; otherwise whole body. Not through limb damage modifiers |
| attack / status effect / fire → `DamageLimb` → limb damage → `ApplyDamage(limb, result)` | weapons, monsters, explosions, status effects, fire | §5.5; the result's afflictions are admitted on the hit limb's health (limb-specific) or whole body |
| `Character.AddDamage(point, afflictions, stun 0)` → closest limb → `DamageLimb` | ragdoll impacts (`ragdoll.md` §8.3), attacks without a target limb (`Attack.DoDamage`), explosions (per affected limb, `attacks-and-explosions.md` §9.3), status effects **with a duration** on a character target (point = the character's position) | §5.5 from step 2 on, with the closest limb of step 1; penetration 0 |
| `SetAllDamage(damage, bleeding, burn)` | revive, cheats | removes all afflictions of the types of `internaldamage`, `burn`, `bleeding` (types `damage`, `burn`, `bleeding`: also whole-body `organdamage`, `acidburn`, `bleedingnonstop`, …); then adds per limb health `internaldamage`, `bleeding` (if it bleeds), `burn` of the given strengths (**unscaled**, unclamped by §5.3); recalculates (may kill) |
| load, network | §16, §17 | direct insertion, no admission rules |

`ApplyAffliction` returns immediately in god mode, and for a non-buff when unkillable
(unless explicitly ignoring unkillability). `ApplyDamage` returns immediately when
unkillable or in god mode; a hit limb with an out-of-range health index → error, nothing.

### 5.2 Admission filters (in this order)

A new affliction is dropped when:
1. it is limb-specific and no limb health is resolved (limb missing);
2. the character is a machine and the prefab does not affect machines;
3. the character does not bleed and the instance is of the bleeding class;
4. the character does not need oxygen (§9.1) and the prefab is `oxygenlow`;
5. the character is stun-immune and the prefab's type is `stun` — unless its EMP
   vulnerability > 0 **and** it currently has whole-body `emp`-type strength > 0;
6. the character is poison-immune and the type is `poison` or `paralysis`;
7. EMP vulnerability ≤ 0 and the type is `emp`;
8. the prefab has `targets` and the character's species is not among them;
9. the identifier is in the character's `immunities`.

### 5.3 Scaling, stacking, creation

`L` = the limb's type (none for whole body), `R` = total resistance to the prefab for `L`
(§5.4), `M` = max vitality.

1. `m = strength × (100 / M) × (1 − R)` — the **modified strength**.
2. For a `stun`-type prefab: if `m <` one step (1/60) and the strength of the irremovable
   stun affliction is ≤ 0 → drop (this reads the affliction itself, not the character's
   `Stun`, so the 1.0 a ragdolled character reports in §10.1 does not count here).
3. Find an existing instance of the **same prefab** on the same limb health (whole body:
   the whole-body slot), first in map order.
4. If found: `new = m` (+ existing strength if stacking is allowed); `new = min(new, max
   strength)`; set through the property (`afflictions.md` §5.1.1, husk cap applies); if it
   is the irremovable **stun** instance, also call `Character.SetStun(new, allow
   decrease, as network message)` (§10.1); reset its duration; take the new source if any;
   recalculate vitality if requested (limb path) — the whole-body path always does.
   **Done.**
5. Otherwise, if `m ≤ 0` → drop (resisted completely, or negative because R > 1).
6. Create a fresh instance with strength `min(max strength, m)` and the template's source
   (draws periodic timers, `afflictions.md` §4); insert it at the end of the map (or into a
   freed slot, §3); achievement and medical clinic hooks; request an immediate health
   network update (§16.1); recalculate vitality if requested.

So `strength` written in attacks and status effects is effectively "percent of a 100-HP
body": a 400-HP monster gets a quarter of the strength. Because "damage" and "burn"
afflictions lose `MaxVitalityDecrease × M` (`afflictions.md` §2.4), the vitality lost is
the same number of HP on any species; bleeding (absolute vitality loss) and stun (seconds)
are **weaker** on high-vitality characters.

With `R > 1`, an existing instance is **reduced** by the application (e.g.
`paralysisresistance` up to 3).

### 5.4 Resistance

`R(P, L) = 1 − (1 − Σ_a r_a(P, L)) × A(P)`

- `r_a` = resistance from every affliction `a` in the map (`afflictions.md` §5.3): non-zero
  when `a` is at or above its activation threshold, its active effect lists P's identifier
  or type, and the effect's limb list is empty, contains `L`, or `L` is none. Summed
  without clamping (can be negative or exceed 1).
- `A(P)` = product of the character's **talent ability resistances** whose key equals P's
  type or identifier, clamped ≥ 0 (1 = no resistance, 0 = full); 1 when there are none.

`R` is used by: admission (§5.3), positive strength change (`afflictions.md` §5.2),
bleeding → bloodloss (§8), oxygen rates (§9.3), attack severance damage (§5.5 step 6).

### 5.5 From an attack to limb afflictions

What health receives when a character is hit (the attack spec owns targeting, cooldowns
and impulses; the ragdoll spec owns severing):

1. `Attack.DoDamage` / `DoDamageToLimb` → `Character.ApplyAttack`: affliction list =
   the attack's templates (plus talent-added ones, which come first); damage multiplier =
   attack damage multiplier × talent multiplier. With a target limb (`DoDamageToLimb`):
   penetration = attack + ranged weapon (the source item's, or its projectile launcher's)
   + talent, and the talent "implode" flag is honoured. Without a target limb
   (`DoDamage`): penetration is **0** (attack, weapon and talent penetration are all
   ignored, so deflecting armour keeps its full multiplier) and the **closest limb**
   (squared distance from the hit position to limb world positions, first minimum in limb
   order; **every** limb counts, severed and hidden ones included) is hit.
2. `DamageLimb(position, limb, afflictions, stun, …)`: first `SetStun(stun)` with the
   legacy attack `stun` (§10.1); friendly fire disabled on a server and attacker on the
   same team (player team) → nothing unless a buff is among the afflictions; impulses
   (physics spec). **Hit point passed on** (derived; certain): with v = limb world
   position − hit world position (px), the limb receives the point limb position + v/100
   (sim) — the hit point **mirrored through the limb centre** — and the attack impulse is
   applied at that same mirrored point. Consequence for armour sectors: §5.5.1.
3. **Limb damage** (`Limb.AddDamage`) — for each template in order (talent-added ones
   first, then the attack's in XML order):
   - draw `u = Value()` from the **unsynced** stream (always, one per template, even when no
     modifier exists);
   - scan the **modifier list** of the limb (§5.5.1): for each modifier that matches the
     affliction: mark "found"; if `u > probability × modifier probability multiplier` → the
     affliction will **not** be applied (keep scanning; this modifier is not collected);
     else if the hit is inside the modifier's armour sector (§5.5.1) → collect it;
   - no matching modifier and `u > probability` → skip the template entirely (no copy, no
     collected modifiers);
   - multiplier `k` = damage multiplier (only if the prefab is affected by attack
     multipliers, else 1) × EMP vulnerability (if > 0 and type `emp`) × poison
     vulnerability (type `poison`/`paralysis`, not poison-immune) × each collected
     modifier's damage multiplier in collection order, where a modifier that deflects
     projectiles and is < 1 is first raised toward 1 by the penetration:
     `lerp(x, 1, penetration)`; × `M/100` if the template multiplies by max vitality;
   - `k ≠ 1` (beyond float tolerance) → a scaled copy of the **non-clamped** strength ×
     `k`; otherwise the template itself with its strength reset to its non-clamped value;
   - talents of the attacker may replace the affliction (even when it will not be applied);
   - if applied: keep it; its source defaults to the attacker. The collected modifiers are
     appended to the result's **applied modifiers** whether or not the affliction is
     applied (for sounds, particles and projectile deflection).
   - Probability semantics: a matching modifier with multiplier m turns the template's
     chance into `probability × m` (the **smallest** product among matching modifiers
     decides, since one failure blocks); `probabilitymultiplier="0"` on armour makes the
     wearer immune to that affliction (vanilla: diving suits halve the husk infection
     chance with 0.5).
4. The **attack result** copies each kept affliction (fresh instances, strength as is,
   source kept; draws periodic timers), with `damage` = Σ nominal vitality decrease
   (`afflictions.md` §3.4 with M = 100; no limb vitality multipliers, no resistances, no
   100/M scaling: it is the damage as a 100-HP body would take it before resistances).
   Strengths are **not** clamped here (a copy may exceed max strength; the decrease is
   evaluated at the clamped strength). **[client]** hit sounds/particles. **[authority]**
   If the character bleeds: bleeding damage = Σ vitality decrease of the result's
   bleeding-class afflictions; when > 0 and the character is in a hull and has a blood
   decal, a blood decal of size `clamp(bleeding damage / 5, 0.5, 1)` at the limb's position
   (not a network event). This step is shared code, but a client refuses a decal whose
   network flag is false (`decals.md` §4.2 step 1), so only the authority creates it; clients
   receive it through the hull decal event (`decals.md` §10.2).
5. `ApplyDamage(limb, result)`: each affliction admitted by §5.3 on the hit limb's health
   (limb-specific) or whole body.
6. Afterwards (`DamageLimb`): missions notified; attacked handlers (AI, karma, damage
   overlay); attacker skill gain (§15.4) if not already dead; if `damage > 0`: last
   damage = result, time stamp, attacker recorded, character **OnDamaged** status effects
   and the hit limb's OnDamaged effects (delta 1.0), which also run affliction OnDamaged
   effects (`afflictions.md` §5.4). Then (`ApplyAttack`) world impulse, then severing only
   if the result damage > 0, with the damage after resistances: Σ over the result's
   afflictions of their vitality decrease at `strength × (1 − R(P, hit limb type))`
   (M = 100; the effect is still the one selected by the unreduced strength,
   `afflictions.md` §3.4); a sum ≤ 0 (everything resisted) severs nothing.

Status effects deliver afflictions through the same `DamageLimb` path (one limb for
non-limb-specific afflictions, every valid limb otherwise; strength × dt unless
`disabledeltatime`; `setvalue` → no stacking; divide by limb count when asked) — the
status-effect spec owns the details (`status-effects.md` §7.1). Two facts health depends
on: the limb count divisor is computed once per target character (the number of its
non-removed, non-severed limbs allowed by the effect's limb filter), so a
**non-limb-specific** affliction with `dividebylimbcount` lands on one limb at 1/n of
its strength; and the template's own `multiplybymaxvitality` is applied again by limb
damage (step 3), independently of the status effect's flag of the same name.
Example (human, 15 limbs, target Character, `burn` 30 per second with
`dividebylimbcount="true"`, dt = 1/60, no armour): each limb receives 30/60/15 =
0.0333 burn per tick (f32 ≈ 0.033333), i.e. 2 HP/s per limb: head health 2/s, torso
(torso + waist) 4/s, each arm and leg health 6/s, 30 HP/s in all. Explosions divide by the
number of **affected** limbs instead (`attacks-and-explosions.md` §9.3). The
impulse-free burn from fire: §13.

### 5.5.1 Damage modifiers

**Data** (`<damagemodifier>`, case-insensitive attribute names; not saved):

| Attribute | Default | Meaning |
|---|---|---|
| `damagemultiplier` | 1 | factor on the matched affliction's strength |
| `probabilitymultiplier` | 1 | factor on the template's probability (editor range 0…1, not clamped on load) |
| `armorsector` | "0.0,360" | two angles in **degrees** (a, b), converted to radians |
| `deflectprojectiles` | false | penetration raises the multiplier toward 1 (step 3); projectiles may bounce (`projectiles.md` §8.4) |
| `afflictionidentifiers` | "" | comma list of affliction identifiers |
| `afflictiontypes` | "" | comma list of affliction types |
| `damagesound` | "" | **[client]** damage sound type replacing `LimbSlash`/`LimbBlunt` (`world-audio.md` §8.5) |
| `damageparticle` | "" | **[client]** particle replacing the damage emitter's particle |

Loading: a legacy `afflictionnames` attribute is a content error (reported; the modifier
still loads); a listed type that no affliction prefab has, an identifier that no prefab
has, and a modifier with neither list are content **warnings** (the modifier is kept).

**Matching**: both lists empty → matches every affliction; otherwise it matches when the
affliction's identifier is in the identifier list **or** its prefab type is in the type list
(an empty list matches nothing on its own).

**Where a limb's modifier list comes from**, in this order:
1. the limb's own `<damagemodifier>` children in the ragdoll file (document order);
2. for each entry of the limb's **worn sprites** list: the full modifier list of that entry's
   `Wearable` component (document order). A worn sprite is one `<sprite limb="…">` element
   of a `<Wearable>` that is equipped (all of its slot flags filled, `inventory.md` §6.9);
   it is attached to the **first** limb of its `limb` type (lowest id, severed limbs too;
   while that limb is severed the change waits and is applied when it is restored). So a
   wearable counts on exactly the limb types its sprites name, and a wearable with two
   sprites on the same limb type counts **twice** (none in vanilla). Sprites hidden by
   conditionals still count. Held items never count.
   Order of the worn sprites list: entries without the `OuterClothes` slot first, then
   outer clothes; inside each group by sprite depth, deeper first; equal keys keep equip
   order (the original sorts with an introspective sort that is an insertion sort below 17
   entries, i.e. stable for any realistic list). The order only decides which collected
   `damagesound`/`damageparticle` wins and the rounding of the product.

**Armour sector** (`SectorHit(sector, point)`), with (a, b) in radians and the **mirrored**
hit point Q of step 2:
1. (a, b) = (0, 0) → never hit; |b − a| ≥ 2π → always hit.
2. Limb direction D = the limb's `Dir` (−1 only for limbs that mirror and currently face
   left, `ragdoll.md` §4; limbs with `flip="false"` stay +1).
3. Body angle β = limb body angle − π when D < 0, else the body angle.
4. Mid angle μ = (a + b) / 2 (the original's mid-angle helper reduces to this for both
   orders); offset = (π/2 − μ) × D.
5. Axis = (cos(β + offset), sin(β + offset)); test vector w = limb position − Q, which
   equals (hit point − limb position)/100: it points from the limb **towards where the hit
   came from**. For explosions the hit point is 0.01 px from the limb towards the centre
   (`attacks-and-explosions.md` §9.3 step 4), so w points towards the explosion.
6. Hit iff the unsigned angle between axis and w (acos of the clamped dot product of the
   normalised vectors) < |a − b| / 2. w = 0 (hit exactly at the centre) gives NaN → not hit.

Examples: "0,360" → always. "−90,90" (μ 0): axis = body angle + 90° × D. "0,180" (μ 90°):
axis = β, i.e. the limb's body +x when facing right and −x when facing left: hits from the
side the limb faces are armoured.

**Sounds and particles** (**[client]**, when the caller asks for a sound and at least one
affliction was applied): `world-audio.md` §8.5 "Limb damage" — the first applied modifier
with a non-empty `damagesound` names the sound type. Damage particles: amount =
min(damage/5, 1) × D (0 when damage < 1), D = the product of the applied modifiers whose
**type list** is empty or contains `damage` (the identifier list is not looked at, so the
human limb modifiers count); the first applied modifier with a damage multiplier > 0 and a
`damageparticle` replaces the emitted particle. Blood particles: amount min(bleeding/5, 1)
× B, size clamp(bleeding/5, 0.1, 1), B = the product of the remaining applied modifiers
whose type list contains `bleeding`. Particles are skipped while the character is invisible.

**Vanilla data**: every human limb has two modifiers: × 0.5 for `gunshotwound`,
`lacerations`, `blunttrauma` and × 0.75 for `bleeding`, `bitewounds` (full sector, no
deflection, no sound). Diving suit (`divingsuit`, sprites on all 15 human limb types):
× 0.9 for `blunttrauma`, `gunshotwound`, `bitewounds`, `lacerations`, `bleeding`,
`explosiondamage` (sound `LimbArmor`, deflects); × 0.75 type `burn` (deflects); × 0.75
`radiationsickness` (sound `LimbArmor`); `huskinfection` probability × 0.5 (sound
`LimbArmor`); all "0,360". Sectored armour exists only on monster limbs (e.g. hammerhead
× 0.1 for types `damage`, `bleeding`, "0,180", deflects; bonethresher × 0.1 "−90,90").

### 5.6 Worked examples

**A — bite on a human arm.** Human (M = 100), attack with `bitewounds` 20 and `bleeding` 10
(probability 1), hits LeftForearm (health 2, `damage` ×0.5), no worn armour, multiplier 1.
The limb's own modifiers apply (§5.5.1 vanilla: × 0.75 for both).
- Limb damage: two unsynced draws (both pass probability 1), k = 0.75 → result afflictions
  15 and 7.5; result damage = 15 × 2/200 × 100 + lerp(0, 2, 7.5/20) = 15 + 0.75 = 15.75.
- Admission: m = 15 (new instance on health 2); bleeding m = 7.5.
- Vitality: bitewounds 0.15 × 100 × 0.5 = 7.5; bleeding 0.75 (no bleeding multiplier on
  arms) → vitality 100 − 8.25 = **91.75**.

**B — same bite on a Mudraptor (M = 150, no limb multipliers assumed).** bitewounds
m = 20 × 100/150 = 13.333 → decrease 13.333/200 × 2 × 150 = **20**; bleeding m = 6.667 →
decrease 0.667 (absolute) → vitality 150 − 20.667 = 129.33.

**C — resisted and reversed.** Human with `paralysisresistance` strength 400 (effect
0–800, resistance 1→3, factor 0.5 → r = 2) receives `paralysis` 10 while having paralysis
30: m = 10 × 1 × (1 − 2) = −10 → existing becomes 20.

**D — diving suit vs a crawler bite, front and back.** Human in a diving suit, bitten on
the torso by the crawler's water attack (`stun` 0.25 p 1, `bitewounds` 12 p 1, `bleeding` 12
p 0.5; penetration 0; multiplier 1). Torso modifier list (§5.5.1): own × 0.5 (gunshot,
lacerations, blunt), own × 0.75 (bleeding, bitewounds), suit × 0.9 (… bitewounds, bleeding …,
deflects), suit burn × 0.75, suit radiation × 0.75, suit husk probability × 0.5.
- `stun`: draw u₁; no modifier matches; u₁ ≤ 1 → kept, k = 1 → 0.25.
- `bitewounds`: draw u₂; matches own × 0.75 and suit × 0.9 (probability 1 × 1); both sectors
  "0,360" → collected; suit deflects but penetration 0 → 0.9; k = 0.675 → **8.1**.
- `bleeding`: draw u₃; matches the same two. u₃ ≤ 0.5 → collected, **8.1**; u₃ > 0.5 → not
  applied and nothing collected for it.
- Result damage: 8.1 + lerp(0, 2, 8.1/20) = 8.1 + 0.81 = **8.91** (or 8.1 without bleeding);
  sound type `LimbArmor` (first collected modifier with a sound: the suit's).
- **Front vs back**: every sector is "0,360", so a bite from behind gives exactly the same
  numbers. Without the suit: k = 0.75 → 9 and 9 → 9.9.

**E — sectored armour, front and back.** A monster limb with body angle 0 carrying
`armorsector="0,180"`, × 0.1 for types `damage`/`bleeding`, deflecting (hammerhead-style);
a round with `gunshotwound` 20 and penetration 0.25. μ = π/2, offset 0, half span π/2.
- Facing right (limb D = +1): axis = (1, 0). Shot hitting from the right (hit point
  0.5 m to the right): w points right, angle 0 < π/2 → armoured: k = lerp(0.1, 1, 0.25) =
  0.325 → 6.5. Shot from the left: angle π → not armoured → 20.
- Facing left (the limb mirrors, D = −1): β = −π, axis = (−1, 0): now hits from the
  **left** are armoured (6.5) and from the right are not (20).
- A hit exactly at the limb centre is never armoured (NaN angle).

**F — impact (fall) damage on a human.** The ragdoll (`ragdoll.md` §8.3) passes
`blunttrauma` of strength `min((impact − T) × 10, 0.1 × M)` (T = 7.5 for humans, halved
while stunned or ragdolled) through `Character.AddDamage` at the contact point: closest
limb (§5.5 step 1), stun 0, no attacker, penetration 0, damage multiplier 1. It is an
ordinary limb hit: the limb's own `blunttrauma` × 0.5 modifier and worn armour apply, the
affliction lands on that limb's health (limb-specific), and the health's `damage`
vitality multiplier applies.
- impact 10, not stunned, closest limb LeftFoot (health 4, legs ×0.5): strength
  min(25, 10) = 10 → k = 0.5 → 5 → result damage 5 → admitted 5 → vitality decrease
  5 × 0.5 = **2.5** → vitality 97.5. Closest limb the torso (health 1): 5 → vitality 95;
  the head: 5 × 2 = 10 → vitality 90.
- impact 8, not stunned, LeftFoot: 0.5 × 10 = 5 → 2.5 → decrease **1.25**.
- impact 10 while ragdolled (T = 3.75): min(62.5, 10) = 10, as above (capped).
- with a diving suit: k = 0.5 × 0.9 = 0.45 → strength 4.5 (f32 ≈ 4.5) → LeftFoot
  decrease 2.25.
- A Mudraptor (M = 150, no blunt modifiers assumed): cap 15; impact 10 → 15 → admitted
  15 × 100/150 = 10 → decrease 10/200 × 2 × 150 = 15 HP (before its limb multipliers).

**G — strength caps.** `gunshotwound` (max 200) written as 250 in an attack (template
strength clamped to 200, non-clamped 250). Human torso hit, own modifier × 0.5: k = 0.5 →
copy 125 → admitted 125 → decrease 125. Without any modifier (k = 1): the template is
reset to 250, the result copy keeps 250 (result damage evaluated at 200 → 200), the
admitted instance is min(200, 250) = **200**. Hitting a limb health that already holds
150: min(200, 150 + 125) = 200. A human (M = 100) receiving `stun` 40: m = 40 → stun
affliction min(30, 40) = **30** s.

## 6. Vitality

### 6.1 Calculation (`CalculateVitality`)

1. `vitality = M`; paralysed = false. Unkillable or god mode → stop.
2. For each affliction in map order: `d` = its vitality decrease (`afflictions.md` §3.4);
   if it sits on a limb health, × that limb health's multipliers (§6.2); `vitality −= d`;
   update its damage-per-second estimate (§6.3); if its strength ≥ max strength and its
   type is `paralysis` → paralysed.
3. **[client]** hint when unconscious.

`RecalculateVitality` = calculate, then **kill check**: vitality ≤ min vitality and the
character does not have the ability flag `CanNotDieToAfflictions` → kill (§11.1).
Recalculation happens after every admission (unless suppressed), after reductions and
removals (calculate only, no kill check), at the end of every health update (with kill
check, unless god mode), and after network reads (calculate only).

### 6.2 Limb vitality multipliers

There is **no per-limb hit-point pool**: a limb health is only a slot that groups
afflictions and scales their vitality decrease; all of them subtract from the one
character vitality.

`multiplier = (x for the prefab's identifier, if listed) × (x for the prefab's type, if
listed)` — both may apply. Only for afflictions on a limb health; whole-body afflictions
(including organ damage, oxygenlow, bloodloss) are never multiplied. The multiplier is
applied to the decrease, not to the strength (strength queries, §15, and the cause of
death, §11.1, see the raw values). Example: a limb health with `identifier="bleeding"
multiplier="3"` and `type="bleeding" multiplier="2"` and a `bleeding` of 30 there →
3 × 3 × 2 = 18 HP; vanilla human torso → 3 × 2 = 6, arm → 3. In the XML only one of
`identifier`/`identifiers` is read (`identifier` wins when both exist); the same for
`type`/`types`.

### 6.3 Damage per second (UI/AI estimate)

Per affliction, on every vitality calculation: `dps = max(dps, d − previous)`; when its
timer (advanced by dt in the update) reaches ≥ 1 s: `dps = d − previous`,
`previous = d`, timer = 0. Used for severity sorting (descending dps, then descending
strength / max strength, buffs excluded) and HUD.

### 6.4 States

| State | Condition |
|---|---|
| unconscious | dead, or vitality ≤ 0 and no ability flag `AlwaysStayConscious` |
| paralysed | §6.1 |
| incapacitated | unconscious or paralysed |
| critical | vitality < 0 (used by CPR skill gain and UI) |
| knocked down | stun timer > 1 s or incapacitated |
| dead | after kill (§11); vitality then reads as the raw min vitality |
| in full health | vitality ≥ M (checked at the start of the update) |

### 6.5 Worked example: human, three hits

Strengths below are the **admitted** ones (after limb damage modifiers and the 100/M
scaling; e.g. `blunttrauma` 15 is what an attack of 30 leaves after the human × 0.5
modifier). Hits on head (health 0): `blunttrauma` 15 → decrease 15 × 2 (head ×2) = 30. On torso
(health 1): `bleeding` 25 → lerp(2, 4, (25 − 20)/20) = 2.5, × 2 (torso bleeding ×2) = 5.
Whole body: `organdamage` 10 → 10. Vitality = 100 − 30 − 5 − 10 = **55**. A further
`gunshotwound` 30 on the head → −60 → vitality −5: **unconscious** (not dead: min −100).
Movement penalty (§15.1) of the torso health: (`damage` 0 + `bleeding` 25 + `burn` 0) =
min(25, 50)/50 = 0.5.

## 7. Per-tick update

### 7.1 Where health runs in the character update

Inside `TickSet::Characters` (characters in list order, `game-loop.md` §4.2,
`crates/abyssal-sim/src/sim/schedule.rs`). The health-relevant steps of one character's
update, in order:

1. Stop if the character is disabled. Below the level's max entity depth (world y
   < −1 000 000 of the character or of its submarine, level loaded) → disable, then
   **kill (cause Pressure)**, stop. The submarine's own depth kill later in the tick
   kills and disables characters that skipped this (`physics.md` §6.8.4).
2. Character **Always** status effects (also affliction Always effects, delta 1.0,
   `afflictions.md` §5.4). Current hull lookup.
3. … talents … **stop if dead**.
4. **Pressure** (§12).
5. Character **InWater** or **NotInWater** status effects (affliction ones too, delta 1.0),
   then character **OnActive** status effects (no affliction pass for OnActive).
6. Controlled-character work (input).
7. **Oxygen available** (§9.1), only if the character needs oxygen. This also resets
   pressure protection (§12.1).
8. Health multiplier from the stacked values (§4.1).
9. **Health update** (§7.2).
10. If incapacitated: `Stun = max(5, Stun)` (§10.2; not on multiplayer clients), release
    pull joints, deselect items, **stop** (no control this tick).
11. Ragdolling, control, AI (other specs).

Abyssal: a `characters_health` system (or a step inside the per-character update system)
must preserve this interleaving: health of character N runs after character N−1's whole
update and before character N's control; items, hulls and physics of the same tick come
later (`game-loop.md` §2). Oxygen consumed from a hull by character N is visible to
character N+1 in the same tick.

### 7.2 Health update (`CharacterHealth.Update`)

1. Max vitality (§4.1); "was in full health" = vitality ≥ M.
2. Oxygen amount (§9.2–§9.3).
3. Stun timer: `+dt` while stun > 0, else 0.
4. Unless god mode:
   1. Scan the map in order: strength ≤ 0 → achievement hook; queue for removal unless
      irremovable; skip. Else, if the prefab has a duration: duration −= dt; ≤ 0 → set
      strength 0 through the property (lets the affliction react, e.g. husk
      deactivation), queue for removal, skip. Else remember it for updating.
   2. For each remembered affliction (a snapshot: afflictions added during this loop are
      not updated until the next tick): target limb = for a limb health, the **last** limb
      (limb order) of that health that is neither severed nor hidden and is amputable;
      else the last such limb that can be severed alive; else the last such limb; else the
      main limb. Then: the affliction's update (`afflictions.md` §5.2, special classes §7);
      karma threshold (§7.4); damage-per-second timer += dt; **[client]** blood particles
      for bleeding (§8.3); push the affliction's speed multiplier to the character.
   3. Remove the queued afflictions; medical clinic hook if any.
5. Push speed multipliers `1 + MovementSpeed` stat, then `1 + SwimmingSpeed` (in water) or
   `1 + WalkingSpeed` (out of water).
6. Damage reductions (§7.3).
7. Unless god mode: **[client]** visual refresh every 0.5 s while visible (tints and limb
   overlays, `afflictions.md` §6); **recalculate vitality with kill check** (§6.1).

Order facts with observable effects:
- The irremovable afflictions are first in the map, so **bloodloss updates before any
  bleeding** in the same tick (§8.2).
- An affliction that reaches 0 during its update stays in the map until the next tick's
  scan (contributing 0).
- Kill can happen only at the end of the update (or at admissions/explicit kills), never
  in the middle of the affliction loop.

### 7.3 Damage reductions (regeneration)

Each tick, in this order, when the parameter is > 0:
1. `constanthealthregeneration × dt` reduced from afflictions **of id or type `damage`**,
2. `burnreduction × dt` from `burn`,
3. `bleedingreduction × dt` from `bleeding`,

each with "reduce on all limbs" (§7.5). Eating: `healthregenerationwheneating × dt` from
`damage` whenever OnEating status effects are applied.

### 7.4 Flat karma threshold

Per updated affliction whose prefab has a non-zero flat karma change: if strength ≤ 0 or
below the threshold → "reached" = false; else, the first time: reached = true and, if the
character is alive and the source is another, existing character, the karma change is
applied to the source as if it had attacked (a negative change acts as virtual damage for
AI reactions; server only for karma).

### 7.5 Reducing afflictions

`Reduce(amount, matching set)` — used by regeneration, treatments, status effects
(`<ReduceAffliction>`), space herpes:
- matching set: all afflictions; or those whose identifier **or** type equals the given
  id (on all limbs, or on one limb health); in map order;
- per affliction `r = amount / count`; if `r > 0` an attacker's talents may change `r`;
- walk the set **from the last to the first** (index i): if the strength < r → set it
  to 0, drop it from the set, and spread the surplus `r − strength` over the entries
  before it: `r += surplus / i`. When the consumed entry was the **first** (i = 0), the
  index restarts at the remaining count and the walk continues over entries already
  reduced in this call (quirk: more than `amount` can be removed, see §21 test 5; traced
  step by step against the reference source, both test 5 cases). If the restarted count is
  0 (the set is empty) nothing is added and the walk ends. An entry whose strength equals
  `r` exactly takes the subtract branch and ends at 0 (it still counts as a treated entry
  and is removed by the next health update).
  Otherwise subtract `r` and, for a treatment, record the success (OnUse/OnSuccess) or
  failure time stamp;
- recalculate vitality (no kill check).

Example: burns of 0.02, 0.5, 1.0 on three limb healths, reduction 0.075 (human, one tick
= 0.00125): r = 0.0004167 each; none smaller → each loses 0.0004167.

## 8. Bleeding and bloodloss

### 8.1 Rules

- Every bleeding instance (any limb) adds `strength × (1 − R_bloodloss(limb)) / 60 × dt`
  to the irremovable **bloodloss** (clamped 0..100 by the bloodloss setter), after its own
  decay (`afflictions.md` §7.1).
- Bloodloss itself (vanilla): decays 0.1/s whenever > 0; no effect below 5 (activation
  threshold); 5–45: 0→75 % of M; 45–100: 75→200 % of M.
- Bleeding decays 0.1/s (vanilla effect), plus the species' bleeding reduction. Both
  decays (bleeding and bloodloss, negative `strengthchange`) are divided by
  `1 + DebuffDurationMultiplier` (`afflictions.md` §5.2).
- Bleeding only exists when an attack or status effect applies it (templates such as
  `bleeding` in monster attacks and weapons); taking other damage never starts bleeding
  by itself. Treatments and the species' bleeding reduction remove it through §7.5.

### 8.2 Worked example

Human with one `bleeding` 30 on the torso, nothing else. Tick order: bloodloss update
(decay), then bleeding (decay 0.1/s, then +30/60 = 0.5/s to bloodloss).
- Net bloodloss rate ≈ 0.5 − 0.1 = 0.4/s, falling slowly as bleeding decays.
- First tick (dt = 1/60): bleeding 30 → 29.998333, bloodloss 0 → +29.998333/3600 =
  0.0083329 (bloodloss has no active effect at 0, so it does not decay on that tick).
- Bloodloss reaches 5 after ≈ 12.84 s (from 0: 0.4t − t²/1200 = 5,
  t = 240 − √51600). At t = 60 s: bleeding =
  24; bloodloss ≈ ∫(s(t)/60 − 0.1) = (30·60 − 0.05·60²)/60 − 6 = 27 − 6 = 21 → vitality
  decrease lerp(0, 0.75, 16/40) × 100 = 30; bleeding decrease lerp(2, 4, 4/20) = 2.4 × 2
  (torso) = 4.8 → vitality ≈ 65.

### 8.3 Client blood particles

Per bleeding affliction per tick (not while invisible): timer −= dt × strength / 10; at
≤ 0: on the target limb (or main limb) a blood particle (`bleedparticlewater` in water,
`bleedparticleair` otherwise), size lerp of the emitter's scale by
`severity = min(strength / max × bleed particle multiplier, 1)`, velocity
`Vector(strength × 0.1)` in water or limb velocity × 100 in air (size × 2); in air with
probability 0.05 the particle leaves a blood decal (`Range(1, 2)` scale) on collision;
timer = lerp(2, 0.5, severity). All draws unsynced. Visual only.

## 9. Oxygen and breathing

### 9.1 Needs oxygen; oxygen available

"Needs oxygen" = needs air, or (needs water and not in water). Characters that do not
need oxygen keep `oxygenlow` at 0 (§9.2) and are never given it (§5.2).

Each tick, only if the character needs oxygen (§7.1 step 7):
1. If needs air and pressure protection was last set more than 0.1 s ago → protection = 0.
2. If needs water: source = 100 if in water or outside any hull, else the hull's **water**
   percentage. Else: source = 0 when the head is under water or there is no hull;
   otherwise, if `oxygen available × 0.98 < hull oxygen %` and hull oxygen use is allowed,
   the hull loses `700 × dt` oxygen (`hull-water.md` §10), and source = hull oxygen %.
3. `oxygen available += clamp(source − oxygen available, −50 dt, +50 dt)`, clamped 0..100.
4. "Use hull oxygen" resets to true (an item, e.g. a diving suit tank, may switch it off
   for the next tick and raise oxygen available itself through status effects).

### 9.2 Oxygen amount ↔ oxygenlow

`oxygen amount = 100 − oxygenlow strength`, so 100 ↔ 0 and −100 ↔ 200. Setting it writes
`oxygenlow = clamp(100 − value, 0, 200)`. Reads as 100 and ignores writes when the
character does not need oxygen, is unkillable or in god mode. The `Oxygen` character
property clamps to −100..100 and ignores NaN.

### 9.3 Rates (health update step 2)

Not needing oxygen → `oxygenlow` = 0, done. Else `R` = resistance to `oxygenlow` (whole
body):
- **unconscious**: oxygen −= max(0.1, 1 − R) × dt (oxygen available does not matter);
- **conscious**: if the hold-breath stat ≤ −1 → oxygen = −100 immediately; else, if oxygen
  available < 30: oxygen −= 5 × (1 − R) / (1 + hold-breath stat) × dt; else oxygen +=
  10 × (1 + R) × dt. Clamped −100..100.
- Examples (per second): R = 0.5 → conscious loss 2.5, gain 15, unconscious loss 0.5;
  R = 1 → no conscious loss, gain 20, unconscious loss 0.1 (the floor); hold-breath stat
  1 and R = 0 → loss 2.5; R = 0 and stat 0: loss 5, gain 10, unconscious 1.
- **[client]** drowning sound when oxygen crosses from > 0 to ≤ 0 for the controlled
  character; heartbeat sounds below 50 while conscious (interval lerps 0.18–0.3 s /
  0.3–0.5 s by oxygen / 30).

### 9.4 Worked example: suffocation (human, M = 100, no resistance, no job modifier)

Oxygen available drops below 30 (in a hull with 0 % oxygen: 1.4 s after entering, from 100
at 50/s). From then (t = 0):
- oxygen 100 − 5t; `oxygenlow` = 5t. No vitality loss up to strength 50 (t = 10 s).
- vitality loss = (5t − 50)/150 × 2 × 100; vitality ≤ 0 when strength = 125 → **t = 25 s**
  (oxygen −25): unconscious; stun ≥ 5.
- unconscious: strength +1/s → 200 after 75 s more: decrease 200 → vitality −100 =
  min vitality → **killed at t = 100 s**, cause type **Affliction** with the `oxygenlow`
  affliction (its largest vitality decrease wins, §11.1; the Suffocation/Drowning types
  are never produced, §11.1).
- Exact f32 run including the easing (oxygen available 100 at tick 0, hull oxygen 0 %,
  dt = 1/60, health update after the oxygen-available step): first tick with oxygen
  available < 30 is tick 84 (29.999937; exact arithmetic would give 30.0 there); vitality ≤ 0 first at **tick 1583 (26.383 s)**; killed at
  **tick 6084 (101.400 s)** with oxygen −100.
- Drowning is the same timeline: with the head under water the source is 0 (§9.1 step 2)
  whatever the hull's oxygen, so oxygen available eases to 0 exactly as above; a diving
  suit keeps it up through its tank's status effects and switches hull use off.
- If oxygen available returns to ≥ 30 before t = 25 s, oxygen rises 10/s. After t = 25 s
  only CPR (§11.3) or removing other damage can help: an unconscious character keeps
  losing oxygen even in fresh air.

## 10. Stun

### 10.1 `Character.SetStun(new, allow decrease, as network message)`

1. Multiplayer client and not a network message → ignore. Not in the game screen →
   ignore.
2. `new <` one step and current stun ≤ 0 → ignore.
3. God mode → stun = 0, done.
4. `new > 0` and stun-immune → ignore unless EMP-vulnerable and EMP'd (§5.2 rule 5).
5. PvP mode on a server, human target: `new −= new × PvP stun resist` (≥ 0).
6. `new ≤ current` without "allow decrease", or `new` NaN/∞ → ignore.
7. Sign change between new and current → release pull joints.
8. Stun affliction strength = clamp(new, 0, 30) (ignored in god mode).
9. `new > 0`: deselect the selected item unless attached to a controller; deselect the
   secondary item and any selected character.
10. Request an immediate health network update.

"Current stun" (`Character.Stun`) reads **1.0** while the character is ragdolled (and not
hanging from a rope), otherwise the stun affliction's strength. The `Stun` property's
setter calls SetStun with "allow decrease" (ignored on clients).

### 10.2 Sources of stun

- **Stun-type afflictions** (attacks, status effects) via §5.3: scaled by 100/M and
  resistance, stacked on the irremovable stun (identifier `stun`), clamped to 30, then
  SetStun(new, allow decrease, as network message — so it also runs on clients). Being a
  template, it first passes limb damage (§5.5 step 3: attack damage multiplier, matching
  limb/armour modifiers). Other stun-type prefabs (`electricshock`,
  `incrementalstun`, …) are separate afflictions that apply `stun` through their effects.
- **Legacy attack `stun`** attribute: `SetStun(stun)` at the start of `DamageLimb`
  (raises only; not scaled by 100/M, no resistance, no limb modifiers; explosions pass
  their attack's `stun` × the limb's distance factor, `attacks-and-explosions.md` §9.3).
- **Impacts**: the strongest impact excess of a ragdoll step becomes a stun in the next
  controller update — humanoids `SetStun(min(0.5 × excess, 5))` (raises only), fish
  `Stun = clamp(0.5 × excess, current, 5)` (`ragdoll.md` §8.3 step 6, `animation.md`).
  Not scaled by 100/M. Example: human landing at impact 10 (excess 2.5) → stun 1.25 s;
  impact 20 → 5 s (capped). The impact's `blunttrauma` itself carries no stun.
- **Incapacitated**: `Stun = max(5, Stun)` every tick (§7.1 step 10).
- Husk (`afflictions.md` §7.2), space herpes (§7.4), scripts.
- Decay: the vanilla `stun` effect (0–100, −1/s) — stun strength is seconds left,
  shortened by the `DebuffDurationMultiplier` stat (`afflictions.md` §5.2).

### 10.3 Effects of stun

Stun > 0 blocks input (`AllowInput` false) and item interaction; the stun timer counts up;
after 1 s the character is "knocked down" (ragdoll/animation spec). Stun shows no icon
(vanilla show-icon threshold 1000).

### 10.4 Worked example

Human hit by `stun` 3: m = 3 → stun 3 s; knocked down from t = 1 s to t = 3 s. Watcher
(M = 500, stun immune): dropped. Mudraptor (M = 150): m = 2 → 2 s. Repeated hits stack up
to 30 s.

## 11. Death, CPR, revive

### 11.1 Kill and cause of death

Kill triggers: vitality ≤ min vitality at a recalculation with kill check (§6.1);
implosion (§12.3); below the level's max entity depth (§7.1); scripts, disconnect,
console. From health, the cause is computed from **merged** afflictions (same prefab on
several limb healths summed into one copy, in first-appearance order; copies draw
periodic timers, `afflictions.md` §11): the affliction with the largest vitality decrease
(the first one is taken unconditionally, later ones only if strictly larger). The merged
copy starts at the first instance's strength (unclamped) and adds the others through the
strength setter (so the sum is clamped to max strength); its decrease is evaluated with
the character's max vitality but **without** limb vitality multipliers (a `blunttrauma`
of 40 on the head, decrease 80 in §6.1, competes here as 40). Cause type: none →
Unknown; otherwise **Affliction** with that merged copy (its prefab and source).

The original also contains a rule "if the strongest one is the irremovable `oxygenlow`
instance → Drowning when the ragdoll is in water, else Suffocation", but it compares the
**merged copy** with the irremovable instance by reference, which can never be equal: in
1.15.40.0 a death from oxygen loss is recorded as **Affliction / `oxygenlow`** (death text
from the prefab's `causeofdeathdescription`, network status with the `oxygenlow` id).
Derived from the source (certain: affliction instances have no custom equality); Abyssal
reproduces it — no Suffocation/Drowning from health. Observation check (optional): let a
crew member suffocate in the original, then read the cause type in the server's status
message or the death log. Cause types: Unknown, Pressure, Suffocation, Drowning,
Affliction, Disconnected (+ newer values the character spec lists); Suffocation and
Drowning are never produced in 1.15.40.0.

Example: human dead with `oxygenlow` 200 (decrease 200) and `blunttrauma` 60 on the head
(§6.1 decrease 120; here 60) → cause Affliction/`oxygenlow`. Two `burn` instances of 120
and 100 on two limb healths → merged copy 200 (setter clamp: 120 + 100 → 200), decrease 200.

Health's kill: unkillable or god mode → nothing; else refresh tints/overlays, call
`Character.Kill(type, affliction)`, "was in full health" = false.

### 11.2 `Character.Kill(type, affliction, as network message)`

1. Already dead, unkillable, god mode or removed → nothing. Request an immediate health
   update.
2. Multiplayer client and not a network message → nothing (clients die only by message).
3. **[server]** status event with affliction data.
4. Unfreeze the ragdoll. Killer = the affliction's source; for a bot, a held item whose
   container blames the equipper overrides it (and the bot's AI is told it was attacked
   for M).
5. Cause of death = (type, affliction prefab, killer, last damage source). Skill-loss
   resistances stored in the character info.
6. **dead = true** (before effects, so OnDeath effects cannot kill again), then
   **OnDeath** status effects (character, limbs, afflictions; delta 1.0).
7. Analytics, OnDeath handlers (husk transformation subscribes here, `afflictions.md`
   §7.2), talents and kill records (not for Disconnected), achievements, client log.
8. Info: cause of death, missions since death = 0. Stop movement. Unless hands are locked
   or Disconnected: drop held items except active wearables. Deselect everything, release
   pull joints, disable joint motors. Game session notified.

### 11.3 CPR (hook; animation spec owns the pose)

Performed by a humanoid on an incapacitated target, per tick, `skill` = the performer's
medical skill, `boost` = the performer's `CPRBoost` stat, "oxygen ok" = target's oxygen
available ≥ 30:
- **[authority]** if oxygen ok: target oxygen += 0.5 × dt; if boost ≥ 1 → oxygen ≥ −10;
  if oxygen < −10: oxygen += clamp(skill × 0.02, 0.5, 2) × dt (vanilla settings,
  `afflictions.md` §9).
- Every pump (pump timer ≥ 1 s): if skill < 50: target torso takes
  `internaldamage` (50 − skill) × 0.05 through `DamageLimb` (no attacker). If oxygen ok,
  CPR lasted > 2 s and **[authority]**: `chance = clamp((skill × 0.007)², 0.05, 0.5) ×
  (1 + boost)`; one `Range(0, 1)` draw from the **server-and-client** stream
  (`game-loop.md` §8.2); success (draw ≤ chance) → oxygen = max(oxygen + 10, 10).

Example: skill 50, target unconscious from suffocation at oxygen −40: net oxygen change
0.5 + 1.0 − 1.0 = +0.5/s; chance (0.35)² = 0.1225 per pump. Success → oxygen 10 →
`oxygenlow` 90 → vitality loss 53.3 → vitality 46.7 > 0: conscious again (stun ≥ 5 left
from the incapacitated phase).

### 11.4 `Character.Revive(remove all injuries, create network event)`

Removed → error. New AI target. If removing injuries: remove all afflictions (non-
irremovable ones set to 0 then removed; irremovable set to 0; recalculate), set all damage
to 0, bloodloss 0, stun 0 (allow decrease). Oxygen = 100. dead = false. Info: cause of
death cleared (permadeath flag synced). Restore severed joints (keep amputations when not
removing injuries and the joint could stay severed on a living character), un-sever limbs
from the main limb outwards. Game session notified. **[server]** status event with
affliction and severing data.

### 11.5 Removal helpers

- remove all (above); remove negative: removes non-irremovable afflictions that are not
  buffs and not of type `geneticmaterialbuff`/`geneticmaterialdebuff`, zeroes the
  irremovable ones; remove by predicate: removes matches (irremovable ones too — the
  original allows it); all recalculate without kill check.

## 12. Pressure

### 12.1 Protection and immunity

- Pressure protection (metres): set by equipment status effects every tick; the setter
  keeps the **maximum** of the new value and the current one and stamps the time; it
  decays to 0 when not set for 0.1 s (§9.1 step 1 — only runs for characters that need
  oxygen).
- Immune: does not need air, or ability flag `ImmuneToPressure`, or god mode.
- Protected: immune, or protection ≥ the real-world depth at the character's Y (level
  depth helper; 1.0 m without a level).
- "In pressure" (status effect property): outside any hull or hull lethal pressure > 0.

### 12.2 Per tick (§7.1 step 4), characters that need air

If **not protected** and (no current hull or hull lethal pressure ≥ 80):
1. if pressure timer > 0.5: apply `organdamage` of strength `timer / 10 × dt` to the main
   limb via `ApplyAffliction` (whole-body prefab; scaled by 100/M and resistance);
2. timer += (100 if outside, else the hull's lethal pressure) / 5 × dt;
3. timer ≥ 100: **[client]** controlled character: camera zoom 5; **[authority]**
   implode (§12.3); stop the update if dead.

Otherwise timer = 0.

### 12.3 Implosion

Unkillable, god mode or dead → nothing. Multiplayer client without a network message →
nothing. Apply `pressure` at its max strength (1) whole body through `ApplyAffliction`
(§5.3: m = 100/M × (1 − R), stacked on the irremovable `pressure` instance, capped at 1;
vanilla effect: 10 × M vitality per strength point). That admission recalculates vitality
**with the kill check**, so whenever the new vitality is ≤ min vitality (and the character
lacks `CanNotDieToAfflictions`) the character dies **there**, with the cause of §11.1 —
in vanilla the merged `pressure` copy has by far the largest decrease, so the recorded
cause is **Affliction / `pressure`**. Only then comes the explicit **kill (cause
Pressure, no affliction)**, which does nothing for an already dead character; it decides
the cause only when the admission did not kill (e.g. `CanNotDieToAfflictions`, or a large
M with resistance: decrease = 10 × M × min(1, 100/M × (1 − R))). Example: human
(M = 100, R = 0) → m = 1 → decrease 1000 → vitality ≈ 75 − 1000 ≤ −100 → dead by
Affliction/`pressure`; the Pressure kill is a no-op. If dead: break joints — each non-severed limb gets a nominal 500
`internaldamage` limb hit that is **not** admitted to health (sounds/particles only),
an impulse of 50 × (centre of mass − limb position), implosion effects **[client]**, and
non-head revolute joint limits are disabled.

Clients implode only when the server's status says the cause is Pressure (or the
`pressure` affliction).

### 12.4 Crush depth (unreachable)

For characters that do **not** need air the original checks crush depth (real-world depth
> crush depth and protection below it, outside or lethal hull → implode). That branch is
guarded by "not protected", but a character that does not need air is always immune and
therefore protected, so **the branch never runs** in 1.15.40.0. This follows from the
definitions alone: immunity is "does not need air, or has the immune-to-pressure ability
flag, or god mode", and the "needs air" flag is read twice in the same tick with nothing
running in between, so a status effect that toggles it cannot open the branch either.
(Fish-type ragdolls also start with pressure protection `int.MaxValue`, which the 0.1 s
reset of §9.1 never clears for characters that do not need air — a second reason.) An
observation test is optional (a crawler outside below a level's crush depth survives).
Abyssal keeps the branch disabled the same way. The value is still read by monster AI
(avoid depths > 0.75 × crush depth).

### 12.5 Worked example

Human without suit in a hull with lethal pressure 100 (M = 100, R = 0, dt = 1/60).
Timer per tick +100/5/60 = 1/3. On tick n (1-based) the timer before the increment is
(n − 1)/3, so organ damage (`timer/10 × dt` = (n − 1)/1800, whole body, stacked) starts on
tick 3 (timer 2/3 > 0.5). The timer reaches 100 on tick 300 (5.0 s): total organ damage
Σ_{k=2}^{299} k/1800 = 44849/1800 = 24.916 (f32 run: **tick 300, 24.916113**) → vitality
75.08 just before implosion; then death (Affliction / `pressure`, §12.3). At lethal
pressure 80: timer +4/15 per tick, **tick 375 (6.25 s), organ damage 31.166264** (f32).
A hull below 80 (e.g. 79): no organ damage and the timer resets to 0 every tick.

## 13. Burns from fire (hook; `fire.md` owns the fire)

Each fire source, each tick, for every living character in a hull within its damage range
and reachable through sufficiently open gaps: `dmg = sqrt(min(500, fire width)) × dt / n`
with `n` = number of the character's limbs that are neither severed nor hidden; every
non-severed limb gets `burn` of strength `dmg` via `DamageLimb` (attacker = the fire's
source character, no impulse), then OnFire status effects. With the 100/M scaling and burn's
1 HP per point, a fire 200 px wide costs a human ≈ sqrt(200) = 14.1 HP/s (spread over its
limb healths), minus burn reduction. The burn passes limb damage (§5.5 step 3): human limbs
have no `burn` modifier (× 1), a diving suit × 0.75 (type `burn`, deflecting; fire
penetration 0); vanilla human limb healths have no `burn` vitality multiplier.
Example (human, 15 visible limbs, fire width 200, dt = 1/60): each limb gets
√200/60/15 = 0.0157135 burn per tick; per second the head health gains 0.943, torso
(torso + waist) 1.886, each arm and leg health 2.828 → 14.142 HP/s in all; the human's
burn reduction removes 0.075 burn per second **in total** (spread over the burn instances,
§7.5) → net ≈ 14.07 HP/s. In a diving suit: 10.607 HP/s before reduction. Fire width 600
(> 500): √500 = 22.36 HP/s.

## 14. Paralysis, poison, EMP, husk, machines (summary of special rules)

- Paralysis: a `paralysis`-type affliction at max strength → incapacitated (no
  unconsciousness required).
- Poison and paralysis types: blocked by poison immunity, multiplied by poison
  vulnerability in limb damage; vitality-loss requirement for AI treatment is off.
- EMP type: only for EMP-vulnerable characters, multiplied by the vulnerability; makes
  stun-immune characters stunnable while active.
- Husk: needs air can be switched off and back (`afflictions.md` §7.2).
- Machines: afflictions with `affectmachines=false` are blocked; machines never bleed.

## 15. Other readers

### 15.1 Limb damage for movement penalties

`limb damage(limb, type?)` = 1 for a severed limb; 0 when the character has only one limb
health; otherwise `min(S, M/2) / (M/2)` with S = Σ strengths (at or above activation) on
that limb's health of the given type, or of `damage` + `bleeding` + `burn` when no type is
given. (Animation spec applies it.)

### 15.2 Strength queries

By type and/or identifier, optionally whole body only: Σ strengths of matching afflictions
at or above their activation threshold. Per limb by type: same on one limb health. "Get
affliction": first match in map order.

### 15.3 Suitable treatments (AI and HUD)

For every affliction (optionally only those on the given limb's health and the given
limb, ignoring those hidden from the viewer, skipping those whose
`ignoretreatmentifafflictedby` matches any present affliction): `strength` (optionally the
predicted strength after `t` seconds of the running duration status effects on the
character, clamped), `total = strength + 0.3 × Σ strengths of the same prefab on other
limb healths` (limb-specific only); for each (item, suitability) of the prefab
(`afflictions.md` §8): `v = suitability × strength`; a positive `v` is skipped when
`total` is below the treatment threshold (or suggestion threshold, when checked); if
`suitability > strength`, `v /= clamp(suitability / strength, 1, 10)`; sum per item.

### 15.4 Skill gain from damage

When a player-team attacker hits an enemy (enemy AI or other team), per affliction (not
buffs, not blocked by machine/immunity): poison/paralysis types (unless poison-immune) →
medical gain from `strength / (M/100) / poison vulnerability ×
lerp(0.5, 2, InverseLerp(0, 1000, combat strength or M)) × medicalskillgain`; others →
`nominal vitality decrease × medicalskillgain`; weapons gain = `nominal decrease ×
weaponsskillgain`; both × the skill settings' hostile-damage factor. Healing allies:
`(health change + buff strength × medicalskillgain) × friendly-healed factor`. (Skill
spec.)

### 15.5 Healing cooldown (hook)

Clients may request healing (health interface) at most every 0.5 s; the server accepts one
request per client per 0.4 s. The cooldown starts when another character's window opens
(`character-hud.md` §7.1); network spec.

## 16. Network

### 16.1 When health is sent **[server]**

Each character has a health update timer and interval. Every server network update (period
= `1000 / TickRate` ms in **integer** milliseconds, clamped to 1..500 ms; default tick
rate 20 → 50 ms = 0.05 s, 30 → 33 ms; the tick rate setting itself is clamped to 1..60;
the server loop schedules the next update by wall clock, so the step used below is always
that integer period): if the timer ≤ 0, start a new interval (timer = interval) unless an
update is already pending, and mark pending; else timer −= update interval; the interval
grows by the update interval, clamped to 0..2 s (10 s while dead; the timer is clamped to
the interval). Setting the interval to 0 (new affliction, stun, kill, health changes)
makes the next update immediate; a periodic effect firing sets the **timer** to 0. A
character position update carries the health **status** when the timer ≤ 0 (plus enemy AI
state); status events (kill, revive, forced) carry it too.

### 16.2 Status block (fields; byte layout is the network spec's)

- dead flag. If dead: cause type (ranged int over the enum), the cause affliction's uint
  id when the type is Affliction, killer entity id (or null), "contains affliction data"
  flag, then the health block if set. If alive: the health block.
- severing flag; if set: "disable sever effects", severed joint indices, severed limb
  indices (bytes).

Health block (`ServerWrite`):
1. Whole-body afflictions with strength > 0 and ≥ activation threshold, map order: count
   (byte); each: uint id, strength as an 8-bit ranged float over 0..max strength (clamped),
   periodic effect count (byte), each periodic timer as an 8-bit ranged float over
   **0**..max interval.
2. Limb afflictions (same filter): count (byte); each: limb health index (ranged int
   0..count−1), uint id, strength (8-bit ranged), periodic count, each timer as an 8-bit
   ranged float over **min interval**..max interval.

### 16.3 Client read

- Unknown uint id → error; skip one byte of strength and the periodic bytes.
- Every local affliction not present in the message (same prefab and same limb health) is
  set to strength 0 (removed by the next update).
- Each received affliction: find the local instance (prefab + limb health) or create and
  insert one; `SetStrength` (unclamped, no duration reset); if it is the stun instance →
  SetStun as network message; for each received periodic timer of this prefab: skip if the
  strength is outside the periodic effect's range; if `received − local > min interval / 2`
  (the server's timer wrapped) → apply the periodic effect's status effects locally
  (OnActive, delta 1.0, target limb = first limb of that health); store the received timer.
  (The timer list is matched by prefab, so all instances of a prefab share the received
  timers.)
- Calculate vitality (no kill), displayed vitality = vitality, clinic hook if new.
- Dead in the message and alive locally → implode (Pressure cause or `pressure`
  affliction) or kill with the cause affliction instantiated at strength 1 and the killer
  as source. Alive in the message and dead locally → revive.

Clients run the full health update locally between messages (strengths drift, periodic
effects wait for the server, space herpes and husk death are server-only, kill and
implosion only by message).

## 17. Save format (campaign)

Element `<health>` inside the character info:
- whole-body afflictions with strength > 0 and **not** `resetbetweenrounds`:
  `<Affliction identifier="…" strength="…"/>` (strength in invariant "G" format);
- for **every** limb health index i (also empty ones): `<LimbHealth i="i">` containing its
  afflictions with strength > 0 (**`resetbetweenrounds` is not checked here**);
- attribute `severedjoints` = comma-separated joint indices that are severed or whose limb
  is replaced by a prosthesis.

Load: `<Affliction>` → whole body, `<LimbHealth i>` children → that limb health (index
out of range → error, skipped). Unknown identifier → error, skipped. An optional
predicate filters prefabs. Irremovable prefabs set the existing instance's strength
(through the setter, clamped); others are inserted directly with the stored strength
(unclamped, no admission rules, periodic timers drawn). Then joints are severed without
effects and severed limbs skip their fade-out. Unknown elements are ignored (Abyssal must
keep them for round trips, AGENTS.md §5.1).

## 18. Randomness

| Draw | Stream |
|---|---|
| limb damage probability (one per template per hit) | unsynced |
| periodic timers at every instance creation (admission, attack results, merged views, load, network) | unsynced |
| convulsions, husk, space herpes, psychosis | unsynced (`afflictions.md` §11) |
| impulse direction `Vector(1)` when an attack with impulse hits exactly at the limb's position | unsynced |
| client visual refresh phase, blood particles | unsynced |
| CPR revive chance | **server-and-client** (authority only; shifts that stream, `game-loop.md` §8.2) |
| health element choice | the character's construction MT, after the inventory pick (§2.1) |

Nothing in the health formulas needs cross-machine bit-exactness; the server's status
messages are authoritative.

## 19. What Abyssal must reproduce exactly vs. may change

Exactly: all formulas and constants above; the affliction map order (insertion with
freed-slot reuse) because "first match", cause of death ties, reduction spreading and
the order of effects depend on it; the irremovable four first; update order (§7.1–§7.2);
admission filter order; the 8-bit ranged encoding and field order of §16; save layout of
§17; unreachable crush-depth branch (§12.4).

May change: storage (e.g. an ECS component holding a small vector of
`(prefab, limb health, instance)` with a free-list that mimics slot reuse), caching of the
active effect, how client visuals are scheduled, analytics/achievements (not ported).

## 20. Edge cases

- Max vitality 0 or negative (stat or campaign multipliers) → division in §5.3 gives
  ±∞/NaN strengths; NaN is ignored by the setter, +∞ is clamped to max strength. Abyssal
  reproduces the clamp; vanilla content cannot reach M ≤ 0 (campaign minimum 0.5).
- A limb with a health index outside the limb healths → error and no damage (§5.1).
- `SetAllDamage` adds instances directly, so its strengths are not scaled by 100/M.
- Removing by predicate does not protect the irremovable afflictions. The only caller in
  1.15.40.0 is talent reset (respec), which removes every instance whose prefab type is
  `talentbuff`; the four irremovable prefabs have types bloodloss, stun, pressure and
  oxygenlow, so vanilla never hits this. A mod that overrides one of them with type
  `talentbuff` would drop it from the map while the character keeps using the instance
  (oxygen, stun, pressure keep working, but the instance is no longer updated, saved or
  sent). Abyssal reproduces the removal; it keeps the four instances owned by the health
  component (not only by the map), so the same thing happens without dangling state.
  Debug commands and campaign healing use the remove-all / remove-negative paths, which
  reset the irremovable instances to 0 instead of removing them.
- Bloodloss and oxygenlow are whole-body; their vitality is never limb-multiplied.
- God mode: no afflictions, no damage, vitality = max, no stun, no pressure.
- Characters that are dead skip the rest of the update after talents (§7.1 step 3): dead
  characters' afflictions do not change (except by messages and status effects).

## 21. Test plan

Unit tests (hand-written character and affliction fixtures modelled on §2.3/§2.4 values):
1. Max vitality: 100 base, job +10, human prefab ×1.1, campaign crew ×0.5, stat +0.2,
   stacked health multipliers {1.5, 0.8} → (110 × 1.1 × 0.5 × 1.2) × (1.5 − 0.2) = 94.38.
2. Admission scaling and stacking: examples A and B (§5.6); stacking off (`setvalue`)
   replaces; resistance C reverses; `targets` and `immunities` filters; stun below one
   step dropped only when not stunned.
3. Vitality: example §6.5 (55, then −5 unconscious, not dead); paralysis at max strength.
4. Tick order: bloodloss updates before bleeding (§8.2 numbers after 60 s within 0.1);
   an affliction reaching 0 is removed on the next tick; added-during-update afflictions
   are not updated in the same tick.
5. Reduction spreading (§7.5): afflictions 0.1, 1, 1 (map order) reduced by 1.5 → r = 0.5.
   Walk from the last: 1 → 0.5; 1 → 0.5; 0.1 < 0.5 → set 0, surplus 0.4; it was the first
   entry, so the index restarts at the remaining count (2) and r = 0.5 + 0.4/2 = 0.7; the
   walk continues over the **already visited** entries: 0.5 < 0.7 → 0, surplus 0.2,
   r = 0.9; 0.5 < 0.9 → 0. Result **0, 0, 0** (2.1 removed for an amount of 1.5 — the
   original over-reduces when the first entry is consumed). Second case: 1, 0.1, 1 by 1.5
   → last 1 → 0.5; 0.1 → 0, surplus 0.4 spread over the one unvisited entry (r = 0.9);
   first 1 → 0.1. Result 0.1, 0, 0.5.
6. Oxygen: §9.4 timeline (from a step to < 30: unconscious at 25 s ± 1 tick, dead at
   100 s ± 1 tick; with the easing from 100: ticks 1583 and 6084), cause **Affliction /
   `oxygenlow`** in air and in water (never Suffocation/Drowning, §11.1); §9.3 rate
   examples.
7. Pressure: §12.5 (implode on tick 300 ± 1, organ damage 24.9 ± 0.1; lethal 80: tick
   375, 31.17), recorded cause Affliction / `pressure` (§12.3); protected
   character (protection ≥ depth) never accumulates; protection lapses 0.1 s after the
   last set.
8. Stun: §10.4; stun-immune dropped; EMP exception; incapacitated → stun ≥ 5; §5.6 G
   (stun 40 → 30); impact stun min(0.5 × excess, 5) (§10.2).
8a. Limb damage path: §5.6 F (impact on foot/torso/head, with and without suit), G
   (caps), the `dividebylimbcount` example of §5.5, attacks without a target limb ignore
   penetration (a deflecting × 0.1 modifier stays 0.1 at penetration 0.25), the closest
   limb search includes severed limbs, severing skipped when the resisted damage is 0;
   §13 fire numbers; §11.1 merged cause-of-death examples.
9. Kill/revive: kill check uses min vitality (−M with job); OnDeath runs once; revive
   restores oxygen 100 and clears afflictions.
10. Network: encode/decode a health block with 2 whole-body and 3 limb afflictions;
    unknown id skipping; periodic wrap triggers the effect.
11. Save: round trip of `<health>` including empty `<LimbHealth>` elements,
    `resetbetweenrounds` asymmetry, unknown attributes preserved.
11a. Damage modifiers (§5.5.1), fixture modifiers and a fixture wearable with two
    sprites (torso, right arm): matching (ids or types, empty lists = all); examples A, D
    (with fixed unsynced draws u ≤ 0.5 and u > 0.5), E (both facings, both sides, centre
    hit); probability multiplier 0 → never applied; a wearable sprite on a severed limb
    counts only after the limb is restored; two sprites of one wearable on the same limb
    type apply its modifiers twice; collected modifiers kept for a skipped affliction;
    first `damagesound` wins; the mirrored hit point (step 2) for the sector and impulse.

Parity (install / original needed, `#[ignore]`):
12. Load human and five monsters, compare §2.3.
13. Probe in the original (debug console `damage`/`suffocate`-style commands or a test
    plugin): log vitality, oxygen and timers per tick for §9.4, §12.5, §8.2 and compare.
14. Save files from the original with injured crew: load, save, diff (AGENTS.md §5.1).
15. Armour sector orientation in the original: shoot a hammerhead's armoured head from
    in front and from behind while it faces each way; compare the damage numbers with §5.6 E
    (confirms the mirrored-hit-point reading of §5.5 step 2).

## Open questions / UNVERIFIED

None open. Everything above was derived from the reference source and the install's
data; §21 tests 12–15 confirm it against the shipped build (the §7.5 over-reduction,
the §12.4 dead crush-depth branch and the §11.1 oxygen cause of death recorded as
Affliction / `oxygenlow` are the results most worth observing).


## Ledger notes (to apply)

Ledger `ledger/characters.toml`, status `studying`, `source = "reference"`:

- `S/Characters/Health/CharacterHealth.cs` — "Limb healths, affliction map and order,
  admission/scaling/stacking, resistance, reductions, update, oxygen, vitality, max/min
  vitality, cause of death, treatments, network write, save/load. (spec:
  docs/specs/character-health.md §2–§9, §11, §15–§17)"
- `C/Characters/Health/CharacterHealth.cs` — "Network read, blood particles, oxygen sounds,
  tints and overlays; health window UI not covered. (spec: docs/specs/character-health.md
  §8.3, §9.3, §16.3; docs/specs/afflictions.md §6)"
- `S/Characters/Health/DamageModifier.cs` — "Attributes and defaults, load warnings,
  matching by id/type, probability and damage multipliers, armour sector, deflection.
  (spec: docs/specs/character-health.md §5.5, §5.5.1)"
- `C/Characters/Health/DamageModifier.cs` — "Damage sound and particle overrides. (spec:
  docs/specs/character-health.md §5.5.1)"
- `S/Items/Components/Wearable.cs` — append: "Worn sprites per limb (first limb of the type,
  severed-limb queue, sort order) as the source of worn damage modifiers. (spec:
  docs/specs/character-health.md §5.5.1)"
- `C/Characters/Limb.cs` — append: "Limb damage sounds and damage/blood particle amounts
  with applied modifiers. (spec: docs/specs/character-health.md §5.5.1)"
- `V/Characters/Health/HealingCooldownServer.cs`,
  `C/Characters/Health/HealingCooldownClient.cs` — "Healing request cooldown 0.4 s / 0.5 s
  (hook). (spec: docs/specs/character-health.md §15.5)"
- `S/Characters/Character.cs` — append: "Health parts: pressure timer and implosion, oxygen
  available, stun, damage entry points, kill, revive, health multiplier. (spec:
  docs/specs/character-health.md §5.5, §7.1, §9.1, §10–§12)"
- `S/Characters/Attack.cs` — "Attack result and affliction templates as received by health.
  (spec: docs/specs/character-health.md §5.5; docs/specs/afflictions.md §10)"
- `S/Characters/Limb.cs` — "Limb damage: probability draw, damage modifier list and
  collection, multipliers, armour sector formula (limb Dir, transformed rotation, mid
  angle). (spec: docs/specs/character-health.md §5.5, §5.5.1)"
- `S/Characters/Character.cs` — append: "DamageLimb passes the hit point mirrored through
  the limb centre (sector test and impulse point). (spec: docs/specs/character-health.md
  §5.5 step 2)"
- `S/Characters/CauseOfDeath.cs` — "Cause types. (spec: docs/specs/character-health.md
  §11.1)"
- `S/Characters/Animation/HumanoidAnimController.cs` — append: "CPR oxygen, damage and
  revive chance. (spec: docs/specs/character-health.md §11.3)"

## Implementation status (Abyssal)

2026-12-21: with a level loaded, §12.1 protection compares with the real-world depth at the
character's world y (collider, else first limb; `level-generation.md` §25), also for the AI's
pressure check and the camera's pressure effect; below the level's maximum entity depth
(world y < −1 000 000) the character is killed with cause Pressure (§7.1 step 1; Abyssal
does not disable it — must, and the sub's kill loop of `physics.md` §6.8.4 is missing, §6.8.9
item 8).

Implemented from this spec only (no reference source read):

- `crates/abyssal-content/src/characters/health.rs`: `<Health>` parameters (§2.1,
  legacy negative crush depth converted), limb healths and vitality multipliers
  (§2.2, duplicate ids/types reported), the choice among several elements with the
  construction MT (§2.1; spawn passes an empty seed until characters have seeds),
  variant fallback to the ancestor's limb healths, the default container (§2.4).
  Errors are spawn-time (`CharacterPrefabs::deferred_errors`).
- `crates/abyssal-sim/src/sim/characters/health/container.rs`: the container (§3:
  slot map with most-recently-freed reuse, the four irremovable afflictions first),
  max/min vitality (§4), admission filters, scaling, stacking and resistance (§5.2–
  §5.4), `DamageLimb` limb damage with the unsynced probability draw, multipliers and
  attack result copies (§5.5), vitality, kill check and states (§6), reductions with
  the over-reduction quirk (§7.5), stun setter (§10.1), cause of death from merged
  afflictions and kill (§11.1–§11.2), revive and removal helpers (§11.4–§11.5),
  strength queries and limb damage (§15.1–§15.2).
- `tick.rs`: the health update in the §7.2 order, regeneration (§7.3), karma
  threshold flag (§7.4), bleeding/bloodloss (§8), oxygen available and amount (§9),
  pressure, protection lapse and implosion (§12; crush depth disabled per §12.4),
  husk/space herpes/buff duration (`afflictions.md` §7).
- `health/mod.rs`: wiring. Containers live in the `Healths` resource (by game id)
  and are created at spawn when `CharacterPrefabs::afflictions` has the irremovable
  four. In `TickSet::Characters` the character update calls a health hook at
  `ragdoll.md` §13 steps 14–17 (pressure, oxygen available with hull oxygen use
  visible to the next character, stacked health multiplier, health update); the
  body's `Character` mirrors stun, incapacitated and max vitality; a kill runs the
  ragdoll's death. Impact damage events become `blunttrauma` hits at the closest
  limb after the ragdoll pass (`TickSet::Animation`); fire damage areas burn
  characters in `TickSet::Structures` (box, `fire.md` §9.4 path distance with doors
  ≥ 0.1 / gaps ≥ 0.75 open, burn split over visible limbs). APIs:
  `Simulation::{apply_affliction, damage_character, reduce_affliction,
  set_character_oxygen, set_pressure_protection, revive_character,
  character_health(_mut), take_health_events}`. `CharacterSnapshot::health`
  carries vitality, max vitality, oxygen, oxygen available, alive, unconscious and
  the afflictions (identifier, strength, limb health).

Damage modifiers (2026-12-20, `damage_limb_hit` in `container.rs`,
`crates/abyssal-content/src/damage_modifier.rs`, `sim/characters/armour.rs`): §5.5 step 3 in
full (one unsynced draw per template, matching, probability multipliers that block, armour
sectors with the hit point, penetration on deflecting modifiers, collected modifiers in the
result), §5.5.1 data and the limb list (own modifiers, then worn sprites' wearables: non-outer
clothes first, deeper sprites first, equip order; rebuilt every tick in `TickSet::Level` into
`Character::armour`), penetration 0 and every limb for hits without a target limb, the last
damage (§5.5 step 6: result, time, attacker, source item; impacts clear the source), the
damage after resistances for severing (`damage_after_resistances`). Fire burns, impact and
crew damage go through the same modifiers (fall damage on a human foot: blunt trauma × 0.5).
Tests: §5.6 A (15.75, vitality 91.75), D (k 0.675 → 8.1, 8.91, `LimbArmor` first), E (sectors
both facings), F (impact 5 → −2.5; suit 4.5), penetration examples of
`attacks-and-explosions.md` §5.2 (4.44, 3.2906253, 12, 8.125, 3.6 without a target limb),
probability 0 immunity, last damage; fixture `tests/weapons.rs` (worn vest halves gunshot
wounds, own + worn lists); install `real_subs.rs::vanilla_human_limbs_have_their_damage_modifiers`.

Hooks / not yet: status effects (OnDamaged, OnDeath, OnFire, eating regeneration),
talents, friendly fire, attacker skill gain (§15.4), client damage particles and blood
decals from the collected modifiers (§5.5.1 "Sounds and particles"; the sound type is in the
result), CPR (§11.3), suitable treatments for AI/HUD (§15.3), network (§16), saves
(§17), client visuals (blood particles, oxygen sounds, tints), the level's max
entity depth and real-world depth (no level: depth 1.0 m), joint-limit release on
implosion.

Assumptions:

- §9.1 step 2: with a hull and the head out of water the source is the hull's
  oxygen % whether or not the hull is used this tick (read after the use).
- The speed multiplier the container exposes combines the pushed values like
  `animation.md` §4.2 step 4 (greatest ≥ 1 minus (1 − least ≤ 1)).
- Impact damage: `blunttrauma` (afflictions.md §2.6), no stun, through
  `DamageLimb` at the limb closest to the contact point.
- Implosion: the `pressure` admission recalculates with the kill check, so the
  recorded cause is the `pressure` affliction (§16.3 accepts both).

Tests: `health/tests.rs` (§21 tests 1–9 parts: max vitality 94.38, examples A/B/C,
filters, stun §10.4, §6.5, test 5 both cases, slot reuse, §8.2 after 60 s, durations,
§9.4 suffocation and drowning timelines, oxygen easing and hull use, §12.5 implosion
at tick 300 ± 1 with organ damage 24.9, protection, job min vitality and revive).
Install: `cargo test --release -p abyssal-sim --test real_subs humans_suffocate --
--ignored` (Humpback: 700 oxygen/s used, fire burn ≈ √w per second, no oxygen →
unconscious 26.38 s and dead 101.40 s by suffocation, flooded → drowning).

## Damage formula audit

Audit of every damage formula in the specs against the reference (commit 0ff1b79,
game 1.15.40.0) and the install data, done 2026-12-20. Verdicts: **confirmed** (the
spec matched), **corrected** (the spec was wrong and is fixed in place), **added** (a
missing rule or worked example). Examples are f32 where it matters, in the original's
order of operations; each one is meant to become a unit-test assertion. Abbreviations:
ch = this file, aff = `afflictions.md`, rd = `ragdoll.md`, ph = `physics.md`,
ae = `attacks-and-explosions.md`, pr = `projectiles.md`, hw = `handheld-weapons.md`,
fi = `fire.md`, re = `repair.md`, wd = `wall-damage.md`, rt = `repair-tool.md`,
do = `doors.md`. Vanilla human: T 7.5 m/s, max vitality 100, 15 limbs, every limb
`blunttrauma`/`gunshotwound`/`lacerations` × 0.5 and `bleeding`/`bitewounds` × 0.75,
health-limb `damage` vitality multipliers head 2, torso 1, arms and legs 0.5.

### Falls and collisions

| Formula | Section | Verdict | Worked example |
|---|---|---|---|
| Impact trigger (begin-touch only, collider velocity at the collide phase, sub-relative) | rd §8.1–8.2 | corrected | A collider resting on a floor produces one handler call, never one per step |
| Impact damage `min((impact − T) × 10, 0.1 × M)`, impact = v · (−n), strictly > T | rd §8.3 | confirmed | v (0, −8.0), n (0, 1) → 8.0 → 5.0; v (0, −8.2) → 6.999998; v (0, −7.5) → nothing |
| Impact affliction, limb and modifiers | rd §8.3, ch §5.1, §5.6 F | corrected (was "an impact-damage affliction") | `blunttrauma` on the nearest limb (all limbs, severed included); 5.0 → × 0.5 = 2.5 on a foot → leg × 0.5 → vitality −1.25; impact 10 → 10 → 5 → −2.5 (torso −5, head −10) |
| Tolerance halving | rd §8.3 | confirmed | Stun > 0 or ragdolled (stun reads 1.0): T 3.75; impact 5.0 → min(12.5, 10) = 10 |
| Impact lockout | rd §8.3 step 1 | confirmed | 0.25 s after an impact or teleport, 0.15 s after a CPR pump; two impacts 0.2 s apart → one damage |
| Impact stun | rd §8.3 step 6 | confirmed | excess 0.5 → 0.25 s; 4.5 → 2.25 s; 12 → 5 s (cap) |
| Normal sign | rd §8.4 | settled from the source (was UNVERIFIED) | Reversed polygon–polygon pair: v (0, −12), n (0, −1) → −12 → nothing |
| Fall height (conscious human) | rd §8.3 E | added | Levitation catches the collider while √(2 × 9.82 × (H − 0.1)) ≤ 7.5: H = 1 m → 4.20 m/s, 2 m → 6.11, a 2.56 m deck → ≈ 7.03 → no contact, 0 damage; H ≳ 2.96 m → ≈ 10 → 5 |
| Sub `ApplyImpact` on the crew | ph §6.7.7 | confirmed + clarified | impact 8.0 → impulse 4.0, damage 5.0 → 2.5, stun 0.8 s; impact 20 → impulse 5, damage 10 → 5, stun 1.0 s; impact 4.9 → knockback only; T never halved; no 0.25 s timer |
| Pinned-limb damage | ph §6.7.6 step 5 | confirmed + clarified | 40 000 kg sub, 70 kg ragdoll, c 2 → 1 142.9 → × 0.5 = 571.4 → capped at 200 |

### Character health

| Formula | Section | Verdict | Worked example |
|---|---|---|---|
| Hit limb and penetration without a target limb | ch §5.1, §5.5 step 1 | corrected | Without a target limb, penetration is 0, so a deflecting × 0.1 modifier stays × 0.1 |
| Limb damage: probability, modifiers, armour sector, multiplier | ch §5.5 step 3, §5.5.1 | confirmed | Crawler bite on a suited torso: k = 0.75 × 0.9 = 0.675 → `bitewounds` 12 → 8.1 |
| Attack-result damage | ch §5.5 step 4 | corrected | `bitewounds` 15 + `bleeding` 7.5 → 15.75 |
| Strength caps and non-clamped template | ch §5.6 G | added | `gunshotwound` 250, k 1 → 200; k 0.5 → 125 |
| Admission scaling `s × 100/M × (1 − R)` | ch §5.3–5.4 | confirmed | M 150: `bitewounds` 20 → 13.333 → 20 HP; R 2: 30 − 10 = 20 |
| `dividebylimbcount`, `multiplybymaxvitality` | ch §5.5, aff §5.1 | added / corrected | Burn 30/s divided over 15 limbs: 0.0333 per limb per tick → 30 HP/s in total |
| Severing gate | ch §5.5 step 6 | corrected | Result damage > 0 but everything resisted → no severing |
| Max and min vitality | ch §4.1–4.2 | confirmed + example | (100 + 10) × 1.1 × 0.5 × 1.2 × 1.3 = 94.38; dies at ≤ −94.38 |
| Vitality multipliers | ch §6.1–6.5 | confirmed + example | Head blunt 15 → 30; torso bleeding 25 → 5; vitality −5 → unconscious, not dead |
| Per-affliction vitality decrease | aff §3.2–3.4 | confirmed + examples | `oxygenlow` 125 → M; `bloodloss` 21 → 0.3 M; `bleeding` 7.5 → 0.75 |
| Strength decay | aff §5.2 | confirmed | `bleeding` 20 → 19.9 after 1 s |
| Bleeding → bloodloss | aff §7.1, ch §8.1–8.2 | confirmed + corrected | 30 → 29.998333 after tick 1, `bloodloss` +0.0083329; reaches 5 at 12.84 s (was 12.9) |
| Infection side effects of bleeding and burns | aff §2.4 | corrected | `bleeding` 20–40, 40–60, 60–100 → infection 5 every 5 s at p 0.025 / 0.05 / 0.08 |
| Regeneration and reduction spreading | ch §7.3, §7.5 | confirmed | Burns 0.02 / 0.5 / 1.0 with reduction 0.075 → 0.0004167 each per tick |
| Oxygen rates | ch §9.3 | confirmed | R 0.5: loss 2.5/s, gain 15/s, unconscious 0.5/s |
| Suffocation and drowning timeline | ch §9.4 | corrected (cause) | Hull at 0 % oxygen: unconscious at tick 1583 (26.383 s), dead at tick 6084 (101.400 s) |
| Cause of death | ch §11.1 | corrected | `oxygenlow` 200 vs head blunt 60 → Affliction/`oxygenlow` (never Suffocation or Drowning in 1.15.40.0) |
| Pressure organ damage | ch §12.2, §12.5 | corrected (off by one tick) | Lethal 100: tick 300, organ damage 24.916113, vitality 75.08 |
| Implosion | ch §12.3 | corrected | Pressure strength 1 → 1000 HP → killed during admission, cause Affliction/`pressure` |
| Crush depth for creatures that don't need air | ch §12.4 | confirmed | unreachable |
| Fire burns on characters | ch §13, fi §9.1 | corrected (fire.md used 16 limbs) | w 100: 0.011111111 per limb per tick; w 200: 0.0157135 → 14.142 HP/s; w 600 → 0.024845202 |
| Stun | ch §10.1–10.4 | confirmed | Stun 3 → 3 s (2 s for a Mudraptor) |
| Limb movement damage, damage overlay | ch §15.1, aff §6.3 | confirmed | Torso bleeding 25 → 0.5; head blunt 20 → overlay 0.1 |
| Husk final damage | aff §7.2 | corrected | Lands every 8th tick (f32 cooldown), not every 0.1 s; ≈ 7.5 HP/s |

### Attacks, explosions, projectiles, melee

| Formula | Section | Verdict | Worked example |
|---|---|---|---|
| Damage multiplier (structure, item, level-wall damage; afflictions) | ae §3.1 | confirmed + added | Quality-2 crowbar: m 1.2 → structure 9.6, item 9.6 |
| Per-dt rule | ae §3.3 | confirmed + exceptions added | 30 and 12 at dt 1/60, duration 0.25 → 0.5 and 0.20000002 |
| Attack result, OnSuccess/OnFailure | ae §3.4, §4 | confirmed | Crowbar on a human arm → `blunttrauma` 5, damage 5 |
| Penetration | ae §2, §5.2 | corrected | Only lifts deflecting modifiers < 1 toward 1, unclamped; explosions ignore it. Revolver round vs armoured torso → 4.44 |
| Target impulse | ae §6.1 | added | Revolver 10 N·s; spear 20 N·s |
| Item damage on a hit | ae §6.2 | confirmed | Coilgun bolt → condition −10; `itemdamagemultiplier` 0.5 → −5 |
| Structure hit result | ae §6.3, pr §8.5 | corrected (was "the last section's damage") | Coilgun bolt: 42.57 px circle, 20 per section |
| Destructible level wall hit | ae §6.4 | corrected (no per-dt rule) | Flak bolt → wall +100 |
| Explosion range and multiplier | ae §9.2 | confirmed + added | Quality-1 frag grenade: range 825, m 1.1 |
| Explosion limb falloff, cover, limb division | ae §9.3, §11.2 | confirmed + f32 order | Frag grenade: 9.0 / 4.5 / 22.500002 / 0.42000002; behind a wall 0.09 |
| Explosion item damage | ae §9.4, §11.3, re §5.4 | corrected | Direct condition write, no `itemdamagemultiplier`, no OnDamaged; coilgun loader 60.000004; UEX at 100 px on a junction box → 20.0 left |
| Ranged structure damage `d × (1 − dist/range)` | ae §9.5, wd §4.4 | corrected | Without falloff, every section within 3 × range takes the full damage; UEX at 120 px → 114.0, gap 0.27416667 |
| EMP | ae §9.6, re §5.1 | confirmed + added | Strength 0.5, range 500, 250 px → −25.0 |
| Ballast flora, cover multiplier | ae §9.7–9.8 | confirmed | 100 at 375 px, resistance 0.8 → 9.999999 |
| Depth charge | ae §11.6 | corrected | The 700-range blast is the shell's own OnBroken effect, even when empty; limb → 5.0000005 |
| Legacy explosion constructor | ae §7 | corrected | Flash, tinnitus and fire effects off; debris on |
| Projectile bodies and round values | pr §7.1, §13 | corrected | Spear 0.80 × 0.05 m, 0.48 kg; revolver round penetration 0.1 |
| Projectile hand-off, momentum push, skill roll | pr §8.4 | added | Spear 0.48 kg × 25 m/s → 12 N·s; hitscan → 0 |
| Hitscan per ray | pr §9.1 | confirmed | 8 shotgun pellets on one limb → `gunshotwound` 32, `bleeding` 36 |
| Ranged multiplier, spread, reload | hw §3.3–3.7 | confirmed / corrected | Quality-1 SMG → 1.43; revolver at skill 40 → 1.575°; harpoon reload 106 ticks (was 105) |
| Melee hit detection | hw §4.5 | corrected | One swing can hit one character, one structure and one item |
| Melee multiplier and impact | hw §4.6, §4.8 | confirmed | Quality-2 crowbar: 9.6 structure, 6.0 `blunttrauma`, 0.6 stun, impulse 10 |

### Fire, items, walls, repair tools

| Formula | Section | Verdict | Worked example |
|---|---|---|---|
| Burn range and path limit | fi §1.1, §9.1 | confirmed | w 100 → R 100, path ≤ 500 px |
| Fire damage to items | fi §9.2, re §5.3 | corrected | Only the item's own refreshed `OnFire` effect: oxygen generator −0.008333334 per tick; does not grow with fire size or count |
| Fire damage to walls | fi §9.3 | confirmed | none |
| Extinguishing | fi §6.2, §18.3, rt §6.5 | corrected | 400 px fire gone on tick 599; tools run in `TickSet::Characters` |
| Attack on an item | re §1.4 | corrected | Hammerhead bite 60 on `doorwbuttons` → 100 → 40, OnDamaged runs |
| Welded door absorbs damage | re §1.2, do §6.1 | corrected | Weld 30, d 60 → condition 10 (drop 2d − weld, not d − weld) |
| Deterioration | re §4.2, §15 | confirmed | Junction box: 1000 s; pump: first wear on tick 7220 |
| Item impact damage | re §5.6 | corrected | Weak pipe, impact 9 → −18; impact 6.5 → nothing |
| Wall attack damage | wd §4.2 | confirmed | Hammerhead 90, range 150 → sections 1–5 get 90 each |
| Gap open from damage; leak and hole thresholds | wd §3.3–3.4, §6.6 | confirmed | 90/200 → 0.20416668; 180/200 → 0.6166667 |
| Breach effect | wd §5, §6.7 | confirmed | From 0: triggers at ratio > 0.5286 |
| Sub impact on walls | wd §4.5, §14.7 | added | Impact 12, section 200 px away → 23.999998 |
| Depth damage | wd §4.5, §14.8 | corrected | Ratio 0.5 → chance 0.55, damage 275 / 143.0 / 11.000006 at 0 / 48 / 96 px from the wall centre |
| Wall welding | rt §7.1, §18.1 | corrected | Quality-3 welder 1.43 per tick; a hole section 200 → 0 in 92 ticks (was 182) |
| Level walls and objects | rt §7.2 | corrected | Level object: full amount per call, no dt (plasma cutter 10 ticks for 50 HP); destructible wall × dt (601 ticks) |
| Tool burns and fire chance | rt §6.7, §7.3 | added | Welder 0.041666668 burn per tick; flamer ≈ one fire per 10 s |

### Corrections made in this audit

1. rd §8.1–8.4. The handler fires only on begin-touch. The velocity is the collider's, read at the collide phase, and the main limb's while the ragdoll controls movement. The impact affliction is `blunttrauma` on the nearest limb, with that limb's modifiers. The last damage source is cleared, and OnImpact runs with dt 1. An impact ≤ T does nothing. The normal-sign rule (§8.4) is settled from the physics library source. Worked examples A–E were added, including the ledge height at which a human starts taking damage.
2. ph §6.7.6–6.7.7. Spelled out: the crew damage is `blunttrauma`, limb modifiers apply, then the 200 cap. There is no 0.25 s timer and no halved tolerance. Examples were added and the pinned-limb example corrected (571.4 → 200).
3. ch §11.1, §9.4, §21: oxygen deaths are recorded as Affliction/`oxygenlow`, never Suffocation or Drowning. ch §12.3: the cause of an implosion is Affliction/`pressure`.
4. ch §5.5 step 1: penetration is 0 when there is no target limb. ch §5.5 step 6: severing needs damage after resistances > 0. ch §5.3 step 2: the stun drop rule reads the stun affliction, not the character's stun.
5. ch §8.2: bloodloss reaches 5 at 12.84 s (was 12.9 s). ch §12.5: the pressure ticks were off by one. aff §5.1: wrong cross-reference. aff §2.4: infection side effects. aff §7.2: husk final damage timing.
6. fi §18.5: 15 human limbs, not 16. fi §9.1: the burn passes through limb modifiers. fi §6.2: tools run in `TickSet::Characters`. fi §18.3: tick 599.
7. re §1.2, do §6.1: the weld-absorbs-damage remainder is subtracted twice. re §1.4: the attack-on-item formula. re §5.1: EMP distance. re §5.3: fire damage to items. re §5.4: explosion damage to items. re §5.6: item impact damage.
8. wd §4.4–4.5: explosions and ranged damage, sub impacts, depth damage. wd §14.2: premise. rt §18.1: 92 ticks. rt §7.2: level walls and level objects.
9. ae §2: penetration. ae §6.3: the structure-hit result. ae §6.4: level-wall hits. ae §7: legacy constructor. ae §9.2, §9.4, §9.5: explosions. ae §11.6: depth charge. Stale cross-references fixed.
10. pr §7.1, §13: bodies scaled by the item scale; round values. pr §8.4: push, skill roll, impulse direction. hw §3.5: round lookup. hw §3.7: reload 106 ticks. hw §4.5: melee hit detection.

Code that no longer matches the corrected specs (not changed here):
- the oxygen cause of death and the install test `humans_suffocate`;
- the harpoon reload tick count;
- the spear mass;
- the explosion f32 order of operations;
- explosion item damage not using `itemdamagemultiplier`;
- the impact-damage path, to be checked against rd §8.3 (OnImpact status effects and clearing the last damage source are missing in `characters/update.rs`).

Saved health (§17, 2026-12-21): `crates/abyssal-sim/src/sim/characters/health/saved.rs`
(`Simulation::load_saved_health`), used by the campaign crew spawn.
