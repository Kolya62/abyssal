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
| `diefrombeheading` | true | ragdoll spec |
| `allowseveringlegs` | false | ragdoll spec |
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

## 5. Admitting afflictions

### 5.1 Entry points

| Entry | Used by | Path |
|---|---|---|
| `ApplyAffliction(limb?, affliction, allowStacking, …)` | pressure, oxygen effects, CPR results, scripts, husk transfer, space herpes | limb-specific prefab: on the given limb's health, or on **every** limb health when no limb is given; otherwise whole body. Not through limb damage modifiers |
| attack / status effect / fire → `DamageLimb` → limb damage → `ApplyDamage(limb, result)` | weapons, monsters, explosions, status effects, fire | §5.5; the result's afflictions are admitted on the hit limb's health (limb-specific) or whole body |
| `SetAllDamage(damage, bleeding, burn)` | revive, cheats | removes all afflictions of the types of `internaldamage`, `burn`, `bleeding`; then adds per limb health `internaldamage`, `bleeding` (if it bleeds), `burn` of the given strengths (**unscaled**, unclamped by §5.3); recalculates (may kill) |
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
2. For a `stun`-type prefab: if `m <` one step (1/60) and the character's stun is 0 → drop.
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
   attack damage multiplier × talent multiplier; penetration = attack + ranged weapon +
   talent. Without a target limb, the **closest limb** (squared distance from the hit
   position to limb world positions, first minimum in limb order) is hit.
2. `DamageLimb(position, limb, afflictions, stun, …)`: first `SetStun(stun)` with the
   legacy attack `stun` (§10.1); friendly fire disabled on a server and attacker on the
   same team (player team) → nothing unless a buff is among the afflictions; impulses
   (physics spec).
3. **Limb damage** — for each template in order:
   - draw `u = Value()` from the **unsynced** stream (always, one per template);
   - for each damage modifier of the limb, then of each worn item on that limb, that
     matches the affliction (modifier with no ids and no types matches everything; else
     id or type listed): mark "found"; if `u > probability × modifier probability
     multiplier` → the affliction will **not** be applied (keep scanning); else if the hit
     is inside the modifier's armour sector (below) → collect the modifier;
   - no matching modifier and `u > probability` → skip the template;
   - multiplier `k` = damage multiplier (only if the prefab is affected by attack
     multipliers, else 1) × EMP vulnerability (if > 0 and type `emp`) × poison
     vulnerability (type `poison`/`paralysis`, not immune) × each collected modifier's
     damage multiplier, where a modifier that deflects projectiles and is < 1 is first
     raised toward 1 by the penetration: `lerp(x, 1, penetration)`; × `M/100` if the
     template multiplies by max vitality;
   - `k ≠ 1` (beyond float tolerance) → a scaled copy of the **non-clamped** strength ×
     `k`; otherwise the template itself with its strength reset to its non-clamped value;
   - talents of the attacker may replace the affliction;
   - if applied: keep it; its source defaults to the attacker. Collected modifiers are
     remembered (for sounds/particles).
   - Armour sector: `armorsector` (degrees, default "0,360") — (0, 0) never hits; a span of
     ≥ 360° always hits; otherwise the angle between the limb's forward direction rotated
     by the sector's mid-angle offset (mirrored by the facing direction) and the direction
     from the hit point to the limb must be less than half the span.
4. The **attack result** copies each kept affliction (fresh instances, strength as is,
   source kept; draws periodic timers), with `damage` = Σ nominal vitality decrease
   (`afflictions.md` §3.4 with M = 100). **[client]** hit sounds/particles; blood decal of
   size `clamp(bleeding damage / 5, 0.5, 1)` in the current hull when bleeding damage > 0.
5. `ApplyDamage(limb, result)`: each affliction admitted by §5.3 on the hit limb's health
   (limb-specific) or whole body.
6. Afterwards (`DamageLimb`): missions notified; attacked handlers (AI, karma, damage
   overlay); attacker skill gain (§15.4) if not already dead; if `damage > 0`: last
   damage = result, time stamp, attacker recorded, character **OnDamaged** status effects
   and the hit limb's OnDamaged effects (delta 1.0), which also run affliction OnDamaged
   effects (`afflictions.md` §5.4). Then (`ApplyAttack`) world impulse, then severing with
   the damage after resistances: Σ over the result's afflictions of their vitality
   decrease at `strength × (1 − R)` (M = 100).

Status effects deliver afflictions through the same `DamageLimb` path (one limb for
non-limb-specific afflictions, every valid limb otherwise; strength × dt unless
`disabledeltatime`; `setvalue` → no stacking; divide by limb count when asked) — the
status-effect spec owns the details. The impulse-free burn from fire: §13.

### 5.6 Worked examples

**A — bite on a human arm.** Human (M = 100), attack with `bitewounds` 20 and `bleeding` 10,
hits LeftForearm (health 2, `damage` ×0.5), no armour, multiplier 1.
- Limb damage: two unsynced draws, k = 1 → result afflictions 20 and 10; result damage =
  20 × 2/200 × 100 + lerp(0, 2, 10/20) = 20 + 1 = 21.
- Admission: m = 20 × 100/100 × 1 = 20 (new instance on health 2); bleeding m = 10.
- Vitality: bitewounds 0.2 × 100 × 0.5 = 10; bleeding 1 (no bleeding multiplier on arms)
  → vitality 100 − 11 = **89**.

**B — same bite on a Mudraptor (M = 150, no limb multipliers assumed).** bitewounds
m = 20 × 100/150 = 13.333 → decrease 13.333/200 × 2 × 150 = **20**; bleeding m = 6.667 →
decrease 0.667 (absolute) → vitality 150 − 20.667 = 129.33.

**C — resisted and reversed.** Human with `paralysisresistance` strength 400 (effect
0–800, resistance 1→3, factor 0.5 → r = 2) receives `paralysis` 10 while having paralysis
30: m = 10 × 1 × (1 − 2) = −10 → existing becomes 20.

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
(including organ damage, oxygenlow, bloodloss) are never multiplied.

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

Hits on head (health 0): `blunttrauma` 15 → decrease 15 × 2 (head ×2) = 30. On torso
(health 1): `bleeding` 25 → lerp(2, 4, (25 − 20)/20) = 2.5, × 2 (torso bleeding ×2) = 5.
Whole body: `organdamage` 10 → 10. Vitality = 100 − 30 − 5 − 10 = **55**. A further
`gunshotwound` 30 on the head → −60 → vitality −5: **unconscious** (not dead: min −100).

## 7. Per-tick update

### 7.1 Where health runs in the character update

Inside `TickSet::Characters` (characters in list order, `game-loop.md` §4.2,
`crates/abyssal-sim/src/sim/schedule.rs`). The health-relevant steps of one character's
update, in order:

1. Stop if the character is disabled. Below the level's max entity depth (character or
   its submarine) → disable and **kill (cause Pressure)**.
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
- Bleeding decays 0.1/s (vanilla effect), plus the species' bleeding reduction.

### 8.2 Worked example

Human with one `bleeding` 30 on the torso, nothing else. Tick order: bloodloss update
(decay), then bleeding (decay 0.1/s, then +30/60 = 0.5/s to bloodloss).
- Net bloodloss rate ≈ 0.5 − 0.1 = 0.4/s, falling slowly as bleeding decays.
- Bloodloss reaches 5 after ≈ 12.9 s (from 0: 0.4t − t²/1200 = 5). At t = 60 s: bleeding =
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
  min vitality → **killed at t = 100 s**, cause **Suffocation** (or **Drowning** if the
  ragdoll is in water), since `oxygenlow` has the largest vitality decrease (§11.1).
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
  SetStun(new, allow decrease). Other stun-type prefabs (`electricshock`,
  `incrementalstun`, …) are separate afflictions that apply `stun` through their effects.
- **Legacy attack `stun`** attribute: `SetStun(stun)` at the start of `DamageLimb`
  (raises only; unscaled).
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
(the first one is taken unconditionally, later ones only if strictly larger). Cause type:
none → Unknown; the irremovable `oxygenlow` → **Drowning** if the ragdoll is in water else
**Suffocation**; otherwise **Affliction**. Cause types: Unknown, Pressure, Suffocation,
Drowning, Affliction, Disconnected (+ newer values the character spec lists).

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
nothing. Apply `pressure` at its max strength (1) whole body (scaled: 100/M, resistance;
vanilla effect: 10 × M vitality → certain death), then **kill (cause Pressure, no
affliction)**; if dead: break joints — each non-severed limb gets a nominal 500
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

Human without suit in a hull with lethal pressure 100. Timer per tick +100/5/60 = 1/3.
Organ damage on ticks with timer > 0.5 (from the 3rd tick on): `timer/10/60` = k/1800 at
tick k. Timer reaches 100 after 300 ticks (5.0 s; float accumulation may shift one
tick): total organ damage Σ_{k=2}^{299} k/1800 ≈ 24.9 → vitality ≈ 75 at the moment of
implosion; then death by Pressure. At lethal pressure 80: 6.25 s, organ damage ≈ 31.

## 13. Burns from fire (hook; `fire.md` owns the fire)

Each fire source, each tick, for every living character in a hull within its damage range
and reachable through sufficiently open gaps: `dmg = sqrt(min(500, fire width)) × dt / n`
with `n` = number of the character's limbs that are neither severed nor hidden; every
non-severed limb gets `burn` of strength `dmg` via `DamageLimb` (attacker = the fire's
source character, no impulse), then OnFire status effects. With the 100/M scaling and burn's
1 HP per point, a fire 200 px wide costs a human ≈ sqrt(200) = 14.1 HP/s (spread over its
limb healths), minus burn reduction.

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
request per client per 0.4 s. UI/network spec.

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
6. Oxygen: §9.4 timeline (unconscious at 25 s ± 1 tick, dead at 100 s ± 1 tick, cause
   Suffocation; in water → Drowning).
7. Pressure: §12.5 (implode on tick 300 ± 1, organ damage 24.9 ± 0.1); protected
   character (protection ≥ depth) never accumulates; protection lapses 0.1 s after the
   last set.
8. Stun: §10.4; stun-immune dropped; EMP exception; incapacitated → stun ≥ 5.
9. Kill/revive: kill check uses min vitality (−M with job); OnDeath runs once; revive
   restores oxygen 100 and clears afflictions.
10. Network: encode/decode a health block with 2 whole-body and 3 limb afflictions;
    unknown id skipping; periodic wrap triggers the effect.
11. Save: round trip of `<health>` including empty `<LimbHealth>` elements,
    `resetbetweenrounds` asymmetry, unknown attributes preserved.

Parity (install / original needed, `#[ignore]`):
12. Load human and five monsters, compare §2.3.
13. Probe in the original (debug console `damage`/`suffocate`-style commands or a test
    plugin): log vitality, oxygen and timers per tick for §9.4, §12.5, §8.2 and compare.
14. Save files from the original with injured crew: load, save, diff (AGENTS.md §5.1).

## Open questions / UNVERIFIED

None open. Everything above was derived from the reference source and the install's
data; §21 tests 12–14 confirm it against the shipped build (the §7.5 over-reduction and
the §12.4 dead crush-depth branch are the two results most worth observing).


## Ledger notes (to apply)

Ledger `ledger/characters.toml`, status `studying`, `source = "reference"`:

- `S/Characters/Health/CharacterHealth.cs` — "Limb healths, affliction map and order,
  admission/scaling/stacking, resistance, reductions, update, oxygen, vitality, max/min
  vitality, cause of death, treatments, network write, save/load. (spec:
  docs/specs/character-health.md §2–§9, §11, §15–§17)"
- `C/Characters/Health/CharacterHealth.cs` — "Network read, blood particles, oxygen sounds,
  tints and overlays; health window UI not covered. (spec: docs/specs/character-health.md
  §8.3, §9.3, §16.3; docs/specs/afflictions.md §6)"
- `S/Characters/Health/DamageModifier.cs` — "Matching by id/type, probability and damage
  multipliers, armour sector, deflection. (spec: docs/specs/character-health.md §5.5)"
- `C/Characters/Health/DamageModifier.cs` — "Client part (sounds/particles), not covered."
- `V/Characters/Health/HealingCooldownServer.cs`,
  `C/Characters/Health/HealingCooldownClient.cs` — "Healing request cooldown 0.4 s / 0.5 s
  (hook). (spec: docs/specs/character-health.md §15.5)"
- `S/Characters/Character.cs` — append: "Health parts: pressure timer and implosion, oxygen
  available, stun, damage entry points, kill, revive, health multiplier. (spec:
  docs/specs/character-health.md §5.5, §7.1, §9.1, §10–§12)"
- `S/Characters/Attack.cs` — "Attack result and affliction templates as received by health.
  (spec: docs/specs/character-health.md §5.5; docs/specs/afflictions.md §10)"
- `S/Characters/Limb.cs` — "Limb damage: probability draw, damage modifiers, multipliers.
  (spec: docs/specs/character-health.md §5.5)"
- `S/Characters/CauseOfDeath.cs` — "Cause types. (spec: docs/specs/character-health.md
  §11.1)"
- `S/Characters/Animation/HumanoidAnimController.cs` — append: "CPR oxygen, damage and
  revive chance. (spec: docs/specs/character-health.md §11.3)"

## Implementation status (Abyssal)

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

Hooks / not yet: status effects (OnDamaged, OnDeath, OnFire, eating regeneration),
damage modifiers of limbs and worn items (armour sectors, deflection), talents,
friendly fire, severing from damage, last-damage bookkeeping and attacker skill gain
(§15.4), CPR (§11.3), suitable treatments for AI/HUD (§15.3), network (§16), saves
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
